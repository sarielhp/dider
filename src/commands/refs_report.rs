use super::refs::{CitationStatus, ResolvedCitation};
use colored::Colorize;
use std::path::Path;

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
    let mut out = std::io::stdout().lock();
    print_audit_report_to(resolved, filename, has_paper, &mut out);
}

/// `print_audit_report` writing to `out` instead of stdout, so a run that
/// prints BibTeX to stdout (`-o -`) can keep the report off that stream.
pub(crate) fn print_audit_report_to(
    resolved: &[ResolvedCitation],
    filename: &str,
    has_paper: bool,
    out: &mut dyn std::io::Write,
) {
    let cited = cited_references(resolved, has_paper);
    let counts = AuditCounts::from_resolved(cited);
    let total = counts.total();

    let _ = writeln!(
        out,
        "\n{}",
        "--- Citation Integrity & AI Hallucination Report ---".bold()
    );
    let _ = writeln!(out, "File: {}", filename.cyan());
    let _ = writeln!(out, "Total Citations: {}", total);
    let _ = writeln!(
        out,
        "  {} Verified Canonical:   {:2} ({:5.1}%)",
        "✓".green(),
        counts.verified,
        counts.pct(counts.verified)
    );
    let _ = writeln!(
        out,
        "  {} Semantic DOI Mismatch: {:2} ({:5.1}%)",
        "⚠".yellow(),
        counts.mismatch,
        counts.pct(counts.mismatch)
    );
    let _ = writeln!(
        out,
        "  {} Bogus / Hallucinated:  {:2} ({:5.1}%)",
        "✗".red(),
        counts.bogus,
        counts.pct(counts.bogus)
    );
    if counts.unchecked > 0 {
        let _ = writeln!(
            out,
            "  {} Unchecked (offline / informal): {:2} ({:5.1}%)",
            "?".cyan(),
            counts.unchecked,
            counts.pct(counts.unchecked)
        );
    }

    print_flagged_anomalies(cited, out);
    print_audit_verdict(&counts, out);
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

fn print_audit_verdict(counts: &AuditCounts, out: &mut dyn std::io::Write) {
    let _ = writeln!(
        out,
        "{}",
        "----------------------------------------------------".bold()
    );
    let Some(unverified_pct) = counts.unverified_pct() else {
        let _ = writeln!(out, "Integrity Score: n/a (no registry checks performed)");
        let _ = writeln!(out, "Verdict: {}\n", counts.verdict().bold());
        return;
    };
    let _ = writeln!(out, "Integrity Score: {:.1}%", 100.0 - unverified_pct);
    let (risk_label, risk_color) = if unverified_pct <= 5.0 {
        ("LOW", "green")
    } else if unverified_pct <= 15.0 {
        ("MEDIUM", "yellow")
    } else {
        ("HIGH", "red")
    };
    let _ = writeln!(
        out,
        "Hallucination Risk: {} ({:.1}% of checked citations unverified or invalid)",
        risk_label.color(risk_color).bold(),
        unverified_pct
    );
    if counts.unchecked > 0 {
        let _ = writeln!(
            out,
            "Unchecked: {} citation(s) skipped (offline / informal) and excluded from the score.",
            counts.unchecked
        );
    }
    let _ = writeln!(out, "Verdict: {}\n", counts.verdict().bold());
}

fn print_flagged_anomalies(resolved: &[ResolvedCitation], out: &mut dyn std::io::Write) {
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

    let _ = writeln!(out, "\n{}", "Flagged Anomalies:".bold().yellow());
    for a in anomalies {
        let index_str = a.index.to_string();
        let label = a.parsed.label.as_deref().unwrap_or(&index_str);
        let title = a.parsed.title.as_deref().unwrap_or(&a.parsed.raw);
        let auth = a.parsed.authors.as_deref().unwrap_or("Unknown");
        let yr = a.parsed.year.as_deref().unwrap_or("n.d.");

        let _ = writeln!(out, "  [{}] \"{}\", {}, {}.", label.bold(), title, auth, yr);
        match &a.status {
            CitationStatus::SemanticMismatch {
                doi,
                resolved_title,
                resolved_venue,
                ..
            } => {
                let _ = writeln!(out, "       Cited DOI: {}", doi.cyan());
                let _ = writeln!(out, "       Issue: Mismatch! DOI resolves to:");
                let venue_str = resolved_venue.as_deref().unwrap_or("Unknown venue");
                let _ = writeln!(
                    out,
                    "              \"{}\", {}.",
                    resolved_title.yellow(),
                    venue_str
                );
            }
            CitationStatus::FabricatedDOI { doi, status_code } => {
                let _ = writeln!(out, "       Cited DOI: {}", doi.cyan());
                let code_str = status_code
                    .map_or_else(|| "unreachable".to_string(), |c| format!("HTTP {}", c));
                let _ = writeln!(out, "       Issue: Fabricated DOI ({code_str} on doi.org).");
            }
            CitationStatus::UnindexedOrHallucinated { .. } => {
                let _ = writeln!(
                    out,
                    "       Issue: Not found in CrossRef, DBLP, Semantic Scholar, or arXiv."
                );
            }
            _ => {}
        }
    }
}

/// Append one JSONL run record for a finished `refs` run. Takes the pipeline
/// summary (or the error message) by value so its fields move into the
/// record instead of being cloned out of a borrowed summary.
pub(crate) fn record_run_log(
    log_file: &str,
    pdf_file: &str,
    output: Option<&str>,
    summary: Option<RefsPipelineSummary>,
    error: Option<String>,
    duration_ms: u128,
) {
    let now = jiff::Timestamp::now().to_string();
    let stats = match summary {
        Some(summary) => {
            let total = summary.total_refs;
            let verified = summary.verified_refs;
            let unverified = total.saturating_sub(verified);
            let rate = if total > 0 {
                (verified as f64) / (total as f64)
            } else {
                0.0
            };
            let status = if total == 0 {
                "no_references".to_string()
            } else {
                "success".to_string()
            };
            RefsRunLog {
                timestamp: now,
                pdf: pdf_file.to_string(),
                paper_title: summary.paper_title,
                paper_doi: summary.paper_doi,
                paper_verified: summary.paper_verified,
                total_refs: total,
                verified_refs: verified,
                unverified_refs: unverified,
                verification_rate: rate,
                duration_ms,
                output_bib: summary.output_path,
                status,
                error: None,
            }
        }
        None => RefsRunLog {
            timestamp: now,
            pdf: pdf_file.to_string(),
            paper_title: None,
            paper_doi: None,
            paper_verified: false,
            total_refs: 0,
            verified_refs: 0,
            unverified_refs: 0,
            verification_rate: 0.0,
            duration_ms,
            output_bib: output.map(|s| s.to_string()),
            status: "error".to_string(),
            error,
        },
    };

    if let Err(e) = append_run_log(Path::new(log_file), &stats) {
        eprintln!("Warning: Failed to write to log file '{}': {}", log_file, e);
    }
}

pub(crate) fn append_run_log(log_path: &Path, stats: &RefsRunLog) -> anyhow::Result<()> {
    use std::io::Write;
    if let Some(parent) = log_path.parent()
        && !parent.as_os_str().is_empty()
    {
        let _ = std::fs::create_dir_all(parent);
    }
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log_path)?;
    let line = serde_json::to_string(stats)?;
    writeln!(file, "{}", line)?;
    Ok(())
}

#[cfg(test)]
#[path = "refs_report_tests.rs"]
mod tests;
