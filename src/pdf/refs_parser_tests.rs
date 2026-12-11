#[allow(unused_imports)]
use super::*;

#[test]
fn test_parse_reference_bracketed_doi_arxiv() {
    let raw = "[1] Vaswani, A., Shazeer, N., Parmar, N. (2017). Attention is all you need. NeurIPS, 30. https://doi.org/10.48550/arXiv.1706.03762";
    let parsed = parse_reference(raw);
    assert_eq!(parsed.label, Some("1".to_string()));
    assert_eq!(parsed.year, Some("2017".to_string()));
    assert_eq!(parsed.doi, Some("10.48550/arXiv.1706.03762".to_string()));
    assert_eq!(parsed.arxiv_id, Some("1706.03762".to_string()));
    assert_eq!(parsed.title, Some("Attention is all you need".to_string()));
    assert_eq!(
        parsed.authors,
        Some("Vaswani, A., Shazeer, N., Parmar, N".to_string())
    );
}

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
fn test_parse_reference_quoted_title() {
    let raw = r#"[7] "Efficient Gradient Inversion in Federated Learning", Smith & Chen, 2023."#;
    let parsed = parse_reference(raw);
    assert_eq!(parsed.label, Some("7".to_string()));
    assert_eq!(
        parsed.title,
        Some("Efficient Gradient Inversion in Federated Learning".to_string())
    );
    assert_eq!(parsed.year, Some("2023".to_string()));
}

#[test]
fn test_parse_informal_paper() {
    let raw =
        "Knuth, D. E. (2024). Concrete Mathematics Revisited. Personal Communication, to appear.";
    let parsed = parse_reference(raw);
    assert!(parsed.is_informal);
    assert_eq!(parsed.year, Some("2024".to_string()));
}

#[test]
fn test_synthesize_entry_fallback() {
    let raw =
        "[1] Smith, J. (2022). Quantum Graph Automata. Nature Physics. 10.1038/s41567-022-001.";
    let parsed = parse_reference(raw);
    let entry = parsed.synthesize_entry();
    assert_eq!(entry.key, "UNVERIFIED-Smith2022");
    assert_eq!(entry.entry_type, "article");
    assert_eq!(entry.fields.get("title").unwrap(), "Quantum Graph Automata");
    assert!(!entry.fields.contains_key("keywords"));
    assert!(!entry.fields.contains_key("note"));
    assert_eq!(
        entry.fields.get("dider_note").unwrap(),
        &format!("Unverified reference: \"{}\"", raw)
    );
}

#[test]
fn test_parse_math_ieee_journal() {
    let raw = "2. K. Bowyer and C. Dyer, Aspect graphs: An introduction and survey of recent results, Internat. J. Imaoing Systems Technol. 2 (1990), 315-328.";
    let parsed = parse_reference(raw);
    assert_eq!(parsed.label, Some("2".to_string()));
    assert_eq!(parsed.authors, Some("K. Bowyer and C. Dyer".to_string()));
    assert_eq!(
        parsed.title,
        Some("Aspect graphs: An introduction and survey of recent results".to_string())
    );
    assert_eq!(
        parsed.venue,
        Some("Internat. J. Imaging Systems Technol".to_string())
    );
    assert_eq!(parsed.volume, Some("2".to_string()));
    assert_eq!(parsed.year, Some("1990".to_string()));
    assert_eq!(parsed.pages, Some("315-328".to_string()));
}

#[test]
fn test_parse_math_ieee_conference_with_ocr_repair() {
    let raw = "7. D. Halperin and M. Sharir, New bounds for lower envelopes in three dimensions with applications to visibility in terrains, Proc. 9th A C M Syrup. on Computational Geometry, 1993, pp. 11-18.";
    let parsed = parse_reference(raw);
    assert_eq!(parsed.label, Some("7".to_string()));
    assert_eq!(
        parsed.authors,
        Some("D. Halperin and M. Sharir".to_string())
    );
    assert_eq!(
            parsed.title,
            Some("New bounds for lower envelopes in three dimensions with applications to visibility in terrains".to_string())
        );
    assert_eq!(
        parsed.venue,
        Some("Proc. 9th A C M Symp. on Computational Geometry".to_string())
    );
    assert_eq!(parsed.year, Some("1993".to_string()));
    assert_eq!(parsed.pages, Some("11-18".to_string()));
}

#[test]
fn test_parse_ocr_label_and_title() {
    let raw = "I 1. M. Sharir, Almost tight upper bounds for lower envelopes in higher dimensions, Proc. 34th IEEE Syrup. on Foundations o f Computer Science, 1993, pp. 498-507.";
    let parsed = parse_reference(raw);
    assert_eq!(parsed.label, Some("11".to_string()));
    assert_eq!(parsed.authors, Some("M. Sharir".to_string()));
    assert_eq!(
        parsed.title,
        Some("Almost tight upper bounds for lower envelopes in higher dimensions".to_string())
    );
    assert_eq!(
        parsed.venue,
        Some("Proc. 34th IEEE Symp. on Foundations of Computer Science".to_string())
    );
    assert_eq!(parsed.year, Some("1993".to_string()));
    assert_eq!(parsed.pages, Some("498-507".to_string()));
}

#[test]
fn test_parse_single_author_math_style() {
    let raw = "12. J. Snoeyink, The number of views of axis-parallel objects, Aloorithms Rev. 2 (1991), 27-32.";
    let parsed = parse_reference(raw);
    assert_eq!(parsed.label, Some("12".to_string()));
    assert_eq!(parsed.authors, Some("J. Snoeyink".to_string()));
    assert_eq!(
        parsed.title,
        Some("The number of views of axis-parallel objects".to_string())
    );
    assert_eq!(parsed.venue, Some("Algorithms Rev".to_string()));
    assert_eq!(parsed.volume, Some("2".to_string()));
    assert_eq!(parsed.year, Some("1991".to_string()));
    assert_eq!(parsed.pages, Some("27-32".to_string()));
}

#[test]
fn test_disambiguate_key_collision() {
    let mut set = HashSet::new();
    let k1 = disambiguate_key("Vaswani2017", &mut set);
    let k2 = disambiguate_key("Vaswani2017", &mut set);
    let k3 = disambiguate_key("Vaswani2017", &mut set);
    assert_eq!(k1, "Vaswani2017");
    assert_eq!(k2, "Vaswani2017a");
    assert_eq!(k3, "Vaswani2017b");
}

#[test]
fn test_parse_comma_delimited_books() {
    let raw1 = "1. T. Bonnesen and W. Fenchel, Theorieder konvexenKdrper, New York, Chelsea, 1948, 164 pp.";
    let p1 = parse_reference(raw1);
    assert_eq!(p1.authors, Some("T. Bonnesen and W. Fenchel".to_string()));
    assert_eq!(p1.title, Some("Theorie der konvexen Körper".to_string()));
    assert_eq!(p1.year, Some("1948".to_string()));
    assert_eq!(p1.pages, Some("164".to_string()));

    let raw2 = "2. H. G. Eggleston, Convexity, Cambridge, CambridgeUniversity Press, 1958, Cambridge Tracts in Mathematics and Mathematical Physics, no. 47.";
    let p2 = parse_reference(raw2);
    assert_eq!(p2.authors, Some("H. G. Eggleston".to_string()));
    assert_eq!(p2.title, Some("Convexity".to_string()));
    assert_eq!(p2.year, Some("1958".to_string()));

    let raw3 = "3. G. H. Hardy and E. M. Wright, An introductionto thetheoryof numbers, 3d ed., Oxford, Oxford University Press, 1954, 419 pp.";
    let p3 = parse_reference(raw3);
    assert_eq!(p3.authors, Some("G. H. Hardy and E. M. Wright".to_string()));
    assert_eq!(
        p3.title,
        Some("An introduction to the theory of numbers".to_string())
    );
    assert_eq!(p3.year, Some("1954".to_string()));
    assert_eq!(p3.pages, Some("419".to_string()));
}

#[test]
fn test_parse_multi_initial_authors_without_spaces() {
    let raw =
        "[1] G.B. Dantzig, Linear programming and extensions (Princeton University Press, 1963).";
    let p = parse_reference(raw);
    assert_eq!(p.authors, Some("G.B. Dantzig".to_string()));
    assert_eq!(
        p.title,
        Some("Linear programming and extensions".to_string())
    );
    assert_eq!(p.year, Some("1963".to_string()));

    let raw2 = "[4] V.L. Klee and G.J. Minty, How good is the simplex algorithm, in: Inequalities-111 (1972) 159-176.";
    let p2 = parse_reference(raw2);
    assert_eq!(p2.authors, Some("V.L. Klee and G.J. Minty".to_string()));
    assert_eq!(
        p2.title,
        Some("How good is the simplex algorithm".to_string())
    );

    let raw3 = "[2] G.H. Hardy, E.M. Wright, An introductionto the theory ofnumbers, 4th edition (Oxford Press, 1960).";
    let p3 = parse_reference(raw3);
    assert_eq!(p3.authors, Some("G.H. Hardy, E.M. Wright".to_string()));
    assert_eq!(p3.year, Some("1960".to_string()));

    let raw4 = "[ 31 R.G. Jeroslaw, The simplex algorithm with the pivot rule of maximizing criterion improvement, Discrete Math., 4 (1973) 367-378.";
    let p4 = parse_reference(raw4);
    assert_eq!(p4.label, Some("3".to_string()));
    assert_eq!(p4.authors, Some("R.G. Jeroslaw".to_string()));
    assert_eq!(p4.volume, Some("4".to_string()));
    assert_eq!(p4.pages, Some("367-378".to_string()));
    assert_eq!(p4.year, Some("1973".to_string()));
}

#[test]
fn test_parse_dotless_numbered_allcaps_authors() {
    let raw = "1 BENTLEY, J L, AND SHAMOS, M I Divide and conquer for linear expected time lnform ProcessingLetters 7, 2 (February 1978), 87-91";
    let p = parse_reference(raw);
    assert_eq!(p.label, Some("1".to_string()));
    assert_eq!(p.authors, Some("BENTLEY, J L, AND SHAMOS, M I".to_string()));
    assert_eq!(p.year, Some("1978".to_string()));
    assert_eq!(p.pages, Some("87-91".to_string()));
}

#[test]
fn test_strip_leading_label_ocr_corruptions() {
    let (lbl1, rest1) = strip_leading_label("IO. J. Smith, Title, 1980");
    assert_eq!(lbl1, Some("10".to_string()));
    assert_eq!(rest1, "J. Smith, Title, 1980");

    let (lbl2, rest2) = strip_leading_label("1I. J. Smith, Title, 1980");
    assert_eq!(lbl2, Some("11".to_string()));
    assert_eq!(rest2, "J. Smith, Title, 1980");

    let (lbl3, rest3) = strip_leading_label("23. .I. A. Author, Title, 1980");
    assert_eq!(lbl3, Some("23".to_string()));
    assert_eq!(rest3, "I. A. Author, Title, 1980");

    let (lbl4, rest4) = strip_leading_label("{18] G.S. Lueker, Range restriction, 1979");
    assert_eq!(lbl4, Some("18".to_string()));
    assert_eq!(rest4, "G.S. Lueker, Range restriction, 1979");

    let (lbl5, rest5) = strip_leading_label("(31] A.C-C. Yao, Lower bound, 1979");
    assert_eq!(lbl5, Some("31".to_string()));
    assert_eq!(rest5, "A.C-C. Yao, Lower bound, 1979");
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
fn test_parse_all_caps_and_conjunction_and_comma_label() {
    let raw = "21. F. P. PREPARATA AND S. J. HONG, Convex hulls of finite sets of points in two and three dimensions, Commun. ACM 20 (1977), 87-93.";
    let p = parse_reference(raw);
    assert_eq!(p.label, Some("21".to_string()));
    assert_eq!(
        p.authors,
        Some("F. P. PREPARATA AND S. J. HONG".to_string())
    );
    assert_eq!(
        p.title,
        Some("Convex hulls of finite sets of points in two and three dimensions".to_string())
    );
    assert_eq!(p.venue, Some("Commun. ACM".to_string()));
    assert_eq!(p.year, Some("1977".to_string()));
    assert_eq!(p.volume, Some("20".to_string()));
    assert_eq!(p.pages, Some("87-93".to_string()));

    let raw_comma = "3, J. L. BENTLEY, Decomposable searching problems, Inform. Process. Lett. 8 (1979), 244-251.";
    let p_comma = parse_reference(raw_comma);
    assert_eq!(p_comma.label, Some("3".to_string()));
    assert_eq!(p_comma.authors, Some("J. L. BENTLEY".to_string()));
    assert_eq!(
        p_comma.title,
        Some("Decomposable searching problems".to_string())
    );
}

#[test]
fn test_parse_author_colon_separator() {
    let raw = "10. Mignotte, M.: An inequality about factors of polynomials. Math. Comp. 28, 1153-1157 (1974)";
    let p = parse_reference(raw);
    assert_eq!(p.label, Some("10".to_string()));
    assert_eq!(p.authors, Some("Mignotte, M".to_string()));
    assert_eq!(
        p.title,
        Some("An inequality about factors of polynomials".to_string())
    );
    assert_eq!(p.venue, Some("Math. Comp".to_string()));
    assert_eq!(p.volume, Some("28".to_string()));
    assert_eq!(p.pages, Some("1153-1157".to_string()));
    assert_eq!(p.year, Some("1974".to_string()));
}

#[test]
fn test_parse_author_semicolon_separator() {
    let raw1 = "11. Pritchard, P.; A sublinear additive sieve for finding prime numbers. Comm. ACM 24, 18-23 (1981)";
    let p1 = parse_reference(raw1);
    assert_eq!(p1.label, Some("11".to_string()));
    assert_eq!(p1.authors, Some("Pritchard, P".to_string()));
    assert_eq!(
        p1.title,
        Some("A sublinear additive sieve for finding prime numbers".to_string())
    );
    assert_eq!(p1.venue, Some("Comm. ACM".to_string()));
    assert_eq!(p1.volume, Some("24".to_string()));
    assert_eq!(p1.pages, Some("18-23".to_string()));
    assert_eq!(p1.year, Some("1981".to_string()));

    let raw2 = "12. Barkley Rosser, J., Schoenfeld, L.; Approximate formulas for some functions of prime numbers. Illinois J. Math. 6, 64-94 (1962)";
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
    assert_eq!(p2.volume, Some("6".to_string()));
    assert_eq!(p2.pages, Some("64-94".to_string()));
    assert_eq!(p2.year, Some("1962".to_string()));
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
fn test_is_suspicious_reference_titles() {
    let p_no_title = ParsedReference {
        raw: "Ref raw".to_string(),
        title: None,
        authors: Some("Knuth, D.".to_string()),
        year: Some("1980".to_string()),
        venue: Some("J. ACM".to_string()),
        ..Default::default()
    };
    assert!(is_suspicious_reference(&p_no_title));

    for short in &["Math", "Pritchard", "Schoenfeld"] {
        let p_short = ParsedReference {
            raw: "Ref raw".to_string(),
            title: Some(short.to_string()),
            authors: Some("Knuth, D.".to_string()),
            year: Some("1980".to_string()),
            venue: Some("J. ACM".to_string()),
            ..Default::default()
        };
        assert!(is_suspicious_reference(&p_short));
    }

    let p_single_word = ParsedReference {
        raw: "Ref raw".to_string(),
        title: Some("Polynomials123".to_string()),
        authors: Some("Knuth, D.".to_string()),
        year: Some("1980".to_string()),
        venue: Some("J. ACM".to_string()),
        ..Default::default()
    };
    assert!(is_suspicious_reference(&p_single_word));

    let p_bracket_title = ParsedReference {
        raw: "Ref raw".to_string(),
        title: Some("[Factoring polynomials with rational coefficients]".to_string()),
        authors: Some("Lenstra, A.".to_string()),
        year: Some("1982".to_string()),
        venue: Some("Math. Ann.".to_string()),
        ..Default::default()
    };
    assert!(is_suspicious_reference(&p_bracket_title));
}

#[test]
fn test_is_suspicious_reference_authors_and_venues() {
    let p_semi_author = ParsedReference {
        raw: "Ref raw".to_string(),
        title: Some("Factoring polynomials with rational coefficients".to_string()),
        authors: Some("Pritchard, P.; A sieve".to_string()),
        year: Some("1982".to_string()),
        venue: Some("Math. Ann.".to_string()),
        ..Default::default()
    };
    assert!(is_suspicious_reference(&p_semi_author));

    let p_sentence_author = ParsedReference {
            raw: "Ref raw".to_string(),
            title: Some("Factoring polynomials with rational coefficients".to_string()),
            authors: Some("Smith, J., who was with the department of computer science at the university of california in berkeley".to_string()),
            year: Some("1982".to_string()),
            venue: Some("Math. Ann.".to_string()),
            ..Default::default()
        };
    assert!(is_suspicious_reference(&p_sentence_author));

    let p_semi_venue = ParsedReference {
        raw: "Ref raw".to_string(),
        title: Some("Factoring polynomials with rational coefficients".to_string()),
        authors: Some("Lenstra, A.".to_string()),
        year: Some("1982".to_string()),
        venue: Some("P.; Math. Comp.".to_string()),
        ..Default::default()
    };
    assert!(is_suspicious_reference(&p_semi_venue));

    let p_clean = ParsedReference {
        raw: "Ref raw".to_string(),
        title: Some("Factoring Polynomials with Rational Coefficients".to_string()),
        authors: Some("A. K. Lenstra, H. W. Lenstra, Jr., and L. Lovasz".to_string()),
        year: Some("1982".to_string()),
        venue: Some("Math. Ann.".to_string()),
        ..Default::default()
    };
    assert!(!is_suspicious_reference(&p_clean));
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
fn test_parse_and_yao_conjunction_and_tapjan_ocr_repair() {
    let raw = "R. E. TAP.JAN AND A. C. YAO, Storing a sparse table with O(1) worst case access time, J. ACM 31 (1984), 538-544.";
    let p = parse_reference(raw);
    assert_eq!(p.authors, Some("R. E. TARJAN AND A. C. YAO".to_string()));
    assert!(
        p.title
            .as_deref()
            .unwrap()
            .starts_with("Storing a sparse table")
    );
    assert_eq!(p.year, Some("1984".to_string()));

    let raw_all_caps = "TARJAN AND YAO, Storing a sparse table, 1984.";
    let p2 = parse_reference(raw_all_caps);
    assert_eq!(p2.authors, Some("TARJAN AND YAO".to_string()));
    assert_eq!(p2.title, Some("Storing a sparse table".to_string()));
}

#[test]
fn test_parse_guarded_semicolon_multivolume_reprint_translation() {
    let raw1 = "Cantor, G. Gesammelte Abhandlungen; reprinted by Springer, 1932.";
    let p1 = parse_reference(raw1);
    assert_eq!(p1.authors, Some("Cantor, G.".to_string()));
    assert!(
        p1.title
            .as_deref()
            .unwrap()
            .contains("Gesammelte Abhandlungen")
    );

    let raw2 = "Alexandroff, P. Topologie, vol. 1; translated H. Popova, 1935.";
    let p2 = parse_reference(raw2);
    assert_eq!(p2.authors, Some("Alexandroff, P.".to_string()));
    assert!(p2.title.as_deref().unwrap().contains("Topologie"));

    let raw3 = "Borel, E. Lecons sur les fonctions, vol. I, 1902; vol. II, 1910.";
    let p3 = parse_reference(raw3);
    assert_eq!(p3.authors, Some("Borel, E.".to_string()));
    assert!(
        p3.title
            .as_deref()
            .unwrap()
            .contains("Lecons sur les fonctions")
    );
}

#[test]
fn test_parse_0041_references() {
    let refs = [
        "1   M      Astrahan, et aI ,    System     R* Relational    Approach     to Database Management,     AC.@ Runsactzons      MZ Database &stems       1, 2 (June 1976) 97-137",
        "2   R      Bayer    and      E    McCrelght, Orgamzation      and Mamtenance        of Large Ordered Indices, Proc         1970 ACM-SIGFTDET    WOrkshop          on   Data lkscrzphon   and Access,           Houston, Texas, Nov. 1970, 107-141",
        "3    J L Bentley, MuItldnnenslonaI  Bmary Search Trees Used for Assoclatlve Searckung,   Communications   of the ACM 18,9 (September 1975) 509517",
        "4    J L Bentley, D F. Stanat and E H WiIhams, Jr, The complexity of fixed- radius near neighbor searchmg, hzf Proc L&t 6, 6 (December 1977) 209 212",
        "5    J L Bentley and J H Flredman, Data Structures      for   Range Searchmg, ComputZng Surveys       11, 4 (December 1979) 397-409",
        "6    D Comer, The Ublqutous               B-tree, Computmg Surveys 11, 2 (1979) 121- 138",
        "7    R A Fmkel and J L Bentley, Quad Trees - A Data Structure for RetnevaI on Co oslte Keys, Acta Informutica “p ) 1-9 4, (1974",
        "8    A Guttman and M Stonebraker, Usmg a Relational      Database Management System for Computer &ded Design Data, IEEE LMubase IZkgineerkng 5, 2 (June 1982)",
        "9    G Held, M Stonebraker and E Wong, INGRES - A RelatIonal            Data Base System Proc MIPS           1975 NCC 44, (1975) 409-416",
        "10   K Huulchs and J Nlevergelt, The Gnd File A Data Structure          Designed to Support Proxmnty Queues on Spatial CbIects,     Nr      54,    Inst1tut      fur Informat&, Eldgenosslsche Techmsche Hochschule, Zumh, July 1983",
        "11. M G. H Katevenls, R. W Sherburne, D A Patterson and C H SCqum, The RISC II &cro-Archtecture,         Proc I.&S!! 83 Conference , Trondhem,            Norway, August 1983",
        "12 J K Ousterhout, Corner Stltchmg A Data Structurmg        Techmque for VLSI Layout      Tools,    Computer       Science Report      Computer       Science     Dept 82/114,      Uruverslty     of Califorma, Berkeley, 1982",
        "13. J T Robmson, The K-D-B Tree A Search        Structure       for      Large Multldimenslonal        Dynarmc     Indexes, 4CM-SIGMOD Conference         Proc , April 1981, lo-18",
        "14 M Stonebraker, B Rubenstem and A Guttman, Apphcatlon of Abstract Data Types and Abstract Indices to CAD Data       Bases,     Memorandum          No UCE /ERL M83/3, Electromcs Research Laboratory,     Umverslty of Q&forma, Berkrley, January 1983",
        "15 K C Wong and M Edelbepg, Interval tierarches     and Thew Apphcatlon to Predicate Flies, ACM IP)unsuctzom on lhtubuss     S&terns     2, 3 (September 1977), 223-232",
        "16. G. Yuval, Fmdmg Near Neighbors m k-dmmmcmal Space, Inf Proc L.&t 3, 4 (March 1975), 113-114",
    ];
    for (i, r) in refs.iter().enumerate() {
        let p = parse_reference(r);
        println!(
            "[{}] auth={:?} | title={:?} | yr={:?} | venue={:?}",
            i + 1,
            p.authors,
            p.title,
            p.year,
            p.venue
        );
    }
}

#[test]
fn test_parse_0046_references() {
    let r6 = "6. JOHNSON, D. S. The NP-completeness column: An ongoing guide. J. Algorithms 3,2 (June 1982), 182-195.";
    let p6 = parse_reference(r6);
    assert_eq!(p6.authors.as_deref(), Some("JOHNSON, D. S."));
    assert!(
        p6.title
            .as_deref()
            .unwrap()
            .contains("NP-completeness column: An ongoing guide")
    );
    assert_eq!(p6.year.as_deref(), Some("1982"));

    let r7 = "7. TANIMOTO, S. L., . AND FOWLER, R. J. Covering image subsets with patches. In Proceedings of the 5th International Conference on Pattern Recognition, 1980, pp. 835-839.";
    let p7 = parse_reference(r7);
    assert!(
        p7.authors.as_deref().unwrap().contains("TANIMOTO")
            && p7.authors.as_deref().unwrap().contains("FOWLER")
    );
    assert_eq!(
        p7.title.as_deref(),
        Some("Covering image subsets with patches")
    );
    assert_eq!(p7.year.as_deref(), Some("1980"));
}

#[test]
fn test_parse_0042_references() {
    let r1 = "1. Basterfield, J. G. and Kelly, L. M. : ~A Characterization of Sets of n Points which Determine n Hyperplanes'. Proc. Cambridge Phil. Soc. 64 (1968), 585-588.";
    let (_label, text) = strip_leading_label(r1);
    let (pages, text_no_pages) = extract_terminal_pages(&text);
    println!(
        "is_valid_author_prefix: {}",
        is_valid_author_prefix("Basterfield, J. G. and Kelly, L. M.")
    );
    println!(
        "split_authors_by_delimiter: {:?}",
        split_authors_by_delimiter(&text_no_pages)
    );
    println!(
        "split_authors_from_rest: {:?}",
        split_authors_from_rest(&text_no_pages)
    );
    println!(
        "math_res: {:?}",
        try_parse_math_citation(&text_no_pages, pages.is_some())
    );
    println!(
        "extract_author_title_venue: {:?}",
        extract_author_title_venue(&text, Some("1968"))
    );
    let p1 = parse_reference(r1);
    println!("p1 parsed: {:?}", p1);
    assert!(
        p1.authors.as_deref().unwrap().contains("Basterfield")
            && p1.authors.as_deref().unwrap().contains("Kelly")
    );
    assert!(
        p1.title
            .as_deref()
            .unwrap()
            .contains("Characterization of Sets of n Points")
    );
    assert_eq!(p1.year.as_deref(), Some("1968"));

    let r2 = "2. de Bruijn, N. G. and Erdős, P.: \"On a Combinatorial Problem'. Neder. Akad. Wetensch. Proc. 51 (1948), 1277-1279";
    let p2 = parse_reference(r2);
    assert!(
        p2.authors.as_deref().unwrap().contains("de Bruijn")
            && p2.authors.as_deref().unwrap().contains("Erdős")
    );
    assert_eq!(p2.title.as_deref(), Some("On a Combinatorial Problem"));
    assert_eq!(p2.year.as_deref(), Some("1948"));

    let r3 = "3. Coxeter, H. S. M. : Introduction to Geometry. Wiley, New York, 1969.";
    let p3 = parse_reference(r3);
    assert!(p3.authors.as_deref().unwrap().contains("Coxeter"));
    assert_eq!(p3.title.as_deref(), Some("Introduction to Geometry"));
    assert_eq!(p3.year.as_deref(), Some("1969"));

    let r7 = "7. Grünbaum, B.: 'Arrangements and Spreads'. CBMS Regional Conf. Ser. in Math., No. 10. Amer. Math. Soc., Providence, 1972.";
    let p7 = parse_reference(r7);
    assert!(p7.authors.as_deref().unwrap().contains("Grünbaum"));
    assert_eq!(p7.title.as_deref(), Some("Arrangements and Spreads"));
    assert_eq!(p7.year.as_deref(), Some("1972"));

    let r9 = "9. Jamison, R. E. : \"Structure of Slope-Critical Configurations' Geometriae Dedicata (to appear).";
    let p9 = parse_reference(r9);
    assert!(p9.authors.as_deref().unwrap().contains("Jamison"));
    assert_eq!(
        p9.title.as_deref(),
        Some("Structure of Slope-Critical Configurations")
    );
}

#[test]
fn test_parse_0049_references() {
    let r3 = "3. K. R. Sloan, Jr., Analysis of \"Dot Product Space\" Shape Descriptions, IEEE Trans. on Pattern Analysis and Machine Intelligence, PAMI-4(1 ):87-90 (January 1982).";
    let p3 = parse_reference(r3);
    println!("p3 parsed: {:?}", p3);

    let r4 = "4. G. T. Toussaint, Solving Geometric Problems with the \"Rotating Calipers,\" ['roe. of IEEE MELECON 83, Athens, Greece (May 1983).";
    let p4 = parse_reference(r4);
    println!("p4 parsed: {:?}", p4);

    let r8 = "8. F. P. Preparata and S. J. Hong, Convex Hulls of Finite Sets of Points in Two and Three Dimensions, Commun. of the ACM, 20:87-93 (October t977).";
    let p8 = parse_reference(r8);
    println!("p8 parsed: {:?}", p8);
}

#[test]
fn test_parse_0047_references() {
    let r13 = "13. M. I. Shamos, Computational geometry, Doctoral Dissertation,‘Yale Univ., 1978.";
    let p13 = parse_reference(r13);
    assert_eq!(p13.authors.as_deref(), Some("M. I. Shamos"));
    assert_eq!(p13.title.as_deref(), Some("Computational geometry"));
    assert_eq!(p13.year.as_deref(), Some("1978"));
    let entry13 = p13.synthesize_entry();
    assert_eq!(entry13.entry_type, "phdthesis");

    let r14 = "14. S. H. Unger, Pattern detection and recognition, Proc. IRE 47: 1737-1752 (1959).";
    let p14 = parse_reference(r14);
    assert_eq!(p14.authors.as_deref(), Some("S. H. Unger"));
    assert_eq!(
        p14.title.as_deref(),
        Some("Pattern detection and recognition")
    );
    assert_eq!(p14.year.as_deref(), Some("1959"));
}

#[test]
fn test_parse_0045_references() {
    let r4 = "[4] E.L. Lawler, Combinatorial Optimization: Networks and Matroids (Holt, Rinehart & Winston, New York, 1976).";
    let p4 = parse_reference(r4);
    println!("p4 parsed: {:?}", p4);
    assert_eq!(p4.authors.as_deref(), Some("E.L. Lawler"));
    assert_eq!(
        p4.title.as_deref(),
        Some("Combinatorial Optimization: Networks and Matroids")
    );

    let r6 = "[6] C.H. Papadimitriou and Steiglitz, Combinatorial Optimization: Algorithms and Complexity (Prentice-Hall, Englewood Cliffs, N J, 1982).";
    let p6 = parse_reference(r6);
    println!("p6 parsed: {:?}", p6);
    assert_eq!(
        p6.authors.as_deref(),
        Some("C.H. Papadimitriou and Steiglitz")
    );
    assert_eq!(
        p6.title.as_deref(),
        Some("Combinatorial Optimization: Algorithms and Complexity")
    );
}

#[test]
fn test_parse_0043_ref6() {
    let r6 = "[6] A. Gyarfas and J. Lehel, A Helly-type problem in trees, Colloq. Math. Sot. Janos Bolyai 4 (1970) 571-584.";
    let p6 = parse_reference(r6);
    assert_eq!(p6.authors.as_deref(), Some("A. Gyárfás and J. Lehel"));
    assert_eq!(p6.title.as_deref(), Some("A Helly-type problem in trees"));
}

#[test]
fn test_parse_0044_references() {
    let r7 = "[7] L. Guibas, L. Ramshaw, and J. Stolfi, ‘A Kinetic namework for Computational Geometry#, Proc. of the 24th Annud IEEE Symposiumon Foundation of ComputerScience, 1583";
    let p7 = parse_reference(r7);
    assert_eq!(p7.year.as_deref(), Some("1983"));
    assert_eq!(
        p7.title.as_deref(),
        Some("A Kinetic Framework for Computational Geometry")
    );

    let r20 = "[20] W.T. ‘htte, l A Cenrw of Planar ‘IXangulationa’, Canadian Journd of Math., vol. 14, pp. 21-38, IQ62";
    let p20 = parse_reference(r20);
    assert_eq!(p20.year.as_deref(), Some("1962"));
    assert_eq!(p20.authors.as_deref(), Some("W.T. Tutte"));
    assert_eq!(
        p20.title.as_deref(),
        Some("A Census of Planar Triangulations")
    );
}

#[test]
fn test_parse_0003_references() {
    let r1 = "[1] J. Ziv and A. Lempel. A universal algorithm for sequential data compression. IEEE Transactions on Information Theory. Vol. IT-23, No. 3, May 1977, pp. 337–343.";
    let p1 = parse_reference(r1);
    assert_eq!(p1.authors.as_deref(), Some("J. Ziv and A. Lempel"));
    assert_eq!(
        p1.title.as_deref(),
        Some("A universal algorithm for sequential data compression")
    );
    assert_eq!(p1.year.as_deref(), Some("1977"));
    assert_eq!(p1.pages.as_deref(), Some("337-343"));

    let r3 = "[3] T. Bell, I. H. Witten, and J.G. Cleary. Modeling for text compression. ACM Computing Surveys, Vol. 21, No. 4, December 1989, pp. 557–589.";
    let p3 = parse_reference(r3);
    assert_eq!(
        p3.authors.as_deref(),
        Some("T. Bell, I. H. Witten, and J.G. Cleary")
    );
    assert_eq!(p3.title.as_deref(), Some("Modeling for text compression"));
    assert_eq!(p3.year.as_deref(), Some("1989"));

    let r4 = "[4] J.L. Bentley, D.D. Sleator, R.E. Tarjan, and V.K. Wei. A locally adaptive data compression algorithm. Communications of the ACM, Vol. 29, No. 4, April 1986, pp. 320–330.";
    let p4 = parse_reference(r4);
    assert_eq!(
        p4.authors.as_deref(),
        Some("J.L. Bentley, D.D. Sleator, R.E. Tarjan, and V.K. Wei")
    );
    assert_eq!(
        p4.title.as_deref(),
        Some("A locally adaptive data compression algorithm")
    );

    let r8 = "[8] L. Glassman, D. Grinberg, C. Hibbard, J. Meehan, L. Guarino Reid, and M-C. van Leunen. Hector: Connecting Words with Definitions. Proceedings of the 8th Annual Conference...";
    let p8 = parse_reference(r8);
    assert!(p8.authors.as_deref().unwrap().contains("van Leunen"));
    assert_eq!(
        p8.title.as_deref(),
        Some("Hector: Connecting Words with Definitions")
    );
}

#[test]
fn adversarial_authors_period_comma_and_dotless_styles() {
    // Initials-first, period separators.
    let p = parse_reference(
        "[1] A. B. Lastname. On the complexity of sorting networks. J. ACM 45(6):891-923, 1998.",
    );
    assert_eq!(p.authors.as_deref(), Some("A. B. Lastname"));
    assert_eq!(
        p.title.as_deref(),
        Some("On the complexity of sorting networks")
    );

    // Surname, initials.
    let p =
        parse_reference("[2] Lastname, A. B. On the complexity of sorting networks. J. ACM, 1998.");
    assert_eq!(p.authors.as_deref(), Some("Lastname, A. B."));
    assert_eq!(
        p.title.as_deref(),
        Some("On the complexity of sorting networks")
    );

    // Surname + dotless initials (with and without the final dot).
    let p = parse_reference("[3] Smith J. Sorting networks. J. ACM, 1998.");
    assert_eq!(p.authors.as_deref(), Some("Smith J."));
    assert_eq!(p.title.as_deref(), Some("Sorting networks"));
    assert_eq!(p.venue.as_deref(), Some("J. ACM"));

    let p = parse_reference("[3] Smith JK. Sorting networks. J. ACM, 1998.");
    assert_eq!(p.authors.as_deref(), Some("Smith JK."));
    assert_eq!(p.title.as_deref(), Some("Sorting networks"));

    let p = parse_reference("[3] Smith J Sorting networks here. J. ACM, 1998.");
    assert_eq!(p.authors.as_deref(), Some("Smith J"));
    assert_eq!(p.title.as_deref(), Some("Sorting networks here"));

    // Comma + dotless initials were already handled; keep them pinned.
    let p = parse_reference("[4] Smith, JK. Sorting networks. J. ACM, 1998.");
    assert_eq!(p.authors.as_deref(), Some("Smith, JK."));
    assert_eq!(p.title.as_deref(), Some("Sorting networks"));
}

#[test]
fn adversarial_authors_particles_and_hyphenated_surnames() {
    let p = parse_reference(
        "[4] van der Berg, J. Title about computational geometry. Discrete Comput. Geom., 2001.",
    );
    assert_eq!(p.authors.as_deref(), Some("van der Berg, J."));
    assert_eq!(
        p.title.as_deref(),
        Some("Title about computational geometry")
    );
    assert_eq!(p.venue.as_deref(), Some("Discrete Comput. Geom"));

    let p = parse_reference(
        "[5] J. van der Berg. Title about computational geometry. Discrete Comput. Geom., 2001.",
    );
    assert_eq!(p.authors.as_deref(), Some("J. van der Berg"));
    assert_eq!(
        p.title.as_deref(),
        Some("Title about computational geometry")
    );

    let p = parse_reference(
        "[6] Har-Peled, S. Geometric approximation algorithms. Mathematical Surveys, 2011.",
    );
    assert_eq!(p.authors.as_deref(), Some("Har-Peled, S."));
    assert_eq!(
        p.title.as_deref(),
        Some("Geometric approximation algorithms")
    );
    assert_eq!(p.venue.as_deref(), Some("Mathematical Surveys"));
    assert_eq!(p.year.as_deref(), Some("2011"));

    let p = parse_reference(
        "[7] S. Har-Peled. Geometric approximation algorithms. Math. Surveys, 2011.",
    );
    assert_eq!(p.authors.as_deref(), Some("S. Har-Peled"));
    assert_eq!(
        p.title.as_deref(),
        Some("Geometric approximation algorithms")
    );

    // Venue with no anchor word at all, after a sentence dot in the
    // same comma chunk as the title.
    let p = parse_reference(
        "[11] Smith, J. Sorting in discrete structures. Discrete Mathematics, 2020.",
    );
    assert_eq!(p.title.as_deref(), Some("Sorting in discrete structures"));
    assert_eq!(p.venue.as_deref(), Some("Discrete Mathematics"));
}

#[test]
fn adversarial_authors_etal_and_conjunctions() {
    let p = parse_reference(
        "[10] Smith, J., Jones, K., et al. A study of distributed sorting. Proc. 25th SODA, pages 1-10, 2014.",
    );
    let authors = p.authors.as_deref().unwrap_or("");
    assert!(
        authors.contains("Smith") && authors.contains("Jones"),
        "{authors}"
    );
    assert!(authors.contains("et al"), "{authors}");
    assert_eq!(p.title.as_deref(), Some("A study of distributed sorting"));
    assert_eq!(p.venue.as_deref(), Some("Proc. 25th SODA"));
    assert_eq!(p.pages.as_deref(), Some("1-10"));
    assert_eq!(p.year.as_deref(), Some("2014"));
    assert_eq!(p.synthesize_entry().entry_type, "inproceedings");

    let p = parse_reference(
        "[11] A. Smith, B. Jones, et al. A study of distributed sorting. In Proc. 25th SODA, pages 1-10, 2014.",
    );
    assert_eq!(p.title.as_deref(), Some("A study of distributed sorting"));
    assert_eq!(p.pages.as_deref(), Some("1-10"));
    assert!(p.authors.as_deref().unwrap_or("").contains("et al"));

    let p = parse_reference("[7] J. Smith et al. Sorting networks. J. ACM, 1998.");
    assert_eq!(p.title.as_deref(), Some("Sorting networks"));
    assert_eq!(p.venue.as_deref(), Some("J. ACM"));
    assert!(p.authors.as_deref().unwrap_or("").contains("et al"));

    let p = parse_reference("[Vas+17] A. Vaswani et al. Attention mechanisms. NeurIPS, 2017.");
    assert_eq!(p.label.as_deref(), Some("Vas+17"));
    assert_eq!(p.title.as_deref(), Some("Attention mechanisms"));
    assert_eq!(p.venue.as_deref(), Some("NeurIPS"));

    // "&" and "and" with surname-comma-initials order.
    let p = parse_reference("[12] Smith, J. & Jones, K. A study of sorting. J. ACM, 2014.");
    assert_eq!(p.authors.as_deref(), Some("Smith, J. & Jones, K"));
    assert_eq!(p.title.as_deref(), Some("A study of sorting"));

    let p = parse_reference("[5] Smith, J. and Jones, K. Sorting networks. J. ACM, 1998.");
    assert_eq!(p.authors.as_deref(), Some("Smith, J. and Jones, K"));
    assert_eq!(p.title.as_deref(), Some("Sorting networks"));

    // Oxford comma and initials-first conjunctions keep working.
    let p = parse_reference(
        "[14] Smith, J., Jones, K., and Lee, M. A study of sorting networks. J. ACM, 2014.",
    );
    assert_eq!(
        p.authors.as_deref(),
        Some("Smith, J., Jones, K., and Lee, M")
    );
    assert_eq!(p.title.as_deref(), Some("A study of sorting networks"));

    let p = parse_reference("[13] J. Smith & K. Jones. A study of sorting. J. ACM, 2014.");
    assert_eq!(p.authors.as_deref(), Some("J. Smith & K. Jones"));
    assert_eq!(p.title.as_deref(), Some("A study of sorting"));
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
fn adversarial_ocr_digit_noise() {
    let (label, rest) = strip_leading_label("l. J. Smith. Sorting networks. J. ACM, 1998.");
    assert_eq!(label.as_deref(), Some("1"));
    assert!(rest.starts_with("J. Smith"), "{rest}");

    let p = parse_reference("l. J. Smith. Sorting networks. J. ACM, 1998.");
    assert_eq!(p.label.as_deref(), Some("1"));
    assert_eq!(p.authors.as_deref(), Some("J. Smith"));

    // Uppercase L is an author initial, never a label.
    let p = parse_reference("L. Smith. Sorting networks. J. ACM, 1998.");
    assert_eq!(p.label, None);
    assert_eq!(p.authors.as_deref(), Some("L. Smith"));

    let p = parse_reference("[44] J. Smith. Sorting. J. ACM, 2Ol9.");
    assert_eq!(p.year.as_deref(), Some("2019"));
    assert_eq!(p.venue.as_deref(), Some("J. ACM"));

    let p = parse_reference("[45] J. Smith. Sorting. Proc. SODA, pp. l-10, 2014.");
    assert_eq!(p.pages.as_deref(), Some("1-10"));
    assert_eq!(p.venue.as_deref(), Some("Proc. SODA"));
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
