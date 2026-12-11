use super::*;
use crate::resolvers::Candidate;

#[test]
fn test_is_formula_only_and_plausible_title() {
    assert!(is_plausible_title("Attention is all you need"));
    assert!(is_plausible_title("Literate Programming"));
    assert!(!is_plausible_title("P(x) = \\sum_{i} x_i"));
    assert!(!is_plausible_title("x = y + z; a = b"));
    assert!(!is_plausible_title(""));
    assert!(!is_plausible_title("abc"));
    assert!(!is_plausible_title("12345"));
    assert!(is_formula_only("P(x) = \\sum P(x, y);"));
    assert!(is_formula_only("x = a + b = c;"));
    assert!(!is_formula_only("A Mathematical Theory of Communication"));
}

#[test]
fn test_should_short_circuit_dblp() {
    let title = "Attention is all you need";
    let cands = vec![Candidate {
        title: Some("Attention Is All You Need".to_string()),
        source: "crossref".to_string(),
        ..Default::default()
    }];
    assert!(should_short_circuit_dblp(&cands, title));

    // An exact generic title is not evidence enough to skip DBLP.
    let generic_cands = vec![Candidate {
        title: Some("Introduction".to_string()),
        source: "crossref".to_string(),
        ..Default::default()
    }];
    assert!(!should_short_circuit_dblp(&generic_cands, "Introduction"));
    let generic_cands = vec![Candidate {
        title: Some("Test Title Words".to_string()),
        source: "crossref".to_string(),
        ..Default::default()
    }];
    assert!(!should_short_circuit_dblp(
        &generic_cands,
        "Test Title Words"
    ));

    let low_sim_cands = vec![Candidate {
        title: Some("Something Completely Different".to_string()),
        source: "crossref".to_string(),
        ..Default::default()
    }];
    assert!(!should_short_circuit_dblp(&low_sim_cands, title));
    assert!(!should_short_circuit_dblp(&[], title));
}
