use super::*;
use crate::models::BibDatabase;
use crate::parser::BibParser;

#[test]
fn test_parse_biblatex_test_1() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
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
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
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
fn test_parser_retains_duplicate_keys() {
    let bib_content = r"
@article{same_key,
  title = {First Entry},
  author = {Author One}
}

@article{same_key,
  title = {Second Entry},
  author = {Author Two}
}
";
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
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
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
    let bib_content = r"
@article{simple2024,
  author = {Jane Doe},
  title = {Simple Paper},
  year = 2024
}
";
    let db = BiblatexAdapter::parse(bib_content).unwrap();
    assert_eq!(db.len(), 1);
    assert_eq!(db.macros.len(), 0);
    assert_eq!(db.preambles.len(), 0);
    assert_eq!(db.entries[0].key, "simple2024");
}

#[test]
fn test_biblatex_adapter_unknown_entry_type() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let bib_content = r"
@standard{rfc9000,
  title = {QUIC: A UDP-Based Multiplexed and Secure Transport},
  year = 2021
}
";
    let db = BiblatexAdapter::parse(bib_content).unwrap();
    assert_eq!(db.len(), 1);
    assert_eq!(db.entries[0].entry_type, "standard");

    let formatted = crate::formatter::format_bibliography(&db);
    assert!(formatted.contains("@standard{rfc9000,"));
    assert!(!formatted.contains("unknown"));
}

#[test]
fn test_biblatex_adapter_preserves_comments() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let bib_content = r"% file header comment
@comment{section comment}

@article{test2024,
  title = {Paper},
  year = 2024
}
";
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

#[test]
fn test_undefined_macro_reference_is_not_turned_into_literal() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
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

    let bib_without_macros = r"
@article{simple,
  author = {Charlie},
  title = {No Macros Here},
  year = 2022
}
";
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
    let bib_content = r"
@article{knuth1984,
  author = {Donald E. Knuth},
  title = {Literate Programming},
  journal = ieee,
  month = jul,
  year = 1984
}
";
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
    let clean_bib = r"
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
";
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
    let bib = r"
@Article{knuth1984,
  Author = {Knuth, D.},
  Title = {Literate Programming},
  Year = {1984}
}
";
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
fn test_biblatex_accepts_undefined_and_mixed_case_macro_references() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let src = "@string{dcg = {Discrete Comput. Geom.}}\n@article{k9, author={A}, title={T}, journal = Dcg, note = UNDEFNOTE, year=2001}\n";
    let (db, out) = format_with_both_engines(src);
    assert_eq!(db.macros.len(), 1, "placeholders must never be emitted");
    assert!(db.entries[0].is_macro_reference("note"));
    assert!(out.contains("note         = UNDEFNOTE"), "{out}");
    assert_eq!(out.matches("@string{").count(), 1, "{out}");
}
