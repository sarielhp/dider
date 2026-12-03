use super::refs::{CitationStatus, ResolvedCitation};
use colored::Colorize;

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct RefsRunLog {
    pub timestamp: String,
    pub pdf: String,
    pub paper_title: Option<String>,
    pub paper_doi: Option<String>,
    pub paper_verified: bool,
    pub total_refs: usize,
    pub verified_refs: usize,
    pub unverified_refs: usize,
    pub verification_rate: f64,
    pub duration_ms: u128,
    pub output_bib: Option<String>,
    pub status: String,
    pub error: Option<String>,
}

#[derive(Debug, Clone)]
pub struct RefsPipelineSummary {
    pub paper_title: Option<String>,
    pub paper_doi: Option<String>,
    pub paper_verified: bool,
    pub total_refs: usize,
    pub verified_refs: usize,
    pub output_path: Option<String>,
}

impl RefsPipelineSummary {
    pub fn empty() -> Self {
        Self {
            paper_title: None,
            paper_doi: None,
            paper_verified: false,
            total_refs: 0,
            verified_refs: 0,
            output_path: None,
        }
    }
}

/// The cited references of a run: when the paper's own metadata entry was
/// prepended at index 0 it is not a citation and is excluded.
pub(crate) fn cited_references(
    resolved: &[ResolvedCitation],
    has_paper: bool,
) -> &[ResolvedCitation] {
    if has_paper && !resolved.is_empty() {
        &resolved[1..]
    } else {
        resolved
    }
}

pub fn print_audit_report(resolved: &[ResolvedCitation], filename: &str, has_paper: bool) {
    let cited = cited_references(resolved, has_paper);
    let counts = AuditCounts::from_resolved(cited);
    let total = counts.total();

    println!(
        "\n{}",
        "--- Citation Integrity & AI Hallucination Report ---".bold()
    );
    println!("File: {}", filename.cyan());
    println!("Total Citations: {}", total);
    println!(
        "  {} Verified Canonical:   {:2} ({:5.1}%)",
        "✓".green(),
        counts.verified,
        counts.pct(counts.verified)
    );
    println!(
        "  {} Semantic DOI Mismatch: {:2} ({:5.1}%)",
        "⚠".yellow(),
        counts.mismatch,
        counts.pct(counts.mismatch)
    );
    println!(
        "  {} Bogus / Hallucinated:  {:2} ({:5.1}%)",
        "✗".red(),
        counts.bogus,
        counts.pct(counts.bogus)
    );
    if counts.unchecked > 0 {
        println!(
            "  {} Unchecked (offline / informal): {:2} ({:5.1}%)",
            "?".cyan(),
            counts.unchecked,
            counts.pct(counts.unchecked)
        );
    }

    print_flagged_anomalies(cited);
    print_audit_verdict(&counts);
}

/// Citation tallies for the audit report. `unchecked` holds entries that were
/// never compared against a registry (offline fallbacks, informal working
/// papers); they are neither verified nor evidence of hallucination.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct AuditCounts {
    pub verified: usize,
    pub mismatch: usize,
    pub bogus: usize,
    pub unchecked: usize,
}

impl AuditCounts {
    pub(crate) fn from_resolved(resolved: &[ResolvedCitation]) -> Self {
        let mut counts = Self::default();
        for r in resolved {
            match &r.status {
                CitationStatus::VerifiedCanonical { .. } => counts.verified += 1,
                CitationStatus::InformalWorkingPaper { .. } | CitationStatus::OfflineFallback => {
                    counts.unchecked += 1
                }
                CitationStatus::SemanticMismatch { .. } => counts.mismatch += 1,
                CitationStatus::FabricatedDOI { .. }
                | CitationStatus::UnindexedOrHallucinated { .. } => counts.bogus += 1,
            }
        }
        counts
    }

    pub(crate) fn total(&self) -> usize {
        self.verified + self.mismatch + self.bogus + self.unchecked
    }

    fn checked(&self) -> usize {
        self.verified + self.mismatch + self.bogus
    }

    fn pct(&self, n: usize) -> f64 {
        let total = self.total();
        if total == 0 {
            0.0
        } else {
            (n as f64 / total as f64) * 100.0
        }
    }

    /// Share of registry-checked citations that failed, in percent. `None`
    /// when nothing was checked, so no integrity verdict can be issued.
    pub(crate) fn unverified_pct(&self) -> Option<f64> {
        let checked = self.checked();
        if checked == 0 {
            None
        } else {
            Some(((self.mismatch + self.bogus) as f64 / checked as f64) * 100.0)
        }
    }

    pub(crate) fn verdict(&self) -> String {
        match self.unverified_pct() {
            None => format!(
                "offline – not verified ({} citation(s) were not checked against any registry).",
                self.unchecked
            ),
            Some(p) if p > 15.0 => "Strong evidence of unvetted LLM reference generation.".into(),
            Some(p) if p > 5.0 => {
                "Moderate anomaly rate. Verify unindexed citations manually.".into()
            }
            Some(_) => "Citations appear authentic and registry-verified.".into(),
        }
    }
}

fn print_audit_verdict(counts: &AuditCounts) {
    println!(
        "{}",
        "----------------------------------------------------".bold()
    );
    let Some(unverified_pct) = counts.unverified_pct() else {
        println!("Integrity Score: n/a (no registry checks performed)");
        println!("Verdict: {}\n", counts.verdict().bold());
        return;
    };
    println!("Integrity Score: {:.1}%", 100.0 - unverified_pct);
    let (risk_label, risk_color) = if unverified_pct <= 5.0 {
        ("LOW", "green")
    } else if unverified_pct <= 15.0 {
        ("MEDIUM", "yellow")
    } else {
        ("HIGH", "red")
    };
    println!(
        "Hallucination Risk: {} ({:.1}% of checked citations unverified or invalid)",
        risk_label.color(risk_color).bold(),
        unverified_pct
    );
    if counts.unchecked > 0 {
        println!(
            "Unchecked: {} citation(s) skipped (offline / informal) and excluded from the score.",
            counts.unchecked
        );
    }
    println!("Verdict: {}\n", counts.verdict().bold());
}

fn print_flagged_anomalies(resolved: &[ResolvedCitation]) {
    let anomalies: Vec<_> = resolved
        .iter()
        .filter(|r| {
            !matches!(
                r.status,
                CitationStatus::VerifiedCanonical { .. }
                    | CitationStatus::InformalWorkingPaper { .. }
                    | CitationStatus::OfflineFallback
            )
        })
        .collect();

    if anomalies.is_empty() {
        return;
    }

    println!("\n{}", "Flagged Anomalies:".bold().yellow());
    for a in anomalies {
        let label = a
            .parsed
            .label
            .clone()
            .unwrap_or_else(|| a.index.to_string());
        let title = a.parsed.title.as_deref().unwrap_or(&a.parsed.raw);
        let auth = a.parsed.authors.as_deref().unwrap_or("Unknown");
        let yr = a.parsed.year.as_deref().unwrap_or("n.d.");

        println!("  [{}] \"{}\", {}, {}.", label.bold(), title, auth, yr);
        match &a.status {
            CitationStatus::SemanticMismatch {
                doi,
                resolved_title,
                resolved_venue,
                ..
            } => {
                println!("       Cited DOI: {}", doi.cyan());
                println!("       Issue: Mismatch! DOI resolves to:");
                let venue_str = resolved_venue.as_deref().unwrap_or("Unknown venue");
                println!(
                    "              \"{}\", {}.",
                    resolved_title.yellow(),
                    venue_str
                );
            }
            CitationStatus::FabricatedDOI { doi, status_code } => {
                println!("       Cited DOI: {}", doi.cyan());
                let code_str = status_code
                    .map(|c| format!("HTTP {}", c))
                    .unwrap_or_else(|| "unreachable".to_string());
                println!("       Issue: Fabricated DOI ({code_str} on doi.org).");
            }
            CitationStatus::UnindexedOrHallucinated { .. } => {
                println!("       Issue: Not found in CrossRef, DBLP, Semantic Scholar, or arXiv.");
            }
            _ => {}
        }
    }
}
