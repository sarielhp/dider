#[allow(unused_imports)]
use super::*;

#[test]
fn test_rewrite_updates_reference_fields_after_assigning_all_keys() {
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

fn make_test_entry(author: &str, title: &str, year: &str) -> BibEntry {
    let mut entry = BibEntry::new("dummy", "article");
    entry
        .fields
        .insert("author".to_string(), author.to_string());
    entry.fields.insert("title".to_string(), title.to_string());
    entry.fields.insert("year".to_string(), year.to_string());
    entry
}

#[test]
fn test_specs_style() {
    let entry = make_test_entry(
        "T. H. Cormen and C. E. Leiserson",
        "Fast Approximation Algorithms for Maximum Matching Problems",
        "1998",
    );
    assert_eq!(KeyGenerator::generate(&entry), "cl-faamm-98");
}

#[test]
fn test_author_year_style() {
    let entry = make_test_entry("Donald E. Knuth", "Literate Programming", "1984");
    assert_eq!(
        KeyGenerator::generate_with_style(&entry, "author_year"),
        "knuth1984"
    );
    assert_eq!(
        KeyGenerator::generate_with_style(&entry, "authoryear"),
        "knuth1984"
    );
}

#[test]
fn test_alpha_single_and_multi_author() {
    let single = make_test_entry("Donald E. Knuth", "Literate Programming", "1984");
    assert_eq!(KeyGenerator::generate_with_style(&single, "alpha"), "Knu84");

    let multi = make_test_entry(
        "Ronald L. Graham and Donald E. Knuth and Oren Patashnik",
        "Concrete Mathematics",
        "1989",
    );
    assert_eq!(KeyGenerator::generate_with_style(&multi, "alpha"), "GKP89");
}

#[test]
fn test_better_bibtex_style() {
    let entry = make_test_entry("Donald E. Knuth", "Literate Programming", "1984");
    assert_eq!(
        KeyGenerator::generate_with_style(&entry, "better_bibtex"),
        "knuth1984literate"
    );
    assert_eq!(
        KeyGenerator::generate_with_style(&entry, "bbt"),
        "knuth1984literate"
    );
}

#[test]
fn test_emacs_style() {
    let entry = make_test_entry("Donald E. Knuth", "Literate Programming", "1984");
    assert_eq!(
        KeyGenerator::generate_with_style(&entry, "emacs"),
        "knuth_1984_lp"
    );
}

#[test]
fn test_custom_pattern() {
    let entry = make_test_entry("Donald E. Knuth", "Literate Programming", "1984");
    assert_eq!(
        KeyGenerator::generate_with_style(&entry, "[Author]_[year:4]"),
        "Knuth_1984"
    );
    assert_eq!(
        KeyGenerator::generate_with_style(&entry, "[auth:lower]-[year:2]-[title]"),
        "k-84-lp"
    );
}

#[test]
fn test_iso_date_year_extraction() {
    let mut entry = BibEntry::new("dummy", "article");
    entry
        .fields
        .insert("author".to_string(), "Donald E. Knuth".to_string());
    entry
        .fields
        .insert("title".to_string(), "Literate Programming".to_string());
    entry
        .fields
        .insert("date".to_string(), "2024-05-01".to_string());

    assert_eq!(KeyGenerator::generate_year(&entry), "24");
    assert_eq!(KeyGenerator::generate_full_year(&entry), "2024");
    assert_eq!(KeyGenerator::generate(&entry), "k-lp-24");
}

#[test]
fn test_organization_fallback() {
    let mut entry = BibEntry::new("dummy", "manual");
    entry.fields.insert(
        "organization".to_string(),
        "World Wide Web Consortium".to_string(),
    );
    entry.fields.insert(
        "title".to_string(),
        "Extensible Markup Language".to_string(),
    );
    entry.fields.insert("year".to_string(), "1998".to_string());
    assert_eq!(KeyGenerator::generate(&entry), "c-eml-98");
}

#[test]
fn test_math_in_title_stripped() {
    let entry = make_test_entry(
        "Donald E. Knuth",
        "An $O(n \\log n)$ Sorting Algorithm",
        "1984",
    );
    assert_eq!(KeyGenerator::generate(&entry), "k-sa-84");
}

#[test]
fn test_author_separator_newlines_and_case() {
    let entry = make_test_entry(
        "Donald E. Knuth\nand Leslie Lamport AND\n Edsger W. Dijkstra",
        "Computing Concepts",
        "1990",
    );
    let names = KeyGenerator::get_author_last_names(&entry);
    assert_eq!(names, vec!["Knuth", "Lamport", "Dijkstra"]);
    assert_eq!(KeyGenerator::generate(&entry), "kld-cc-90");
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
fn test_particle_aware_surname_consistency() {
    // Issue 3: Verify "First von Last" and "von Last, First" yield identical keys
    let entry_space = make_test_entry("Ludwig van Beethoven", "Symphony No. 9 in D Minor", "1824");
    let entry_comma = make_test_entry("van Beethoven, Ludwig", "Symphony No. 9 in D Minor", "1824");

    let key_space_specs = KeyGenerator::generate(&entry_space);
    let key_comma_specs = KeyGenerator::generate(&entry_comma);
    assert_eq!(key_space_specs, key_comma_specs);
    assert!(key_space_specs.starts_with("v-"));

    let key_space_alpha = KeyGenerator::generate_with_style(&entry_space, "alpha");
    let key_comma_alpha = KeyGenerator::generate_with_style(&entry_comma, "alpha");
    assert_eq!(key_space_alpha, key_comma_alpha);
    assert_eq!(key_space_alpha, "Van24");

    let key_space_ay = KeyGenerator::generate_with_style(&entry_space, "author_year");
    let key_comma_ay = KeyGenerator::generate_with_style(&entry_comma, "author_year");
    assert_eq!(key_space_ay, key_comma_ay);
    assert_eq!(key_space_ay, "vanbeethoven1824");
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
fn test_unicode_accented_author_and_title() {
    let entry_utf8 = make_test_entry("Niklas Österlund", "Über-Automata", "2020");
    assert_eq!(KeyGenerator::generate(&entry_utf8), "o-ua-20");

    let entry_latex = make_test_entry(r#"Niklas {\"O}sterlund"#, r#"\"{U}ber-Automata"#, "2020");
    assert_eq!(KeyGenerator::generate(&entry_latex), "o-ua-20");

    let entry_accented_surnames = make_test_entry(
        "Émile Zola and Per Åström and Karel Čapek and Jan Łukasiewicz and Gerd Müller",
        "Multiple Authors Paper",
        "2022",
    );
    // Initials: Zola (z), Åström (a), Čapek (c), Łukasiewicz (l), Müller (m) -> zaclm
    assert_eq!(
        KeyGenerator::generate(&entry_accented_surnames),
        "zaclm-map-22"
    );
}

#[test]
fn test_single_word_title_prefix() {
    let entry_single = make_test_entry("Thomas H. Cormen", "Algorithms", "1990");
    assert_eq!(KeyGenerator::generate(&entry_single), "c-algor-90");

    let entry_stop_and_single = make_test_entry("Thomas H. Cormen", "The Algorithms", "1990");
    assert_eq!(KeyGenerator::generate(&entry_stop_and_single), "c-algor-90");

    let entry_short_single = make_test_entry("Alan Turing", "AI", "1950");
    assert_eq!(KeyGenerator::generate(&entry_short_single), "t-ai-50");

    let entry_multi = make_test_entry("Thomas H. Cormen", "Introduction to Algorithms", "1990");
    // "Introduction" (i), "to" (stop word), "Algorithms" (a) -> "ia"
    assert_eq!(KeyGenerator::generate(&entry_multi), "c-ia-90");
}

#[test]
fn test_author_key_field_fallback() {
    let mut entry = BibEntry::new("dummy", "misc");
    entry.fields.insert("key".to_string(), "ACM".to_string());
    entry
        .fields
        .insert("title".to_string(), "Computing Curricula".to_string());
    entry.fields.insert("year".to_string(), "2020".to_string());

    assert_eq!(KeyGenerator::generate(&entry), "a-cc-20");
}

#[test]
fn test_extract_years_day_first_and_text_prefixes() {
    let mut e1 = BibEntry::new("k1", "article");
    e1.fields.insert("year".to_string(), "May 2023".to_string());
    assert_eq!(
        KeyGenerator::extract_years(&e1),
        ("23".to_string(), "2023".to_string())
    );

    let mut e2 = BibEntry::new("k2", "article");
    e2.fields
        .insert("date".to_string(), "15-05-2023".to_string());
    assert_eq!(
        KeyGenerator::extract_years(&e2),
        ("23".to_string(), "2023".to_string())
    );

    let mut e3 = BibEntry::new("k3", "article");
    e3.fields
        .insert("year".to_string(), "Spring 2021".to_string());
    assert_eq!(
        KeyGenerator::extract_years(&e3),
        ("21".to_string(), "2021".to_string())
    );

    let mut e4 = BibEntry::new("k4", "article");
    e4.fields.insert("year".to_string(), "ca. 1998".to_string());
    assert_eq!(
        KeyGenerator::extract_years(&e4),
        ("98".to_string(), "1998".to_string())
    );

    let mut e5 = BibEntry::new("k5", "article");
    e5.fields.insert("year".to_string(), "98".to_string());
    assert_eq!(
        KeyGenerator::extract_years(&e5),
        ("98".to_string(), "1998".to_string())
    );

    let mut e6 = BibEntry::new("k6", "article");
    e6.fields.insert("year".to_string(), "03".to_string());
    assert_eq!(
        KeyGenerator::extract_years(&e6),
        ("03".to_string(), "2003".to_string())
    );
}

#[test]
fn test_generate_authors_uncapitalized_names() {
    let mut e1 = BibEntry::new("k1", "article");
    e1.fields
        .insert("author".to_string(), "alan turing".to_string());
    e1.fields.insert(
        "title".to_string(),
        "Computing Machinery and Intelligence".to_string(),
    );
    e1.fields.insert("year".to_string(), "1950".to_string());
    assert_eq!(KeyGenerator::generate(&e1), "t-cmi-50");

    let mut e2 = BibEntry::new("k2", "article");
    e2.fields
        .insert("author".to_string(), "alan mathison turing".to_string());
    e2.fields.insert(
        "title".to_string(),
        "Computing Machinery and Intelligence".to_string(),
    );
    e2.fields.insert("year".to_string(), "1950".to_string());
    assert_eq!(KeyGenerator::generate(&e2), "t-cmi-50");

    let mut e3 = BibEntry::new("k3", "article");
    e3.fields
        .insert("author".to_string(), "alan von neumann".to_string());
    e3.fields
        .insert("title".to_string(), "Quantum Mechanics".to_string());
    e3.fields.insert("year".to_string(), "1955".to_string());
    assert_eq!(KeyGenerator::generate(&e3), "v-qm-55");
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
fn test_generate_from_pattern_all_tokens_and_literals() {
    let mut entry = BibEntry::new("orig_key", "article");
    entry
        .fields
        .insert("author".to_string(), "Donald E. Knuth".to_string());
    entry.fields.insert(
        "title".to_string(),
        "Literate Programming in Practice".to_string(),
    );
    entry.fields.insert("year".to_string(), "1984".to_string());

    let pattern = "PREFIX_[auth:lower]_[auth:upper]_[author:lower]_[author:upper]_[Author]_[year:4]_[year:2]_[title]_[firstword]_[Firstword]_[veryshorttitle]_[unrecognized_token]_SUFFIX";
    let key = KeyGenerator::generate_from_pattern(&entry, pattern);

    assert!(key.starts_with("PREFIX_"));
    assert!(key.ends_with("_[unrecognized_token]_SUFFIX"));
    assert!(key.contains("k_K_knuth_KNUTH_Knuth_1984_84_"));
    assert!(key.contains("_literate_Literate_literate_"));

    let no_bracket = "plain-literal-key";
    assert_eq!(
        KeyGenerator::generate_from_pattern(&entry, no_bracket),
        "plain-literal-key"
    );

    assert_eq!(
        KeyGenerator::generate_from_pattern(&entry, "[author]_[year:4]"),
        "knuth_1984"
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
fn test_regression_issue_4_braced_corporate_authors_and_et_al() {
    let mut entry = BibEntry::new("r1", "techreport");
    entry.set_field("author", "{Barnes and Noble Research Group}");
    entry.set_field("title", "Retail Graph Models");
    entry.set_field("year", "2021");
    assert_eq!(KeyGenerator::generate(&entry), "b-rgm-21");

    let mut entry2 = BibEntry::new("r2", "article");
    entry2.set_field("author", "Knuth, Donald and others");
    entry2.set_field("title", "Literate Programming");
    entry2.set_field("year", "1984");
    assert_eq!(KeyGenerator::generate(&entry2), "k-lp-84");
}

#[test]
fn test_regression_issue_12_extract_years_pivot_and_4d() {
    let mut e1 = BibEntry::new("k1", "article");
    e1.set_field("year", "'50");
    let (y2_1, y4_1) = KeyGenerator::extract_years(&e1);
    assert_eq!(y2_1, "50");
    assert_eq!(y4_1, "1950");

    let mut e2 = BibEntry::new("k2", "article");
    e2.set_field("date", "1000 BCE tablet, ed. 2019");
    let (y2_2, y4_2) = KeyGenerator::extract_years(&e2);
    assert_eq!(y2_2, "19");
    assert_eq!(y4_2, "2019");
}

#[test]
fn test_split_authors_with_multibyte_utf8() {
    let input = "Sariel © Har-Peled and René Descartes";
    let authors = KeyGenerator::split_authors(input);
    assert_eq!(authors, vec!["Sariel © Har-Peled", "René Descartes"]);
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
fn test_title_latex_markup_is_stripped_not_misread() {
    let cases = [
        (r"\underline{Foo} Bar Baz", "s-fbb-01"),
        // `\u{2f}` spells the slashes so the rust-audit line cleaner (which
        // cuts a line at `//` before stripping strings) sees balanced braces.
        ("\\url{http:\u{2f}\u{2f}x.org} Url Title", "s-ut-01"),
        (r"{\em Emphasized} Title Here", "s-eth-01"),
        (r"\href{u}{Linked} Title", "s-lt-01"),
        (r"\emph{Kept} Words Matter", "s-kwm-01"),
        (r"\v{S}abc \H{o}rem Ipsum", "s-soi-01"),
    ];
    for (title, expected) in cases {
        let entry = make_test_entry("Alice Smith", title, "2001");
        assert_eq!(KeyGenerator::generate(&entry), expected, "title: {title}");
    }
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
fn test_specs_author_caps_and_fallback_chain() {
    // SPECS 2.1: at most 5 authors contribute initials, even with more present.
    let seven = make_test_entry(
        "A One and B Two and C Three and D Four and E Five and F Six and G Seven",
        "Test Title",
        "2001",
    );
    assert_eq!(KeyGenerator::generate(&seven), "ottff-tt-01");

    let mut entry = BibEntry::new("dummy", "book");
    entry.set_field("editor", "Alice Editor");
    entry.set_field("organization", "Zebra Corps");
    entry.set_field("title", "Test Title");
    entry.set_field("year", "2001");
    assert_eq!(KeyGenerator::generate(&entry), "e-tt-01");

    entry.set_field("author", "Bob Author");
    assert_eq!(KeyGenerator::generate(&entry), "a-tt-01");

    let mut bare = BibEntry::new("dummy", "misc");
    bare.set_field("title", "Test Title");
    bare.set_field("year", "2001");
    assert_eq!(KeyGenerator::generate(&bare), "key-tt-01");
    assert_eq!(
        KeyGenerator::generate_with_style(&bare, "author_year"),
        "key2001"
    );
    assert_eq!(KeyGenerator::generate_with_style(&bare, "alpha"), "key01");
}

#[test]
fn test_empty_or_contentless_author_falls_back_to_editor() {
    for author in ["", "   ", "others", "123 456"] {
        let mut entry = BibEntry::new("dummy", "article");
        entry.set_field("author", author);
        entry.set_field("editor", "Alice Smith");
        entry.set_field("title", "Literate Programming");
        entry.set_field("year", "1984");
        assert_eq!(
            KeyGenerator::generate(&entry),
            "s-lp-84",
            "author: {author:?}"
        );
        assert_eq!(
            KeyGenerator::get_author_last_names(&entry),
            vec!["Smith".to_string()],
            "author: {author:?}"
        );
    }
}

#[test]
fn test_tie_and_nbsp_separate_author_words() {
    let entry = make_test_entry("U.~Feige", "Graph Theory", "2001");
    assert_eq!(KeyGenerator::generate(&entry), "f-gt-01");

    // `\~` is the tilde accent, not a tie (regressions seen in a real bib).
    let entry = make_test_entry(
        r#"J. Abello and {\"O}. E{\~g}ecio{\~g}lu"#,
        "Graph Theory",
        "1991",
    );
    assert_eq!(KeyGenerator::generate(&entry), "ae-gt-91");
    let entry = make_test_entry(
        r"Gregorio Hern{\'a}ndez-Pe{\~n}alver",
        "Graph Theory",
        "1994",
    );
    assert_eq!(KeyGenerator::generate(&entry), "h-gt-94");
    let entry = make_test_entry(r"Fern\~andez and Smith", "Graph Theory", "1994");
    assert_eq!(KeyGenerator::generate(&entry), "fs-gt-94");

    let entry = make_test_entry("Ludwig~van~Beethoven", "Symphony", "1824");
    assert_eq!(KeyGenerator::generate(&entry), "v-symph-24");

    let entry = make_test_entry(
        "Donald Knuth\u{a0}and\u{a0}Leslie Lamport",
        "Computing Concepts",
        "1990",
    );
    assert_eq!(KeyGenerator::generate(&entry), "kl-cc-90");

    let entry = make_test_entry(
        "Donald Knuth~and~Leslie Lamport",
        "Computing Concepts",
        "1990",
    );
    assert_eq!(KeyGenerator::generate(&entry), "kl-cc-90");

    for et_al in ["et~al.", "et\u{a0}al."] {
        let entry = make_test_entry(
            &format!("Donald Knuth and {et_al}"),
            "Literate Programming",
            "1984",
        );
        assert_eq!(
            KeyGenerator::generate(&entry),
            "k-lp-84",
            "author: {et_al:?}"
        );
    }
}

#[test]
fn test_particle_surname_forms_agree() {
    let forms = [
        ("Mark de Berg", "de Berg, Mark", "d", "deberg2001"),
        (
            "Jan van der Berg",
            "van der Berg, Jan",
            "v",
            "vanderberg2001",
        ),
        ("Erik af Ugglas", "af Ugglas, Erik", "a", "afugglas2001"),
        (
            "Jean de la Fontaine",
            "de la Fontaine, Jean",
            "d",
            "delafontaine2001",
        ),
    ];
    for (given_first, surname_first, initial, author_year) in forms {
        for author in [given_first, surname_first] {
            let entry = make_test_entry(author, "Test Title", "2001");
            assert_eq!(
                KeyGenerator::generate(&entry),
                format!("{initial}-tt-01"),
                "author: {author}"
            );
            assert_eq!(
                KeyGenerator::generate_with_style(&entry, "author_year"),
                author_year,
                "author: {author}"
            );
        }
    }
}

#[test]
fn test_jr_comma_forms_use_surname_before_comma() {
    for (author, initial, author_year) in [
        ("Doe, Jr., John", "d", "doe2001"),
        ("Doe, Jr, John", "d", "doe2001"),
        ("Doe, John, Jr.", "d", "doe2001"),
        ("van Beethoven, Jr., Ludwig", "v", "vanbeethoven2001"),
    ] {
        let entry = make_test_entry(author, "Test Title", "2001");
        assert_eq!(
            KeyGenerator::generate(&entry),
            format!("{initial}-tt-01"),
            "author: {author}"
        );
        assert_eq!(
            KeyGenerator::generate_with_style(&entry, "author_year"),
            author_year,
            "author: {author}"
        );
    }
}

#[test]
fn test_hyphenated_and_braced_surnames_agree() {
    for author in [
        "Sariel Har-Peled",
        "Har-Peled, Sariel",
        "Sariel {Har{-}Peled}",
        "{Har{-}Peled}, Sariel",
    ] {
        let entry = make_test_entry(author, "Test Title", "2001");
        assert_eq!(
            KeyGenerator::generate(&entry),
            "h-tt-01",
            "author: {author}"
        );
        assert_eq!(
            KeyGenerator::generate_with_style(&entry, "author_year"),
            "harpeled2001",
            "author: {author}"
        );
    }

    for author in ["John {Smith}", "{Smith}, John"] {
        let entry = make_test_entry(author, "Test Title", "2001");
        assert_eq!(
            KeyGenerator::generate_with_style(&entry, "author_year"),
            "smith2001",
            "author: {author}"
        );
    }

    let corporate = make_test_entry("{World Health Organization}", "Test Title", "2001");
    assert_eq!(KeyGenerator::generate(&corporate), "w-tt-01");
    assert_eq!(
        KeyGenerator::generate_with_style(&corporate, "author_year"),
        "worldhealthorganization2001"
    );
}

#[test]
fn test_latex_accents_in_surnames() {
    for (author, author_year) in [
        (r#"G{\"o}del, Kurt"#, "godel2001"),
        (r"Erd{\H o}s, Paul", "erdos2001"),
        (r"{\v{S}}imek, Jan", "simek2001"),
        ("Paul Éluard", "eluard2001"),
        (r"{\'E}luard, Paul", "eluard2001"),
        ("Paul E\u{301}luard", "eluard2001"),
    ] {
        let entry = make_test_entry(author, "Test Title", "2001");
        assert_eq!(
            KeyGenerator::generate_with_style(&entry, "author_year"),
            author_year,
            "author: {author}"
        );
    }
}

#[test]
fn test_eth_and_thorn_fold_to_ascii_letters() {
    let entry = make_test_entry("Björk Guðmundsdóttir", "Test Title", "2001");
    assert_eq!(
        KeyGenerator::generate_with_style(&entry, "author_year"),
        "gudmundsdottir2001"
    );

    let entry = make_test_entry("Sigurður Þórsson", "Test Title", "2001");
    assert_eq!(KeyGenerator::generate(&entry), "t-tt-01");
    assert_eq!(
        KeyGenerator::generate_with_style(&entry, "author_year"),
        "torsson2001"
    );
    assert_eq!(KeyGenerator::generate_with_style(&entry, "alpha"), "Tor01");
}

#[test]
fn test_specs_stop_words_exhaustive_from_specs_list() {
    // Every word in the SPECS 2.2 `ignored.word` list, copied verbatim.
    let stop_words = [
        "of",
        "and",
        "for",
        "on",
        "in",
        "to",
        "from",
        "via",
        "the",
        "with",
        "a",
        "an",
        "at",
        "by",
        "or",
        "into",
        "during",
        "including",
        "until",
        "against",
        "among",
        "throughout",
        "despite",
        "towards",
        "upon",
        "concerning",
        "about",
        "like",
        "through",
        "over",
        "before",
        "between",
        "after",
        "since",
        "without",
        "under",
        "within",
        "along",
        "following",
        "across",
        "behind",
        "beyond",
        "plus",
        "except",
        "but",
        "up",
        "out",
        "around",
        "down",
        "off",
        "above",
        "near",
    ];
    assert_eq!(stop_words.len(), 52);
    for stop in stop_words {
        for title in [format!("{stop} Alpha Beta"), format!("Alpha {stop} Beta")] {
            let entry = make_test_entry("Alice Smith", &title, "2001");
            assert_eq!(KeyGenerator::generate(&entry), "s-ab-01", "title: {title}");
        }
    }
}

#[test]
fn test_title_word_selection_caps_and_single_word_prefix() {
    let entry = make_test_entry(
        "Alice Smith",
        "Alpha Beta Gamma Delta Epsilon Zeta Eta",
        "2001",
    );
    assert_eq!(KeyGenerator::generate(&entry), "s-abgde-01");

    let entry = make_test_entry(
        "Alice Smith",
        "The Alpha and Beta of Gamma for Delta on Epsilon Zeta",
        "2001",
    );
    assert_eq!(KeyGenerator::generate(&entry), "s-abgde-01");

    let entry = make_test_entry("Alice Smith", "Électricité", "2001");
    assert_eq!(KeyGenerator::generate(&entry), "s-elect-01");

    let long_single_word = "a".repeat(5000);
    let entry = make_test_entry("Alice Smith", &long_single_word, "2001");
    assert_eq!(KeyGenerator::generate(&entry), "s-aaaaa-01");
}

#[test]
fn test_title_missing_empty_or_contentless_is_notitle() {
    for title in ["", "   ", "!!!", "The Of And", "$x^2$"] {
        let entry = make_test_entry("Donald E. Knuth", title, "1984");
        assert_eq!(
            KeyGenerator::generate(&entry),
            "k-notitle-84",
            "title: {title:?}"
        );
    }

    let mut entry = BibEntry::new("dummy", "article");
    entry.set_field("author", "Donald E. Knuth");
    entry.set_field("year", "1984");
    assert_eq!(KeyGenerator::generate(&entry), "k-notitle-84");
}

#[test]
fn test_title_math_variants_are_stripped() {
    for title in [
        r"Bounds on \(O(n \log n)\) Revisited",
        "Bounds on \\(x +\ny\\) Revisited",
        "Bounds $$x+y$$ Revisited",
        r"Price \$x and \$y Models",
    ] {
        let entry = make_test_entry("Alice Smith", title, "2001");
        let expected = if title.starts_with("Price") {
            "s-pxym-01"
        } else {
            "s-br-01"
        };
        assert_eq!(KeyGenerator::generate(&entry), expected, "title: {title:?}");
    }
}

#[test]
fn test_title_dash_variants_separate_words() {
    for title in [
        "Well-Known Problems",
        "Well--Known Problems",
        "Well\u{2013}Known Problems",
        "Well\u{2014}Known Problems",
        "Well\u{2010}Known Problems",
        "Well\u{2011}Known Problems",
        "Well\u{2212}Known Problems",
    ] {
        let entry = make_test_entry("Alice Smith", title, "2001");
        assert_eq!(
            KeyGenerator::generate(&entry),
            "s-wkp-01",
            "title: {title:?}"
        );
    }

    let entry = make_test_entry("Alice Smith", "Well\u{2010}Known Problems", "2001");
    assert_eq!(KeyGenerator::generate_first_title_word(&entry), "well");
}

#[test]
fn test_crlf_separators_in_author_and_title() {
    let entry = make_test_entry(
        "Donald Knuth\r\nand Leslie Lamport",
        "Alpha\r\nBeta\tGamma",
        "1990",
    );
    assert_eq!(KeyGenerator::generate(&entry), "kl-abg-90");
}

#[test]
fn test_year_fallback_to_date_when_year_unusable() {
    for year in ["", "n.d."] {
        let mut entry = BibEntry::new("dummy", "article");
        entry.set_field("author", "Donald E. Knuth");
        entry.set_field("title", "Literate Programming");
        entry.set_field("year", year);
        entry.set_field("date", "2024-05-01");
        assert_eq!(
            KeyGenerator::extract_years(&entry),
            ("24".to_string(), "2024".to_string()),
            "year: {year:?}"
        );
        assert_eq!(KeyGenerator::generate(&entry), "k-lp-24");
    }

    let mut entry = BibEntry::new("dummy", "article");
    entry.set_field("year", "2020");
    entry.set_field("date", "1999-01-01");
    assert_eq!(
        KeyGenerator::extract_years(&entry),
        ("20".to_string(), "2020".to_string())
    );
}

#[test]
fn test_out_of_range_years_still_extract() {
    for (year, expected) in [
        ("1750", ("50", "1750")),
        ("1799", ("99", "1799")),
        ("2100", ("00", "2100")),
        ("9999", ("99", "9999")),
        ("1000", ("00", "1000")),
    ] {
        let mut entry = BibEntry::new("dummy", "article");
        entry.set_field("year", year);
        assert_eq!(
            KeyGenerator::extract_years(&entry),
            (expected.0.to_string(), expected.1.to_string()),
            "year: {year}"
        );
    }

    let entry = make_test_entry("Alice Smith", "Test Title", "1750");
    assert_eq!(KeyGenerator::generate(&entry), "s-tt-50");
}

#[test]
fn test_missing_year_defaults_to_00() {
    let mut entry = BibEntry::new("dummy", "article");
    entry.set_field("author", "Donald E. Knuth");
    entry.set_field("title", "Literate Programming");
    assert_eq!(
        KeyGenerator::extract_years(&entry),
        ("00".to_string(), "2000".to_string())
    );
    assert_eq!(KeyGenerator::generate(&entry), "k-lp-00");
}

#[test]
fn test_non_ascii_year_digits_do_not_panic() {
    for year in ["20\u{1d7d0}\u{1d7d2}", "٢٠٢٤"] {
        let mut entry = BibEntry::new("dummy", "article");
        entry.set_field("year", year);
        assert_eq!(
            KeyGenerator::extract_years(&entry),
            ("00".to_string(), "2000".to_string()),
            "year: {year:?}"
        );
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

#[test]
fn test_style_names_case_whitespace_and_unknown_fallback() {
    let entry = make_test_entry("Donald E. Knuth", "Literate Programming", "1984");
    assert_eq!(
        KeyGenerator::generate_with_style(&entry, " SPECS "),
        "k-lp-84"
    );
    assert_eq!(KeyGenerator::generate_with_style(&entry, "Alpha"), "Knu84");
    assert_eq!(
        KeyGenerator::generate_with_style(&entry, "AUTHOR_YEAR"),
        "knuth1984"
    );
    assert_eq!(
        KeyGenerator::generate_with_style(&entry, " BBT "),
        "knuth1984literate"
    );
    assert_eq!(
        KeyGenerator::generate_with_style(&entry, "nonsense-style"),
        "k-lp-84"
    );
}

#[test]
fn test_custom_pattern_missing_fields_and_unclosed_token() {
    let mut bare = BibEntry::new("dummy", "misc");
    bare.set_field("year", "");
    assert_eq!(
        KeyGenerator::generate_from_pattern(
            &bare,
            "[auth]-[author]-[title]-[firstword]-[year:2]-[year:4]"
        ),
        "key-key-notitle-notitle-00-2000"
    );

    let entry = make_test_entry("Donald E. Knuth", "Literate Programming", "1984");
    assert_eq!(
        KeyGenerator::generate_from_pattern(&entry, "[Author"),
        "[Author"
    );
    assert_eq!(
        KeyGenerator::generate_with_style(&entry, "[Author"),
        "k-lp-84"
    );
}

#[test]
fn test_other_styles_missing_creator_and_title() {
    let mut entry = BibEntry::new("dummy", "misc");
    entry.set_field("year", "1984");
    assert_eq!(KeyGenerator::generate(&entry), "key-notitle-84");
    assert_eq!(
        KeyGenerator::generate_with_style(&entry, "author_year"),
        "key1984"
    );
    assert_eq!(
        KeyGenerator::generate_with_style(&entry, "better_bibtex"),
        "key1984notitle"
    );
    assert_eq!(
        KeyGenerator::generate_with_style(&entry, "emacs"),
        "key_1984_notitle"
    );
}

#[test]
#[ignore = "design question: SPECS says strip non-alphanumeric punctuation; must '/' separate title words like '-' does (giving i/o), or glue them (current)? Changing this rewrites keys for titles like 'and/or'."]
fn test_title_slash_separates_words_design_question() {
    let entry = make_test_entry("Alice Smith", "Input/Output Systems", "2001");
    assert_eq!(KeyGenerator::generate(&entry), "s-ios-01");
}

#[test]
#[ignore = "design question: BibTeX positional grammar reads the last token of a no-comma name as the surname, so 'Doe Jr.' has surname Jr; only the comma form 'Doe, Jr., John' marks the suffix. Should Scholar-style 'John Doe Jr.' nevertheless give Doe?"]
fn test_noncomma_jr_suffix_design_question() {
    let entry = make_test_entry("John Doe Jr.", "Test Title", "2001");
    assert_eq!(KeyGenerator::generate(&entry), "d-tt-01");
    assert_eq!(
        KeyGenerator::generate_with_style(&entry, "author_year"),
        "doe2001"
    );
}

#[test]
#[ignore = "design question: SPECS does not specify transliteration for non-Latin scripts (Greek, CJK, ...); Greek surnames currently clean to empty and fall back to 'key'. A scheme (pinyin, polytonic Greek, ...) is a product decision."]
fn test_nonlatin_surname_transliteration_design_question() {
    let entry = make_test_entry("Γεώργιος Παπαδόπουλος", "Test Title", "2001");
    assert_eq!(KeyGenerator::generate(&entry), "p-tt-01");
    assert_eq!(
        KeyGenerator::generate_with_style(&entry, "author_year"),
        "papadopoulos2001"
    );
}

#[test]
#[ignore = "design question: nested LaTeX commands are stripped by Matcher::strip_latex in matcher.rs (outside this file's area), whose single-pass [^}]* capture truncates at the inner brace; fixing nested-command stripping belongs there."]
fn test_nested_latex_commands_in_title_design_question() {
    let entry = make_test_entry(
        "Alice Smith",
        r"\emph{Deep \underline{Learning}} Models",
        "2001",
    );
    assert_eq!(KeyGenerator::generate(&entry), "s-dlm-01");
}

#[test]
#[ignore = "design question: capitalized particles are treated as surname particles (needed for 'Van Buren', 'De Niro'), but that also reads the given name in 'Van Morrison' as part of the surname. BibTeX's lowercase-only von rule would give Morrison; capitalized-surname-particle data would break. Needs a product decision."]
fn test_capitalized_van_given_name_design_question() {
    let entry = make_test_entry("Van Morrison", "Test Title", "2001");
    assert_eq!(KeyGenerator::generate(&entry), "m-tt-01");
    assert_eq!(
        KeyGenerator::generate_with_style(&entry, "author_year"),
        "morrison2001"
    );
}

#[test]
#[ignore = "design question: particle vocabulary is open-ended (af, av, zu, ap, ...); the lowercase-middle-word heuristic catches unlisted particles in properly capitalized names, but an all-lowercase name with an unlisted particle ('erik af ugglas') falls through to the last word. Expanding the particle list is a vocabulary decision."]
fn test_all_lowercase_unlisted_particle_design_question() {
    let entry = make_test_entry("erik af ugglas", "Test Title", "2001");
    assert_eq!(KeyGenerator::generate(&entry), "a-tt-01");
}
