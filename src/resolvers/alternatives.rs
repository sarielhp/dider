//! Turns enrichment candidates that disagree with an entry into recorded
//! `<field>_alt` alternatives (see [`crate::alt_fields`]) instead of silently
//! choosing one value or dropping the others.
//!
//! A candidate is considered when its match score reaches the acceptance
//! threshold minus [`PLAUSIBLE_MARGIN`], and only when it is a plausible
//! match for the same work: its authors must not disagree with the
//! entry's, its year must be within the matcher's plausible gap, its
//! venue must not clearly disagree, and it
//! must not rest on weak evidence alone (a generic/short title or a sole
//! very common surname with no corroborating venue, pages, publisher or
//! ISBN). Other versions of the work are skipped: a preprint, conference
//! paper, journal article or book record only informs an entry of the
//! same kind (`enrich versions` finds the others). The record of the
//! entry's own DOI is exempt from these checks. Values are never written
//! over the entry's own fields.

use crate::alt_fields::{self, AltBook};
use crate::matcher::Matcher;
use crate::models::BibEntry;
use crate::resolvers::Candidate;
use crate::resolvers::enricher::{DoiCache, DoiLookup, Enricher};
use reqwest::Client;
use std::collections::HashMap;

/// How far below the acceptance threshold a candidate may score and still
/// count as a plausible (uncertain) alternative.
pub const PLAUSIBLE_MARGIN: f64 = 0.10;

/// Fields for which differing candidate values are recorded. Venue names
/// are left out: sources spell the same venue in many ways, so a different
/// string is no evidence of a conflict.
pub const RECORDED_FIELDS: &[&str] = &["doi", "title", "year", "volume", "pages"];

/// Source label of the record the entry's own DOI resolves to. That record
/// is always considered (within the plausible band): it says what the DOI
/// actually names, whatever its authors or publication type.
pub const OWN_DOI_SOURCE: &str = "doi2bib";

/// Fields recorded only when the entry already has a value: enrichment
/// never fills them, so an alternative without a base would just be the
/// accepted value in the wrong field.
const NEEDS_BASE: &[&str] = &["title", "year"];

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

/// A preprint, conference paper, journal article and book of the same work
/// are different versions (`enrich versions` finds them), not conflicts.
pub(crate) fn is_other_version(entry: &BibEntry, cand: &Candidate) -> bool {
    use crate::resolvers::CandidateType::Other;
    if is_preprint_candidate(cand) != is_preprint_entry(entry) {
        return true;
    }
    let own = Candidate::from_bib_entry(entry, "entry").candidate_type();
    let theirs = cand.candidate_type();
    own != Other && theirs != Other && own != theirs
}

fn authors_disagree(entry: &BibEntry, cand: &Candidate) -> bool {
    let joined = (!cand.authors.is_empty()).then(|| cand.authors.join(" and "));
    crate::resolvers::consensus::check_author_mismatch(
        entry.fields.get("author").map(String::as_str),
        joined.as_deref(),
    )
}

fn years_disagree(entry: &BibEntry, cand: &Candidate) -> bool {
    Matcher::entry_year_gap(entry, cand)
        .is_some_and(|gap| gap > crate::matcher::MAX_PLAUSIBLE_YEAR_GAP)
}

/// Same-work gate for alternatives: a high (or merely plausible) score
/// built on title agreement alone does not make a candidate the same
/// work. Author disagreement (when both sides name authors), a year gap
/// beyond the plausible range, a clear venue mismatch, and weak
/// title/author evidence all disqualify it, whatever score it arrived
/// with.
fn is_plausible_same_work(entry: &BibEntry, cand: &Candidate) -> bool {
    !authors_disagree(entry, cand)
        && !years_disagree(entry, cand)
        && !Matcher::venue_mismatches(entry, cand)
        && !Matcher::has_weak_evidence(entry, cand)
}

/// Candidates that may contribute alternatives, best first; the order is
/// deterministic (score, then source, then title) so reruns agree.
fn plausible_candidates<'a>(
    entry: &BibEntry,
    considered: &'a [(Candidate, f64)],
    min_score: f64,
) -> Vec<&'a Candidate> {
    let floor = plausible_floor(min_score);
    let mut kept: Vec<&(Candidate, f64)> = considered
        .iter()
        .filter(|(cand, score)| {
            *score >= floor
                && (cand.source == OWN_DOI_SOURCE
                    || (!is_other_version(entry, cand) && is_plausible_same_work(entry, cand)))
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
            if entry.is_macro_reference(field)
                || (NEEDS_BASE.contains(&field) && !entry.fields.contains_key(field))
            {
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

/// Keeps only trustworthy alternatives: drops every candidate carrying
/// the DOI that failed verification (`rejected_doi`: a 404 or a record of
/// another work), strips the DOI of any other candidate whose DOI doi.org
/// does not resolve, and drops a candidate whose DOI could not be checked
/// (doi.org unreachable), so a later run decides. Each distinct DOI is
/// looked up once.
pub(crate) async fn screen_considered(
    client: &Client,
    doi_cache: &DoiCache,
    rejected_doi: Option<String>,
    mut considered: Vec<(Candidate, f64)>,
) -> Vec<(Candidate, f64)> {
    let doi_of = |c: &Candidate| c.doi.as_deref().map(Matcher::clean_doi);
    if let Some(rejected) = rejected_doi {
        considered.retain(|(c, _)| doi_of(c).as_deref() != Some(rejected.as_str()));
    }
    // DOI -> Some(resolves) when doi.org answered, None when unreachable.
    let mut status: HashMap<String, Option<bool>> = HashMap::new();
    let dois: std::collections::BTreeSet<String> =
        considered.iter().filter_map(|(c, _)| doi_of(c)).collect();
    for doi in dois {
        let answer = match doi_cache.lookup(client, &doi).await {
            DoiLookup::Found(_) => Some(true),
            DoiLookup::Unreachable => None,
            DoiLookup::NotFound | DoiLookup::Malformed => Some(false),
        };
        status.insert(doi, answer);
    }
    apply_doi_status(&mut considered, &status);
    considered
}

/// Applies doi.org answers (`Some(resolves)`, `None` = unreachable) to the
/// candidates: an unresolved DOI is stripped, an unchecked one drops its
/// candidate.
fn apply_doi_status(
    considered: &mut Vec<(Candidate, f64)>,
    status: &HashMap<String, Option<bool>>,
) {
    considered.retain_mut(|(cand, _)| {
        let doi = cand.doi.as_deref().map(Matcher::clean_doi);
        match doi.and_then(|doi| status.get(&doi).copied()) {
            Some(None) => return false,
            Some(Some(false)) => cand.doi = None,
            _ => {}
        }
        true
    });
}

#[cfg(test)]
#[path = "alternatives_tests.rs"]
mod tests;
