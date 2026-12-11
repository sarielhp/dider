use super::refs::CitationStatus;
use super::refs_matcher::{
    check_author_overlap, ensure_standard_key, find_best_matching_candidate,
    resolve_candidate_entry,
};
use crate::fetcher::Fetcher;
use crate::matcher::Matcher;
use crate::models::BibEntry;
use crate::pdf_refs_parser::ParsedReference;
use crate::resolvers::Candidate;

pub(crate) async fn resolve_online(
    parsed: &ParsedReference,
    client: &reqwest::Client,
) -> CitationStatus {
    if let Some(doi) = &parsed.doi {
        return resolve_doi_identifier(doi, parsed, client).await;
    }

    if let Some(title) = &parsed.title
        && !title.is_empty()
        && crate::resolvers::is_plausible_title(title)
    {
        let status = resolve_by_search(parsed, client).await;
        if matches!(&status, CitationStatus::VerifiedCanonical { .. }) {
            return status;
        }
    }

    if let Some(arxiv) = &parsed.arxiv_id {
        return resolve_arxiv_identifier(arxiv, parsed, client).await;
    }

    if parsed.is_informal {
        return CitationStatus::InformalWorkingPaper {
            title: parsed.title.as_deref().unwrap_or_default().to_string(),
            authors: parsed.authors.as_deref().map(|s| s.to_string()),
            year: parsed.year.as_deref().map(|s| s.to_string()),
            marker: "Informal / Working Paper".to_string(),
        };
    }

    CitationStatus::UnindexedOrHallucinated {
        title: parsed.title.as_deref().unwrap_or(&parsed.raw).to_string(),
        authors: parsed.authors.as_deref().map(|s| s.to_string()),
        year: parsed.year.as_deref().map(|s| s.to_string()),
    }
}

async fn resolve_doi_identifier(
    doi: &str,
    parsed: &ParsedReference,
    client: &reqwest::Client,
) -> CitationStatus {
    match Fetcher::fetch_doi_with_client(client, doi).await {
        Ok(Some(entry)) => evaluate_doi_match(doi, entry, parsed),
        Ok(None) => CitationStatus::FabricatedDOI {
            doi: doi.to_string(),
            status_code: Some(404),
        },
        Err(e) if e.to_string().contains("404") => CitationStatus::FabricatedDOI {
            doi: doi.to_string(),
            status_code: Some(404),
        },
        Err(_) => CitationStatus::UnindexedOrHallucinated {
            title: parsed.title.as_deref().unwrap_or(&parsed.raw).to_string(),
            authors: parsed.authors.as_deref().map(|s| s.to_string()),
            year: parsed.year.as_deref().map(|s| s.to_string()),
        },
    }
}

fn is_preprint_or_informal(parsed: &ParsedReference) -> bool {
    if parsed.is_informal || parsed.arxiv_id.is_some() {
        return true;
    }
    if let Some(v) = &parsed.venue {
        let v_lower = v.to_lowercase();
        if v_lower.contains("tech")
            || v_lower.contains("report")
            || v_lower.contains("preprint")
            || v_lower.contains("arxiv")
            || v_lower.contains("working paper")
        {
            return true;
        }
    }
    let raw_lower = parsed.raw.to_lowercase();
    raw_lower.contains("technical report")
        || raw_lower.contains("tech rep")
        || raw_lower.contains("tech. rep")
        || raw_lower.contains("preprint")
        || raw_lower.contains("arxiv")
        || raw_lower.contains("working paper")
}

pub(crate) fn evaluate_doi_match(
    doi: &str,
    mut entry: BibEntry,
    parsed: &ParsedReference,
) -> CitationStatus {
    let resolved_title = entry.fields.get("title").cloned().unwrap_or_default();
    let sim = Matcher::score_similarity(&resolved_title, parsed.title.as_deref().unwrap_or(""));
    let text_sim = Matcher::score_similarity(&resolved_title, &parsed.raw);
    let max_sim = sim.max(text_sim);

    let is_verified_match = if max_sim >= 0.65 {
        true
    } else if max_sim < 0.40 {
        false
    } else {
        check_author_overlap(&entry, parsed.authors.as_deref())
    };

    if is_verified_match {
        let is_preprint = entry.entry_type == "misc"
            || entry
                .fields
                .get("journal")
                .is_some_and(|j| j.to_lowercase().contains("arxiv"))
            || doi.to_lowercase().contains("arxiv");

        if !is_preprint && is_preprint_or_informal(parsed) {
            entry.fields.insert(
                "dider_note".to_string(),
                format!(
                    "Originally cited as: {:?}. Upgraded to canonical publication via doi.",
                    parsed.raw
                ),
            );
        }
        ensure_standard_key(&mut entry);
        CitationStatus::VerifiedCanonical {
            source: "doi".to_string(),
            resolved_title,
            is_preprint,
            entry: Some(entry),
        }
    } else {
        CitationStatus::SemanticMismatch {
            doi: doi.to_string(),
            cited_title: parsed.title.as_deref().unwrap_or(&parsed.raw).to_string(),
            resolved_title,
            resolved_venue: entry
                .fields
                .get("journal")
                .or(entry.fields.get("booktitle"))
                .cloned(),
        }
    }
}

async fn resolve_arxiv_identifier(
    arxiv_id: &str,
    parsed: &ParsedReference,
    _client: &reqwest::Client,
) -> CitationStatus {
    match Fetcher::fetch_arxiv(arxiv_id).await {
        Ok(Some(entry)) => {
            let resolved_title = entry.fields.get("title").cloned().unwrap_or_default();
            let sim =
                Matcher::score_similarity(&resolved_title, parsed.title.as_deref().unwrap_or(""));
            let max_sim = sim.max(Matcher::score_similarity(&resolved_title, &parsed.raw));

            if max_sim >= 0.55 {
                CitationStatus::VerifiedCanonical {
                    source: "arxiv".to_string(),
                    resolved_title,
                    is_preprint: true,
                    entry: Some(entry),
                }
            } else {
                CitationStatus::SemanticMismatch {
                    doi: format!("arXiv:{}", arxiv_id),
                    cited_title: parsed.title.as_deref().unwrap_or(&parsed.raw).to_string(),
                    resolved_title,
                    resolved_venue: Some("arXiv preprint".to_string()),
                }
            }
        }
        Ok(None) => CitationStatus::FabricatedDOI {
            doi: format!("arXiv:{}", arxiv_id),
            status_code: Some(404),
        },
        Err(_) => CitationStatus::UnindexedOrHallucinated {
            title: parsed.title.as_deref().unwrap_or(&parsed.raw).to_string(),
            authors: parsed.authors.as_deref().map(|s| s.to_string()),
            year: parsed.year.as_deref().map(|s| s.to_string()),
        },
    }
}

async fn search_all_registries(
    parsed: &ParsedReference,
    client: &reqwest::Client,
    title: &str,
) -> Option<Candidate> {
    let candidates =
        crate::resolvers::resolve_by_search(client, title, parsed.authors.as_deref()).await;

    let mut best = find_best_matching_candidate(
        &candidates,
        title,
        parsed.authors.as_deref(),
        parsed.year.as_deref(),
        0.80,
    );

    let is_book_query = parsed.synthesize_entry().entry_type == "book";
    if best.is_none() || is_book_query {
        let ol_candidates = crate::openlibrary::OpenLibraryResolver::resolve_by_query(
            client,
            title,
            parsed.authors.as_deref(),
        )
        .await;
        if let Some(ol_best) = find_best_matching_candidate(
            &ol_candidates,
            title,
            parsed.authors.as_deref(),
            parsed.year.as_deref(),
            0.75,
        ) && (best.is_none() || is_book_query)
        {
            best = Some(ol_best);
        }
    }
    best
}

pub(crate) async fn resolve_by_search(
    parsed: &ParsedReference,
    client: &reqwest::Client,
) -> CitationStatus {
    let title = match &parsed.title {
        Some(t) if !t.is_empty() && crate::resolvers::is_plausible_title(t) => t,
        _ => {
            return CitationStatus::UnindexedOrHallucinated {
                title: parsed.title.as_deref().unwrap_or(&parsed.raw).to_string(),
                authors: parsed.authors.as_deref().map(|s| s.to_string()),
                year: parsed.year.as_deref().map(|s| s.to_string()),
            };
        }
    };

    if let Some(best) = search_all_registries(parsed, client, title).await {
        let is_preprint = best.url.as_ref().is_some_and(|u| u.contains("arxiv"))
            || best
                .doi
                .as_ref()
                .is_some_and(|d| d.to_lowercase().contains("arxiv"));
        let mut entry = resolve_candidate_entry(&best, client).await;

        if let Some(ref mut e) = entry
            && !is_preprint
            && (best.source == "crossref" || best.source == "dblp" || best.source == "openlibrary")
        {
            e.fields.insert(
                "dider_note".to_string(),
                format!(
                    "Originally cited as: {:?}. Upgraded to canonical publication via {}.",
                    parsed.raw, best.source
                ),
            );
        }

        // `best` is no longer borrowed as a whole, so move its title out
        // instead of cloning it; only the fallback borrows `title`.
        let resolved_title = best.title.unwrap_or_else(|| title.to_string());
        CitationStatus::VerifiedCanonical {
            source: best.source,
            resolved_title,
            is_preprint,
            entry,
        }
    } else {
        CitationStatus::UnindexedOrHallucinated {
            title: title.to_string(),
            authors: parsed.authors.as_deref().map(|s| s.to_string()),
            year: parsed.year.as_deref().map(|s| s.to_string()),
        }
    }
}

#[cfg(test)]
#[path = "refs_online_tests.rs"]
mod tests;
