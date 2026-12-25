//! Bibliography output for `dider audit`: triage partitioning, section
//! headers and the `%% dider-audit:` banners written above flagged entries.
//! Child module of `commands::audit`; the data model lives there.

use super::{
    AuditStatus, AuditedItem, HallucinationReason, describe_doi_failure,
    drop_dider_generated_comments,
};
use crate::formatter;
use crate::models::{BibDatabase, BibEntry};
use crate::shortcut_registry::ShortcutRegistry;
use std::fmt::Write as _;

pub(super) fn sanitize_banner_text(s: &str) -> String {
    s.replace(['\r', '\n'], " ")
}

pub(super) fn format_hallucination_banner(
    reason: &HallucinationReason,
    entry: &BibEntry,
) -> String {
    let sep = "%% dider-audit: !!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!";
    let raw_title = entry.fields.get("title").map_or("Untitled", |s| s.as_str());
    let raw_author = entry.fields.get("author").map_or("Unknown", |s| s.as_str());
    let title = sanitize_banner_text(raw_title);
    let author = sanitize_banner_text(raw_author);

    match reason {
        HallucinationReason::SemanticMismatch {
            identifier,
            resolved_title,
            resolved_venue,
            ..
        } => {
            let clean_id = sanitize_banner_text(identifier);
            let clean_res_title = sanitize_banner_text(resolved_title);
            let mut s =
                format!("{sep}\n%% dider-audit: [HALLUCINATION: SEMANTIC IDENTIFIER MISMATCH]\n");
            let _ = writeln!(s, "%% dider-audit: Cited: \"{title}\" by {author}");
            let _ = write!(
                s,
                "%% dider-audit: Resolved {clean_id} -> \"{clean_res_title}\""
            );
            if let Some(v) = resolved_venue {
                let clean_venue = sanitize_banner_text(v);
                let _ = write!(s, " ({clean_venue})");
            }
            s.push('\n');
            let action = if clean_id.to_lowercase().contains("arxiv")
                || clean_id.to_lowercase().contains("eprint")
            {
                "Remove or replace the bogus eprint field."
            } else {
                "Remove or replace the bogus DOI field."
            };
            let _ = write!(s, "%% dider-audit: Action: {action}\n{sep}\n");
            s
        }
        HallucinationReason::FabricatedDOI { doi, status_code } => {
            let clean_doi = sanitize_banner_text(doi);
            let failure = describe_doi_failure(*status_code);
            let mut s = format!("{sep}\n%% dider-audit: [HALLUCINATION: FABRICATED DOI]\n");
            let _ = writeln!(s, "%% dider-audit: Cited: \"{title}\" by {author}");
            let _ = writeln!(s, "%% dider-audit: DOI {clean_doi} returned {failure}.");
            let _ = write!(
                s,
                "%% dider-audit: Action: Remove or replace the invalid DOI.\n{sep}\n"
            );
            s
        }
    }
}

pub(super) fn partition_and_format_bibliography(
    audited_items: &[AuditedItem],
    shortcuts: &ShortcutRegistry,
    prune_junk: bool,
    db: &mut BibDatabase,
) -> String {
    let mut verified = Vec::new();
    let mut historical = Vec::new();
    let mut unverified = Vec::new();
    let mut hallucinations = Vec::new();

    for item in audited_items {
        match &item.status {
            AuditStatus::Verified { .. } => verified.push(item),
            AuditStatus::Unverified { reason } if reason.starts_with("HISTORICAL") => {
                historical.push(item);
            }
            AuditStatus::Unverified { .. } => unverified.push(item),
            AuditStatus::Hallucination(_) => hallucinations.push(item),
        }
    }

    let mut sections = Vec::new();

    // Top-level comments, preambles, and macros. Section headers and banners
    // emitted by a previous audit run are dropped so re-auditing is idempotent.
    db.resolve_macros_from_shortcuts(shortcuts, None);
    db.sync_matching_preambles(shortcuts);
    drop_dider_generated_comments(db);
    let mut top_parts = Vec::new();
    formatter::format_comments(&db.comments, &mut top_parts);
    formatter::format_preambles(&db.preambles, &mut top_parts);
    formatter::format_macros(&db.macros, &mut top_parts);
    if !top_parts.is_empty() {
        sections.push(top_parts.join("\n\n"));
    }

    let blocks = [
        ("1. VERIFIED & CANONICAL ENTRIES", verified),
        (
            "2. HISTORICAL / CLASSICAL WORKS (<1950, Manual archive check)",
            historical,
        ),
        (
            "3. UNVERIFIED / UNINDEXED ENTRIES (Needs manual review)",
            unverified,
        ),
        (
            "4. SUSPECT / PROVEN HALLUCINATIONS (Action required)",
            hallucinations,
        ),
    ];
    for (title, mut items) in blocks {
        if items.is_empty() {
            continue;
        }
        items.sort_by_key(|a| a.entry.key.to_lowercase());
        order_block_crossrefs(&mut items);
        sections.push(format_block(
            &format!("{title} ({})", items.len()),
            &items,
            &db.macros,
            shortcuts,
            prune_junk,
        ));
    }

    sections.join("\n\n") + "\n"
}

/// Orders items within one triage section so every referrer precedes its
/// `crossref` target, preserving alphabetical order otherwise and leaving
/// cycles unchanged.
fn order_block_crossrefs(items: &mut Vec<&AuditedItem>) {
    use std::collections::HashSet;
    let mut pending: Vec<Option<&AuditedItem>> = items.iter().copied().map(Some).collect();
    let mut ordered = Vec::with_capacity(pending.len());
    loop {
        let referred: HashSet<String> = pending
            .iter()
            .flatten()
            .filter_map(|a| {
                a.entry
                    .fields
                    .get("crossref")
                    .map(|t| t.trim().to_lowercase())
            })
            .collect();
        let next = pending
            .iter()
            .position(|slot| slot.is_some_and(|a| !referred.contains(&a.entry.key.to_lowercase())));
        let Some(pos) = next else { break };
        if let Some(item) = pending[pos].take() {
            ordered.push(item);
        }
    }
    ordered.extend(pending.into_iter().flatten());
    *items = ordered;
}

fn format_block_header(title: &str) -> String {
    let sep = "%% dider-audit: ==============================================================";
    format!("{sep}\n%% dider-audit: {title}\n{sep}")
}

/// Formats one triage section. Each entry is preceded by its banners: the
/// hallucination banner, then the publisher update notice banner.
pub(super) fn format_block(
    header_title: &str,
    items: &[&AuditedItem],
    macros: &[(String, String)],
    shortcuts: &ShortcutRegistry,
    prune_junk: bool,
) -> String {
    let mut parts = Vec::with_capacity(items.len() + 1);
    parts.push(format_block_header(header_title));
    for item in items {
        let mut entry_str = item.banner.clone().unwrap_or_default();
        if let Some(update_banner) = super::updates::format_update_banner(&item.updates) {
            entry_str.push_str(&update_banner);
        }
        entry_str.push_str(&formatter::format_entry_internal(
            &item.entry,
            macros,
            shortcuts,
            prune_junk,
        ));
        parts.push(entry_str);
    }
    parts.join("\n\n")
}
