//! DOI records for the merge decisions of `bibfile fix`.
//!
//! Only the DOIs of possible duplicates are looked up (entries sharing a
//! title and type, or a DOI, with another entry), through dider's DOI cache.
//! A pair is merged only when the record of each DOI involved fits both
//! entries; a record that fits one entry, fits neither, or a DOI that does
//! not resolve blocks the merge and is reported with the pair. DOIs that
//! cannot be looked up (no network) leave the decision to the offline rules.

use crate::enricher::{DoiCache, DoiLookup};
use crate::matcher::Matcher;
use crate::models::{BibDatabase, BibEntry};
use crate::resolvers::consensus::{audit_title_similarity, check_author_mismatch};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

/// Title similarity (as `audit` measures it) for a record to fit an entry.
const TITLE_FIT: f64 = 0.85;
/// doi.org answers 429 (and dider's circuit breaker then stops all DOI
/// requests) when asked too fast.
const PARALLEL_LOOKUPS: usize = 2;

enum Record {
    Found(BibEntry),
    /// The DOI does not resolve (404).
    Dead,
}

/// The records found for the DOIs of possible duplicates.
#[derive(Default)]
pub struct DoiRecords {
    records: HashMap<String, Record>,
    /// DOIs that could not be looked up.
    pub unchecked: Vec<String>,
}

fn doi_of(entry: &BibEntry) -> Option<String> {
    let doi = Matcher::clean_doi(entry.fields.get("doi")?);
    (!doi.is_empty()).then_some(doi)
}

/// The record's title and authors agree with the entry's (missing fields
/// cannot disagree).
fn fits(entry: &BibEntry, record: &BibEntry) -> bool {
    let title_ok = match (entry.fields.get("title"), record.fields.get("title")) {
        (Some(t), Some(r)) => {
            // dedup's normalization makes "Multi-Cover" equal "multicover".
            crate::merger::Merger::normalize_title(t) == crate::merger::Merger::normalize_title(r)
                || audit_title_similarity(t, r) >= TITLE_FIT
        }
        _ => true,
    };
    title_ok && !check_author_mismatch(author(entry), author(record))
}

fn author(entry: &BibEntry) -> Option<&str> {
    entry.fields.get("author").map(String::as_str)
}

fn short_title(record: &BibEntry) -> String {
    let title = record.fields.get("title").map_or("?", String::as_str);
    let plain: String = title.chars().filter(|c| !matches!(c, '{' | '}')).collect();
    match plain.char_indices().nth(60) {
        Some((cut, _)) => format!("{}...", &plain[..cut]),
        None => plain,
    }
}

impl DoiRecords {
    /// Looks up the DOIs of possible duplicates in `db` (never in tests).
    pub async fn fetch(db: &BibDatabase) -> Self {
        let dois = crate::dedup::candidate_dois(db);
        let mut out = DoiRecords::default();
        if dois.is_empty() || cfg!(test) {
            return out;
        }
        if !crate::transport::current_policy().can_request_online() {
            out.unchecked = dois.into_iter().collect();
            return out;
        }
        let client = crate::transport::Transport::build_client(Duration::from_secs(12));
        let cache = DoiCache::new();
        let permits = Arc::new(tokio::sync::Semaphore::new(PARALLEL_LOOKUPS));
        let mut tasks = tokio::task::JoinSet::new();
        for doi in dois {
            let (client, cache, permits) = (client.clone(), cache.clone(), permits.clone());
            tasks.spawn(async move {
                let _permit = permits.acquire_owned().await;
                let lookup = cache.lookup(&client, &doi).await;
                (doi, lookup)
            });
        }
        while let Some(done) = tasks.join_next().await {
            let Ok((doi, lookup)) = done else {
                continue;
            };
            match lookup {
                DoiLookup::Found(record) => {
                    out.records.insert(doi, Record::Found(record));
                }
                DoiLookup::NotFound => {
                    out.records.insert(doi, Record::Dead);
                }
                DoiLookup::Unreachable | DoiLookup::Malformed => out.unchecked.push(doi),
            }
        }
        out.unchecked.sort();
        out
    }

    /// Why the records of the pair's DOIs contradict merging `a` and `b`.
    pub fn check(&self, a: &BibEntry, b: &BibEntry) -> Option<String> {
        let mut dois: Vec<String> = [a, b].iter().filter_map(|e| doi_of(e)).collect();
        dois.dedup();
        for doi in dois {
            let record = match self.records.get(&doi) {
                None => continue,
                Some(Record::Dead) => return Some(format!("DOI {doi} does not resolve")),
                Some(Record::Found(record)) => record,
            };
            let title = short_title(record);
            match (fits(a, record), fits(b, record)) {
                (true, true) => {}
                (true, false) => {
                    return Some(format!(
                        "DOI {doi} is \"{title}\": fits [{}], not [{}]",
                        a.key, b.key
                    ));
                }
                (false, true) => {
                    return Some(format!(
                        "DOI {doi} is \"{title}\": fits [{}], not [{}]",
                        b.key, a.key
                    ));
                }
                (false, false) => {
                    return Some(format!("DOI {doi} is \"{title}\": fits neither entry"));
                }
            }
        }
        None
    }

    #[cfg(test)]
    fn with(records: Vec<(&str, Option<BibEntry>)>) -> Self {
        let records = records
            .into_iter()
            .map(|(doi, r)| (doi.to_string(), r.map_or(Record::Dead, Record::Found)))
            .collect();
        DoiRecords {
            records,
            unchecked: Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paper(key: &str, title: &str, author: &str, doi: &str) -> BibEntry {
        let mut e = BibEntry::new(key, "article");
        e.fields.insert("title".into(), title.into());
        e.fields.insert("author".into(), author.into());
        e.fields.insert("doi".into(), doi.into());
        e
    }

    #[test]
    fn the_record_decides_which_entry_owns_a_doi() {
        let record = paper(
            "rec",
            "Reliable Spanners for Metric Spaces",
            "S. Har-Peled and M. Mendel",
            "",
        );
        let records = DoiRecords::with(vec![("10.1/x", Some(record)), ("10.1/dead", None)]);
        let right = paper(
            "right",
            "Reliable spanners for metric spaces",
            "Sariel Har-Peled and Manor Mendel",
            "10.1/x",
        );
        let wrong = paper(
            "wrong",
            "Net and prune",
            "S. Har-Peled and B. Raichel",
            "10.1/x",
        );
        let copy = paper(
            "copy",
            "Reliable Spanners for Metric Spaces",
            "S. Har-Peled and M. Mendel",
            "https://doi.org/10.1/X",
        );
        assert_eq!(records.check(&right, &copy), None);
        let hyphen = paper(
            "h",
            "Reliable Span-ners for Metric Spaces",
            "Har-Peled, Sariel",
            "10.1/x",
        );
        assert_eq!(
            records.check(&hyphen, &right),
            None,
            "hyphenation and name format"
        );
        assert_eq!(
            records.check(&wrong, &right).as_deref(),
            Some(
                "DOI 10.1/x is \"Reliable Spanners for Metric Spaces\": fits [right], not [wrong]"
            )
        );
        let dead = paper("dead", "Anything", "A. B", "10.1/dead");
        assert_eq!(
            records.check(&dead, &dead).as_deref(),
            Some("DOI 10.1/dead does not resolve")
        );
        let unknown = paper("u", "Anything", "A. B", "10.1/unknown");
        assert_eq!(
            records.check(&unknown, &unknown),
            None,
            "unknown DOIs leave the offline rules"
        );
    }
}
