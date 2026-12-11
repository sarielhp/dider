//! `latex extract` output-shape tests for the formatter: macro
//! definitions before every use (entries and preambles alike), and a
//! format/parse round trip that is byte-stable and lint-clean.

use super::*;

#[test]
fn test_format_orders_macros_before_preamble_and_entries_and_lints_clean() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let mut db = BibDatabase::new();
    db.macros = vec![
        ("FWD".to_string(), "LATER # \"!\"".to_string()),
        ("LATER".to_string(), "{Late Journal}".to_string()),
        ("UNUSED".to_string(), "{Never Used}".to_string()),
    ];
    db.preambles.push("\"pre \" # FWD # \"\"".to_string());
    let mut entry = BibEntry::new("a", "article");
    entry.set_field("author", "Ann Author");
    entry.set_field("title", "Alpha Results");
    entry.set_field("year", "2020");
    entry.set_macro_field("journal", "FWD");
    db.insert(entry);

    let formatted = format_bibliography(&db);
    let pos = |needle: &str| formatted.find(needle).unwrap_or(usize::MAX);
    assert!(
        pos("@string{LATER") < pos("@string{FWD"),
        "dependency before use:\n{formatted}"
    );
    assert!(
        pos("@string{FWD") < pos("@preamble{"),
        "macros before the preamble that uses them:\n{formatted}"
    );
    assert!(
        pos("@preamble{") < pos("@article{a,"),
        "preamble before entries:\n{formatted}"
    );

    // The written form parses under the public parser, lints without
    // errors (in particular no forward-macro error), and reformats to
    // itself byte-for-byte.
    let parsed = crate::parser::parse_bib(&formatted).unwrap();
    let lint = crate::linter::Linter::lint(&parsed, None);
    assert!(lint.errors.is_empty(), "{:?}\n{formatted}", lint.errors);
    assert_eq!(format_bibliography(&parsed), formatted);
}

#[test]
fn test_format_macro_cycle_keeps_original_order_without_hanging() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let mut db = BibDatabase::new();
    db.macros = vec![
        ("CA".to_string(), "CB # \"a\"".to_string()),
        ("CB".to_string(), "CA # \"b\"".to_string()),
    ];
    let mut entry = BibEntry::new("a", "article");
    entry.set_macro_field("journal", "CA");
    db.insert(entry);

    let formatted = format_bibliography(&db);
    assert!(formatted.find("@string{CA").unwrap() < formatted.find("@string{CB").unwrap());
    let parsed = crate::parser::parse_bib(&formatted).unwrap();
    assert_eq!(parsed.macros.len(), 2);
}
