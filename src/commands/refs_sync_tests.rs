#[allow(unused_imports)]
use super::*;
#[allow(unused_imports)]
use crate::commands::refs::{CitationStatus, ResolvedCitation};
#[allow(unused_imports)]
use crate::pdf_refs_parser::{self, ParsedReference};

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

fn hand_verified_resolved(
    key: &str,
    title: &str,
    author: &str,
    year: &str,
    doi: Option<&str>,
    extra: &[(&str, &str)],
) -> ResolvedCitation {
    let mut entry = BibEntry::new(key, "article");
    entry.set_field("author", author);
    entry.set_field("title", title);
    entry.set_field("year", year);
    if let Some(doi) = doi {
        entry.set_field("doi", doi);
    }
    for (field, value) in extra {
        entry.set_field(field, value);
    }
    ResolvedCitation {
        index: 1,
        parsed: ParsedReference::default(),
        status: CitationStatus::VerifiedCanonical {
            source: "crossref".to_string(),
            resolved_title: title.to_string(),
            is_preprint: false,
            entry: Some(entry.clone()),
        },
        entry,
    }
}

fn no_enrich_sync_opts() -> SyncOptions {
    SyncOptions {
        no_enrich: true,
        no_ai: true,
        offline: true,
    }
}

#[tokio::test]
async fn sync_duplicate_doi_is_not_added_twice_and_second_run_is_noop() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let temp_dir = tempfile::tempdir().unwrap();
    let config_dir = temp_dir.path().join("config");
    std::fs::create_dir_all(&config_dir).unwrap();
    let _env_guard = crate::config::TestEnvGuard::set("DIDER_CONFIG_DIR", &config_dir);
    let main_bib = temp_dir.path().join("master.bib");
    let original = "@article{existing2020,\n  author = {John Smith},\n  title = {Quantum Graphs},\n  doi = {10.1000/qg},\n  year = {2020}\n}\n";
    std::fs::write(&main_bib, original).unwrap();
    Config::set("main_bib", &main_bib.to_string_lossy()).unwrap();
    let config = Config::load();
    let resolved = vec![hand_verified_resolved(
        "otherkey2020",
        "Quantum Graphs",
        "John Smith",
        "2020",
        Some("10.1000/QG"),
        &[("pages", "1--10")],
    )];

    sync_to_main_bib(&resolved, no_enrich_sync_opts(), &config)
        .await
        .unwrap();
    let after_first = std::fs::read_to_string(&main_bib).unwrap();
    let db = crate::parser::parse_bib(&after_first).unwrap();
    assert_eq!(db.len(), 1, "{after_first}");
    assert_eq!(
        db.get("existing2020")
            .unwrap()
            .fields
            .get("pages")
            .map(String::as_str),
        Some("1--10"),
        "the duplicate enriches the existing entry instead of adding a copy"
    );
    let bak = temp_dir.path().join("master.bib.bak");
    assert_eq!(std::fs::read_to_string(&bak).unwrap(), original);

    sync_to_main_bib(&resolved, no_enrich_sync_opts(), &config)
        .await
        .unwrap();
    assert_eq!(std::fs::read_to_string(&main_bib).unwrap(), after_first);
    assert_eq!(
        std::fs::read_to_string(&bak).unwrap(),
        original,
        "the no-op second run must not replace the one backup"
    );
}

#[tokio::test]
async fn sync_same_title_and_authors_is_not_added_twice() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let temp_dir = tempfile::tempdir().unwrap();
    let config_dir = temp_dir.path().join("config");
    std::fs::create_dir_all(&config_dir).unwrap();
    let _env_guard = crate::config::TestEnvGuard::set("DIDER_CONFIG_DIR", &config_dir);
    let main_bib = temp_dir.path().join("master.bib");
    std::fs::write(
        &main_bib,
        "@article{smith2020,\n  author = {John Smith},\n  title = {Quantum Graphs},\n  year = {2020}\n}\n",
    )
    .unwrap();
    Config::set("main_bib", &main_bib.to_string_lossy()).unwrap();
    let resolved = vec![hand_verified_resolved(
        "differentkey",
        "Quantum Graphs",
        "John Smith",
        "2020",
        None,
        &[],
    )];
    sync_to_main_bib(&resolved, no_enrich_sync_opts(), &Config::load())
        .await
        .unwrap();
    let db = crate::parser::parse_bib(&std::fs::read_to_string(&main_bib).unwrap()).unwrap();
    assert_eq!(db.len(), 1);
    assert!(db.get("smith2020").is_some());
    assert!(db.get("differentkey").is_none());
}

#[tokio::test]
async fn sync_distinct_work_with_case_variant_key_collision_is_suffixed_not_merged() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let temp_dir = tempfile::tempdir().unwrap();
    let config_dir = temp_dir.path().join("config");
    std::fs::create_dir_all(&config_dir).unwrap();
    let _env_guard = crate::config::TestEnvGuard::set("DIDER_CONFIG_DIR", &config_dir);
    let main_bib = temp_dir.path().join("master.bib");
    std::fs::write(
        &main_bib,
        "@article{smith2020,\n  author = {John Smith},\n  title = {Quantum Graphs},\n  doi = {10.1000/qg},\n  year = {2020}\n}\n",
    )
    .unwrap();
    Config::set("main_bib", &main_bib.to_string_lossy()).unwrap();
    let resolved = vec![hand_verified_resolved(
        "SMITH2020",
        "Completely Different Topology Paper",
        "Jane Doe",
        "2023",
        Some("10.1000/topo"),
        &[("pages", "5--9")],
    )];
    sync_to_main_bib(&resolved, no_enrich_sync_opts(), &Config::load())
        .await
        .unwrap();
    let content = std::fs::read_to_string(&main_bib).unwrap();
    let db = crate::parser::parse_bib(&content).unwrap();
    assert_eq!(db.len(), 2, "{content}");
    let existing = db.get("smith2020").unwrap();
    assert_eq!(
        existing.fields.get("title").map(String::as_str),
        Some("Quantum Graphs"),
        "a distinct work must not be merged into the entry whose key it collides with"
    );
    assert!(!existing.fields.contains_key("pages"));
    let added = db
        .get("SMITH2020a")
        .unwrap_or_else(|| panic!("suffixed entry expected: {content}"));
    assert_eq!(
        added.fields.get("doi").map(String::as_str),
        Some("10.1000/topo")
    );
}

#[tokio::test]
async fn sync_preserves_macros_and_order_and_writes_backup_once() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let temp_dir = tempfile::tempdir().unwrap();
    let config_dir = temp_dir.path().join("config");
    std::fs::create_dir_all(&config_dir).unwrap();
    let _env_guard = crate::config::TestEnvGuard::set("DIDER_CONFIG_DIR", &config_dir);
    let main_bib = temp_dir.path().join("master.bib");
    let original = "@string{IPL = {Inform. Process. Lett.}}\n\n\
        @string{CACM = {Commun. ACM}}\n\n\
        @article{first2001,\n  author = {A One},\n  title = {First Paper},\n  journal = IPL,\n  year = {2001}\n}\n\n\
        @article{second2002,\n  author = {B Two},\n  title = {Second Paper},\n  journal = CACM,\n  year = {2002}\n}\n";
    std::fs::write(&main_bib, original).unwrap();
    Config::set("main_bib", &main_bib.to_string_lossy()).unwrap();
    let mut novel = hand_verified_resolved(
        "novel2024",
        "Novel Paper",
        "C Three",
        "2024",
        Some("10.1000/novel"),
        &[],
    );
    novel.entry.set_field("journal", "IPL");
    let duplicate = hand_verified_resolved(
        "second2002",
        "Second Paper",
        "B Two",
        "2002",
        None,
        &[("pages", "20--30")],
    );
    let resolved = vec![novel, duplicate];
    sync_to_main_bib(&resolved, no_enrich_sync_opts(), &Config::load())
        .await
        .unwrap();
    let after_first = std::fs::read_to_string(&main_bib).unwrap();
    assert_eq!(
        after_first.matches("@string{IPL").count(),
        1,
        "{after_first}"
    );
    assert_eq!(after_first.matches("@string{CACM").count(), 1);
    let first = after_first.find("first2001").unwrap();
    let second = after_first.find("second2002").unwrap();
    let novel_pos = after_first.find("novel2024").unwrap();
    assert!(
        first < second && second < novel_pos,
        "order kept, novel appended: {after_first}"
    );
    assert!(after_first.contains("= IPL"), "{after_first}");
    let bak = temp_dir.path().join("master.bib.bak");
    assert_eq!(std::fs::read_to_string(&bak).unwrap(), original);

    sync_to_main_bib(&resolved, no_enrich_sync_opts(), &Config::load())
        .await
        .unwrap();
    assert_eq!(std::fs::read_to_string(&main_bib).unwrap(), after_first);
    assert_eq!(std::fs::read_to_string(&bak).unwrap(), original);
}

#[tokio::test]
async fn sync_noop_and_quarantined_only_write_nothing_and_no_backup() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let temp_dir = tempfile::tempdir().unwrap();
    let config_dir = temp_dir.path().join("config");
    std::fs::create_dir_all(&config_dir).unwrap();
    let _env_guard = crate::config::TestEnvGuard::set("DIDER_CONFIG_DIR", &config_dir);
    let main_bib = temp_dir.path().join("master.bib");
    let original = "@article{smith2020,\n  author = {John Smith},\n  title = {Quantum Graphs},\n  year = {2020}\n}\n";
    std::fs::write(&main_bib, original).unwrap();
    Config::set("main_bib", &main_bib.to_string_lossy()).unwrap();
    let mut unverified = hand_verified_resolved("bad", "Bad Paper", "X Y", "2020", None, &[]);
    unverified.status = CitationStatus::OfflineFallback;
    let duplicate = hand_verified_resolved(
        "smith2020",
        "Quantum Graphs",
        "John Smith",
        "2020",
        None,
        &[],
    );
    sync_to_main_bib(
        &[unverified, duplicate],
        no_enrich_sync_opts(),
        &Config::load(),
    )
    .await
    .unwrap();
    assert_eq!(std::fs::read_to_string(&main_bib).unwrap(), original);
    assert!(!temp_dir.path().join("master.bib.bak").exists());

    // Same dry behaviour when the main bibliography does not exist yet:
    // nothing is created.
    let missing = temp_dir.path().join("missing.bib");
    Config::set("main_bib", &missing.to_string_lossy()).unwrap();
    let mut unverified = hand_verified_resolved("bad", "Bad Paper", "X Y", "2020", None, &[]);
    unverified.status = CitationStatus::OfflineFallback;
    sync_to_main_bib(&[unverified], no_enrich_sync_opts(), &Config::load())
        .await
        .unwrap();
    assert!(!missing.exists());
    assert!(!temp_dir.path().join("missing.bib.bak").exists());
}

#[tokio::test]
async fn sync_parse_failure_leaves_main_unchanged_and_writes_no_backup() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let temp_dir = tempfile::tempdir().unwrap();
    let config_dir = temp_dir.path().join("config");
    std::fs::create_dir_all(&config_dir).unwrap();
    let _env_guard = crate::config::TestEnvGuard::set("DIDER_CONFIG_DIR", &config_dir);
    let main_bib = temp_dir.path().join("master.bib");
    let original = "@misc{Key}\n@article{foo,\n  title = {X},\n  year = 2000\n}\n";
    std::fs::write(&main_bib, original).unwrap();
    Config::set("main_bib", &main_bib.to_string_lossy()).unwrap();
    let resolved = vec![hand_verified_resolved(
        "novel2024",
        "Novel Paper",
        "C Three",
        "2024",
        Some("10.1000/novel"),
        &[],
    )];
    let err = sync_to_main_bib(&resolved, no_enrich_sync_opts(), &Config::load())
        .await
        .unwrap_err()
        .to_string();
    assert!(err.contains("Failed to parse main_bib"), "{err}");
    assert_eq!(std::fs::read_to_string(&main_bib).unwrap(), original);
    assert!(!temp_dir.path().join("master.bib.bak").exists());
    assert!(!temp_dir.path().join("master.bib.lock").exists());
}

#[tokio::test]
async fn apply_field_enrichment_preserves_macro_reference_markers() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let temp_dir = tempfile::tempdir().unwrap();
    let config_dir = temp_dir.path().join("config");
    std::fs::create_dir_all(&config_dir).unwrap();
    let _env_guard = crate::config::TestEnvGuard::set("DIDER_CONFIG_DIR", &config_dir);
    let mut target = BibEntry::new("k", "article");
    target.set_field("title", "Some Paper");
    let mut canonical = BibEntry::new("k2", "article");
    canonical.set_macro_field("journal", "CUSTOMVENUE");
    assert!(apply_field_enrichment(&mut target, &canonical));
    assert!(target.is_macro_reference("journal"));
    let mut db = BibDatabase::new();
    db.insert(target);
    let formatted = formatter::format_bibliography(&db);
    assert!(formatted.contains("= CUSTOMVENUE"), "{formatted}");
    assert!(!formatted.contains("{CUSTOMVENUE}"), "{formatted}");
}

#[tokio::test]
async fn sync_single_entry_with_empty_key_generates_a_key() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let mut db = BibDatabase::new();
    let mut index = crate::merger::MergeIndex::build(&db);
    let mut used_keys = HashSet::new();
    let resolved = hand_verified_resolved(
        "",
        "Quantum Graphs",
        "John Smith",
        "2020",
        Some("10.1000/qg"),
        &[],
    );
    let outcome = sync_single_entry_to_db(
        &resolved,
        &mut db,
        &mut index,
        &mut used_keys,
        no_enrich_sync_opts(),
        &Config::default(),
    )
    .await;
    assert!(matches!(outcome, SyncEntryOutcome::Added));
    assert_eq!(db.entries[0].key, "s-qg-20");
    assert!(used_keys.contains("s-qg-20"));
}
