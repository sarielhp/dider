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
    errors: Vec<String>,
    warnings: Vec<String>,
    infos: Vec<String>,
}

impl<'a> Linter<'a> {
    pub fn lint(bib: &'a BibDatabase, shortcuts: Option<&'a ShortcutRegistry>) -> LintResult {
        let mut linter = Self {
            bib,
            shortcuts,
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
                "[{}] duplicate of [{}] ({}); 'bibfile fix' merges it",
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
                .filter(|(_, v)| matches!(v.trim(), "" | "{}" | "\"\""))
                .map(|(k, _)| k)
                .collect();
            empty.sort();
            for field in empty {
                self.add_warning(entry, &format!("Empty field '{field}'"));
            }
        }
    }

    fn check_required_fields(&mut self, entry: &BibEntry) {
        // Fields inherited from a `crossref` parent in this file count as
        // present: BibTeX/biber fill them in from the parent.
        let bib = self.bib;
        let has = |name: &str| crate::cleanup::has_field_or_inherited(bib, entry, name);
        let has_year = has("year") || has("date");
        match entry.entry_type.to_ascii_lowercase().as_str() {
            "article" => {
                if !has("journal") && !has("journaltitle") {
                    self.add_error(entry, "Missing journal");
                }
                if !has_year {
                    self.add_error(entry, "Missing year");
                }
            }
            "inproceedings" => {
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
    /// literal dollar sign.
    fn math_delimiter_count(val: &str) -> usize {
        let mut count = 0;
        let mut prev = '\0';
        for c in val.chars() {
            if c == '$' && prev != '\\' {
                count += 1;
            }
            prev = c;
        }
        count
    }

    fn check_pages(&mut self, entry: &BibEntry) {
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
        if let Some(val) = entry.fields.get("doi") {
            let doi = val.as_str();
            if !DOI_RE.is_match(doi) {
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
                        "Unicode, or accents or math not in braces, in {}; 'bibfile fix' converts them",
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
                        "title: 'bibfile fix' would brace {} so styles keep the capitals",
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

#[cfg(test)]
mod tests {
    use super::*;

    fn lint_single(entry: BibEntry, shortcuts: Option<&ShortcutRegistry>) -> LintResult {
        let mut db = BibDatabase::new();
        db.insert(entry);
        Linter::lint(&db, shortcuts)
    }

    #[test]
    fn test_linter_pages_and_doi_regexes() {
        let mut entry = BibEntry::new("test_key", "misc");
        entry.set_field("author", "A");
        entry.set_field("title", "T");
        entry.set_field("year", "2000");
        entry.set_field("pages", "10 - 20");
        entry.set_field("doi", "10.1000/182");

        let result = lint_single(entry, None);
        assert_eq!(result.errors.len(), 0);
        assert_eq!(result.warnings.len(), 1, "{:?}", result.warnings);
        assert!(result.warnings[0].contains("Single hyphen in pages"));
    }

    #[test]
    fn test_escaped_dollar_is_not_a_math_delimiter() {
        let mut entry = BibEntry::new("k", "misc");
        entry.set_field("author", "A");
        entry.set_field("title", r"A \$5 Bargain");
        entry.set_field("year", "2000");
        let result = lint_single(entry, None);
        assert!(result.errors.is_empty(), "{:?}", result.errors);

        let mut bad = BibEntry::new("k2", "misc");
        bad.set_field("author", "A");
        bad.set_field("title", "Unclosed $math");
        bad.set_field("year", "2000");
        let result = lint_single(bad, None);
        assert!(result.errors.iter().any(|e| e.contains("Unbalanced math")));
    }

    #[test]
    fn test_sici_doi_is_accepted_and_junk_doi_is_flagged() {
        let mut entry = BibEntry::new("k", "article");
        entry.set_field("author", "A");
        entry.set_field("title", "T");
        entry.set_field("journal", "Journal of Tests");
        entry.set_field("year", "1998");
        entry.set_field(
            "doi",
            "10.1002/(SICI)1097-0258(19980430)17:8<857::AID-SIM777>3.0.CO;2-E",
        );
        let result = lint_single(entry, None);
        assert!(result.warnings.is_empty(), "{:?}", result.warnings);

        let mut bad = BibEntry::new("k2", "article");
        bad.set_field("author", "A");
        bad.set_field("title", "T");
        bad.set_field("journal", "Journal of Tests");
        bad.set_field("year", "1998");
        bad.set_field("doi", "10.1000/has space");
        let result = lint_single(bad, None);
        assert!(result.warnings.iter().any(|w| w.contains("Malformed DOI")));
    }

    #[test]
    fn test_undefined_macro_and_missing_author_title_are_reported() {
        let mut db = BibDatabase::new();
        let mut entry = BibEntry::new("k", "article");
        entry.set_macro_field("journal", "NOWHERE");
        entry.set_field("month", "jul");
        entry.set_field("year", "2000");
        db.insert(entry);
        let result = Linter::lint(&db, None);
        assert!(
            result
                .warnings
                .iter()
                .any(|w| w.contains("Undefined @string macro 'NOWHERE'") && w.contains("[k]")),
            "{:?}",
            result.warnings
        );
        assert!(result.warnings.iter().any(|w| w == "[k] Missing author"));
        assert!(result.warnings.iter().any(|w| w == "[k] Missing title"));
        assert!(!result.warnings.iter().any(|w| w.contains("'jul'")));

        // Defined locally or via the shortcuts registry: no warning.
        db.macros
            .push(("nowhere".to_string(), "Nowhere J.".to_string()));
        let result = Linter::lint(&db, None);
        assert!(!result.warnings.iter().any(|w| w.contains("Undefined")));

        let mut db2 = BibDatabase::new();
        let mut e2 = BibEntry::new("k2", "article");
        e2.set_macro_field("journal", "IPL");
        e2.set_field("author", "A");
        e2.set_field("title", "T");
        e2.set_field("year", "2000");
        db2.insert(e2);
        let mut shortcuts = ShortcutRegistry::default();
        shortcuts.parse_content(r#"@string{IPL = "Inform. Process. Lett."}"#);
        let result = Linter::lint(&db2, Some(&shortcuts));
        assert!(result.warnings.is_empty(), "{:?}", result.warnings);
        let result = Linter::lint(&db2, None);
        assert!(result.warnings.iter().any(|w| w.contains("'IPL'")));
    }

    #[test]
    fn test_venue_literal_with_known_shortcut_is_reported() {
        let mut shortcuts = ShortcutRegistry::default();
        shortcuts.parse_content(r#"@string{DCG = "Discrete & Computational Geometry"}"#);
        let mut entry = BibEntry::new("k", "article");
        entry.set_field("author", "A");
        entry.set_field("title", "T");
        entry.set_field("year", "2000");
        entry.set_field("journal", "Discrete & Computational Geometry");
        let result = lint_single(entry.clone(), Some(&shortcuts));
        assert!(
            result
                .warnings
                .iter()
                .any(|w| w.contains("should use the @string macro DCG")),
            "{:?}",
            result.warnings
        );
        entry.set_macro_field("journal", "DCG");
        let result = lint_single(entry, Some(&shortcuts));
        assert!(result.warnings.is_empty(), "{:?}", result.warnings);
    }

    #[test]
    fn test_padded_macro_redefinition_is_reported_as_conflicting() {
        // Padding is significant (macros are concatenated and BibTeX uses
        // the last definition), so these are real conflicts.
        let mut db = BibDatabase::new();
        // Parser-stored padded forms, plus braced/quoted manual forms.
        db.macros
            .push(("SOCG".into(), "Proc. Annu. Sympos. Comput. Geom. ".into()));
        db.macros
            .push(("socg".into(), "{Proc. Annu. Sympos. Comput. Geom.}".into()));
        db.macros.push(("X".into(), " Foo ".into()));
        db.macros.push(("X".into(), "\"Foo\"".into()));
        // Delimiter-only differences still canonicalize and are no conflict.
        db.macros
            .push(("DCG".into(), "{Discrete Comput. Geom.}".into()));
        db.macros
            .push(("DCG".into(), "\"Discrete Comput. Geom.\"".into()));
        let mut entry = BibEntry::new("k", "article");
        entry.set_field("author", "A");
        entry.set_field("title", "T");
        entry.set_field("journal", "Some Journal");
        entry.set_field("year", "2000");
        db.insert(entry);

        let result = Linter::lint(&db, None);
        for name in ["SOCG", "X"] {
            assert!(
                result.warnings.iter().any(|w| {
                    w.contains(&format!(
                        "@string '{name}' is defined more than once with different values"
                    ))
                }),
                "{:?}",
                result.warnings
            );
        }
        assert!(
            !result
                .warnings
                .iter()
                .any(|w| w.contains("@string 'DCG' is defined more than once")),
            "{:?}",
            result.warnings
        );
    }

    #[test]
    fn test_cleanup_findings_match_what_fix_would_do() {
        let mut db = BibDatabase::new();
        db.macros.push(("SOCG91".into(), "\"7th \" # SOCG".into()));
        db.macros
            .push(("SOCG".into(), "{Sympos. Comput. Geom.}".into()));
        let mut proc_entry = BibEntry::new("proc", "proceedings");
        proc_entry.set_field("title", "P");
        db.insert(proc_entry);
        for key in ["a", "A"] {
            let mut e = BibEntry::new(key, "inproceedings");
            e.set_field("author", "Ann Smith");
            e.set_field("title", "Foo");
            e.set_field("year", "2020");
            e.set_field("crossref", "proc");
            e.set_field("note", "");
            db.insert(e);
        }
        let result = Linter::lint(&db, None);
        let has = |list: &[String], text: &str| list.iter().any(|m| m.contains(text));
        assert!(
            has(&result.errors, "case is ignored): a, A"),
            "{:?}",
            result.errors
        );
        assert!(has(&result.errors, "defined after them: SOCG91"));
        assert!(has(
            &result.errors,
            "[proc] crossref target must come after"
        ));
        assert!(has(
            &result.warnings,
            "[A] duplicate of [a] (identical entry)"
        ));
        assert!(has(&result.warnings, "[a] Empty field 'note'"));

        let mut e = BibEntry::new("u", "article");
        e.set_field("author", "Paul Erdős");
        e.set_field("title", "Gr{\\\"o}bner \\v{C}ech 张");
        db.insert(e);
        let result = Linter::lint(&db, None);
        assert!(
            has(
                &result.warnings,
                "[u] Unicode, or accents or math not in braces, in author, title"
            ),
            "{:?}",
            result.warnings
        );
        assert!(has(&result.warnings, "[u] title: no LaTeX form for '张'"));

        let mut e = BibEntry::new("m", "article");
        e.set_field("title", "On $a$$b$");
        db.insert(e);
        let result = Linter::lint(&db, None);
        assert!(has(&result.warnings, "[m] title: '$$' starts display math"));
        let mut e = BibEntry::new("hp", "article");
        e.set_field("author", "Sariel Har-Peled");
        db.insert(e);
        let result = Linter::lint(&db, None);
        assert!(has(
            &result.warnings,
            "[hp] hyphenated surname should be braced as Har{-}Peled"
        ));

        let mut e = BibEntry::new("t", "article");
        e.set_field("title", "The PTAS for {Voronoi} Cells and Voronoi Diagrams");
        db.insert(e);
        let result = Linter::lint(&db, None);
        assert!(
            has(
                &result.warnings,
                "[t] title: 'bibfile fix' would brace PTAS, Voronoi so styles"
            ),
            "{:?}",
            result.warnings
        );
    }

    #[test]
    fn test_crossref_parent_supplies_booktitle_and_year() {
        let mut db = BibDatabase::new();
        let mut entry = BibEntry::new("paper", "inproceedings");
        entry.set_field("author", "Ann Author");
        entry.set_field("title", "Beta Methods");
        entry.set_field("crossref", "Proc");
        db.insert(entry);
        // No title of its own: the parent's title becomes its booktitle,
        // never its title, so the missing-title warning remains.
        let mut untitled = BibEntry::new("untitled", "inproceedings");
        untitled.set_field("author", "Ann Author");
        untitled.set_field("crossref", "proc");
        db.insert(untitled);
        let mut proc_entry = BibEntry::new("proc", "proceedings");
        proc_entry.set_field("title", "Proceedings of the Conference");
        proc_entry.set_field("editor", "Carl Editor");
        proc_entry.set_field("year", "2020");
        proc_entry.set_field("publisher", "Pub");
        db.insert(proc_entry);

        let result = Linter::lint(&db, None);
        assert!(result.errors.is_empty(), "{:?}", result.errors);
        assert!(
            !result
                .warnings
                .iter()
                .any(|w| w.contains("is not in this file")),
            "{:?}",
            result.warnings
        );
        assert!(
            result
                .warnings
                .iter()
                .any(|w| w == "[untitled] Missing title"),
            "{:?}",
            result.warnings
        );
    }

    #[test]
    fn test_missing_crossref_target_keeps_missing_field_errors() {
        let mut db = BibDatabase::new();
        let mut entry = BibEntry::new("paper", "inproceedings");
        entry.set_field("author", "Ann Author");
        entry.set_field("title", "Beta Methods");
        entry.set_field("crossref", "nowhere");
        db.insert(entry);

        let result = Linter::lint(&db, None);
        assert!(
            result
                .errors
                .iter()
                .any(|e| e == "[paper] Missing booktitle"),
            "{:?}",
            result.errors
        );
        assert!(
            result.errors.iter().any(|e| e == "[paper] Missing year"),
            "{:?}",
            result.errors
        );
        assert!(
            result
                .warnings
                .iter()
                .any(|w| w == "[paper] crossref 'nowhere' is not in this file"),
            "{:?}",
            result.warnings
        );
    }

    #[test]
    fn test_crossref_inheritance_stops_at_one_level() {
        // `grand` supplies title and year, but only to `mid`, which has
        // neither of its own; BibTeX does not chain, so `paper` still misses
        // the booktitle and year it would inherit from `mid`.
        let mut db = BibDatabase::new();
        let mut entry = BibEntry::new("paper", "inproceedings");
        entry.set_field("author", "Ann Author");
        entry.set_field("title", "Beta Methods");
        entry.set_field("crossref", "mid");
        db.insert(entry);
        let mut mid = BibEntry::new("mid", "proceedings");
        mid.set_field("editor", "Carl Editor");
        mid.set_field("crossref", "grand");
        db.insert(mid);
        let mut grand = BibEntry::new("grand", "proceedings");
        grand.set_field("title", "Proceedings of the Conference");
        grand.set_field("year", "2020");
        db.insert(grand);

        let result = Linter::lint(&db, None);
        assert!(
            result
                .errors
                .iter()
                .any(|e| e == "[paper] Missing booktitle"),
            "{:?}",
            result.errors
        );
        assert!(
            result.errors.iter().any(|e| e == "[paper] Missing year"),
            "{:?}",
            result.errors
        );
    }
}
