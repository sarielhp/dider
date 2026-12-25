#[allow(unused_imports)]
use super::*;
#[allow(unused_imports)]
use crate::commands::refs::CitationStatus;
#[allow(unused_imports)]
use crate::models::BibEntry;
#[allow(unused_imports)]
use crate::pdf_refs_parser::{self, ParsedReference};

#[test]
fn test_evaluate_doi_match_mismatch_and_canonical() {
    let mut fields = std::collections::HashMap::new();
    fields.insert(
        "title".to_string(),
        "Power Grid Resilience in Disasters".to_string(),
    );
    fields.insert("journal".to_string(), "IEEE Trans Smart Grid".to_string());
    let entry = BibEntry {
        key: "Grid2018".to_string(),
        entry_type: "article".to_string(),
        fields,
        former_keys: Vec::new(),
        macro_refs: std::collections::HashMap::new(),
        leading_comments: Vec::new(),
    };

    let parsed_mismatch = pdf_refs_parser::parse_reference(
        "[1] Quantum Optimization for SAT, Knuth, 2024. DOI: 10.1109/TQC.2024.12345",
    );
    let status = evaluate_doi_match("10.1109/TQC.2024.12345", entry, &parsed_mismatch);
    assert!(matches!(status, CitationStatus::SemanticMismatch { .. }));

    let mut fields2 = std::collections::HashMap::new();
    fields2.insert("title".to_string(), "Attention Is All You Need".to_string());
    let entry2 = BibEntry {
        key: "Vaswani2017".to_string(),
        entry_type: "inproceedings".to_string(),
        fields: fields2,
        former_keys: Vec::new(),
        macro_refs: std::collections::HashMap::new(),
        leading_comments: Vec::new(),
    };
    let parsed_match = pdf_refs_parser::parse_reference(
        "[2] A. Vaswani et al. Attention is all you need. NeurIPS 2017.",
    );
    let status2 = evaluate_doi_match("10.48550/arxiv.1706.03762", entry2, &parsed_match);
    assert!(matches!(status2, CitationStatus::VerifiedCanonical { .. }));
}

#[tokio::test]
async fn test_resolve_by_search_rejects_formula_or_empty_title_immediately() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let client = reqwest::Client::new();

    // 1. Math formula title
    let parsed_formula = ParsedReference {
        title: Some("P(x) = \\sum_{y} P(x, y);".to_string()),
        raw: "P(x) = \\sum_{y} P(x, y);".to_string(),
        ..Default::default()
    };

    let status = resolve_by_search(&parsed_formula, &client).await;
    assert!(
        matches!(status, CitationStatus::UnindexedOrHallucinated { .. }),
        "Expected formula title to be marked unverified immediately without network queries"
    );

    // 2. Empty title
    let parsed_empty = ParsedReference {
        raw: "12345".to_string(),
        ..Default::default()
    };

    let status_empty = resolve_by_search(&parsed_empty, &client).await;
    assert!(
        matches!(status_empty, CitationStatus::UnindexedOrHallucinated { .. }),
        "Expected empty title to be marked unverified immediately"
    );
}

#[tokio::test]
#[ignore = "network"]
async fn test_resolve_by_search_dblp_book_network() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let Ok(client) = Fetcher::build_resilient_client() else {
        return;
    };
    let parsed = ParsedReference {
        title: Some("The Design and Analysis of Computer Algorithms".to_string()),
        authors: Some("Alfred V. Aho and John E. Hopcroft and Jeffrey D. Ullman".to_string()),
        year: Some("1974".to_string()),
        raw: "Aho, Hopcroft, Ullman. The Design and Analysis of Computer Algorithms. 1974."
            .to_string(),
        ..Default::default()
    };

    let status = resolve_by_search(&parsed, &client).await;
    if let CitationStatus::VerifiedCanonical {
        entry: Some(e),
        source,
        ..
    } = status
    {
        assert_eq!(source, "dblp");
        assert_eq!(e.entry_type, "book");
        assert!(e.fields.contains_key("publisher"));
        assert!(!e.key.starts_with("UNVERIFIED-"));
    }
}

#[tokio::test]
async fn test_offline_doi_containing_404_is_not_flagged_fabricated() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let _offline = crate::transport::TestGlobalPolicyGuard::set_offline(true);
    let _no_cache = crate::transport::TestGlobalPolicyGuard::set_no_cache(true);
    let client = Fetcher::build_resilient_client().unwrap();
    let parsed = ParsedReference {
        title: Some("Real Paper Whose DOI Contains 404".to_string()),
        doi: Some("10.1145/3404835.3462845".to_string()),
        raw: "Real Paper. 10.1145/3404835.3462845".to_string(),
        ..Default::default()
    };
    let status = resolve_doi_identifier("10.1145/3404835.3462845", &parsed, &client).await;
    assert!(
        !matches!(status, CitationStatus::FabricatedDOI { .. }),
        "offline DOI containing '404' must not be reported as fabricated: {status:?}"
    );
}
