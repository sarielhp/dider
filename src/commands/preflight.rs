//! `dider latex preflight`: one read-only pre-submission check of a paper.
//!
//! Chains the existing building blocks — the `latex check` citation check,
//! the `latex extract` minimal bibliography, the `bibfile lint` rules, and
//! the `dider audit` registry verification — into one sectioned report with
//! a final PASS/FAIL line. The `.tex` sources and the bibliography read are
//! never modified; the extracted bibliography is written only with `-o`.

use crate::commands::audit::{AuditStatus, AuditedItem, HallucinationReason};
use crate::commands::{audit, check_citations, extract, lint};
use crate::enricher::DoiCache;
use crate::latex_parser::LatexParser;
use crate::linter::LintResult;
use crate::models::BibDatabase;
use clap::Args;
use std::collections::HashSet;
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
        long_help = "Bibliography file to check against (overrides main_bib)"
    )]
    pub bib: Option<String>,

    #[arg(
        short = 'o',
        long = "output",
        help = "Write the extracted .bib to this file",
        long_help = "Write the extracted minimal .bib to this file (an existing file is backed up to <file>.bak); without -o nothing is written"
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
        notes: Vec<String>,
    },
}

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
    let explicit_bib = args.bib.is_some();
    let bib_path = check_citations::resolve_bib_path(args.bib)?;
    let output = args.output.map(PathBuf::from);
    if let Some(out) = &output {
        guard_output(out, tex_path, Path::new(&bib_path))?;
    }

    let source = crate::parser::load_bib_file(&bib_path)
        .map_err(|e| anyhow::anyhow!("Failed to parse bib file: {:#}", e))?;
    let tex_files = LatexParser::extract_document_files(tex_path)?.len();
    let cited = LatexParser::extract_keys(tex_path)?;

    let citations = check(cited, &source, explicit_bib);
    let extracted = extract_minimal(&citations.cited, &source);
    let lint_name = output.as_ref().map_or_else(
        || "extracted bibliography".to_string(),
        |p| p.display().to_string(),
    );
    let lint = lint_extracted(&extracted, &lint_name)?;
    let destination = write_output(output.as_deref(), &extracted)?;
    let audit = match audit_skip_reason(args.no_audit, extracted.entries.len()) {
        Some(reason) => AuditOutcome::Skipped(reason),
        None => run_registry_audit(&extracted).await,
    };

    let report = Report {
        tex: args.file,
        tex_files,
        bib: bib_path,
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

/// Refuses an `-o` target that would overwrite the document, the
/// bibliography being read, or a configured protected bibliography.
pub(crate) fn guard_output(out: &Path, tex: &Path, bib: &Path) -> anyhow::Result<()> {
    if extract::is_target_main_bib(out)? {
        anyhow::bail!(
            "Refusing to overwrite the configured main bibliography: {}",
            out.display()
        );
    }
    for (input, what) in [(tex, "LaTeX document"), (bib, "source bibliography")] {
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

/// Writes the extracted bibliography to `out` like `latex extract` (backup
/// of a non-empty previous file, atomic replace) and describes where it went.
fn write_output(out: Option<&Path>, db: &BibDatabase) -> anyhow::Result<String> {
    let Some(out) = out else {
        return Ok(format!(
            "not written; save it with -o FILE ('dider latex extract' would write {})",
            extract::LEGACY_DEFAULT_OUTPUT
        ));
    };
    extract::backup_before_overwrite(out)?;
    extract::write_target_db(out, db)?;
    Ok(format!(
        "written to {}",
        crate::fs_utils::format_display_path(out)
    ))
}

/// Why the registry audit does not run, if it does not.
pub(crate) fn audit_skip_reason(no_audit: bool, entries: usize) -> Option<String> {
    if no_audit {
        Some("skipped (--no-audit)".to_string())
    } else if !crate::transport::current_policy().can_request_online() {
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
    audit_entries(&db.entries, client, sources, &DoiCache::new()).await
}

/// The `dider audit` registry verification of `entries`, read-only: the
/// verdicts are reported, nothing is stamped or rewritten.
pub(crate) async fn audit_entries(
    entries: &[crate::models::BibEntry],
    client: Arc<reqwest::Client>,
    sources: Arc<Vec<String>>,
    doi_cache: &DoiCache,
) -> AuditOutcome {
    let items =
        match audit::verify_all_entries(entries, client, sources, AUDIT_THREADS, doi_cache).await {
            Ok(items) => items,
            Err(e) => return AuditOutcome::Skipped(format!("not completed ({e:#})")),
        };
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
    AuditOutcome::Done { items, notes }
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
        let flagged = self.hallucinations().count();
        if flagged > 0 {
            out.push(format!("{flagged} audit finding(s)"));
        }
        out
    }

    fn hallucinations(&self) -> impl Iterator<Item = (&str, &HallucinationReason)> {
        let items: &[AuditedItem] = match &self.audit {
            AuditOutcome::Done { items, .. } => items,
            AuditOutcome::Skipped(_) => &[],
        };
        items.iter().filter_map(|i| match &i.status {
            AuditStatus::Hallucination(r) => Some((i.entry.key.as_str(), r)),
            _ => None,
        })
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
                unused.join(", ")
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
                return;
            }
            AuditOutcome::Done { items, notes } => (items, notes),
        };
        let unverified: Vec<&str> = items
            .iter()
            .filter(|i| matches!(i.status, AuditStatus::Unverified { .. }))
            .map(|i| i.entry.key.as_str())
            .collect();
        let flagged = self.hallucinations().count();
        out.push_str(&format!(
            "  {} verified, {} unverified, {} flagged\n",
            items.len() - unverified.len() - flagged,
            unverified.len(),
            flagged
        ));
        for (key, reason) in self.hallucinations() {
            out.push_str(&format!("  [ERROR] [{key}] {}\n", describe_finding(reason)));
        }
        if !unverified.is_empty() {
            out.push_str(&format!(
                "  [WARN]  unverified: {}\n",
                unverified.join(", ")
            ));
        }
        for note in notes {
            out.push_str(&format!("  Note: {note}\n"));
        }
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
