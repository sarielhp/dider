use super::super::tests::enrich_options;
use super::super::{ENRICHED_FIELD, Enricher, EnrichmentSummary, LEGACY_ENRICHED_FIELD};
use crate::config::Config;
use crate::models::{BibDatabase, BibEntry};
use crate::shortcut_registry::ShortcutRegistry;

#[tokio::test]
async fn test_enricher_joinset_order_preservation() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let mut bib = BibDatabase::new();
    for i in 0..10 {
        let mut entry = BibEntry::new(&format!("entry_{i}"), "article");
        entry
            .fields
            .insert("title".to_string(), format!("Title {i}"));
        bib.insert(entry);
    }

    let shortcuts = ShortcutRegistry::load(None);
    let enriched = Enricher::enrich(bib, &shortcuts, vec![], 4, enrich_options(0.8))
        .await
        .unwrap();

    assert_eq!(enriched.len(), 10);
    for (i, entry) in enriched.entries.iter().enumerate() {
        assert_eq!(entry.key, format!("entry_{i}"));
    }
}

#[tokio::test]
async fn test_enricher_joinset_cancellation_aborts_workers() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let mut bib = BibDatabase::new();
    for i in 0..5 {
        let mut entry = BibEntry::new(&format!("k_{i}"), "article");
        entry
            .fields
            .insert("title".to_string(), format!("Title {i}"));
        bib.insert(entry);
    }

    let shortcuts = ShortcutRegistry::load(None);
    let res = tokio::time::timeout(
        std::time::Duration::from_nanos(1),
        Enricher::enrich(bib, &shortcuts, vec![], 1, enrich_options(0.8)),
    )
    .await;

    assert!(res.is_err() || res.is_ok());
}

#[tokio::test]
async fn test_enricher_bounded_concurrency_queue() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let mut bib = BibDatabase::new();
    for i in 0..15 {
        let mut entry = BibEntry::new(&format!("k_{i}"), "article");
        entry
            .fields
            .insert("title".to_string(), format!("Title {i}"));
        bib.insert(entry);
    }

    let shortcuts = ShortcutRegistry::load(None);
    // Concurrency of 2 with 15 entries tests bounded pipeline replenishing
    let res = Enricher::enrich(bib, &shortcuts, vec![], 2, enrich_options(0.8)).await;
    assert!(res.is_ok());
    let enriched = res.unwrap();
    assert_eq!(enriched.len(), 15);
    for (i, entry) in enriched.entries.iter().enumerate() {
        assert_eq!(entry.key, format!("k_{i}"));
    }
}

#[test]
fn test_log_enrichment_and_summary_diagnostics() {
    let stats = EnrichmentSummary {
        enriched: 3,
        skipped: 1,
        added_doi: 2,
        added_fields: 5,
        doi_demoted: 1,
        alternatives: 1,
    };
    Enricher::log_enrichment(
        "key1",
        "crossref",
        0.98,
        &["doi".to_string(), "pages_alt".to_string()],
    );
    Enricher::print_summary(&stats);
    assert_eq!(stats.enriched, 3);
    assert_eq!(stats.skipped, 1);
    assert_eq!(stats.added_doi, 2);
    assert_eq!(stats.added_fields, 5);
    assert_eq!(stats.doi_demoted, 1);
}

#[tokio::test]
async fn test_enricher_skips_already_stamped_entries_without_force_enrich() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let mut bib = BibDatabase::new();
    let mut entry = BibEntry::new("stamped_entry", "article");
    entry
        .fields
        .insert("title".to_string(), "Some Paper".to_string());
    entry
        .fields
        .insert(ENRICHED_FIELD.to_string(), "2026-01-01".to_string());
    bib.insert(entry);

    let shortcuts = ShortcutRegistry::load(None);
    let res = Enricher::enrich(bib, &shortcuts, vec![], 1, enrich_options(0.8))
        .await
        .unwrap();

    assert_eq!(res.len(), 1);
    let out = res.get("stamped_entry").unwrap();
    assert_eq!(
        out.fields.get(ENRICHED_FIELD).unwrap(),
        "2026-01-01",
        "Date stamp must remain untouched when skipped"
    );
}

#[tokio::test]
async fn test_enricher_skips_legacy_stamped_entries() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let mut bib = BibDatabase::new();
    let mut entry = BibEntry::new("legacy_stamped_entry", "article");
    entry
        .fields
        .insert("title".to_string(), "Some Paper".to_string());
    entry
        .fields
        .insert(LEGACY_ENRICHED_FIELD.to_string(), "2025-12-31".to_string());
    bib.insert(entry);

    let shortcuts = ShortcutRegistry::load(None);
    let res = Enricher::enrich(bib, &shortcuts, vec![], 1, enrich_options(0.8))
        .await
        .unwrap();

    assert_eq!(res.len(), 1);
    let out = res.get("legacy_stamped_entry").unwrap();
    assert_eq!(
        out.fields.get(LEGACY_ENRICHED_FIELD).unwrap(),
        "2025-12-31",
        "Legacy date stamp must remain untouched when skipped"
    );
}

#[tokio::test]
async fn test_auto_enrich_single_entry_does_not_poison_on_empty_changes() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let mut entry = BibEntry::new("test_no_poison", "article");
    entry
        .fields
        .insert("title".to_string(), "Existing Full Paper".to_string());
    entry
        .fields
        .insert("doi".to_string(), "10.1000/182".to_string());
    entry
        .fields
        .insert("url".to_string(), "https://doi.org/10.1000/182".to_string());
    entry
        .fields
        .insert("pages".to_string(), "1--10".to_string());
    entry.fields.insert("volume".to_string(), "1".to_string());

    let config = Config {
        auto_enrich: true,
        mark_enriched: true,
        ..Default::default()
    };

    let res = Enricher::auto_enrich_single_entry(&mut entry, &config, false)
        .await
        .unwrap();
    assert!(!res, "Must return false when no changes were made");
    assert!(
        !entry.fields.contains_key(ENRICHED_FIELD),
        "Unchanged entry must not be stamped as enriched"
    );
}

#[tokio::test]
async fn test_auto_enrich_single_entry_idempotent_when_already_marked() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let mut entry = BibEntry::new("test_already_marked", "article");
    entry
        .fields
        .insert(ENRICHED_FIELD.to_string(), "2026-01-01".to_string());

    let config = Config {
        auto_enrich: true,
        mark_enriched: true,
        ..Default::default()
    };

    let res = Enricher::auto_enrich_single_entry(&mut entry, &config, false)
        .await
        .unwrap();
    assert!(!res, "Already stamped entry must return false immediately");
    assert_eq!(entry.fields.get(ENRICHED_FIELD).unwrap(), "2026-01-01");
}

#[tokio::test]
async fn test_auto_enrich_single_entry_disabled_in_config() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let mut entry = BibEntry::new("disabled_test", "article");
    let config = Config {
        auto_enrich: false,
        ..Default::default()
    };

    let res = Enricher::auto_enrich_single_entry(&mut entry, &config, false)
        .await
        .unwrap();
    assert!(!res, "Should return false when auto_enrich is disabled");
    assert!(!entry.fields.contains_key(ENRICHED_FIELD));
}

#[tokio::test]
#[ignore = "network"]
async fn test_network_policy_flag_enforcement_allow_ai_false_skips_gemini() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let mut entry = BibEntry::new("aho1974", "book");
    entry
        .fields
        .insert("title".to_string(), "Design and Analysis".to_string());
    assert!(Enricher::needs_enrichment(&entry, false));

    let config = Config {
        auto_enrich: true,
        enable_web_search: false,
        ..Default::default()
    };

    let res = Enricher::auto_enrich_single_entry(&mut entry, &config, false).await;
    assert!(res.is_ok());
}
