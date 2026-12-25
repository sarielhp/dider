//! Whole-file `audit` runs: output targets, backups, dry runs and
//! file-level idempotence.
//! Child module of `commands::audit::tests`; shared helpers live there.

use super::super::*;
use super::audit_args;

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
    args.providers = Some(String::new());
    assert!(run(args.clone()).await.is_err());
    let first = std::fs::read_to_string(&bib).unwrap();
    assert!(first.contains("[HALLUCINATION: FABRICATED DOI]"), "{first}");
    assert!(first.contains("doi_wrong"), "{first}");
    assert!(!first.contains("doi ="), "{first}");
    assert!(run(args).await.is_err());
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
    args.in_place = false;
    run(args).await.unwrap();
    assert_eq!(std::fs::read_to_string(&bib).unwrap(), original);
    assert!(!bib.with_extension("bib.bak").exists());
}

#[tokio::test]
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
    args.providers = Some(String::new());
    assert!(
        run(args).await.is_err(),
        "desired: hallucinations produce a non-zero exit status"
    );
}

#[tokio::test]
async fn test_already_audited_in_place_skips_rewrite_and_reset_reaudits() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let cfg_dir = tempfile::tempdir().unwrap();
    let _env = crate::config::TestEnvGuard::set("DIDER_CONFIG_DIR", cfg_dir.path());
    let temp = tempfile::tempdir().unwrap();
    let bib = temp.path().join("paper.bib");

    // Seed an already-audited file whose DOI is invalid; without --reset it is
    // reused cleanly (no rewrite, no .bak), and with --reset it is stripped and
    // re-audited as a hallucination.
    let mut entry = BibEntry::new("stale2024", "article");
    entry
        .fields
        .insert("author".to_string(), "Jane Doe".to_string());
    entry
        .fields
        .insert("title".to_string(), "Stale Audited Entry".to_string());
    entry.fields.insert("year".to_string(), "2024".to_string());
    entry
        .fields
        .insert("doi".to_string(), "not-a-doi".to_string());
    entry
        .fields
        .insert("dider_audit".to_string(), "VERIFIED".to_string());
    entry
        .fields
        .insert("dider_en".to_string(), "2025-01-01".to_string());
    let item = AuditedItem {
        entry,
        status: AuditStatus::Verified {
            source: "doi".to_string(),
            resolved_title: "Stale Audited Entry".to_string(),
            fixed_doi: None,
        },
        banner: None,
        updates: UpdateCheck::default(),
        cached_audit: true,
    };
    let mut db = BibDatabase::new();
    let initial =
        partition_and_format_bibliography(&[item], &ShortcutRegistry::default(), false, &mut db);
    std::fs::write(&bib, &initial).unwrap();

    let mut args = audit_args(&bib, None);
    args.providers = Some(String::new());
    run(args.clone()).await.unwrap();
    assert_eq!(std::fs::read_to_string(&bib).unwrap(), initial);
    assert!(
        !bib.with_extension("bib.bak").exists(),
        "already-audited -i run must not create .bak"
    );

    args.reset = true;
    assert!(
        run(args).await.is_err(),
        "--reset must strip dider_audit and catch the invalid DOI"
    );
    let after = std::fs::read_to_string(&bib).unwrap();
    assert!(after.contains("HALLUCINATION: FABRICATED DOI"), "{after}");
    assert!(after.contains("doi_wrong"), "{after}");
}

#[tokio::test]
async fn test_audit_saves_cached_report_and_detects_staleness() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let cache_dir = dir.path().join("reports");
    let _cache_env = crate::config::TestEnvGuard::set("DIDER_REPORT_CACHE_DIR", &cache_dir);

    let bib = dir.path().join("refs.bib");
    std::fs::write(
        &bib,
        "@article{a, author={A}, title={T}, journal={J}, year={2020}, dider_audit={MANUAL}}\n",
    )
    .unwrap();
    let mut args = audit_args(&bib, None);
    args.providers = Some("none".to_string());
    run(args).await.unwrap();

    let loaded = crate::report_cache::load_report("clean_audit", &bib).unwrap();
    assert!(loaded.is_fresh());
    assert_eq!(
        loaded.report.status,
        crate::report_cache::ReportStatus::Passed
    );
    assert!(
        loaded.report.headline.starts_with("PASSED"),
        "{}",
        loaded.report.headline
    );

    std::fs::write(
        &bib,
        "@article{a, author={A}, title={Changed}, journal={J}, year={2020}, dider_audit={MANUAL}}\n",
    )
    .unwrap();
    let stale = crate::report_cache::load_report("clean_audit", &bib).unwrap();
    assert!(!stale.is_fresh());
    assert_eq!(stale.stale_files, vec!["refs.bib"]);
}
