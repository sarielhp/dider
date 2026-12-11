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
    if crate::latex_bib_extractor::has_thebibliography(tex_path)? {
        anyhow::bail!(
            "{} carries an embedded \\begin{{thebibliography}}; convert it first with 'dider latex extract' and cite from the resulting .bib",
            tex_path.display()
        );
    }
    let (bib_paths, explicit_bib) = resolve_bib_files(tex_path, args.bib)?;
    let documents = LatexParser::extract_document_files(tex_path)?;
    let output = args.output.map(PathBuf::from);
    if let Some(out) = &output {
        guard_output(out, &documents, &bib_paths)?;
    }

    let source = load_source_bibs(&bib_paths)?;
    let tex_files = documents.len();
    let cited = extract::effective_cited_keys(LatexParser::extract_citations(tex_path)?, &source);

    let citations = check(cited, &source, explicit_bib);
    let extracted = extract_minimal(&citations.cited, &source);
    let lint_name = output.as_ref().map_or_else(
        || "extracted bibliography".to_string(),
        |p| p.display().to_string(),
    );
    let lint = lint_extracted(&extracted, &lint_name)?;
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
    print!("{}", report.render());
    let failures = report.failures();
    if failures.is_empty() {
        Ok(())
    } else {
        anyhow::bail!("preflight failed: {}", failures.join(", "))
    }
}

/// The bibliography files preflight checks against, in priority order: an
/// explicit `-b` file, else the existing `.bib` files the document declares
/// in `\bibliography` / `\addbibresource`, else the configured `main_bib`
/// that `latex extract` reads. The bool marks a paper's own bibliography
/// (explicit or declared), whose unused entries are reported.
fn resolve_bib_files(tex_path: &Path, bib: Option<String>) -> anyhow::Result<(Vec<PathBuf>, bool)> {
    if let Some(bib) = bib {
        return Ok((vec![PathBuf::from(bib)], true));
    }
    let declared: Vec<PathBuf> = LatexParser::extract_bib_files(tex_path)?
        .into_iter()
        .filter(|p| p.is_file())
        .collect();
    if !declared.is_empty() {
        return Ok((declared, true));
    }
    let bib_path = check_citations::resolve_bib_path_with(None, extract::configured_source_bib)?;
    Ok((vec![PathBuf::from(bib_path)], false))
}

/// Loads the source bibliography: a single file exactly as
/// `crate::parser::load_bib_file` loads it, several files stacked by
/// `extract::load_sources` (each loaded with `load_bib_file`, entries in
/// order with the first key winning, headers merged) — never through the
/// duplicate-merging `Merger`, which would drop or fold entries.
fn load_source_bibs(paths: &[PathBuf]) -> anyhow::Result<BibDatabase> {
    anyhow::ensure!(!paths.is_empty(), "no bibliography file to check against");
    if paths.len() == 1 {
        return crate::parser::load_bib_file(&paths[0])
            .map_err(|e| anyhow::anyhow!("Failed to parse bib file: {:#}", e));
    }
    let sources: Vec<String> = paths
        .iter()
        .map(|p| p.to_string_lossy().into_owned())
        .collect();
    extract::load_sources(&sources)
        .map_err(|e| anyhow::anyhow!("Failed to parse bib file: {:#}", e))
}

/// The `latex check` citation check, plus unused entries of a paper's own
/// bibliography (`explicit_bib`).
pub(crate) fn check(cited: Vec<String>, source: &BibDatabase, explicit_bib: bool) -> Citations {
    let missing = check_citations::missing_keys(&cited, source);
    let unused = explicit_bib.then(|| {
        let needed: HashSet<String> = extract::dependency_keys(&cited, source, &BibDatabase::new())
            .into_iter()
            .collect();
        source
            .entries
            .iter()
            .filter(|e| !needed.contains(&e.key))
            .map(|e| e.key.clone())
            .collect()
    });
    Citations {
        cited,
        missing,
        unused,
    }
}

/// The `latex extract` minimal bibliography: cited entries, their parents,
/// the source preambles, and only the transitively referenced `@string`s
/// (every redefinition kept). No enrichment: preflight is read-only.
pub(crate) fn extract_minimal(cited: &[String], source: &BibDatabase) -> BibDatabase {
    let (mut db, _missing) = extract::collect_cited_entries(cited, source);
    db.macros = db.required_macros(&source.macros);
    db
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

fn same_file(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

/// Writes the extracted bibliography to `out` like `latex extract` (the
/// previous version saved to `<out>.bak`, atomic replace) and describes where it went.
fn write_output(out: Option<&Path>, db: &BibDatabase) -> anyhow::Result<String> {
    let Some(out) = out else {
        return Ok(format!(
            "not written; save it with -o FILE ('dider latex extract' would write {})",
            extract::LEGACY_DEFAULT_OUTPUT
        ));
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
        out.push_str(&format!(", ... ({} more)", keys.len() - MAX_LISTED_KEYS));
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
        let findings =
            self.hallucinations().count() + self.wrong_dois().len() + self.serious_notices().len();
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
            out.push_str(&format!("\nResult: FAIL ({})\n", failures.join(", ")));
        }
        out
    }

    fn render_citations(&self, out: &mut String) {
        let c = &self.citations;
        out.push_str("\n== Citations ==\n");
        out.push_str(&format!(
            "  {} cited key(s) in {} file(s); {} found in {}\n",
            c.cited.len(),
            self.tex_files,
            c.cited.len() - c.missing.len(),
            self.bib
        ));
        if !c.missing.is_empty() {
            out.push_str(&format!("  [ERROR] missing: {}\n", c.missing.join(", ")));
        }
        match &c.unused {
            Some(unused) if !unused.is_empty() => out.push_str(&format!(
                "  [WARN]  {} unused entr(ies): {}\n",
                unused.len(),
                list_keys(unused)
            )),
            Some(_) => out.push_str("  no unused entries\n"),
            None => out.push_str("  unused entries not reported for main_bib (pass -b)\n"),
        }
    }

    fn render_extracted(&self, out: &mut String) {
        let db = &self.extracted;
        out.push_str("\n== Extracted bibliography ==\n");
        out.push_str(&format!(
            "  {} entr(ies), {} @string(s), {} @preamble(s); {}\n",
            db.entries.len(),
            db.macros.len(),
            db.preambles.len(),
            self.destination
        ));
    }

    fn render_lint(&self, out: &mut String) {
        out.push_str("\n== Lint ==\n");
        if self.lint.errors.is_empty() && self.lint.warnings.is_empty() {
            out.push_str("  No issues found.\n");
        }
        for err in &self.lint.errors {
            out.push_str(&format!("  [ERROR] {err}\n"));
        }
        for warn in &self.lint.warnings {
            out.push_str(&format!("  [WARN]  {warn}\n"));
        }
    }

    fn render_audit(&self, out: &mut String) {
        out.push_str("\n== Registry audit ==\n");
        let (items, notes) = match &self.audit {
            AuditOutcome::Skipped(reason) => {
                out.push_str(&format!("  {reason}\n"));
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
        out.push_str(&format!(
            "  {} verified, {} unverified, {} flagged\n",
            items.len() - unverified.len() - flagged.len(),
            unverified.len(),
            flagged.len()
        ));
        for (key, reason) in self.hallucinations() {
            out.push_str(&format!("  [ERROR] [{key}] {}\n", describe_finding(reason)));
        }
        for w in self.wrong_dois() {
            out.push_str(&format!(
                "  [ERROR] [{}] DOI {} belongs to another record; the registries give {}\n",
                w.key, w.declared, w.registered
            ));
        }
        self.render_notices(out);
        if !unverified.is_empty() {
            out.push_str(&format!(
                "  [WARN]  unverified: {}\n",
                list_keys(&unverified)
            ));
        }
        for note in notes {
            out.push_str(&format!("  Note: {note}\n"));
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
            "DOI {doi} does not resolve ({}); run 'dider audit' on the bibliography",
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
