//! Report for `dider audit`: flagged anomalies, integrity score and verdict,
//! rendered either as terminal text or as one `--json` document. Child
//! module of `commands::audit`; the data model lives there.

use super::updates::UpdateCheck;
use super::{
    ARXIV_ID_NOT_FOUND_REASON, ARXIV_UNREACHABLE_REASON, AuditArgs, AuditStatus, AuditedItem,
    DOI_UNREACHABLE_REASON, HallucinationReason, INSUFFICIENT_EVIDENCE_REASON,
};
use crate::resolvers::crossref_updates::UpdateRelation;
use colored::Colorize;
use std::path::PathBuf;

/// Everything one audit run produced: the rewritten bibliography text, the
/// per-entry verdicts, and the duplicates collapsed before verification.
pub(super) struct AuditOutcome {
    pub content: String,
    pub items: Vec<AuditedItem>,
    pub dedup: crate::dedup::DedupReport,
}

/// Where the audited bibliography went.
pub(super) enum Destination {
    DryRun,
    AlreadyAudited,
    Output {
        path: String,
        backup: Option<PathBuf>,
    },
    InPlace {
        backup: Option<PathBuf>,
    },
}

/// Counts, integrity score, risk level and verdict of one audit. Both the
/// text report and the JSON document are rendered from this.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub(super) struct AuditSummary {
    pub total: usize,
    pub verified: usize,
    /// Unverified works before 1950 (reason starts with `HISTORICAL`).
    pub historical_unverified: usize,
    pub modern_unverified: usize,
    pub hallucinations: usize,
    /// Audited items with at least one serious publisher notice
    /// (retraction, withdrawal, expression of concern, ...).
    pub serious_notices: usize,
    /// Percentage of verified entries, 0-100 (100 for an empty file).
    pub integrity_score: f64,
    /// `LOW`, `MEDIUM` or `HIGH`.
    pub risk: &'static str,
    pub verdict: &'static str,
}

impl AuditSummary {
    pub(super) fn from_items(audited: &[AuditedItem]) -> Self {
        let total = audited.len();
        let count = |pred: &dyn Fn(&AuditStatus) -> bool| {
            audited.iter().filter(|a| pred(&a.status)).count()
        };
        let verified = count(&|s| matches!(s, AuditStatus::Verified { .. }));
        let historical_unverified = count(
            &|s| matches!(s, AuditStatus::Unverified { reason } if reason.starts_with("HISTORICAL")),
        );
        let hallucinations = count(&|s| matches!(s, AuditStatus::Hallucination(_)));
        let modern_unverified =
            total.saturating_sub(verified + historical_unverified + hallucinations);
        let serious_notices = audited.iter().filter(|a| a.updates.has_serious()).count();
        let integrity_score = if total == 0 {
            100.0
        } else {
            (verified as f64 / total as f64) * 100.0
        };
        Self {
            total,
            verified,
            historical_unverified,
            modern_unverified,
            hallucinations,
            serious_notices,
            integrity_score,
            risk: risk_label(hallucinations, modern_unverified, serious_notices),
            verdict: verdict_text(
                hallucinations,
                modern_unverified,
                historical_unverified,
                serious_notices,
            ),
        }
    }

    pub(super) fn passed(&self) -> bool {
        self.hallucinations == 0 && self.modern_unverified == 0 && self.serious_notices == 0
    }

    pub(super) fn fail_reasons(&self) -> Vec<String> {
        let mut reasons = Vec::new();
        if self.hallucinations > 0 {
            let noun = if self.hallucinations == 1 {
                "hallucination"
            } else {
                "hallucinations"
            };
            reasons.push(format!("{} {noun}", self.hallucinations));
        }
        if self.modern_unverified > 0 {
            reasons.push(format!("{} unverified", self.modern_unverified));
        }
        if self.serious_notices > 0 {
            let noun = if self.serious_notices == 1 {
                "serious notice"
            } else {
                "serious notices"
            };
            reasons.push(format!("{} {noun}", self.serious_notices));
        }
        reasons
    }

    pub(super) fn pass_fail_headline(&self) -> String {
        if self.passed() {
            if self.historical_unverified > 0 {
                format!(
                    "PASSED · {}/{} verified ({} historical)",
                    self.verified, self.total, self.historical_unverified
                )
            } else {
                format!("PASSED · {}/{} verified", self.verified, self.total)
            }
        } else {
            format!("FAIL · {}", self.fail_reasons().join(", "))
        }
    }
}

fn risk_label(
    hallucinations: usize,
    modern_unverified: usize,
    serious_notices: usize,
) -> &'static str {
    if hallucinations > 0 || modern_unverified > 2 {
        "HIGH"
    } else if modern_unverified > 0 || serious_notices > 0 {
        "MEDIUM"
    } else {
        "LOW"
    }
}

fn verdict_text(
    hallucinations: usize,
    modern: usize,
    historical: usize,
    serious_notices: usize,
) -> &'static str {
    if hallucinations > 0 || modern > 3 {
        "Strong evidence of unvetted LLM reference generation."
    } else if modern > 0 {
        "Moderate anomaly rate. Verify unindexed citations manually."
    } else if serious_notices > 0 {
        "Citations are authentic, but some cite retracted or withdrawn work; \
         see the publisher notices section."
    } else if historical > 0 {
        "All modern citations verified; classical works require digital archive consultation."
    } else {
        "Citations appear authentic and registry-verified."
    }
}

/// Prints the report for a finished audit: the `--json` document when
/// requested, the terminal text otherwise. The bibliography is already
/// written; this never touches it.
pub(super) fn emit_report(
    args: &AuditArgs,
    outcome: &AuditOutcome,
    destination: &Destination,
) -> anyhow::Result<()> {
    if args.json {
        if let Some(note) = cached_audit_note(&outcome.items) {
            eprintln!("{note}");
        }
        return crate::ui::print_json(&build_json_report(args, outcome, destination));
    }
    let (backup, message) = match destination {
        Destination::DryRun => (None, "[Dry run: no files modified]".to_string()),
        Destination::AlreadyAudited => (
            None,
            "Already audited (no changes; pass --reset to re-audit).".to_string(),
        ),
        Destination::Output { path, backup } => (
            backup.as_deref(),
            format!("Audited bibliography written to {path}."),
        ),
        Destination::InPlace { backup } => (
            backup.as_deref(),
            format!("Saved audited bibliography in place to {}.", args.file),
        ),
    };
    print_citation_integrity_report(&outcome.items, backup, &message);
    Ok(())
}

fn cached_audit_note(audited: &[AuditedItem]) -> Option<String> {
    let cached = audited.iter().filter(|a| a.cached_audit).count();
    if cached == 0 {
        return None;
    }
    if cached == audited.len() {
        Some(format!(
            "All {cached} entry(ies) were already audited (pass --reset to re-audit from scratch)."
        ))
    } else {
        Some(format!(
            "Reused prior audit for {cached} of {} entry(ies) (pass --reset to re-audit all).",
            audited.len()
        ))
    }
}

/// The `dider audit --json` document. Field names are part of the CLI
/// contract documented in docs/guide.md.
#[derive(serde::Serialize)]
pub(super) struct AuditJson<'a> {
    pub file: &'a str,
    /// `dry_run`, `output` or `in_place`.
    pub mode: &'static str,
    /// Path the audited bibliography was written to; null for a dry run.
    pub written_to: Option<String>,
    /// Backup copy created by this run, if any.
    pub backup: Option<String>,
    pub summary: AuditSummary,
    pub duplicates: &'a crate::dedup::DedupReport,
    /// Verified DOIs whose Crossref update-notice lookup failed this run.
    pub updates_unavailable: usize,
    pub entries: Vec<AuditEntryJson<'a>>,
}

/// One audited entry: identity fields plus its [`AuditStatus`], flattened
/// (`status` is `verified`, `unverified` or `hallucination`).
#[derive(serde::Serialize)]
pub(super) struct AuditEntryJson<'a> {
    pub key: &'a str,
    pub entry_type: &'a str,
    pub title: Option<&'a str>,
    #[serde(flatten)]
    pub status: &'a AuditStatus,
    /// Publisher update notices (Crossref / Retraction Watch).
    pub updates: UpdatesJson,
}

/// Publisher update notices of one entry; `check` is `checked`, `carried`,
/// `unavailable` or `not_checked` (see [`UpdateCheck`]).
#[derive(serde::Serialize)]
pub(super) struct UpdatesJson {
    pub check: &'static str,
    pub notices: Vec<NoticeJson>,
}

/// One notice: `kind` is the lower-case Crossref type (`retraction`, ...),
/// `relation` is `updated_by` or `notice_for`.
#[derive(serde::Serialize)]
pub(super) struct NoticeJson {
    pub kind: String,
    pub serious: bool,
    pub relation: &'static str,
    pub doi: Option<String>,
    pub date: Option<String>,
    pub sources: Vec<String>,
}

fn updates_json(check: &UpdateCheck) -> UpdatesJson {
    let label = match check {
        UpdateCheck::NotChecked => "not_checked",
        UpdateCheck::Checked(_) => "checked",
        UpdateCheck::Carried(_) => "carried",
        UpdateCheck::Unavailable(_) => "unavailable",
    };
    let notices = check
        .notices()
        .iter()
        .map(|n| NoticeJson {
            kind: n.kind.token().to_ascii_lowercase(),
            serious: n.is_serious(),
            relation: match n.relation {
                UpdateRelation::UpdatedBy => "updated_by",
                UpdateRelation::NoticeFor => "notice_for",
            },
            doi: n.doi.clone(),
            date: n.date.clone(),
            sources: n.sources.clone(),
        })
        .collect();
    UpdatesJson {
        check: label,
        notices,
    }
}

pub(super) fn build_json_report<'a>(
    args: &'a AuditArgs,
    outcome: &'a AuditOutcome,
    destination: &Destination,
) -> AuditJson<'a> {
    let (mode, written_to, backup) = match destination {
        Destination::DryRun => ("dry_run", None, None),
        Destination::AlreadyAudited => ("in_place", None, None),
        Destination::Output { path, backup } => (
            "output",
            Some(path.clone()),
            backup.as_ref().map(|b| b.display().to_string()),
        ),
        Destination::InPlace { backup } => (
            "in_place",
            Some(args.file.clone()),
            backup.as_ref().map(|b| b.display().to_string()),
        ),
    };
    let entries = outcome
        .items
        .iter()
        .map(|item| AuditEntryJson {
            key: &item.entry.key,
            entry_type: &item.entry.entry_type,
            title: item.entry.fields.get("title").map(String::as_str),
            status: &item.status,
            updates: updates_json(&item.updates),
        })
        .collect();
    AuditJson {
        file: &args.file,
        mode,
        written_to,
        backup,
        summary: AuditSummary::from_items(&outcome.items),
        duplicates: &outcome.dedup,
        updates_unavailable: outcome
            .items
            .iter()
            .filter(|a| a.updates.lookup_failed())
            .count(),
        entries,
    }
}

fn print_citation_integrity_report(
    audited: &[AuditedItem],
    bak_path: Option<&std::path::Path>,
    dest_msg: &str,
) {
    print_flagged_anomalies(audited);
    print_publisher_notices(audited);
    print_audit_verdict(&AuditSummary::from_items(audited));
    if let Some(note) = cached_audit_note(audited) {
        println!("{note}");
    }
    if let Some(bak) = bak_path {
        println!("Created safety backup copy at {}.", bak.display());
    }
    println!("{dest_msg}");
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
            .map_or("Untitled", |s| s.as_str());
        let auth = a
            .entry
            .fields
            .get("author")
            .map_or("Unknown", |s| s.as_str());
        let yr = a.entry.fields.get("year").map_or("n.d.", |s| s.as_str());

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
                } else if reason == ARXIV_UNREACHABLE_REASON {
                    println!(
                        "       Issue: arXiv could not be reached (offline, timeout, or rate limited); eprint left unchanged, re-run online."
                    );
                } else if reason == ARXIV_ID_NOT_FOUND_REASON {
                    println!(
                        "       Issue: Declared arXiv ID was not found in arXiv or doi.org, although the title/author match a real work; check the eprint ID."
                    );
                } else if reason == INSUFFICIENT_EVIDENCE_REASON {
                    println!(
                        "       Issue: Insufficient bibliographic evidence to verify this identifier (missing title); identifier left unchanged."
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

fn print_audit_verdict(summary: &AuditSummary) {
    println!(
        "{}",
        "----------------------------------------------------".bold()
    );
    println!("Integrity Score: {:.1}%", summary.integrity_score);
    if summary.serious_notices > 0 {
        println!("Publisher notices (serious): {}", summary.serious_notices);
    }
    if summary.historical_unverified > 0 {
        println!(
            "Historical Works (<1950): {} unindexed in modern registries (digital archive review recommended)",
            summary.historical_unverified
        );
    }
    let risk_color = match summary.risk {
        "LOW" => "green",
        "MEDIUM" => "yellow",
        _ => "red",
    };
    let unverified_pct = 100.0 - summary.integrity_score;
    println!(
        "Hallucination Risk: {} ({:.1}% unverified or invalid)",
        summary.risk.color(risk_color).bold(),
        unverified_pct
    );
    println!("Verdict: {}", summary.verdict.bold());
    if summary.passed() {
        println!(
            "Audit Result: {}",
            summary.pass_fail_headline().green().bold()
        );
    } else {
        println!(
            "Audit Result: {}",
            summary.pass_fail_headline().red().bold()
        );
    }
    println!();
}

/// Saves a content-hashed audit summary under `$XDG_CACHE_HOME/dider/reports/`.
pub(super) fn save_audit_report(
    args: &AuditArgs,
    target_path: &std::path::Path,
    outcome: &AuditOutcome,
    destination: &Destination,
) {
    use crate::report_cache::{CachedReport, ReportStatus, fingerprint_file, save_report};

    let summary = AuditSummary::from_items(&outcome.items);
    let status = if summary.passed() {
        ReportStatus::Passed
    } else {
        ReportStatus::Failed
    };
    let headline = summary.pass_fail_headline();
    let command = if args.in_place {
        format!("dider clean audit {} -i", args.file)
    } else if let Some(out) = &args.output {
        format!("dider clean audit {} -o {out}", args.file)
    } else {
        format!("dider clean audit {}", args.file)
    };
    let lines = build_cached_summary_lines(&outcome.items, &summary, &outcome.dedup, destination);

    if let Some(fp) = fingerprint_file(target_path) {
        save_report(&CachedReport::new(
            "clean_audit",
            target_path,
            status,
            headline.clone(),
            command.clone(),
            vec![fp],
            lines.clone(),
        ));
    }
    if let Destination::Output { path, .. } = destination {
        let out_path = std::path::Path::new(path);
        let distinct = out_path.canonicalize().ok() != target_path.canonicalize().ok();
        if distinct && let Some(fp) = fingerprint_file(out_path) {
            save_report(&CachedReport::new(
                "clean_audit",
                out_path,
                status,
                headline,
                command,
                vec![fp],
                lines,
            ));
        }
    }
}

fn build_cached_summary_lines(
    audited: &[AuditedItem],
    summary: &AuditSummary,
    dedup: &crate::dedup::DedupReport,
    destination: &Destination,
) -> Vec<String> {
    let mut lines = vec![
        format!("Integrity Score: {:.1}%", summary.integrity_score),
        format!("Hallucination Risk: {}", summary.risk),
        format!("Verdict: {}", summary.verdict),
        format!(
            "Counts: {} total, {} verified, {} historical (<1950), {} modern unverified, {} hallucination(s), {} serious notice(s)",
            summary.total,
            summary.verified,
            summary.historical_unverified,
            summary.modern_unverified,
            summary.hallucinations,
            summary.serious_notices
        ),
    ];
    let cached = audited.iter().filter(|a| a.cached_audit).count();
    if cached > 0 {
        lines.push(format!("Reused prior audit stamps: {cached}"));
    }
    if !dedup.removed.is_empty() {
        lines.push(format!("Duplicates collapsed: {}", dedup.removed.len()));
    }
    lines.push(match destination {
        Destination::DryRun => "Destination: dry run (no files modified)".to_string(),
        Destination::AlreadyAudited => {
            "Destination: already audited (no changes written)".to_string()
        }
        Destination::Output { path, .. } => format!("Destination: written to {path}"),
        Destination::InPlace { .. } => "Destination: saved in place".to_string(),
    });
    append_cached_detail_lines(audited, &mut lines);
    lines
}

fn append_cached_detail_lines(audited: &[AuditedItem], lines: &mut Vec<String>) {
    let hallucinations: Vec<&AuditedItem> = audited
        .iter()
        .filter(|a| matches!(a.status, AuditStatus::Hallucination(_)))
        .collect();
    if !hallucinations.is_empty() {
        lines.push(String::new());
        lines.push("Hallucinations:".to_string());
        for a in hallucinations {
            let reason = match &a.status {
                AuditStatus::Hallucination(HallucinationReason::FabricatedDOI {
                    doi,
                    status_code,
                }) => {
                    format!(
                        "fabricated DOI {doi} ({})",
                        super::describe_doi_failure(*status_code)
                    )
                }
                AuditStatus::Hallucination(HallucinationReason::SemanticMismatch {
                    identifier,
                    resolved_title,
                    ..
                }) => format!("{identifier} resolves to \"{resolved_title}\""),
                _ => String::new(),
            };
            lines.push(format!("  [{}] {reason}", a.entry.key));
        }
    }
    let noticed: Vec<&AuditedItem> = audited.iter().filter(|a| a.updates.has_serious()).collect();
    if !noticed.is_empty() {
        lines.push(String::new());
        lines.push("Serious Publisher Notices:".to_string());
        for a in noticed {
            let text: Vec<String> = a
                .updates
                .notices()
                .iter()
                .filter(|n| n.is_serious())
                .map(|n| n.describe())
                .collect();
            lines.push(format!("  [{}] {}", a.entry.key, text.join("; ")));
        }
    }
    let unverified: Vec<&AuditedItem> = audited
        .iter()
        .filter(
            |a| matches!(&a.status, AuditStatus::Unverified { reason } if !reason.starts_with("HISTORICAL")),
        )
        .collect();
    if !unverified.is_empty() {
        lines.push(String::new());
        lines.push("Unverified Entries:".to_string());
        for a in unverified {
            if let AuditStatus::Unverified { reason } = &a.status {
                lines.push(format!("  [{}] {reason}", a.entry.key));
            }
        }
    }
}
