#[allow(unused_imports)]
use super::*;
#[allow(unused_imports)]
use crate::commands::refs::{CitationStatus, ResolvedCitation};
#[allow(unused_imports)]
use crate::pdf_refs_parser::ParsedReference;

fn build_test_sync_citations() -> Vec<ResolvedCitation> {
    let mut novel_entry = BibEntry::new("novel_key_2024", "article");
    novel_entry
        .fields
        .insert("title".to_string(), "Novel Verified Paper".to_string());
    novel_entry
        .fields
        .insert("doi".to_string(), "10.1000/novel".to_string());
    let novel_res = ResolvedCitation {
        index: 1,
        parsed: ParsedReference::default(),
        status: CitationStatus::VerifiedCanonical {
            source: "test".to_string(),
            resolved_title: "Novel Verified Paper".to_string(),
            is_preprint: false,
            entry: Some(novel_entry.clone()),
        },
        entry: novel_entry,
    };

    let mut unverified_entry = BibEntry::new("UNVERIFIED-bad_ocr", "misc");
    unverified_entry
        .fields
        .insert("title".to_string(), "Corrupted Scanned Note".to_string());
    unverified_entry.fields.insert(
        "dider_note".to_string(),
        "Unverified reference: \"Corrupted Scanned Note\"".to_string(),
    );
    let unverified_res = ResolvedCitation {
        index: 2,
        parsed: ParsedReference::default(),
        status: CitationStatus::OfflineFallback,
        entry: unverified_entry,
    };

    let mut upgraded_entry = BibEntry::new("old_unverified_key", "article");
    upgraded_entry
        .fields
        .insert("title".to_string(), "Existing Paper Title".to_string());
    upgraded_entry
        .fields
        .insert("doi".to_string(), "10.1000/existing_doi".to_string());
    upgraded_entry
        .fields
        .insert("pages".to_string(), "1-10".to_string());
    let upgraded_res = ResolvedCitation {
        index: 3,
        parsed: ParsedReference::default(),
        status: CitationStatus::VerifiedCanonical {
            source: "test".to_string(),
            resolved_title: "Existing Paper Title".to_string(),
            is_preprint: false,
            entry: Some(upgraded_entry.clone()),
        },
        entry: upgraded_entry,
    };

    vec![novel_res, unverified_res, upgraded_res]
}

#[tokio::test]
async fn test_sync_to_main_bib_novel_and_quarantine_unverified() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let temp_dir = tempfile::tempdir().unwrap();
    let config_dir = temp_dir.path().join("config");
    std::fs::create_dir_all(&config_dir).unwrap();
    let _env_guard = crate::config::TestEnvGuard::set("DIDER_CONFIG_DIR", &config_dir);

    let main_bib = temp_dir.path().join("master.bib");

    let initial_content = "@article{old_unverified_key,\n  title = {Existing Paper Title},\n  keywords = {unverified}\n}\n";
    std::fs::write(&main_bib, initial_content).unwrap();

    Config::set("main_bib", &main_bib.to_string_lossy()).unwrap();
    let config = Config::load();

    let resolved = build_test_sync_citations();
    let opts = SyncOptions {
        no_enrich: true,
        no_ai: false,
        offline: false,
    };
    sync_to_main_bib(&resolved, opts, &config).await.unwrap();

    let updated_content = std::fs::read_to_string(&main_bib).unwrap();
    let updated_db = crate::parser::parse_bib(&updated_content).unwrap();

    assert!(updated_db.get("novel_key_2024").is_some());
    assert!(updated_db.get("UNVERIFIED-bad_ocr").is_none());
    let upgraded = updated_db.get("old_unverified_key").unwrap();
    assert_eq!(
        upgraded.fields.get("doi").map(|s| s.as_str()),
        Some("10.1000/existing_doi")
    );
    assert_eq!(
        upgraded.fields.get("pages").map(|s| s.as_str()),
        Some("1-10")
    );
    assert!(
        !upgraded
            .fields
            .get("keywords")
            .is_some_and(|k| k.contains("unverified"))
    );
}

#[tokio::test]
async fn test_sync_to_main_bib_offline_writes_entries_without_enrichment_stamp() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let temp_dir = tempfile::tempdir().unwrap();
    let config_dir = temp_dir.path().join("config");
    std::fs::create_dir_all(&config_dir).unwrap();
    let _env_guard = crate::config::TestEnvGuard::set("DIDER_CONFIG_DIR", &config_dir);

    let main_bib = temp_dir.path().join("master.bib");
    Config::set("main_bib", &main_bib.to_string_lossy()).unwrap();
    let config = Config {
        auto_enrich: true,
        mark_enriched: true,
        ..Config::load()
    };

    let resolved = build_test_sync_citations();
    let opts = SyncOptions {
        no_enrich: false,
        no_ai: true,
        offline: true,
    };
    let started = std::time::Instant::now();
    sync_to_main_bib(&resolved, opts, &config).await.unwrap();
    assert!(started.elapsed() < std::time::Duration::from_secs(30));

    let db = crate::parser::parse_bib(&std::fs::read_to_string(&main_bib).unwrap()).unwrap();
    let novel = db.get("novel_key_2024").expect("verified entry synced");
    assert!(
        !novel.fields.contains_key(crate::enricher::ENRICHED_FIELD),
        "offline sync must not stamp dider_en"
    );
    assert!(db.get("UNVERIFIED-bad_ocr").is_none());
}

#[tokio::test]
async fn test_sync_single_entry_incremental_index() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let mut db = BibDatabase::new();
    let mut index = crate::merger::MergeIndex::build(&db);
    let mut used_keys = HashSet::new();
    let config = Config::default();

    let mut entry1 = BibEntry::new("smith2020", "article");
    entry1
        .fields
        .insert("title".to_string(), "Randomized Algorithms".to_string());
    let res1 = ResolvedCitation {
        index: 1,
        parsed: pdf_refs_parser::parse_reference("[1] J. Smith, Randomized Algorithms, 2020."),
        status: CitationStatus::VerifiedCanonical {
            source: "crossref".to_string(),
            resolved_title: "Randomized Algorithms".to_string(),
            is_preprint: false,
            entry: Some(entry1.clone()),
        },
        entry: entry1.clone(),
    };

    let opts = SyncOptions {
        no_enrich: true,
        no_ai: true,
        offline: false,
    };
    let outcome1 =
        sync_single_entry_to_db(&res1, &mut db, &mut index, &mut used_keys, opts, &config).await;
    assert!(matches!(outcome1, SyncEntryOutcome::Added));
    assert!(db.get("smith2020").is_some());
    assert!(used_keys.contains("smith2020"));

    let mut entry2 = BibEntry::new("different_key", "article");
    entry2
        .fields
        .insert("title".to_string(), "Randomized Algorithms".to_string());
    let res2 = ResolvedCitation {
        index: 2,
        parsed: pdf_refs_parser::parse_reference("[2] J. Smith, Randomized Algorithms, 2020."),
        status: CitationStatus::VerifiedCanonical {
            source: "crossref".to_string(),
            resolved_title: "Randomized Algorithms".to_string(),
            is_preprint: false,
            entry: Some(entry2.clone()),
        },
        entry: entry2,
    };
    let outcome2 =
        sync_single_entry_to_db(&res2, &mut db, &mut index, &mut used_keys, opts, &config).await;
    assert!(matches!(outcome2, SyncEntryOutcome::Unchanged));
    assert_eq!(db.len(), 1);
}

#[tokio::test]
async fn test_sync_to_main_bib_creates_missing_parent_and_refuses_directory() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let temp_dir = tempfile::tempdir().unwrap();
    let config_dir = temp_dir.path().join("config");
    std::fs::create_dir_all(&config_dir).unwrap();
    let _env_guard = crate::config::TestEnvGuard::set("DIDER_CONFIG_DIR", &config_dir);
    let resolved = build_test_sync_citations();
    let opts = SyncOptions {
        no_enrich: true,
        no_ai: true,
        offline: true,
    };

    // A main_bib in a missing directory is created (with its directory).
    let main_bib = temp_dir.path().join("sub/dir/master.bib");
    Config::set("main_bib", &main_bib.to_string_lossy()).unwrap();
    sync_to_main_bib(&resolved, opts, &Config::load())
        .await
        .unwrap();
    assert!(main_bib.exists());

    // A main_bib that is a directory fails and is left intact.
    let main_dir = temp_dir.path().join("maindir.bib");
    std::fs::create_dir(&main_dir).unwrap();
    Config::set("main_bib", &main_dir.to_string_lossy()).unwrap();
    let res = sync_to_main_bib(&resolved, opts, &Config::load()).await;
    assert!(res.is_err());
    assert!(main_dir.is_dir());
    assert!(!temp_dir.path().join("maindir.bib.lock").exists());
}

/// Restores the process working directory on drop (under `TEST_ENV_MUTEX`).
struct CwdGuard(std::path::PathBuf);

impl CwdGuard {
    fn enter(dir: &std::path::Path) -> Self {
        let original = std::env::current_dir().unwrap();
        std::env::set_current_dir(dir).unwrap();
        Self(original)
    }
}

impl Drop for CwdGuard {
    fn drop(&mut self) {
        let _ = std::env::set_current_dir(&self.0);
    }
}

#[tokio::test]
async fn test_sync_to_main_bib_under_nocfg_says_so_clearly() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let temp_dir = tempfile::tempdir().unwrap();
    let config_dir = temp_dir.path().join("config");
    std::fs::create_dir_all(&config_dir).unwrap();
    let work = tempfile::tempdir().unwrap();
    let _env_guard = crate::config::TestEnvGuard::set("DIDER_CONFIG_DIR", &config_dir);
    let _cwd = CwdGuard::enter(work.path());
    let _nocfg = crate::config::TestNocfgGuard::set(true);
    let opts = SyncOptions {
        no_enrich: true,
        no_ai: true,
        offline: true,
    };
    let err = sync_to_main_bib(&[], opts, &Config::default())
        .await
        .unwrap_err()
        .to_string();
    assert!(err.contains("--nocfg ignores main_bib"), "{err}");
    assert!(err.contains("remove --nocfg"), "{err}");
}
