use super::super::Enricher;
use crate::models::BibEntry;
use crate::resolvers::Candidate;

#[test]
fn test_apply_candidate_enriches_authors_without_overwriting_metadata() {
    let mut entry = BibEntry::new("knuth", "article");
    entry.set_field("author", "Knuth, D.");
    entry.set_field("pages", "1--5");
    let candidate = Candidate {
        authors: vec!["Donald E. Knuth".to_string()],
        pages: Some("20--30".to_string()),
        ..Default::default()
    };
    assert_eq!(
        Enricher::apply_candidate(&mut entry, &candidate, false),
        vec!["author"]
    );
    assert_eq!(entry.fields["author"], "Knuth, Donald E.");
    assert_eq!(entry.fields["pages"], "1--5");
    assert!(Enricher::apply_candidate(&mut entry, &candidate, false).is_empty());
}

#[test]
fn test_apply_candidate_updates_empty_fields() {
    let mut entry = BibEntry::new("test", "article");
    let cand = Candidate {
        source: "crossref".to_string(),
        doi: Some("10.1000/182".to_string()),
        pages: Some("100–110".to_string()),
        ..Default::default()
    };

    let changes = Enricher::apply_candidate(&mut entry, &cand, false);
    assert!(changes.contains(&"doi".to_string()));
    assert!(changes.contains(&"pages".to_string()));
    assert_eq!(entry.fields.get("doi").unwrap(), "10.1000/182");
    assert_eq!(entry.fields.get("pages").unwrap(), "100--110");
}

#[test]
fn test_apply_candidate_url_and_doi_validation() {
    let mut entry = BibEntry::new("test_entry", "article");
    let cand_doi = Candidate {
        url: Some("10.1145/299649.299783".to_string()),
        source: "test".to_string(),
        ..Default::default()
    };
    Enricher::apply_candidate(&mut entry, &cand_doi, false);
    assert_eq!(
        entry.fields.get("url").unwrap(),
        "https://doi.org/10.1145/299649.299783"
    );

    let mut entry2 = BibEntry::new("test_entry2", "article");
    let cand_www = Candidate {
        url: Some("www.example.org/paper.pdf".to_string()),
        source: "test".to_string(),
        ..Default::default()
    };
    Enricher::apply_candidate(&mut entry2, &cand_www, false);
    assert_eq!(
        entry2.fields.get("url").unwrap(),
        "https://www.example.org/paper.pdf"
    );

    let mut entry3 = BibEntry::new("test_entry3", "article");
    let cand_invalid = Candidate {
        url: Some("not-a-valid-url-or-doi".to_string()),
        source: "test".to_string(),
        ..Default::default()
    };
    Enricher::apply_candidate(&mut entry3, &cand_invalid, false);
    assert!(!entry3.fields.contains_key("url"));
}

#[test]
fn test_resolve_field_value_doi_validation() {
    assert_eq!(
        Enricher::resolve_field_value("doi", "10.1000/182").as_deref(),
        Some("10.1000/182")
    );
    assert_eq!(
        Enricher::resolve_field_value("doi", "https://doi.org/10.1000/182").as_deref(),
        Some("10.1000/182")
    );
    assert_eq!(
        Enricher::resolve_field_value("doi", "not-a-valid-doi"),
        None
    );
}

#[test]
fn test_resolve_field_value_keeps_sici_doi_and_case() {
    let sici = "10.1002/(SICI)1097-0258(19980430)17:8<857::AID-SIM777>3.0.CO;2-E";
    assert_eq!(
        Enricher::resolve_field_value("doi", sici).as_deref(),
        Some(sici),
        "SICI-style DOIs with <, > and ; are valid and must not be rejected"
    );
    assert_eq!(
        Enricher::resolve_field_value("doi", "https://doi.org/10.1145/PaperCase.123").as_deref(),
        Some("10.1145/PaperCase.123"),
        "doi written back must keep its original casing"
    );
    assert_eq!(
        Enricher::resolve_field_value("doi", "10.1000/has whitespace"),
        None
    );
    assert_eq!(
        Enricher::resolve_field_value("doi", "10.1000/query?x=1"),
        None
    );
    assert!(crate::matcher::DOI_OK.is_match("10.1000/abc#frag[1]+2"));
}

#[test]
fn test_format_url_field_percent_encodes_sici_doi() {
    let url = Enricher::format_url_field("10.1002/(SICI)1097<857::AID>3.0.CO;2-E").unwrap();
    assert!(url.starts_with("https://doi.org/10.1002/"));
    assert!(url.contains("%3C857::aid%3E"), "got {url}");
}

#[test]
fn test_overwrite_never_replaces_macro_reference() {
    let mut entry = BibEntry::new("k", "article");
    entry.set_macro_field("journal", "CJ");
    let cand = Candidate {
        journal: Some("The Computer Journal".to_string()),
        pages: Some("1--2".to_string()),
        ..Default::default()
    };
    let changes = Enricher::apply_candidate(&mut entry, &cand, true);
    assert_eq!(changes, vec!["pages"]);
    assert!(entry.is_macro_reference("journal"));
}
