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
