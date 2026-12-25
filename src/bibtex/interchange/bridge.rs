//! Conversion between BibTeX entries and format-neutral [`Work`] records.
//!
//! Export expands `@string` macros (the file's own definitions first, then
//! the configured shortcuts, then the month builtins), inherits missing
//! fields from a `crossref` parent, and decodes LaTeX to Unicode. Import
//! converts text back to LaTeX and lets the caller generate the key.

use super::field::*;
use super::latex_text::{to_latex, to_unicode, to_unicode_nocase};
use super::names::{bibtex_name_list, parse_bibtex_names};
use super::{Kind, Work, month_macro, month_number, normalize_pages, parse_date};
use crate::models::{BibDatabase, BibEntry};
use crate::shortcut_registry::ShortcutRegistry;
use std::cell::RefCell;
use std::collections::BTreeSet;

/// Fields a `crossref` child never inherits from its parent.
const NOT_INHERITED: &[&str] = &[
    "title", "crossref", "doi", "url", "pages", "abstract", "note", "keywords", "eprint",
];

const FULL_MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// Everything needed to export entries of one database.
pub struct ExportContext<'a> {
    db: &'a BibDatabase,
    shortcuts: &'a ShortcutRegistry,
    /// Write case-protected title text as CSL `nocase` spans.
    nocase_titles: bool,
    undefined: RefCell<BTreeSet<String>>,
}

impl<'a> ExportContext<'a> {
    pub fn new(db: &'a BibDatabase, shortcuts: &'a ShortcutRegistry, nocase_titles: bool) -> Self {
        Self {
            db,
            shortcuts,
            nocase_titles,
            undefined: RefCell::new(BTreeSet::new()),
        }
    }

    /// Macro names referenced but defined neither in the file nor in the
    /// shortcuts; they were exported as their bare names.
    pub fn undefined_macros(&self) -> Vec<String> {
        self.undefined.borrow().iter().cloned().collect()
    }

    /// A field's LaTeX value with macro references expanded, falling back
    /// to the crossref parent for inheritable fields.
    fn value(&self, entry: &BibEntry, name: &str) -> Option<String> {
        self.own_value(entry, name)
            .or_else(|| self.inherited(entry, name))
    }

    fn own_value(&self, entry: &BibEntry, name: &str) -> Option<String> {
        let raw = entry.fields.get(name)?;
        let value = if entry.is_macro_reference(name) {
            self.expand(raw, 0)
        } else {
            raw.clone()
        };
        let value = value.trim().to_string();
        (!value.is_empty()).then_some(value)
    }

    fn inherited(&self, entry: &BibEntry, name: &str) -> Option<String> {
        self.inherited_at(entry, name, 0)
    }

    /// Crossref inheritance through the parent chain (a chapter may cite a
    /// book that itself cites a multivolume set); the depth cap keeps a
    /// crossref cycle from recursing forever.
    fn inherited_at(&self, entry: &BibEntry, name: &str, depth: usize) -> Option<String> {
        if depth >= 8 || NOT_INHERITED.contains(&name) {
            return None;
        }
        let parent = self.db.get(entry.fields.get("crossref")?.trim())?;
        if name == "booktitle" {
            let parent_is_child = matches!(
                parent.entry_type.to_ascii_lowercase().as_str(),
                "inproceedings" | "incollection" | "inbook" | "article"
            );
            if parent_is_child {
                return self
                    .own_value(parent, "booktitle")
                    .or_else(|| self.inherited_at(parent, name, depth + 1))
                    .or_else(|| self.own_value(parent, "title"));
            }
            return self
                .own_value(parent, "booktitle")
                .or_else(|| self.own_value(parent, "title"))
                .or_else(|| self.inherited_at(parent, name, depth + 1));
        }
        self.own_value(parent, name)
            .or_else(|| self.inherited_at(parent, name, depth + 1))
    }

    /// Expands a raw value such as `LNCS # " 1234"` or `{Proc. } # SODA`.
    fn expand(&self, raw: &str, depth: usize) -> String {
        split_concatenation(raw)
            .into_iter()
            .map(|piece| self.expand_piece(piece, depth))
            .collect()
    }

    fn expand_piece(&self, piece: &str, depth: usize) -> String {
        let p = piece.trim();
        if let Some(inner) = strip_delimiters(p) {
            return inner.to_string();
        }
        if p.chars().all(|c| c.is_ascii_digit()) || depth > 16 {
            return p.to_string();
        }
        if let Some(value) = self.lookup(p) {
            return self.macro_text(&value, depth + 1);
        }
        if let Some(n) = month_number(p).filter(|_| p.len() == 3) {
            return FULL_MONTHS[usize::from(n) - 1].to_string();
        }
        self.undefined.borrow_mut().insert(p.to_string());
        p.to_string()
    }

    /// The text of a macro's stored value (see `parser::raw::macro_value`).
    /// A delimited value keeps its inner whitespace, as in BibTeX, so
    /// `@string{pre = {Proc. }}` concatenates as `Proc. ...`.
    fn macro_text(&self, value: &str, depth: usize) -> String {
        if value.contains('#') {
            return self.expand(value, depth);
        }
        strip_delimiters(value.trim()).unwrap_or(value).to_string()
    }

    /// The last definition of `name` in the file (BibTeX names are
    /// case-insensitive), else the configured shortcut.
    fn lookup(&self, name: &str) -> Option<String> {
        if let Some((_, v)) = self
            .db
            .macros
            .iter()
            .rev()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
        {
            return Some(v.clone());
        }
        let canonical = self.shortcuts.get_canonical_key(name)?;
        self.shortcuts.registry.get(&canonical).cloned()
    }

    fn text(&self, entry: &BibEntry, name: &str) -> Option<String> {
        self.value(entry, name).map(|v| to_unicode(&v))
    }
}

/// The literal inside `{...}` or `"..."` when `s` is exactly one such group.
fn strip_delimiters(s: &str) -> Option<&str> {
    let quoted = s.len() >= 2 && s.starts_with('"') && s.ends_with('"');
    if quoted || (s.starts_with('{') && one_group(s)) {
        return Some(&s[1..s.len() - 1]);
    }
    None
}

fn one_group(s: &str) -> bool {
    let mut depth = 0usize;
    let mut escaped = false;
    for (i, c) in s.char_indices() {
        if !escaped {
            match c {
                '{' => depth += 1,
                '}' => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        return i + 1 == s.len();
                    }
                }
                _ => {}
            }
        }
        escaped = c == '\\' && !escaped;
    }
    false
}

/// Splits on `#` outside braces and quotes.
fn split_concatenation(raw: &str) -> Vec<&str> {
    let mut pieces = Vec::new();
    let (mut depth, mut quoted, mut start) = (0usize, false, 0usize);
    for (i, c) in raw.char_indices() {
        match c {
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            '"' if depth == 0 => quoted = !quoted,
            '#' if depth == 0 && !quoted => {
                pieces.push(&raw[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    pieces.push(&raw[start..]);
    pieces
}

/// The export record of `entry`.
pub fn entry_to_work(entry: &BibEntry, ctx: &ExportContext) -> Work {
    let mut work = Work {
        kind: Kind::from_bibtex(&entry.entry_type),
        id: entry.key.clone(),
        ..Work::default()
    };
    if let Some(v) = ctx.value(entry, "author") {
        work.authors = parse_bibtex_names(&v);
    }
    if let Some(v) = ctx.value(entry, "editor") {
        work.editors = parse_bibtex_names(&v);
    }
    if let Some(title) = ctx.value(entry, "title") {
        let text = if ctx.nocase_titles {
            to_unicode_nocase(&title)
        } else {
            to_unicode(&title)
        };
        work.set(TITLE, &text, true);
    }
    for (target, sources) in TEXT_SOURCES {
        for source in *sources {
            if let Some(v) = ctx.text(entry, source) {
                work.set(target, &v, false);
            }
        }
    }
    if let Some(pages) = ctx.value(entry, "pages") {
        work.set(
            PAGES,
            &to_unicode(&normalize_pages(&pages).replace("--", "-")),
            true,
        );
    }
    if let Some(doi) = ctx.value(entry, "doi") {
        work.set(DOI, &crate::matcher::Matcher::clean_doi(&doi), true);
    }
    if let Some(url) = ctx.value(entry, "url").or_else(|| arxiv_url(entry, ctx)) {
        work.set(URL, &plain_url(&url), true);
    }
    set_date(&mut work, entry, ctx);
    work
}

/// A `url` value as plain text: a whole-value `\url{...}` wrapper is
/// unwrapped and LaTeX escapes of reserved characters (`\_`, `\%`, ...)
/// become the characters themselves. Everything else (including `~` and
/// `--` in a path) is left alone, unlike [`to_unicode`].
fn plain_url(value: &str) -> String {
    let v = value.trim();
    let v = if let Some(rest) = v.strip_prefix("\\url{")
        && one_group(&format!("{{{rest}"))
    {
        &v[5..v.len() - 1]
    } else {
        v
    };
    unescape_url_escapes(v)
}

pub(super) fn unescape_url_escapes(v: &str) -> String {
    let mut out = String::with_capacity(v.len());
    let mut chars = v.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some(next @ ('_' | '%' | '&' | '#' | '$' | '{' | '}')) => out.push(next),
                Some(next) => {
                    out.push('\\');
                    out.push(next);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// The abstract page of an arXiv `eprint`, which neither RIS nor CSL-JSON
/// can carry otherwise.
fn arxiv_url(entry: &BibEntry, ctx: &ExportContext) -> Option<String> {
    let archive = ctx
        .value(entry, "archiveprefix")
        .or_else(|| ctx.value(entry, "eprinttype"))?;
    if !archive.eq_ignore_ascii_case("arxiv") {
        return None;
    }
    let eprint = ctx.value(entry, "eprint")?;
    let id = eprint.trim_start_matches("arXiv:").trim();
    (!id.is_empty()).then(|| format!("https://arxiv.org/abs/{id}"))
}

/// Work fields and the BibTeX fields that supply them, in priority order.
const TEXT_SOURCES: &[(&str, &[&str])] = &[
    (
        CONTAINER,
        &["journal", "journaltitle", "booktitle", "howpublished"],
    ),
    (SERIES, &["series"]),
    (VOLUME, &["volume"]),
    (NUMBER, &["number", "issue"]),
    (
        PUBLISHER,
        &["publisher", "school", "institution", "organization"],
    ),
    (ADDRESS, &["address", "location"]),
    (ABSTRACT, &["abstract"]),
    (ISBN, &["isbn"]),
    (ISSN, &["issn"]),
    (KEYWORDS, &["keywords"]),
    (EDITION, &["edition"]),
    (NOTE, &["note"]),
];

fn set_date(work: &mut Work, entry: &BibEntry, ctx: &ExportContext) {
    let (date_year, date_month, date_day) = ctx
        .value(entry, "date")
        .map(|d| parse_date(&d))
        .unwrap_or_default();
    let year = ctx
        .text(entry, "year")
        .filter(|y| !y.is_empty())
        .or(date_year);
    if let Some(year) = year {
        work.set(YEAR, &year, true);
    }
    let month = ctx
        .text(entry, "month")
        .and_then(|m| month_number(&m))
        .or(date_month);
    if let Some(m) = month {
        work.set(MONTH, &m.to_string(), true);
        if let Some(d) = date_day {
            work.set(DAY, &d.to_string(), true);
        }
    }
}

/// The BibTeX entry of an imported record, without a key.
pub fn work_to_entry(work: &Work) -> BibEntry {
    let mut entry = BibEntry::new("", work.kind.bibtex_type());
    if !work.authors.is_empty() {
        entry.set_field("author", &bibtex_name_list(&work.authors));
    }
    if !work.editors.is_empty() {
        entry.set_field("editor", &bibtex_name_list(&work.editors));
    }
    let container_field = match work.kind {
        Kind::Article => "journal",
        Kind::InProceedings | Kind::InCollection => "booktitle",
        Kind::Book | Kind::Proceedings | Kind::TechReport => "series",
        Kind::Misc | Kind::Unpublished => "howpublished",
        Kind::PhdThesis | Kind::MastersThesis => "note",
    };
    let publisher_field = match work.kind {
        Kind::PhdThesis | Kind::MastersThesis => "school",
        Kind::TechReport => "institution",
        _ => "publisher",
    };
    let text_fields = [
        (TITLE, "title"),
        (CONTAINER, container_field),
        (SERIES, "series"),
        (VOLUME, "volume"),
        (NUMBER, "number"),
        (YEAR, "year"),
        (PUBLISHER, publisher_field),
        (ADDRESS, "address"),
        (EDITION, "edition"),
        (ISBN, "isbn"),
        (ISSN, "issn"),
        (KEYWORDS, "keywords"),
        (ABSTRACT, "abstract"),
        (NOTE, "note"),
    ];
    for (source, target) in text_fields {
        if let Some(v) = work.get(source)
            && !entry.fields.contains_key(target)
        {
            entry.set_field(target, &to_latex(v));
        }
    }
    if let Some(pages) = work.get(PAGES) {
        entry.set_field("pages", &to_latex(&normalize_pages(pages)));
    }
    if let Some(m) = work.get(MONTH).and_then(month_number).and_then(month_macro) {
        entry.set_field("month", m);
    }
    if let Some(doi) = work.get(DOI) {
        entry.set_field("doi", &crate::matcher::Matcher::clean_doi(doi));
    }
    if let Some(url) = work.get(URL) {
        entry.set_field("url", url);
    }
    entry
}

#[cfg(test)]
#[path = "bridge_tests.rs"]
mod tests;
