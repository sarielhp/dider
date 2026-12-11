//! Terminal report for `dider audit`: flagged anomalies, integrity score and
//! verdict. Child module of `commands::audit`; the data model lives there.

use super::{AuditStatus, AuditedItem, DOI_UNREACHABLE_REASON, HallucinationReason};
use colored::Colorize;
use std::path::Path;

pub(super) fn print_citation_integrity_report(
    audited: &[AuditedItem],
    bak_path: Option<&Path>,
    dest_msg: Option<&str>,
) {
    print_flagged_anomalies(audited);
    print_publisher_notices(audited);
    let total = audited.len();
    let verified = audited
        .iter()
        .filter(|a| matches!(a.status, AuditStatus::Verified { .. }))
        .count();
    let historical_unverified = audited
        .iter()
        .filter(|a| matches!(&a.status, AuditStatus::Unverified { reason } if reason.starts_with("HISTORICAL")))
        .count();
    let hallucinations = audited
        .iter()
        .filter(|a| matches!(a.status, AuditStatus::Hallucination(_)))
        .count();
    let modern_unverified = total.saturating_sub(verified + historical_unverified + hallucinations);

    let verified_pct = if total == 0 {
        100.0
    } else {
        (verified as f64 / total as f64) * 100.0
    };
    print_audit_verdict(
        verified_pct,
        historical_unverified,
        modern_unverified,
        hallucinations,
    );
    if let Some(bak) = bak_path {
        println!("Created safety backup copy at {}.", bak.display());
    }
    if let Some(msg) = dest_msg {
        println!("{msg}");
    }
}

fn print_flagged_anomalies(audited: &[AuditedItem]) {
    let anomalies: Vec<_> = audited
        .iter()
        .filter(|a| !matches!(a.status, AuditStatus::Verified { .. }))
        .collect();

    if anomalies.is_empty() {
        return;
    }

    println!("\n{}", "Flagged Anomalies:".bold().yellow());
    for a in anomalies {
        let key = &a.entry.key;
        let title = a
            .entry
            .fields
            .get("title")
            .map(|s| s.as_str())
            .unwrap_or("Untitled");
        let auth = a
            .entry
            .fields
            .get("author")
            .map(|s| s.as_str())
            .unwrap_or("Unknown");
        let yr = a
            .entry
            .fields
            .get("year")
            .map(|s| s.as_str())
            .unwrap_or("n.d.");

        println!("  [{}] \"{}\", {}, {}.", key.bold(), title, auth, yr);
        match &a.status {
            AuditStatus::Hallucination(HallucinationReason::SemanticMismatch {
                identifier,
                resolved_title,
                resolved_venue,
                ..
            }) => {
                println!("       Cited Identifier: {}", identifier.cyan());
                println!("       Issue: Mismatch! Identifier resolves to:");
                let venue_str = resolved_venue.as_deref().unwrap_or("Unknown venue");
                println!(
                    "              \"{}\", {}.",
                    resolved_title.yellow(),
                    venue_str
                );
            }
            AuditStatus::Hallucination(HallucinationReason::FabricatedDOI { doi, status_code }) => {
                println!("       Cited DOI: {}", doi.cyan());
                println!(
                    "       Issue: Fabricated DOI ({}).",
                    super::describe_doi_failure(*status_code)
                );
            }
            AuditStatus::Unverified { reason } => {
                if reason.starts_with("HISTORICAL") {
                    println!(
                        "       Issue: Historical work (<1950) not found in digital archives (Gallica, NUMDAM, Wikipedia, OpenLibrary)."
                    );
                } else if reason == DOI_UNREACHABLE_REASON {
                    println!(
                        "       Issue: doi.org could not be reached (offline, timeout, or rate limited); DOI left unchanged, re-run online."
                    );
                } else {
                    println!("       Issue: Not found in Crossref, DBLP, arXiv, or OpenAlex.");
                }
            }
            _ => {}
        }
    }
}

/// Dedicated section for publisher update notices (Crossref, including the
/// Retraction Watch data): entries with serious notices first.
fn print_publisher_notices(audited: &[AuditedItem]) {
    let mut flagged: Vec<&AuditedItem> = audited
        .iter()
        .filter(|a| !a.updates.notices().is_empty())
        .collect();
    let unavailable = super::updates::unavailable_summary(audited);
    if flagged.is_empty() && unavailable.is_none() {
        return;
    }
    flagged.sort_by_key(|a| (!a.updates.has_serious(), a.entry.key.to_lowercase()));

    println!(
        "\n{}",
        "Publisher Update Notices (Crossref / Retraction Watch):"
            .bold()
            .yellow()
    );
    for a in &flagged {
        let title = a
            .entry
            .fields
            .get("title")
            .map_or("Untitled", |s| s.as_str());
        let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
        let yr = a.entry.fields.get("year").map_or("n.d.", |s| s.as_str());
        println!("  [{}] \"{}\", {}.", a.entry.key.bold(), title, yr);
        for n in a.updates.notices() {
            let text = n.describe();
            if n.is_serious() {
                println!("       {}", text.red().bold());
            } else {
                println!("       {}", text.yellow());
            }
        }
        if let Some(note) = a.updates.carry_note() {
            println!("       ({note})");
        }
    }
    if !flagged.is_empty() {
        let serious = flagged.iter().filter(|a| a.updates.has_serious()).count();
        println!(
            "  {} serious (retraction, withdrawal, expression of concern); {} informational only.",
            serious,
            flagged.len() - serious
        );
    }
    if let Some(line) = unavailable {
        println!("  {}", line.yellow());
    }
}

fn print_audit_verdict(
    verified_pct: f64,
    historical_unverified: usize,
    modern_unverified: usize,
    hallucinations: usize,
) {
    println!(
        "{}",
        "----------------------------------------------------".bold()
    );
    println!("Integrity Score: {:.1}%", verified_pct);
    if historical_unverified > 0 {
        println!(
            "Historical Works (<1950): {} unindexed in modern registries (digital archive review recommended)",
            historical_unverified
        );
    }
    let suspicious_count = modern_unverified + hallucinations;
    let (risk_label, risk_color) = if suspicious_count == 0 {
        ("LOW", "green")
    } else if hallucinations == 0 && modern_unverified <= 2 {
        ("MEDIUM", "yellow")
    } else {
        ("HIGH", "red")
    };
    let unverified_pct = 100.0 - verified_pct;
    println!(
        "Hallucination Risk: {} ({:.1}% unverified or invalid)",
        risk_label.color(risk_color).bold(),
        unverified_pct
    );

    let verdict = if hallucinations > 0 || modern_unverified > 3 {
        "Strong evidence of unvetted LLM reference generation."
    } else if modern_unverified > 0 {
        "Moderate anomaly rate. Verify unindexed citations manually."
    } else if historical_unverified > 0 {
        "All modern citations verified; classical works require digital archive consultation."
    } else {
        "Citations appear authentic and registry-verified."
    };
    println!("Verdict: {}\n", verdict.bold());
}
