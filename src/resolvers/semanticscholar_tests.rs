use super::*;
use serde_json::json;

#[test]
fn test_build_candidate_from_s2_json() {
    let mock_json = json!({
        "paperId": "639bb2d08557584d28c19777b0c6732e498e82a5",
        "title": "Time Bounds for Selection",
        "venue": "Journal of Computer and System Sciences",
        "year": 1973,
        "externalIds": {
            "DOI": "10.1016/S0022-0000(73)80033-9",
            "CorpusId": 3162077
        },
        "url": "https://www.semanticscholar.org/paper/639bb2d08557584d28c19777b0c6732e498e82a5",
        "authors": [
            { "authorId": "143624243", "name": "Manuel Blum" },
            { "authorId": "34903197", "name": "Robert W. Floyd" }
        ]
    });

    let cand =
        SemanticScholarResolver::build_candidate(&mock_json).expect("should build candidate");
    assert_eq!(cand.source, "semanticscholar");
    assert_eq!(cand.title.as_deref(), Some("Time Bounds for Selection"));
    assert_eq!(cand.year.as_deref(), Some("1973"));
    assert_eq!(cand.doi.as_deref(), Some("10.1016/s0022-0000(73)80033-9"));
    assert_eq!(cand.authors.len(), 2);
    assert_eq!(cand.authors[0], "Manuel Blum");
}

#[test]
fn test_parse_search_match_response() {
    let mock_resp = json!({
        "data": [
            {
                "paperId": "abc123",
                "title": "Time Bounds for Selection",
                "year": 1973,
                "externalIds": {
                    "DOI": "10.1016/0022-0000(73)80033-9"
                },
                "authors": [{ "name": "M. Blum" }]
            }
        ]
    });

    let cands = SemanticScholarResolver::parse_search_match_response(
        &mock_resp,
        "Time bounds for selection",
        Some("Blum"),
        Some("1973"),
    );

    assert_eq!(cands.len(), 1);
    assert_eq!(cands[0].source, "semanticscholar");
}

#[test]
fn test_parse_search_match_rejects_mismatch() {
    let mock_resp = json!({
        "data": [
            {
                "paperId": "xyz789",
                "title": "Completely Unrelated Topic",
                "year": 2020,
                "authors": [{ "name": "Unknown Author" }]
            }
        ]
    });

    let cands = SemanticScholarResolver::parse_search_match_response(
        &mock_resp,
        "Time bounds for selection",
        Some("Blum"),
        Some("1973"),
    );

    assert!(cands.is_empty());
}
