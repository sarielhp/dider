//! Metadata enrichment and audit stamping for `dider audit`: enriches
//! verified entries, checks publisher updates and stamps the `dider_audit`
//! metadata fields. Child module of `commands::audit`.

use super::updates;
use super::{AuditArgs, AuditStatus, AuditedItem, HallucinationReason, describe_doi_failure};
use crate::enricher::{EnrichOptions, Enricher};
use crate::models::{BibDatabase, BibEntry};
use crate::shortcut_registry::ShortcutRegistry;
use std::sync::Arc;

/// Enriches verified entries with missing metadata. Already-stamped entries
/// are left alone (no forced re-query), and a DOI that verification just
/// confirmed is never demoted by the enricher's own DOI triage.
pub(crate) async fn enrich_verified_entries(
    audited_items: &mut [AuditedItem],
    args: &AuditArgs,
    client: Arc<reqwest::Client>,
) {
    let mut verified_indices = Vec::new();
    let mut verified_db = BibDatabase::new();

    for (idx, item) in audited_items.iter().enumerate() {
        if !item.cached_audit
            && let AuditStatus::Verified { source, .. } = &item.status
            && !source.starts_with("manual")
        {
            verified_indices.push(idx);
            verified_db.entries.push(item.entry.clone());
        }
    }

    if verified_db.entries.is_empty() {
        return;
    }

    let shortcuts = ShortcutRegistry::load(None);
    let src_list = args
        .providers
        .clone()
        .unwrap_or_else(|| "dblp,crossref,arxiv,openalex,semanticscholar".to_string())
        .split(',')
        .map(|s| s.trim().to_string())
        .collect::<Vec<_>>();

    let Ok(enriched) = Enricher::enrich_with_client(
        verified_db,
        &shortcuts,
        src_list,
        args.threads,
        EnrichOptions {
            overwrite: false,
            min_score: 0.82,
            web_search: false,
            ai: false,
            force_enrich: false,
        },
        client,
    )
    .await
    else {
        return;
    };

    for (idx_pos, mut enriched_entry) in enriched.entries.into_iter().enumerate() {
        let orig_idx = verified_indices[idx_pos];
        restore_verified_doi(&audited_items[orig_idx].entry, &mut enriched_entry);
        audited_items[orig_idx].entry = enriched_entry;
    }
}

/// Keeps the DOI that the audit verified: enrichment may add a missing DOI but
/// must never remove or replace a verified one.
pub(crate) fn restore_verified_doi(verified: &BibEntry, enriched: &mut BibEntry) {
    let Some(verified_doi) = verified.fields.get("doi") else {
        return;
    };
    if enriched.fields.get("doi") == Some(verified_doi) {
        return;
    }
    if enriched.fields.get("doi_wrong") == Some(verified_doi)
        && !verified.fields.contains_key("doi_wrong")
    {
        enriched.fields.remove("doi_wrong");
    }
    enriched
        .fields
        .insert("doi".to_string(), verified_doi.clone());
}

fn stamp_audit_metadata(audited_items: &mut [AuditedItem]) {
    let date_stamp = crate::enricher::current_date_stamp();
    for item in audited_items.iter_mut() {
        if item.cached_audit {
            continue;
        }
        match &item.status {
            AuditStatus::Verified { source, .. } => {
                let audit_val = if source.starts_with("manual") {
                    "MANUAL".to_string()
                } else {
                    "VERIFIED".to_string()
                };
                item.entry
                    .fields
                    .insert("dider_audit".to_string(), audit_val);
                item.entry
                    .fields
                    .insert("dider_en".to_string(), date_stamp.clone());
            }
            AuditStatus::Unverified { reason } => {
                item.entry
                    .fields
                    .insert("dider_audit".to_string(), format!("UNVERIFIED: {reason}"));
            }
            AuditStatus::Hallucination(reason) => {
                let stamp = match reason {
                    HallucinationReason::SemanticMismatch {
                        identifier,
                        resolved_title,
                        ..
                    } => {
                        format!(
                            "HALLUCINATION: SEMANTIC_MISMATCH ({identifier} resolves to '{resolved_title}')"
                        )
                    }
                    HallucinationReason::FabricatedDOI { status_code, .. } => {
                        format!(
                            "HALLUCINATION: FABRICATED_DOI ({})",
                            describe_doi_failure(*status_code)
                        )
                    }
                };
                item.entry.fields.insert("dider_audit".to_string(), stamp);
            }
        }
    }
}

pub(crate) async fn enrich_and_stamp_entries(
    audited_items: &mut [AuditedItem],
    args: &AuditArgs,
    client: Arc<reqwest::Client>,
) -> anyhow::Result<()> {
    enrich_verified_entries(audited_items, args, client.clone()).await;
    let crossref_enabled = updates::crossref_requested(args.providers.as_deref());
    let works = crate::resolvers::crossref_updates::CrossrefWorks::global();
    updates::check_publisher_updates(audited_items, client, works, args.threads, crossref_enabled)
        .await;
    stamp_audit_metadata(audited_items);
    audited_items
        .iter_mut()
        .for_each(updates::stamp_update_field);
    Ok(())
}
