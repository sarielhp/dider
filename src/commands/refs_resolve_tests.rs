#[allow(unused_imports)]
use super::*;
#[allow(unused_imports)]
use crate::models::{BibDatabase, BibEntry};
#[allow(unused_imports)]
use crate::pdf_refs_parser::{self, ParsedReference};
#[allow(unused_imports)]
use std::sync::Arc;

#[tokio::test]
async fn test_source_bib_lookup_reuses_existing_key() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let mut source_db = BibDatabase::new();
    let mut existing_entry = BibEntry::new("my_custom_snoeyink_key_91", "article");
    existing_entry.fields.insert(
        "title".to_string(),
        "The number of views of axis-parallel objects".to_string(),
    );
    existing_entry
        .fields
        .insert("author".to_string(), "J. Snoeyink".to_string());
    existing_entry
        .fields
        .insert("year".to_string(), "1991".to_string());
    existing_entry
        .fields
        .insert("doi".to_string(), "10.1234/snoeyink91".to_string());
    source_db.insert(existing_entry);

    let parsed = ParsedReference {
            raw: "12. J. Snoeyink, The number of views of axis-parallel objects, Algorithms Rev. 2 (1991), 27-32.".to_string(),
            key: None,
            label: Some("12".to_string()),
            authors: Some("J. Snoeyink".to_string()),
            year: Some("1991".to_string()),
            title: Some("The number of views of axis-parallel objects".to_string()),
            venue: Some("Algorithms Rev".to_string()),
            volume: Some("2".to_string()),
            pages: Some("27-32".to_string()),
            doi: None,
            arxiv_id: None,
            is_informal: false,
        };

    let source_arc = Arc::new(source_db);
    let source_idx = Arc::new(crate::merger::MergeIndex::build(&source_arc));
    let resolved =
        resolve_single_citation(1, parsed, Some(source_arc), Some(source_idx), None).await;
    assert_eq!(resolved.entry.key, "my_custom_snoeyink_key_91");
    assert_eq!(
        resolved.entry.fields.get("doi").map(|s| s.as_str()),
        Some("10.1234/snoeyink91")
    );
}

#[test]
fn test_format_title_snippet_multibyte_utf8() {
    let s = "A study of topological spaces \u{2014} Part 2";
    assert!(s.len() > 35);
    let snippet = format_title_snippet(s);
    assert!(snippet.ends_with("..."));
    assert!(std::str::from_utf8(snippet.as_bytes()).is_ok());
    assert_eq!(snippet, "A study of topological spaces ...");

    assert_eq!(format_title_snippet("Short title"), "Short title");

    let cjk = "こんにちは世界、これはテスト用の長いタイトルです";
    let snippet_cjk = format_title_snippet(cjk);
    assert!(snippet_cjk.ends_with("..."));
    assert!(std::str::from_utf8(snippet_cjk.as_bytes()).is_ok());
}

#[tokio::test]
async fn test_resolve_pass2_unverified_joinset_ordering() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let pending = vec![
        (1, pdf_refs_parser::parse_reference("[1] Paper One, 2021.")),
        (2, pdf_refs_parser::parse_reference("[2] Paper Two, 2022.")),
        (
            3,
            pdf_refs_parser::parse_reference("[3] Paper Three, 2023."),
        ),
    ];
    let results = resolve_pass2_unverified(pending, None, None, None, None)
        .await
        .unwrap();
    assert_eq!(results.len(), 3);
    assert_eq!(results[0].index, 1);
    assert_eq!(results[1].index, 2);
    assert_eq!(results[2].index, 3);
}
