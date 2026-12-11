use super::*;
use crate::matcher::Matcher;

/// Options with every flag off except the given acceptance threshold.
pub(crate) fn enrich_options(min_score: f64) -> EnrichOptions {
    EnrichOptions {
        overwrite: false,
        min_score,
        web_search: false,
        ai: false,
        force_enrich: false,
    }
}

#[test]
fn test_current_date_stamp_format() {
    let stamp = current_date_stamp();
    let re = regex::Regex::new(r"^\d{4}-\d{2}-\d{2}$").unwrap();
    assert!(
        re.is_match(&stamp),
        "Date stamp '{stamp}' must match YYYY-MM-DD"
    );
}

#[test]
fn test_enricher_user_agent_tracks_crate_version() {
    let ua = crate::transport::DEFAULT_USER_AGENT;
    assert!(
        ua.starts_with(&format!("dider/{}", env!("CARGO_PKG_VERSION"))),
        "user agent must carry the crate version, got {ua}"
    );
    assert!(!ua.contains("0.2.6"));
}

#[test]
fn test_auto_sources_list() {
    assert_eq!(AUTO_SOURCES.len(), 6);
    assert!(AUTO_SOURCES.contains(&"crossref"));
}

#[test]
fn test_clean_doi_preserving_case() {
    assert_eq!(
        clean_doi_preserving_case("  DOI:https://dx.doi.org/10.1000/AbC  "),
        "10.1000/AbC"
    );
    assert_eq!(clean_doi_preserving_case("10.1000/AbC"), "10.1000/AbC");
    assert_eq!(
        clean_doi_preserving_case("https://doi.org/10.1000/x"),
        Matcher::clean_doi("https://doi.org/10.1000/x")
    );
}
