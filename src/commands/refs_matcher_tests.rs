#[allow(unused_imports)]
use super::*;
#[allow(unused_imports)]
use crate::commands::refs::CitationStatus;
#[allow(unused_imports)]
use crate::commands::refs_writer::determine_key_candidate;
#[allow(unused_imports)]
use crate::resolvers::Candidate;

#[tokio::test]
async fn test_resolve_candidate_entry_dblp_no_doi_produces_verified_canonical() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let client = reqwest::Client::new();
    let cand = Candidate {
        source: "dblp".to_string(),
        title: Some("The Design and Analysis of Computer Algorithms".to_string()),
        authors: vec![
            "Alfred V. Aho".to_string(),
            "John E. Hopcroft".to_string(),
            "Jeffrey D. Ullman".to_string(),
        ],
        year: Some("1974".to_string()),
        publisher: Some("Addison-Wesley".to_string()),
        isbn: Some("0-201-00029-6".to_string()),
        url: None,
        entry_type: Some("Books and Theses".to_string()),
        doi: None,
        ..Default::default()
    };

    let resolved_entry = resolve_candidate_entry(&cand, &client).await;
    assert!(resolved_entry.is_some());
    let entry = resolved_entry.unwrap();
    assert_eq!(entry.entry_type, "book");
    assert_eq!(
        entry.fields.get("publisher").map(|s| s.as_str()),
        Some("Addison-Wesley")
    );
    assert_eq!(
        entry.fields.get("isbn").map(|s| s.as_str()),
        Some("0-201-00029-6")
    );
    assert!(!entry.key.is_empty());
    assert!(!entry.key.starts_with("temp"));
    assert!(!entry.key.starts_with("UNVERIFIED-"));
}

#[tokio::test]
#[ignore = "network"]
async fn test_network_resolve_candidate_entry_dblp_url() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let cand = Candidate {
        source: "dblp".to_string(),
        title: Some("The Design and Analysis of Computer Algorithms".to_string()),
        url: Some("https://dblp.org/rec/books/aw/AhoHU74".to_string()),
        ..Default::default()
    };
    let client = reqwest::Client::new();
    let entry = resolve_candidate_entry(&cand, &client).await;
    assert!(entry.is_some());
}

#[test]
fn test_candidate_matching_requires_title_and_author() {
    let empty_title = Candidate {
        title: Some(String::new()),
        authors: vec!["Smith".to_string()],
        year: Some("1978".to_string()),
        ..Default::default()
    };
    assert!(!validate_candidate_has_title_and_author(&empty_title));

    let notitle = Candidate {
        title: Some("Key-NoTitle-1978".to_string()),
        authors: vec!["Smith".to_string()],
        year: Some("1978".to_string()),
        ..Default::default()
    };
    assert!(!validate_candidate_has_title_and_author(&notitle));

    let empty_authors = Candidate {
        title: Some("Convex Hulls in 2D".to_string()),
        authors: vec![],
        year: Some("1977".to_string()),
        ..Default::default()
    };
    assert!(!validate_candidate_has_title_and_author(&empty_authors));

    let valid = Candidate {
        title: Some("Convex Hulls in 2D".to_string()),
        authors: vec!["Preparata".to_string()],
        year: Some("1977".to_string()),
        ..Default::default()
    };
    assert!(validate_candidate_has_title_and_author(&valid));
}

#[test]
fn test_candidate_matching_year_bounds_and_author_overlap() {
    let cand_2018 = Candidate {
        title: Some("Divide and Conquer in Multidimensional Space".to_string()),
        authors: vec!["Vargas, M.".to_string()],
        year: Some("2018".to_string()),
        ..Default::default()
    };
    // Cited 1976 vs 2018 should be rejected on year bounds
    assert!(!check_candidate_year_bounds(&cand_2018, Some("1976")));
    // Cited "Bentley and Shamos" vs "Vargas" should be rejected on author overlap
    assert!(!check_candidate_author_overlap(
        &cand_2018,
        Some("Bentley, J. L. and Shamos, M. I.")
    ));

    let cand_1976 = Candidate {
        title: Some("Divide-and-Conquer in Multidimensional Space".to_string()),
        authors: vec![
            "Jon Louis Bentley".to_string(),
            "Michael Ian Shamos".to_string(),
        ],
        year: Some("1976".to_string()),
        ..Default::default()
    };
    assert!(check_candidate_year_bounds(&cand_1976, Some("1976")));
    assert!(check_candidate_author_overlap(
        &cand_1976,
        Some("Bentley, J. L. and Shamos, M. I.")
    ));
}

#[test]
fn test_find_best_matching_candidate_rejects_false_positives() {
    let false_positives = vec![
        Candidate {
            title: Some("Convex Hulls of Finite Sets".to_string()),
            authors: vec!["Alvarez, R.".to_string()],
            year: Some("2014".to_string()),
            ..Default::default()
        },
        Candidate {
            title: Some("Convex Hulls of Finite Sets".to_string()),
            authors: vec!["Hong, S.".to_string()],
            year: Some("2011".to_string()),
            ..Default::default()
        },
    ];
    let matched = find_best_matching_candidate(
        &false_positives,
        "Convex Hulls of Finite Sets",
        Some("Preparata, F. P. and Hong, S. J."),
        Some("1977"),
        0.80,
    );
    assert!(matched.is_none());
}

#[test]
fn test_openlibrary_candidate_matching_for_book() {
    let ol_cand = Candidate {
        source: "openlibrary".to_string(),
        title: Some("Introduction to Algorithms".to_string()),
        authors: vec![
            "Thomas H. Cormen".to_string(),
            "Charles E. Leiserson".to_string(),
        ],
        year: Some("1990".to_string()),
        publisher: Some("MIT Press".to_string()),
        isbn: Some("9780262033848".to_string()),
        entry_type: Some("book".to_string()),
        ..Default::default()
    };
    let cands = vec![ol_cand];
    let matched = find_best_matching_candidate(
        &cands,
        "Introduction to Algorithms",
        Some("Cormen and Leiserson"),
        Some("1990"),
        0.75,
    );
    assert!(matched.is_some());
    let entry = matched.unwrap().synthesize_entry();
    assert_eq!(entry.entry_type, "book");
    assert_eq!(entry.fields.get("isbn").unwrap(), "9780262033848");
    assert_eq!(entry.fields.get("publisher").unwrap(), "MIT Press");
}

#[test]
fn test_candidate_year_bounds_book_edition_tolerance() {
    let journal_cand = Candidate {
        title: Some("Fast Matrix Multiplication".to_string()),
        authors: vec!["Strassen, V.".to_string()],
        year: Some("1969".to_string()),
        entry_type: Some("article".to_string()),
        source: "crossref".to_string(),
        ..Default::default()
    };
    // Strict 2-year bound for journal articles:
    assert!(check_candidate_year_bounds(&journal_cand, Some("1969")));
    assert!(check_candidate_year_bounds(&journal_cand, Some("1971")));
    assert!(!check_candidate_year_bounds(&journal_cand, Some("1972")));
    assert!(!check_candidate_year_bounds(&journal_cand, Some("1966")));

    // Relaxed edition tolerance for books:
    let book_cand = Candidate {
        title: Some("The Hensel lemma in algebraic manipulation".to_string()),
        authors: vec!["David Y. Y. Yun".to_string()],
        year: Some("1973".to_string()),
        entry_type: Some("book".to_string()),
        source: "openlibrary".to_string(),
        ..Default::default()
    };
    // 1980 Garland reprint vs 1973 MIT edition (diff = 7 years <= 50)
    assert!(check_candidate_year_bounds(&book_cand, Some("1980")));
    // Cassels 1959 vs 1971 (diff = 12 years <= 50)
    assert!(check_candidate_year_bounds(&book_cand, Some("1961")));
    // Hardy & Wright 1938 vs 1979 (diff = 41 years <= 50)
    assert!(check_candidate_year_bounds(&book_cand, Some("1938")));
    // Beyond 50 years (diff = 55) fails check_candidate_year_bounds
    assert!(!check_candidate_year_bounds(&book_cand, Some("1918")));
}

#[test]
fn test_yun_candidate_matching_and_canonical_synthesis() {
    // Ref 13: Yun 1980 Garland reprint cited vs 1974 MIT edition on Open Library/DBLP
    let yun_cand = Candidate {
        title: Some("The Hensel lemma in algebraic manipulation".to_string()),
        authors: vec!["David Y. Y. Yun".to_string()],
        year: Some("1974".to_string()),
        entry_type: Some("book".to_string()),
        source: "openlibrary".to_string(),
        publisher: Some("Garland Publishing".to_string()),
        isbn: Some("9780824044190".to_string()),
        ..Default::default()
    };
    let cands = vec![yun_cand];
    let matched = find_best_matching_candidate(
        &cands,
        "The Hensel Lemma in Algebraic Manipulation",
        Some("D. Y. Y. Yun"),
        Some("1980"),
        0.75,
    );
    assert!(matched.is_some(), "Yun candidate matching must succeed");
    let matched_cand = matched.unwrap();
    let entry = matched_cand.synthesize_entry();
    assert_eq!(entry.entry_type, "book");
    assert!(
        !entry.key.starts_with("UNVERIFIED-"),
        "Key must not have UNVERIFIED- prefix: {}",
        entry.key
    );
    assert_eq!(entry.key, "y-hlam-74");

    // Also test determine_key_candidate with VerifiedCanonical status
    let status = CitationStatus::VerifiedCanonical {
        source: "openlibrary".to_string(),
        resolved_title: "The Hensel lemma in algebraic manipulation".to_string(),
        is_preprint: false,
        entry: Some(entry.clone()),
    };
    let key = determine_key_candidate(&entry, &status, true);
    assert!(
        !key.starts_with("UNVERIFIED-"),
        "Canonical key candidate must not have UNVERIFIED- prefix: {}",
        key
    );
    assert_eq!(key, "y-hlam-74");
}
