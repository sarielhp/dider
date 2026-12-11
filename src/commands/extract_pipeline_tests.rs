//! `bibfile extract` pipeline tests: pruning, compilation passes,
//! embedded-bibliography conversion and backup/rollback. Child module of
//! `commands::extract::tests`; shared helpers live there.

use super::super::*;
use super::{SAMPLE_EMBEDDED_TEX, setup_test_config_and_bib};
use crate::config::TEST_ENV_MUTEX as TEST_MUTEX;

#[tokio::test]
async fn test_prune_discards_uncited_and_writes_bak() {
    let _guard = TEST_MUTEX.lock().await;
    let temp_dir = tempfile::tempdir().unwrap();
    let target_bib = temp_dir.path().join("target.bib");
    let target_content = "@article{cited, author = {Author A}, title = {Cited}, year = {2020}}\n\n@article{uncited, author = {Author B}, title = {Uncited}, year = {2020}}\n";
    std::fs::write(&target_bib, target_content).unwrap();

    let tex_file = temp_dir.path().join("paper.tex");
    std::fs::write(
        &tex_file,
        "\\documentclass{article}\\begin{document}\\cite{cited}\\end{document}",
    )
    .unwrap();

    let (_main_bib, _cfg, _env_guard) = setup_test_config_and_bib(
        temp_dir.path(),
        "@article{cited, author = {Author A}, title = {Cited}, year = {2020}}\n",
    );

    let res = run_bibfile_extract(
        &tex_file.to_string_lossy(),
        &[],
        Some(&target_bib.to_string_lossy()),
        true,
        true,
        false,
        true,
    )
    .await;
    assert!(res.is_ok(), "Extraction failed: {:?}", res.err());

    assert!(
        !temp_dir.path().join("target.bak").exists(),
        "legacy <stem>.bak name must not be used"
    );
    let bak_file = temp_dir.path().join("target.bib.bak");
    assert!(bak_file.exists(), "target.bib.bak should exist");
    let bak_content = std::fs::read_to_string(&bak_file).unwrap();
    assert!(bak_content.contains("@article{uncited"));
    assert!(bak_content.contains("@article{cited"));

    let pruned_content = std::fs::read_to_string(&target_bib).unwrap();
    assert!(pruned_content.contains("@article{cited"));
    assert!(!pruned_content.contains("@article{uncited"));
}

#[tokio::test]
async fn test_prune_safety_guardrail_refuses_main_bib() {
    let _guard = TEST_MUTEX.lock().await;
    let temp_dir = tempfile::tempdir().unwrap();
    let main_content = "@article{key1, author = {Author A}, title = {Title}, year = {2020}}\n";
    let (main_bib, _cfg, _env_guard) = setup_test_config_and_bib(temp_dir.path(), main_content);

    let tex_file = temp_dir.path().join("paper.tex");
    std::fs::write(
        &tex_file,
        "\\documentclass{article}\\begin{document}\\cite{key1}\\end{document}",
    )
    .unwrap();

    // Refuse when explicit -o points to main_bib
    let res = run_bibfile_extract(
        &tex_file.to_string_lossy(),
        &[],
        Some(&main_bib.to_string_lossy()),
        true,
        true,
        false,
        true,
    )
    .await;
    assert!(res.is_err());
    assert!(
        res.unwrap_err()
            .to_string()
            .contains("Refusing to prune main bibliography")
    );

    // Refuse when --global is used with --prune
    let res_global = run_bibfile_extract(
        &tex_file.to_string_lossy(),
        &[],
        None,
        true,
        true,
        true,
        true,
    )
    .await;
    assert!(res_global.is_err());
    assert!(
        res_global
            .unwrap_err()
            .to_string()
            .contains("Refusing to prune main bibliography")
    );

    // Verify main_bib was not modified
    let content = std::fs::read_to_string(&main_bib).unwrap();
    assert_eq!(content, main_content);
}

#[tokio::test]
async fn test_default_non_prune_mode_preserves_existing_uncited_entries() {
    let _guard = TEST_MUTEX.lock().await;
    let temp_dir = tempfile::tempdir().unwrap();
    let target_bib = temp_dir.path().join("target.bib");
    let initial_target =
        "@article{existing_uncited, author = {Author A}, title = {Old Uncited}, year = {2019}}\n";
    std::fs::write(&target_bib, initial_target).unwrap();

    let (_main_bib, _cfg, _env_guard) = setup_test_config_and_bib(
        temp_dir.path(),
        "@article{newly_cited, author = {Author B}, title = {Newly Cited}, year = {2020}}\n",
    );

    let tex_file = temp_dir.path().join("paper.tex");
    std::fs::write(
        &tex_file,
        "\\documentclass{article}\\begin{document}\\cite{newly_cited}\\end{document}",
    )
    .unwrap();

    let res = run_bibfile_extract(
        &tex_file.to_string_lossy(),
        &[],
        Some(&target_bib.to_string_lossy()),
        false,
        true,
        false,
        true,
    )
    .await;
    assert!(res.is_ok(), "Extraction failed: {:?}", res.err());

    // Adding entries is an in-place rewrite too: the pre-run state is the
    // undo backup.
    let bak_file = temp_dir.path().join("target.bib.bak");
    assert_eq!(std::fs::read_to_string(&bak_file).unwrap(), initial_target);

    let content = std::fs::read_to_string(&target_bib).unwrap();
    assert!(content.contains("@article{existing_uncited"));
    assert!(content.contains("@article{newly_cited"));
}

#[tokio::test]
async fn test_no_compile_updates_bib_without_running_latexmk() {
    let _guard = TEST_MUTEX.lock().await;
    let temp_dir = tempfile::tempdir().unwrap();
    let (_main_bib, _cfg, _env_guard) = setup_test_config_and_bib(
        temp_dir.path(),
        "@article{key1, author = {Author A}, title = {Title}, year = {2020}}\n",
    );

    let tex_file = temp_dir.path().join("paper.tex");
    std::fs::write(
        &tex_file,
        "\\documentclass{article}\\begin{document}\\cite{key1}\\end{document}",
    )
    .unwrap();

    let res = run_bibfile_extract(
        &tex_file.to_string_lossy(),
        &[],
        None,
        false,
        true,
        false,
        true,
    )
    .await;
    assert!(res.is_ok(), "Extraction failed: {:?}", res.err());

    let target_bib = temp_dir.path().join("paper.bib");
    assert!(target_bib.exists());
    let content = std::fs::read_to_string(&target_bib).unwrap();
    assert!(content.contains("@article{key1"));

    assert!(!temp_dir.path().join("paper.pdf").exists());
    assert!(!temp_dir.path().join("paper.aux").exists());
    assert!(!temp_dir.path().join("paper.log").exists());
}

#[tokio::test]
async fn test_extract_auto_enrich_and_no_enrich() {
    let _guard = TEST_MUTEX.lock().await;
    let temp_dir = tempfile::tempdir().unwrap();
    let (_main_bib, _cfg, _env_guard) = setup_test_config_and_bib(
        temp_dir.path(),
        "@article{key1, author = {Author A}, title = {Title}, year = {2020}, doi = {10.1234/test}, url = {https://example.com}, pages = {1--2}, volume = {1}}\n",
    );

    let tex_file = temp_dir.path().join("doc.tex");
    std::fs::write(
        &tex_file,
        "\\documentclass{article}\\begin{document}\\cite{key1}\\end{document}",
    )
    .unwrap();

    let target_bib = temp_dir.path().join("doc.bib");

    // 1. With no_enrich = false -> auto-enrich runs, doesn't poison on empty changes
    let res = run_bibfile_extract(
        &tex_file.to_string_lossy(),
        &[],
        Some(&target_bib.to_string_lossy()),
        false,
        true,
        false,
        false,
    )
    .await;
    assert!(res.is_ok());
    let content = std::fs::read_to_string(&target_bib).unwrap();
    assert!(!content.contains(crate::enricher::ENRICHED_FIELD));

    // 2. With no_enrich = true on new target -> entry is not stamped
    let target_bib2 = temp_dir.path().join("doc2.bib");
    let res2 = run_bibfile_extract(
        &tex_file.to_string_lossy(),
        &[],
        Some(&target_bib2.to_string_lossy()),
        false,
        true,
        false,
        true,
    )
    .await;
    assert!(res2.is_ok());
    let content2 = std::fs::read_to_string(&target_bib2).unwrap();
    assert!(!content2.contains(crate::enricher::ENRICHED_FIELD));
}

#[test]
fn test_extract_rollback_restores_target_and_leaves_backup_alone() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let temp_dir = tempfile::tempdir().unwrap();
    let target_bib = temp_dir.path().join("out.bib");
    let bak_path = temp_dir.path().join("out.bib.bak");
    let original = "@article{keepme,\n  title = {Must Not Be Lost}\n}\n";
    std::fs::write(&target_bib, "partial").unwrap();
    std::fs::write(&bak_path, "previous undo state").unwrap();

    // A failed run restores the target; the backup was never touched by it.
    let note = rollback_target_bib(&target_bib, Some(original.as_bytes()));
    assert!(note.contains("restored to its previous state"), "{note}");
    assert_eq!(std::fs::read_to_string(&target_bib).unwrap(), original);
    assert_eq!(
        std::fs::read_to_string(&bak_path).unwrap(),
        "previous undo state"
    );

    // A target that did not exist before the run is removed again.
    let note = rollback_target_bib(&target_bib, None);
    assert!(note.contains("removed"), "{note}");
    assert!(!target_bib.exists());
    assert!(bak_path.exists());
}

#[test]
fn test_backup_run_original_records_pre_run_state_only_on_change() {
    let temp_dir = tempfile::tempdir().unwrap();
    let target = temp_dir.path().join("paper.bib");
    let bak = temp_dir.path().join("paper.bib.bak");

    // Unchanged target: an older undo state survives.
    std::fs::write(&target, "v1").unwrap();
    std::fs::write(&bak, "v0").unwrap();
    backup_run_original(&target, Some(b"v1")).unwrap();
    assert_eq!(std::fs::read_to_string(&bak).unwrap(), "v0");

    // Changed target: the backup becomes the state before this run.
    std::fs::write(&target, "v2").unwrap();
    backup_run_original(&target, Some(b"v1")).unwrap();
    assert_eq!(std::fs::read_to_string(&bak).unwrap(), "v1");

    // A target created by this run has nothing to back up.
    let fresh = temp_dir.path().join("fresh.bib");
    std::fs::write(&fresh, "new").unwrap();
    backup_run_original(&fresh, None).unwrap();
    assert!(!temp_dir.path().join("fresh.bib.bak").exists());
}

#[tokio::test]
async fn test_run_latexmk_once_async() {
    let _ = run_latexmk_once(Path::new("nonexistent_latexmk_test.tex")).await;
}

#[test]
fn test_extract_keys_from_sibling_aux_and_bcf() {
    let dir = tempfile::tempdir().unwrap();
    let tex = dir.path().join("doc.tex");
    std::fs::write(&tex, "").unwrap();
    std::fs::write(
        dir.path().join("doc.aux"),
        "\\citation{one}\n\\abx@aux@cite{0}{two}\n",
    )
    .unwrap();
    std::fs::write(
        dir.path().join("doc.bcf"),
        "<bcf:citekey>three</bcf:citekey>",
    )
    .unwrap();

    let mut keys: Vec<String> = extract_aux_and_bcf_keys(&tex).into_iter().collect();
    keys.sort();
    assert_eq!(keys, vec!["one", "three", "two"]);
}

#[test]
fn test_discover_key_files_from_recorder_in_output_dir() {
    let dir = tempfile::tempdir().unwrap();
    let tex = dir.path().join("paper.tex");
    std::fs::write(&tex, "").unwrap();

    let out_dir = dir.path().join("junk");
    std::fs::create_dir_all(&out_dir).unwrap();
    std::fs::write(out_dir.join("paper.aux"), "\\citation{alpha,beta}\n").unwrap();
    std::fs::write(
        out_dir.join("paper.bcf"),
        "<bcf:citekey>gamma</bcf:citekey>",
    )
    .unwrap();
    std::fs::write(
        out_dir.join("paper.fls"),
        format!(
            "PWD {}\nINPUT /usr/share/tex/iftex.sty\nOUTPUT junk/paper.aux\nOUTPUT junk/paper.bcf\n",
            dir.path().display()
        ),
    )
    .unwrap();

    let mut keys: Vec<String> = extract_aux_and_bcf_keys(&tex).into_iter().collect();
    keys.sort();
    assert_eq!(keys, vec!["alpha", "beta", "gamma"]);
}

#[test]
fn test_discover_key_files_falls_back_without_recorder() {
    let dir = tempfile::tempdir().unwrap();
    let tex = dir.path().join("nested.tex");
    std::fs::write(&tex, "").unwrap();

    // No .fls anywhere: discovery must still find a redirected output dir.
    let out_dir = dir.path().join("build");
    std::fs::create_dir_all(&out_dir).unwrap();
    std::fs::write(out_dir.join("nested.aux"), "\\citation{deep}\n").unwrap();

    let keys = extract_aux_and_bcf_keys(&tex);
    assert!(
        keys.contains("deep"),
        "expected to find nested .aux: {keys:?}"
    );
}

#[tokio::test]
async fn test_extract_embedded_thebibliography_offline() {
    let _guard = TEST_MUTEX.lock().await;
    let temp_dir = tempfile::tempdir().unwrap();
    let (_main_bib, _cfg, _env_guard) = setup_test_config_and_bib(temp_dir.path(), "");
    let _dblp_guard = crate::config::TestEnvGuard::set(
        "DIDER_DBLP_DB",
        temp_dir.path().join("nonexistent_dblp.db"),
    );
    let tex_path = temp_dir.path().join("sample_embedded.tex");
    std::fs::write(&tex_path, SAMPLE_EMBEDDED_TEX).unwrap();
    let target_bib = temp_dir.path().join("sample_embedded.bib");

    let res = run_extract(
        tex_path.to_str().unwrap(),
        &[],
        Some(target_bib.to_str().unwrap()),
        ExtractOptions {
            prune: false,
            no_compile: true,
            is_global: false,
            no_enrich: true,
            offline: true,
            no_ai: true,
        },
    )
    .await;

    assert!(res.is_ok(), "Embedded extract failed: {:?}", res.err());
    assert!(target_bib.exists());

    let db = crate::parser::load_bib_file(&target_bib).unwrap();
    assert_eq!(db.len(), 13, "Expected 13 entries in extracted bib file");

    let mut keys: Vec<String> = db.entries.iter().map(|e| e.key.clone()).collect();
    keys.sort();
    let expected = vec![
        "BBHS25", "BK22", "BP90", "Doe26", "EG61", "KP12", "KP14", "Mat02", "PT09", "PTar13",
        "Pach86", "Radon21", "Tuz89",
    ];
    assert_eq!(keys, expected);

    // Verify key fields on specific entries
    let bp90 = db.get("BP90").unwrap();
    assert_eq!(bp90.fields.get("year").map(|s| s.as_str()), Some("1990"));
    assert_eq!(bp90.fields.get("volume").map(|s| s.as_str()), Some("10"));
    assert_eq!(
        bp90.fields.get("pages").map(|s| s.as_str()),
        Some("185--194")
    );
    assert!(bp90.fields.get("title").unwrap().contains("Carath"));

    let bbhs = db.get("BBHS25").unwrap();
    assert_eq!(
        bbhs.fields.get("eprint").map(|s| s.as_str()),
        Some("2504.08377")
    );
    assert_eq!(bbhs.fields.get("year").map(|s| s.as_str()), Some("2025"));

    let mat = db.get("Mat02").unwrap();
    assert_eq!(mat.fields.get("year").map(|s| s.as_str()), Some("2002"));
    assert_eq!(mat.fields.get("volume").map(|s| s.as_str()), Some("212"));
    assert!(
        mat.fields
            .get("title")
            .unwrap()
            .contains("Lectures on Discrete Geometry")
    );
}

#[tokio::test]
async fn test_extract_embedded_thebibliography_prune() {
    let _guard = TEST_MUTEX.lock().await;
    let temp_dir = tempfile::tempdir().unwrap();
    let (_main_bib, _cfg, _env_guard) = setup_test_config_and_bib(temp_dir.path(), "");
    let _dblp_guard = crate::config::TestEnvGuard::set(
        "DIDER_DBLP_DB",
        temp_dir.path().join("nonexistent_dblp.db"),
    );
    let tex_path = temp_dir.path().join("sample_embedded.tex");
    std::fs::write(&tex_path, SAMPLE_EMBEDDED_TEX).unwrap();
    let target_bib = temp_dir.path().join("sample_embedded_pruned.bib");

    let res = run_extract(
        tex_path.to_str().unwrap(),
        &[],
        Some(target_bib.to_str().unwrap()),
        ExtractOptions {
            prune: true,
            no_compile: true,
            is_global: false,
            no_enrich: true,
            offline: true,
            no_ai: true,
        },
    )
    .await;

    assert!(
        res.is_ok(),
        "Embedded extract with prune failed: {:?}",
        res.err()
    );
    assert!(target_bib.exists());

    let db = crate::parser::load_bib_file(&target_bib).unwrap();
    assert_eq!(
        db.len(),
        2,
        "Expected exactly 2 cited entries in pruned bib file"
    );

    let mut keys: Vec<String> = db.entries.iter().map(|e| e.key.clone()).collect();
    keys.sort();
    assert_eq!(keys, vec!["BP90", "Doe26"]);
}
