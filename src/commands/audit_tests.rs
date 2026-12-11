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

#[test]
fn test_audit_in_place_safety_net() {
    let temp_dir = tempfile::tempdir().unwrap();
    let bib_path = temp_dir.path().join("test.bib");
    let initial_content = "@article{test, author={Test Author}, title={Test Title}}\n";
    std::fs::write(&bib_path, initial_content).unwrap();

    let modified_content = "@article{test, author={Test Author}, title={Test Title}, note={mod}}\n";
    let bak = crate::fs_utils::backup_before_rewrite(&bib_path, modified_content.as_bytes());
    assert!(bak.unwrap().is_some());
    let bak_path = bib_path.with_extension("bib.bak");
    assert_eq!(std::fs::read_to_string(&bak_path).unwrap(), initial_content);
    std::fs::write(&bib_path, modified_content).unwrap();

    // The next rewrite refreshes the backup to the state just before it, so
    // `dider undo` reverts the most recent run.
    let bak2 = crate::fs_utils::backup_before_rewrite(&bib_path, b"@misc{x}\n").unwrap();
    assert!(bak2.is_some());
    assert_eq!(
        std::fs::read_to_string(&bak_path).unwrap(),
        modified_content,
        "the backup must hold the state before the latest rewrite"
    );
}

fn audit_args(file: &std::path::Path, output: Option<String>) -> AuditArgs {
    AuditArgs {
        file: file.to_string_lossy().to_string(),
        dry_run: false,
        reset: false,
        output,
        no_backup: false,
        keep_junk_fields: false,
        threads: 1,
        sources: Some("dblp".to_string()),
        json: false,
    }
}

fn json_test_args() -> AuditArgs {
    AuditArgs {
        file: "refs.bib".to_string(),
        dry_run: false,
        reset: false,
        output: None,
        no_backup: false,
        keep_junk_fields: false,
        threads: 1,
        sources: None,
        json: true,
    }
}

#[tokio::test]
async fn test_audit_missing_file_is_error() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let missing = std::path::Path::new("/nonexistent/nope.bib");
    let err = run(audit_args(missing, None))
        .await
        .unwrap_err()
        .to_string();
    assert!(
        err.contains("file not found: /nonexistent/nope.bib"),
        "{err}"
    );
}

#[tokio::test]
async fn test_audit_output_creates_missing_parent_directory() {
    let _lock = crate::config::TEST_ENV_MUTEX.lock().await;
    let cfg_dir = tempfile::tempdir().unwrap();
    let _env = crate::config::TestEnvGuard::set("DIDER_CONFIG_DIR", cfg_dir.path());
    let temp = tempfile::tempdir().unwrap();
    let bib = temp.path().join("empty.bib");
    std::fs::write(&bib, "").unwrap();
    let out = temp.path().join("sub/dir/out.bib");
    run(audit_args(&bib, Some(out.to_string_lossy().to_string())))
        .await
        .unwrap();
    assert!(out.exists(), "-o must create missing parent directories");
    assert_eq!(std::fs::read_to_string(&bib).unwrap(), "");
}

#[tokio::test]
async fn test_audit_output_to_existing_directory_fails_without_writing() {
    let _lock = crate::config::TEST_ENV_MUTEX.lock().await;
    let cfg_dir = tempfile::tempdir().unwrap();
    let _env = crate::config::TestEnvGuard::set("DIDER_CONFIG_DIR", cfg_dir.path());
    let temp = tempfile::tempdir().unwrap();
    let bib = temp.path().join("empty.bib");
    std::fs::write(&bib, "").unwrap();
    let out_dir = temp.path().join("outdir.bib");
    std::fs::create_dir(&out_dir).unwrap();
    let res = run(audit_args(
        &bib,
        Some(out_dir.to_string_lossy().to_string()),
    ))
    .await;
    assert!(res.is_err());
    assert!(out_dir.is_dir());
    assert_eq!(std::fs::read_to_string(&bib).unwrap(), "");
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

#[test]
fn test_clean_content_for_reset() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let content = r"
% =============================================================================
% 1. VERIFIED ENTRIES (Ready for production use) (1)
% =============================================================================
@article{vaswani2017,
  author = {Vaswani, Ashish},
  title = {Attention Is All You Need},
  year = {2017},
  doi_wrong = {10.1000/182},
  dider_audit = {VERIFIED},
  dider_en = {2026-09-16}
}
";
    let cleaned = clean_content_for_reset(content, false).unwrap();
    assert!(!cleaned.contains("dider_audit"));
    assert!(!cleaned.contains("dider_en"));
    assert!(!cleaned.contains("doi_wrong"));
    assert!(cleaned.contains("10.1000/182"));
    assert!(cleaned.contains("Attention Is All You Need"));
    assert!(
        !cleaned.contains("% ==="),
        "reset must drop dider-generated section headers"
    );
}

#[test]
fn test_is_dider_generated_comment_predicate() {
    for generated in [
        "% =============================================================================",
        "% 1. VERIFIED & CANONICAL ENTRIES (3)",
        "% 1. VERIFIED ENTRIES (Ready for production use) (2)",
        "% 3. UNVERIFIED / UNINDEXED ENTRIES (Needs manual review) (1)",
        "%% dider-audit: [HALLUCINATION: FABRICATED DOI]",
        "%% dider-audit: Cited: \"Fake\" by Nobody",
    ] {
        assert!(is_dider_generated_comment(generated), "{generated}");
    }
    for user in [
        "% My personal bibliography",
        "% TODO: check 1. VERIFIED claims",
        "% === notes ===",
        "@comment{keep me}",
        "% Resolved: nothing (user note)",
        "% ==== my geometry section ====",
        "% Action: ask Boris about the page numbers",
        "% Resolved with coauthor by email",
        "% Cited: \"a famous quote\"",
        "% !!!!",
        "% DOI 10.1/x returned twice in my notes",
        "% 1. VERIFIED by hand (3)",
        "% 2. HISTORICAL notes on Euler (1)",
        "% [HALLUCINATION: FABRICATED DOI]",
    ] {
        assert!(!is_dider_generated_comment(user), "{user}");
    }
    let banner = format_hallucination_banner(
        &HallucinationReason::FabricatedDOI {
            doi: "10.1234/fake".to_string(),
            status_code: Some(404),
        },
        &BibEntry::new("k", "article"),
    );
    assert!(is_dider_generated_comment(&banner));
}

fn partition_twice_fixture() -> (Vec<AuditedItem>, ShortcutRegistry) {
    let mut good = BibEntry::new("good2020", "article");
    good.fields
        .insert("title".to_string(), "A Verified Paper".to_string());
    good.fields
        .insert("doi".to_string(), "10.1000/good".to_string());
    let mut fake = BibEntry::new("fake2021", "article");
    fake.fields
        .insert("title".to_string(), "A Fabricated Paper".to_string());
    fake.fields
        .insert("doi_wrong".to_string(), "10.1234/fake".to_string());
    let reason = HallucinationReason::FabricatedDOI {
        doi: "10.1234/fake".to_string(),
        status_code: Some(404),
    };
    let banner = format_hallucination_banner(&reason, &fake);
    let items = vec![
        AuditedItem {
            entry: good,
            status: AuditStatus::Verified {
                source: "doi".to_string(),
                resolved_title: "A Verified Paper".to_string(),
                fixed_doi: None,
            },
            banner: None,
            updates: UpdateCheck::default(),
        },
        AuditedItem {
            entry: fake,
            status: AuditStatus::Hallucination(reason),
            banner: Some(banner),
            updates: UpdateCheck::default(),
        },
    ];
    (items, ShortcutRegistry::default())
}

#[test]
fn test_partition_is_idempotent_and_preserves_user_comments() {
    // `fix_and_parse` loads shortcuts/main bib from the global config.
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let (items, shortcuts) = partition_twice_fixture();
    let mut db = BibDatabase::new();
    db.comments.push("% My personal bibliography".to_string());
    db.macros
        .push(("CACM".to_string(), "Communications of the ACM".to_string()));
    db.preambles.push("\\newcommand{\\noop}[1]{}".to_string());

    let first = partition_and_format_bibliography(&items, &shortcuts, true, &mut db);
    let (mut reparsed, _) = crate::commands::fix::fix_and_parse(&first, true).unwrap();
    let second = partition_and_format_bibliography(&items, &shortcuts, true, &mut reparsed);

    assert_eq!(first, second, "re-auditing must reproduce identical output");
    assert_eq!(
        second
            .matches("%% dider-audit: 1. VERIFIED & CANONICAL ENTRIES (1)")
            .count(),
        1
    );
    assert_eq!(
        second
            .matches("%% dider-audit: [HALLUCINATION: FABRICATED DOI]")
            .count(),
        1
    );
    assert_eq!(second.matches("% My personal bibliography").count(), 1);
    assert!(second.contains("@string{CACM"));
    assert!(second.contains("@preamble{"));
    let preamble_pos = second.find("@preamble{").unwrap();
    let string_pos = second.find("@string{").unwrap();
    assert!(preamble_pos < string_pos, "formatter order must be kept");

    let reset = clean_content_for_reset(&second, false).unwrap();
    assert!(!reset.lines().any(|l| l.starts_with("% ===")));
    assert!(!reset.contains("% [HALLUCINATION"));
    assert!(!reset.contains(AUDIT_COMMENT_SENTINEL));
    assert!(reset.contains("% My personal bibliography"));
}

const USER_COMMENTS_LIKE_AUDIT_OUTPUT: [&str; 7] = [
    "% ==== my geometry section ====",
    "% Action: ask Boris about the page numbers",
    "% Resolved with coauthor by email",
    "% Cited: \"a famous quote\"",
    "% !!!!",
    "% [HALLUCINATION: FABRICATED DOI]",
    "% 1. VERIFIED by hand (3)",
];

#[test]
fn test_audit_keeps_user_comments_resembling_generated_lines() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let (items, shortcuts) = partition_twice_fixture();
    let mut db = BibDatabase::new();
    for c in USER_COMMENTS_LIKE_AUDIT_OUTPUT {
        db.comments.push(c.to_string());
    }
    let first = partition_and_format_bibliography(&items, &shortcuts, true, &mut db);
    let (mut reparsed, _) = crate::commands::fix::fix_and_parse(&first, true).unwrap();
    let second = partition_and_format_bibliography(&items, &shortcuts, true, &mut reparsed);
    let reset = clean_content_for_reset(&second, false).unwrap();
    for out in [&first, &second, &reset] {
        for c in USER_COMMENTS_LIKE_AUDIT_OUTPUT {
            assert_eq!(out.lines().filter(|l| l.trim() == c).count(), 1, "{c}");
        }
    }
    assert_eq!(first, second, "re-auditing must reproduce identical output");
    assert_eq!(second.matches("1. VERIFIED & CANONICAL").count(), 1);
    assert!(!reset.contains(AUDIT_COMMENT_SENTINEL));
}

#[test]
fn test_reset_drops_exact_legacy_audit_output_only() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let legacy = "% =============================================================================\n\
% 4. SUSPECT / PROVEN HALLUCINATIONS (Action required) (1)\n\
% =============================================================================\n\
% !!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!\n\
% [HALLUCINATION: FABRICATED DOI]\n\
% Cited: \"Fake\" by Nobody\n\
% DOI 10.1234/fake returned HTTP 404 on doi.org.\n\
% Action: Remove or replace the invalid DOI.\n\
% !!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!\n\
% Action: ask Boris\n\
@article{fake, title = {Fake}, year = {2020}}\n";
    let reset = clean_content_for_reset(legacy, false).unwrap();
    assert!(!reset.contains("% ===="), "{reset}");
    assert!(!reset.contains("SUSPECT"), "{reset}");
    assert!(!reset.contains("HALLUCINATION"), "{reset}");
    assert!(!reset.contains("returned HTTP 404"), "{reset}");
    assert!(reset.contains("% Action: ask Boris"), "{reset}");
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
    }];
    let args = AuditArgs {
        file: "x.bib".to_string(),
        dry_run: true,
        reset: false,
        output: None,
        no_backup: true,
        keep_junk_fields: false,
        threads: 1,
        sources: Some("dblp".to_string()),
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

#[test]
fn test_output_targets_input_predicate() {
    let temp_dir = tempfile::tempdir().unwrap();
    let input = temp_dir.path().join("refs.bib");
    std::fs::write(&input, "").unwrap();
    assert!(output_targets_input(&input, &input));
    assert!(
        output_targets_input(&temp_dir.path().join("./refs.bib"), &input),
        "relative ./ spelling of the same file"
    );
    assert!(!output_targets_input(
        &temp_dir.path().join("other.bib"),
        &input
    ));
    assert!(!output_targets_input(
        &temp_dir.path().join("missing/refs.bib"),
        &input
    ));
}

#[tokio::test]
async fn test_audit_string_only_and_empty_files_are_stable() {
    let _lock = crate::config::TEST_ENV_MUTEX.lock().await;
    let cfg_dir = tempfile::tempdir().unwrap();
    let _env = crate::config::TestEnvGuard::set("DIDER_CONFIG_DIR", cfg_dir.path());

    let temp = tempfile::tempdir().unwrap();
    let bib = temp.path().join("strings.bib");
    std::fs::write(&bib, "@string{CACM = {Communications of the ACM}}\n").unwrap();
    run(audit_args(&bib, None)).await.unwrap();
    let first = std::fs::read_to_string(&bib).unwrap();
    assert!(first.contains("@string{CACM"), "{first}");
    run(audit_args(&bib, None)).await.unwrap();
    assert_eq!(std::fs::read_to_string(&bib).unwrap(), first);

    let empty = temp.path().join("empty.bib");
    std::fs::write(&empty, "").unwrap();
    run(audit_args(&empty, None)).await.unwrap();
    let first = std::fs::read_to_string(&empty).unwrap();
    run(audit_args(&empty, None)).await.unwrap();
    assert_eq!(std::fs::read_to_string(&empty).unwrap(), first);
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
async fn test_audit_malformed_doi_rerun_is_byte_idempotent() {
    let _lock = crate::config::TEST_ENV_MUTEX.lock().await;
    let cfg_dir = tempfile::tempdir().unwrap();
    let _env = crate::config::TestEnvGuard::set("DIDER_CONFIG_DIR", cfg_dir.path());
    let temp = tempfile::tempdir().unwrap();
    let bib = temp.path().join("fake.bib");
    let original = "@article{fake, author={Zzznobody, A.}, title={Nonexistent Widgets Zzz}, year={2020}, doi={not-a-doi}}\n";
    std::fs::write(&bib, original).unwrap();
    let mut args = audit_args(&bib, None);
    args.no_backup = true;
    args.sources = Some(String::new());
    run(args.clone()).await.unwrap();
    let first = std::fs::read_to_string(&bib).unwrap();
    assert!(first.contains("[HALLUCINATION: FABRICATED DOI]"), "{first}");
    assert!(first.contains("doi_wrong"), "{first}");
    assert!(!first.contains("doi ="), "{first}");
    run(args).await.unwrap();
    let second = std::fs::read_to_string(&bib).unwrap();
    assert_eq!(second, first, "second audit must not change a byte");
    assert_eq!(second.matches("[HALLUCINATION: FABRICATED DOI]").count(), 1);
}

#[tokio::test]
async fn test_audit_dry_run_leaves_file_and_backup_untouched() {
    let _lock = crate::config::TEST_ENV_MUTEX.lock().await;
    let cfg_dir = tempfile::tempdir().unwrap();
    let _env = crate::config::TestEnvGuard::set("DIDER_CONFIG_DIR", cfg_dir.path());
    let temp = tempfile::tempdir().unwrap();
    let bib = temp.path().join("strings.bib");
    let original = "@string{CACM = {Communications of the ACM}}\n";
    std::fs::write(&bib, original).unwrap();
    let mut args = audit_args(&bib, None);
    args.dry_run = true;
    run(args).await.unwrap();
    assert_eq!(std::fs::read_to_string(&bib).unwrap(), original);
    assert!(!bib.with_extension("bib.bak").exists());
}

#[test]
fn test_reset_with_fixed_doi_drops_doi_wrong_and_keeps_doi() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let content = "@article{k, title={T}, author={A}, doi={10.1000/new}, doi_wrong={10.1000/old}, dider_audit={VERIFIED}, dider_en={2026-01-01}, dider_update={RETRACTION for:10.1000/new}, note={keep me}}\n";
    let cleaned = clean_content_for_reset(content, false).unwrap();
    assert!(cleaned.contains("10.1000/new"), "{cleaned}");
    assert!(!cleaned.contains("10.1000/old"), "{cleaned}");
    assert!(!cleaned.contains("doi_wrong"), "{cleaned}");
    assert!(!cleaned.contains("dider_audit"), "{cleaned}");
    assert!(!cleaned.contains("dider_update"), "{cleaned}");
    assert!(
        cleaned.contains("keep me"),
        "user fields survive: {cleaned}"
    );
}

#[tokio::test]
#[ignore = "design_question: when both a DOI and an arXiv eprint are declared, \
            audit verifies only the DOI. Should a bogus eprint next to a good \
            DOI quarantine the entry (and which identifier is demoted)?"]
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
}

#[tokio::test]
#[ignore = "design_question: a MANUAL entry's eprint is never checked (only its \
            DOI is). Should the manual guardrail extend to arXiv IDs?"]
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

#[test]
#[ignore = "design_question: triage sections can place a crossref parent before \
            its child (parent verified in section 1, child quarantined in \
            section 4), while `bibfile fix` moves crossref targets last. \
            Should audit keep crossref families together or ordered?"]
fn design_question_crossref_parent_after_child_in_output() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let mut parent = BibEntry::new("proc2020", "proceedings");
    parent
        .fields
        .insert("title".to_string(), "Proc Foo".to_string());
    let mut child = BibEntry::new("child2020", "inproceedings");
    child
        .fields
        .insert("title".to_string(), "Child".to_string());
    child
        .fields
        .insert("crossref".to_string(), "proc2020".to_string());
    let items = vec![
        AuditedItem {
            entry: parent,
            status: AuditStatus::Verified {
                source: "doi".to_string(),
                resolved_title: "Proc Foo".to_string(),
                fixed_doi: None,
            },
            banner: None,
            updates: UpdateCheck::default(),
        },
        AuditedItem {
            entry: child,
            status: AuditStatus::Hallucination(HallucinationReason::FabricatedDOI {
                doi: "10.1/x".to_string(),
                status_code: Some(404),
            }),
            banner: None,
            updates: UpdateCheck::default(),
        },
    ];
    let mut db = BibDatabase::new();
    let out =
        partition_and_format_bibliography(&items, &ShortcutRegistry::default(), true, &mut db);
    let child_pos = out.find("child2020").expect("child present");
    let parent_pos = out.find("proc2020").expect("parent present");
    assert!(
        child_pos < parent_pos,
        "desired: crossref child before its target\n{out}"
    );
}

#[tokio::test]
#[ignore = "design_question: a completed audit exits 0 even with hallucinations; \
            only the JSON sameness is documented (unlike preflight, which \
            documents a non-zero FAIL status). Should hallucinations fail?"]
async fn design_question_audit_exits_nonzero_on_hallucination() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let cfg_dir = tempfile::tempdir().unwrap();
    let _env = crate::config::TestEnvGuard::set("DIDER_CONFIG_DIR", cfg_dir.path());
    let temp = tempfile::tempdir().unwrap();
    let bib = temp.path().join("fake.bib");
    std::fs::write(
        &bib,
        "@article{fake, author={A}, title={Fake Title Zzz}, doi={not-a-doi}}\n",
    )
    .unwrap();
    let mut args = audit_args(&bib, None);
    args.sources = Some(String::new());
    assert!(
        run(args).await.is_err(),
        "desired: hallucinations produce a non-zero exit status"
    );
}

#[path = "audit_report_tests.rs"]
mod report_tests;

#[path = "audit_updates_tests.rs"]
mod updates_tests;
