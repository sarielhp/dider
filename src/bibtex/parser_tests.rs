use super::*;

#[test]
fn test_parse_biblatex_test_1() {
    let content = std::fs::read_to_string("data/test_1.bib")
        .or_else(|_| std::fs::read_to_string("../../data/test_1.bib"))
        .unwrap();
    let res = BiblatexAdapter::parse(&content);
    assert!(res.is_ok());
    let db = res.unwrap();
    assert_eq!(db.len(), 94);
    assert_eq!(db.entries.iter().filter(|e| e.key == "Wale2008").count(), 2);
    assert!(db.get("Wale2009").is_none());
}

#[test]
fn test_parse_nom_test_1() {
    let content = std::fs::read_to_string("data/test_1.bib")
        .or_else(|_| std::fs::read_to_string("../../data/test_1.bib"))
        .unwrap();
    let res = NomAdapter::parse(&content);
    assert!(res.is_ok());
    let db = res.unwrap();
    assert_eq!(db.len(), 94);
    assert_eq!(db.entries.iter().filter(|e| e.key == "Wale2008").count(), 2);
    assert!(db.get("Wale2009").is_none());
}

#[test]
fn test_engine_default_and_selection() {
    assert_eq!(Engine::default(), Engine::Nom);
    assert_eq!(Engine::from_str("biblatex").unwrap(), Engine::Biblatex);
    assert_eq!(Engine::from_str("nom").unwrap(), Engine::Nom);
    assert_eq!(Engine::from_str("auto").unwrap(), Engine::Auto);
    assert!(Engine::from_str("invalid").is_err());
}

#[test]
fn test_parser_retains_duplicate_keys() {
    let bib_content = r#"
@article{same_key,
  title = {First Entry},
  author = {Author One}
}

@article{same_key,
  title = {Second Entry},
  author = {Author Two}
}
"#;
    let db = NomAdapter::parse(bib_content).unwrap();
    assert_eq!(db.len(), 2);
    assert_eq!(db.entries[0].key, "same_key");
    assert_eq!(db.entries[1].key, "same_key");

    let lint = crate::linter::Linter::lint(&db, None);
    assert!(
        lint.errors
            .iter()
            .any(|e| e.contains("Duplicate key found: same_key"))
    );

    let db_biblatex = BiblatexAdapter::parse(bib_content).unwrap();
    assert_eq!(db_biblatex.len(), 2);
    assert_eq!(db_biblatex.entries[0].key, "same_key");
    assert_eq!(db_biblatex.entries[1].key, "same_key");
}

#[test]
fn test_parse_and_format_macros_comments_and_preambles() {
    let bib_content = r#"% notes for maintainers
@preamble{"\makeatletter"}

@string{ieee = "IEEE Trans. Info. Theory"}

@article{test2024,
  author = {John Doe},
  title = {Sample Work},
  journal = ieee,
  year = 2024
}
"#;
    let db = NomAdapter::parse(bib_content).unwrap();
    assert_eq!(db.macros.len(), 1);
    assert_eq!(db.macros[0].0, "ieee");
    assert_eq!(db.preambles.len(), 1);
    assert_eq!(db.comments.len(), 1);

    let formatted = crate::formatter::format_bibliography(&db);
    assert!(formatted.contains("% notes for maintainers"));
    assert!(formatted.contains("@preamble"));
    assert!(formatted.contains("@string{ieee = {IEEE Trans. Info. Theory}}"));
    assert!(formatted.contains("journal      = ieee"));
}

#[test]
fn test_parse_fast_path_without_macros() {
    let bib_content = r#"
@article{simple2024,
  author = {Jane Doe},
  title = {Simple Paper},
  year = 2024
}
"#;
    let db = BiblatexAdapter::parse(bib_content).unwrap();
    assert_eq!(db.len(), 1);
    assert_eq!(db.macros.len(), 0);
    assert_eq!(db.preambles.len(), 0);
    assert_eq!(db.entries[0].key, "simple2024");
}

#[test]
fn test_biblatex_adapter_unknown_entry_type() {
    let bib_content = r#"
@standard{rfc9000,
  title = {QUIC: A UDP-Based Multiplexed and Secure Transport},
  year = 2021
}
"#;
    let db = BiblatexAdapter::parse(bib_content).unwrap();
    assert_eq!(db.len(), 1);
    assert_eq!(db.entries[0].entry_type, "standard");

    let formatted = crate::formatter::format_bibliography(&db);
    assert!(formatted.contains("@standard{rfc9000,"));
    assert!(!formatted.contains("unknown"));
}

#[test]
fn test_biblatex_adapter_preserves_comments() {
    let bib_content = r#"% file header comment
@comment{section comment}

@article{test2024,
  title = {Paper},
  year = 2024
}
"#;
    let db = BiblatexAdapter::parse(bib_content).unwrap();
    assert_eq!(db.comments.len(), 2);
    assert!(
        db.comments
            .iter()
            .any(|c| c.contains("file header comment"))
    );
    assert!(db.comments.iter().any(|c| c.contains("section comment")));

    let formatted = crate::formatter::format_bibliography(&db);
    assert!(formatted.contains("% file header comment"));
    assert!(formatted.contains("@comment{section comment}"));
}

const MACRO_FIDELITY_BIB: &str = r#"
@preamble{ " \providecommand{\Erdos}{Erd{\H o}s} " }
@preamble{" \providecommand{\CNFX}[1]{ {\em{\textrm{(#1)}}}} "}
@string{IPL = {Inform. Process. Lett.}}
@string{IPL = "Inform. Process. Lett."}
@string{UNUSED = "Never referenced"}
@string{SOCG = "Proc. Sympos. Comput. Geom."}
@string{SOCG_1991 = SOCG # ", 1991"}
@string{redefined = "first"}
@string{redefined = "second"}

@article{a1,
  author = {A. Author},
  title = {Single Word},
  journal = IPL,
  booktitle = {Algorithmica},
  series = SOCG_1991,
  month = jan,
  year = 2000
}
"#;

fn assert_macro_fidelity(db: &BibDatabase, engine: &str) {
    let names: Vec<&str> = db.macros.iter().map(|(k, _)| k.as_str()).collect();
    assert_eq!(
        names,
        vec![
            "IPL",
            "UNUSED",
            "SOCG",
            "SOCG_1991",
            "redefined",
            "redefined"
        ],
        "{engine}: every definition must survive (exact repeats collapse, redefinitions stay)"
    );
    assert_eq!(db.macros[3].1, "SOCG # \", 1991\"");
    assert_eq!(
        db.preambles.len(),
        2,
        "{engine}: preambles must stay separate"
    );

    let entry = db.get("a1").expect("entry a1");
    assert!(entry.is_macro_reference("journal"), "{engine}: journal");
    assert!(entry.is_macro_reference("series"), "{engine}: series");
    assert!(entry.is_macro_reference("month"), "{engine}: month");
    assert!(
        !entry.is_macro_reference("booktitle"),
        "{engine}: braced literal"
    );
    assert!(
        !entry.is_macro_reference("title"),
        "{engine}: braced literal"
    );
    assert_eq!(entry.fields["journal"], "IPL");

    let formatted = crate::formatter::format_bibliography(db);
    assert_eq!(
        formatted.matches("@string{").count(),
        6,
        "{engine}: formatter must emit every macro, used or not"
    );
    assert!(formatted.contains("@string{UNUSED = {Never referenced}}"));
    assert!(formatted.contains("@string{redefined = {second}}"));
    assert_eq!(formatted.matches("@preamble{").count(), 2);
    assert!(formatted.contains("journal      = IPL"));
    assert!(formatted.contains("series       = SOCG_1991"));
    assert!(formatted.contains("booktitle    = {Algorithmica}"));

    let reparsed = parse_bib(&formatted).expect("formatted output must parse");
    assert_eq!(reparsed.macros, db.macros, "{engine}: macro round-trip");
    type ParseFn = fn(&str) -> anyhow::Result<BibDatabase>;
    let engines: [(&str, ParseFn); 2] = [
        ("nom", NomAdapter::parse),
        ("biblatex", BiblatexAdapter::parse),
    ];
    for (name, parse) in engines {
        let again = parse(&formatted)
            .unwrap_or_else(|e| panic!("{name} must re-read formatted output: {e}"));
        assert_eq!(again.preambles, db.preambles, "{engine}->{name}: preambles");
        assert_eq!(again.macros, db.macros, "{engine}->{name}: macros");
    }
}

#[test]
fn test_nom_preserves_all_macros_and_references() {
    let db = NomAdapter::parse(MACRO_FIDELITY_BIB).unwrap();
    assert_macro_fidelity(&db, "nom");
}

#[test]
fn test_biblatex_preserves_all_macros_and_references() {
    let db = BiblatexAdapter::parse(MACRO_FIDELITY_BIB).unwrap();
    assert_macro_fidelity(&db, "biblatex");
}

#[test]
fn test_undefined_macro_reference_is_not_turned_into_literal() {
    let bib = r#"
@article{a1,
  author = {A. Author},
  title = {T},
  journal = ALGORITHMICA,
  note = SOMEMACRO # " and more",
  year = 2000
}
"#;
    let db = NomAdapter::parse(bib).unwrap();
    let entry = db.get("a1").unwrap();
    assert!(entry.is_macro_reference("journal"));
    let mut undefined = db.undefined_macros(None);
    undefined.sort();
    assert_eq!(undefined, vec!["ALGORITHMICA", "SOMEMACRO"]);

    let formatted = crate::formatter::format_bibliography(&db);
    assert!(formatted.contains("journal      = ALGORITHMICA"));
    assert!(formatted.contains("note         = SOMEMACRO # \" and more\""));
    assert!(!formatted.contains("{ALGORITHMICA}"));
}

#[test]
fn test_macros_preserve_definition_order() {
    let bib_content = r#"
@string{zeta_press = "University Press"}
@string{alpha_series = "Series"}

@article{test2024,
  title = {Paper},
  year = 2024
}
"#;
    let db_nom = NomAdapter::parse(bib_content).unwrap();
    assert_eq!(db_nom.macros.len(), 2);
    assert_eq!(db_nom.macros[0].0, "zeta_press");
    assert_eq!(db_nom.macros[1].0, "alpha_series");

    let db_bib = BiblatexAdapter::parse(bib_content).unwrap();
    assert_eq!(db_bib.macros.len(), 2);
    assert_eq!(db_bib.macros[0].0, "zeta_press");
    assert_eq!(db_bib.macros[1].0, "alpha_series");
}

#[test]
fn test_braced_macro_keeps_its_padding() {
    let bib_content = "@string{pre = {Proc. }}\n@string{plain = { Spaced }}\n";
    for db in [
        NomAdapter::parse(bib_content).unwrap(),
        BiblatexAdapter::parse(bib_content).unwrap(),
    ] {
        assert_eq!(db.macros[0], ("pre".to_string(), "Proc. ".to_string()));
        assert_eq!(db.macros[1].1, " Spaced ");
        let mut parts = Vec::new();
        crate::formatter::format_macros(&db.macros, &mut parts);
        assert_eq!(
            parts,
            ["@string{pre = {Proc. }}", "@string{plain = { Spaced }}"]
        );
    }
}

#[test]
fn test_padded_macro_redefinitions_are_kept_and_written_verbatim() {
    // Padding is significant: macros are concatenated, so `{Proc. }` and
    // `{Proc.}` are different definitions (BibTeX uses the last one) and
    // both must survive, byte-for-byte, in the formatted output. Likewise
    // `{ Foo }` and `"Foo"` differ.
    let bib_content = "\
@string{SOCG = {Proc. Annu. Sympos. Comput. Geom. }}\n\
@string{SOCG = {Proc. Annu. Sympos. Comput. Geom.}}\n\
@string{X = { Foo }}\n\
@string{X = \"Foo\"}\n\
@string{pre = {Proc. }}\n\
@string{pre = {Proc.} # SOCG}\n\
@string{DCG = {A}}\n\
@string{DCG = {B}}\n";
    for db in [
        NomAdapter::parse(bib_content).unwrap(),
        BiblatexAdapter::parse(bib_content).unwrap(),
    ] {
        assert_eq!(
            db.macros,
            vec![
                (
                    "SOCG".to_string(),
                    "Proc. Annu. Sympos. Comput. Geom. ".to_string()
                ),
                (
                    "SOCG".to_string(),
                    "Proc. Annu. Sympos. Comput. Geom.".to_string()
                ),
                ("X".to_string(), " Foo ".to_string()),
                ("X".to_string(), "Foo".to_string()),
                ("pre".to_string(), "Proc. ".to_string()),
                ("pre".to_string(), "{Proc.} # SOCG".to_string()),
                ("DCG".to_string(), "A".to_string()),
                ("DCG".to_string(), "B".to_string()),
            ]
        );
        let mut parts = Vec::new();
        crate::formatter::format_macros(&db.macros, &mut parts);
        assert_eq!(
            parts,
            [
                "@string{SOCG = {Proc. Annu. Sympos. Comput. Geom. }}",
                "@string{SOCG = {Proc. Annu. Sympos. Comput. Geom.}}",
                "@string{X = { Foo }}",
                "@string{X = {Foo}}",
                "@string{pre = {Proc. }}",
                "@string{pre = {Proc.} # SOCG}",
                "@string{DCG = {A}}",
                "@string{DCG = {B}}",
            ]
        );
    }
}

#[test]
fn test_formatted_output_keeps_both_padded_pre_definitions_in_order() {
    // The second definition is the effective one in BibTeX; dropping either
    // (e.g. because they differ only in padding) changes `pre # SOCG` from
    // "Proc. SOCG" to "Proc.SOCG" or vice versa.
    let bib_content =
        "@string{pre = {Proc. }} @string{pre = {Proc.}} @misc{k, booktitle = pre # SOCG}";
    for db in [
        NomAdapter::parse(bib_content).unwrap(),
        BiblatexAdapter::parse(bib_content).unwrap(),
    ] {
        assert_eq!(
            db.macros,
            vec![
                ("pre".to_string(), "Proc. ".to_string()),
                ("pre".to_string(), "Proc.".to_string()),
            ]
        );
        let formatted = crate::formatter::format_bibliography(&db);
        let string_lines: Vec<&str> = formatted
            .lines()
            .filter(|line| line.starts_with("@string{pre ="))
            .collect();
        assert_eq!(
            string_lines,
            vec!["@string{pre = {Proc. }}", "@string{pre = {Proc.}}"]
        );
    }
}

#[test]
fn test_nom_adapter_single_pass_metadata_and_abbreviations() {
    let bib_with_macros = r#"
@string{acm = "ACM Press"}
@string{ieee = "IEEE Computer Society"}

@article{k1,
  author = {Alice},
  title = {Paper 1},
  publisher = acm,
  year = 2023
}

@inproceedings{k2,
  author = {Bob},
  title = {Paper 2},
  publisher = ieee,
  year = 2024
}
"#;
    let db = NomAdapter::parse(bib_with_macros).unwrap();
    assert_eq!(db.macros.len(), 2);
    assert_eq!(db.macros[0].0, "acm");
    assert_eq!(db.macros[1].0, "ieee");
    assert_eq!(db.len(), 2);
    assert_eq!(
        db.get("k1").unwrap().fields.get("publisher").unwrap(),
        "acm"
    );
    assert_eq!(
        db.get("k2").unwrap().fields.get("publisher").unwrap(),
        "ieee"
    );

    let bib_without_macros = r#"
@article{simple,
  author = {Charlie},
  title = {No Macros Here},
  year = 2022
}
"#;
    let db_no_macro = NomAdapter::parse(bib_without_macros).unwrap();
    assert!(db_no_macro.macros.is_empty());
    assert_eq!(db_no_macro.len(), 1);
    assert_eq!(
        db_no_macro
            .get("simple")
            .unwrap()
            .fields
            .get("year")
            .unwrap(),
        "2022"
    );
}

#[test]
fn test_nom_adapter_preserves_unresolved_external_macro_tags() {
    let bib_content = r#"
@article{knuth1984,
  author = {Donald E. Knuth},
  title = {Literate Programming},
  journal = ieee,
  month = jul,
  year = 1984
}
"#;
    let db = NomAdapter::parse(bib_content).unwrap();
    assert_eq!(db.len(), 1);
    let entry = db.get("knuth1984").unwrap();
    assert_eq!(entry.fields.get("journal").unwrap(), "ieee");
    assert_eq!(entry.fields.get("month").unwrap(), "jul");
    assert_eq!(entry.fields.get("author").unwrap(), "Donald E. Knuth");
    assert_eq!(entry.fields.get("year").unwrap(), "1984");
}

#[test]
fn test_parser_metadata_detection_zero_allocation() {
    let plain = "@article{key, author = {Author}, title = {Title}, year = {2020}}";
    assert!(!has_macros_or_metadata(plain));

    let with_string_lower = "@string{venue = {ACM}}\n@article{key, title = {Title}}";
    assert!(has_macros_or_metadata(with_string_lower));

    let with_string_mixed = "@StRiNg{venue = {ACM}}\n@article{key, title = {Title}}";
    assert!(has_macros_or_metadata(with_string_mixed));

    let with_comment_pct = "% A comment line\n@article{key, title = {Title}}";
    assert!(has_macros_or_metadata(with_comment_pct));

    let with_comment_at = "@CoMmEnT{Another comment}\n@article{key, title = {Title}}";
    assert!(has_macros_or_metadata(with_comment_at));

    assert!(contains_ascii_case_insensitive(
        b"ABC @STRING DEF",
        b"@string"
    ));
    assert!(contains_ascii_case_insensitive(
        b"ABC @string DEF",
        b"@STRING"
    ));
    assert!(!contains_ascii_case_insensitive(b"ABC DEF", b"@string"));
}

#[test]
fn test_nom_adapter_fast_path_skips_raw_parse() {
    let clean_bib = r#"
@article{fast1,
  author = {First Author},
  title = {Clean Fast Path Bibliography},
  year = {2025}
}
@book{fast2,
  author = {Second Author},
  title = {Another Clean Entry},
  year = {2026}
}
"#;
    let db = NomAdapter::parse(clean_bib).unwrap();
    assert_eq!(db.len(), 2);
    assert!(db.macros.is_empty());
    assert!(db.preambles.is_empty());
    assert!(db.comments.is_empty());
    assert_eq!(
        db.get("fast1").unwrap().fields.get("author").unwrap(),
        "First Author"
    );
    assert_eq!(
        db.get("fast2").unwrap().fields.get("title").unwrap(),
        "Another Clean Entry"
    );
}

#[test]
fn test_scan_comments_fallback_unicode_char_boundary() {
    let non_ascii_content = "\u{00E9}\u{1000}\u{1000}\u{1000} note\n@comment{valid comment}\n";
    for db in [
        NomAdapter::parse(non_ascii_content).unwrap(),
        BiblatexAdapter::parse(non_ascii_content).unwrap(),
    ] {
        assert_eq!(db.comments.len(), 2, "{:?}", db.comments);
        assert_eq!(db.comments[1], "valid comment");
    }
}

#[test]
fn test_regression_issue_5_field_casing_insensitivity() {
    let bib = r#"
@Article{knuth1984,
  Author = {Knuth, D.},
  Title = {Literate Programming},
  Year = {1984}
}
"#;
    let db_nom = NomAdapter::parse(bib).unwrap();
    let entry_nom = db_nom.get("knuth1984").unwrap();
    assert_eq!(entry_nom.fields.get("author").unwrap(), "Knuth, D.");
    assert_eq!(
        entry_nom.fields.get("title").unwrap(),
        "Literate Programming"
    );
    assert_eq!(entry_nom.fields.get("year").unwrap(), "1984");

    let db_biblatex = BiblatexAdapter::parse(bib).unwrap();
    let entry_bl = db_biblatex.get("knuth1984").unwrap();
    assert_eq!(entry_bl.fields.get("author").unwrap(), "Knuth, D.");
    assert_eq!(
        entry_bl.fields.get("title").unwrap(),
        "Literate Programming"
    );
    assert_eq!(entry_bl.fields.get("year").unwrap(), "1984");
}

#[test]
fn test_regression_issue_6_multiline_comment_with_nested_braces_and_percent() {
    let bib = "@comment{\n  @article{disabled,\n    title = {Something},\n    % inline note\n    year = {2020}\n  }\n}\n";
    let db = BiblatexAdapter::parse(bib).unwrap();
    assert_eq!(db.comments.len(), 1);
    assert!(db.is_empty());
    assert!(db.comments[0].contains("@article{disabled"));
    assert!(db.comments[0].contains("title = {Something}"));
    assert!(db.comments[0].contains("% inline note"));
    assert!(db.comments[0].contains("year = {2020}"));
}

#[test]
fn test_regression_issue_7_string_concatenation_preserved() {
    let bib = r#"
@string{jacm = "J. ACM"}
@string{jacmx = jacm # " (extended)"}
@article{k,
  author = {Test},
  journal = jacm # ", vol. 3",
  title = {T},
  year = 2020
}
"#;
    let db = NomAdapter::parse(bib).unwrap();
    assert_eq!(db.macros.len(), 2);
    assert_eq!(db.macros[1].0, "jacmx");
    assert!(db.macros[1].1.contains('#'));
    let entry = db.get("k").unwrap();
    let journal = entry.fields.get("journal").unwrap();
    assert!(journal.contains('#'));
}

#[test]
fn test_load_bib_file() {
    let dir = tempfile::tempdir().unwrap();
    let valid_path = dir.path().join("valid.bib");
    std::fs::write(
        &valid_path,
        "@article{test2024,\n  author = {Alice},\n  title = {Paper},\n  year = {2024}\n}\n",
    )
    .unwrap();

    let db = load_bib_file(&valid_path).unwrap();
    assert_eq!(db.len(), 1);
    assert!(db.get("test2024").is_some());

    let legacy_path = dir.path().join("legacy.bib");
    std::fs::write(&legacy_path, "@article(test2024,\n  year = {2024}\n)\n").unwrap();
    let err = load_bib_file(&legacy_path).unwrap_err();
    assert!(err.to_string().contains("legacy delimiter"));

    let nonexistent = dir.path().join("does_not_exist.bib");
    assert!(load_bib_file(&nonexistent).is_err());
}

#[test]
fn test_former_key_comments_never_become_comments() {
    let bib =
        "% former-key: old\n@article{new,\n  author = {A},\n  title = {T},\n  year = 2000\n}\n";
    let db = NomAdapter::parse(bib).unwrap();
    assert!(db.comments.is_empty(), "{:?}", db.comments);
    assert_eq!(db.get("new").unwrap().former_keys, vec!["old"]);

    let formatted = crate::formatter::format_bibliography(&db);
    assert_eq!(formatted.matches("% former-key: old").count(), 1);
    let again = NomAdapter::parse(&formatted).unwrap();
    assert!(again.comments.is_empty(), "{:?}", again.comments);
    assert_eq!(crate::formatter::format_bibliography(&again), formatted);

    let db_b = BiblatexAdapter::parse(bib).unwrap();
    assert!(db_b.comments.is_empty(), "{:?}", db_b.comments);
    assert_eq!(db_b.get("new").unwrap().former_keys, vec!["old"]);

    // A blob mixing free text and former-key lines keeps only the free text.
    let mixed = "Header notes for this file\n% former-key: old2\n% former-key: old3\n@article{k2,\n  title = {T},\n  year = 2000\n}\n";
    let db = NomAdapter::parse(mixed).unwrap();
    assert_eq!(db.comments, vec!["Header notes for this file"]);
    assert_eq!(db.get("k2").unwrap().former_keys, vec!["old2", "old3"]);
    let formatted = crate::formatter::format_bibliography(&db);
    let again = NomAdapter::parse(&formatted).unwrap();
    assert_eq!(again.comments, db.comments);
    assert_eq!(crate::formatter::format_bibliography(&again), formatted);
}

const LOSSY_FIXTURE: &str = r#"
@string{IPL = "Inform. Process. Lett."}

@proceedings{conf99,
  title = {Proc. Conf.},
  editor = {E. Ditor},
  year = 1999
}

@inproceedings{a1,
  author = {Donald Knuth and K{\"u}hn, G.},
  title = {C\# and {{Protected}} Words},
  crossref = {conf99},
  pages = "1--10",
  number = {{3}},
  year = 2000,
  month = jul,
  journal = IPL,
  note = {Some {\"Q} note}
}
"#;

#[test]
fn test_biblatex_engine_takes_verbatim_values_from_raw_pass() {
    let db = BiblatexAdapter::parse(LOSSY_FIXTURE).unwrap();
    let e = db.get("a1").expect("a1");
    assert_eq!(e.fields["pages"], "1--10");
    assert_eq!(e.fields["number"], "{3}");
    assert_eq!(e.fields["year"], "2000");
    assert!(!e.fields.contains_key("date"), "{:?}", e.fields);
    assert_eq!(e.fields["title"], r"C\# and {{Protected}} Words");
    assert_eq!(e.fields["note"], r#"Some {\"Q} note"#);
    assert_eq!(e.fields["author"], r#"Donald Knuth and K{\"u}hn, G."#);
    assert!(
        !e.fields.contains_key("editor"),
        "crossref parent fields must not be copied into the child"
    );
    assert_eq!(e.fields["month"], "jul");
    assert!(e.is_macro_reference("journal"));
    assert_eq!(e.entry_type, "inproceedings");

    let nom = NomAdapter::parse(LOSSY_FIXTURE).unwrap();
    assert_eq!(nom.len(), db.len());
    assert_eq!(nom.macros, db.macros);
    for n in nom.iter() {
        let b = db
            .get(&n.key)
            .unwrap_or_else(|| panic!("biblatex lacks {}", n.key));
        assert_eq!(n.entry_type, b.entry_type, "{}", n.key);
        assert_eq!(n.fields, b.fields, "{}", n.key);
        assert_eq!(n.macro_refs, b.macro_refs, "{}", n.key);
        assert_eq!(n.former_keys, b.former_keys, "{}", n.key);
    }
    assert_eq!(
        crate::formatter::format_bibliography(&nom),
        crate::formatter::format_bibliography(&db)
    );
}

#[test]
fn test_nom_rejects_fieldless_entry_swallowing_next_header_and_trims_keys() {
    let bad = "@misc{Key}\n@article{foo,\n  title = {X},\n  year = 2000\n}\n";
    let err = NomAdapter::parse(bad).unwrap_err().to_string();
    assert!(err.contains("malformed citation key"), "{err}");
    assert!(err.contains("Key}"), "{err}");
    assert!(err.contains("@type{key,}"), "{err}");

    let spaced = "@misc{ Spaced ,\n  title = {X},\n  year = 2000\n}\n";
    let db = NomAdapter::parse(spaced).unwrap();
    assert_eq!(db.entries[0].key, "Spaced");
    assert_eq!(db.entries[0].fields["title"], "X");

    let ok = "@misc{Key,}\n@article{foo,\n  title = {X},\n  year = 2000\n}\n";
    let db = NomAdapter::parse(ok).unwrap();
    assert_eq!(db.len(), 2);
    assert_eq!(db.entries[0].key, "Key");
    assert_eq!(db.entries[1].key, "foo");
}

#[test]
fn test_duplicate_keys_do_not_share_former_key_comments() {
    let src = "% former-key: first-old\n@article{dup, title = {First}, year = 2000}\n\n@article{dup, title = {Second}, year = 2001}\n";
    let db = NomAdapter::parse(src).unwrap();
    assert_eq!(db.entries.len(), 2);
    assert_eq!(db.entries[0].former_keys, vec!["first-old".to_string()]);
    assert!(
        db.entries[1].former_keys.is_empty(),
        "{:?}",
        db.entries[1].former_keys
    );
    let out = crate::formatter::format_bibliography(&db);
    assert_eq!(out.matches("% former-key: first-old").count(), 1, "{out}");
}

/// Parses `src` with both engines, asserts they produce identical data and
/// output, and that re-formatting that output is a fixed point.
fn format_with_both_engines(src: &str) -> (BibDatabase, String) {
    let nom = NomAdapter::parse(src).unwrap_or_else(|e| panic!("nom: {e}"));
    let bl = BiblatexAdapter::parse(src).unwrap_or_else(|e| panic!("biblatex: {e}"));
    assert_eq!(nom.macros, bl.macros);
    assert_eq!(nom.preambles, bl.preambles);
    assert_eq!(nom.comments, bl.comments);
    assert_eq!(nom.len(), bl.len());
    for (n, b) in nom.iter().zip(bl.iter()) {
        assert_eq!(n.key, b.key);
        assert_eq!(n.entry_type, b.entry_type, "{}", n.key);
        assert_eq!(n.fields, b.fields, "{}", n.key);
        assert_eq!(n.macro_refs, b.macro_refs, "{}", n.key);
        assert_eq!(n.former_keys, b.former_keys, "{}", n.key);
    }
    let out = crate::formatter::format_bibliography(&nom);
    assert_eq!(out, crate::formatter::format_bibliography(&bl));
    for parse in [NomAdapter::parse, BiblatexAdapter::parse] {
        let again = parse(&out).unwrap_or_else(|e| panic!("re-read: {e}\n{out}"));
        assert_eq!(crate::formatter::format_bibliography(&again), out);
    }
    (nom, out)
}

#[test]
fn test_former_keys_ignore_entry_headers_inside_comment_bodies() {
    let src = "@comment{\n@article{k1,\n  title = {Old draft}\n}\n}\n\n% former-key: oldk1\n@article{k1, author={A. One}, title={Real}, year=2001}\n";
    let (db, out) = format_with_both_engines(src);
    assert_eq!(db.entries[0].former_keys, vec!["oldk1"]);
    assert_eq!(out.matches("% former-key: oldk1").count(), 1, "{out}");
    assert!(out.contains("\n  title = {Old draft}\n"), "{out}");

    // The line-based fallback map skips brace bodies too.
    let map = extract_former_keys_map(src);
    assert_eq!(
        map["k1"],
        std::collections::VecDeque::from([vec!["oldk1".to_string()]])
    );
    // ...and merges the lists when its queue disagrees with the entries.
    let aligned = aligned_former_keys_map(
        "% former-key: a\n@article{k, x={1}}\n% former-key: b\n@article{k, x={2}}\n",
        ["k"].into_iter(),
    );
    assert_eq!(
        aligned["k"],
        std::collections::VecDeque::from([vec!["a".to_string(), "b".to_string()]])
    );
}

#[test]
fn test_orphan_former_key_line_survives_as_comment() {
    let src = "% former-key: lostkey\n@string{X = {x}}\n\n@article{k1,\n  author = {A. One},\n  title = {Real},\n  year = 2001\n}\n";
    let (db, out) = format_with_both_engines(src);
    assert!(db.entries[0].former_keys.is_empty());
    assert_eq!(out.matches("% former-key: lostkey").count(), 1, "{out}");

    // Without a definition in between, re-formatting must still not attach
    // the orphan line to the first entry.
    let src = "% former-key: gone\n@comment{x}\n@article{k1, title={T}, year=2001}\n";
    let (db, out) = format_with_both_engines(src);
    assert!(db.entries[0].former_keys.is_empty(), "{out}");
    assert_eq!(out.matches("% former-key: gone").count(), 1, "{out}");

    // A former-key line followed by free text is no longer deleted either.
    let src = "% former-key: early\nnotes\n@article{k1, title={T}, year=2001}\n";
    let (db, out) = format_with_both_engines(src);
    assert!(db.entries[0].former_keys.is_empty(), "{out}");
    assert!(out.contains("% former-key: early"), "{out}");
}

#[test]
fn test_duplicate_keys_keep_their_own_macro_fields() {
    let src = "@article{dup, author={A}, title={T1}, journal = DCG, year=2001}\n\n@article{dup, author={B}, title={T2}, journal = {Literal}, year=2002}\n\n@article{dup, author={C}, title={T3}, journal = JACM, year=2003}\n";
    let (db, out) = format_with_both_engines(src);
    assert_eq!(db.entries[0].fields["journal"], "DCG");
    assert!(db.entries[0].is_macro_reference("journal"));
    assert_eq!(db.entries[1].fields["journal"], "Literal");
    assert!(!db.entries[1].is_macro_reference("journal"));
    assert_eq!(db.entries[2].fields["journal"], "JACM");
    assert!(out.contains("journal      = {Literal}"), "{out}");
}

#[test]
fn test_concatenation_pieces_keep_their_exact_text() {
    let src = "@string{SOCG = \"Proc. Sympos. Comput. Geom.\"}\n@string{SOCG7 = {Proc. 7th } # SOCG}\n@inproceedings{r6,\n  author = {A},\n  title = {T},\n  booktitle = {Proc. 7th } # SOCG,\n  note = \"a \" # SOCG # { b},\n  year = 1991\n}\n";
    let (db, out) = format_with_both_engines(src);
    let e = &db.entries[0];
    assert_eq!(e.fields["booktitle"], "{Proc. 7th } # SOCG");
    assert_eq!(e.fields["note"], "\"a \" # SOCG # { b}");
    assert_eq!(db.macros[1].1, "{Proc. 7th } # SOCG");
    assert!(out.contains("booktitle    = {Proc. 7th } # SOCG"), "{out}");
    assert!(
        out.contains("@string{SOCG7 = {Proc. 7th } # SOCG}"),
        "{out}"
    );
}

#[test]
fn test_literal_first_string_concatenation_is_read_by_both_engines() {
    let src = "@string{S1 = \"A\" # \" B\"}\n@article{k, title={{Exact} T}, author={{\\\"O}zt{\\\"u}rk, M.}, journal=S1, year=2001}\n";
    let (db, out) = format_with_both_engines(src);
    assert_eq!(
        db.macros,
        vec![("S1".to_string(), "\"A\" # \" B\"".to_string())]
    );
    let e = &db.entries[0];
    assert_eq!(e.fields["title"], "{Exact} T");
    assert_eq!(e.fields["author"], "{\\\"O}zt{\\\"u}rk, M.");
    assert_eq!(e.fields["year"], "2001");
    assert!(!e.fields.contains_key("date"));
    assert!(e.is_macro_reference("journal"));
    assert!(out.contains("@string{S1 = \"A\" # \" B\"}"), "{out}");
    assert!(out.contains("journal      = S1"), "{out}");
}

#[test]
fn test_biblatex_accepts_undefined_and_mixed_case_macro_references() {
    let src = "@string{dcg = {Discrete Comput. Geom.}}\n@article{k9, author={A}, title={T}, journal = Dcg, note = UNDEFNOTE, year=2001}\n";
    let (db, out) = format_with_both_engines(src);
    assert_eq!(db.macros.len(), 1, "placeholders must never be emitted");
    assert!(db.entries[0].is_macro_reference("note"));
    assert!(out.contains("note         = UNDEFNOTE"), "{out}");
    assert_eq!(out.matches("@string{").count(), 1, "{out}");
}

#[test]
fn test_string_value_keeps_inner_protective_braces() {
    let src = "@string{SIAM = \"{SIAM}\"}\n@string{ACM = {{ACM}}}\n@string{CS = {C\\# Lang}}\n@article{s, author={A}, title={T}, publisher=SIAM, year=2001}\n";
    let (_, out) = format_with_both_engines(src);
    assert!(out.contains("@string{SIAM = {{SIAM}}}"), "{out}");
    assert!(out.contains("@string{ACM = {{ACM}}}"), "{out}");
    assert!(out.contains("@string{CS = {C\\# Lang}}"), "{out}");
}

#[test]
fn test_commented_out_items_are_comments() {
    let src = r#"%@preamble{"\providecommand{\CNFWADS}{{\em{\textrm{(WADS)}}}}%
% @article{old,
%   title = {Old {"
@article{kept,
  title = {Kept},
  note = {100% sure @ home},
  year = 2024
}
"#;
    for db in [
        NomAdapter::parse(src).unwrap(),
        BiblatexAdapter::parse(src).unwrap(),
    ] {
        assert_eq!(db.len(), 1);
        assert_eq!(db.entries[0].key, "kept");
        assert_eq!(db.entries[0].fields["note"], "100% sure @ home");
        assert!(db.preambles.is_empty());
        let out = crate::formatter::format_bibliography(&db);
        assert!(out.contains(r"%@preamble{"), "{out}");
        assert!(out.contains("% @article{old,"), "{out}");
    }
}
