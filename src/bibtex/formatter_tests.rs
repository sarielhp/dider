use super::*;

#[test]
fn test_format_field_value_single_quote_no_panic() {
    let shortcuts = crate::shortcut_registry::ShortcutRegistry::default();
    // Issue 1: Lone double quote character must not panic
    let formatted = format_field_value("note", "\"", &[], &shortcuts);
    assert_eq!(formatted, "{\"}");

    let formatted_empty = format_field_value("note", "", &[], &shortcuts);
    assert_eq!(formatted_empty, "{}");

    let formatted_paired = format_field_value("title", "\"Sample Title\"", &[], &shortcuts);
    assert_eq!(formatted_paired, "{Sample Title}");
}

#[test]
fn test_resolve_macro_field_ignores_venue_padding() {
    // Shortcut definitions may be padded, and venue literals may be
    // padded inside their delimiters; canonicalization trims both.
    let mut shortcuts = crate::shortcut_registry::ShortcutRegistry::default();
    shortcuts.parse_content("@string{SOCG = {Proc. Annu. Sympos. Comput. Geom. }}");
    let macros = vec![("LOCAL".to_string(), "Local Venue ".to_string())];
    assert_eq!(
        resolve_macro_field(
            "journal",
            "{ Proc. Annu. Sympos. Comput. Geom. }",
            &macros,
            &shortcuts
        )
        .as_deref(),
        Some("SOCG")
    );
    assert_eq!(
        resolve_macro_field(
            "journal",
            " Proc. Annu. Sympos. Comput. Geom. ",
            &macros,
            &shortcuts
        )
        .as_deref(),
        Some("SOCG")
    );
    assert_eq!(
        resolve_macro_field("publisher", "{ local }", &macros, &shortcuts).as_deref(),
        Some("LOCAL")
    );
}

#[test]
fn test_format_bibliography_macros_and_preamble_and_comments() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let mut db = BibDatabase::new();
    db.macros
        .push(("ieee".to_string(), "IEEE Trans.".to_string()));
    db.preambles.push("\\newcommand{\\noop}[1]{}".to_string());
    db.comments.push("% maintainer notes".to_string());

    let mut entry = BibEntry::new("test_key", "article");
    entry
        .fields
        .insert("journal".to_string(), "ieee".to_string());
    entry
        .fields
        .insert("title".to_string(), "Test Article".to_string());
    db.insert(entry);

    let out = format_bibliography(&db);
    assert!(out.contains("% maintainer notes"));
    assert!(out.contains("@preamble{\"\\newcommand{\\noop}[1]{}\"}"));
    assert!(out.contains("@string{ieee = {IEEE Trans.}}"));
    assert!(out.contains("journal      = ieee"));
}

#[test]
fn test_format_preserves_standard_type_and_key_and_strips_junk_fields() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let mut entry = BibEntry::new("ietf-quic", "techreport");
    entry
        .fields
        .insert("title".to_string(), "QUIC Protocol".to_string());
    entry.fields.insert("type".to_string(), "RFC".to_string());
    entry.fields.insert("key".to_string(), "IETF".to_string());
    entry
        .fields
        .insert("timestamp".to_string(), "2021-05-01".to_string());
    entry
        .fields
        .insert("bibsource".to_string(), "dblp".to_string());
    entry
        .fields
        .insert("biburl".to_string(), "https://dblp.org".to_string());
    entry
        .fields
        .insert("keyent".to_string(), "junk".to_string());

    let formatted = format_entry(&entry);
    assert!(formatted.contains("type         = {RFC}"));
    assert!(formatted.contains("key          = {IETF}"));
    assert!(!formatted.contains("timestamp"));
    assert!(!formatted.contains("bibsource"));
    assert!(!formatted.contains("biburl"));
    assert!(!formatted.contains("keyent"));
}

#[test]
fn test_format_field_value_multiple_brace_groups() {
    let shortcuts = crate::shortcut_registry::ShortcutRegistry::default();
    // Multiple brace groups separated by unbraced text must be wrapped
    let f1 = format_field_value("title", "{Analysis}: {Part 1}", &[], &shortcuts);
    assert_eq!(f1, "{{Analysis}: {Part 1}}");

    let f2 = format_field_value("title", "{DNA} Computing", &[], &shortcuts);
    assert_eq!(f2, "{{DNA} Computing}");

    // Case-protected fully braced values must be enclosed in field braces
    let f3 = format_field_value("title", "{Fully Enclosed {Nested}}", &[], &shortcuts);
    assert_eq!(f3, "{{Fully Enclosed {Nested}}}");

    // Multibyte unicode UTF-8 safe brace check
    assert!(is_fully_braced("{Über: {Automata}}"));
    assert!(!is_fully_braced("{Über}: {Automata}"));
}

#[test]
fn test_wrap_field_value_exemptions() {
    let long_path =
        "{/Users/username/Very Long Folder Path/Another Long Directory/paper with spaces.pdf}";
    let formatted = format_field_line("file", long_path, false);
    assert!(!formatted.contains('\n'), "file field must not be wrapped");
    assert_eq!(formatted, format!("  file         = {},", long_path));

    // Split so the structural audit's comment stripper does not read `//`
    // inside the literal as a line comment.
    let long_url = [
        "{https:/",
        "/example.com/very/long/url/path/that/exceeds/the/standard/seventy/eight/column/limit/without/doubt}",
    ]
    .concat();
    let formatted_url = format_field_line("url", &long_url, true);
    assert!(
        !formatted_url.contains('\n'),
        "url field must not be wrapped"
    );
}

#[test]
fn test_sort_fields_order_and_custom_fields() {
    let mut entry = BibEntry::new("test_entry", "article");
    entry.fields.insert("year".to_string(), "2024".to_string());
    entry
        .fields
        .insert("author".to_string(), "Ada Lovelace".to_string());
    entry
        .fields
        .insert("title".to_string(), "Computing Engines".to_string());
    entry
        .fields
        .insert("custom_z".to_string(), "Zeta".to_string());
    entry
        .fields
        .insert("custom_a".to_string(), "Alpha".to_string());
    entry
        .fields
        .insert("biburl".to_string(), "ignored".to_string());
    entry
        .fields
        .insert("keyent".to_string(), "ignored".to_string());

    let sorted = sort_fields(&entry, true);
    let names: Vec<&str> = sorted.iter().map(|s| s.as_str()).collect();

    assert_eq!(names[0], "author");
    assert_eq!(names[1], "title");
    assert_eq!(names[2], "year");
    assert_eq!(names[3], "custom_a");
    assert_eq!(names[4], "custom_z");
    assert_eq!(names.len(), 5);
    assert!(!names.contains(&"biburl"));

    let preserved = sort_fields(&entry, false);
    let preserved_names: Vec<&str> = preserved.iter().map(|s| s.as_str()).collect();
    assert!(preserved_names.contains(&"biburl"));
    assert!(preserved_names.contains(&"keyent"));
    assert!(!names.contains(&"keyent"));
}

#[test]
fn test_dider_fields_always_at_end() {
    let mut entry = BibEntry::new("dider_test", "article");
    entry.fields.insert("year".to_string(), "2024".to_string());
    entry
        .fields
        .insert("dider_en".to_string(), "2026-09-16".to_string());
    entry
        .fields
        .insert("dider_note".to_string(), "verified note".to_string());
    entry
        .fields
        .insert("dider_verified".to_string(), "true".to_string());
    entry
        .fields
        .insert("author".to_string(), "Alice".to_string());
    entry
        .fields
        .insert("custom_field".to_string(), "Custom".to_string());
    entry
        .fields
        .insert("isbn".to_string(), "123-456".to_string());

    let sorted = sort_fields(&entry, true);
    let names: Vec<&str> = sorted.iter().map(|s| s.as_str()).collect();

    assert_eq!(names[0], "author");
    assert_eq!(names[1], "year");
    assert_eq!(names[2], "isbn");
    assert_eq!(names[3], "custom_field");
    assert_eq!(names[4], "dider_note");
    assert_eq!(names[5], "dider_verified");
    assert_eq!(names[6], "dider_en");
    assert_eq!(names.len(), 7);
}

#[test]
fn test_regression_issue_1_commented_entry_wrapped_as_comment() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let mut db = BibDatabase::new();
    db.comments
        .push("@article{ghost, author = {X}, title = {Retracted}, year = {1999}}".to_string());
    let formatted = format_bibliography(&db);
    assert!(
        formatted.contains(
            "@comment{@article{ghost, author = {X}, title = {Retracted}, year = {1999}}}"
        )
    );
}

#[test]
fn test_regression_issue_7_format_string_concatenation() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let mut db = BibDatabase::new();
    db.macros
        .push(("jacmx".to_string(), "jacm # \" (extended)\"".to_string()));
    let formatted = format_bibliography(&db);
    assert!(formatted.contains("@string{jacmx = jacm # \" (extended)\"}"));
}

#[test]
fn test_regression_issue_10_case_protection_double_braces() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let mut db = BibDatabase::new();
    let mut entry = BibEntry::new("dna2001", "article");
    entry.set_field("title", "{Nash Equilibria in DNA Computing}");
    entry.set_field("year", "2001");
    db.insert(entry);
    let formatted = format_bibliography(&db);
    assert!(formatted.contains("title        = {{Nash Equilibria in DNA Computing}}"));
}

#[test]
fn test_regression_issue_11_builtin_month_macros() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let mut db = BibDatabase::new();
    let mut entry = BibEntry::new("k", "article");
    entry.set_field("month", "jul");
    entry.set_field("year", "2020");
    db.insert(entry);
    let formatted = format_bibliography(&db);
    assert!(formatted.contains("month        = jul"));
    assert!(!formatted.contains("month        = {jul}"));
}

#[test]
fn test_format_venue_shortcuts_never_wrapped_in_braces() {
    let mut shortcuts = crate::shortcut_registry::ShortcutRegistry::default();
    shortcuts.parse_content(
        r#"
@string{ALGORITHMICA = "Algorithmica"}
@string{DCG = "Discrete & Computational Geometry"}
"#,
    );

    // 1. Bare ALGORITHMICA in journal stays bare
    let f1 = format_field_value("journal", "ALGORITHMICA", &[], &shortcuts);
    assert_eq!(f1, "ALGORITHMICA");

    // 2. Braced {ALGORITHMICA} in journal is unbraced
    let f2 = format_field_value("journal", "{ALGORITHMICA}", &[], &shortcuts);
    assert_eq!(f2, "ALGORITHMICA");

    // 3. Lowercase {algorithmica} in journal is unbraced and canonicalized
    let f3 = format_field_value("journal", "{algorithmica}", &[], &shortcuts);
    assert_eq!(f3, "ALGORITHMICA");

    // 4. Full venue name {Discrete & Computational Geometry} is canonicalized to DCG
    let f4 = format_field_value(
        "journal",
        "{Discrete & Computational Geometry}",
        &[],
        &shortcuts,
    );
    assert_eq!(f4, "DCG");

    // 5. Unregistered identifier in macro-eligible field is wrapped in braces
    let f5 = format_field_value("journal", "CCCG_2026", &[], &shortcuts);
    assert_eq!(f5, "{CCCG_2026}");

    let f5_bhavana = format_field_value("journal", "Bhavana", &[], &shortcuts);
    assert_eq!(f5_bhavana, "{Bhavana}");

    // If defined in local @string macros, it stays bare
    let local_macros = vec![("CCCG_2026".to_string(), "Canad. Conf.".to_string())];
    let f5_macro = format_field_value("journal", "CCCG_2026", &local_macros, &shortcuts);
    assert_eq!(f5_macro, "CCCG_2026");

    // A value parsed as a macro reference stays a reference even when the
    // macro is undefined everywhere: bracing it would corrupt the data.
    let f5_ref = format_field_value_opts("journal", "CCCG_2026", &[], &shortcuts, true);
    assert_eq!(f5_ref, "CCCG_2026");
    let f5_ref_title = format_field_value_opts("title", "SOMEMACRO", &[], &shortcuts, true);
    assert_eq!(f5_ref_title, "SOMEMACRO");

    // 6. Non-macro field like title with {ALGORITHMICA} remains braced
    let f6 = format_field_value("title", "ALGORITHMICA", &[], &shortcuts);
    assert_eq!(f6, "{ALGORITHMICA}");

    let f7 = format_field_value("title", "{ALGORITHMICA}", &[], &shortcuts);
    assert_eq!(f7, "{{ALGORITHMICA}}");
}

#[test]
fn test_literal_hash_in_field_value_is_braced() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let shortcuts = crate::shortcut_registry::ShortcutRegistry::default();
    assert_eq!(
        format_field_value("title", "C # Programming", &[], &shortcuts),
        "{C # Programming}"
    );
    // A parsed macro concatenation stays bare.
    assert_eq!(
        format_field_value_opts("journal", "jacm # \", vol. 3\"", &[], &shortcuts, true),
        "jacm # \", vol. 3\""
    );
    let mut db = BibDatabase::new();
    let mut entry = BibEntry::new("k", "article");
    entry.set_field("title", "C # Programming");
    db.insert(entry);
    let formatted = format_bibliography(&db);
    let reparsed = crate::parser::parse_bib(&formatted).expect("output must parse");
    assert_eq!(
        reparsed.get("k").unwrap().fields["title"],
        "C # Programming"
    );
}

#[test]
fn test_month_literals_never_become_undefined_macros() {
    let shortcuts = crate::shortcut_registry::ShortcutRegistry::default();
    assert_eq!(format_field_value("month", "July", &[], &shortcuts), "jul");
    assert_eq!(
        format_field_value("month", "{July}", &[], &shortcuts),
        "jul"
    );
    assert_eq!(format_field_value("month", "Jul", &[], &shortcuts), "jul");
    assert_eq!(format_field_value("month", "JUL", &[], &shortcuts), "jul");
    assert_eq!(
        format_field_value("month", "Summer", &[], &shortcuts),
        "{Summer}"
    );
    // A braced literal keeps its case-protection braces like any field.
    assert_eq!(
        format_field_value("month", "{Summer}", &[], &shortcuts),
        "{{Summer}}"
    );
    assert_eq!(format_field_value("month", "7", &[], &shortcuts), "{7}");
    // A genuine macro reference to a non-builtin month macro stays bare.
    assert_eq!(
        format_field_value_opts("month", "sept", &[], &shortcuts, true),
        "sept"
    );
}

#[test]
fn test_local_macro_name_only_bare_in_macro_eligible_fields() {
    let shortcuts = crate::shortcut_registry::ShortcutRegistry::default();
    let macros = vec![("ipl".to_string(), "Inform. Process. Lett.".to_string())];
    assert_eq!(
        format_field_value("note", "{ipl}", &macros, &shortcuts),
        "{{ipl}}"
    );
    assert_eq!(
        format_field_value("note", "ipl", &macros, &shortcuts),
        "{ipl}"
    );
    assert_eq!(
        format_field_value("title", "ipl", &macros, &shortcuts),
        "{ipl}"
    );
    assert_eq!(
        format_field_value("journal", "{ipl}", &macros, &shortcuts),
        "ipl"
    );
    assert_eq!(
        format_field_value("journal", "IPL", &macros, &shortcuts),
        "ipl"
    );
    // A real reference in a non-eligible field is still honoured.
    assert_eq!(
        format_field_value_opts("note", "ipl", &macros, &shortcuts, true),
        "ipl"
    );
}

#[test]
fn test_entry_type_emitted_lowercase() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let mut entry = BibEntry::new("k", "Article");
    entry.set_field("title", "T");
    let header = format_entry(&entry).lines().next().unwrap().to_string();
    assert!(header.starts_with("@article"), "{header}");
    assert!(header.ends_with("k,"), "{header}");
}

#[test]
fn test_format_entry_ignores_former_key_matching_current_key() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let mut entry = BibEntry::new("knuth84", "article");
    entry.set_field("title", "Test");
    entry.add_former_key("old_key");
    entry.add_former_key("knuth84");
    let formatted = format_entry(&entry);
    assert!(formatted.contains("% former-key: old_key"));
    assert!(!formatted.contains("% former-key: knuth84"));
}
