//! Regression tests for `latex extract` key/macros resolution in the
//! model layer: BibTeX-folded key lookup (including former keys),
//! referenced-key delimiters, and transitive, ordered `@string` selection.

use super::*;
use std::time::{Duration, Instant};

#[test]
fn test_key_map_resolves_case_differences_first_wins() {
    let mut db = BibDatabase::new();
    let mut first = BibEntry::new("Smith20", "article");
    first.set_field("title", "First");
    db.insert(first);
    let mut second = BibEntry::new("smith20", "article");
    second.set_field("title", "Second");
    db.insert(second);
    db.insert(BibEntry::new("MÜLLER20", "article"));

    let map = db.key_map();
    assert_eq!(map.get("SMITH20").unwrap().key, "Smith20");
    assert_eq!(map.get("smith20").unwrap().key, "Smith20");
    assert_eq!(map.get("  smith20 ").unwrap().key, "Smith20");
    assert_eq!(map.get("müller20").unwrap().key, "MÜLLER20");
    assert!(map.contains_key("sMiTh20"));
    assert!(!map.contains_key("absent"));
    assert_eq!(map.len(), 2);
}

#[test]
fn test_key_map_resolves_former_keys_but_real_keys_win() {
    let mut db = BibDatabase::new();
    let mut renamed = BibEntry::new("newkey", "article");
    renamed.add_former_key("oldkey");
    renamed.add_former_key("shared");
    db.insert(renamed);
    let mut real = BibEntry::new("shared", "article");
    real.set_field("title", "Real");
    db.insert(real);
    let mut later = BibEntry::new("later", "article");
    later.add_former_key("oldkey");
    db.insert(later);

    let map = db.key_map();
    assert_eq!(map.get("oldkey").unwrap().key, "newkey");
    assert_eq!(map.get("OLDKEY").unwrap().key, "newkey");
    // A real key beats another entry's former-key claim to the same name.
    assert_eq!(map.get("shared").unwrap().key, "shared");
    assert_eq!(map.get("SHARED").unwrap().key, "shared");
    assert_eq!(map.get("later").unwrap().key, "later");
}

#[test]
fn test_referenced_keys_strips_delimiters_and_whitespace() {
    let mut entry = BibEntry::new("child", "misc");
    entry.set_field("crossref", "{Parent}");
    entry.set_field("xdata", "\"D1\", {d2} , plain ");
    entry.set_field("related", " { other } ");
    assert_eq!(
        entry.referenced_keys(),
        vec![
            "Parent".to_string(),
            "D1".to_string(),
            "d2".to_string(),
            "plain".to_string(),
            "other".to_string()
        ]
    );
}

fn macro_names(macros: &[(String, String)]) -> Vec<&str> {
    macros.iter().map(|(name, _)| name.as_str()).collect()
}

#[test]
fn test_required_macros_includes_preamble_only_macros_transitively() {
    let mut db = BibDatabase::new();
    db.preambles.push("\"pre \" # PMAC # \"\"".to_string());
    db.insert(BibEntry::new("plain", "misc"));
    let candidates: Vec<(String, String)> = vec![
        ("PMAC".to_string(), "PMACBASE # \"!\"".to_string()),
        ("PMACBASE".to_string(), "{Base}".to_string()),
        ("UNUSED".to_string(), "{Unused}".to_string()),
    ];

    let required = db.required_macros(&candidates);
    // Included via the preamble, its own dependency first, unused dropped.
    assert_eq!(macro_names(&required), ["PMACBASE", "PMAC"]);
}

#[test]
fn test_required_macros_orders_forward_definitions_before_use() {
    let mut db = BibDatabase::new();
    let mut entry = BibEntry::new("a", "article");
    entry.set_macro_field("journal", "FWD");
    db.insert(entry);
    let candidates: Vec<(String, String)> = vec![
        ("FWD".to_string(), "LATER # \"!\"".to_string()),
        ("UNUSED".to_string(), "{Unused}".to_string()),
        ("LATER".to_string(), "{Late}".to_string()),
    ];

    let required = db.required_macros(&candidates);
    assert_eq!(macro_names(&required), ["LATER", "FWD"]);
}

#[test]
fn test_required_macros_cycle_keeps_order_and_terminates() {
    let mut db = BibDatabase::new();
    let mut entry = BibEntry::new("a", "article");
    entry.set_macro_field("journal", "CA");
    db.insert(entry);
    let candidates: Vec<(String, String)> = vec![
        ("CA".to_string(), "CB # \"a\"".to_string()),
        ("CB".to_string(), "CA # \"b\"".to_string()),
    ];

    let required = db.required_macros(&candidates);
    assert_eq!(macro_names(&required), ["CA", "CB"]);
}

#[test]
fn test_required_macros_scales_over_many_candidates() {
    let mut candidates: Vec<(String, String)> = Vec::with_capacity(20_000);
    for i in 0..2_000 {
        candidates.push((format!("M{i}"), format!("{{Macro {i}}}")));
    }
    for i in 0..18_000 {
        candidates.push((format!("U{i}"), format!("{{Unused {i}}}")));
    }
    let mut db = BibDatabase::new();
    for i in 0..2_000 {
        let mut entry = BibEntry::new(&format!("k{i}"), "article");
        entry.set_macro_field("journal", &format!("M{i}"));
        db.insert(entry);
    }

    let started = Instant::now();
    let required = db.required_macros(&candidates);
    assert_eq!(required.len(), 2_000);
    assert_eq!(required[0].0, "M0");
    assert_eq!(required[1_999].0, "M1999");
    assert!(
        started.elapsed() < Duration::from_secs(10),
        "required_macros over 20,000 candidates took {:?}",
        started.elapsed()
    );
}
