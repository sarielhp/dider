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
            "[t] title: 'clean fix' would brace PTAS, Voronoi so styles"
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

// ---- adversarial bug-hunt tests -------------------------------------------------
// Every documented rule is probed in both directions (the next block):
// a clean entry must not be flagged, and a broken one must be.

fn lint_text(content: &str) -> LintResult {
    crate::commands::lint::lint_content(content, "test.bib")
        .unwrap_or_else(|e| panic!("test bib must parse: {e:#}\n{content}"))
}

fn lint_text_err(content: &str) -> String {
    crate::commands::lint::lint_content(content, "test.bib")
        .unwrap_err()
        .to_string()
}

fn has(list: &[String], needle: &str) -> bool {
    list.iter().any(|m| m.contains(needle))
}

#[test]
fn test_xdata_parent_supplies_booktitle_and_year() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let r = lint_text(
        "@xdata{pd, booktitle={Proceedings of Testing}, year={2021}}\n\
             @inproceedings{paper, author={A}, title={Beta Methods}, xdata={pd}}\n",
    );
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    // The @xdata block itself is not a cited work: no missing-field nags.
    assert!(!has(&r.warnings, "[pd] Missing"), "{:?}", r.warnings);
    assert!(!has(&r.warnings, "[paper] Missing"), "{:?}", r.warnings);
}

#[test]
fn test_xdata_missing_target_warns_even_when_child_is_complete() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let r = lint_text(
        "@inproceedings{paper, author={A}, title={T}, booktitle={BT}, year={2020}, xdata={nowhere}}\n",
    );
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert!(
        has(&r.warnings, "[paper] xdata 'nowhere' is not in this file"),
        "{:?}",
        r.warnings
    );

    // And when the child needed the parent, the errors stay (plus the warning).
    let r = lint_text("@inproceedings{paper, author={A}, title={T}, xdata={nowhere}}\n");
    assert!(
        has(&r.errors, "[paper] Missing booktitle"),
        "{:?}",
        r.errors
    );
    assert!(has(&r.errors, "[paper] Missing year"), "{:?}", r.errors);
    assert!(has(&r.warnings, "xdata 'nowhere'"), "{:?}", r.warnings);
}

#[test]
fn test_xdata_multiple_parents_and_case_and_spaces() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    // booktitle from the first parent, year from the second.
    let r = lint_text(
        "@xdata{a1, booktitle={BT}}\n@xdata{b1, year={2021}}\n\
             @inproceedings{paper, author={A}, title={T}, xdata={a1, b1}}\n",
    );
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    for key in ["a1", "b1", "paper"] {
        assert!(
            !has(&r.warnings, &format!("[{key}] Missing")),
            "{:?}",
            r.warnings
        );
    }

    // Keys fold case and tolerate surrounding spaces, like `crossref`.
    let r = lint_text(
        "@xdata{ProcData, booktitle={BT}, year={2021}}\n\
             @inproceedings{paper, author={A}, title={T}, xdata={ procdata }}\n",
    );
    assert!(r.errors.is_empty(), "{:?}", r.errors);
}

#[test]
fn test_set_and_xdata_entries_skip_required_field_checks() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let r = lint_text(
        "@set{theset, entryset={a, b}}\n\
             @article{a, author={A}, title={T}, journal={JOT}, year={2020}}\n\
             @book{b, author={A}, title={U}, year={2021}, publisher={P}}\n",
    );
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert!(!has(&r.warnings, "[theset] Missing"), "{:?}", r.warnings);
}

#[test]
fn test_conference_is_inproceedings_for_required_booktitle() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let r = lint_text("@conference{p, author={A}, title={T}, year={2020}}\n");
    assert!(has(&r.errors, "[p] Missing booktitle"), "{:?}", r.errors);
    let r = lint_text("@CONFERENCE{p2, author={A}, title={T}, booktitle={BT}, year={2020}}\n");
    assert!(r.errors.is_empty(), "{:?}", r.errors);
}

#[test]
fn test_nonascii_keys_fold_case_for_duplicates() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let r = lint_text(
        "@article{M\u{DC}LLER20, author={A}, title={T}, journal={JOT}, year={2020}}\n\
             @article{m\u{FC}ller20, author={B}, title={U}, journal={JOT}, year={2021}}\n",
    );
    assert!(
        has(&r.errors, "case is ignored): M\u{DC}LLER20, m\u{FC}ller20"),
        "{:?}",
        r.errors
    );

    // ü and plain u are different keys, not a case collision.
    let r = lint_text(
        "@article{m\u{FC}ller20, author={A}, title={T}, journal={JOT}, year={2020}}\n\
             @article{muller20, author={B}, title={U}, journal={JOT}, year={2021}}\n",
    );
    assert!(!has(&r.errors, "Duplicate key"), "{:?}", r.errors);
    assert!(!has(&r.errors, "case is ignored"), "{:?}", r.errors);
}

#[test]
fn test_braced_empty_values_do_not_satisfy_required_fields() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    // `journal = {{}}` stores "{}" -- an empty form, not a journal name.
    let mut e = BibEntry::new("k", "article");
    e.set_field("author", "A");
    e.set_field("title", "T");
    e.set_field("journal", "{}");
    e.set_field("year", "2020");
    let r = lint_single(e, None);
    assert!(has(&r.errors, "[k] Missing journal"), "{:?}", r.errors);
    assert!(
        has(&r.warnings, "[k] Empty field 'journal'"),
        "{:?}",
        r.warnings
    );
    assert!(!has(&r.warnings, "too short"), "{:?}", r.warnings);

    let mut e = BibEntry::new("k2", "article");
    e.set_field("author", "A");
    e.set_field("title", "T");
    e.set_field("journal", "JOT");
    e.set_field("year", "{}");
    let r = lint_single(e, None);
    assert!(has(&r.errors, "[k2] Missing year"), "{:?}", r.errors);

    let mut e = BibEntry::new("k3", "article");
    e.set_field("author", "A");
    e.set_field("title", "{}");
    e.set_field("journal", "JOT");
    e.set_field("year", "2020");
    let r = lint_single(e, None);
    assert!(has(&r.warnings, "[k3] Missing title"), "{:?}", r.warnings);
    assert!(
        has(&r.warnings, "[k3] Empty field 'title'"),
        "{:?}",
        r.warnings
    );
    assert!(r.errors.is_empty(), "{:?}", r.errors);

    // The same through the parser: {{}} in the source.
    let r = lint_text("@article{k4, author={A}, title={T}, journal={{}}, year={2020}}\n");
    assert!(has(&r.errors, "[k4] Missing journal"), "{:?}", r.errors);
}

#[test]
fn test_macro_doi_is_not_malformed_and_empty_doi_not_double_reported() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let r = lint_text(
        "@string{MYDOI = {10.1000/182}}\n\
             @article{k, author={A}, title={T}, journal={JOT}, year={2020}, doi=MYDOI}\n",
    );
    assert!(!has(&r.warnings, "Malformed DOI"), "{:?}", r.warnings);

    let r = lint_text(
        "@string{PRE = {10.1000/}}\n\
             @article{k, author={A}, title={T}, journal={JOT}, year={2020}, doi=PRE # {182}}\n",
    );
    assert!(!has(&r.warnings, "Malformed DOI"), "{:?}", r.warnings);

    // A literal junk DOI is still flagged (existing direction).
    let r = lint_text(
        "@article{k, author={A}, title={T}, journal={JOT}, year={2020}, doi={not a doi}}\n",
    );
    assert!(
        has(&r.warnings, "Malformed DOI: not a doi"),
        "{:?}",
        r.warnings
    );

    // An empty DOI gets the empty-field warning only.
    let r = lint_text("@article{k, author={A}, title={T}, journal={JOT}, year={2020}, doi={{}}}\n");
    assert!(has(&r.warnings, "Empty field 'doi'"), "{:?}", r.warnings);
    assert!(!has(&r.warnings, "Malformed DOI"), "{:?}", r.warnings);
}

#[test]
fn test_undefined_macro_inside_string_definition_warns() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let r = lint_text(
        "@string{USEME = UNDEFINEDMACRO # {x}}\n\
             @article{k, author={A}, title={T}, journal={JOT}, year={2020}}\n",
    );
    assert!(
        has(
            &r.warnings,
            "@string 'USEME' uses undefined macro 'UNDEFINEDMACRO'"
        ),
        "{:?}",
        r.warnings
    );

    // Defined before use (and builtin months): silent.
    let r = lint_text(
        "@string{DEF = {x}}\n@string{USEME = DEF # jan}\n\
             @article{k, author={A}, title={T}, journal={JOT}, year={2020}}\n",
    );
    assert!(
        !has(&r.warnings, "uses undefined macro"),
        "{:?}",
        r.warnings
    );
    assert!(r.errors.is_empty(), "{:?}", r.errors);

    // Defined (only) further down: the forward-use error, no undefined warning.
    let r = lint_text(
        "@string{USEME = DEF # {x}}\n@string{DEF = {x}}\n\
             @article{k, author={A}, title={T}, journal={JOT}, year={2020}}\n",
    );
    assert!(
        has(&r.errors, "defined after them: USEME"),
        "{:?}",
        r.errors
    );
    assert!(
        !has(&r.warnings, "uses undefined macro"),
        "{:?}",
        r.warnings
    );

    // Defined only in the shortcuts registry: silent with the registry.
    let mut db = BibDatabase::new();
    db.macros
        .push(("USEME".to_string(), "IPL # {x}".to_string()));
    let mut e = BibEntry::new("k", "article");
    e.set_field("author", "A");
    e.set_field("title", "T");
    e.set_field("journal", "JOT");
    e.set_field("year", "2020");
    db.insert(e);
    let mut shortcuts = ShortcutRegistry::default();
    shortcuts.parse_content("@string{IPL = {Inform. Process. Lett.}}");
    let r = Linter::lint(&db, Some(&shortcuts));
    assert!(
        !has(&r.warnings, "uses undefined macro"),
        "{:?}",
        r.warnings
    );
}

#[test]
fn test_undefined_macro_in_preamble_warns() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let r = lint_text(
        "@preamble{UNDEFINEDMACRO # {x}}\n\
             @article{k, author={A}, title={T}, journal={JOT}, year={2020}}\n",
    );
    assert!(
        has(
            &r.warnings,
            "@preamble uses undefined macro 'UNDEFINEDMACRO'"
        ),
        "{:?}",
        r.warnings
    );

    // A defined macro, and a plain quoted preamble command: silent.
    let r = lint_text(
        "@string{PRE = {x}}\n@preamble{PRE # {y}}\n@preamble{\"\\newcommand{\\SortNoop}{}\"}\n\
             @article{k, author={A}, title={T}, journal={JOT}, year={2020}}\n",
    );
    assert!(
        !has(&r.warnings, "@preamble uses undefined"),
        "{:?}",
        r.warnings
    );
    assert!(r.errors.is_empty(), "{:?}", r.errors);
}

#[test]
fn test_concatenated_macro_fields_clean_and_undefined() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let r = lint_text(
        "@string{SOCG = {Proc. Annu. Sympos. Comput. Geom. }}\n\
             @inproceedings{k, author={A}, title={T}, booktitle={Proc. } # SOCG, year={2020}}\n",
    );
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert!(
        !has(&r.warnings, "Undefined @string macro"),
        "{:?}",
        r.warnings
    );

    let r = lint_text(
        "@inproceedings{k, author={A}, title={T}, booktitle={Proc. } # NOSUCHMACRO, year={2020}}\n",
    );
    assert!(
        has(
            &r.warnings,
            "Undefined @string macro 'NOSUCHMACRO' in field 'booktitle'"
        ),
        "{:?}",
        r.warnings
    );
}

#[test]
fn test_braces_and_quotes_inside_values() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    // Braces balanced inside a quoted value, and a quote inside braces
    // (which does not end the quoted value): both clean.
    let r = lint_text(
        "@article{k, author={A}, title=\"On {B}races {and} More\", journal={JOT}, year={2020}}\n",
    );
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    let r = lint_text(
        "@article{k, author={A}, title=\"A {5\" display} Problem\", journal={JOT}, year={2020}}\n",
    );
    assert!(r.errors.is_empty(), "{:?}", r.errors);

    // An unbalanced brace inside quotes is a parse failure, exit-error path.
    let err = lint_text_err(
        "@article{k, author={A}, title=\"Unbalanced { brace\", journal={JOT}, year={2020}}\n",
    );
    assert!(!err.is_empty());
}

#[test]
fn test_braced_accents_clean_unbraced_warn() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let r = lint_text(
        "@article{k, author={Kurt G{\\\"o}del}, title={On Gr{\\\"o}bner Bases}, journal={JOT}, year={2020}}\n",
    );
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert!(!has(&r.warnings, "Unicode, or accents"), "{:?}", r.warnings);

    let r = lint_text(
        "@article{k, author={Paul Erd{\\H{o}}s}, title={T}, journal={JOT}, year={2020}}\n",
    );
    assert!(!has(&r.warnings, "Unicode, or accents"), "{:?}", r.warnings);

    let r = lint_text(
        "@article{k, author={Kurt G\\\"odel}, title={Paul Erd\\H{o}s}, journal={JOT}, year={2020}}\n",
    );
    assert!(
        has(
            &r.warnings,
            "[k] Unicode, or accents or math not in braces, in author, title"
        ),
        "{:?}",
        r.warnings
    );
}

#[test]
fn test_math_delimiter_backslash_runs() {
    let clean = |title: &str| {
        let mut e = BibEntry::new("k", "misc");
        e.set_field("author", "A");
        e.set_field("title", title);
        e.set_field("year", "2000");
        !has(&lint_single(e, None).errors, "Unbalanced math")
    };
    // `\\` is an escaped backslash; the $ after it opens math.
    assert!(clean(r"Line \\$x$ end"), "balanced pair after \\\\");
    // `\$` is a literal dollar; no math at all.
    assert!(clean(r"A \$5 Bargain"));
    // `\\$x$` plus a doubled pair later stays even.
    assert!(clean(r"On $a$$b$ stuff"));
    // Three backslashes escape the $, leaving the last $ unclosed.
    assert!(!clean(r"\\\$x$"));
    assert!(!clean("Unclosed $math"));
}

#[test]
fn test_escaped_braces_are_counted_like_bibtex() {
    // BibTeX counts \{ and \} as braces for balancing (the parser does
    // too), so a lone \{ is unbalanced and a matched pair is fine.
    let mut e = BibEntry::new("k", "misc");
    e.set_field("author", "A");
    e.set_field("title", r"On \{Sets\} and Things");
    e.set_field("year", "2000");
    let r = lint_single(e, None);
    assert!(!has(&r.errors, "Unbalanced braces"), "{:?}", r.errors);

    let mut e = BibEntry::new("k2", "misc");
    e.set_field("author", "A");
    e.set_field("title", r"On \{ Sets");
    e.set_field("year", "2000");
    let r = lint_single(e, None);
    assert!(
        has(&r.errors, "[k2] Unbalanced braces in field 'title'"),
        "{:?}",
        r.errors
    );
}

#[test]
fn test_entry_type_case_and_biblatex_types() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    // Any case works, for the clean and the broken direction.
    let r = lint_text("@ARTICLE{k, author={A}, title={T}, year={2020}}\n");
    assert!(has(&r.errors, "[k] Missing journal"), "{:?}", r.errors);
    let r = lint_text("@ArTiClE{k2, author={A}, title={T}, journal={JOT}, year={2020}}\n");
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    let r = lint_text("@INPROCEEDINGS{k3, author={A}, title={T}, year={2020}}\n");
    assert!(has(&r.errors, "[k3] Missing booktitle"), "{:?}", r.errors);

    // biblatex types: @online needs no journal/booktitle, and its
    // missing year is a warning only (never an error).
    let r = lint_text("@OnLiNe{k4, author={A}, title={T}, url={https://example.com}}\n");
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert!(has(&r.warnings, "[k4] Missing year"), "{:?}", r.warnings);

    // `date` satisfies the year requirement, `journaltitle` the journal.
    let r =
        lint_text("@article{k5, author={A}, title={T}, journaltitle={JOT}, date={2020-05-01}}\n");
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    let r = lint_text("@inproceedings{k6, author={A}, title={T}, booktitle={BT}, date={2020}}\n");
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    let r = lint_text(
        "@online{k7, author={A}, title={T}, date={2020-01-01}, url={https://example.com}}\n",
    );
    assert!(!has(&r.warnings, "[k7] Missing year"), "{:?}", r.warnings);
}

#[test]
fn test_string_preamble_comment_blocks_are_not_entries() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let r = lint_text(
        "@string{JOT = {Journal of Tests}}\n\
             @preamble{\"\\newcommand{\\SortNoop}{}\"}\n\
             @comment{Contact me@example.com or see @string fake}\n\
             @comment{}\n\
             @comment{outer {inner} text}\n\
             @article{k, author={A}, title={T}, journal=JOT, year={2020}}\n",
    );
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
}

#[test]
fn test_string_cycle_and_self_reference() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let r = lint_text(
        "@string{A = B # {x}}\n@string{B = A # {y}}\n\
             @article{k, author={A}, title={T}, journal={JOT}, year={2020}}\n",
    );
    assert!(has(&r.errors, "cycle: A, B"), "{:?}", r.errors);

    // A macro mentioning itself is left alone (no cycle error).
    let r = lint_text(
        "@string{A = A # {x}}\n\
             @article{k, author={A}, title={T}, journal={JOT}, year={2020}}\n",
    );
    assert!(!has(&r.errors, "cycle"), "{:?}", r.errors);
}

#[test]
fn test_stray_at_and_percent_comments() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    // A % comment line inside an entry: BibTeX has no comments there.
    let r = lint_text(
        "@article{k,\n  % a note\n  author={A}, title={T}, journal={JOT}, year={2020}}\n",
    );
    assert!(
        has(&r.errors, "% comment line(s) inside entries"),
        "{:?}",
        r.errors
    );

    // A stray @ between entries would start a bogus entry in BibTeX,
    // including one inside a % comment (fix rewrites those to (at)).
    for text in [
        "hello @world this is text\n",
        "% mail me@example.com\n",
        "contact me@example.com\n",
    ] {
        let clean = "@article{k, author={A}, title={T}, journal={JOT}, year={2020}}\n";
        let r = lint_text(&format!("{text}{clean}"));
        assert!(
            has(&r.errors, "'@' in text between entries"),
            "{text:?}: {:?}",
            r.errors
        );
    }

    // A plain % comment above an entry is clean.
    let r = lint_text(
        "% a plain note\n@article{k, author={A}, title={T}, journal={JOT}, year={2020}}\n",
    );
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
}

#[test]
fn test_duplicate_fields_same_warns_different_errors() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let r =
        lint_text("@article{k, author={A}, title={T}, title={T}, journal={JOT}, year={2020}}\n");
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert!(
        has(&r.warnings, "[k] field 'title' repeated"),
        "{:?}",
        r.warnings
    );

    let r =
        lint_text("@article{k, author={A}, title={T}, title={U}, journal={JOT}, year={2020}}\n");
    assert!(
        has(
            &r.errors,
            "[k] field 'title' repeated with a different value"
        ),
        "{:?}",
        r.errors
    );

    // Field names fold case.
    let r =
        lint_text("@article{k, author={A}, TITLE={T}, title={U}, journal={JOT}, year={2020}}\n");
    assert!(
        has(&r.errors, "field 'title' repeated with a different value"),
        "{:?}",
        r.errors
    );

    // A whitespace-only difference inside the braces is the same value.
    let r =
        lint_text("@article{k, author={A}, title={T }, title={T}, journal={JOT}, year={2020}}\n");
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert!(
        has(&r.warnings, "[k] field 'title' repeated"),
        "{:?}",
        r.warnings
    );

    // Three occurrences: one same-value warning, one conflicting error.
    let r = lint_text(
        "@article{k, author={A}, title={T}, title={T}, title={V}, journal={JOT}, year={2020}}\n",
    );
    assert!(
        has(&r.errors, "repeated with a different value"),
        "{:?}",
        r.errors
    );
    assert!(
        has(&r.warnings, "[k] field 'title' repeated"),
        "{:?}",
        r.warnings
    );
}

#[test]
fn test_crlf_files_clean_and_broken() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let r = lint_text(
        "@article{k,\r\n  author = {A},\r\n  title = {T},\r\n  journal = {JOT},\r\n  year = {2020}\r\n}\r\n",
    );
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);

    let r =
        lint_text("@article{k,\r\n  author = {A},\r\n  title = {T},\r\n  year = {2020}\r\n}\r\n");
    assert!(has(&r.errors, "[k] Missing journal"), "{:?}", r.errors);

    let r = lint_text(
        "@article{k,\r\n  title = {T},\r\n  title = {U},\r\n  author = {A},\r\n  journal = {JOT},\r\n  year = {2020}}\r\n",
    );
    assert!(
        has(&r.errors, "repeated with a different value"),
        "{:?}",
        r.errors
    );

    let r = lint_text(
        "@article{k,\r\n  % note\r\n  author = {A},\r\n  title = {T},\r\n  journal = {JOT},\r\n  year = {2020}}\r\n",
    );
    assert!(
        has(&r.errors, "% comment line(s) inside entries"),
        "{:?}",
        r.errors
    );
}

#[test]
fn test_line_numbers_after_multiline_values_and_crlf() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    // Parenthesized entry after a three-line title value: line 8.
    let lf = "@article{k1,\n author={A},\n title={Line one\n line two\n line three},\n journal={JOT},\n year={2020}}\n@article(k2,\n author={A}, title={T}, journal={JOT}, year={2020})\n";
    assert!(
        lint_text_err(lf).contains("Line 8:"),
        "{}",
        lint_text_err(lf)
    );

    // The two-line-title CRLF variant: the paren entry is on line 7.
    let crlf = "@article{k1,\r\n author={A},\r\n title={Line one\r\n line two},\r\n journal={JOT},\r\n year={2020}}\r\n@article(k2,\r\n author={A}, title={T}, journal={JOT}, year={2020})\r\n";
    assert!(
        lint_text_err(crlf).contains("Line 7:"),
        "{}",
        lint_text_err(crlf)
    );

    // A parse error in the second entry points at that entry (line 7),
    // with LF and with CRLF line endings.
    let bad = "@article{k1,\n author={A},\n title={T},\n journal={JOT},\n year={2020}}\n\n@article{k2,\n author={A},\n title={Unclosed {brace},\n journal={JOT},\n year={2020}}\n";
    assert!(
        lint_text_err(bad).contains("at line 7"),
        "{}",
        lint_text_err(bad)
    );
    let bad_crlf = bad.replace('\n', "\r\n");
    assert!(
        lint_text_err(&bad_crlf).contains("at line 7"),
        "{}",
        lint_text_err(&bad_crlf)
    );
}

#[test]
fn test_bom_and_empty_files() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let r = lint_text("\u{FEFF}@article{k, author={A}, title={T}, journal={JOT}, year={2020}}\n");
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);

    for content in ["", "% only a comment\n", "@string{X = {y}}\n"] {
        let r = lint_text(content);
        assert!(r.errors.is_empty(), "{content:?}: {:?}", r.errors);
        assert!(r.warnings.is_empty(), "{content:?}: {:?}", r.warnings);
    }
}

#[test]
fn test_empty_fields_in_all_forms() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let r = lint_text(
        "@article{k, author={A}, title={T}, journal={JOT}, year={2020}, note={}, volume=\"\", pages={  }, doi={}}\n",
    );
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    for field in ["note", "volume", "pages", "doi"] {
        assert!(
            has(&r.warnings, &format!("Empty field '{field}'")),
            "{field}: {:?}",
            r.warnings
        );
    }
}

#[test]
fn test_lint_scales_to_20000_crossref_entries() {
    // Regression guard for the quadratic parent scans and key-collision
    // grouping: 20k children citing a parent at the very end, each
    // missing fields only the parent can supply. Before the indexed
    // lookups this took over ten seconds in a debug build via the CLI;
    // the generous bound only trips on a pathological regression.
    let mut db = BibDatabase::new();
    for i in 0..20_000 {
        let mut e = BibEntry::new(&format!("key{i}"), "inproceedings");
        e.set_field("author", "A");
        e.set_field("title", &format!("Paper {i}"));
        e.set_field("crossref", "proc");
        db.insert(e);
    }
    let mut proc_entry = BibEntry::new("proc", "proceedings");
    proc_entry.set_field("title", "Proceedings");
    proc_entry.set_field("editor", "E");
    proc_entry.set_field("year", "2020");
    proc_entry.set_field("publisher", "P");
    db.insert(proc_entry);

    let start = std::time::Instant::now();
    let r = Linter::lint(&db, None);
    assert!(
        r.errors.is_empty(),
        "{:?}",
        &r.errors[..r.errors.len().min(3)]
    );
    assert!(
        start.elapsed() < std::time::Duration::from_secs(30),
        "20k-entry lint took {:?}",
        start.elapsed()
    );
}

// ---- design questions -----------------------------------------------------------
// Intent is unclear from docs/guide.md and `dider bibfile lint -H`;
// behaviour is left unchanged and these encode the candidate reading.

/// Should an unknown entry type (not article/book/online/...) be
/// flagged? Neither the guide nor `-H` lists such a check; BibTeX
/// ignores unknown types while biber rejects them.
#[test]
#[ignore]
fn design_question_unknown_entry_type_warns() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let r = lint_text("@frobnicate{k, author={A}, title={T}, year={2020}}\n");
    assert!(has(&r.warnings, "unknown entry type"), "{:?}", r.warnings);
}

/// biblatex requires `booktitle` (and usually `publisher`) for
/// `@incollection`, but the guide's mandatory list is only
/// author/title/year, and only article/inproceedings get required
/// venue errors today.
#[test]
#[ignore]
fn design_question_incollection_requires_booktitle() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let r = lint_text("@incollection{k, author={A}, title={T}, year={2020}, publisher={P}}\n");
    assert!(has(&r.errors, "[k] Missing booktitle"), "{:?}", r.errors);
}

/// Classic BibTeX accepts a bare `@comment` running to end of line.
/// dider's parsers require braces for `@comment` everywhere, so lint
/// currently reports the `@` as stray; supporting it is a parser
/// change, not a lint rule change.
#[test]
#[ignore]
fn design_question_unbraced_comment_block() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let r = lint_text(
        "@comment a note to end of line\n\
             @article{k, author={A}, title={T}, journal={JOT}, year={2020}}\n",
    );
    assert!(r.errors.is_empty(), "{:?}", r.errors);
}

/// Two entries with the same title, type and authors but different
/// DOIs are silently kept apart (different published versions?).
/// `fix` reports suspected duplicates when core fields conflict;
/// whether differing DOIs should count as a conflict is unclear.
#[test]
#[ignore]
fn design_question_same_title_different_dois_suspected() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let r = lint_text(
        "@article{k1, author={A}, title={Same Title Here}, journal={JOT}, year={2020}, doi={10.1000/111}}\n\
             @article{k2, author={A}, title={Same Title Here}, journal={JOT}, year={2020}, doi={10.1000/222}}\n",
    );
    assert!(has(&r.warnings, "suspected duplicate"), "{:?}", r.warnings);
}

/// Should lint expand a macro-valued `pages` field before applying
/// the single-hyphen check (as it must not for a literal DOI)? Today
/// macro values are never inspected for pages.
#[test]
#[ignore]
fn design_question_macro_pages_single_hyphen() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let r = lint_text(
        "@string{PG = {10-20}}\n\
             @article{k, author={A}, title={T}, journal={JOT}, year={2020}, pages=PG}\n",
    );
    assert!(
        has(&r.warnings, "Single hyphen in pages"),
        "{:?}",
        r.warnings
    );
}

/// A braced single-word `@string` value (`{B}`) is stored by the
/// parser without its braces, indistinguishable from the bare
/// reference `B`: lint then reports a spurious forward-use error
/// for `A`. Telling the two apart belongs to the parser's stored
/// macro form, not to this check.
#[test]
#[ignore]
fn design_question_single_word_braced_string_value_is_literal() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let r = lint_text(
        "@string{A = {B}}\n@string{B = {x}}\n\
             @article{k, author={A}, title={T}, journal={JOT}, year={2020}}\n",
    );
    assert!(r.errors.is_empty(), "{:?}", r.errors);
}

#[test]
fn test_leeni_alt_entries_and_macros_are_lint_errors() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let r = lint_text(concat!(
        "@string{SOCG_leeni_alt_2 = {SoCG alt}}\n",
        "@article{Knuth84, author={A}, title={T}, journal={JOT}, year={1984}}\n",
        "@article{Knuth84_leeni_alt_2, author={A}, title={T2}, journal={JOT}, year={1984}}\n",
        "@article{key_leeni_alt_foo, author={B}, title={T3}, journal={JOT}, year={2020}}\n",
    ));
    assert!(
        has(
            &r.errors,
            "[Knuth84_leeni_alt_2] unresolved leeni --bib-fix alternative for 'Knuth84'"
        ),
        "{:?}",
        r.errors
    );
    assert!(
        has(
            &r.errors,
            "@string 'SOCG_leeni_alt_2' is an unresolved leeni --bib-fix alternative for 'SOCG'"
        ),
        "{:?}",
        r.errors
    );
    assert!(!has(&r.errors, "key_leeni_alt_foo"), "{:?}", r.errors);
}
