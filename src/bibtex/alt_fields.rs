//! Unresolved alternatives recorded next to a field as `<field>_alt`.
//!
//! When enrichment is unsure (sources disagree, or a candidate scored just
//! below the acceptance threshold) the entry keeps its own value and the
//! other plausible values are written to `<field>_alt`, `<field>_alt2`, ...
//! (at most [`MAX_ALTERNATIVES`], numbered consecutively). One comment line
//! per alternative names the sources that reported it:
//!
//! ```text
//! %% dider-enrich: doi_alt from crossref, openalex
//! ```
//!
//! BibTeX ignores unknown fields, so the file still compiles; the user picks
//! a value by hand and deletes the `*_alt` field (its comment line is dropped
//! the next time dider rewrites the alternatives).

use crate::models::BibEntry;
use std::collections::{BTreeMap, BTreeSet};

/// Suffix of the first alternative; later ones append a number (`_alt2`).
pub const ALT_SUFFIX: &str = "_alt";
/// Prefix of the comment lines naming the sources of each alternative.
pub const ALT_COMMENT_PREFIX: &str = "%% dider-enrich:";
/// Upper bound on the alternatives kept for one field.
pub const MAX_ALTERNATIVES: usize = 3;

/// Splits an alternative field name into its base field and its number:
/// `doi_alt` -> (`doi`, 1), `pages_alt3` -> (`pages`, 3). Returns `None` for
/// ordinary fields, `_alt0`, `_alt1`, and `dider_*` bookkeeping fields.
pub fn alt_base(name: &str) -> Option<(&str, usize)> {
    let pos = name.rfind(ALT_SUFFIX)?;
    let base = &name[..pos];
    let digits = &name[pos + ALT_SUFFIX.len()..];
    if base.is_empty() || base.starts_with("dider_") {
        return None;
    }
    if digits.is_empty() {
        return Some((base, 1));
    }
    if digits.starts_with('0') || !digits.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    match digits.parse::<usize>() {
        Ok(n) if n >= 2 => Some((base, n)),
        _ => None,
    }
}

pub fn is_alt_field(name: &str) -> bool {
    alt_base(name).is_some()
}

/// The field whose formatting rules an alternative shares (`doi_alt` is
/// written like `doi`); ordinary names are returned unchanged.
pub fn formatting_base(name: &str) -> &str {
    alt_base(name).map_or(name, |(base, _)| base)
}

pub fn alt_field_name(base: &str, index: usize) -> String {
    if index <= 1 {
        format!("{base}{ALT_SUFFIX}")
    } else {
        format!("{base}{ALT_SUFFIX}{index}")
    }
}

pub fn is_alt_comment(line: &str) -> bool {
    line.trim_start().starts_with(ALT_COMMENT_PREFIX)
}

/// Parses `%% dider-enrich: doi_alt from crossref, dblp`.
fn parse_alt_comment(line: &str) -> Option<(String, BTreeSet<String>)> {
    let rest = line.trim().strip_prefix(ALT_COMMENT_PREFIX)?.trim();
    let (name, sources) = rest.split_once(" from ")?;
    let name = name.trim();
    is_alt_field(name).then_some(())?;
    let sources = sources
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect();
    Some((name.to_string(), sources))
}

/// Comparison form of a value: DOIs ignore case and resolver prefixes,
/// pages ignore dash style and spacing, years compare their first four
/// digits, titles compare their words; anything else ignores case, braces
/// and spacing.
pub fn comparable(base: &str, value: &str) -> String {
    let value = value.trim();
    match base {
        "doi" => crate::matcher::Matcher::clean_doi(value),
        "pages" => value
            .replace(['\u{2013}', '\u{2014}'], "-")
            .chars()
            .filter(|c| !c.is_whitespace() && *c != '{' && *c != '}')
            .collect::<String>()
            .split('-')
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join("-")
            .to_lowercase(),
        "year" => crate::matcher::YEAR_RE
            .find(value)
            .map_or_else(|| value.to_string(), |m| m.as_str().to_string()),
        "title" => crate::resolvers::consensus::normalize_for_consensus(value).to_lowercase(),
        _ => value
            .chars()
            .filter(|c| *c != '{' && *c != '}')
            .collect::<String>()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase(),
    }
}

/// True when two values of `base` say the same thing. A single page agrees
/// with a range starting on it (sources often omit the last page).
pub fn same_value(base: &str, a: &str, b: &str) -> bool {
    let (ca, cb) = (comparable(base, a), comparable(base, b));
    if ca == cb {
        return true;
    }
    if base != "pages" {
        return false;
    }
    let first = |s: &str| s.split('-').next().unwrap_or("").to_string();
    (!ca.contains('-') && ca == first(&cb)) || (!cb.contains('-') && cb == first(&ca))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Alternative {
    pub value: String,
    pub sources: BTreeSet<String>,
    /// The value was a bare `@string` reference; it is written back verbatim.
    pub is_macro: bool,
}

/// All alternatives of one entry, grouped by base field in number order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AltBook {
    by_base: BTreeMap<String, Vec<Alternative>>,
}

impl AltBook {
    pub fn read(entry: &BibEntry) -> Self {
        let mut sources_by_name: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for line in &entry.leading_comments {
            if let Some((name, sources)) = parse_alt_comment(line) {
                sources_by_name.entry(name).or_default().extend(sources);
            }
        }
        let mut numbered: Vec<(&str, usize, &String)> = entry
            .fields
            .keys()
            .filter_map(|name| alt_base(name).map(|(base, idx)| (base, idx, name)))
            .collect();
        numbered.sort();
        let mut book = Self::default();
        for (base, _, name) in numbered {
            let value = entry.fields[name].trim();
            if value.is_empty() {
                continue;
            }
            let alt = Alternative {
                value: value.to_string(),
                sources: sources_by_name.remove(name).unwrap_or_default(),
                is_macro: entry.is_macro_reference(name),
            };
            book.push(base, alt);
        }
        book
    }

    pub fn is_empty(&self) -> bool {
        self.by_base.is_empty()
    }

    pub fn alternatives(&self, base: &str) -> &[Alternative] {
        self.by_base.get(base).map_or(&[], Vec::as_slice)
    }

    /// Adds a value (or another source for a value already listed). Returns
    /// false when the list is full or nothing changed.
    pub fn add(&mut self, base: &str, value: &str, source: Option<&str>) -> bool {
        let value = value.trim();
        if value.is_empty() {
            return false;
        }
        let alt = Alternative {
            value: value.to_string(),
            sources: source.map(str::to_string).into_iter().collect(),
            is_macro: false,
        };
        self.push(base, alt)
    }

    fn push(&mut self, base: &str, alt: Alternative) -> bool {
        let list = self.by_base.entry(base.to_string()).or_default();
        if let Some(known) = list
            .iter_mut()
            .find(|k| same_value(base, &k.value, &alt.value))
        {
            let before = known.sources.len();
            known.sources.extend(alt.sources);
            return known.sources.len() != before;
        }
        if list.len() >= MAX_ALTERNATIVES {
            return false;
        }
        list.push(alt);
        true
    }

    /// Takes over another entry's alternatives (duplicate merging).
    pub fn absorb(&mut self, other: AltBook) {
        for (base, list) in other.by_base {
            for alt in list {
                self.push(&base, alt);
            }
        }
    }

    /// Drops alternatives equal to the entry's own value of the field (or to
    /// its `<field>_wrong` value): an alternative must be a different value.
    pub fn prune(&mut self, entry: &BibEntry) {
        for (base, list) in &mut self.by_base {
            let own = [base.clone(), format!("{base}_wrong")];
            list.retain(|alt| {
                !own.iter().any(|field| {
                    entry
                        .fields
                        .get(field)
                        .is_some_and(|v| same_value(base, v, &alt.value))
                })
            });
        }
        self.by_base.retain(|_, list| !list.is_empty());
    }

    /// Replaces the entry's alternative fields and `%% dider-enrich:` lines
    /// with this book: fields numbered from `_alt`, one comment line per
    /// alternative with known sources, after the entry's other comments.
    pub fn write(&self, entry: &mut BibEntry) {
        let stale: Vec<String> = entry
            .fields
            .keys()
            .filter(|name| is_alt_field(name))
            .cloned()
            .collect();
        for name in stale {
            entry.fields.remove(&name);
            entry.macro_refs.remove(&name);
        }
        entry.leading_comments.retain(|line| !is_alt_comment(line));
        for (base, list) in &self.by_base {
            for (i, alt) in list.iter().enumerate() {
                let name = alt_field_name(base, i + 1);
                if alt.is_macro {
                    entry.set_macro_field(&name, &alt.value);
                } else {
                    entry.fields.insert(name.clone(), alt.value.clone());
                }
                if !alt.sources.is_empty() {
                    let sources: Vec<&str> = alt.sources.iter().map(String::as_str).collect();
                    entry.leading_comments.push(format!(
                        "{ALT_COMMENT_PREFIX} {name} from {}",
                        sources.join(", ")
                    ));
                }
            }
        }
    }
}

/// Alternative fields and their values, sorted; compares states of an entry.
pub fn snapshot(entry: &BibEntry) -> Vec<(String, String)> {
    let mut fields: Vec<(String, String)> = entry
        .fields
        .iter()
        .filter(|(name, _)| is_alt_field(name))
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect();
    fields.sort();
    fields
}

/// Names of alternative fields that are new or changed since `before`.
pub fn changed_names(before: &[(String, String)], entry: &BibEntry) -> Vec<String> {
    snapshot(entry)
        .into_iter()
        .filter(|pair| !before.contains(pair))
        .map(|(name, _)| name)
        .collect()
}

/// Folds a duplicate's alternatives into `target` (union, no duplicates,
/// nothing equal to the target's own values). Returns whether it changed.
pub fn absorb_entry(target: &mut BibEntry, source: &BibEntry) -> bool {
    let incoming = AltBook::read(source);
    if incoming.is_empty() {
        return false;
    }
    let before_fields = snapshot(target);
    let before_comments = target.leading_comments.clone();
    let mut book = AltBook::read(target);
    book.absorb(incoming);
    book.prune(target);
    book.write(target);
    before_fields != snapshot(target) || before_comments != target.leading_comments
}

/// Alternative field names of an entry in formatter order, for reports.
pub fn unresolved_names(entry: &BibEntry) -> Vec<String> {
    let mut names: Vec<(&str, usize, &String)> = entry
        .fields
        .keys()
        .filter_map(|name| alt_base(name).map(|(base, idx)| (base, idx, name)))
        .collect();
    names.sort();
    names.into_iter().map(|(_, _, n)| n.clone()).collect()
}

#[cfg(test)]
#[path = "alt_fields_tests.rs"]
mod tests;
