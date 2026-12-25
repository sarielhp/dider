//! Shared helpers and core audit-entry tests for `commands::audit`.
//! Topical tests live in the child modules declared at the end of
//! this file; shared helpers live here.

use super::*;

#[test]
fn test_audit_title_similarity() {
    let sim_same = audit_title_similarity("Time bounds for selection", "Time bounds for selection");
    assert!((sim_same - 1.0).abs() < 1e-6);

    let sim_mismatch = audit_title_similarity(
        "Coherent dynamics in long fluxonium qubits",
        "Chebyshev and the cutting of clothes",
    );
    assert!(sim_mismatch < 0.40, "expected < 0.40, got {sim_mismatch}");
}

#[test]
fn test_hallucination_banner_preserves_keys() {
    let mut entry = BibEntry::new("my-hallucinated-key-123", "article");
    entry
        .fields
        .insert("title".to_string(), "Fake Paper Title".to_string());
    let reason = HallucinationReason::SemanticMismatch {
        identifier: "arXiv:1234.5678".to_string(),
        cited_title: "Fake Paper Title".to_string(),
        resolved_title: "Real Paper Title".to_string(),
        resolved_venue: Some("arXiv preprint".to_string()),
    };
    let banner = format_hallucination_banner(&reason, &entry);
    assert!(banner.contains("SEMANTIC IDENTIFIER MISMATCH"));
    assert_eq!(entry.key, "my-hallucinated-key-123");
}

const DEAD_DOI: &str = "10.1234/completely_fake_or_dead_doi";

/// A DOI cache pre-seeded with a definitive HTTP 404 for [`DEAD_DOI`], so the
/// fabricated-DOI path is exercised without any network access.
async fn cache_with_dead_doi() -> DoiCache {
    let cache = DoiCache::new();
    cache.seed(DEAD_DOI, None).await;
    cache
}

/// A client that fails instantly: simulates offline / timeout conditions.
fn unreachable_client() -> reqwest::Client {
    reqwest::Client::builder()
        .timeout(std::time::Duration::from_millis(1))
        .connect_timeout(std::time::Duration::from_millis(1))
        .build()
        .unwrap()
}

fn fake_entry_with_doi(key: &str) -> BibEntry {
    let mut entry = BibEntry::new(key, "article");
    entry.fields.insert(
        "title".to_string(),
        "Xyzabc123 Nonexistent Fictional Random Query Qqqzzz 888777".to_string(),
    );
    entry
        .fields
        .insert("author".to_string(), "Zzznonexistent Author".to_string());
    entry.fields.insert("doi".to_string(), DEAD_DOI.to_string());
    entry
}

fn audit_args(file: &std::path::Path, output: Option<String>) -> AuditArgs {
    AuditArgs {
        file: file.to_string_lossy().to_string(),
        in_place: output.is_none(),
        reset: false,
        output,
        no_backup: false,
        strip_junk_fields: true,
        threads: 1,
        providers: Some("dblp".to_string()),
        json: false,
    }
}

fn json_test_args() -> AuditArgs {
    AuditArgs {
        file: "refs.bib".to_string(),
        in_place: true,
        reset: false,
        output: None,
        no_backup: false,
        strip_junk_fields: false,
        threads: 1,
        providers: None,
        json: true,
    }
}

#[tokio::test]
async fn test_audit_single_entry_respects_manual_verification() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let mut entry = BibEntry::new("cleaning-lady-note", "misc");
    entry
        .fields
        .insert("author".to_string(), "Sister In Law".to_string());
    entry
        .fields
        .insert("title".to_string(), "Personal note on chores".to_string());
    entry
        .fields
        .insert("dider_audit".to_string(), "MANUAL".to_string());

    let client = reqwest::Client::new();
    let res = audit_single_entry(entry, &client, &[], &DoiCache::new()).await;
    assert!(matches!(res.status, AuditStatus::Verified { .. }));
    if let AuditStatus::Verified { source, .. } = res.status {
        assert_eq!(source, "manual");
    }
}

#[tokio::test]
async fn test_audit_single_entry_rejects_fabricated_doi_even_if_manual() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let mut entry = BibEntry::new("fake-doi-manual", "misc");
    entry
        .fields
        .insert("author".to_string(), "Sister In Law".to_string());
    entry
        .fields
        .insert("title".to_string(), "Personal note on chores".to_string());
    entry.fields.insert("doi".to_string(), DEAD_DOI.to_string());
    entry
        .fields
        .insert("dider_audit".to_string(), "MANUAL".to_string());

    let client = unreachable_client();
    let res = audit_single_entry(entry, &client, &[], &cache_with_dead_doi().await).await;
    assert!(matches!(res.status, AuditStatus::Hallucination(_)));
}

#[tokio::test]
async fn test_enrich_verified_entries_leaves_stamped_entry_byte_identical() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let mut stamped = BibEntry::new("stamped2020", "article");
    stamped
        .fields
        .insert("title".to_string(), "Already Enriched".to_string());
    stamped
        .fields
        .insert("doi".to_string(), "10.1000/Stamped.Case".to_string());
    stamped
        .fields
        .insert("dider_en".to_string(), "2026-01-01".to_string());
    let before = formatter::format_entry(&stamped);

    let mut items = vec![AuditedItem {
        entry: stamped,
        status: AuditStatus::Verified {
            source: "doi".to_string(),
            resolved_title: "Already Enriched".to_string(),
            fixed_doi: None,
        },
        banner: None,
        updates: UpdateCheck::default(),
        cached_audit: false,
    }];
    let args = AuditArgs {
        file: "x.bib".to_string(),
        in_place: false,
        reset: false,
        output: None,
        no_backup: true,
        strip_junk_fields: false,
        threads: 1,
        providers: Some("dblp".to_string()),
        json: false,
    };
    enrich_verified_entries(&mut items, &args, Arc::new(unreachable_client())).await;
    assert_eq!(formatter::format_entry(&items[0].entry), before);
}

#[test]
fn test_restore_verified_doi_undoes_enricher_demotion() {
    let mut verified = BibEntry::new("k", "article");
    verified
        .fields
        .insert("doi".to_string(), "10.1000/verified".to_string());
    let mut enriched = verified.clone();
    enriched.fields.remove("doi");
    enriched
        .fields
        .insert("doi_wrong".to_string(), "10.1000/verified".to_string());
    enriched
        .fields
        .insert("pages".to_string(), "1--10".to_string());

    restore_verified_doi(&verified, &mut enriched);
    assert_eq!(
        enriched.fields.get("doi").map(|s| s.as_str()),
        Some("10.1000/verified")
    );
    assert!(!enriched.fields.contains_key("doi_wrong"));
    assert_eq!(
        enriched.fields.get("pages").map(|s| s.as_str()),
        Some("1--10")
    );
}

fn seeded_doi_entry(title: &str, author: &str) -> BibEntry {
    let mut entry = BibEntry::new("resolved", "article");
    entry.fields.insert("title".to_string(), title.to_string());
    entry
        .fields
        .insert("author".to_string(), author.to_string());
    entry.fields.insert("year".to_string(), "2020".to_string());
    entry
}

async fn cache_with_resolved_doi(doi: &str, title: &str, author: &str) -> DoiCache {
    let cache = DoiCache::new();
    cache.seed(doi, Some(seeded_doi_entry(title, author))).await;
    cache
}

#[path = "audit_doi_tests.rs"]
mod doi_tests;

#[path = "audit_arxiv_tests.rs"]
mod arxiv_tests;

#[path = "audit_reset_tests.rs"]
mod reset_tests;

#[path = "audit_run_tests.rs"]
mod run_tests;

#[path = "audit_report_tests.rs"]
mod report_tests;

#[path = "audit_updates_tests.rs"]
mod updates_tests;
