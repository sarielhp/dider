#[allow(unused_imports)]
use super::*;

#[test]
fn adversarial_titles_question_marks_and_quotes() {
    let p =
        parse_reference("[15] J. Smith. \"Can sorting be done faster?\" J. ACM 45:891-923, 1998.");
    assert_eq!(p.title.as_deref(), Some("Can sorting be done faster?"));
    assert_eq!(p.venue.as_deref(), Some("J. ACM"));

    let p =
        parse_reference("[16] J. Smith. \u{201c}Can sorting be done faster?\u{201d} J. ACM, 1998.");
    assert_eq!(p.title.as_deref(), Some("Can sorting be done faster?"));

    let p =
        parse_reference("[17] Smith, J. (1998). Can sorting be done faster? Journal of Sorting.");
    assert_eq!(p.title.as_deref(), Some("Can sorting be done faster?"));
    assert_eq!(p.venue.as_deref(), Some("Journal of Sorting"));

    let p = parse_reference(
        "Smith, J. (1998). Can sorting be faster? A deterministic lower bound. J. ACM.",
    );
    assert_eq!(
        p.title.as_deref(),
        Some("Can sorting be faster? A deterministic lower bound")
    );
    assert_eq!(p.venue.as_deref(), Some("J. ACM"));
}

#[test]
fn adversarial_unicode_and_ligatures() {
    let p = parse_reference("[41] Ł. Kowalski. Discrete geometry results. Discrete Math., 2020.");
    assert_eq!(p.authors.as_deref(), Some("Ł. Kowalski"));
    assert_eq!(p.title.as_deref(), Some("Discrete geometry results"));

    let p = parse_reference("[40] Łukasz Żółwik. Discrete geometry results. Discrete Math., 2020.");
    assert_eq!(p.authors.as_deref(), Some("Łukasz Żółwik"));
    assert_eq!(p.title.as_deref(), Some("Discrete geometry results"));
    assert_eq!(p.year.as_deref(), Some("2020"));

    let p = parse_reference(
        "[42] J. Smith. E\u{fb03}cient algorithms for \u{fb02}exible networks. J. ACM, 2020.",
    );
    assert_eq!(
        p.title.as_deref(),
        Some("Efficient algorithms for flexible networks")
    );

    let p = parse_reference("[43] J. \u{fb01}eld. E\u{fb03}cient sorting. J. ACM, 2020.");
    assert_eq!(p.authors.as_deref(), Some("J. field"));
    assert_eq!(p.title.as_deref(), Some("Efficient sorting"));
}

#[test]
fn adversarial_empty_and_odd_inputs_do_not_panic() {
    for raw in [
        "",
        "   ",
        "[1]",
        "1998",
        "((((( ",
        "et al.",
        "doi:",
        "http://",
        "arXiv:",
        "[999999999999999999999] Smith. Title. 1998.",
        "Smith, J. (2019aaaaaaaaaaaaaaaa). Title here. Venue, 1998.",
        "\u{fffd}",
        "Smith\u{0301}, J. Title of the paper. Venue, 1998.",
        "\u{0130}n. Title of the paper here. Venue, 1998.",
    ] {
        let p = parse_reference(raw);
        assert_ne!(p.title.as_deref(), Some(""), "{raw:?}");
        assert_ne!(p.authors.as_deref(), Some(""), "{raw:?}");
        assert_ne!(p.venue.as_deref(), Some(""), "{raw:?}");
        let _entry = p.synthesize_entry();
        let _items = crate::pdf::refs_segment::segment_reference_items(raw);
        let _cleaned = crate::pdf::refs_segment::clean_and_unwrap_reference(raw);
    }

    let p = parse_reference("");
    assert_eq!(p.title, None);
    assert_eq!(p.authors, None);
    assert_eq!(p.year, None);
    let entry = p.synthesize_entry();
    assert!(!entry.fields.contains_key("title"), "{:?}", entry.fields);
}

#[test]
fn adversarial_fuzz_generated_references_never_panic() {
    use crate::pdf::refs_segment::{clean_and_unwrap_reference, segment_reference_items};
    // Deterministic LCG (no new crates, no network).
    let mut state: u64 = 0x5eed_1234_9876_5432;
    let mut next = move || {
        state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (state >> 33) as usize
    };
    let authors = [
        "Smith, J.",
        "J. Smith",
        "Smith & Jones",
        "van der Berg, J.",
        "Ł. Kowalski",
        "Google Research",
        "Smith, J., et al.",
        "Har-Peled, S.",
        "Smith J.",
        "",
    ];
    let titles = [
        "Sorting networks revisited",
        "Can sorting be faster?",
        "\"Quoted title here\"",
        "E\u{fb03}cient geometry algorithms",
        "A study of sorting & searching",
        "Discrete geometry results",
        "",
    ];
    let venues = [
        "J. ACM 45(6):891-923, 1998.",
        "In Proc. 25th SODA, pages 1-10, 2014.",
        "arXiv:1512.04349 [cs.CG], 2015.",
        "Springer, 2008.",
        "Ph.D. thesis, MIT, 1899.",
        "Comm. ACM, to appear.",
        "Discrete Mathematics, 2020.",
        "J. ACM, 2019a.",
        "https://doi.org/10.1145/279232.279235",
        "",
    ];
    let seps = [" ", ". ", ", ", ".\n  ", "-\n", "; ", "\n"];
    let labels = ["[1] ", "[ABC99] ", "1. ", "", "l. ", "((? "];
    for _ in 0..3000 {
        let mut raw = String::new();
        raw.push_str(labels[next() % labels.len()]);
        for part in [
            authors[next() % authors.len()],
            titles[next() % titles.len()],
            venues[next() % venues.len()],
        ] {
            if !part.is_empty() {
                raw.push_str(part);
                raw.push_str(seps[next() % seps.len()]);
            }
        }
        let p = parse_reference(&raw);
        let _entry = p.synthesize_entry();
        for field in [&p.title, &p.authors, &p.venue, &p.volume, &p.pages, &p.year] {
            assert_ne!(field.as_deref(), Some(""), "raw={raw:?}");
        }
        if let Some(year) = &p.year {
            assert_eq!(year.len(), 4, "raw={raw:?} year={year:?}");
            assert!(year.chars().all(|c| c.is_ascii_digit()), "raw={raw:?}");
            assert!(
                year.starts_with("18") || year.starts_with("19") || year.starts_with("20"),
                "raw={raw:?} year={year:?}"
            );
        }
        if let Some(pages) = &p.pages {
            assert!(
                pages
                    .chars()
                    .all(|c| c.is_ascii_digit() || matches!(c, '-' | '\u{2013}' | '\u{2014}')),
                "raw={raw:?} pages={pages:?}"
            );
        }
        let _cleaned = clean_and_unwrap_reference(&raw);
        if raw.contains('\n') {
            for item in segment_reference_items(&raw) {
                assert!(!item.trim().is_empty(), "raw={raw:?}");
                let _ = parse_reference(&item).synthesize_entry();
            }
        }
    }
}

#[test]
#[ignore = "design_question: a bare trailing number (\"SIAM J. Comput., 28.\") is ambiguous between volume and a single page; current behaviour reports it as pages"]
fn design_question_bare_trailing_number_is_volume() {
    let p = parse_reference("Smith, J. (1998). Sorting. SIAM Journal on Computing, 28.");
    assert_eq!(p.volume.as_deref(), Some("28"));
    assert_eq!(p.pages, None);
}

#[test]
#[ignore = "design_question: for a corporate book the edition may belong to the title and \"Unicode, Inc.\" to the publisher, but the plain sentence-chunk parse cannot tell; behaviour unchanged"]
fn design_question_corporate_book_publisher() {
    let p = parse_reference(
        "[9] The Unicode Consortium. The Unicode Standard, Version 15.0. Unicode, Inc., 2022.",
    );
    assert_eq!(
        p.title.as_deref(),
        Some("The Unicode Standard, Version 15.0")
    );
    assert_eq!(p.venue.as_deref(), Some("Unicode, Inc."));
}

#[test]
#[ignore = "design_question: a line break at a lexical hyphen (\"well-\\nknown\") is indistinguishable from soft hyphenation (\"algo-\\nrithm\") without a dictionary; multi-hyphen compounds are kept, single ones are joined"]
fn design_question_single_hyphen_compound_break() {
    let cleaned = crate::pdf::refs_segment::clean_and_unwrap_reference(
        "J. Smith. Well-\nknown sorting results. J. ACM, 1998.",
    );
    assert!(cleaned.contains("Well-known"), "{cleaned}");
}

#[test]
#[ignore = "design_question: glued \"&K.\" without surrounding spaces is not separated from the following initial; spaced \" & \" is handled"]
fn design_question_glued_ampersand_initial() {
    let p = parse_reference("[20] J. Smith &K. Jones. Sorting. J. ACM, 1998.");
    assert_eq!(p.authors.as_deref(), Some("J. Smith & K. Jones"));
    assert_eq!(p.title.as_deref(), Some("Sorting"));
}
