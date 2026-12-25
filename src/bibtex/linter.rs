use crate::models::{BibDatabase, BibEntry};

use crate::shortcut_registry::ShortcutRegistry;

use regex::Regex;
use std::collections::HashSet;
use std::sync::LazyLock;

static PAGES_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\d+\s*-\s*\d+$").unwrap());
/// DOI suffixes may contain almost anything (SICI DOIs use `<`, `>`, `;`);
/// only whitespace, braces and quotes are certainly wrong.
static DOI_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"^10\.\d{4,9}/[^\s{}"]+$"#).unwrap());

const BUILTIN_MONTHS: &[&str] = &[
    "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
];

/// Macros whose value uses a macro that is only defined further down.
fn forward_macro_uses(bib: &BibDatabase) -> Vec<String> {
    let defined: HashSet<String> = bib
        .macros
        .iter()
        .map(|(k, _)| k.to_ascii_lowercase())
        .collect();
    let mut seen: HashSet<String> = HashSet::new();
    let mut names = Vec::new();
    for (name, value) in &bib.macros {
        let lower = name.to_ascii_lowercase();
        let forward = crate::models::macro_identifiers_in(value)
            .into_iter()
            .map(|d| d.to_ascii_lowercase())
            .any(|d| d != lower && defined.contains(&d) && !seen.contains(&d));
        if forward {
            names.push(name.clone());
        }
        seen.insert(lower);
    }
    names
}

#[derive(Debug, Default, serde::Serialize)]
pub struct LintResult {
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
    /// Not problems: notes for the user, such as unresolved `*_alt` fields.
    pub infos: Vec<String>,
}

pub struct Linter<'a> {
    bib: &'a BibDatabase,
    shortcuts: Option<&'a ShortcutRegistry>,
    /// First entry per case-folded key, so inheritance-parent lookups are
    /// O(1) instead of a linear scan per entry and field.
    parent_index: std::collections::HashMap<String, &'a BibEntry>,
    errors: Vec<String>,
    warnings: Vec<String>,
    infos: Vec<String>,
}

impl<'a> Linter<'a> {
    pub fn lint(bib: &'a BibDatabase, shortcuts: Option<&'a ShortcutRegistry>) -> LintResult {
        let mut linter = Self {
            bib,
            shortcuts,
            parent_index: crate::cleanup::parent_index(bib),
            errors: Vec::new(),
            warnings: Vec::new(),
            infos: Vec::new(),
        };
        linter.run();
        LintResult {
            errors: linter.errors,
            warnings: linter.warnings,
            infos: linter.infos,
        }
    }

    fn run(&mut self) {
        self.check_duplicates();
        self.check_cleanup();
        self.check_undefined_macros();
        self.errors
            .extend(check_leeni_alt_entries_and_macros(self.bib));
        for entry in self.bib.iter() {
            self.check_required_fields(entry);
            self.check_venue_shortcuts(entry);
            self.check_braces(entry);
            self.check_pages(entry);
            self.check_doi_url(entry);
            self.note_alternatives(entry);
        }
    }

    /// `<field>_alt` fields left by `enrich` are expected and harmless (BibTeX
    /// ignores unknown fields); they are listed so the user can resolve them.
    fn note_alternatives(&mut self, entry: &BibEntry) {
        let names = crate::alt_fields::unresolved_names(entry);
        if !names.is_empty() {
            self.infos.push(format!(
                "[{}] unresolved alternatives: {} (keep or replace the base value by hand, then delete them)",
                entry.key,
                names.join(", ")
            ));
        }
    }

    /// BibTeX ignores case in keys, so `Smith20` and `smith20` collide too.
    fn check_duplicates(&mut self) {
        for keys in crate::cleanup::key_collisions(self.bib) {
            if keys.iter().all(|k| *k == keys[0]) {
                self.errors
                    .push(format!("Duplicate key found: {}", keys[0]));
            } else {
                self.errors.push(format!(
                    "Keys BibTeX treats as the same (case is ignored): {}",
                    keys.join(", ")
                ));
            }
        }
    }

    /// What `bibfile fix` would merge, reorder or flag; checked on a copy.
    fn check_cleanup(&mut self) {
        use crate::cleanup;
        let mut copy = self.bib.clone();
        let dedup = crate::dedup::remove_duplicates(&mut copy);
        for d in &dedup.removed {
            self.warnings.push(format!(
                "[{}] duplicate of [{}] ({}); 'clean fix' merges it",
                d.removed, d.kept, d.reason
            ));
        }
        for s in &dedup.suspected {
            self.warnings.push(format!(
                "[{}] suspected duplicate of [{}] ({}), differing {}",
                s.key,
                s.other,
                s.reason,
                s.conflicts.join(", ")
            ));
        }
        for (key, name) in cleanup::brace_compound_surnames(&mut self.bib.clone()) {
            self.warnings.push(format!(
                "[{key}] hyphenated surname should be braced as {name} so BibTeX treats it as one name"
            ));
        }
        for (key, field, value) in cleanup::short_venues(self.bib) {
            self.warnings.push(format!(
                "[{key}] {field} '{value}' is too short to be a venue name"
            ));
        }
        for (key, target) in cleanup::missing_crossrefs(self.bib) {
            self.warnings
                .push(format!("[{key}] crossref '{target}' is not in this file"));
        }
        for (key, target) in cleanup::missing_xdata_targets(self.bib) {
            self.warnings
                .push(format!("[{key}] xdata '{target}' is not in this file"));
        }
        for key in cleanup::order_crossrefs(&mut copy) {
            self.errors.push(format!(
                "[{key}] crossref target must come after the entries citing it"
            ));
        }
        let before = copy.macros.clone();
        let cycles = cleanup::order_macros(&mut copy);
        if !cycles.is_empty() {
            self.errors.push(format!(
                "@string definitions depend on each other in a cycle: {}",
                cycles.join(", ")
            ));
        } else if before != copy.macros {
            self.errors.push(format!(
                "@string definitions use macros defined after them: {}",
                forward_macro_uses(self.bib).join(", ")
            ));
        }
        for name in cleanup::conflicting_macros(self.bib) {
            self.warnings.push(format!(
                "@string '{name}' is defined more than once with different values"
            ));
        }
        self.check_unicode();
        self.check_title_capitals();
        for entry in self.bib.iter() {
            let mut empty: Vec<&String> = entry
                .fields
                .iter()
                .filter(|(_, v)| cleanup::is_empty_value(v))
                .map(|(k, _)| k)
                .collect();
            empty.sort();
            for field in empty {
                self.add_warning(entry, &format!("Empty field '{field}'"));
            }
        }
    }

    fn check_required_fields(&mut self, entry: &BibEntry) {
        let entry_type = entry.entry_type.to_ascii_lowercase();
        // `@xdata` blocks only carry fields for other entries to inherit,
        // and `@set` only names a set of entries: neither is a cited work.
        if matches!(entry_type.as_str(), "xdata" | "set") {
            return;
        }
        // Fields inherited from a `crossref`/`xdata` parent in this file
        // count as present: BibTeX/biber fill them in from the parent.
        let parents = crate::cleanup::inheritance_parents_from(&self.parent_index, entry);
        let has = |name: &str| crate::cleanup::has_field_or_inherited_from(entry, &parents, name);
        let has_year = has("year") || has("date");
        match entry_type.as_str() {
            "article" => {
                if !has("journal") && !has("journaltitle") {
                    self.add_error(entry, "Missing journal");
                }
                if !has_year {
                    self.add_error(entry, "Missing year");
                }
            }
            // `@conference` is biblatex's alias of `@inproceedings`.
            "inproceedings" | "conference" => {
                if !has("booktitle") {
                    self.add_error(entry, "Missing booktitle");
                }
                if !has_year {
                    self.add_error(entry, "Missing year");
                }
            }
            _ => {
                if !has_year {
                    self.add_warning(entry, "Missing year");
                }
            }
        }
        if !has("author") && !has("editor") {
            self.add_warning(entry, "Missing author");
        }
        if !has("title") {
            self.add_warning(entry, "Missing title");
        }
    }

    /// A macro reference that neither the file's `@string` definitions, the
    /// builtin months, nor the loaded shortcuts registry define will make
    /// BibTeX emit an empty string. Only fields parsed as genuine references
    /// count: a literal `journal = {Algorithmica}` is text, not a macro.
    /// References inside `@string` concatenations and `@preamble`s count too.
    fn check_undefined_macros(&mut self) {
        let defined: HashSet<String> = self
            .bib
            .macros
            .iter()
            .map(|(k, _)| k.to_ascii_lowercase())
            .collect();
        for entry in self.bib.iter() {
            let mut fields: Vec<(&String, &String)> = entry
                .fields
                .iter()
                .filter(|(field, _)| entry.is_macro_reference(field))
                .collect();
            fields.sort();
            for (field, val) in fields {
                for ident in crate::models::macro_identifiers_in(val) {
                    if self.is_macro_defined(&ident, &defined) {
                        continue;
                    }
                    self.add_warning(
                        entry,
                        &format!("Undefined @string macro '{}' in field '{}'", ident, field),
                    );
                }
            }
        }
        // The same holds inside `@string` values and `@preamble`
        // concatenations: `fix` resolves those references too. Only
        // concatenations are scanned in `@string` values: a lone stored
        // word may be a braced literal (`{x}`) whose braces the parser
        // stripped, indistinguishable from a bare reference.
        for (name, value) in &self.bib.macros {
            if !value.contains('#') {
                continue;
            }
            let mut seen = HashSet::new();
            for ident in crate::models::macro_identifiers_in(value) {
                if seen.insert(ident.clone()) && !self.is_macro_defined(&ident, &defined) {
                    self.warnings
                        .push(format!("@string '{name}' uses undefined macro '{ident}'"));
                }
            }
        }
        for preamble in &self.bib.preambles {
            let mut seen = HashSet::new();
            for ident in crate::models::macro_identifiers_in(preamble) {
                if seen.insert(ident.clone()) && !self.is_macro_defined(&ident, &defined) {
                    self.warnings
                        .push(format!("@preamble uses undefined macro '{ident}'"));
                }
            }
        }
    }

    fn is_macro_defined(&self, ident: &str, defined: &HashSet<String>) -> bool {
        let lower = ident.to_ascii_lowercase();
        defined.contains(&lower)
            || BUILTIN_MONTHS.contains(&lower.as_str())
            || self.shortcuts.is_some_and(|sc| sc.has_key(ident))
    }

    /// A venue written out in full (or as a differently cased literal) when
    /// the shortcuts registry has a canonical macro for it.
    fn check_venue_shortcuts(&mut self, entry: &BibEntry) {
        let Some(shortcuts) = self.shortcuts else {
            return;
        };
        for field in ["journal", "journaltitle", "booktitle"] {
            let Some(val) = entry.fields.get(field) else {
                continue;
            };
            if entry.is_macro_reference(field) {
                continue;
            }
            if let Some(canonical) = shortcuts.normalize_venue_field(val) {
                self.add_warning(
                    entry,
                    &format!(
                        "Venue '{}' in field '{}' should use the @string macro {}",
                        val, field, canonical
                    ),
                );
            }
        }
    }

    fn check_braces(&mut self, entry: &BibEntry) {
        for (key, val) in &entry.fields {
            let open_braces = val.chars().filter(|&c| c == '{').count();
            let close_braces = val.chars().filter(|&c| c == '}').count();
            if open_braces != close_braces {
                self.add_error(entry, &format!("Unbalanced braces in field '{}'", key));
            }
            if Self::math_delimiter_count(val) % 2 != 0 {
                self.add_error(
                    entry,
                    &format!("Unbalanced math $ delimiters in field '{}'", key),
                );
            }
        }
    }

    /// Counts `$` characters that open or close math; an escaped `\$` is a
    /// literal dollar sign. A backslash escapes only the next character, so
    /// in `\\$x$` the first `$` still opens math.
    fn math_delimiter_count(val: &str) -> usize {
        let mut count = 0;
        let mut escaped = false;
        for c in val.chars() {
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '$' {
                count += 1;
            }
        }
        count
    }

    fn check_pages(&mut self, entry: &BibEntry) {
        if entry.is_macro_reference("pages") {
            return;
        }
        if let Some(val) = entry.fields.get("pages") {
            let pages = val.as_str();
            if PAGES_RE.is_match(pages) {
                self.add_warning(
                    entry,
                    &format!(
                        "Single hyphen in pages '{}'. Consider using double hyphen.",
                        pages
                    ),
                );
            }
        }
    }

    fn check_doi_url(&mut self, entry: &BibEntry) {
        // A macro value is not literal text to validate; an empty DOI is
        // already reported as an empty field.
        if entry.is_macro_reference("doi") {
            return;
        }
        if let Some(val) = entry.fields.get("doi") {
            let doi = val.as_str();
            if !crate::cleanup::is_empty_value(doi) && !DOI_RE.is_match(doi) {
                self.add_warning(entry, &format!("Malformed DOI: {}", doi));
            }
        }
    }

    fn add_error(&mut self, entry: &BibEntry, msg: &str) {
        self.errors.push(format!("[{}] {}", entry.key, msg));
    }

    /// Unicode, and accents or math not in braces (`Erd\H{o}s`, `$N$`), that
    /// `fix` would convert,
    /// and characters it could not.
    fn check_unicode(&mut self) {
        let mut copy = self.bib.clone();
        let report = crate::unicode_latex::convert_database(&mut copy);
        for (before, after) in self.bib.entries.iter().zip(&copy.entries) {
            let mut changed: Vec<&String> = before
                .fields
                .iter()
                .filter(|(k, v)| after.fields.get(*k) != Some(*v))
                .map(|(k, _)| k)
                .collect();
            changed.sort();
            if !changed.is_empty() {
                let list: Vec<&str> = changed.iter().map(|k| k.as_str()).collect();
                self.add_warning(
                    before,
                    &format!(
                        "Unicode, or accents or math not in braces, in {}; 'clean fix' converts them",
                        list.join(", ")
                    ),
                );
            }
        }
        // An odd number of `$` is already an error (unbalanced delimiters).
        for (at, problem) in &report.math_problems {
            if problem.starts_with("'$$'") {
                self.warnings.push(format!("{at}: {problem}"));
            }
        }
        for (at, chars) in &report.unconverted {
            self.warnings
                .push(format!("{at}: no LaTeX form for '{chars}'"));
        }
    }

    /// Names and acronyms in titles that `fix` would brace, judged from the
    /// title-word cache and the word list only (lint never goes online).
    fn check_title_capitals(&mut self) {
        use crate::title_names::{NameCache, Verdict, known_verdict, seed};
        let mut cache = NameCache::load();
        seed(&mut cache, self.bib, None);
        let is_name = |w: &str| known_verdict(&cache, w).map(|v| v == Verdict::Name);
        for entry in self.bib.iter() {
            let Some(title) = entry.fields.get("title") else {
                continue;
            };
            if entry.is_macro_reference("title") {
                continue;
            }
            let (_, words) = crate::title_case::protect_title(title, &is_name);
            if !words.is_empty() {
                self.add_warning(
                    entry,
                    &format!(
                        "title: 'clean fix' would brace {} so styles keep the capitals",
                        words.join(", ")
                    ),
                );
            }
        }
    }

    fn add_warning(&mut self, entry: &BibEntry, msg: &str) {
        self.warnings.push(format!("[{}] {}", entry.key, msg));
    }
}

/// If `name` is an unresolved `leeni --bib-fix` conflict stub (`<base>_leeni_alt_<N>`),
/// returns `<base>`.
pub(crate) fn leeni_alt_base(name: &str) -> Option<&str> {
    let (base, suffix) = name.rsplit_once("_leeni_alt_")?;
    (!base.is_empty() && !suffix.is_empty() && suffix.bytes().all(|b| b.is_ascii_digit()))
        .then_some(base)
}

pub(crate) fn leeni_alt_entry_error(key: &str, base: &str) -> String {
    format!(
        "[{key}] unresolved leeni --bib-fix alternative for '{base}'; keep one version under '{base}' and delete the rest"
    )
}

pub(crate) fn leeni_alt_macro_error(name: &str, base: &str) -> String {
    format!(
        "@string '{name}' is an unresolved leeni --bib-fix alternative for '{base}'; keep one definition under '{base}' and delete the rest"
    )
}

pub(crate) fn check_leeni_alt_entries_and_macros(bib: &BibDatabase) -> Vec<String> {
    let mut errors = Vec::new();
    for entry in &bib.entries {
        if let Some(base) = leeni_alt_base(&entry.key) {
            errors.push(leeni_alt_entry_error(&entry.key, base));
        }
    }
    for (name, _) in &bib.macros {
        if let Some(base) = leeni_alt_base(name) {
            errors.push(leeni_alt_macro_error(name, base));
        }
    }
    errors
}

#[cfg(test)]
#[path = "linter_tests.rs"]
mod tests;
