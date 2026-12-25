//! Output-path guards of `latex extract` / `bibfile extract`: the
//! protected-bibliography check against indirect spellings, and `-o`
//! targets that are missing directories or existing directories.

use super::*;
use crate::config::TEST_ENV_MUTEX as TEST_MUTEX;

const THREE_ENTRY_BIB: &str = concat!(
    "@article{a, author = {A}, title = {Alpha}, year = {2020}}\n\n",
    "@article{b, author = {B}, title = {Beta}, year = {2021}}\n\n",
    "@article{c, author = {C}, title = {Gamma}, year = {2022}}\n",
);

fn setup_test_config_and_bib(
    dir: &Path,
    bib_content: &str,
) -> (PathBuf, crate::config::TestEnvGuard) {
    let config_dir = dir.join("config");
    std::fs::create_dir_all(&config_dir).unwrap();
    let bib_path = dir.join("main.bib");
    std::fs::write(&bib_path, bib_content).unwrap();
    let config_toml = config_dir.join("config.toml");
    let toml_content = format!("main_bib = {:?}\n", bib_path.to_string_lossy());
    std::fs::write(&config_toml, toml_content).unwrap();
    let env_guard = crate::config::TestEnvGuard::set("DIDER_CONFIG_DIR", config_dir);
    (bib_path, env_guard)
}

#[test]
fn test_prune_guard_covers_missing_main_bib_spelled_indirectly() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    // The configured main bibliography need not exist for the guard to
    // apply: `sub/../missing.bib` names the same file as `missing.bib`.
    let temp_dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(temp_dir.path().join("sub")).unwrap();
    let missing = temp_dir.path().join("missing.bib");
    let cfg = Config {
        global_main_bib: missing.to_string_lossy().to_string(),
        ..Config::default()
    };
    let indirect = temp_dir.path().join("sub").join("..").join("missing.bib");
    assert!(is_protected_bib(&indirect, &cfg).unwrap(), "{indirect:?}");
    let dotted = temp_dir.path().join(".").join("missing.bib");
    assert!(is_protected_bib(&dotted, &cfg).unwrap(), "{dotted:?}");
}

#[cfg(unix)]
#[test]
fn test_prune_guard_covers_missing_main_bib_through_symlinked_dir() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let temp_dir = tempfile::tempdir().unwrap();
    let real_dir = temp_dir.path().join("real");
    std::fs::create_dir_all(&real_dir).unwrap();
    let main = real_dir.join("missing.bib");
    let link_dir = temp_dir.path().join("link");
    std::os::unix::fs::symlink(&real_dir, &link_dir).unwrap();
    let cfg = Config {
        global_main_bib: main.to_string_lossy().to_string(),
        ..Config::default()
    };
    assert!(is_protected_bib(&link_dir.join("missing.bib"), &cfg).unwrap());
}

#[tokio::test]
async fn test_bibfile_extract_creates_missing_output_directory() {
    let _guard = TEST_MUTEX.lock().await;
    let temp_dir = tempfile::tempdir().unwrap();
    let (_main_bib, _env_guard) = setup_test_config_and_bib(temp_dir.path(), THREE_ENTRY_BIB);
    let tex = temp_dir.path().join("paper.tex");
    std::fs::write(&tex, r"\cite{a}").unwrap();
    let out = temp_dir.path().join("sub/dir/out.bib");
    run_extract(
        tex.to_str().unwrap(),
        &[],
        Some(out.to_str().unwrap()),
        ExtractOptions {
            no_compile: true,
            no_enrich: true,
            ..ExtractOptions::default()
        },
    )
    .await
    .unwrap();
    let written = std::fs::read_to_string(&out).unwrap();
    assert!(written.contains("@article{a,"), "{written}");
}

#[tokio::test]
async fn test_bibfile_extract_output_directory_fails_without_writing() {
    let _guard = TEST_MUTEX.lock().await;
    let temp_dir = tempfile::tempdir().unwrap();
    let (_main_bib, _env_guard) = setup_test_config_and_bib(temp_dir.path(), THREE_ENTRY_BIB);
    let tex = temp_dir.path().join("paper.tex");
    std::fs::write(&tex, r"\cite{a}").unwrap();
    let out_dir = temp_dir.path().join("outdir.bib");
    std::fs::create_dir(&out_dir).unwrap();
    let res = run_extract(
        tex.to_str().unwrap(),
        &[],
        Some(out_dir.to_str().unwrap()),
        ExtractOptions {
            no_compile: true,
            no_enrich: true,
            ..ExtractOptions::default()
        },
    )
    .await;
    assert!(res.is_err());
    assert!(out_dir.is_dir());
}

#[tokio::test]
async fn test_latex_extract_refuses_to_overwrite_the_tex_file_itself() {
    let _guard = TEST_MUTEX.lock().await;
    let temp_dir = tempfile::tempdir().unwrap();
    let (_main_bib, _env_guard) = setup_test_config_and_bib(temp_dir.path(), THREE_ENTRY_BIB);
    let tex = temp_dir.path().join("paper.tex");
    let tex_text = "\\documentclass{article}\\begin{document}\\cite{a}\\end{document}";
    std::fs::write(&tex, tex_text).unwrap();
    let res = run(
        tex.to_str().unwrap(),
        Some(tex.to_string_lossy().to_string()),
        LatexExtractOptions {
            no_enrich: true,
            offline: true,
        },
    )
    .await;
    assert!(res.is_err());
    assert!(
        res.unwrap_err()
            .to_string()
            .contains("Refusing to overwrite the LaTeX file")
    );
    assert_eq!(std::fs::read_to_string(&tex).unwrap(), tex_text);
}

#[tokio::test]
async fn test_run_extract_refuses_direct_and_indirect_tex_overwrite() {
    let _guard = TEST_MUTEX.lock().await;
    let temp_dir = tempfile::tempdir().unwrap();
    let (_main_bib, _env_guard) = setup_test_config_and_bib(temp_dir.path(), THREE_ENTRY_BIB);
    let tex = temp_dir.path().join("paper.tex");
    let tex_text = "\\documentclass{article}\\begin{document}\\cite{a}\\end{document}";
    std::fs::write(&tex, tex_text).unwrap();
    let opts = ExtractOptions {
        no_compile: true,
        no_enrich: true,
        offline: true,
        no_ai: true,
        ..ExtractOptions::default()
    };
    let indirect = temp_dir.path().join("sub").join("..").join("paper.tex");
    let dotted = temp_dir.path().join(".").join("paper.tex");
    for candidate in [&tex, &indirect, &dotted] {
        let err = run_extract(
            tex.to_str().unwrap(),
            &[],
            Some(candidate.to_str().unwrap()),
            opts,
        )
        .await
        .unwrap_err()
        .to_string();
        assert!(
            err.contains("Refusing to overwrite the LaTeX file"),
            "{err}"
        );
    }
    assert_eq!(std::fs::read_to_string(&tex).unwrap(), tex_text);
}
