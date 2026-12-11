//! DOI verification and hallucination handling in `audit_single_entry`:
//! unreachable or fabricated DOIs, DOI-URL cleanup and rerun idempotence.
//! Child module of `commands::audit::tests`; shared helpers live there.

use super::super::*;
use super::{
    DEAD_DOI, cache_with_dead_doi, cache_with_resolved_doi, fake_entry_with_doi, unreachable_client,
};

#[tokio::test]
async fn test_audit_unreachable_doi_is_unverified_and_keeps_doi() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let entry = fake_entry_with_doi("offline2026");
    let sources = vec!["dblp".to_string()];
    let started = std::time::Instant::now();
    let audited =
        audit_single_entry(entry, &unreachable_client(), &sources, &DoiCache::new()).await;
    assert!(started.elapsed() < std::time::Duration::from_secs(30));

    match &audited.status {
        AuditStatus::Unverified { reason } => assert_eq!(reason, DOI_UNREACHABLE_REASON),
        other => panic!("network failure must not be classified as hallucination: {other:?}"),
    }
    assert_eq!(
        audited.entry.fields.get("doi").map(|s| s.as_str()),
        Some(DEAD_DOI),
        "doi must stay intact when doi.org cannot be reached"
    );
    assert!(!audited.entry.fields.contains_key("doi_wrong"));
    assert!(audited.banner.is_none());
}

#[tokio::test]
async fn test_audit_manual_entry_unreachable_doi_stays_manual() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let mut entry = fake_entry_with_doi("manual-offline");
    entry
        .fields
        .insert("dider_audit".to_string(), "MANUAL".to_string());
    let audited = audit_single_entry(entry, &unreachable_client(), &[], &DoiCache::new()).await;
    assert!(matches!(
        &audited.status,
        AuditStatus::Verified { source, .. } if source == "manual"
    ));
    assert_eq!(
        audited.entry.fields.get("doi").map(|s| s.as_str()),
        Some(DEAD_DOI)
    );
}

#[test]
fn test_describe_doi_failure_carries_real_status() {
    assert_eq!(describe_doi_failure(Some(404)), "HTTP 404 on doi.org");
    assert_eq!(describe_doi_failure(Some(410)), "HTTP 410 on doi.org");
    assert_eq!(describe_doi_failure(None), "malformed DOI syntax");
}

#[tokio::test]
async fn test_audit_hallucinated_doi_moved_to_doi_wrong() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let entry = fake_entry_with_doi("fake2026");
    let client = unreachable_client();
    let sources = vec!["dblp".to_string()];
    let audited = audit_single_entry(entry, &client, &sources, &cache_with_dead_doi().await).await;

    match &audited.status {
        AuditStatus::Hallucination(HallucinationReason::FabricatedDOI { status_code, .. }) => {
            assert_eq!(
                *status_code,
                Some(404),
                "definitive 404 must be reported as such"
            );
        }
        other => panic!("expected FabricatedDOI, got {other:?}"),
    }
    assert!(
        !audited.entry.fields.contains_key("doi"),
        "Invalid DOI must be removed from doi field"
    );
    assert_eq!(
        audited.entry.fields.get("doi_wrong").map(|s| s.as_str()),
        Some(DEAD_DOI),
        "Invalid DOI must be preserved under doi_wrong field"
    );
}

#[tokio::test]
async fn test_audit_deletes_doi_url_when_doi_is_hallucinated() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let mut entry = fake_entry_with_doi("fake2026_url");
    entry.fields.insert(
        "url".to_string(),
        "https://doi.org/10.1234/completely_fake_or_dead_doi".to_string(),
    );

    let client = unreachable_client();
    let sources = vec!["dblp".to_string()];
    let audited = audit_single_entry(entry, &client, &sources, &cache_with_dead_doi().await).await;

    assert!(matches!(audited.status, AuditStatus::Hallucination(_)));
    assert!(
        !audited.entry.fields.contains_key("doi"),
        "Invalid DOI must be removed from doi field"
    );
    assert_eq!(
        audited.entry.fields.get("doi_wrong").map(|s| s.as_str()),
        Some("10.1234/completely_fake_or_dead_doi"),
        "Invalid DOI must be preserved under doi_wrong field"
    );
    assert!(
        !audited.entry.fields.contains_key("url"),
        "URL that is just a DOI link must be deleted when DOI is wrong"
    );
}

#[tokio::test]
async fn test_audit_preserves_non_doi_url_when_doi_is_hallucinated() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let mut entry = fake_entry_with_doi("fake2026_non_doi_url");
    entry.fields.insert(
        "url".to_string(),
        "https://example.com/mypaper.pdf".to_string(),
    );

    let client = unreachable_client();
    let sources = vec!["dblp".to_string()];
    let audited = audit_single_entry(entry, &client, &sources, &cache_with_dead_doi().await).await;

    assert!(matches!(audited.status, AuditStatus::Hallucination(_)));
    assert_eq!(
        audited.entry.fields.get("url").map(|s| s.as_str()),
        Some("https://example.com/mypaper.pdf"),
        "Non-DOI URL must be preserved when DOI is wrong"
    );
}

#[tokio::test]
async fn test_audit_deletes_doi_url_when_url_alone_has_wrong_doi() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let mut entry = BibEntry::new("fake2026_url_alone", "article");
    entry.fields.insert(
        "title".to_string(),
        "Xyzabc123 Nonexistent Fictional Random Query Qqqzzz 888777".to_string(),
    );
    entry
        .fields
        .insert("author".to_string(), "Zzznonexistent Author".to_string());
    entry.fields.insert(
        "url".to_string(),
        "https://doi.org/10.1234/completely_fake_or_dead_doi".to_string(),
    );

    let client = unreachable_client();
    let sources = vec!["dblp".to_string()];
    let audited = audit_single_entry(entry, &client, &sources, &cache_with_dead_doi().await).await;

    assert!(matches!(audited.status, AuditStatus::Hallucination(_)));
    assert_eq!(
        audited.entry.fields.get("doi_wrong").map(|s| s.as_str()),
        Some(DEAD_DOI),
        "Invalid DOI from URL must be recorded in doi_wrong"
    );
    assert!(
        !audited.entry.fields.contains_key("url"),
        "DOI link in url field must be deleted when the DOI is wrong"
    );
}

#[test]
fn test_cleanup_audit_entry_fields_variations() {
    // 1. Verified with fixed_doi -> old wrong DOI moved to doi_wrong, DOI link deleted
    let mut e1 = BibEntry::new("k1", "article");
    e1.fields
        .insert("doi".to_string(), "10.1234/old".to_string());
    e1.fields
        .insert("url".to_string(), "https://doi.org/10.1234/old".to_string());
    let s1 = AuditStatus::Verified {
        source: "crossref".to_string(),
        resolved_title: "Title".to_string(),
        fixed_doi: Some("10.5555/new".to_string()),
    };
    cleanup_audit_entry_fields(&mut e1, &s1, Some("10.1234/old"));
    assert_eq!(
        e1.fields.get("doi").map(|s| s.as_str()),
        Some("10.5555/new")
    );
    assert_eq!(
        e1.fields.get("doi_wrong").map(|s| s.as_str()),
        Some("10.1234/old")
    );
    assert!(!e1.fields.contains_key("url"));

    // 2. Verified with matching DOI -> URL preserved
    let mut e2 = BibEntry::new("k2", "article");
    e2.fields
        .insert("doi".to_string(), "10.1145/good".to_string());
    e2.fields.insert(
        "url".to_string(),
        "https://doi.org/10.1145/good".to_string(),
    );
    let s2 = AuditStatus::Verified {
        source: "doi".to_string(),
        resolved_title: "Title".to_string(),
        fixed_doi: None,
    };
    cleanup_audit_entry_fields(&mut e2, &s2, Some("10.1145/good"));
    assert_eq!(
        e2.fields.get("doi").map(|s| s.as_str()),
        Some("10.1145/good")
    );
    assert_eq!(
        e2.fields.get("url").map(|s| s.as_str()),
        Some("https://doi.org/10.1145/good")
    );

    // 3. Verified with mismatching DOI in URL -> URL deleted
    let mut e3 = BibEntry::new("k3", "article");
    e3.fields
        .insert("doi".to_string(), "10.1145/good".to_string());
    e3.fields.insert(
        "url".to_string(),
        "https://doi.org/10.9999/mismatched".to_string(),
    );
    cleanup_audit_entry_fields(&mut e3, &s2, Some("10.9999/mismatched"));
    assert_eq!(
        e3.fields.get("doi").map(|s| s.as_str()),
        Some("10.1145/good")
    );
    assert!(!e3.fields.contains_key("url"));

    // 4. Hallucination with non-DOI URL -> URL preserved
    let mut e4 = BibEntry::new("k4", "article");
    e4.fields
        .insert("doi".to_string(), "10.1234/fake".to_string());
    e4.fields.insert(
        "url".to_string(),
        "https://arxiv.org/abs/1234.5678".to_string(),
    );
    let s4 = AuditStatus::Hallucination(HallucinationReason::FabricatedDOI {
        doi: "10.1234/fake".to_string(),
        status_code: Some(404),
    });
    cleanup_audit_entry_fields(&mut e4, &s4, None);
    assert_eq!(
        e4.fields.get("doi_wrong").map(|s| s.as_str()),
        Some("10.1234/fake")
    );
    assert_eq!(
        e4.fields.get("url").map(|s| s.as_str()),
        Some("https://arxiv.org/abs/1234.5678")
    );
}

#[tokio::test]
async fn test_audit_doi_same_work_despite_case_latex_accents_and_initials() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    // Krivošija (registry) vs Krivosija (bib), LaTeX accents/case in the
    // title, and initials-only given names: the same work, must verify.
    let mut entry = BibEntry::new("krivosija2020", "inproceedings");
    entry.fields.insert(
        "title".to_string(),
        r"{Krivosija's} {\'S}pectral bounds on graphs".to_string(),
    );
    entry
        .fields
        .insert("author".to_string(), "Amer Krivosija".to_string());
    entry
        .fields
        .insert("doi".to_string(), "10.1000/krivo".to_string());
    entry
        .fields
        .insert("crossref".to_string(), "proc2020".to_string());
    let cache = cache_with_resolved_doi(
        "10.1000/krivo",
        "Krivošija's Spectral Bounds on Graphs",
        "A. Krivošija",
    )
    .await;
    let audited = audit_single_entry(entry, &unreachable_client(), &[], &cache).await;
    assert!(
        matches!(audited.status, AuditStatus::Verified { .. }),
        "{:?}",
        audited.status
    );
    assert_eq!(
        audited.entry.fields.get("doi").map(|s| s.as_str()),
        Some("10.1000/krivo")
    );
    assert!(!audited.entry.fields.contains_key("doi_wrong"));
    assert_eq!(
        audited.entry.fields.get("crossref").map(|s| s.as_str()),
        Some("proc2020"),
        "crossref children keep their crossref field"
    );
}

#[tokio::test]
async fn test_audit_doi_without_title_is_unverified_not_hallucination() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    // No cited title: nothing to disagree with the resolved record, so the
    // DOI must be left alone (unverified), never demoted to doi_wrong.
    let mut entry = BibEntry::new("notitle2020", "article");
    entry
        .fields
        .insert("author".to_string(), "Jane Doe".to_string());
    entry
        .fields
        .insert("doi".to_string(), "10.1000/notitle".to_string());
    let cache = cache_with_resolved_doi("10.1000/notitle", "Some Real Title", "Jane Doe").await;
    let audited = audit_single_entry(entry, &unreachable_client(), &[], &cache).await;
    assert!(
        matches!(&audited.status, AuditStatus::Unverified { reason } if reason == INSUFFICIENT_EVIDENCE_REASON),
        "{:?}",
        audited.status
    );
    assert_eq!(
        audited.entry.fields.get("doi").map(|s| s.as_str()),
        Some("10.1000/notitle")
    );
    assert!(!audited.entry.fields.contains_key("doi_wrong"));
    assert!(audited.banner.is_none());
}

#[tokio::test]
async fn test_audit_doi_resolving_without_title_is_unverified_not_hallucination() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let mut entry = BibEntry::new("resolvednotitle", "article");
    entry
        .fields
        .insert("title".to_string(), "Cited Title".to_string());
    entry
        .fields
        .insert("author".to_string(), "Jane Doe".to_string());
    entry
        .fields
        .insert("doi".to_string(), "10.1000/blank".to_string());
    let cache = cache_with_resolved_doi("10.1000/blank", "", "Jane Doe").await;
    let audited = audit_single_entry(entry, &unreachable_client(), &[], &cache).await;
    assert!(
        matches!(&audited.status, AuditStatus::Unverified { reason } if reason == INSUFFICIENT_EVIDENCE_REASON),
        "{:?}",
        audited.status
    );
    assert!(audited.entry.fields.contains_key("doi"));
    assert!(!audited.entry.fields.contains_key("doi_wrong"));
}

#[tokio::test]
async fn test_audit_rerun_keeps_fabricated_doi_hallucination() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    // Output of a first audit: the dead DOI lives only in doi_wrong. The
    // second run must reproduce the hallucination verdict (idempotent),
    // not decay into a generic unverified via title consensus.
    let mut entry = fake_entry_with_doi("fake2026");
    entry.fields.remove("doi");
    entry
        .fields
        .insert("doi_wrong".to_string(), DEAD_DOI.to_string());
    entry.fields.insert(
        "dider_audit".to_string(),
        "HALLUCINATION: FABRICATED_DOI (HTTP 404 on doi.org)".to_string(),
    );
    let audited = audit_single_entry(
        entry,
        &unreachable_client(),
        &["dblp".to_string()],
        &cache_with_dead_doi().await,
    )
    .await;
    assert!(
        matches!(
            &audited.status,
            AuditStatus::Hallucination(HallucinationReason::FabricatedDOI { .. })
        ),
        "{:?}",
        audited.status
    );
    assert_eq!(
        audited.entry.fields.get("doi_wrong").map(|s| s.as_str()),
        Some(DEAD_DOI)
    );
    assert!(!audited.entry.fields.contains_key("doi"));
    assert!(audited.banner.is_some(), "hallucination banner regenerated");
}

#[tokio::test]
async fn test_audit_rerun_keeps_semantic_mismatch_hallucination() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let mut entry = BibEntry::new("swap2020", "article");
    entry
        .fields
        .insert("title".to_string(), "Cited Quantum Widgets".to_string());
    entry
        .fields
        .insert("author".to_string(), "Jane Doe".to_string());
    entry
        .fields
        .insert("doi_wrong".to_string(), "10.1000/swap".to_string());
    let cache =
        cache_with_resolved_doi("10.1000/swap", "Completely Unrelated Botany", "John Smith").await;
    let audited = audit_single_entry(entry, &unreachable_client(), &[], &cache).await;
    assert!(
        matches!(
            &audited.status,
            AuditStatus::Hallucination(HallucinationReason::SemanticMismatch { .. })
        ),
        "{:?}",
        audited.status
    );
    assert_eq!(
        audited.entry.fields.get("doi_wrong").map(|s| s.as_str()),
        Some("10.1000/swap")
    );
    assert!(audited.banner.is_some());
}

#[tokio::test]
async fn test_audit_manual_entry_with_demoted_doi_is_still_checked() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let mut entry = fake_entry_with_doi("manual-demoted");
    entry.fields.remove("doi");
    entry
        .fields
        .insert("doi_wrong".to_string(), DEAD_DOI.to_string());
    entry
        .fields
        .insert("dider_audit".to_string(), "MANUAL".to_string());
    let audited = audit_single_entry(
        entry,
        &unreachable_client(),
        &[],
        &cache_with_dead_doi().await,
    )
    .await;
    assert!(
        matches!(audited.status, AuditStatus::Hallucination(_)),
        "{:?}",
        audited.status
    );
}

#[tokio::test]
#[ignore = "design_question: the DOI of the journal version on the conference-\
            version entry (same title/authors, different year/venue) currently \
            verifies. Nothing in `audit -H` or the guide documents version \
            handling for identifiers; consensus rejects year gaps > 2."]
async fn design_question_doi_year_or_version_mismatch() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let mut entry = BibEntry::new("conf2010", "inproceedings");
    entry
        .fields
        .insert("title".to_string(), "Exact Same Title".to_string());
    entry
        .fields
        .insert("author".to_string(), "Jane Doe".to_string());
    entry.fields.insert("year".to_string(), "2010".to_string());
    entry
        .fields
        .insert("booktitle".to_string(), "Proc. Widgets 2010".to_string());
    entry
        .fields
        .insert("doi".to_string(), "10.1000/journal-version".to_string());
    let cache =
        cache_with_resolved_doi("10.1000/journal-version", "Exact Same Title", "Jane Doe").await;
    let audited = audit_single_entry(entry, &unreachable_client(), &[], &cache).await;
    assert!(
        matches!(audited.status, AuditStatus::Hallucination(_)),
        "desired: a far-off year/version is reported, got {:?}",
        audited.status
    );
}

#[tokio::test]
#[ignore = "design_question: identical title but zero author overlap currently \
            verifies the DOI (author mismatch only vetoes below sim 0.85, and \
            an existing retraction-marker test relies on that). Should disjoint \
            authors alone block identifier verification?"]
async fn design_question_doi_exact_title_disjoint_authors() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let mut entry = BibEntry::new("doe2020", "article");
    entry
        .fields
        .insert("title".to_string(), "Exact Same Title".to_string());
    entry
        .fields
        .insert("author".to_string(), "Jane Doe".to_string());
    entry
        .fields
        .insert("doi".to_string(), "10.1000/same-title".to_string());
    let cache =
        cache_with_resolved_doi("10.1000/same-title", "Exact Same Title", "John Smith").await;
    let audited = audit_single_entry(entry, &unreachable_client(), &[], &cache).await;
    assert!(
        matches!(audited.status, AuditStatus::Hallucination(_)),
        "desired: disjoint authors are reported, got {:?}",
        audited.status
    );
}
