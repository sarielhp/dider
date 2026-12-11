use super::styles_tests::make_test_entry;
#[allow(unused_imports)]
use super::*;

#[test]
fn test_rewrite_updates_reference_fields_after_assigning_all_keys() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let mut child = BibEntry::new("child", "inproceedings");
    child.set_field("author", "Bob Jones");
    child.set_field("title", "Interesting Results");
    child.set_field("year", "2020");
    for field in ["crossref", "xref"] {
        child.set_field(field, "parent");
    }
    for field in ["xdata", "related", "entryset"] {
        child.set_field(field, "parent, child, external");
    }
    child.set_field("note", "parent");
    let mut parent = BibEntry::new("parent", "proceedings");
    parent.set_field("editor", "Alice Smith");
    parent.set_field("title", "Collected Research");
    parent.set_field("year", "2020");
    let mut bib = BibDatabase::new();
    bib.insert(child);
    bib.insert(parent);
    let (rewritten, _) = KeyGenerator::rewrite_database(bib, "specs");
    let child = rewritten.get("j-ir-20").unwrap();
    assert!(rewritten.get("s-cr-20").is_some());
    for field in ["crossref", "xref"] {
        assert_eq!(child.fields[field], "s-cr-20");
    }
    for field in ["xdata", "related", "entryset"] {
        assert_eq!(child.fields[field], "s-cr-20, j-ir-20, external");
    }
    assert_eq!(child.fields["note"], "parent");
    let (again, log) = KeyGenerator::rewrite_database(rewritten.clone(), "specs");
    assert!(log.is_empty());
    assert_eq!(
        crate::formatter::format_bibliography(&rewritten),
        crate::formatter::format_bibliography(&again)
    );
}

#[test]
fn test_rewrite_database_collision() {
    let mut bib = BibDatabase::new();
    for _ in 0..30 {
        bib.insert(make_test_entry(
            "Donald E. Knuth",
            "Literate Programming",
            "1984",
        ));
    }

    let (rewritten, log) = KeyGenerator::rewrite_database(bib, "specs");
    assert_eq!(rewritten.len(), 30);
    let keys: Vec<String> = rewritten.iter().map(|e| e.key.clone()).collect();
    assert_eq!(keys[0], "k-lp-84");
    assert_eq!(keys[1], "k-lp-84a");
    assert_eq!(keys[26], "k-lp-84z");
    assert_eq!(keys[27], "k-lp-84aa");
    assert_eq!(keys[28], "k-lp-84ab");
    assert_eq!(keys[29], "k-lp-84ac");
    assert_eq!(log.len(), 30);

    // Ensure all generated keys are strictly distinct
    let unique_keys: std::collections::HashSet<_> = keys.into_iter().collect();
    assert_eq!(unique_keys.len(), 30);
}

#[test]
fn test_rewrite_database_preserves_macros() {
    let mut db = BibDatabase::new();
    db.macros.push((
        "focs".to_string(),
        "Foundations of Computer Science".to_string(),
    ));
    db.preambles.push("\\usepackage{amsmath}".to_string());
    db.comments.push("% maintainer notes".to_string());
    db.insert(make_test_entry("Donald E. Knuth", "Concrete Math", "1989"));

    let (rewritten, _) = KeyGenerator::rewrite_database(db, "specs");
    assert_eq!(rewritten.macros.len(), 1);
    assert_eq!(rewritten.macros[0].0, "focs");
    assert_eq!(rewritten.preambles.len(), 1);
    assert_eq!(rewritten.comments.len(), 1);
}

#[test]
fn test_rewrite_database_preserves_tag_suffixes_and_collision_order() {
    let mut bib = BibDatabase::new();
    let mut e1 = BibEntry::new("old-key-1-arxiv", "article");
    e1.fields
        .insert("author".to_string(), "Donald E. Knuth".to_string());
    e1.fields
        .insert("title".to_string(), "Literate Programming".to_string());
    e1.fields.insert("year".to_string(), "1984".to_string());
    bib.insert(e1);

    let mut e2 = BibEntry::new("old-key-2-arxiv", "article");
    e2.fields
        .insert("author".to_string(), "Donald E. Knuth".to_string());
    e2.fields
        .insert("title".to_string(), "Literate Programming".to_string());
    e2.fields.insert("year".to_string(), "1984".to_string());
    bib.insert(e2);

    let mut e3 = BibEntry::new("other-key-conf", "inproceedings");
    e3.fields
        .insert("author".to_string(), "Leslie Lamport".to_string());
    e3.fields
        .insert("title".to_string(), "Time Clocks".to_string());
    e3.fields.insert("year".to_string(), "1978".to_string());
    bib.insert(e3);

    let (rewritten, fix_log) = KeyGenerator::rewrite_database(bib, "specs");
    assert_eq!(rewritten.len(), 3);
    assert!(rewritten.get("k-lp-84-arxiv").is_some());
    assert!(rewritten.get("k-lp-84a-arxiv").is_some());
    assert!(rewritten.get("l-tc-78-conf").is_some());
    assert!(
        fix_log
            .iter()
            .any(|f| f == "old-key-1-arxiv -> k-lp-84-arxiv")
    );
    assert!(
        fix_log
            .iter()
            .any(|f| f == "old-key-2-arxiv -> k-lp-84a-arxiv")
    );
    assert!(
        fix_log
            .iter()
            .any(|f| f == "other-key-conf -> l-tc-78-conf")
    );
}

#[test]
fn test_regression_issue_3_unicode_and_punctuation_citation_keys() {
    assert!(KeyGenerator::is_valid_citation_key("müller:2020"));
    assert!(KeyGenerator::is_valid_citation_key("smith/2020"));
    assert!(KeyGenerator::is_valid_citation_key("Grünbaum&Shephard"));
    assert!(!KeyGenerator::is_valid_citation_key("key with spaces"));
    assert!(!KeyGenerator::is_valid_citation_key("bad,key"));
    assert!(!KeyGenerator::is_valid_citation_key("bad{key}"));
}

#[test]
fn test_rewrite_database_keeps_existing_valid_keys_without_swapping() {
    // Both entries already hold keys of the form base[suffix]; the second
    // run must not rotate them (k-lp-84a <-> k-lp-84).
    let mut bib = BibDatabase::new();
    let mut e1 = make_test_entry("Donald E. Knuth", "Literate Programming", "1984");
    e1.key = "k-lp-84a".to_string();
    let mut e2 = make_test_entry("Donald E. Knuth", "Literate Programming", "1984");
    e2.key = "k-lp-84".to_string();
    bib.insert(e1);
    bib.insert(e2);

    let (rewritten, fix_log) = KeyGenerator::rewrite_database(bib, "specs");
    let keys: Vec<&str> = rewritten.iter().map(|e| e.key.as_str()).collect();
    assert_eq!(keys, vec!["k-lp-84a", "k-lp-84"]);
    assert!(fix_log.is_empty(), "{fix_log:?}");
    assert!(rewritten.iter().all(|e| e.former_keys.is_empty()));

    // A newcomer with a stale key gets the next free suffix, and tagged keys
    // are reserved with their tag.
    let mut bib = BibDatabase::new();
    let mut held = make_test_entry("Donald E. Knuth", "Literate Programming", "1984");
    held.key = "k-lp-84-arxiv".to_string();
    let mut stale = make_test_entry("Donald E. Knuth", "Literate Programming", "1984");
    stale.key = "knuth84-arxiv".to_string();
    let mut plain = make_test_entry("Donald E. Knuth", "Literate Programming", "1984");
    plain.key = "k-lp-84b".to_string();
    bib.insert(stale);
    bib.insert(held);
    bib.insert(plain);
    let (rewritten, fix_log) = KeyGenerator::rewrite_database(bib, "specs");
    let keys: Vec<&str> = rewritten.iter().map(|e| e.key.as_str()).collect();
    assert_eq!(keys, vec!["k-lp-84a-arxiv", "k-lp-84-arxiv", "k-lp-84b"]);
    assert_eq!(fix_log, vec!["knuth84-arxiv -> k-lp-84a-arxiv"]);

    let (again, log) = KeyGenerator::rewrite_database(rewritten, "specs");
    assert!(log.is_empty());
    let keys: Vec<&str> = again.iter().map(|e| e.key.as_str()).collect();
    assert_eq!(keys, vec!["k-lp-84a-arxiv", "k-lp-84-arxiv", "k-lp-84b"]);
}

#[test]
fn test_rewrite_database_filters_self_former_keys() {
    let mut bib = BibDatabase::new();
    let mut entry = make_test_entry("Donald E. Knuth", "Literate Programming", "1984");
    entry.key = "old-knuth".to_string();
    entry.add_former_key("k-lp-84"); // Already has target key in former_keys
    bib.insert(entry);

    let (rewritten, _) = KeyGenerator::rewrite_database(bib, "specs");
    let target_entry = &rewritten.entries[0];
    assert_eq!(target_entry.key, "k-lp-84");
    assert_eq!(target_entry.former_keys, vec!["old-knuth"]);
    assert!(!target_entry.former_keys.contains(&target_entry.key));
}

/// Round-trip property over many former-key comment shapes and colliding
/// keys: rewriting is a fixpoint, keys stay unique, no entry or macro is
/// lost, and every renamed entry records its previous key.
#[test]
fn test_rewrite_round_trip_property_over_former_key_shapes_and_collisions() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    use std::fmt::Write as _;
    let shapes = [
        "% former-key: {old}\n",
        "%former-key:{old}\n",
        "% former-keys: {old}, {old}x\n",
        "% free text before\n% former-key: {old}\n",
        "% former-key: {old}\n\n",
        "",
    ];
    let keys = [
        "k-lp-84",
        "k-lp-84a",
        "k-lp-84b",
        "knuth84",
        "k-lp-84-arxiv",
        "lp",
    ];
    let titles = [
        "Literate Programming",
        "Literate Programs",
        "A Note on Graphs",
    ];
    for variant in 0..shapes.len() * keys.len() {
        let mut src = String::from("@string{CJ = \"The Computer Journal\"}\n% header\n\n");
        let mut originals = Vec::new();
        for i in 0..6 {
            let pick = (variant + i * 7) % keys.len();
            let key = format!("{}{}", keys[pick], if i % 3 == 2 { "z" } else { "" });
            let key = if originals.iter().any(|(k, _)| *k == key) {
                format!("{key}{i}")
            } else {
                key
            };
            let shape = shapes[(variant + i) % shapes.len()].replace("{old}", &format!("old{i}"));
            src.push_str(&shape);
            let _ = write!(
                src,
                "@article{{{key},\n  author = {{Donald E. Knuth}},\n  title = {{{}}},\n  journal = CJ,\n  year = 1984,\n  note = {{id{i}}}\n}}\n\n",
                titles[(variant + i) % titles.len()]
            );
            originals.push((key, format!("id{i}")));
        }

        let db = crate::parser::parse_bib(&src).expect("generated input parses");
        let (once, _) = KeyGenerator::rewrite_database(db, "specs");
        let text1 = crate::formatter::format_bibliography(&once);
        let reparsed = crate::parser::parse_bib(&text1).expect("output parses");
        let (twice, log2) = KeyGenerator::rewrite_database(reparsed, "specs");
        let text2 = crate::formatter::format_bibliography(&twice);

        assert_eq!(
            text1, text2,
            "variant {variant}: rewrite must be a fixpoint\n{src}"
        );
        assert!(
            log2.is_empty(),
            "variant {variant}: second pass renamed {log2:?}"
        );
        assert_eq!(once.macros.len(), 1, "variant {variant}: macro lost");
        assert_eq!(text1.matches("% header").count(), 1, "variant {variant}");

        let mut seen = std::collections::HashSet::new();
        for entry in &once.entries {
            assert!(
                seen.insert(entry.key.clone()),
                "variant {variant}: duplicate {}",
                entry.key
            );
        }
        assert_eq!(
            once.entries.len(),
            originals.len(),
            "variant {variant}: entry lost"
        );
        for (old_key, id) in &originals {
            let entry = once
                .entries
                .iter()
                .find(|e| {
                    e.fields
                        .get("note")
                        .is_some_and(|n| n.contains(id.as_str()))
                })
                .expect("entry survives");
            if &entry.key != old_key {
                assert!(
                    entry.former_keys.contains(old_key),
                    "variant {variant}: {old_key} -> {} without former-key record",
                    entry.key
                );
            }
        }
    }
}

#[test]
fn test_collision_counter_is_per_tag() {
    let mut bib = BibDatabase::new();
    for key in ["old1-arxiv", "old2-arxiv", "old3", "old4"] {
        let mut entry = make_test_entry("Donald E. Knuth", "Literate Programming", "1984");
        entry.key = key.to_string();
        bib.insert(entry);
    }
    let (rewritten, _) = KeyGenerator::rewrite_database(bib, "specs");
    let keys: Vec<&str> = rewritten.iter().map(|e| e.key.as_str()).collect();
    assert_eq!(
        keys,
        vec!["k-lp-84-arxiv", "k-lp-84a-arxiv", "k-lp-84", "k-lp-84a"]
    );
}

#[test]
fn test_journal_and_book_tag_suffixes_preserved() {
    for tag in ["-journal", "-book"] {
        assert_eq!(
            KeyGenerator::extract_tag_suffix(&format!("some-key{tag}")),
            Some(tag)
        );
    }

    let mut bib = BibDatabase::new();
    for key in ["old-journal", "old-book", "old"] {
        let mut entry = make_test_entry("Donald E. Knuth", "Literate Programming", "1984");
        entry.key = key.to_string();
        bib.insert(entry);
    }
    let (rewritten, _) = KeyGenerator::rewrite_database(bib, "specs");
    let keys: Vec<&str> = rewritten.iter().map(|e| e.key.as_str()).collect();
    assert_eq!(keys, vec!["k-lp-84-journal", "k-lp-84-book", "k-lp-84"]);
}

#[test]
fn test_tag_suffix_case_is_normalized() {
    let mut bib = BibDatabase::new();
    for key in ["old1-ARXIV", "old2-ARXIV"] {
        let mut entry = make_test_entry("Donald E. Knuth", "Literate Programming", "1984");
        entry.key = key.to_string();
        bib.insert(entry);
    }
    let (rewritten, _) = KeyGenerator::rewrite_database(bib, "specs");
    let keys: Vec<&str> = rewritten.iter().map(|e| e.key.as_str()).collect();
    assert_eq!(keys, vec!["k-lp-84-arxiv", "k-lp-84a-arxiv"]);
}

#[test]
fn test_generate_suffix_boundaries() {
    assert_eq!(KeyGenerator::generate_suffix(0), "a");
    assert_eq!(KeyGenerator::generate_suffix(25), "z");
    assert_eq!(KeyGenerator::generate_suffix(26), "aa");
    assert_eq!(KeyGenerator::generate_suffix(51), "az");
    assert_eq!(KeyGenerator::generate_suffix(52), "ba");
    assert_eq!(KeyGenerator::generate_suffix(701), "zz");
    assert_eq!(KeyGenerator::generate_suffix(702), "aaa");
}
