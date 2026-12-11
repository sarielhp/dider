#[allow(unused_imports)]
use super::*;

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
