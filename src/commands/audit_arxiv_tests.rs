//! arXiv verification in `audit_single_entry`: DOI fallback, unreachable
//! arXiv handling and identifier normalization.
//! Child module of `commands::audit::tests`; shared helpers live there.

use super::super::*;
use super::{cache_with_resolved_doi, unreachable_client};

#[tokio::test]
#[ignore = "network"]
async fn test_audit_p_cc_14() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let mut entry = BibEntry::new("p-cc-14", "article");
    entry.fields.insert(
        "title".to_string(),
        "Chebyshev and the cutting of clothes".to_string(),
    );
    entry
        .fields
        .insert("author".to_string(), "Athanase Papadopoulos".to_string());
    entry
        .fields
        .insert("eprint".to_string(), "1403.4565".to_string());
    entry
        .fields
        .insert("archiveprefix".to_string(), "arXiv".to_string());

    let client = Fetcher::build_resilient_client().unwrap();
    let sources = vec![
        "dblp".to_string(),
        "crossref".to_string(),
        "arxiv".to_string(),
    ];
    let audited = audit_single_entry(entry, &client, &sources, &DoiCache::new()).await;
    assert!(matches!(audited.status, AuditStatus::Hallucination(_)));
    assert_eq!(audited.entry.key, "p-cc-14");
}

#[tokio::test]
async fn test_audit_arxiv_verifies_via_doi_fallback_with_version_suffix() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    // The arXiv API lookup fails (unreachable client); the seeded concept-DOI
    // record (10.48550/arXiv.<id without version>) corroborates the entry.
    let mut entry = BibEntry::new("doe2024", "misc");
    entry
        .fields
        .insert("title".to_string(), "Widgets Revisited".to_string());
    entry
        .fields
        .insert("author".to_string(), "Jane Doe".to_string());
    entry
        .fields
        .insert("eprint".to_string(), "arXiv:2401.01234v2".to_string());
    entry
        .fields
        .insert("archiveprefix".to_string(), "arXiv".to_string());
    let cache = cache_with_resolved_doi(
        "10.48550/arXiv.2401.01234",
        "Widgets Revisited",
        "Doe, Jane",
    )
    .await;
    let audited = audit_single_entry(entry, &unreachable_client(), &[], &cache).await;
    assert!(
        matches!(&audited.status, AuditStatus::Verified { source, .. } if source == "arxiv"),
        "{:?}",
        audited.status
    );
    assert_eq!(
        audited.entry.fields.get("eprint").map(|s| s.as_str()),
        Some("arXiv:2401.01234v2"),
        "the cited (versioned) eprint is kept verbatim"
    );
}

#[tokio::test]
async fn test_audit_arxiv_id_of_different_paper_is_hallucination() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let mut entry = BibEntry::new("doe2024", "misc");
    entry
        .fields
        .insert("title".to_string(), "Widgets Revisited".to_string());
    entry
        .fields
        .insert("author".to_string(), "Jane Doe".to_string());
    entry
        .fields
        .insert("eprint".to_string(), "2401.01234".to_string());
    entry
        .fields
        .insert("archiveprefix".to_string(), "arXiv".to_string());
    let cache = cache_with_resolved_doi(
        "10.48550/arXiv.2401.01234",
        "Unrelated Paper About Soil",
        "John Smith",
    )
    .await;
    let audited = audit_single_entry(entry, &unreachable_client(), &[], &cache).await;
    match &audited.status {
        AuditStatus::Hallucination(HallucinationReason::SemanticMismatch {
            identifier,
            resolved_title,
            ..
        }) => {
            assert_eq!(identifier, "arXiv:2401.01234");
            assert_eq!(resolved_title, "Unrelated Paper About Soil");
        }
        other => panic!("expected semantic mismatch, got {other:?}"),
    }
    assert!(audited.banner.is_some());
}

#[tokio::test]
async fn test_audit_unreachable_arxiv_is_unchecked_and_keeps_eprint() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let mut entry = BibEntry::new("offline-arxiv", "misc");
    entry
        .fields
        .insert("title".to_string(), "Offline Widgets".to_string());
    entry
        .fields
        .insert("author".to_string(), "Jane Doe".to_string());
    entry
        .fields
        .insert("eprint".to_string(), "2401.99999".to_string());
    entry
        .fields
        .insert("archiveprefix".to_string(), "arXiv".to_string());
    let started = std::time::Instant::now();
    let audited = audit_single_entry(entry, &unreachable_client(), &[], &DoiCache::new()).await;
    assert!(started.elapsed() < std::time::Duration::from_secs(60));
    assert!(
        matches!(&audited.status, AuditStatus::Unverified { reason } if reason == ARXIV_UNREACHABLE_REASON),
        "{:?}",
        audited.status
    );
    assert_eq!(
        audited.entry.fields.get("eprint").map(|s| s.as_str()),
        Some("2401.99999"),
        "eprint must stay intact when arXiv cannot be reached"
    );
    assert!(audited.banner.is_none());
}

#[test]
fn test_arxiv_id_normalization() {
    assert_eq!(normalize_arxiv_id("2401.01234"), "2401.01234");
    assert_eq!(normalize_arxiv_id("arXiv:2401.01234v2"), "2401.01234v2");
    assert_eq!(normalize_arxiv_id("ARXIV:2401.01234"), "2401.01234");
    assert_eq!(normalize_arxiv_id("math/0601001"), "math/0601001");
    assert_eq!(normalize_arxiv_id("arXiv:math/0601001"), "math/0601001");
    assert_eq!(
        normalize_arxiv_id("https://arxiv.org/abs/2401.01234"),
        "2401.01234"
    );
    assert_eq!(
        normalize_arxiv_id("10.48550/arXiv.2401.01234"),
        "2401.01234"
    );
    assert_eq!(
        normalize_arxiv_id("10.48550/arXiv.math/0601001"),
        "math/0601001"
    );
    assert_eq!(normalize_arxiv_id(" 2401.01234 "), "2401.01234");

    assert_eq!(strip_arxiv_version("2401.01234v2"), "2401.01234");
    assert_eq!(strip_arxiv_version("2401.01234"), "2401.01234");
    assert_eq!(strip_arxiv_version("math/0601001"), "math/0601001");
    assert_eq!(strip_arxiv_version("math/0601001v3"), "math/0601001");
    assert_eq!(strip_arxiv_version("v2"), "v2");

    let matching = crate::resolvers::Candidate {
        doi: Some("10.48550/arXiv.2401.01234".to_string()),
        ..Default::default()
    };
    assert!(arxiv_candidate_matches_id(&matching, "2401.01234v2"));
    let other = crate::resolvers::Candidate {
        url: Some("https://arxiv.org/abs/2402.99999".to_string()),
        ..Default::default()
    };
    assert!(!arxiv_candidate_matches_id(&other, "2401.01234"));
    let journal = crate::resolvers::Candidate {
        doi: Some("10.1145/1234567".to_string()),
        ..Default::default()
    };
    assert!(!arxiv_candidate_matches_id(&journal, "2401.01234"));
}

#[tokio::test]
async fn test_audit_old_style_arxiv_id_verifies_via_doi_fallback() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let mut entry = BibEntry::new("oldstyle2024", "misc");
    entry
        .fields
        .insert("title".to_string(), "Old Style Widgets".to_string());
    entry
        .fields
        .insert("author".to_string(), "Jane Doe".to_string());
    entry
        .fields
        .insert("eprint".to_string(), "math/0601001".to_string());
    entry
        .fields
        .insert("archiveprefix".to_string(), "arXiv".to_string());
    let cache = cache_with_resolved_doi(
        "10.48550/arXiv.math/0601001",
        "Old Style Widgets",
        "Doe, Jane",
    )
    .await;
    let audited = audit_single_entry(entry, &unreachable_client(), &[], &cache).await;
    assert!(
        matches!(&audited.status, AuditStatus::Verified { source, .. } if source == "arxiv"),
        "{:?}",
        audited.status
    );
}

#[tokio::test]
async fn design_question_good_doi_with_bogus_eprint() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let mut entry = BibEntry::new("dual2020", "article");
    entry
        .fields
        .insert("title".to_string(), "Exact Same Title".to_string());
    entry
        .fields
        .insert("author".to_string(), "Jane Doe".to_string());
    entry
        .fields
        .insert("doi".to_string(), "10.1000/dual".to_string());
    entry
        .fields
        .insert("eprint".to_string(), "9999.99999".to_string());
    entry
        .fields
        .insert("archiveprefix".to_string(), "arXiv".to_string());
    let cache = cache_with_resolved_doi("10.1000/dual", "Exact Same Title", "Jane Doe").await;
    let audited = audit_single_entry(entry, &unreachable_client(), &[], &cache).await;
    assert!(
        matches!(audited.status, AuditStatus::Hallucination(_)),
        "desired: the bogus eprint is reported, got {:?}",
        audited.status
    );
    assert_eq!(
        audited.entry.fields.get("doi").map(String::as_str),
        Some("10.1000/dual"),
        "valid DOI must not be demoted for a bogus eprint"
    );
    assert!(!audited.entry.fields.contains_key("doi_wrong"));
    assert_eq!(
        audited.entry.fields.get("eprint_wrong").map(String::as_str),
        Some("9999.99999")
    );
    assert!(!audited.entry.fields.contains_key("eprint"));
    let reaudited = audit_single_entry(audited.entry, &unreachable_client(), &[], &cache).await;
    assert!(
        matches!(reaudited.status, AuditStatus::Hallucination(_)),
        "re-audit must reproduce hallucination, got {:?}",
        reaudited.status
    );
}

#[tokio::test]
async fn design_question_manual_entry_with_bogus_eprint() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let mut entry = BibEntry::new("manual2020", "misc");
    entry
        .fields
        .insert("title".to_string(), "Personal note".to_string());
    entry
        .fields
        .insert("author".to_string(), "Sister In Law".to_string());
    entry
        .fields
        .insert("eprint".to_string(), "9999.99999".to_string());
    entry
        .fields
        .insert("dider_audit".to_string(), "MANUAL".to_string());
    let audited = audit_single_entry(entry, &unreachable_client(), &[], &DoiCache::new()).await;
    assert!(
        matches!(audited.status, AuditStatus::Hallucination(_)),
        "desired: bogus eprint overrides the manual claim, got {:?}",
        audited.status
    );
    assert_eq!(
        audited.entry.fields.get("eprint_wrong").map(String::as_str),
        Some("9999.99999")
    );
}

#[tokio::test]
async fn test_good_doi_with_mismatched_valid_syntax_eprint_keeps_doi() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let mut entry = BibEntry::new("dual-mismatch", "article");
    entry
        .fields
        .insert("title".to_string(), "Exact Same Title".to_string());
    entry
        .fields
        .insert("author".to_string(), "Jane Doe".to_string());
    entry
        .fields
        .insert("doi".to_string(), "10.1000/dual".to_string());
    entry
        .fields
        .insert("eprint".to_string(), "2401.01234".to_string());
    entry
        .fields
        .insert("archiveprefix".to_string(), "arXiv".to_string());
    let cache = cache_with_resolved_doi("10.1000/dual", "Exact Same Title", "Jane Doe").await;
    let mut wrong_arxiv = BibEntry::new("other", "misc");
    wrong_arxiv
        .fields
        .insert("title".to_string(), "Unrelated Soil Paper".to_string());
    wrong_arxiv
        .fields
        .insert("author".to_string(), "John Smith".to_string());
    cache
        .seed("10.48550/arXiv.2401.01234", Some(wrong_arxiv))
        .await;
    let audited = audit_single_entry(entry, &unreachable_client(), &[], &cache).await;
    assert!(matches!(
        audited.status,
        AuditStatus::Hallucination(HallucinationReason::SemanticMismatch { .. })
    ));
    assert_eq!(
        audited.entry.fields.get("doi").map(String::as_str),
        Some("10.1000/dual")
    );
    assert_eq!(
        audited.entry.fields.get("eprint_wrong").map(String::as_str),
        Some("2401.01234")
    );
}

#[tokio::test]
async fn test_good_doi_with_unreachable_valid_syntax_eprint_stays_verified() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let mut entry = BibEntry::new("dual-offline", "article");
    entry
        .fields
        .insert("title".to_string(), "Exact Same Title".to_string());
    entry
        .fields
        .insert("author".to_string(), "Jane Doe".to_string());
    entry
        .fields
        .insert("doi".to_string(), "10.1000/dual".to_string());
    entry
        .fields
        .insert("eprint".to_string(), "2401.01234".to_string());
    entry
        .fields
        .insert("archiveprefix".to_string(), "arXiv".to_string());
    let cache = cache_with_resolved_doi("10.1000/dual", "Exact Same Title", "Jane Doe").await;
    let audited = audit_single_entry(entry, &unreachable_client(), &[], &cache).await;
    assert!(
        matches!(audited.status, AuditStatus::Verified { .. }),
        "{:?}",
        audited.status
    );
    assert_eq!(
        audited.entry.fields.get("eprint").map(String::as_str),
        Some("2401.01234")
    );
}

#[tokio::test]
async fn test_good_doi_with_non_arxiv_eprinttype_is_ignored() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let mut entry = BibEntry::new("dual-jstor", "article");
    entry
        .fields
        .insert("title".to_string(), "Exact Same Title".to_string());
    entry
        .fields
        .insert("author".to_string(), "Jane Doe".to_string());
    entry
        .fields
        .insert("doi".to_string(), "10.1000/dual".to_string());
    entry
        .fields
        .insert("eprint".to_string(), "23456789".to_string());
    entry
        .fields
        .insert("eprinttype".to_string(), "jstor".to_string());
    let cache = cache_with_resolved_doi("10.1000/dual", "Exact Same Title", "Jane Doe").await;
    let audited = audit_single_entry(entry, &unreachable_client(), &[], &cache).await;
    assert!(
        matches!(audited.status, AuditStatus::Verified { .. }),
        "{:?}",
        audited.status
    );
    assert_eq!(
        audited.entry.fields.get("eprint").map(String::as_str),
        Some("23456789")
    );
}
