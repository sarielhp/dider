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
    args.in_place = false;
    run(args).await.unwrap();
    assert_eq!(std::fs::read_to_string(&bib).unwrap(), original);
    assert!(!bib.with_extension("bib.bak").exists());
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
    args.providers = Some(String::new());
    assert!(
        run(args).await.is_err(),
        "desired: hallucinations produce a non-zero exit status"
    );
}
