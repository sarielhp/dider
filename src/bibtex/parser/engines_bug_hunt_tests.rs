//! Regression tests: the biblatex engine adapter must not hand cyclic
//! or very deep macro/crossref graphs to the biblatex crate, which
//! recurses over them and aborts the process on a stack overflow. Both
//! engines must agree on the data instead.

use super::*;
use crate::parser::BibParser;

fn keys_of(content: &str) -> Vec<String> {
    let biblatex = BiblatexAdapter::parse(content).unwrap();
    let nom = NomAdapter::parse(content).unwrap();
    let biblatex_keys: Vec<String> = biblatex.entries.iter().map(|e| e.key.clone()).collect();
    let nom_keys: Vec<String> = nom.entries.iter().map(|e| e.key.clone()).collect();
    assert_eq!(biblatex_keys, nom_keys);
    biblatex_keys
}

#[test]
fn test_biblatex_adapter_survives_crossref_cycle() {
    let content = "@misc{a, title={A}, year={2020}, crossref={b}}\n\
                   @misc{b, title={B}, year={2020}, crossref={a}}\n";
    assert_eq!(keys_of(content), ["a", "b"]);
}

#[test]
fn test_biblatex_adapter_survives_self_and_xdata_cycles() {
    let content = "@misc{a, title={A}, year={2020}, xdata={a}}\n\
                   @misc{b, title={B}, year={2020}, xdata={c}}\n\
                   @misc{c, title={C}, year={2020}, xdata={b}}\n";
    assert_eq!(keys_of(content), ["a", "b", "c"]);
}

#[test]
fn test_biblatex_adapter_survives_macro_cycle() {
    let content = "@string{CA = CB # \"a\"}\n\
                   @string{CB = CA # \"b\"}\n\
                   @article{x, author={A}, title={T}, journal=CA, year={2020}}\n";
    assert_eq!(keys_of(content), ["x"]);
    let db = BiblatexAdapter::parse(content).unwrap();
    let names: Vec<&str> = db.macros.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, ["CA", "CB"]);
}

#[test]
fn test_ids_alias_resolves_through_key_map() {
    let content = "@article{new1, author={A}, title={T}, journal={J}, year={2020}, ids={alias1}}\n";
    let db = BiblatexAdapter::parse(content).unwrap();
    assert_eq!(db.key_map().get("ALIAS1").unwrap().key, "new1");
    assert_eq!(db.key_map().get("new1").unwrap().key, "new1");
}

#[test]
fn test_biblatex_adapter_survives_deep_crossref_chain() {
    let mut content = String::new();
    for i in 0..300 {
        if i + 1 < 300 {
            content.push_str(&format!(
                "@misc{{c{i}, title={{T{i}}}, year={{2020}}, crossref={{c{}}}}}\n",
                i + 1
            ));
        } else {
            content.push_str(&format!("@misc{{c{i}, title={{T{i}}}, year={{2020}}}}\n"));
        }
    }
    let keys = keys_of(&content);
    assert_eq!(keys.len(), 300);
    assert_eq!(keys[0], "c0");
    assert_eq!(keys[299], "c299");
}

#[test]
fn test_biblatex_adapter_accepts_braced_quotes_inside_quoted_value() {
    let content =
        "@article{q1, author={A}, title=\"Quoted {\"Title\"} Value\", journal={J}, year={2020}}\n";
    let b = BiblatexAdapter::parse(content).unwrap();
    let n = NomAdapter::parse(content).unwrap();
    assert_eq!(
        b.get("q1").unwrap().fields.get("title").map(String::as_str),
        Some("Quoted {\"Title\"} Value")
    );
    assert_eq!(
        b.get("q1").unwrap().fields.get("title"),
        n.get("q1").unwrap().fields.get("title")
    );
}

#[test]
fn test_parsers_reject_unclosed_delimiters_without_panicking() {
    let cases = [
        "@comment{",
        "@comment{é",
        "@preamble{",
        "@preamble{é",
        "@string{",
        "@article{k, title={",
        "@article{k, title={é",
        "@article{k, title=\"é",
        "@comment{a} @comment{",
        "@comment{a{b}",
    ];
    for case in cases {
        assert!(
            BiblatexAdapter::parse(case).is_err(),
            "biblatex should reject {case:?}"
        );
        assert!(
            NomAdapter::parse(case).is_err(),
            "nom should reject {case:?}"
        );
    }
}

#[test]
fn test_biblatex_adapter_accepts_dollar_inside_url_and_text() {
    let input = r#"@misc{u1,
  author = {Doe, Jane},
  title = {URL Dollar Test},
  howpublished = {\url{https://example.org/a$b~c}},
  url = {https://example.org/p$q},
  note = {Cost $5},
  year = {2020}
}"#;
    let b = BiblatexAdapter::parse(input).expect("biblatex should accept $ inside values");
    let n = NomAdapter::parse(input).expect("nom should accept $ inside values");
    for field in ["howpublished", "url", "note"] {
        assert_eq!(
            b.get("u1").unwrap().fields.get(field),
            n.get("u1").unwrap().fields.get(field),
            "{field} must be preserved verbatim"
        );
    }
    assert_eq!(
        b.get("u1")
            .unwrap()
            .fields
            .get("howpublished")
            .map(String::as_str),
        Some(r"\url{https://example.org/a$b~c}")
    );
}
