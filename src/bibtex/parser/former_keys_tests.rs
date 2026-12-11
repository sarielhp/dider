use super::*;
use crate::models::BibDatabase;
use crate::parser::{BibParser, BiblatexAdapter, NomAdapter};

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
fn test_former_key_comments_never_become_comments() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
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

#[test]
fn test_duplicate_keys_do_not_share_former_key_comments() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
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

#[test]
fn test_former_keys_ignore_entry_headers_inside_comment_bodies() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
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
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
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
