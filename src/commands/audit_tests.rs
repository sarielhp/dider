use super::*;
use crate::resolvers::crossref_updates::{UpdateKind, UpdateNotice, UpdateRelation};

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

#[tokio::test]
async fn test_audit_missing_file_is_error() {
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

#[test]
fn test_audit_dry_run_conflicts_with_output() {
    use clap::Parser;

    #[derive(Parser, Debug)]
    struct AuditWrapper {
        #[command(flatten)]
        args: AuditArgs,
    }

    assert!(AuditWrapper::try_parse_from(["audit", "a.bib", "-c", "-o", "x.bib"]).is_err());
    assert!(AuditWrapper::try_parse_from(["audit", "a.bib", "-c"]).is_ok());
    assert!(AuditWrapper::try_parse_from(["audit", "a.bib", "-o", "x.bib"]).is_ok());
}

#[test]
fn test_audit_format_block_reuses_shortcuts_and_macros() {
    let mut entry = BibEntry::new("knuth1974", "article");
    entry
        .fields
        .insert("author".to_string(), "Donald E. Knuth".to_string());
    entry
        .fields
        .insert("title".to_string(), "Structured Programming".to_string());
    entry
        .fields
        .insert("journal".to_string(), "CACM".to_string());
    entry
        .fields
        .insert("timestamp".to_string(), "2024-01-01".to_string());

    let mut shortcuts = ShortcutRegistry::default();
    shortcuts.parse_content("@string{CACM = {Communications of the ACM}}\n");

    let macros = vec![("CACM".to_string(), "Communications of the ACM".to_string())];
    let item = AuditedItem {
        entry,
        status: AuditStatus::Unverified {
            reason: "x".to_string(),
        },
        banner: None,
        updates: UpdateCheck::default(),
    };
    let formatted = output::format_block("TEST BLOCK", &[&item], &macros, &shortcuts, true);

    assert!(formatted.contains("%% dider-audit: TEST BLOCK"));
    assert!(formatted.contains("journal"));
    assert!(formatted.contains("= CACM"));
    assert!(!formatted.contains("timestamp"));
}

#[test]
fn test_audit_args_no_visible_check_alias() {
    use clap::CommandFactory;

    #[derive(clap::Parser, Debug)]
    struct AuditWrapper {
        #[command(flatten)]
        args: AuditArgs,
    }

    let mut cmd = AuditWrapper::command();
    let help = cmd.render_help().to_string();
    assert!(help.contains("--dry-run"), "help must contain --dry-run");
    assert!(
        !help.contains("--check"),
        "help must not advertise --check as a visible alias"
    );
}

#[test]
fn test_format_hallucination_banner_escapes_newlines() {
    let mut entry = BibEntry::new("test_key", "article");
    entry.fields.insert(
        "title".to_string(),
        "Injected Title\n}\n\n@string{bad = {injection}}\n".to_string(),
    );
    entry
        .fields
        .insert("author".to_string(), "Malicious\r\nAuthor".to_string());

    let reason = HallucinationReason::SemanticMismatch {
        identifier: "10.1234/test\nbreakout".to_string(),
        cited_title: "Cited\nTitle".to_string(),
        resolved_title: "Resolved\nTitle".to_string(),
        resolved_venue: Some("Venue\nBreakout".to_string()),
    };

    let banner = format_hallucination_banner(&reason, &entry);
    for line in banner.lines() {
        assert!(
            line.starts_with('%'),
            "Every non-empty line of comment banner must start with '%', got: {line:?}"
        );
    }
    assert!(!banner.contains("\n}\n"));
    assert!(!banner.contains("\n@string"));

    let reason_doi = HallucinationReason::FabricatedDOI {
        doi: "10.1234/fake\n}\n@article{pwned,".to_string(),
        status_code: Some(404),
    };
    let banner_doi = format_hallucination_banner(&reason_doi, &entry);
    for line in banner_doi.lines() {
        assert!(
            line.starts_with('%'),
            "Every non-empty line of comment banner must start with '%', got: {line:?}"
        );
    }
    assert!(!banner_doi.contains("\n@article"));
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

fn audited(key: &str, status: AuditStatus) -> AuditedItem {
    let mut entry = BibEntry::new(key, "article");
    entry
        .fields
        .insert("title".to_string(), format!("Title {key}"));
    AuditedItem {
        entry,
        status,
        banner: None,
        updates: Default::default(),
    }
}

#[test]
fn test_audit_json_report_shape_for_every_status() {
    let items = vec![
        audited(
            "ok",
            AuditStatus::Verified {
                source: "doi".to_string(),
                resolved_title: "Title ok".to_string(),
                fixed_doi: Some("10.1/x".to_string()),
            },
        ),
        audited(
            "old",
            AuditStatus::Unverified {
                reason: "HISTORICAL_INSUFFICIENT_CONSENSUS".to_string(),
            },
        ),
        audited(
            "fake",
            AuditStatus::Hallucination(HallucinationReason::FabricatedDOI {
                doi: DEAD_DOI.to_string(),
                status_code: Some(404),
            }),
        ),
        audited(
            "swap",
            AuditStatus::Hallucination(HallucinationReason::SemanticMismatch {
                identifier: "10.2/y".to_string(),
                cited_title: "Title swap".to_string(),
                resolved_title: "Other".to_string(),
                resolved_venue: None,
            }),
        ),
    ];
    let outcome = AuditOutcome {
        content: String::new(),
        items,
        dedup: crate::dedup::DedupReport::default(),
    };
    let args = json_test_args();
    let backup = Destination::InPlace {
        backup: Some(std::path::PathBuf::from("refs.bib.bak")),
    };
    let doc = report::build_json_report(&args, &outcome, &backup);
    let v = serde_json::to_value(&doc).unwrap();

    assert_eq!(v["mode"], "in_place");
    assert_eq!(v["written_to"], "refs.bib");
    assert_eq!(v["backup"], "refs.bib.bak");
    assert_eq!(v["updates_unavailable"], 0);
    let s = &v["summary"];
    assert_eq!(s["total"], 4);
    assert_eq!(s["verified"], 1);
    assert_eq!(s["historical_unverified"], 1);
    assert_eq!(s["modern_unverified"], 0);
    assert_eq!(s["hallucinations"], 2);
    assert_eq!(s["serious_notices"], 0);
    assert_eq!(s["integrity_score"], 25.0);
    assert_eq!(s["risk"], "HIGH");
    assert_eq!(
        s["verdict"],
        "Strong evidence of unvetted LLM reference generation."
    );

    let e = &v["entries"];
    assert_eq!(
        e[0],
        serde_json::json!({"key": "ok", "entry_type": "article", "title": "Title ok",
            "status": "verified", "source": "doi", "resolved_title": "Title ok",
            "fixed_doi": "10.1/x", "updates": {"check": "not_checked", "notices": []}})
    );
    assert_eq!(e[1]["status"], "unverified");
    assert_eq!(e[1]["reason"], "HISTORICAL_INSUFFICIENT_CONSENSUS");
    assert_eq!(
        e[2],
        serde_json::json!({"key": "fake", "entry_type": "article", "title": "Title fake",
            "status": "hallucination", "kind": "fabricated_doi", "doi": DEAD_DOI,
            "status_code": 404, "updates": {"check": "not_checked", "notices": []}})
    );
    assert_eq!(e[3]["kind"], "semantic_mismatch");
    assert_eq!(e[3]["identifier"], "10.2/y");
    assert!(e[3]["resolved_venue"].is_null());

    let dry = report::build_json_report(&args, &outcome, &Destination::DryRun);
    let v = serde_json::to_value(&dry).unwrap();
    assert_eq!(v["mode"], "dry_run");
    assert!(v["written_to"].is_null() && v["backup"].is_null());
}

#[test]
fn test_audit_summary_of_empty_bibliography_is_clean() {
    let summary = report::AuditSummary::from_items(&[]);
    assert_eq!(summary.total, 0);
    assert_eq!(summary.integrity_score, 100.0);
    assert_eq!(summary.risk, "LOW");
    assert_eq!(
        summary.verdict,
        "Citations appear authentic and registry-verified."
    );
    assert_eq!(summary.serious_notices, 0);
}

fn summary_notice(kind: UpdateKind) -> UpdateNotice {
    UpdateNotice {
        kind,
        relation: UpdateRelation::UpdatedBy,
        doi: Some("10.1000/notice".to_string()),
        date: Some("2020-01-01".to_string()),
        sources: vec!["publisher".to_string()],
    }
}

fn audited_verified_with_notice(kind: UpdateKind) -> AuditedItem {
    let mut item = audited(
        "noticed",
        AuditStatus::Verified {
            source: "doi".to_string(),
            resolved_title: "Title noticed".to_string(),
            fixed_doi: None,
        },
    );
    item.updates = UpdateCheck::Checked(vec![summary_notice(kind)]);
    item
}

#[test]
fn test_audit_summary_serious_notice_raises_risk_and_changes_verdict() {
    let summary =
        report::AuditSummary::from_items(&[audited_verified_with_notice(UpdateKind::Retraction)]);
    assert_eq!(summary.serious_notices, 1);
    assert_eq!(summary.integrity_score, 100.0);
    assert_eq!(summary.risk, "MEDIUM");
    assert_eq!(
        summary.verdict,
        "Citations are authentic, but some cite retracted or withdrawn work; \
         see the publisher notices section."
    );
}

#[test]
fn test_audit_summary_correction_only_notice_changes_nothing() {
    let summary =
        report::AuditSummary::from_items(&[audited_verified_with_notice(UpdateKind::Correction)]);
    assert_eq!(summary.serious_notices, 0);
    assert_eq!(summary.integrity_score, 100.0);
    assert_eq!(summary.risk, "LOW");
    assert_eq!(
        summary.verdict,
        "Citations appear authentic and registry-verified."
    );
}

#[test]
fn test_audit_summary_hallucination_with_serious_notice_stays_high() {
    let mut item = audited(
        "fake",
        AuditStatus::Hallucination(HallucinationReason::FabricatedDOI {
            doi: DEAD_DOI.to_string(),
            status_code: Some(404),
        }),
    );
    item.updates = UpdateCheck::Checked(vec![summary_notice(UpdateKind::Withdrawal)]);
    let summary = report::AuditSummary::from_items(&[item]);
    assert_eq!(summary.serious_notices, 1);
    assert_eq!(summary.risk, "HIGH");
    assert_eq!(
        summary.verdict,
        "Strong evidence of unvetted LLM reference generation."
    );
}

#[test]
fn test_audit_json_flag_parses() {
    use clap::Parser;
    #[derive(Parser)]
    struct W {
        #[command(flatten)]
        a: AuditArgs,
    }
    let w = W::try_parse_from(["t", "refs.bib", "--json", "-c"]).unwrap();
    assert!(w.a.json && w.a.dry_run);
}

#[path = "audit_updates_tests.rs"]
mod updates_tests;
