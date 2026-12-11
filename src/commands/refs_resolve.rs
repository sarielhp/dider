use super::refs::{CitationStatus, ResolvedCitation};
use super::refs_matcher::{ensure_standard_key, find_best_matching_candidate};
use super::refs_online::resolve_online;
use crate::fetcher::Fetcher;
use crate::models::{BibDatabase, BibEntry};
use crate::pdf_refs_parser::ParsedReference;
use crate::resolvers::Candidate;
use std::sync::Arc;
use tokio::sync::Semaphore;

fn try_match_local_dblp(parsed: &ParsedReference) -> Option<(Candidate, BibEntry)> {
    if crate::config::is_nocfg() {
        return None;
    }
    let title = parsed.title.as_deref()?;
    if !crate::resolvers::is_plausible_title(title) {
        return None;
    }
    let db_path = crate::dblp_local::dblp_db_path();
    let cands =
        crate::dblp_local::query_local_dblp(&db_path, title, parsed.authors.as_deref(), 10).ok()?;

    let best = find_best_matching_candidate(
        &cands,
        title,
        parsed.authors.as_deref(),
        parsed.year.as_deref(),
        0.85,
    )?;

    let mut entry = best.synthesize_entry();
    ensure_standard_key(&mut entry);
    Some((best, entry))
}

/// Pass 1 for one reference, taking it by value so a successful resolution
/// moves it into the result instead of cloning it; on a miss the same owned
/// value is returned (boxed, to keep the `Err` variant small) for pass 2.
fn resolve_pass1_single(
    index: usize,
    parsed: ParsedReference,
    source_db: Option<&BibDatabase>,
    source_index: Option<&crate::merger::MergeIndex>,
) -> Result<ResolvedCitation, Box<ParsedReference>> {
    if let (Some(db), Some(idx)) = (source_db, source_index) {
        let matched_opt = if let Some(ref k) = parsed.key {
            db.get(k).or_else(|| find_in_source_db(&parsed, db, idx))
        } else {
            find_in_source_db(&parsed, db, idx)
        };
        if let Some(matched) = matched_opt {
            let is_unverified = matched.key.starts_with("UNVERIFIED-")
                || matched
                    .fields
                    .get("dider_note")
                    .is_some_and(|n| n.to_lowercase().contains("unverified"))
                || !matched.fields.contains_key("doi");
            if !is_unverified {
                // `matched` is borrowed from the source database and the
                // status duplicates the entry, so both copies are required.
                let entry = matched.clone();
                let status = CitationStatus::VerifiedCanonical {
                    entry: Some(entry.clone()),
                    source: "local source bibliography".to_string(),
                    resolved_title: entry.fields.get("title").cloned().unwrap_or_default(),
                    is_preprint: false,
                };
                return Ok(ResolvedCitation {
                    index,
                    parsed,
                    status,
                    entry,
                });
            }
        }
    }

    if let Some((best, entry)) = try_match_local_dblp(&parsed) {
        let resolved_title = best
            .title
            .unwrap_or_else(|| parsed.title.as_deref().unwrap_or_default().to_string());
        let status = CitationStatus::VerifiedCanonical {
            entry: Some(entry.clone()),
            source: "dblp".to_string(),
            resolved_title,
            is_preprint: false,
        };
        return Ok(ResolvedCitation {
            index,
            parsed,
            status,
            entry,
        });
    }

    Err(Box::new(parsed))
}

pub(crate) fn format_title_snippet(title_snippet: &str) -> String {
    if title_snippet.len() > 35 {
        let cut = title_snippet.floor_char_boundary(32);
        format!("{}...", &title_snippet[..cut])
    } else {
        title_snippet.to_string()
    }
}

fn resolve_pass1_all(
    refs: Vec<ParsedReference>,
    source_db: Option<&BibDatabase>,
    source_index: Option<&crate::merger::MergeIndex>,
    progress: Option<&crate::ProgressHandle>,
) -> (Vec<ResolvedCitation>, Vec<(usize, ParsedReference)>) {
    let mut verified = Vec::new();
    let mut pending = Vec::new();
    let total = refs.len();

    for (idx, parsed) in refs.into_iter().enumerate() {
        let index = idx + 1;
        if let Some(p) = progress {
            let title_snippet = parsed.title.as_deref().unwrap_or(&parsed.raw);
            let snippet = format_title_snippet(title_snippet);
            p.set_message(format!(
                "Resolving references (Pass 1: local cache) ({index}/{total}): {snippet}"
            ));
        }
        match resolve_pass1_single(index, parsed, source_db, source_index) {
            Ok(res) => verified.push(res),
            Err(boxed) => pending.push((index, *boxed)),
        }
    }

    (verified, pending)
}

pub(crate) async fn resolve_pass2_unverified(
    pending: Vec<(usize, ParsedReference)>,
    source_db: Option<Arc<BibDatabase>>,
    source_index: Option<Arc<crate::merger::MergeIndex>>,
    client: Option<Arc<reqwest::Client>>,
    progress: Option<crate::ProgressHandle>,
) -> anyhow::Result<Vec<ResolvedCitation>> {
    let semaphore = Arc::new(Semaphore::new(5));
    let total = pending.len();
    let completed = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let mut join_set = tokio::task::JoinSet::new();

    for (seq, (index, parsed)) in pending.into_iter().enumerate() {
        // Each spawned task is `'static`, so the shared handles must be
        // cloned (Arc / ProgressHandle) into it.
        let sem = Arc::clone(&semaphore);
        let client_clone = client.clone();
        let db_clone = source_db.as_ref().map(Arc::clone);
        let index_clone = source_index.as_ref().map(Arc::clone);
        let completed_clone = Arc::clone(&completed);
        let progress_clone = progress.clone();
        let title_snippet = parsed.title.as_deref().unwrap_or(&parsed.raw);
        let snippet = format_title_snippet(title_snippet);

        join_set.spawn(async move {
            let _permit = sem.acquire().await;
            let res = resolve_single_citation(
                index,
                parsed,
                db_clone,
                index_clone,
                client_clone.as_deref(),
            )
            .await;
            let count = completed_clone.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
            if let Some(ref p) = progress_clone {
                p.set_message(format!(
                    "Resolving online references ({count}/{total}): {snippet}"
                ));
            }
            (seq, res)
        });
    }

    let mut indexed_results = Vec::with_capacity(total);
    while let Some(res) = join_set.join_next().await {
        let (seq, citation) = res?;
        indexed_results.push((seq, citation));
    }
    indexed_results.sort_by_key(|(seq, _)| *seq);
    let results = indexed_results.into_iter().map(|(_, c)| c).collect();
    Ok(results)
}

pub(crate) async fn resolve_all_references(
    refs: Vec<ParsedReference>,
    source_db: Option<Arc<BibDatabase>>,
    offline: bool,
) -> anyhow::Result<Vec<ResolvedCitation>> {
    let total_refs = refs.len();
    let source_index = source_db
        .as_ref()
        .map(|db| Arc::new(crate::merger::MergeIndex::build(db)));

    let mut spinner = crate::Spinner::new(format!(
        "Resolving {} references (Pass 1: local cache)...",
        total_refs
    ));

    let handle = spinner.handle();
    let (mut verified, pending) = resolve_pass1_all(
        refs,
        source_db.as_deref(),
        source_index.as_deref(),
        Some(&handle),
    );

    if pending.is_empty() {
        spinner.success(format!("Resolved all {} references locally", total_refs));
        verified.sort_by_key(|r| r.index);
        return Ok(verified);
    }

    if offline {
        spinner.warn(format!(
            "Resolved {}/{} references locally (offline mode)",
            verified.len(),
            total_refs
        ));
        let pass2_results =
            resolve_pass2_unverified(pending, source_db, source_index, None, None).await?;
        verified.extend(pass2_results);
        verified.sort_by_key(|r| r.index);
        return Ok(verified);
    }

    spinner.set_message(format!(
        "Resolving online references (0/{})...",
        pending.len()
    ));

    let client = Fetcher::build_resilient_client().ok().map(Arc::new);
    let handle = spinner.handle();
    let pass2_results =
        resolve_pass2_unverified(pending, source_db, source_index, client, Some(handle)).await?;
    spinner.success(format!("Resolved {} references", total_refs));
    verified.extend(pass2_results);
    verified.sort_by_key(|r| r.index);
    Ok(verified)
}

pub(crate) async fn resolve_single_citation(
    index: usize,
    parsed: ParsedReference,
    source_db: Option<Arc<BibDatabase>>,
    source_index: Option<Arc<crate::merger::MergeIndex>>,
    client: Option<&reqwest::Client>,
) -> ResolvedCitation {
    if let (Some(ref db), Some(ref idx)) = (source_db, source_index) {
        let matched_opt = if let Some(ref k) = parsed.key {
            db.get(k).or_else(|| find_in_source_db(&parsed, db, idx))
        } else {
            find_in_source_db(&parsed, db, idx)
        };
        if let Some(matched) = matched_opt {
            return resolve_source_match(index, parsed, matched, client).await;
        }
    }

    let status = match client {
        Some(c) => resolve_online(&parsed, c).await,
        None => resolve_offline(&parsed),
    };

    // The status duplicates this entry, so the copy here is required.
    let entry = match &status {
        CitationStatus::VerifiedCanonical { entry: Some(e), .. } => e.clone(),
        _ => parsed.synthesize_entry(),
    };

    ResolvedCitation {
        index,
        parsed,
        status,
        entry,
    }
}

fn find_in_source_db<'a>(
    parsed: &ParsedReference,
    source_db: &'a BibDatabase,
    source_index: &crate::merger::MergeIndex,
) -> Option<&'a BibEntry> {
    let candidate = parsed.synthesize_entry();
    source_index.find_duplicate_entry(&candidate, source_db)
}

async fn resolve_source_match(
    index: usize,
    parsed: ParsedReference,
    matched: &BibEntry,
    client: Option<&reqwest::Client>,
) -> ResolvedCitation {
    let is_unverified = matched.key.starts_with("UNVERIFIED-")
        || matched
            .fields
            .get("dider_note")
            .is_some_and(|n| n.to_lowercase().contains("unverified"))
        || !matched.fields.contains_key("doi");

    if is_unverified && let Some(c) = client {
        let online_status = resolve_online(&parsed, c).await;
        if let CitationStatus::VerifiedCanonical {
            entry: Some(canonical),
            source,
            is_preprint,
            ..
        } = online_status
        {
            let mut entry = matched.clone();
            crate::commands::refs_sync::apply_field_enrichment(&mut entry, &canonical);
            if !is_preprint {
                entry.fields.insert(
                    "dider_note".to_string(),
                    format!(
                        "Originally cited as: {:?}. Upgraded to canonical publication via {}.",
                        parsed.raw, source
                    ),
                );
            }
            let status = CitationStatus::VerifiedCanonical {
                entry: Some(entry.clone()),
                source,
                resolved_title: entry.fields.get("title").cloned().unwrap_or_default(),
                is_preprint,
            };
            return ResolvedCitation {
                index,
                parsed,
                status,
                entry,
            };
        }
    }

    let entry = matched.clone();
    let status = CitationStatus::VerifiedCanonical {
        entry: Some(entry.clone()),
        source: "local source bibliography".to_string(),
        resolved_title: entry.fields.get("title").cloned().unwrap_or_default(),
        is_preprint: false,
    };
    ResolvedCitation {
        index,
        parsed,
        status,
        entry,
    }
}

fn resolve_offline(parsed: &ParsedReference) -> CitationStatus {
    if parsed.is_informal {
        CitationStatus::InformalWorkingPaper {
            title: parsed.title.as_deref().unwrap_or_default().to_string(),
            authors: parsed.authors.as_deref().map(|s| s.to_string()),
            year: parsed.year.as_deref().map(|s| s.to_string()),
            marker: "Informal / Working Paper".to_string(),
        }
    } else {
        CitationStatus::OfflineFallback
    }
}

#[cfg(test)]
#[path = "refs_resolve_tests.rs"]
mod tests;
