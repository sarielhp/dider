//! Registry verification for `dider audit`: per-entry DOI/arXiv checks,
//! consensus fallback and field cleanup. Child module of
//! `commands::audit`; the data model lives there.

use super::output::format_hallucination_banner;
use super::{AuditStatus, AuditedItem, HallucinationReason, UpdateCheck};
use crate::enricher::{DoiCache, DoiLookup};
use crate::fetcher::Fetcher;
use crate::matcher::Matcher;
use crate::models::BibEntry;
use crate::resolvers::{
    Candidate, apply_consensus_fixes, audit_title_similarity, check_author_mismatch,
    verify_by_consensus,
};
use std::sync::Arc;

/// Registries `dider audit` queries: `requested` (comma-separated) or the
/// default set, which includes AI only when it is enabled.
pub(crate) fn audit_sources(requested: Option<&str>) -> Vec<String> {
    let base = "dblp,crossref,arxiv,openalex,semanticscholar,openlibrary,wikipedia,gallica";
    let default = if crate::config::Config::load().enable_ai {
        format!("{base},gemini_ai")
    } else {
        base.to_string()
    };
    let list = requested.map_or(default, str::to_string);
    list.split(',').map(|s| s.trim().to_string()).collect()
}

pub(crate) async fn verify_all_entries(
    entries: &[BibEntry],
    client: Arc<reqwest::Client>,
    sources: Arc<Vec<String>>,
    threads: usize,
    doi_cache: &DoiCache,
) -> anyhow::Result<Vec<AuditedItem>> {
    let initial_sources: Arc<Vec<String>> = Arc::new(
        sources
            .iter()
            .filter(|s| !s.eq_ignore_ascii_case("gemini_ai") && !s.eq_ignore_ascii_case("ai"))
            .cloned()
            .collect(),
    );

    let mut join_set = tokio::task::JoinSet::new();
    let sem = Arc::new(tokio::sync::Semaphore::new(threads.max(1)));
    let total = entries.len();
    let mut results = Vec::with_capacity(total);
    results.resize_with(total, || None);

    for (idx, entry) in entries.iter().enumerate() {
        let sem_clone = sem.clone();
        let client_clone = client.clone();
        let sources_clone = initial_sources.clone();
        let entry_clone = entry.clone();
        let cache_clone = doi_cache.clone();

        join_set.spawn(async move {
            // INVARIANT: Semaphore is never closed in this process; acquire succeeds
            let _permit = sem_clone.acquire().await.expect("semaphore is open"); // INVARIANT: Semaphore is never closed
            let audited =
                audit_single_entry(entry_clone, &client_clone, &sources_clone, &cache_clone).await;
            (idx, audited)
        });
    }

    while let Some(res) = join_set.join_next().await {
        let (idx, audited) = res.map_err(|e| anyhow::anyhow!("Audit worker task failed: {e}"))?;
        results[idx] = Some(audited);
    }

    let mut audited_items: Vec<AuditedItem> = results.into_iter().flatten().collect();
    batch_verify_unverified_items(&mut audited_items, &client, &sources).await;
    Ok(audited_items)
}

async fn batch_verify_unverified_items(
    audited_items: &mut [AuditedItem],
    client: &reqwest::Client,
    sources: &[String],
) {
    let ai_enabled = sources
        .iter()
        .any(|s| s.eq_ignore_ascii_case("gemini_ai") || s.eq_ignore_ascii_case("ai"))
        && crate::transport::current_policy().can_request_ai()
        && !crate::ai::is_gemini_circuit_open();

    if !ai_enabled {
        return;
    }

    let mut unverified_indices = Vec::new();
    let mut unverified_entries = Vec::new();

    for (idx, item) in audited_items.iter().enumerate() {
        if matches!(item.status, AuditStatus::Unverified { .. }) {
            unverified_indices.push(idx);
            unverified_entries.push(item.entry.clone());
        }
    }

    if unverified_entries.is_empty() {
        return;
    }

    let candidates =
        crate::ai::GeminiResolver::batch_verify_papers(client, &unverified_entries).await;

    for (cand_opt, &orig_idx) in candidates.into_iter().zip(unverified_indices.iter()) {
        if let Some(cand) = cand_opt {
            apply_consensus_fixes(&mut audited_items[orig_idx].entry, &cand);
            let resolved_title = cand.title.clone().unwrap_or_default();
            audited_items[orig_idx].status = AuditStatus::Verified {
                source: "gemini_ai".to_string(),
                resolved_title,
                fixed_doi: cand.doi.clone(),
            };
            cleanup_audit_entry_fields(
                &mut audited_items[orig_idx].entry,
                &audited_items[orig_idx].status,
                None,
            );
        }
    }
}

pub(crate) async fn audit_single_entry(
    mut entry: BibEntry,
    client: &reqwest::Client,
    sources: &[String],
    doi_cache: &DoiCache,
) -> AuditedItem {
    let cited_title = entry.fields.get("title").cloned().unwrap_or_default();
    let author = entry.fields.get("author").cloned();

    let url_doi = entry
        .fields
        .get("url")
        .and_then(|u| Matcher::extract_doi_from_url(u));

    if entry.is_manually_verified() {
        return audit_manually_verified_entry(
            entry,
            client,
            doi_cache,
            &cited_title,
            author.as_deref(),
            url_doi.as_deref(),
        )
        .await;
    }

    // A `doi_wrong`-only entry is the output of an earlier audit that already
    // demoted this DOI; re-verify it (instead of treating the entry as
    // identifier-free) so a hallucination verdict is reproduced on re-runs
    // rather than silently decaying into a generic unverified.
    let declared_doi = entry
        .fields
        .get("doi")
        .or(url_doi.as_ref())
        .or_else(|| entry.fields.get("doi_wrong"))
        .cloned();
    let (status, consensus_cand) = if let Some(doi) = declared_doi {
        (
            verify_declared_doi(
                client,
                doi_cache,
                &doi,
                &cited_title,
                author.as_deref(),
                sources,
            )
            .await,
            None,
        )
    } else if let Some(arxiv_id) = entry
        .fields
        .get("eprint")
        .or_else(|| entry.fields.get("arxiv"))
    {
        (
            verify_declared_arxiv(
                arxiv_id,
                &cited_title,
                client,
                doi_cache,
                author.as_deref(),
                sources,
            )
            .await,
            None,
        )
    } else {
        verify_by_consensus(client, &entry, sources).await
    };

    if let Some(cand) = consensus_cand {
        apply_consensus_fixes(&mut entry, &cand);
    }

    let banner = match &status {
        AuditStatus::Hallucination(reason) => Some(format_hallucination_banner(reason, &entry)),
        _ => None,
    };

    cleanup_audit_entry_fields(&mut entry, &status, url_doi.as_deref());

    AuditedItem {
        entry,
        status,
        banner,
        updates: UpdateCheck::default(),
    }
}

async fn audit_manually_verified_entry(
    mut entry: BibEntry,
    client: &reqwest::Client,
    doi_cache: &DoiCache,
    cited_title: &str,
    author: Option<&str>,
    url_doi: Option<&str>,
) -> AuditedItem {
    // `doi_wrong` counts too: a manual claim attached to an already-demoted
    // DOI is re-checked by the same guardrail as a declared one.
    let declared_doi = entry
        .fields
        .get("doi")
        .map(|s| s.as_str())
        .or(url_doi)
        .or_else(|| entry.fields.get("doi_wrong").map(|s| s.as_str()));
    if let Some(raw_doi) = declared_doi {
        let clean_doi = Matcher::clean_doi(raw_doi);
        if !clean_doi.is_empty() && crate::matcher::DOI_OK.is_match(&clean_doi) {
            let status =
                verify_declared_doi(client, doi_cache, &clean_doi, cited_title, author, &[]).await;
            if matches!(status, AuditStatus::Hallucination(_)) {
                let banner = match &status {
                    AuditStatus::Hallucination(reason) => {
                        Some(format_hallucination_banner(reason, &entry))
                    }
                    _ => None,
                };
                cleanup_audit_entry_fields(&mut entry, &status, url_doi);
                return AuditedItem {
                    entry,
                    status,
                    banner,
                    updates: UpdateCheck::default(),
                };
            }
        }
    }

    let status = AuditStatus::Verified {
        source: "manual".to_string(),
        resolved_title: cited_title.to_string(),
        fixed_doi: None,
    };
    cleanup_audit_entry_fields(&mut entry, &status, url_doi);
    AuditedItem {
        entry,
        status,
        banner: None,
        updates: UpdateCheck::default(),
    }
}

pub(crate) fn cleanup_audit_entry_fields(
    entry: &mut BibEntry,
    status: &AuditStatus,
    url_doi: Option<&str>,
) {
    match status {
        AuditStatus::Verified {
            fixed_doi: Some(new_doi),
            ..
        } => {
            if let Some(old_doi) = entry.fields.get("doi").cloned()
                && old_doi != *new_doi
            {
                entry.fields.insert("doi_wrong".to_string(), old_doi);
            } else if let Some(doi_from_url) = url_doi
                && doi_from_url != new_doi
            {
                entry
                    .fields
                    .insert("doi_wrong".to_string(), doi_from_url.to_string());
            }
            entry.fields.insert("doi".to_string(), new_doi.clone());
            delete_doi_url_if_present(entry);
        }
        AuditStatus::Verified {
            fixed_doi: None, ..
        } => {
            if !entry.fields.contains_key("doi")
                && let Some(doi_from_url) = url_doi
            {
                entry
                    .fields
                    .insert("doi".to_string(), doi_from_url.to_string());
            }
            if let Some(url) = entry.fields.get("url")
                && let Some(u_doi) = Matcher::extract_doi_from_url(url)
                && let Some(declared) = entry.fields.get("doi")
                && Matcher::clean_doi(&u_doi) != Matcher::clean_doi(declared)
            {
                entry.fields.remove("url");
            }
        }
        AuditStatus::Hallucination(_) => {
            if let Some(bad_doi) = entry.fields.remove("doi") {
                entry.fields.insert("doi_wrong".to_string(), bad_doi);
            } else if let Some(doi_from_url) = url_doi {
                entry
                    .fields
                    .insert("doi_wrong".to_string(), doi_from_url.to_string());
            }
            delete_doi_url_if_present(entry);
        }
        AuditStatus::Unverified { .. } => {
            if entry.fields.contains_key("doi_wrong") && !entry.fields.contains_key("doi") {
                delete_doi_url_if_present(entry);
            }
        }
    }
}

fn delete_doi_url_if_present(entry: &mut BibEntry) {
    if let Some(url) = entry.fields.get("url")
        && Matcher::is_doi_link(url)
    {
        entry.fields.remove("url");
    }
}

pub(crate) const DOI_UNREACHABLE_REASON: &str = "DOI_UNREACHABLE";

/// arXiv could not be consulted this run (offline, timeout, 429, 5xx): the
/// eprint is unchecked, neither verified nor fabricated.
pub(crate) const ARXIV_UNREACHABLE_REASON: &str = "ARXIV_UNREACHABLE";

/// The declared arXiv ID resolves nowhere, but title consensus matched a
/// different (or no) arXiv record: the entry may be genuine, its ID is not
/// corroborated, so it stays unverified instead of verified-by-title.
pub(crate) const ARXIV_ID_NOT_FOUND_REASON: &str = "ARXIV_ID_NOT_FOUND";

/// Cited or resolved title is missing, so there is nothing to compare the
/// identifier against: insufficient evidence, never a hallucination.
pub(crate) const INSUFFICIENT_EVIDENCE_REASON: &str = "INSUFFICIENT_EVIDENCE";

/// Verdict for an identifier (DOI or arXiv ID) that resolved to `resolved`.
/// A semantic mismatch is a near-unrelated title, or cited and resolved
/// authors sharing no surname while the titles are also not near-identical
/// (an author disagreement alone does not override an exact title match;
/// see the `design_question_` test for the disjoint-authors question).
/// Missing titles on either side are insufficient evidence, not a mismatch.
fn identifier_status(
    identifier: String,
    cited_title: &str,
    author: Option<&str>,
    resolved: &BibEntry,
    resolved_venue: Option<String>,
    source: &str,
) -> AuditStatus {
    let resolved_title = resolved.fields.get("title").cloned().unwrap_or_default();
    if cited_title.trim().is_empty() || resolved_title.trim().is_empty() {
        return AuditStatus::Unverified {
            reason: INSUFFICIENT_EVIDENCE_REASON.to_string(),
        };
    }
    let sim = audit_title_similarity(&resolved_title, cited_title);
    let author_mismatch =
        check_author_mismatch(author, resolved.fields.get("author").map(|s| s.as_str()));
    if sim < 0.50 || (author_mismatch && sim < 0.85) {
        AuditStatus::Hallucination(HallucinationReason::SemanticMismatch {
            identifier,
            cited_title: cited_title.to_string(),
            resolved_title,
            resolved_venue,
        })
    } else {
        AuditStatus::Verified {
            source: source.to_string(),
            resolved_title,
            fixed_doi: None,
        }
    }
}

fn title_author_query_entry(cited_title: &str, author: Option<&str>) -> BibEntry {
    let mut query_entry = BibEntry::new("temp", "article");
    query_entry
        .fields
        .insert("title".to_string(), cited_title.to_string());
    if let Some(a) = author {
        query_entry
            .fields
            .insert("author".to_string(), a.to_string());
    }
    query_entry
}

/// Verifies a declared DOI. Only a definitive 404 (or malformed syntax) can
/// classify the DOI as fabricated; when doi.org cannot be reached (offline,
/// timeout, 429, 5xx) the entry is reported as unverified and left untouched.
async fn verify_declared_doi(
    client: &reqwest::Client,
    doi_cache: &DoiCache,
    doi: &str,
    cited_title: &str,
    author: Option<&str>,
    sources: &[String],
) -> AuditStatus {
    let clean_doi = Matcher::clean_doi(doi);
    if clean_doi.is_empty() || !crate::matcher::DOI_OK.is_match(&clean_doi) {
        return verify_dead_doi_or_search(client, &clean_doi, cited_title, author, sources, None)
            .await;
    }

    match doi_cache.lookup(client, &clean_doi).await {
        DoiLookup::Found(resolved) => {
            let resolved_venue = resolved
                .fields
                .get("journal")
                .or(resolved.fields.get("booktitle"))
                .cloned();
            identifier_status(
                format!("DOI {}", clean_doi),
                cited_title,
                author,
                &resolved,
                resolved_venue,
                "doi",
            )
        }
        DoiLookup::NotFound => {
            verify_dead_doi_or_search(client, &clean_doi, cited_title, author, sources, Some(404))
                .await
        }
        DoiLookup::Unreachable | DoiLookup::Malformed => AuditStatus::Unverified {
            reason: DOI_UNREACHABLE_REASON.to_string(),
        },
    }
}

async fn verify_dead_doi_or_search(
    client: &reqwest::Client,
    clean_doi: &str,
    cited_title: &str,
    author: Option<&str>,
    sources: &[String],
    status_code: Option<u16>,
) -> AuditStatus {
    let query_entry = title_author_query_entry(cited_title, author);

    let (status, cand) = verify_by_consensus(client, &query_entry, sources).await;
    if matches!(status, AuditStatus::Verified { .. })
        && let Some(c) = cand
        && c.doi.is_some()
    {
        status
    } else {
        AuditStatus::Hallucination(HallucinationReason::FabricatedDOI {
            doi: clean_doi.to_string(),
            status_code,
        })
    }
}

/// Human-readable explanation of why a DOI was classified as fabricated.
pub(crate) fn describe_doi_failure(status_code: Option<u16>) -> String {
    match status_code {
        Some(code) => format!("HTTP {code} on doi.org"),
        None => "malformed DOI syntax".to_string(),
    }
}

/// Normalizes a declared arXiv ID: bare (`2401.01234`, `math/0601001`),
/// `arXiv:`-prefixed in any case, or given as an abs/pdf URL. A trailing
/// version (`v2`) is kept for the by-version API query.
pub(crate) fn normalize_arxiv_id(raw: &str) -> String {
    let trimmed = raw.trim().trim_matches('"').trim();
    if let Some(id) = crate::pdf_extractor::extract_arxiv_id(trimmed) {
        return id;
    }
    // A DOI pasted into the eprint field (`10.48550/arXiv.<id>`).
    let as_doi = Candidate {
        doi: Some(trimmed.to_string()),
        ..Default::default()
    };
    if let Some(id) = as_doi.extract_arxiv_id() {
        return id;
    }
    if trimmed
        .get(..6)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("arxiv:"))
    {
        return trimmed[6..].trim().to_string();
    }
    trimmed.to_string()
}

/// Strips a trailing version suffix (`2401.01234v2` -> `2401.01234`): every
/// version is the same paper, and the concept DOI `10.48550/arXiv.<id>`
/// carries no version.
pub(crate) fn strip_arxiv_version(id: &str) -> &str {
    let bytes = id.as_bytes();
    let mut digits_start = bytes.len();
    while digits_start > 0 && bytes[digits_start - 1].is_ascii_digit() {
        digits_start -= 1;
    }
    if digits_start < bytes.len()
        && digits_start >= 2
        && matches!(bytes[digits_start - 1], b'v' | b'V')
        && bytes[digits_start - 2].is_ascii_digit()
    {
        id.get(..digits_start - 1).unwrap_or(id)
    } else {
        id
    }
}

/// Whether a consensus candidate carries this very arXiv ID (version aside).
pub(crate) fn arxiv_candidate_matches_id(cand: &Candidate, clean_id: &str) -> bool {
    let wanted = strip_arxiv_version(clean_id);
    cand.extract_arxiv_id()
        .is_some_and(|id| strip_arxiv_version(&id) == wanted)
}

async fn verify_declared_arxiv(
    arxiv_id: &str,
    cited_title: &str,
    client: &reqwest::Client,
    doi_cache: &DoiCache,
    author: Option<&str>,
    sources: &[String],
) -> AuditStatus {
    let clean_id = normalize_arxiv_id(arxiv_id);
    if cited_title.trim().is_empty() {
        return AuditStatus::Unverified {
            reason: INSUFFICIENT_EVIDENCE_REASON.to_string(),
        };
    }
    let identifier = format!("arXiv:{}", clean_id);
    let compare = |resolved: &BibEntry| {
        identifier_status(
            identifier.clone(),
            cited_title,
            author,
            resolved,
            Some("arXiv preprint".to_string()),
            "arxiv",
        )
    };

    // A definitive "no such ID" (Ok(None)) differs from an unreachable
    // registry (Err): only the former may fall through to the title-consensus
    // rescue below, and even that rescue must corroborate this ID.
    let mut unreachable = false;
    match Fetcher::fetch_arxiv_with_client(client, &clean_id).await {
        Ok(Some(entry)) => return compare(&entry),
        Ok(None) => {}
        Err(_) => unreachable = true,
    }

    let arxiv_doi = format!("10.48550/arXiv.{}", strip_arxiv_version(&clean_id));
    match doi_cache.lookup(client, &arxiv_doi).await {
        DoiLookup::Found(entry) => return compare(&entry),
        DoiLookup::NotFound | DoiLookup::Malformed => {}
        DoiLookup::Unreachable => unreachable = true,
    }

    if unreachable {
        return AuditStatus::Unverified {
            reason: ARXIV_UNREACHABLE_REASON.to_string(),
        };
    }

    let query_entry = title_author_query_entry(cited_title, author);
    let (status, cand) = verify_by_consensus(client, &query_entry, sources).await;
    let corroborated = cand
        .as_ref()
        .is_some_and(|c| arxiv_candidate_matches_id(c, &clean_id));
    if matches!(status, AuditStatus::Verified { .. }) && !corroborated {
        return AuditStatus::Unverified {
            reason: ARXIV_ID_NOT_FOUND_REASON.to_string(),
        };
    }
    status
}
