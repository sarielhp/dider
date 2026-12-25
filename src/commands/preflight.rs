//! `dider latex preflight`: one read-only pre-submission check of a paper.
//!
//! Chains the existing building blocks — the `latex check` citation check,
//! the `latex extract` minimal bibliography, the `bibfile lint` rules, and
//! the `dider audit` registry verification — into one sectioned report with
//! a final PASS/FAIL line. The `.tex` sources and the bibliography read are
//! never modified; the extracted bibliography is written only with `-o`.

use crate::commands::audit::UpdateCheck;
use crate::commands::audit::{AuditStatus, AuditedItem, HallucinationReason};
use crate::commands::{audit, check_citations, extract, lint};
use crate::enricher::DoiCache;
use crate::latex_parser::LatexParser;
use crate::linter::LintResult;
use crate::models::BibDatabase;
use crate::resolvers::crossref_updates::{
    CrossrefWorks, UPDATE_FIELD, decode_update_field, update_field_is_for,
};
use clap::Args;
use std::collections::{BTreeSet, HashSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Worker count of the registry audit (the `dider audit` default).
const AUDIT_THREADS: usize = 5;

#[derive(Args, Debug, Clone)]
pub struct PreflightArgs {
    #[arg(
        help = "LaTeX document (.tex) to check",
        long_help = "LaTeX document (.tex) to check; \\input and \\include files are followed"
    )]
    pub file: String,

    #[arg(
        short = 'b',
        long = "bib",
        help = "Bibliography file to check against",
        long_help = "Bibliography file to check against (overrides the paper's own \\bibliography/\\addbibresource files, the default without -b; with neither, the configured main_bib that latex extract reads: the global main_bib, else the project one)"
    )]
    pub bib: Option<String>,

    #[arg(
        short = 'o',
        long = "output",
        help = "Write the extracted .bib to this file",
        long_help = "Write the extracted minimal .bib to this file (its previous version is saved to <file>.bak); without -o nothing is written"
    )]
    pub output: Option<String>,

    #[arg(long = "no-audit", help = "Skip the registry audit (no network)")]
    pub no_audit: bool,
}

/// Outcome of the citation check.
#[derive(Debug, Default)]
pub(crate) struct Citations {
    pub cited: Vec<String>,
    pub missing: Vec<String>,
    pub missing_hints: Vec<(String, check_citations::KeySuggestion)>,
    /// Entries neither cited nor needed as a crossref/xdata parent; `None`
    /// when the bibliography is the shared `main_bib`, where unused entries
    /// are expected.
    pub unused: Option<Vec<String>>,
}

/// Outcome of the registry audit.
#[derive(Debug)]
pub(crate) enum AuditOutcome {
    Skipped(String),
    Done {
        items: Vec<AuditedItem>,
        /// Verified entries whose declared DOI belongs to another record.
        wrong_dois: Vec<WrongDoi>,
        notes: Vec<String>,
    },
}

/// A verified entry whose declared DOI (or DOI link) the registries replace.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct WrongDoi {
    pub key: String,
    pub declared: String,
    pub registered: String,
}

/// Longest key list printed in one report line before it is shortened.
const MAX_LISTED_KEYS: usize = 20;

/// Everything one preflight run found.
#[derive(Debug)]
pub(crate) struct Report {
    pub tex: String,
    pub tex_files: usize,
    pub bib: String,
    pub citations: Citations,
    pub extracted: BibDatabase,
    pub destination: String,
    pub lint: LintResult,
    pub audit: AuditOutcome,
}

pub async fn run(args: PreflightArgs) -> anyhow::Result<()> {
    let tex_path = Path::new(&args.file);
    if !tex_path.exists() {
        anyhow::bail!("LaTeX document not found: {}", tex_path.display());
    }
    if !tex_path.is_file() {
        anyhow::bail!(
            "LaTeX document is not a regular file: {}",
            tex_path.display()
        );
    }
    if crate::latex_bib_extractor::has_thebibliography(tex_path)? {
        anyhow::bail!(
            "{} carries an embedded \\begin{{thebibliography}}; convert it first with 'dider latex extract' and cite from the resulting .bib",
            tex_path.display()
        );
    }
    let (bib_paths, explicit_bib) = check_citations::resolve_bib_files(tex_path, args.bib)?;
    let documents = LatexParser::extract_document_files(tex_path)?;
    let output = args.output.map(PathBuf::from);
    if let Some(out) = &output {
        guard_output(out, &documents, &bib_paths)?;
    }

    let source = check_citations::load_source_bibs(&bib_paths)?;
    let tex_files = documents.len();
    let cited = extract::effective_cited_keys(LatexParser::extract_citations(tex_path)?, &source);

    let citations = check(cited, &source, explicit_bib);
    let extracted = extract_minimal(&citations.cited, &source);
    let lint_name = output.as_ref().map_or_else(
        || "extracted bibliography".to_string(),
        |p| p.display().to_string(),
    );
    let mut lint = lint_extracted(&extracted, &lint_name)?;
    append_source_leeni_alt_errors(&source, &extracted, explicit_bib, &mut lint);
    let destination = write_output(output.as_deref(), &extracted)?;
    let policy = crate::transport::current_policy();
    let audit = match audit_skip_reason(args.no_audit, &policy, extracted.entries.len()) {
        Some(reason) => AuditOutcome::Skipped(reason),
        None => run_registry_audit(&extracted).await,
    };

    let bib_display = bib_paths
        .iter()
        .map(|p| p.display().to_string())
        .collect::<Vec<_>>()
        .join(", ");
    let report = Report {
        tex: args.file,
        tex_files,
        bib: bib_display,
        citations,
        extracted,
        destination,
        lint,
        audit,
    };
    let rendered = report.render();
    print!("{rendered}");
    save_preflight_report(
        Path::new(&report.tex),
        &documents,
        &bib_paths,
        &report,
        &rendered,
    );
    let failures = report.failures();
    if failures.is_empty() {
        Ok(())
    } else {
        anyhow::bail!("preflight failed: {}", failures.join(", "))
    }
}

fn save_preflight_report(
    tex_path: &Path,
    documents: &[PathBuf],
    bib_paths: &[PathBuf],
    report: &Report,
    rendered: &str,
) {
    use crate::report_cache::{CachedReport, ReportStatus, fingerprint_file, save_report};

    let files: Vec<_> = documents
        .iter()
        .chain(bib_paths.iter())
        .filter_map(|p| fingerprint_file(p))
        .collect();
    let failures = report.failures();
    let unverified = report.unverified_count();
    let (status, headline) = if failures.is_empty() && unverified == 0 {
        let detail = match &report.audit {
            AuditOutcome::Skipped(_) => format!(
                "PASSED · {} cited (audit skipped)",
                report.citations.cited.len()
            ),
            AuditOutcome::Done { items, .. } => {
                format!(
                    "PASSED · {} cited, {} verified",
                    report.citations.cited.len(),
                    items.len()
                )
            }
        };
        (ReportStatus::Passed, detail)
    } else {
        let mut reasons = failures;
        if unverified > 0 {
            reasons.push(format!("{unverified} unverified"));
        }
        (
            ReportStatus::Failed,
            format!("FAIL · {}", reasons.join(", ")),
        )
    };
    save_report(&CachedReport::new(
        "latex_preflight",
        tex_path,
        status,
        headline,
        format!("dider latex preflight {}", report.tex),
        files,
        rendered.lines().map(ToString::to_string).collect(),
    ));
}

/// The `latex check` citation check, plus unused entries of a paper's own
/// bibliography (`explicit_bib`).
pub(crate) fn check(cited: Vec<String>, source: &BibDatabase, explicit_bib: bool) -> Citations {
    let missing = check_citations::missing_keys(&cited, source);
    let missing_hints = check_citations::collect_suggestions(&missing, source);
    let unused = explicit_bib.then(|| {
        let needed: HashSet<String> = extract::dependency_keys(&cited, source, &BibDatabase::new())
            .into_iter()
            .collect();
        // A key defined twice in the source is still one unused key.
        let mut seen: HashSet<String> = HashSet::new();
        source
            .entries
            .iter()
            .filter(|e| !needed.contains(&e.key) && seen.insert(e.key.clone()))
            .map(|e| e.key.clone())
            .collect()
    });
    Citations {
        cited,
        missing,
        missing_hints,
        unused,
    }
}

/// The `latex extract` minimal bibliography: cited entries, their parents,
/// the required source preambles, and only the transitively referenced
/// `@string`s (every redefinition kept). No enrichment: preflight is read-only.
pub(crate) fn extract_minimal(cited: &[String], source: &BibDatabase) -> BibDatabase {
    let (mut db, _missing) = extract::collect_cited_entries(cited, source);
    extract::sync_macros_and_preambles(source, &mut db);
    // As in `latex extract`: definitions behind shortcut-canonicalized
    // venue macros belong in the minimal file too.
    let shortcuts = crate::shortcut_registry::ShortcutRegistry::load(None);
    db.resolve_macros_from_shortcuts(&shortcuts, Some(source));
    let before = db.preambles.len();
    extract::sync_required_preambles(source, &mut db);
    if db.preambles.len() > before {
        extract::sync_macros_and_preambles(source, &mut db);
        db.resolve_macros_from_shortcuts(&shortcuts, Some(source));
    }
    db
}

/// Unresolved `leeni --bib-fix` conflict stubs in `source` are not cited, so
/// `lint_extracted` never sees them; surface them here so preflight fails.
fn append_source_leeni_alt_errors(
    source: &BibDatabase,
    extracted: &BibDatabase,
    explicit_bib: bool,
    lint: &mut LintResult,
) {
    let ext_keys: HashSet<String> = extracted
        .entries
        .iter()
        .map(|e| e.key.to_ascii_lowercase())
        .collect();
    let ext_macros: HashSet<String> = extracted
        .macros
        .iter()
        .map(|(n, _)| n.to_ascii_lowercase())
        .collect();
    for entry in &source.entries {
        if let Some(base) = crate::linter::leeni_alt_base(&entry.key)
            && (explicit_bib || ext_keys.contains(&base.to_ascii_lowercase()))
        {
            push_unique_error(
                &mut lint.errors,
                crate::linter::leeni_alt_entry_error(&entry.key, base),
            );
        }
    }
    for (name, _) in &source.macros {
        if let Some(base) = crate::linter::leeni_alt_base(name)
            && (explicit_bib || ext_macros.contains(&base.to_ascii_lowercase()))
        {
            push_unique_error(
                &mut lint.errors,
                crate::linter::leeni_alt_macro_error(name, base),
            );
        }
    }
}

fn push_unique_error(errors: &mut Vec<String>, msg: String) {
    if !errors.contains(&msg) {
        errors.push(msg);
    }
}

/// The `bibfile lint` rules applied to the extracted bibliography exactly
/// as it is (or would be) written.
pub(crate) fn lint_extracted(db: &BibDatabase, name: &str) -> anyhow::Result<LintResult> {
    if db.entries.is_empty() {
        return Ok(LintResult::default());
    }
    lint::lint_content(&crate::formatter::format_bibliography(db), name)
}

/// Refuses an `-o` target that would overwrite one of the document's files
/// (`documents`: the root `.tex` and every file it inputs), any of the
/// bibliographies being read, or a configured protected bibliography.
pub(crate) fn guard_output(
    out: &Path,
    documents: &[PathBuf],
    bibs: &[PathBuf],
) -> anyhow::Result<()> {
    if extract::is_target_main_bib(out)? {
        anyhow::bail!(
            "Refusing to overwrite the configured main bibliography: {}",
            out.display()
        );
    }
    let inputs = documents
        .iter()
        .map(|d| (d.as_path(), "LaTeX file"))
        .chain(bibs.iter().map(|b| (b.as_path(), "source bibliography")));
    for (input, what) in inputs {
        if same_file(out, input) {
            anyhow::bail!(
                "Refusing to overwrite the {what} {} with -o; choose another file",
                input.display()
            );
        }
    }
    Ok(())
}

/// Whether `a` and `b` name the same file, resolving symlinks and `..`
/// spellings the way the eventual write would traverse them — including
/// through parent directories that do not exist yet (`nosuch/../refs.bib`
/// must not slip past the guard and overwrite the source bibliography).
fn same_file(a: &Path, b: &Path) -> bool {
    let Ok(current_dir) = std::env::current_dir() else {
        return false;
    };
    extract::absolute_or_canonical(a, &current_dir)
        == extract::absolute_or_canonical(b, &current_dir)
}

/// Writes the extracted bibliography to `out` like `latex extract` (the
/// previous version saved to `<out>.bak`, atomic replace) and describes where it went.
fn write_output(out: Option<&Path>, db: &BibDatabase) -> anyhow::Result<String> {
    let Some(out) = out else {
        return Ok(
            "not written; save it with -o FILE ('dider latex extract' would write <tex>.bib)"
                .to_string(),
        );
    };
    let formatted = crate::formatter::format_bibliography(db);
    crate::fs_utils::rewrite_with_backup(out, formatted.as_bytes(), true)?;
    Ok(format!(
        "written to {}",
        crate::fs_utils::format_display_path(out)
    ))
}

/// Why the registry audit does not run, if it does not.
pub(crate) fn audit_skip_reason(
    no_audit: bool,
    policy: &crate::transport::RequestPolicy,
    entries: usize,
) -> Option<String> {
    if no_audit {
        Some("skipped (--no-audit)".to_string())
    } else if !policy.can_request_online() {
        Some("skipped (network requests disabled)".to_string())
    } else if entries == 0 {
        Some("skipped (no entries to verify)".to_string())
    } else {
        None
    }
}

async fn run_registry_audit(db: &BibDatabase) -> AuditOutcome {
    let client = match crate::fetcher::Fetcher::build_resilient_client() {
        Ok(c) => Arc::new(c),
        Err(e) => return AuditOutcome::Skipped(format!("skipped (HTTP client unavailable: {e})")),
    };
    let sources = Arc::new(audit::audit_sources(None));
    let works = CrossrefWorks::global();
    audit_entries(&db.entries, client, sources, &DoiCache::new(), works).await
}

/// The `dider audit` registry verification of `entries`, plus its publisher
/// update check (retractions, corrections; notices an earlier audit recorded
/// in `dider_update` are carried over), read-only: the verdicts are
/// reported, nothing is stamped or rewritten.
pub(crate) async fn audit_entries(
    entries: &[crate::models::BibEntry],
    client: Arc<reqwest::Client>,
    sources: Arc<Vec<String>>,
    doi_cache: &DoiCache,
    works: &CrossrefWorks,
) -> AuditOutcome {
    let crossref = audit::updates::crossref_requested(Some(&sources.join(",")));
    let verified =
        audit::verify_all_entries(entries, client.clone(), sources, AUDIT_THREADS, doi_cache).await;
    let mut items = match verified {
        Ok(items) => items,
        Err(e) => return AuditOutcome::Skipped(format!("not completed ({e:#})")),
    };
    audit::updates::check_publisher_updates(&mut items, client, works, AUDIT_THREADS, crossref)
        .await;
    let wrong_dois = entries
        .iter()
        .zip(&items)
        .filter_map(|(declared, item)| wrong_doi(declared, item))
        .collect();
    let notes = audit_notes(&items);
    AuditOutcome::Done {
        items,
        wrong_dois,
        notes,
    }
}

/// The DOI correction `dider audit` would make to a verified entry: the
/// audit moves a declared DOI (or DOI link) that belongs to another record
/// into `doi_wrong` and puts the registered DOI in `doi`.
fn wrong_doi(declared: &crate::models::BibEntry, item: &AuditedItem) -> Option<WrongDoi> {
    if !matches!(item.status, AuditStatus::Verified { .. }) {
        return None;
    }
    let wrong = item.entry.fields.get("doi_wrong")?;
    let registered = item.entry.fields.get("doi")?;
    let fresh = declared.fields.get("doi_wrong") != Some(wrong);
    let differs = !crate::matcher::Matcher::clean_doi(wrong)
        .eq_ignore_ascii_case(&crate::matcher::Matcher::clean_doi(registered));
    (fresh && differs).then(|| WrongDoi {
        key: item.entry.key.clone(),
        declared: wrong.clone(),
        registered: registered.clone(),
    })
}

/// Notes on a degraded or inconclusive audit.
fn audit_notes(items: &[AuditedItem]) -> Vec<String> {
    let mut notes = Vec::new();
    if crate::config::is_nocfg() {
        notes.push("--nocfg: AI verification and local DBLP not used".to_string());
    }
    let cached = items.iter().filter(|i| i.cached_audit).count();
    if cached > 0 {
        notes.push(format!(
            "{cached} already-audited entry(ies) reused (run 'dider clean audit --reset' to re-audit)"
        ));
    }
    let unreachable = items
        .iter()
        .filter(|i| {
            matches!(&i.status, AuditStatus::Unverified { reason } if reason == audit::DOI_UNREACHABLE_REASON)
        })
        .count();
    if unreachable > 0 {
        notes.push(format!(
            "doi.org unreachable for {unreachable} entr(ies) (offline, timeout, or rate limited); re-run online"
        ));
    }
    let all_unverified = !items.is_empty()
        && items
            .iter()
            .all(|i| matches!(i.status, AuditStatus::Unverified { .. }));
    if all_unverified {
        notes.push(
            "no entry could be verified: the audit is inconclusive (registries unreachable or offline?)"
                .to_string(),
        );
    }
    notes.extend(audit::updates::unavailable_summary(items));
    notes
}

/// `keys` joined with ", ", shortened to [`MAX_LISTED_KEYS`] names.
fn list_keys<S: AsRef<str>>(keys: &[S]) -> String {
    let shown: Vec<&str> = keys
        .iter()
        .take(MAX_LISTED_KEYS)
        .map(AsRef::as_ref)
        .collect();
    let mut out = shown.join(", ");
    if keys.len() > MAX_LISTED_KEYS {
        let _ = write!(out, ", ... ({} more)", keys.len() - MAX_LISTED_KEYS);
    }
    out
}

impl Report {
    /// Reasons the paper fails preflight; empty means PASS.
    pub(crate) fn failures(&self) -> Vec<String> {
        let mut out = Vec::new();
        if !self.citations.missing.is_empty() {
            out.push(format!(
                "{} missing citation(s)",
                self.citations.missing.len()
            ));
        }
        if !self.lint.errors.is_empty() {
            out.push(format!("{} lint error(s)", self.lint.errors.len()));
        }
        // One finding per flagged key, as the audit section counts them:
        // a key with both a wrong DOI and a serious notice is one finding.
        let findings = self.flagged_keys().len();
        if findings > 0 {
            out.push(format!("{findings} audit finding(s)"));
        }
        out
    }

    fn audited_items(&self) -> &[AuditedItem] {
        match &self.audit {
            AuditOutcome::Done { items, .. } => items,
            AuditOutcome::Skipped(_) => &[],
        }
    }

    fn wrong_dois(&self) -> &[WrongDoi] {
        match &self.audit {
            AuditOutcome::Done { wrong_dois, .. } => wrong_dois,
            AuditOutcome::Skipped(_) => &[],
        }
    }

    fn hallucinations(&self) -> impl Iterator<Item = (&str, &HallucinationReason)> {
        self.audited_items().iter().filter_map(|i| match &i.status {
            AuditStatus::Hallucination(r) => Some((i.entry.key.as_str(), r)),
            _ => None,
        })
    }

    /// Entries with publisher update notices: found by the audit or carried
    /// over from an earlier `dider audit`. When the audit is skipped, the
    /// notices recorded in `dider_update` for the entry's current DOI.
    fn noticed(&self) -> Vec<(&str, UpdateCheck)> {
        match &self.audit {
            AuditOutcome::Done { items, .. } => items
                .iter()
                .filter(|i| !i.updates.notices().is_empty())
                .map(|i| (i.entry.key.as_str(), i.updates.clone()))
                .collect(),
            AuditOutcome::Skipped(_) => self
                .extracted
                .entries
                .iter()
                .filter_map(|e| {
                    let recorded = e.fields.get(UPDATE_FIELD)?;
                    let doi = e.fields.get("doi")?;
                    let notices = decode_update_field(recorded);
                    (update_field_is_for(recorded, doi) && !notices.is_empty())
                        .then_some((e.key.as_str(), UpdateCheck::Carried(notices)))
                })
                .collect(),
        }
    }

    /// Keys with a serious notice (retraction, withdrawal, expression of
    /// concern): the work should not be cited as valid.
    fn serious_notices(&self) -> Vec<&str> {
        self.noticed()
            .into_iter()
            .filter_map(|(key, check)| check.has_serious().then_some(key))
            .collect()
    }

    /// Keys with at least one audit finding (each counted once).
    fn flagged_keys(&self) -> BTreeSet<&str> {
        let mut keys: BTreeSet<&str> = self.hallucinations().map(|(k, _)| k).collect();
        keys.extend(self.wrong_dois().iter().map(|w| w.key.as_str()));
        keys.extend(self.serious_notices());
        keys
    }

    fn unverified_count(&self) -> usize {
        let flagged = self.flagged_keys();
        self.audited_items()
            .iter()
            .filter(|i| matches!(i.status, AuditStatus::Unverified { .. }))
            .filter(|i| !flagged.contains(i.entry.key.as_str()))
            .count()
    }

    fn render_notices(&self, out: &mut String) {
        for (key, check) in self.noticed() {
            out.push_str(&describe_notices(key, &check));
        }
    }

    /// The sectioned report, ending with the `Result:` line.
    pub(crate) fn render(&self) -> String {
        let mut out = format!("Preflight: {}\n", self.tex);
        self.render_citations(&mut out);
        self.render_extracted(&mut out);
        self.render_lint(&mut out);
        self.render_audit(&mut out);
        let failures = self.failures();
        if failures.is_empty() {
            out.push_str("\nResult: PASS\n");
        } else {
            let _ = write!(out, "\nResult: FAIL ({})\n", failures.join(", "));
        }
        out
    }

    fn render_citations(&self, out: &mut String) {
        let c = &self.citations;
        out.push_str("\n== Citations ==\n");
        let _ = writeln!(
            out,
            "  {} cited key(s) in {} file(s); {} found in {}",
            c.cited.len(),
            self.tex_files,
            c.cited.len() - c.missing.len(),
            self.bib
        );
        if !c.missing.is_empty() {
            let _ = writeln!(out, "  [ERROR] missing: {}", c.missing.join(", "));
            for (key, suggestion) in &c.missing_hints {
                match suggestion {
                    check_citations::KeySuggestion::CaseOnly(cands) => {
                        let _ = writeln!(
                            out,
                            "    hint: {key} differs only in case from: {}",
                            cands.join(", ")
                        );
                    }
                    check_citations::KeySuggestion::Close(cands) => {
                        let _ = writeln!(
                            out,
                            "    hint: {key} -> did you mean: {}?",
                            cands.join(", ")
                        );
                    }
                }
            }
        }
        match &c.unused {
            Some(unused) if !unused.is_empty() => {
                let _ = writeln!(
                    out,
                    "  [WARN]  {} unused entr(ies): {}",
                    unused.len(),
                    list_keys(unused)
                );
            }
            Some(_) => out.push_str("  no unused entries\n"),
            None => out.push_str("  unused entries not reported for main_bib (pass -b)\n"),
        }
    }

    fn render_extracted(&self, out: &mut String) {
        let db = &self.extracted;
        out.push_str("\n== Extracted bibliography ==\n");
        let _ = writeln!(
            out,
            "  {} entr(ies), {} @string(s), {} @preamble(s); {}",
            db.entries.len(),
            db.macros.len(),
            db.preambles.len(),
            self.destination
        );
    }

    fn render_lint(&self, out: &mut String) {
        out.push_str("\n== Lint ==\n");
        if self.lint.errors.is_empty() && self.lint.warnings.is_empty() {
            out.push_str("  No issues found.\n");
        }
        for err in &self.lint.errors {
            let _ = writeln!(out, "  [ERROR] {err}");
        }
        for warn in &self.lint.warnings {
            let _ = writeln!(out, "  [WARN]  {warn}");
        }
    }

    fn render_audit(&self, out: &mut String) {
        out.push_str("\n== Registry audit ==\n");
        let (items, notes) = match &self.audit {
            AuditOutcome::Skipped(reason) => {
                let _ = writeln!(out, "  {reason}");
                self.render_notices(out);
                return;
            }
            AuditOutcome::Done { items, notes, .. } => (items, notes),
        };
        let flagged = self.flagged_keys();
        let unverified: Vec<&str> = items
            .iter()
            .filter(|i| matches!(i.status, AuditStatus::Unverified { .. }))
            .map(|i| i.entry.key.as_str())
            .filter(|k| !flagged.contains(k))
            .collect();
        let _ = writeln!(
            out,
            "  {} verified, {} unverified, {} flagged",
            items.len() - unverified.len() - flagged.len(),
            unverified.len(),
            flagged.len()
        );
        for (key, reason) in self.hallucinations() {
            let _ = writeln!(out, "  [ERROR] [{key}] {}", describe_finding(reason));
        }
        for w in self.wrong_dois() {
            let _ = writeln!(
                out,
                "  [ERROR] [{}] DOI {} belongs to another record; the registries give {}",
                w.key, w.declared, w.registered
            );
        }
        self.render_notices(out);
        if !unverified.is_empty() {
            let _ = writeln!(out, "  [WARN]  unverified: {}", list_keys(&unverified));
        }
        for note in notes {
            let _ = writeln!(out, "  Note: {note}");
        }
    }
}

/// Report lines for an entry's publisher update notices: an error when one
/// is serious (the work should not be cited as valid), else a note.
fn describe_notices(key: &str, check: &UpdateCheck) -> String {
    let notices: Vec<String> = check.notices().iter().map(|n| n.describe()).collect();
    let carried = check
        .carry_note()
        .map_or(String::new(), |n| format!(" ({n})"));
    let line = format!("[{key}] {}{carried}", notices.join("; "));
    if check.has_serious() {
        format!("  [ERROR] {line}; do not cite as valid work\n")
    } else {
        format!("  Note: {line}\n")
    }
}

fn describe_finding(reason: &HallucinationReason) -> String {
    match reason {
        HallucinationReason::FabricatedDOI { doi, status_code } => format!(
            "DOI {doi} does not resolve ({}); run 'dider clean audit' on the bibliography",
            audit::describe_doi_failure(*status_code)
        ),
        HallucinationReason::SemanticMismatch {
            identifier,
            resolved_title,
            ..
        } => format!("{identifier} resolves to a different work: \"{resolved_title}\""),
    }
}

#[cfg(test)]
#[path = "preflight_tests.rs"]
mod tests;
