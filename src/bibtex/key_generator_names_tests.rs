use super::styles_tests::make_test_entry;
#[allow(unused_imports)]
use super::*;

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
fn test_split_authors_with_multibyte_utf8() {
    let input = "Sariel © Har-Peled and René Descartes";
    let authors = KeyGenerator::split_authors(input);
    assert_eq!(authors, vec!["Sariel © Har-Peled", "René Descartes"]);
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
