//! Turns enrichment candidates that disagree with an entry into recorded
//! `<field>_alt` alternatives (see [`crate::alt_fields`]) instead of silently
//! choosing one value or dropping the others.
//!
//! A candidate is considered when its match score reaches the acceptance
//! threshold minus [`PLAUSIBLE_MARGIN`]; below the threshold it must also
//! share an author surname with the entry. Preprint records (arXiv) only
//! inform preprint entries and vice versa: a preprint and its published
//! version are different records, not a conflict (`enrich versions` finds
//! those). Values are never written over the entry's own fields.

use crate::alt_fields::{self, AltBook};
use crate::models::BibEntry;
use crate::resolvers::Candidate;
use crate::resolvers::enricher::Enricher;

/// How far below the acceptance threshold a candidate may score and still
/// count as a plausible (uncertain) alternative.
pub const PLAUSIBLE_MARGIN: f64 = 0.10;

/// Fields for which differing candidate values are recorded. Venue names
/// are left out: sources spell the same venue in many ways, so a different
/// string is no evidence of a conflict.
pub const RECORDED_FIELDS: &[&str] = &["doi", "title", "year", "volume", "pages"];

/// The lowest score a candidate may have to be recorded as an alternative.
pub fn plausible_floor(min_score: f64) -> f64 {
    min_score - PLAUSIBLE_MARGIN
}

fn candidate_value(cand: &Candidate, field: &str) -> Option<String> {
    let raw = match field {
        "doi" => cand.doi.as_deref(),
        "title" => cand.title.as_deref(),
        "year" => cand.year.as_deref(),
        "volume" => cand.volume.as_deref(),
        "pages" => cand.pages.as_deref(),
        _ => None,
    }?
    .trim();
    if raw.is_empty() {
        return None;
    }
    match field {
        "doi" | "pages" => Enricher::resolve_field_value(field, raw),
        "year" => crate::matcher::YEAR_RE
            .find(raw)
            .map(|m| m.as_str().to_string()),
        _ => Some(raw.split_whitespace().collect::<Vec<_>>().join(" ")),
    }
}

fn mentions_arxiv(value: Option<&String>) -> bool {
    value.is_some_and(|v| v.to_ascii_lowercase().contains("arxiv"))
}

fn is_arxiv_doi(doi: Option<&str>) -> bool {
    doi.is_some_and(|d| d.to_ascii_lowercase().contains("10.48550/"))
}

pub(crate) fn is_preprint_entry(entry: &BibEntry) -> bool {
    let f = &entry.fields;
    is_arxiv_doi(f.get("doi").map(String::as_str))
        || mentions_arxiv(f.get("journal"))
        || mentions_arxiv(f.get("howpublished"))
        || (f.contains_key("eprint") && !f.contains_key("journal") && !f.contains_key("booktitle"))
}

pub(crate) fn is_preprint_candidate(cand: &Candidate) -> bool {
    cand.source.eq_ignore_ascii_case("arxiv")
        || is_arxiv_doi(cand.doi.as_deref())
        || mentions_arxiv(cand.journal.as_ref())
}

fn authors_disagree(entry: &BibEntry, cand: &Candidate) -> bool {
    crate::resolvers::consensus::check_author_mismatch(
        entry.fields.get("author").map(String::as_str),
        cand.authors.first().map(String::as_str),
    )
}

/// Candidates that may contribute alternatives, best first; the order is
/// deterministic (score, then source, then title) so reruns agree.
fn plausible_candidates<'a>(
    entry: &BibEntry,
    considered: &'a [(Candidate, f64)],
    min_score: f64,
) -> Vec<&'a Candidate> {
    let floor = plausible_floor(min_score);
    let preprint = is_preprint_entry(entry);
    let mut kept: Vec<&(Candidate, f64)> = considered
        .iter()
        .filter(|(cand, score)| {
            *score >= floor
                && is_preprint_candidate(cand) == preprint
                && (*score >= min_score || !authors_disagree(entry, cand))
        })
        .collect();
    kept.sort_by(|(a, sa), (b, sb)| {
        sb.total_cmp(sa)
            .then_with(|| a.source.cmp(&b.source))
            .then_with(|| a.title.cmp(&b.title))
    });
    kept.into_iter().map(|(cand, _)| cand).collect()
}

/// Records every plausible candidate value that differs from the entry's
/// own value as an alternative, merging with alternatives already present.
/// Returns the alternative fields that were added or changed.
pub fn record_alternatives(
    entry: &mut BibEntry,
    considered: &[(Candidate, f64)],
    min_score: f64,
) -> Vec<String> {
    let candidates = plausible_candidates(entry, considered, min_score);
    let existing = AltBook::read(entry);
    if candidates.is_empty() && existing.is_empty() {
        return Vec::new();
    }
    let before = alt_fields::snapshot(entry);
    let mut book = existing;
    for cand in candidates {
        for &field in RECORDED_FIELDS {
            if entry.is_macro_reference(field) {
                continue;
            }
            let Some(value) = candidate_value(cand, field) else {
                continue;
            };
            let agrees = entry
                .fields
                .get(field)
                .is_some_and(|own| alt_fields::same_value(field, own, &value));
            if !agrees {
                book.add(field, &value, Some(&cand.source));
            }
        }
    }
    book.prune(entry);
    book.write(entry);
    alt_fields::changed_names(&before, entry)
}

#[cfg(test)]
#[path = "alternatives_tests.rs"]
mod tests;
