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
            let mut seen = BTreeSet::new();
            expand_macro(value, &self.macros, &mut seen, &mut text);
            text.push(' ');
        }
        years_and_ordinals(&text)
    }
}

/// Appends `value` and, recursively, the expansion of every bare macro it
/// references (`CONF_2020` defined as `CONF # ", 2020"` contributes both the
/// 2020 and whatever `CONF` expands to). `seen` keeps cyclic definitions
/// terminating.
fn expand_macro(
    value: &str,
    macros: &HashMap<String, String>,
    seen: &mut BTreeSet<String>,
    out: &mut String,
) {
    out.push_str(value);
    for part in value.split('#') {
        let name = part.trim().to_lowercase();
        if let Some(expansion) = macros.get(&name)
            && seen.insert(name)
        {
            out.push(' ');
            expand_macro(expansion, macros, seen, out);
        }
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
    rewrite_removed_references(&mut survivors, &report.removed);
    db.entries = survivors;
    report
}

/// Rewrites `crossref`/`xref`/`related` fields pointing at merged-away
/// duplicate keys so no surviving entry is left with a dangling reference.
fn rewrite_removed_references(survivors: &mut [BibEntry], removed: &[RemovedDuplicate]) {
    if removed.is_empty() {
        return;
    }
    let mut mappings: HashMap<String, String> = HashMap::new();
    for dup in removed {
        if dup.removed != dup.kept {
            mappings.insert(dup.removed.clone(), dup.kept.clone());
        }
    }
    if mappings.is_empty() {
        return;
    }
    // Resolve chains when an earlier survivor is later replaced (e.g. swap
    // with a manually verified copy).
    let keys: Vec<String> = mappings.keys().cloned().collect();
    let max_hops = mappings.len();
    for k in keys {
        let mut target = mappings[&k].clone();
        let mut hops = 0;
        while let Some(next) = mappings.get(&target)
            && hops < max_hops
        {
            target = next.clone();
            hops += 1;
        }
        mappings.insert(k, target);
    }
    for entry in survivors {
        entry.rewrite_references(&mappings);
    }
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
    let mut groups: Vec<(&RemovedDuplicate, usize, Vec<String>, Vec<String>)> = Vec::new();
    for dup in &report.removed {
        let same = |g: &RemovedDuplicate| {
            g.removed == dup.removed && g.kept == dup.kept && g.reason == dup.reason
        };
        match groups.iter_mut().find(|(g, _, _, _)| same(g)) {
            Some((_, count, filled, differing)) => {
                *count += 1;
                for name in &dup.filled {
                    if !filled.contains(name) {
                        filled.push(name.clone());
                    }
                }
                filled.sort();
                for name in &dup.differing {
                    if !differing.contains(name) {
                        differing.push(name.clone());
                    }
                }
                differing.sort();
            }
            None => groups.push((dup, 1, dup.filled.clone(), dup.differing.clone())),
        }
    }
    let mut lines: Vec<String> = groups
        .into_iter()
        .map(|(d, n, filled, differing)| removed_line(d, n, &filled, &differing))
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

fn removed_line(d: &RemovedDuplicate, n: usize, filled: &[String], differing: &[String]) -> String {
    use std::fmt::Write as _;
    let mut line = if n == 1 {
        format!("removed duplicate [{}]", d.removed)
    } else {
        format!("removed {n} duplicates of [{}]", d.removed)
    };
    let _ = write!(line, " (kept [{}]: {})", d.kept, d.reason);
    if !filled.is_empty() {
        let _ = write!(line, "; filled {}", filled.join(", "));
    }
    if !differing.is_empty() {
        let _ = write!(
            line,
            "; kept [{}]'s differing {}",
            d.kept,
            differing.join(", ")
        );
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
    let had_keywords = field(survivor, "keywords").is_some();
    Merger::absorb_duplicate(survivor, &duplicate);
    merge_keywords(survivor, &duplicate);
    if !had_keywords && field(survivor, "keywords").is_some() {
        filled.push("keywords".to_string());
        filled.sort();
    }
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
    preserve_differing_dider_fields(survivor, &duplicate);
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

/// `dider_*` fields are not bibliographic content, so `field_differences`
/// leaves them out; a value the survivor lacks or overrides (a `dider_note`
/// recording why a copy was trusted, an audit verdict) must still not
/// vanish silently, so it stays as a comment. `dider_update` is handled
/// separately above.
fn preserve_differing_dider_fields(survivor: &mut BibEntry, duplicate: &BibEntry) {
    let mut names: Vec<&String> = duplicate
        .fields
        .keys()
        .filter(|n| n.starts_with("dider_") && **n != UPDATE_FIELD)
        .collect();
    names.sort();
    for name in names {
        let value = &duplicate.fields[name];
        if value.trim().is_empty() {
            continue;
        }
        if field(survivor, name.as_str()).is_some_and(|own| squash(own) == squash(value)) {
            continue;
        }
        let line = format!(
            "% dider: merged [{}] had {name} = {{{}}}",
            duplicate.key,
            squash(value)
        );
        if !survivor.leading_comments.contains(&line) {
            survivor.leading_comments.push(line);
        }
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
        // Braces only group or protect a value in BibTeX; `{On} Foo` and
        // `On Foo` are the same content.
        .map(|(k, v)| (k, squash(v).replace(['{', '}'], "")))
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
        // Accented and plain spellings of a name are the same surname.
        "author" | "editor" => Matcher::extract_lastnames(value)
            .into_iter()
            .filter(|n| n != "others" && n != "al")
            .map(|n| {
                n.chars()
                    .flat_map(|c| Matcher::fold_diacritic_to_ascii(c).to_lowercase())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join(" "),
        "title" => Merger::normalize_title(value),
        "pages" => normalize_pages(value),
        _ => {
            let cleaned = value
                .chars()
                .filter(|c| !matches!(c, '{' | '}' | '"') && !c.is_whitespace())
                .collect::<String>()
                .to_lowercase();
            // `01` and `1` are the same volume, number, or year.
            if matches!(name, "volume" | "number" | "year")
                && !cleaned.is_empty()
                && cleaned.bytes().all(|b| b.is_ascii_digit())
            {
                let trimmed = cleaned.trim_start_matches('0');
                if trimmed.is_empty() {
                    "0".to_string()
                } else {
                    trimmed.to_string()
                }
            } else {
                cleaned
            }
        }
    }
}

/// `12--34`, `12-34` and `12–34` compare equal; protective braces and
/// leading zeros on page numbers are formatting only.
fn normalize_pages(value: &str) -> String {
    let mut cleaned = String::new();
    for c in value.chars().filter(|c| !c.is_whitespace()) {
        let c = if matches!(
            c,
            '-' | '\u{2010}'
                | '\u{2011}'
                | '\u{2012}'
                | '\u{2013}'
                | '\u{2014}'
                | '\u{2015}'
                | '\u{2212}'
        ) {
            '-'
        } else {
            c
        };
        if matches!(c, '{' | '}' | '"') {
            continue;
        }
        if !(c == '-' && cleaned.ends_with('-')) {
            cleaned.push(c.to_ascii_lowercase());
        }
    }
    let mut out = String::with_capacity(cleaned.len());
    let mut at_run_start = true;
    let mut chars = cleaned.chars().peekable();
    while let Some(c) = chars.next() {
        if c.is_ascii_digit() {
            // Drop a leading zero only when another digit follows it.
            if at_run_start && c == '0' && chars.peek().is_some_and(|n| n.is_ascii_digit()) {
                continue;
            }
            at_run_start = false;
        } else {
            at_run_start = true;
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
#[path = "dedup_tests.rs"]
mod tests;
