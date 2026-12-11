//! Removes duplicate entries within a single bibliography.
//!
//! Matching is deliberately conservative because removal is destructive.
//! Candidates are entries with identical content, a shared DOI, or a shared
//! normalized title and entry type. A candidate is merged only when no core
//! field disagrees: author and editor surnames (in order), title, year,
//! volume, number, pages, and the edition its venue names (`SODA_1999` vs
//! `SODA_2000`: a year or ordinal in the journal or booktitle, with `@string`
//! macros expanded). A title match must also be confirmed: both entries name
//! authors, or neither does and both name editors and a year (generic titles
//! such as "Preface" are common). A candidate that fails these checks
//! is reported as a suspected duplicate and both entries are kept. Fuzzy
//! title matches are never considered, and same-title entries of different
//! types (conference vs. journal version, arXiv preprint) are kept apart.

use crate::matcher::Matcher;
use crate::merger::Merger;
use crate::models::{BibDatabase, BibEntry};
use crate::resolvers::crossref_updates::{UPDATE_FIELD, update_field_is_for};
use std::collections::{BTreeSet, HashMap};

/// An entry folded into an earlier one.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct RemovedDuplicate {
    pub removed: String,
    pub kept: String,
    pub reason: &'static str,
    /// Fields the kept entry took over from the removed copy.
    pub filled: Vec<String>,
    /// Non-core fields both copies had with different values; the kept
    /// entry's value was retained.
    pub differing: Vec<String>,
}

/// A likely duplicate that was not merged because the checks failed.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct SuspectedDuplicate {
    pub key: String,
    pub other: String,
    pub reason: &'static str,
    pub conflicts: Vec<String>,
}

#[derive(Debug, Default, Clone, serde::Serialize)]
pub struct DedupReport {
    pub removed: Vec<RemovedDuplicate>,
    pub suspected: Vec<SuspectedDuplicate>,
}

impl DedupReport {
    pub fn is_empty(&self) -> bool {
        self.removed.is_empty() && self.suspected.is_empty()
    }
}

const CORE_FIELDS: &[&str] = &[
    "author", "editor", "title", "year", "volume", "number", "pages",
];
const VENUE_FIELDS: &[&str] = &["journal", "journaltitle", "booktitle"];

enum Verdict {
    Merge(usize, &'static str),
    Suspect(usize, &'static str, Vec<String>),
    Distinct,
}

/// Checks a candidate pair against the records of its DOIs: `Some(reason)`
/// when a record contradicts the pair (the DOI fits only one entry, fits
/// neither, or does not resolve); `None` when it agrees or nothing is known.
pub type DoiChecker<'a> = dyn Fn(&BibEntry, &BibEntry) -> Option<String> + Sync + 'a;

#[derive(Default)]
struct SurvivorIndex<'a> {
    identical: HashMap<String, usize>,
    dois: HashMap<String, usize>,
    titles: HashMap<(String, String), Vec<usize>>,
    /// `@string` name (lowercase) -> value, to read venues like `SODA_1999`.
    macros: HashMap<String, String>,
    doi_check: Option<&'a DoiChecker<'a>>,
}

impl SurvivorIndex<'_> {
    fn add(&mut self, idx: usize, entry: &BibEntry) {
        self.identical.entry(fingerprint(entry)).or_insert(idx);
        if let Some(doi) = entry_doi(entry) {
            self.dois.entry(doi).or_insert(idx);
        }
        if let Some(key) = title_key(entry) {
            let slot = self.titles.entry(key).or_default();
            if !slot.contains(&idx) {
                slot.push(idx);
            }
        }
    }

    fn judge(&self, entry: &BibEntry, survivors: &[BibEntry]) -> Verdict {
        if let Some(&idx) = self.identical.get(&fingerprint(entry)) {
            return Verdict::Merge(idx, "identical entry");
        }
        let mut suspect = None;
        if let Some(doi) = entry_doi(entry)
            && let Some(&idx) = self.dois.get(&doi)
        {
            let conflicts = self.conflicts(entry, &survivors[idx]);
            if conflicts.is_empty() {
                return Verdict::Merge(idx, "same DOI");
            }
            suspect = Some(Verdict::Suspect(idx, "same DOI", conflicts));
        }
        let candidates = title_key(entry).and_then(|k| self.titles.get(&k));
        for &idx in candidates.into_iter().flatten() {
            let other = &survivors[idx];
            if !dois_agree(entry, other) {
                continue;
            }
            let mut conflicts = self.conflicts(entry, other);
            if conflicts.is_empty() && !title_match_confirmed(entry, other) {
                conflicts.push("authors (or editors and year) not on both to confirm".to_string());
            }
            if conflicts.is_empty() {
                return Verdict::Merge(idx, "same title, type, and authors");
            }
            suspect.get_or_insert(Verdict::Suspect(idx, "same title and type", conflicts));
        }
        suspect.unwrap_or(Verdict::Distinct)
    }

    /// Core fields that disagree, plus `venue edition` when the venues name
    /// different years or ordinals, or name editions that cannot be compared
    /// (`SODA_1999` vs `11th`).
    fn conflicts(&self, a: &BibEntry, b: &BibEntry) -> Vec<String> {
        let mut found = core_conflicts(a, b);
        let (ea, eb) = (self.edition(a), self.edition(b));
        let clash = |x: &BTreeSet<String>, y: &BTreeSet<String>| {
            !x.is_empty() && !y.is_empty() && x.is_disjoint(y)
        };
        // Both name an edition but share no year or ordinal: unverifiable.
        let named = |e: &(BTreeSet<String>, BTreeSet<String>)| !e.0.is_empty() || !e.1.is_empty();
        let shared = !ea.0.is_disjoint(&eb.0) || !ea.1.is_disjoint(&eb.1);
        if clash(&ea.0, &eb.0) || clash(&ea.1, &eb.1) || (named(&ea) && named(&eb) && !shared) {
            found.push("venue edition".to_string());
        }
        found.extend(self.doi_check.and_then(|check| check(a, b)));
        found
    }

    /// Years and ordinals named by the entry's venue, macros expanded.
    fn edition(&self, entry: &BibEntry) -> (BTreeSet<String>, BTreeSet<String>) {
        let mut text = String::new();
        for value in VENUE_FIELDS.iter().filter_map(|f| field(entry, f)) {
            text.push_str(value);
            for part in value.split('#') {
                if let Some(expansion) = self.macros.get(&part.trim().to_lowercase()) {
                    text.push(' ');
                    text.push_str(expansion);
                }
            }
            text.push(' ');
        }
        years_and_ordinals(&text)
    }
}

/// The years (`1999`) and ordinals (`7th`) in `text`, read from maximal digit
/// runs so `SODA_1999` and `'98, 1998` both count.
fn years_and_ordinals(text: &str) -> (BTreeSet<String>, BTreeSet<String>) {
    let (mut years, mut ordinals) = (BTreeSet::new(), BTreeSet::new());
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if !chars[i].is_ascii_digit() {
            i += 1;
            continue;
        }
        let start = i;
        while i < chars.len() && chars[i].is_ascii_digit() {
            i += 1;
        }
        let run: String = chars[start..i].iter().collect();
        let suffix: String = chars[i..chars.len().min(i + 2)]
            .iter()
            .collect::<String>()
            .to_lowercase();
        if run.len() == 4 && (run.starts_with("19") || run.starts_with("20")) {
            years.insert(run);
        } else if matches!(suffix.as_str(), "st" | "nd" | "rd" | "th") {
            ordinals.insert(run.trim_start_matches('0').to_string());
        }
    }
    (years, ordinals)
}

/// Collapses duplicates into their first occurrence, filling the survivor's
/// missing fields from each removed copy and recording the removed key as a
/// former key. A manually verified copy is preferred as the survivor.
pub fn remove_duplicates(db: &mut BibDatabase) -> DedupReport {
    remove_duplicates_checked(db, None)
}

/// Like [`remove_duplicates`], with `doi_check` consulted for every pair
/// that would merge or is suspected (identical copies always merge).
pub fn remove_duplicates_checked<'a>(
    db: &mut BibDatabase,
    doi_check: Option<&'a DoiChecker<'a>>,
) -> DedupReport {
    let mut survivors: Vec<BibEntry> = Vec::with_capacity(db.entries.len());
    let mut index = SurvivorIndex {
        macros: db
            .macros
            .iter()
            .map(|(k, v)| (k.to_lowercase(), v.clone()))
            .collect(),
        doi_check,
        ..SurvivorIndex::default()
    };
    let mut report = DedupReport::default();
    for entry in std::mem::take(&mut db.entries) {
        match index.judge(&entry, &survivors) {
            Verdict::Merge(idx, reason) => {
                let removed = absorb(&mut survivors[idx], entry, reason);
                index.add(idx, &survivors[idx]);
                report.removed.push(removed);
            }
            Verdict::Suspect(idx, reason, conflicts) => {
                report.suspected.push(SuspectedDuplicate {
                    key: entry.key.clone(),
                    other: survivors[idx].key.clone(),
                    reason,
                    conflicts,
                });
                index.add(survivors.len(), &entry);
                survivors.push(entry);
            }
            Verdict::Distinct => {
                index.add(survivors.len(), &entry);
                survivors.push(entry);
            }
        }
    }
    db.entries = survivors;
    report
}

/// The DOIs of entries that share a normalized title and type, or a DOI,
/// with another entry: the only DOIs a merge decision can depend on.
pub fn candidate_dois(db: &BibDatabase) -> BTreeSet<String> {
    let mut by_title: HashMap<(String, String), Vec<&BibEntry>> = HashMap::new();
    let mut by_doi: HashMap<String, usize> = HashMap::new();
    for entry in &db.entries {
        if let Some(key) = title_key(entry) {
            by_title.entry(key).or_default().push(entry);
        }
        if let Some(doi) = entry_doi(entry) {
            *by_doi.entry(doi).or_default() += 1;
        }
    }
    let mut dois: BTreeSet<String> = by_doi
        .into_iter()
        .filter(|(_, n)| *n > 1)
        .map(|(d, _)| d)
        .collect();
    for group in by_title.values().filter(|g| g.len() > 1) {
        dois.extend(group.iter().filter_map(|e| entry_doi(e)));
    }
    dois
}

/// One line per distinct (removed, kept, reason), so a key repeated many
/// times is reported once with a count, then one line per suspected pair.
pub fn summarize(report: &DedupReport) -> Vec<String> {
    let mut groups: Vec<(&RemovedDuplicate, usize)> = Vec::new();
    for dup in &report.removed {
        let same = |g: &RemovedDuplicate| {
            g.removed == dup.removed && g.kept == dup.kept && g.reason == dup.reason
        };
        match groups.iter_mut().find(|(g, _)| same(g)) {
            Some((_, count)) => *count += 1,
            None => groups.push((dup, 1)),
        }
    }
    let mut lines: Vec<String> = groups
        .into_iter()
        .map(|(d, n)| removed_line(d, n))
        .collect();
    lines.extend(report.suspected.iter().map(|s| {
        format!(
            "suspected duplicate [{}] of [{}] ({}), not merged: {}",
            s.key,
            s.other,
            s.reason,
            s.conflicts.join(", ")
        )
    }));
    lines
}

fn removed_line(d: &RemovedDuplicate, n: usize) -> String {
    let mut line = if n == 1 {
        format!("removed duplicate [{}]", d.removed)
    } else {
        format!("removed {n} duplicates of [{}]", d.removed)
    };
    line.push_str(&format!(" (kept [{}]: {})", d.kept, d.reason));
    if !d.filled.is_empty() {
        line.push_str(&format!("; filled {}", d.filled.join(", ")));
    }
    if !d.differing.is_empty() {
        line.push_str(&format!(
            "; kept [{}]'s differing {}",
            d.kept,
            d.differing.join(", ")
        ));
    }
    line
}

fn absorb(
    survivor: &mut BibEntry,
    mut duplicate: BibEntry,
    reason: &'static str,
) -> RemovedDuplicate {
    if duplicate.is_manually_verified() && !survivor.is_manually_verified() {
        std::mem::swap(survivor, &mut duplicate);
    }
    let (mut filled, differing) = field_differences(survivor, &duplicate);
    let own_update = survivor.fields.get(UPDATE_FIELD).cloned();
    Merger::absorb_duplicate(survivor, &duplicate);
    merge_keywords(survivor, &duplicate);
    if survivor.fields.get(UPDATE_FIELD) != own_update.as_ref() {
        filled.push(UPDATE_FIELD.to_string());
        filled.sort();
    }
    keep_foreign_update_notice(survivor, &duplicate);
    // Nothing is lost: values the kept entry overrides stay as comments.
    for name in &differing {
        // One line: a line break would end the comment.
        let value = duplicate.fields[name]
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        let shown = if duplicate.is_macro_reference(name) {
            value
        } else {
            format!("{{{value}}}")
        };
        let line = format!("% dider: merged [{}] had {name} = {shown}", duplicate.key);
        if !survivor.leading_comments.contains(&line) {
            survivor.leading_comments.push(line);
        }
    }
    RemovedDuplicate {
        removed: duplicate.key,
        kept: survivor.key.clone(),
        reason,
        filled,
        differing,
    }
}

/// A duplicate's `dider_update` recorded for a DOI other than the
/// survivor's is not merged into the field; it stays as a comment so a
/// retraction flag is never dropped silently.
fn keep_foreign_update_notice(survivor: &mut BibEntry, duplicate: &BibEntry) {
    let Some(value) = duplicate.fields.get(UPDATE_FIELD) else {
        return;
    };
    let doi = survivor.fields.get("doi").map_or("", String::as_str);
    if update_field_is_for(value, doi) {
        return;
    }
    let line = format!(
        "% dider: merged [{}] had {UPDATE_FIELD} = {{{}}}",
        duplicate.key,
        squash(value)
    );
    if !survivor.leading_comments.contains(&line) {
        survivor.leading_comments.push(line);
    }
}

/// Adds the duplicate's keywords the survivor lacks (comma-separated lists).
fn merge_keywords(survivor: &mut BibEntry, duplicate: &BibEntry) {
    let Some(extra) = duplicate.fields.get("keywords") else {
        return;
    };
    let mut list: Vec<String> = survivor
        .fields
        .get("keywords")
        .map(|k| k.split(',').map(|w| w.trim().to_string()).collect())
        .unwrap_or_default();
    list.retain(|w| !w.is_empty());
    let mut changed = false;
    for word in extra.split(',').map(str::trim).filter(|w| !w.is_empty()) {
        let norm = |w: &str| {
            w.split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .to_lowercase()
        };
        if !list.iter().any(|w| norm(w) == norm(word)) {
            list.push(word.split_whitespace().collect::<Vec<_>>().join(" "));
            changed = true;
        }
    }
    if changed {
        survivor
            .fields
            .insert("keywords".to_string(), list.join(", "));
    }
}

/// `*_alt` alternatives are united by the merge, so they are neither
/// filled nor differing.
fn is_bibliographic(name: &str) -> bool {
    !name.starts_with("dider_") && name != "keywords" && !crate::alt_fields::is_alt_field(name)
}

/// Fields `dup` would fill in `kept`, and non-core fields whose values differ.
fn field_differences(kept: &BibEntry, dup: &BibEntry) -> (Vec<String>, Vec<String>) {
    let mut filled = Vec::new();
    let mut differing = Vec::new();
    for (name, value) in &dup.fields {
        if !is_bibliographic(name) || value.trim().is_empty() {
            continue;
        }
        match field(kept, name) {
            None => filled.push(name.clone()),
            Some(own) if !CORE_FIELDS.contains(&name.as_str()) && squash(own) != squash(value) => {
                differing.push(name.clone());
            }
            Some(_) => {}
        }
    }
    filled.sort();
    differing.sort();
    (filled, differing)
}

fn squash(value: &str) -> String {
    value.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Entry type plus every bibliographic field, whitespace-normalized.
fn fingerprint(entry: &BibEntry) -> String {
    let mut fields: Vec<(&String, String)> = entry
        .fields
        .iter()
        .filter(|(k, v)| is_bibliographic(k) && !v.trim().is_empty())
        .map(|(k, v)| (k, squash(v)))
        .collect();
    fields.sort();
    let mut print = entry.entry_type.to_ascii_lowercase();
    for (k, v) in fields {
        print.push('\u{1}');
        print.push_str(k);
        print.push('=');
        print.push_str(&v);
    }
    print
}

fn entry_doi(entry: &BibEntry) -> Option<String> {
    let doi = Matcher::clean_doi(entry.fields.get("doi")?);
    (!doi.is_empty()).then_some(doi)
}

fn title_key(entry: &BibEntry) -> Option<(String, String)> {
    let norm = Merger::normalize_title(entry.fields.get("title")?);
    (!norm.is_empty()).then(|| (norm, entry.entry_type.to_ascii_lowercase()))
}

fn field<'a>(entry: &'a BibEntry, name: &str) -> Option<&'a str> {
    entry
        .fields
        .get(name)
        .map(|v| v.trim())
        .filter(|v| !v.is_empty())
}

fn dois_agree(a: &BibEntry, b: &BibEntry) -> bool {
    match (entry_doi(a), entry_doi(b)) {
        (Some(x), Some(y)) => x == y,
        _ => true,
    }
}

/// A title match is trusted only when both copies name authors (which then
/// agree), or neither does and both name editors and a year (which agree).
fn title_match_confirmed(a: &BibEntry, b: &BibEntry) -> bool {
    let both = |name| field(a, name).is_some() && field(b, name).is_some();
    let either = |name| field(a, name).is_some() || field(b, name).is_some();
    both("author") || (!either("author") && both("editor") && both("year"))
}

/// Core fields present in both entries whose values disagree.
fn core_conflicts(a: &BibEntry, b: &BibEntry) -> Vec<String> {
    CORE_FIELDS
        .iter()
        .filter(|name| match (field(a, name), field(b, name)) {
            (Some(x), Some(y)) => core_value(name, x) != core_value(name, y),
            _ => false,
        })
        .map(|name| name.to_string())
        .collect()
}

fn core_value(name: &str, value: &str) -> String {
    match name {
        // Surnames in order: author order is part of the citation.
        "author" | "editor" => Matcher::extract_lastnames(value)
            .into_iter()
            .filter(|n| n != "others" && n != "al")
            .collect::<Vec<_>>()
            .join(" "),
        "title" => Merger::normalize_title(value),
        "pages" => normalize_pages(value),
        _ => value
            .chars()
            .filter(|c| !matches!(c, '{' | '}' | '"') && !c.is_whitespace())
            .collect::<String>()
            .to_lowercase(),
    }
}

/// `12--34`, `12-34` and `12–34` compare equal.
fn normalize_pages(value: &str) -> String {
    let mut out = String::new();
    for c in value.chars().filter(|c| !c.is_whitespace()) {
        let c = if matches!(c, '–' | '—' | '-') {
            '-'
        } else {
            c
        };
        if !(c == '-' && out.ends_with('-')) {
            out.push(c.to_ascii_lowercase());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(key: &str, ty: &str, fields: &[(&str, &str)]) -> BibEntry {
        let mut e = BibEntry::new(key, ty);
        for (k, v) in fields {
            e.set_field(k, v);
        }
        e
    }

    fn db_of(entries: Vec<BibEntry>) -> BibDatabase {
        let mut db = BibDatabase::new();
        for e in entries {
            db.insert(e);
        }
        db
    }

    fn keys(db: &BibDatabase) -> Vec<&str> {
        db.iter().map(|e| e.key.as_str()).collect()
    }

    #[test]
    fn removes_same_doi_and_fills_fields() {
        let mut db = db_of(vec![
            entry("a", "article", &[("title", "Foo"), ("doi", "10.1/X")]),
            entry(
                "b",
                "misc",
                &[("doi", "https://doi.org/10.1/x"), ("pages", "1--2")],
            ),
        ]);
        let report = remove_duplicates(&mut db);
        assert_eq!(keys(&db), vec!["a"]);
        let removed = &report.removed[0];
        assert_eq!(removed.removed, "b");
        assert_eq!(removed.reason, "same DOI");
        assert_eq!(removed.filled, vec!["pages"]);
        let kept = db.get("a").unwrap();
        assert_eq!(kept.fields.get("pages").map(String::as_str), Some("1--2"));
        assert_eq!(kept.entry_type, "article");
        assert!(kept.former_keys.contains(&"b".to_string()));
    }

    #[test]
    fn same_doi_with_conflicting_title_is_only_suspected() {
        let mut db = db_of(vec![
            entry(
                "a",
                "article",
                &[("title", "Foo"), ("doi", "10.1/x"), ("year", "2001")],
            ),
            entry(
                "b",
                "article",
                &[("title", "Bar"), ("doi", "10.1/x"), ("year", "2003")],
            ),
        ]);
        let report = remove_duplicates(&mut db);
        assert_eq!(keys(&db), vec!["a", "b"]);
        assert!(report.removed.is_empty());
        let s = &report.suspected[0];
        assert_eq!((s.key.as_str(), s.other.as_str()), ("b", "a"));
        assert_eq!(s.conflicts, vec!["title", "year"]);
    }

    #[test]
    fn title_match_requires_the_same_authors_in_the_same_order() {
        let mut db = db_of(vec![
            entry(
                "a",
                "article",
                &[
                    ("title", "{On} Foo-Bar"),
                    ("year", "2020"),
                    ("author", "Ann Smith and Bo Lee"),
                ],
            ),
            entry(
                "same",
                "article",
                &[("title", "On Foo Bar"), ("author", "Smith, A. and Lee, B.")],
            ),
            entry(
                "year-only",
                "article",
                &[("title", "on foo bar"), ("year", "2020")],
            ),
            entry(
                "swapped",
                "article",
                &[("title", "On Foo Bar"), ("author", "Lee, B. and Smith, A.")],
            ),
            entry(
                "other",
                "article",
                &[("title", "On Foo Bar"), ("author", "Carl Jones")],
            ),
            entry("bare", "article", &[("title", "On Foo Bar")]),
        ]);
        let report = remove_duplicates(&mut db);
        assert_eq!(
            keys(&db),
            vec!["a", "year-only", "swapped", "other", "bare"]
        );
        assert_eq!(
            report.removed.len(),
            1,
            "only the same authors in order merge"
        );
        let suspects: Vec<_> = report
            .suspected
            .iter()
            .map(|s| (s.key.as_str(), s.conflicts.join(",")))
            .collect();
        let unconfirmed = "authors (or editors and year) not on both to confirm".to_string();
        assert_eq!(
            suspects,
            vec![
                ("year-only", unconfirmed.clone()),
                ("swapped", "author".to_string()),
                ("other", "author".to_string()),
                ("bare", unconfirmed),
            ]
        );
    }

    #[test]
    fn different_editions_of_a_venue_block_a_merge() {
        let paper = |key: &str, booktitle: &str| {
            entry(
                key,
                "inproceedings",
                &[
                    ("title", "Exact Algorithms for Shells"),
                    ("author", "P. Agarwal and B. Aronov"),
                    ("booktitle", booktitle),
                ],
            )
        };
        let mut db = db_of(vec![
            paper("old", "SODA_1999"),
            paper("new", "SODA_2000"),
            paper("spelled", "{Proc. 11th ACM-SIAM Sympos. Discrete Algs.}"),
        ]);
        db.macros.push((
            "SODA_2000".into(),
            "{Proc. 11th ACM-SIAM Sympos. Discrete Algs. 2000}".into(),
        ));
        let report = remove_duplicates(&mut db);
        assert_eq!(keys(&db), vec!["old", "new"], "{report:?}");
        assert_eq!(report.suspected[0].conflicts, vec!["venue edition"]);
        // The spelled-out venue agrees with SODA_2000 (11th) only.
        assert_eq!(report.removed[0].removed, "spelled");
        assert_eq!(report.removed[0].kept, "new");
    }

    #[test]
    fn padded_macro_expansion_still_reads_its_edition() {
        // The edition check expands venue macros and reads digit runs,
        // so trailing padding in the definition changes nothing.
        let paper = |key: &str, booktitle: &str| {
            entry(
                key,
                "inproceedings",
                &[
                    ("title", "Exact Algorithms for Shells"),
                    ("author", "P. Agarwal and B. Aronov"),
                    ("booktitle", booktitle),
                ],
            )
        };
        let mut db = db_of(vec![
            paper("old", "SODA_1999"),
            paper("new", "SODA_2000"),
            paper("spelled", "{Proc. 11th ACM-SIAM Sympos. Discrete Algs.}"),
        ]);
        db.macros.push((
            "SODA_2000".into(),
            "Proc. 11th ACM-SIAM Sympos. Discrete Algs. 2000 ".into(),
        ));
        let report = remove_duplicates(&mut db);
        assert_eq!(keys(&db), vec!["old", "new"], "{report:?}");
        assert_eq!(report.suspected[0].conflicts, vec!["venue edition"]);
        assert_eq!(report.removed[0].removed, "spelled");
        assert_eq!(report.removed[0].kept, "new");
    }

    #[test]
    fn doi_records_can_veto_a_merge() {
        let paper = |key: &str, title: &str| {
            entry(
                key,
                "article",
                &[("title", title), ("author", "A. Smith"), ("doi", "10.1/x")],
            )
        };
        let mut wrong = paper("wrong", "Real Title");
        wrong.fields.insert("year".into(), "2001".into());
        let mut db = db_of(vec![paper("right", "Real Title"), wrong]);
        assert_eq!(
            candidate_dois(&db).into_iter().collect::<Vec<_>>(),
            vec!["10.1/x"]
        );
        let check = |a: &BibEntry, b: &BibEntry| {
            (a.key == "wrong" || b.key == "wrong")
                .then(|| "DOI 10.1/x fits [right] only".to_string())
        };
        let report = remove_duplicates_checked(&mut db, Some(&check));
        assert!(report.removed.is_empty());
        assert_eq!(
            report.suspected[0].conflicts,
            vec!["DOI 10.1/x fits [right] only"]
        );
    }

    #[test]
    fn merging_loses_nothing() {
        let mut db = db_of(vec![
            entry(
                "kept",
                "article",
                &[
                    ("title", "Foo"),
                    ("author", "A. Smith"),
                    ("note", "In submission"),
                    ("keywords", "spanners, nets"),
                ],
            ),
            entry(
                "gone",
                "article",
                &[
                    ("title", "Foo"),
                    ("author", "A. Smith"),
                    ("note", "a\n     manuscript"),
                    ("keywords", "Nets, well-separated\n   pairs"),
                ],
            ),
        ]);
        let report = remove_duplicates(&mut db);
        assert_eq!(report.removed.len(), 1);
        let kept = &db.entries[0];
        assert_eq!(
            kept.fields["keywords"],
            "spanners, nets, well-separated pairs"
        );
        assert_eq!(
            kept.leading_comments,
            vec!["% dider: merged [gone] had note = {a manuscript}"]
        );
        assert_eq!(kept.fields["note"], "In submission");
    }

    #[test]
    fn edition_reading_handles_macro_names_and_ordinals() {
        let (years, ordinals) = years_and_ordinals("SODA_1999 7th FOCS '98, 1998 LNCS 4321 23rd");
        assert_eq!(years.into_iter().collect::<Vec<_>>(), vec!["1998", "1999"]);
        assert_eq!(ordinals.into_iter().collect::<Vec<_>>(), vec!["23", "7"]);
    }

    #[test]
    fn unauthored_entries_need_editors_and_year() {
        let book = |key: &str, extra: &[(&str, &str)]| {
            let mut fields = vec![("title", "Handbook of Geometry")];
            fields.extend_from_slice(extra);
            entry(key, "book", &fields)
        };
        let mut db = db_of(vec![
            book(
                "a",
                &[("editor", "J. Goodman and J. O'Rourke"), ("year", "2004")],
            ),
            book(
                "b",
                &[("editor", "J. Goodman and J. O'Rourke"), ("year", "2004")],
            ),
            book("c", &[("year", "2004")]),
        ]);
        let report = remove_duplicates(&mut db);
        assert_eq!(keys(&db), vec!["a", "c"]);
        assert_eq!(report.suspected.len(), 1);
    }

    #[test]
    fn conflicting_pages_block_merge_but_dash_style_does_not() {
        let base = [("title", "Foo"), ("author", "A. Smith"), ("year", "2020")];
        let with = |pages: &str, note: &str| {
            let mut fields = base.to_vec();
            fields.push(("pages", pages));
            fields.push(("note", note));
            fields
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect::<Vec<_>>()
        };
        let mk = |key: &str, f: Vec<(String, String)>| {
            let pairs: Vec<(&str, &str)> =
                f.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
            entry(key, "article", &pairs)
        };
        let mut db = db_of(vec![
            mk("a", with("1--10", "x")),
            mk("b", with("1-10", "y")),
            mk("c", with("5--9", "x")),
        ]);
        let report = remove_duplicates(&mut db);
        assert_eq!(keys(&db), vec!["a", "c"]);
        assert_eq!(report.removed[0].differing, vec!["note"]);
        assert_eq!(report.suspected[0].conflicts, vec!["pages"]);
    }

    #[test]
    fn identical_entries_with_same_key_merge_without_metadata() {
        let mut db = db_of(vec![
            entry("a", "misc", &[("note", "x")]),
            entry("a", "misc", &[("note", "x")]),
        ]);
        let report = remove_duplicates(&mut db);
        assert_eq!(keys(&db), vec!["a"]);
        assert_eq!(report.removed[0].reason, "identical entry");
        assert!(db.entries[0].former_keys.is_empty());
    }

    #[test]
    fn keeps_conference_and_journal_versions() {
        let mut db = db_of(vec![
            entry(
                "conf",
                "inproceedings",
                &[("title", "Foo"), ("year", "2019")],
            ),
            entry("jour", "article", &[("title", "Foo"), ("year", "2021")]),
            entry("jour2", "article", &[("title", "Foo"), ("year", "2022")]),
            entry("doi1", "article", &[("title", "Bar"), ("doi", "10.1/a")]),
            entry("doi2", "article", &[("title", "Bar"), ("doi", "10.1/b")]),
        ]);
        let report = remove_duplicates(&mut db);
        assert!(report.removed.is_empty());
        assert_eq!(db.len(), 5);
        assert_eq!(
            report.suspected.len(),
            1,
            "same-type, different-year pair is flagged"
        );
    }

    #[test]
    fn summarize_groups_repeated_keys_and_lists_suspects() {
        let dup = |removed: &str| RemovedDuplicate {
            removed: removed.to_string(),
            kept: "a".to_string(),
            reason: "same DOI",
            filled: vec!["pages".to_string()],
            differing: Vec::new(),
        };
        let report = DedupReport {
            removed: vec![dup("a"), dup("b"), dup("a")],
            suspected: vec![SuspectedDuplicate {
                key: "c".to_string(),
                other: "a".to_string(),
                reason: "same DOI",
                conflicts: vec!["title".to_string()],
            }],
        };
        assert_eq!(
            summarize(&report),
            vec![
                "removed 2 duplicates of [a] (kept [a]: same DOI); filled pages",
                "removed duplicate [b] (kept [a]: same DOI); filled pages",
                "suspected duplicate [c] of [a] (same DOI), not merged: title",
            ]
        );
    }

    #[test]
    fn prefers_manually_verified_copy() {
        let mut db = db_of(vec![
            entry(
                "a",
                "article",
                &[("title", "Foo"), ("author", "X"), ("note", "x")],
            ),
            entry(
                "b",
                "article",
                &[("title", "Foo"), ("author", "X"), ("dider_audit", "MANUAL")],
            ),
        ]);
        let report = remove_duplicates(&mut db);
        assert_eq!(keys(&db), vec!["b"]);
        assert_eq!(report.removed[0].removed, "a");
        let kept = db.get("b").unwrap();
        assert_eq!(kept.fields.get("note").map(String::as_str), Some("x"));
        assert!(kept.former_keys.contains(&"a".to_string()));
    }

    const RETRACTION: &str = "RETRACTION doi:10.1000/ret via:crossref; for:10.1000/abc";

    fn paper(key: &str, extra: &[(&str, &str)]) -> BibEntry {
        let mut fields = vec![("title", "Foo"), ("author", "X"), ("doi", "10.1000/abc")];
        fields.extend_from_slice(extra);
        entry(key, "article", &fields)
    }

    #[test]
    fn removed_duplicate_keeps_its_retraction_notice() {
        let mut db = db_of(vec![
            paper("keep", &[]),
            paper("dupe", &[(UPDATE_FIELD, RETRACTION)]),
        ]);
        let report = remove_duplicates(&mut db);
        assert_eq!(keys(&db), vec!["keep"]);
        assert_eq!(report.removed[0].filled, vec![UPDATE_FIELD]);
        let kept = db.get("keep").unwrap();
        assert_eq!(
            kept.fields.get(UPDATE_FIELD).map(String::as_str),
            Some(RETRACTION)
        );
    }

    #[test]
    fn duplicate_update_notices_are_united() {
        let correction = "CORRECTION doi:10.1000/cor; for:10.1000/abc";
        let mut db = db_of(vec![
            paper("keep", &[(UPDATE_FIELD, correction)]),
            paper("dupe", &[(UPDATE_FIELD, RETRACTION)]),
        ]);
        remove_duplicates(&mut db);
        let value = &db.get("keep").unwrap().fields[UPDATE_FIELD];
        let kinds: Vec<_> = crate::resolvers::crossref_updates::decode_update_field(value)
            .into_iter()
            .map(|n| n.kind)
            .collect();
        use crate::resolvers::crossref_updates::UpdateKind;
        assert_eq!(kinds, vec![UpdateKind::Correction, UpdateKind::Retraction]);
        assert!(update_field_is_for(value, "10.1000/abc"));
    }

    #[test]
    fn update_notice_for_another_doi_stays_as_a_comment() {
        let other = "RETRACTION doi:10.1000/ret; for:10.1000/other";
        let mut db = db_of(vec![
            paper("keep", &[]),
            paper("dupe", &[(UPDATE_FIELD, other)]),
        ]);
        remove_duplicates(&mut db);
        let kept = db.get("keep").unwrap();
        assert!(!kept.fields.contains_key(UPDATE_FIELD));
        let line = format!("% dider: merged [dupe] had {UPDATE_FIELD} = {{{other}}}");
        assert!(kept.leading_comments.contains(&line), "{kept:?}");
    }
}
