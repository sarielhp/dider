#[allow(unused_imports)]
use super::*;

#[test]
fn test_split_venue_metadata_extracts_volume_pages_and_year() {
    let parts = split_venue_metadata("The Computer Journal, 27(2):97–111, 1984");
    assert_eq!(parts.venue.as_deref(), Some("The Computer Journal"));
    assert_eq!(parts.volume.as_deref(), Some("27"));
    assert_eq!(parts.pages.as_deref(), Some("97-111"));

    let parts = split_venue_metadata(
        "In Advances in Neural Information Processing Systems, pages 5998–6008, 2017",
    );
    assert_eq!(
        parts.venue.as_deref(),
        Some("Advances in Neural Information Processing Systems")
    );
    assert_eq!(parts.volume, None);
    assert_eq!(parts.pages.as_deref(), Some("5998-6008"));

    let parts = split_venue_metadata("In: Proc. 5th Symp., pp. 12-19");
    assert_eq!(parts.venue.as_deref(), Some("Proc. 5th Symp"));
    assert_eq!(parts.pages.as_deref(), Some("12-19"));

    let parts = split_venue_metadata("Nature Physics");
    assert_eq!(parts.venue.as_deref(), Some("Nature Physics"));
    assert_eq!(parts.volume, None);
    assert_eq!(parts.pages, None);
}

#[test]
fn test_parse_reference_strips_volume_pages_year_from_venue() {
    let journal = parse_reference(
        "[1] D. E. Knuth. Literate programming. The Computer Journal, 27(2):97–111, 1984.",
    );
    assert_eq!(journal.title.as_deref(), Some("Literate programming"));
    assert_eq!(journal.venue.as_deref(), Some("The Computer Journal"));
    assert_eq!(journal.volume.as_deref(), Some("27"));
    assert_eq!(journal.pages.as_deref(), Some("97-111"));
    assert_eq!(journal.year.as_deref(), Some("1984"));
    let entry = journal.synthesize_entry();
    assert_eq!(
        entry.fields.get("journal").map(|s| s.as_str()),
        Some("The Computer Journal")
    );
    assert_eq!(entry.fields.get("volume").map(|s| s.as_str()), Some("27"));

    let proc = parse_reference(
        "[2] A. Vaswani, N. Shazeer, and N. Parmar. Attention is all you need. In Advances in Neural Information Processing Systems, pages 5998–6008, 2017.",
    );
    assert_eq!(proc.title.as_deref(), Some("Attention is all you need"));
    assert_eq!(
        proc.venue.as_deref(),
        Some("Advances in Neural Information Processing Systems")
    );
    assert_eq!(proc.pages.as_deref(), Some("5998-6008"));
    assert_eq!(proc.year.as_deref(), Some("2017"));
    let entry = proc.synthesize_entry();
    let booktitle = entry
        .fields
        .get("booktitle")
        .or_else(|| entry.fields.get("journal"))
        .map(|s| s.as_str());
    assert_eq!(
        booktitle,
        Some("Advances in Neural Information Processing Systems")
    );
    assert_eq!(
        entry.fields.get("pages").map(|s| s.as_str()),
        Some("5998-6008")
    );
    assert!(
        !entry
            .fields
            .iter()
            .any(|(k, v)| k != "dider_note" && v.contains("pages 5998")),
        "pages must not remain embedded in the venue: {:?}",
        entry.fields
    );
}

#[test]
fn test_conference_proceedings_misattribution_fix() {
    let raw = "[21] F. P. Preparata and S. J. Hong, Convex hulls of finite sets of points in two and three dimensions, in \"Proc. 18th IEEE FOCS\", 1977.";
    let p = parse_reference(raw);
    assert_eq!(
        p.title,
        Some("Convex hulls of finite sets of points in two and three dimensions".to_string())
    );
    assert_eq!(
        p.authors,
        Some("F. P. Preparata and S. J. Hong".to_string())
    );
    assert!(p.venue.unwrap().contains("Proc. 18th IEEE FOCS"));

    let raw2 = "[27] M. I. Shamos and D. Hoey, Geometric intersection problems, in \"Proc. 17th Annual IEEE Symp. on Foundations of Computer Science\", 1976.";
    let p2 = parse_reference(raw2);
    assert_eq!(
        p2.title,
        Some("Geometric intersection problems".to_string())
    );
    assert_eq!(p2.authors, Some("M. I. Shamos and D. Hoey".to_string()));
    assert!(
        p2.venue
            .unwrap()
            .contains("Foundations of Computer Science")
    );
}

#[test]
fn test_parse_forthcoming_and_in_press_preprints() {
    let raw1 = "11. Pritchard, P.; A sublinear additive sieve for finding prime numbers. Comm. ACM (to appear).";
    let p1 = parse_reference(raw1);
    assert_eq!(p1.label, Some("11".to_string()));
    assert_eq!(p1.authors, Some("Pritchard, P".to_string()));
    assert_eq!(
        p1.title,
        Some("A sublinear additive sieve for finding prime numbers".to_string())
    );
    assert_eq!(p1.venue, Some("Comm. ACM".to_string()));
    assert_eq!(p1.year, None);
    assert!(p1.is_informal);

    let raw2 = "12. Barkley Rosser, J., Schoenfeld, L.; Approximate formulas for some functions of prime numbers. Illinois J. Math., in press.";
    let p2 = parse_reference(raw2);
    assert_eq!(p2.label, Some("12".to_string()));
    assert_eq!(
        p2.authors,
        Some("Barkley Rosser, J., Schoenfeld, L".to_string())
    );
    assert_eq!(
        p2.title,
        Some("Approximate formulas for some functions of prime numbers".to_string())
    );
    assert_eq!(p2.venue, Some("Illinois J. Math".to_string()));
    assert_eq!(p2.year, None);
    assert!(p2.is_informal);

    let raw3 = "Smith, J. (to appear). Quantum Graph Automata. Nature Physics.";
    let p3 = parse_reference(raw3);
    assert_eq!(p3.authors, Some("Smith, J".to_string()));
    assert_eq!(p3.title, Some("Quantum Graph Automata".to_string()));
    assert_eq!(p3.venue, Some("Nature Physics".to_string()));
    assert_eq!(p3.year, None);
    assert!(p3.is_informal);
}

#[test]
fn test_parse_book_title_publisher_city_separation_and_ol_matching() {
    // Ref 6: Hardy & Wright
    let raw6 = "6. G. H. Hardy and E. M. Wright, An Introduction to the Theory of Numbers. Oxford ; Oxford University Press, 1979.";
    let p6 = parse_reference(raw6);
    assert_eq!(p6.authors, Some("G. H. Hardy and E. M. Wright".to_string()));
    assert_eq!(
        p6.title,
        Some("An Introduction to the Theory of Numbers".to_string())
    );
    assert_eq!(
        p6.venue,
        Some("Oxford ; Oxford University Press".to_string())
    );
    assert_eq!(p6.year, Some("1979".to_string()));
    assert!(p6.is_book_like());

    // Ref 4: Cassels
    let raw4 = "4. J. W. S. Cassels, An Introduction to the Geometry of Numbers. Berlin, Heidelberg: Springer-Verlag, 1971.";
    let p4 = parse_reference(raw4);
    assert_eq!(p4.authors, Some("J. W. S. Cassels".to_string()));
    assert_eq!(
        p4.title,
        Some("An Introduction to the Geometry of Numbers".to_string())
    );
    assert_eq!(
        p4.venue,
        Some("Berlin, Heidelberg: Springer-Verlag".to_string())
    );
    assert_eq!(p4.year, Some("1971".to_string()));
    assert!(p4.is_book_like());

    // Ref 13: Yun
    let raw13 =
        "13. D. Y. Y. Yun, The Hensel Lemma in Algebraic Manipulation. Cambridge: MIT, 1974.";
    let p13 = parse_reference(raw13);
    assert_eq!(p13.authors, Some("D. Y. Y. Yun".to_string()));
    assert_eq!(
        p13.title,
        Some("The Hensel Lemma in Algebraic Manipulation".to_string())
    );
    assert_eq!(p13.venue, Some("Cambridge: MIT".to_string()));
    assert_eq!(p13.year, Some("1974".to_string()));
    assert!(p13.is_book_like());

    verify_openlibrary_matching(
        &p6,
        "An Introduction to the Theory of Numbers",
        "Hardy",
        "1979",
    );
    verify_openlibrary_matching(
        &p4,
        "An Introduction to the Geometry of Numbers",
        "Cassels",
        "1971",
    );
    verify_openlibrary_matching(
        &p13,
        "The Hensel Lemma in Algebraic Manipulation",
        "Yun",
        "1974",
    );
}

fn verify_openlibrary_matching(
    parsed: &ParsedReference,
    expected_title: &str,
    expected_author: &str,
    expected_year: &str,
) {
    use crate::matcher::Matcher;
    use crate::resolvers::Candidate;

    let title = parsed.title.as_deref().expect("title present");
    let cand = Candidate {
        source: "openlibrary".to_string(),
        title: Some(expected_title.to_string()),
        authors: vec![expected_author.to_string()],
        year: Some(expected_year.to_string()),
        entry_type: Some("book".to_string()),
        ..Default::default()
    };

    let score = Matcher::score_similarity(cand.title.as_deref().unwrap(), title);
    assert!(
        score >= 0.85,
        "Open Library title matching score {score} for '{}' vs '{}'",
        cand.title.as_deref().unwrap(),
        title
    );

    let lasts = Matcher::extract_lastnames(parsed.authors.as_deref().unwrap());
    assert!(
        lasts
            .iter()
            .any(|l| l.eq_ignore_ascii_case(expected_author)),
        "Author overlap failed for {}",
        expected_author
    );
}

#[test]
fn test_split_comma_chunks_math_leading_dot_city_anchor() {
    let chunks1 = [
        "An Introduction to the Geometry of Numbers. Berlin",
        "Heidelberg: Springer-Verlag",
        "1971",
    ];
    let (title1, venue1) = split_comma_chunks_math(&chunks1);
    assert_eq!(
        title1,
        Some("An Introduction to the Geometry of Numbers".to_string())
    );
    assert_eq!(
        venue1,
        Some("Berlin, Heidelberg: Springer-Verlag, 1971".to_string())
    );

    let chunks2 = [
        "An Introduction to the Geometry of Numbers",
        ". Berlin",
        "Heidelberg: Springer-Verlag",
        "1971",
    ];
    let (title2, venue2) = split_comma_chunks_math(&chunks2);
    assert_eq!(
        title2,
        Some("An Introduction to the Geometry of Numbers".to_string())
    );
    assert_eq!(
        venue2,
        Some("Berlin, Heidelberg: Springer-Verlag, 1971".to_string())
    );
}

#[test]
fn adversarial_years_18xx_suffix_and_informal() {
    let p = parse_reference(
        "Poincaré, H. (1899). On the foundations of geometry. Revue de Métaphysique, 1899.",
    );
    assert_eq!(p.authors.as_deref(), Some("Poincaré, H"));
    assert_eq!(p.year.as_deref(), Some("1899"));
    assert_eq!(p.pages, None);
    assert_eq!(p.venue.as_deref(), Some("Revue de Métaphysique"));

    let p = parse_reference(
        "[26] H. Poincaré. On the foundations of geometry. J. Math. Pures Appl., 1899.",
    );
    assert_eq!(p.year.as_deref(), Some("1899"));
    assert_eq!(p.pages, None);
    assert_eq!(p.venue.as_deref(), Some("J. Math. Pures Appl"));

    let p = parse_reference("[17] J. Smith. Old geometry book. Springer, 1895.");
    assert_eq!(p.year.as_deref(), Some("1895"));
    assert_eq!(p.pages, None);
    assert_eq!(p.synthesize_entry().entry_type, "book");

    // Suffixed natbib years keep the bare year.
    let p = parse_reference("Smith, J. (2019a). Sorting networks revisited. Journal of the ACM.");
    assert_eq!(p.authors.as_deref(), Some("Smith, J"));
    assert_eq!(p.year.as_deref(), Some("2019"));
    assert_eq!(p.title.as_deref(), Some("Sorting networks revisited"));

    let p = parse_reference("[28] J. Smith. Sorting networks. J. ACM, 2019a.");
    assert_eq!(p.year.as_deref(), Some("2019"));
    assert_eq!(p.venue.as_deref(), Some("J. ACM"));

    let p = parse_reference("[27] Smith, J. Future sorting results. J. ACM, 2026.");
    assert_eq!(p.year.as_deref(), Some("2026"));

    // "to appear" must not leak into the venue field.
    let p = parse_reference("[29] J. Smith. Sorting networks. Comm. ACM, to appear.");
    assert!(p.is_informal);
    assert_eq!(p.year, None);
    assert_eq!(p.venue.as_deref(), Some("Comm. ACM"));
}

#[test]
fn adversarial_venues_entry_types_and_pages() {
    // In Proc. ... pages ..., year -> inproceedings/booktitle.
    let p = parse_reference(
        "[18] Smith, J. Fast sorting algorithms. In Proc. 25th SODA, pages 1-10, 2014.",
    );
    let entry = p.synthesize_entry();
    assert_eq!(entry.entry_type, "inproceedings");
    assert_eq!(
        entry.fields.get("booktitle").map(String::as_str),
        Some("Proc. 25th SODA")
    );
    assert_eq!(entry.fields.get("pages").map(String::as_str), Some("1-10"));

    // J. ACM 45(6):891-923, 1998. -> article/journal/volume.
    let p = parse_reference("[19] Smith, J. Fast sorting. J. ACM 45(6):891-923, 1998.");
    let entry = p.synthesize_entry();
    assert_eq!(entry.entry_type, "article");
    assert_eq!(p.volume.as_deref(), Some("45"));
    assert_eq!(p.pages.as_deref(), Some("891-923"));

    // Comma-style volume/pages in a natbib venue are split out, not
    // duplicated into the journal field.
    let p =
        parse_reference("Smith, J. (1998). Sorting networks. Journal of the ACM, 45(6), 891-923.");
    assert_eq!(p.venue.as_deref(), Some("Journal of the ACM"));
    assert_eq!(p.volume.as_deref(), Some("45"));
    assert_eq!(p.pages.as_deref(), Some("891-923"));

    // arXiv-only venue -> misc with eprint, not a fake journal.
    let p = parse_reference(
        "[20] Smith, J. Fast geometric algorithms. arXiv:1512.04349 [cs.CG], 2015.",
    );
    let entry = p.synthesize_entry();
    assert_eq!(p.arxiv_id.as_deref(), Some("1512.04349"));
    assert_eq!(entry.entry_type, "misc");
    assert_eq!(
        entry.fields.get("eprint").map(String::as_str),
        Some("1512.04349")
    );
    assert!(!entry.fields.contains_key("journal"), "{:?}", entry.fields);
    assert!(
        entry
            .fields
            .get("howpublished")
            .is_some_and(|v| v.contains("arXiv")),
        "{:?}",
        entry.fields
    );

    // Books -> publisher.
    let p = parse_reference("[22] Smith, J. Geometric algorithms. Springer, 2008.");
    let entry = p.synthesize_entry();
    assert_eq!(entry.entry_type, "book");
    assert_eq!(
        entry.fields.get("publisher").map(String::as_str),
        Some("Springer")
    );

    // Theses -> phdthesis/school.
    let p = parse_reference("[24] Smith, J. On geometric algorithms. Ph.D. thesis, MIT, 1999.");
    let entry = p.synthesize_entry();
    assert_eq!(entry.entry_type, "phdthesis");
    assert!(
        entry
            .fields
            .get("school")
            .is_some_and(|v| v.contains("MIT")),
        "{:?}",
        entry.fields
    );

    // Explicit single page in the middle of the venue.
    let p = parse_reference("[34] J. Smith. Sorting. Handbook of Algorithms, p. 891, 1998.");
    assert_eq!(p.pages.as_deref(), Some("891"));
    assert_eq!(p.venue.as_deref(), Some("Handbook of Algorithms"));
    assert_eq!(p.year.as_deref(), Some("1998"));

    let p = parse_reference("[15] J. Smith. Sorting. J. ACM, pp. 891.");
    assert_eq!(p.pages.as_deref(), Some("891"));
    assert_eq!(p.venue.as_deref(), Some("J. ACM"));

    // A repeated parenthesized year at the end is not a page number.
    let p = parse_reference("Smith, J. (2020). Sorting. MIT & Stanford, 2020.");
    assert_eq!(p.year.as_deref(), Some("2020"));
    assert_eq!(p.pages, None);
    assert_eq!(p.venue.as_deref(), Some("MIT & Stanford"));
}

#[test]
fn adversarial_pages_dash_variants() {
    for (raw, _) in [
        (
            "[30] J. Smith. Sorting. J. ACM 45:891\u{2013}923, 1998.",
            "en",
        ),
        (
            "[31] J. Smith. Sorting. J. ACM 45:891\u{2014}923, 1998.",
            "em",
        ),
        (
            "[32] J. Smith. Sorting. Proc. SODA, pp. 1--10, 2014.",
            "double-topic",
        ),
        (
            "[33] J. Smith. Sorting. J. ACM 45:891--923, 1998.",
            "double-journal",
        ),
    ] {
        let p = parse_reference(raw);
        assert!(p.pages.is_some(), "{raw} -> {:?}", p.pages);
        assert!(
            !p.pages
                .as_deref()
                .unwrap()
                .contains(['\u{2013}', '\u{2014}']),
            "{raw}"
        );
        assert!(!p.pages.as_deref().unwrap().contains("--"), "{raw}");
    }
    let p = parse_reference("[32] J. Smith. Sorting. Proc. SODA, pp. 1--10, 2014.");
    assert_eq!(p.pages.as_deref(), Some("1-10"));
    let p = parse_reference("[33] J. Smith. Sorting. J. ACM 45:891--923, 1998.");
    assert_eq!(p.pages.as_deref(), Some("891-923"));
    assert_eq!(p.venue.as_deref(), Some("J. ACM"));
}
