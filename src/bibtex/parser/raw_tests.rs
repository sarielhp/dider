use crate::models::BibDatabase;
use crate::parser::{BibParser, BiblatexAdapter, NomAdapter, parse_bib};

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
    type ParseFn = fn(&str) -> anyhow::Result<BibDatabase>;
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
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let db = NomAdapter::parse(MACRO_FIDELITY_BIB).unwrap();
    assert_macro_fidelity(&db, "nom");
}

#[test]
fn test_biblatex_preserves_all_macros_and_references() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let db = BiblatexAdapter::parse(MACRO_FIDELITY_BIB).unwrap();
    assert_macro_fidelity(&db, "biblatex");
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
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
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
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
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
fn test_duplicate_keys_keep_their_own_macro_fields() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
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
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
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
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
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
fn test_string_value_keeps_inner_protective_braces() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let src = "@string{SIAM = \"{SIAM}\"}\n@string{ACM = {{ACM}}}\n@string{CS = {C\\# Lang}}\n@article{s, author={A}, title={T}, publisher=SIAM, year=2001}\n";
    let (_, out) = format_with_both_engines(src);
    assert!(out.contains("@string{SIAM = {{SIAM}}}"), "{out}");
    assert!(out.contains("@string{ACM = {{ACM}}}"), "{out}");
    assert!(out.contains("@string{CS = {C\\# Lang}}"), "{out}");
}

#[test]
fn test_commented_out_items_are_comments() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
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
