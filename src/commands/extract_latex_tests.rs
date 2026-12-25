//! `latex extract` tests: nocite expansion, embedded-bibliography
//! detection and output-path guards. Child module of
//! `commands::extract::tests`; shared helpers live there.

use super::super::*;
use super::{CwdGuard, SAMPLE_EMBEDDED_TEX, THREE_ENTRY_BIB, setup_test_config_and_bib};
use crate::config::TEST_ENV_MUTEX as TEST_MUTEX;

#[test]
fn test_effective_cited_keys_expands_nocite_star() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let source = crate::parser::parse_bib(THREE_ENTRY_BIB).unwrap();
    let explicit = crate::latex_parser::CitedKeys {
        keys: vec!["c".to_string(), "x".to_string()],
        all: false,
    };
    assert_eq!(effective_cited_keys(explicit.clone(), &source), ["c", "x"]);
    let all = crate::latex_parser::CitedKeys {
        all: true,
        ..explicit
    };
    assert_eq!(effective_cited_keys(all, &source), ["c", "x", "a", "b"]);
}

#[tokio::test]
async fn test_extract_honors_nocite_star() {
    let _guard = TEST_MUTEX.lock().await;
    let temp_dir = tempfile::tempdir().unwrap();
    let (_main_bib, _cfg, _env_guard) = setup_test_config_and_bib(temp_dir.path(), THREE_ENTRY_BIB);
    let tex = temp_dir.path().join("paper.tex");
    std::fs::write(&tex, r"\cite{b}\nocite{*}").unwrap();
    let out = temp_dir.path().join("out.bib");
    let opts = LatexExtractOptions {
        no_enrich: true,
        offline: true,
    };
    run(
        tex.to_str().unwrap(),
        Some(out.to_string_lossy().to_string()),
        opts,
    )
    .await
    .unwrap();
    let db = crate::parser::parse_bib(&std::fs::read_to_string(&out).unwrap()).unwrap();
    let keys: Vec<&str> = db.entries.iter().map(|e| e.key.as_str()).collect();
    assert_eq!(keys, ["b", "a", "c"]);
}

#[test]
fn test_has_thebibliography_detection() {
    let dir = tempfile::tempdir().unwrap();
    let tex_path = dir.path().join("sample_embedded.tex");
    std::fs::write(&tex_path, SAMPLE_EMBEDDED_TEX).unwrap();
    assert!(crate::latex_bib_extractor::has_thebibliography(&tex_path).unwrap());
}

#[tokio::test]
async fn test_commented_thebibliography_does_not_trigger_embedded_mode() {
    let _guard = TEST_MUTEX.lock().await;
    let temp_dir = tempfile::tempdir().unwrap();
    let (_main_bib, _cfg, _env_guard) = setup_test_config_and_bib(temp_dir.path(), THREE_ENTRY_BIB);

    let tex_file = temp_dir.path().join("paper.tex");
    std::fs::write(
        &tex_file,
        concat!(
            "\\documentclass{article}\n\\begin{document}\n\\cite{a}\n",
            "% \\begin{thebibliography}{9}\n% \\bibitem{zzz} Old inline reference.\n",
            "% \\end{thebibliography}\n\\bibliography{paper}\n\\end{document}\n"
        ),
    )
    .unwrap();
    let target_bib = temp_dir.path().join("paper.bib");
    std::fs::write(&target_bib, THREE_ENTRY_BIB).unwrap();

    assert!(!crate::latex_bib_extractor::has_thebibliography(&tex_file).unwrap());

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

    let db = crate::parser::load_bib_file(&target_bib).unwrap();
    assert_eq!(db.len(), 3, "target keeps its entries: {db:?}");
    assert!(db.get("zzz").is_none());
}

#[tokio::test]
async fn test_embedded_mode_backs_up_existing_target() {
    let _guard = TEST_MUTEX.lock().await;
    let temp_dir = tempfile::tempdir().unwrap();
    let (_main_bib, _cfg, _env_guard) = setup_test_config_and_bib(temp_dir.path(), "");
    let _dblp_guard = crate::config::TestEnvGuard::set(
        "DIDER_DBLP_DB",
        temp_dir.path().join("nonexistent_dblp.db"),
    );

    let tex_file = temp_dir.path().join("inline.tex");
    std::fs::write(
        &tex_file,
        concat!(
            "\\documentclass{article}\n\\begin{document}\n\\cite{BP90}\n",
            "\\begin{thebibliography}{9}\n",
            "\\bibitem{BP90} I. B\\'ar\\'any and M. Perles, \\textit{The Carath\\'eodory number for the $k$-core}, Combinatorica \\textbf{10} (1990), no.~2, 185--194.\n",
            "\\end{thebibliography}\n\\end{document}\n"
        ),
    )
    .unwrap();
    let target_bib = temp_dir.path().join("inline.bib");
    std::fs::write(&target_bib, THREE_ENTRY_BIB).unwrap();

    let opts = ExtractOptions {
        no_compile: true,
        no_enrich: true,
        offline: true,
        no_ai: true,
        ..ExtractOptions::default()
    };
    let res = run_extract(&tex_file.to_string_lossy(), &[], None, opts).await;
    assert!(res.is_ok(), "Embedded extraction failed: {:?}", res.err());

    let bak = temp_dir.path().join("inline.bib.bak");
    assert!(bak.exists(), "previous target contents must be backed up");
    assert_eq!(std::fs::read_to_string(&bak).unwrap(), THREE_ENTRY_BIB);
    let db = crate::parser::load_bib_file(&target_bib).unwrap();
    assert!(db.get("BP90").is_some(), "{db:?}");
}

#[tokio::test]
async fn test_latex_extract_refuses_to_overwrite_main_bib() {
    let _guard = TEST_MUTEX.lock().await;
    let temp_dir = tempfile::tempdir().unwrap();
    let (main_bib, _cfg, _env_guard) = setup_test_config_and_bib(temp_dir.path(), THREE_ENTRY_BIB);

    let tex_file = temp_dir.path().join("paper.tex");
    std::fs::write(
        &tex_file,
        "\\documentclass{article}\\begin{document}\\cite{a}\\end{document}",
    )
    .unwrap();

    let res = run(
        &tex_file.to_string_lossy(),
        Some(main_bib.to_string_lossy().to_string()),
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
            .contains("Refusing to overwrite the configured main bibliography")
    );
    assert_eq!(std::fs::read_to_string(&main_bib).unwrap(), THREE_ENTRY_BIB);
    assert!(!temp_dir.path().join("main.bib.bak").exists());
}

#[tokio::test]
async fn test_latex_extract_backs_up_existing_output() {
    let _guard = TEST_MUTEX.lock().await;
    let temp_dir = tempfile::tempdir().unwrap();
    let (_main_bib, _cfg, _env_guard) = setup_test_config_and_bib(temp_dir.path(), THREE_ENTRY_BIB);

    let tex_file = temp_dir.path().join("paper.tex");
    std::fs::write(
        &tex_file,
        "\\documentclass{article}\\begin{document}\\cite{a}\\end{document}",
    )
    .unwrap();
    let out = temp_dir.path().join("subset.bib");
    std::fs::write(&out, "@misc{mine, title = {Precious}}\n").unwrap();

    let res = run(
        &tex_file.to_string_lossy(),
        Some(out.to_string_lossy().to_string()),
        LatexExtractOptions {
            no_enrich: true,
            offline: true,
        },
    )
    .await;
    assert!(res.is_ok(), "{:?}", res.err());
    let bak = temp_dir.path().join("subset.bib.bak");
    assert!(bak.exists());
    assert!(std::fs::read_to_string(&bak).unwrap().contains("Precious"));
    assert!(
        std::fs::read_to_string(&out)
            .unwrap()
            .contains("@article{a")
    );
}

#[test]
fn test_aux_keys_found_for_bare_relative_path() {
    let _guard = TEST_MUTEX.blocking_lock();
    let temp_dir = tempfile::tempdir().unwrap();
    std::fs::write(temp_dir.path().join("paper.tex"), "").unwrap();
    std::fs::write(
        temp_dir.path().join("paper.aux"),
        "\\citation{bare_one}\n\\citation{bare_two}\n",
    )
    .unwrap();

    let _cwd = CwdGuard::enter(temp_dir.path());
    let mut keys: Vec<String> = extract_aux_and_bcf_keys(Path::new("paper.tex"))
        .into_iter()
        .collect();
    keys.sort();
    assert_eq!(keys, vec!["bare_one", "bare_two"]);
}

#[test]
fn test_prune_guard_covers_global_main_bib() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let temp_dir = tempfile::tempdir().unwrap();
    let local = temp_dir.path().join("local.bib");
    let global = temp_dir.path().join("global.bib");
    let shortcuts = temp_dir.path().join("shortcuts.bib");
    let other = temp_dir.path().join("other.bib");
    for p in [&local, &global, &shortcuts, &other] {
        std::fs::write(p, "").unwrap();
    }
    let config = Config {
        main_bib: local.to_string_lossy().to_string(),
        global_main_bib: global.to_string_lossy().to_string(),
        shortcuts_bib: shortcuts.to_string_lossy().to_string(),
        ..Config::default()
    };

    assert!(is_protected_bib(&local, &config).unwrap());
    assert!(is_protected_bib(&global, &config).unwrap());
    assert!(is_protected_bib(&shortcuts, &config).unwrap());
    assert!(!is_protected_bib(&other, &config).unwrap());

    // Path spelled differently (via `..`) still resolves to the global bib.
    std::fs::create_dir_all(temp_dir.path().join("sub")).unwrap();
    let indirect = temp_dir.path().join("sub").join("..").join("global.bib");
    assert!(is_protected_bib(&indirect, &config).unwrap());

    // Non-existent paths are compared by absolute form.
    let missing = temp_dir.path().join("missing.bib");
    let cfg2 = Config {
        global_main_bib: missing.to_string_lossy().to_string(),
        ..Config::default()
    };
    assert!(is_protected_bib(&missing, &cfg2).unwrap());
    assert!(!is_protected_bib(&other, &cfg2).unwrap());
}

#[tokio::test]
async fn test_latex_extract_pulls_crossref_parent() {
    let _guard = TEST_MUTEX.lock().await;
    let temp_dir = tempfile::tempdir().unwrap();
    let main_content = concat!(
        "@inproceedings{child, author = {A}, title = {Child}, crossref = {parent}}\n\n",
        "@proceedings{parent, title = {Parent Proceedings}, year = {2020}}\n\n",
        "@article{unrelated, author = {B}, title = {Unrelated}, year = {2021}}\n",
    );
    let (_main_bib, _cfg, _env_guard) = setup_test_config_and_bib(temp_dir.path(), main_content);

    let tex_file = temp_dir.path().join("paper.tex");
    std::fs::write(
        &tex_file,
        "\\documentclass{article}\\begin{document}\\cite{child}\\end{document}",
    )
    .unwrap();
    let out = temp_dir.path().join("out.bib");

    let res = run(
        &tex_file.to_string_lossy(),
        Some(out.to_string_lossy().to_string()),
        LatexExtractOptions {
            no_enrich: true,
            offline: true,
        },
    )
    .await;
    assert!(res.is_ok(), "{:?}", res.err());
    let db = crate::parser::load_bib_file(&out).unwrap();
    let keys: Vec<&str> = db.entries.iter().map(|e| e.key.as_str()).collect();
    assert_eq!(keys, vec!["child", "parent"]);
}

#[tokio::test]
async fn test_latex_extract_embedded_default_output_is_extracted_bib() {
    let _guard = TEST_MUTEX.lock().await;
    let temp_dir = tempfile::tempdir().unwrap();
    let (_main_bib, _cfg, _env_guard) = setup_test_config_and_bib(temp_dir.path(), "");
    let _dblp_guard = crate::config::TestEnvGuard::set(
        "DIDER_DBLP_DB",
        temp_dir.path().join("nonexistent_dblp.db"),
    );

    let work = temp_dir.path().join("work");
    std::fs::create_dir_all(&work).unwrap();
    let tex_file = work.join("inline.tex");
    std::fs::write(
        &tex_file,
        concat!(
            "\\documentclass{article}\n\\begin{document}\n\\cite{BP90}\n",
            "\\begin{thebibliography}{9}\n",
            "\\bibitem{BP90} I. B\\'ar\\'any and M. Perles, \\textit{The Carath\\'eodory number for the $k$-core}, Combinatorica \\textbf{10} (1990), no.~2, 185--194.\n",
            "\\end{thebibliography}\n\\end{document}\n"
        ),
    )
    .unwrap();

    let _cwd = CwdGuard::enter(&work);
    let res = run("inline.tex", None, LatexExtractOptions::default()).await;
    assert!(res.is_ok(), "{:?}", res.err());

    assert!(
        work.join("extracted.bib").exists(),
        "default output must be extracted.bib"
    );
    assert!(
        !work.join("inline.bib").exists(),
        "embedded route must not write <tex>.bib"
    );
    let db = crate::parser::load_bib_file(work.join("extracted.bib")).unwrap();
    assert!(db.get("BP90").is_some(), "{db:?}");
}

#[tokio::test]
async fn test_prune_backup_uses_bib_bak_and_noop_prune_does_not_rewrite() {
    let _guard = TEST_MUTEX.lock().await;
    let temp_dir = tempfile::tempdir().unwrap();
    let (_main_bib, _cfg, _env_guard) = setup_test_config_and_bib(temp_dir.path(), THREE_ENTRY_BIB);

    let tex_file = temp_dir.path().join("paper.tex");
    std::fs::write(
        &tex_file,
        "\\documentclass{article}\\begin{document}\\cite{a}\\end{document}",
    )
    .unwrap();
    // Target already holds exactly the cited entry, in non-canonical formatting.
    let target = temp_dir.path().join("paper.bib");
    let unformatted = "@article{a,author={A},title={Alpha},year={2020}}\n";
    std::fs::write(&target, unformatted).unwrap();
    // A user file with the legacy backup name must never be clobbered.
    let user_bak = temp_dir.path().join("paper.bak");
    std::fs::write(&user_bak, "user data").unwrap();

    let prune = |target: Option<String>| {
        let tex = tex_file.to_string_lossy().to_string();
        async move { run_bibfile_extract(&tex, &[], target.as_deref(), true, true, false, true).await }
    };

    // No-op prune: nothing pruned, nothing added -> file untouched, no backup.
    prune(None).await.unwrap();
    assert_eq!(std::fs::read_to_string(&target).unwrap(), unformatted);
    assert!(!temp_dir.path().join("paper.bib.bak").exists());
    assert_eq!(std::fs::read_to_string(&user_bak).unwrap(), "user data");

    // Real prune: backup goes to paper.bib.bak and paper.bak is left alone.
    std::fs::write(&target, THREE_ENTRY_BIB).unwrap();
    prune(None).await.unwrap();
    let bak = temp_dir.path().join("paper.bib.bak");
    assert!(bak.exists());
    assert_eq!(std::fs::read_to_string(&bak).unwrap(), THREE_ENTRY_BIB);
    assert_eq!(std::fs::read_to_string(&user_bak).unwrap(), "user data");
    let db = crate::parser::load_bib_file(&target).unwrap();
    assert_eq!(db.len(), 1);
    assert!(db.get("a").is_some());
}

#[tokio::test]
async fn test_extract_embedded_fills_cited_keys_from_main_bib() {
    let _guard = TEST_MUTEX.lock().await;
    let temp_dir = tempfile::tempdir().unwrap();
    let main = "@string{DCG = {Discrete Comput. Geom.}}\n\
                @article{only-main, author = {A. Main}, title = {Main Only}, \
                journal = DCG, year = 2020}\n";
    let (_main_bib, _cfg, _env_guard) = setup_test_config_and_bib(temp_dir.path(), main);
    let _dblp_guard = crate::config::TestEnvGuard::set(
        "DIDER_DBLP_DB",
        temp_dir.path().join("nonexistent_dblp.db"),
    );
    let tex = temp_dir.path().join("paper.tex");
    std::fs::write(
        &tex,
        "\\cite{Tu,only-main}\n\\begin{thebibliography}{}\n\\bibitem{Tu}\nZ. Tuza,\n\
         Minimum number of elements representing a set system of given rank,\n\
         {\\it J. Combinat. Theory} Ser.~A 52 (1989), 84--89.\n\\end{thebibliography}\n",
    )
    .unwrap();
    let target = temp_dir.path().join("paper.bib");

    run_extract(
        tex.to_str().unwrap(),
        &[],
        Some(target.to_str().unwrap()),
        ExtractOptions {
            prune: false,
            no_compile: true,
            is_global: false,
            no_enrich: true,
            offline: true,
            no_ai: true,
        },
    )
    .await
    .unwrap();

    let db = crate::parser::load_bib_file(&target).unwrap();
    let tu = db.get("Tu").unwrap();
    assert_eq!(
        tu.fields.get("journal").map(String::as_str),
        Some("J. Combinat. Theory Ser.~A")
    );
    assert_eq!(tu.fields.get("volume").map(String::as_str), Some("52"));
    assert!(
        db.get("only-main").is_some(),
        "cited key missing from thebibliography"
    );
    assert!(db.macros.iter().any(|(name, _)| name == "DCG"));
}

#[tokio::test]
async fn test_prune_rolls_back_when_backup_cannot_be_written() {
    let _guard = TEST_MUTEX.lock().await;
    let temp_dir = tempfile::tempdir().unwrap();
    let (_main_bib, _cfg, _env_guard) = setup_test_config_and_bib(temp_dir.path(), THREE_ENTRY_BIB);

    let tex_file = temp_dir.path().join("paper.tex");
    std::fs::write(
        &tex_file,
        "\\documentclass{article}\\begin{document}\\cite{a}\\end{document}",
    )
    .unwrap();
    let target = temp_dir.path().join("paper.bib");
    std::fs::write(&target, THREE_ENTRY_BIB).unwrap();
    // A non-empty directory where the backup goes makes the backup fail.
    let bak_dir = temp_dir.path().join("paper.bib.bak");
    std::fs::create_dir(&bak_dir).unwrap();
    std::fs::write(bak_dir.join("keep"), "x").unwrap();

    let tex = tex_file.to_string_lossy().to_string();
    let res = run_bibfile_extract(&tex, &[], None, true, true, false, true).await;
    let err = res
        .expect_err("a failed backup must fail the run")
        .to_string();
    assert!(err.contains("restored to its previous state"), "{err}");
    // The pruned entries are not lost: the target is back to its original.
    assert_eq!(std::fs::read_to_string(&target).unwrap(), THREE_ENTRY_BIB);
    assert!(bak_dir.join("keep").exists());
}

#[tokio::test]
async fn test_extract_uses_declared_bib_under_nocfg_without_source() {
    let _guard = TEST_MUTEX.lock().await;
    let _nocfg = crate::config::TestNocfgGuard::set(true);
    let temp_dir = tempfile::tempdir().unwrap();
    let tex = temp_dir.path().join("paper.tex");
    std::fs::write(&tex, "\\cite{declared_ref}\n\\bibliography{refs}\n").unwrap();
    std::fs::write(
        temp_dir.path().join("refs.bib"),
        "@article{declared_ref, author = {A}, title = {Declared}, journal = {J}, year = {2021}}\n",
    )
    .unwrap();
    let out = temp_dir.path().join("sub.bib");
    let opts = ExtractOptions {
        no_compile: true,
        no_enrich: true,
        offline: true,
        no_ai: true,
        ..ExtractOptions::default()
    };
    run_extract(tex.to_str().unwrap(), &[], None, opts)
        .await
        .unwrap();
    let default_out = std::fs::read_to_string(temp_dir.path().join("paper.bib")).unwrap();
    assert!(
        default_out.contains("@article{declared_ref,"),
        "{default_out}"
    );

    run_extract(
        tex.to_str().unwrap(),
        &[],
        Some(out.to_str().unwrap()),
        opts,
    )
    .await
    .unwrap();
    let custom_out = std::fs::read_to_string(&out).unwrap();
    assert!(
        custom_out.contains("@article{declared_ref,"),
        "{custom_out}"
    );
}

#[tokio::test]
async fn test_extract_uses_declared_bib_from_bibinputs() {
    let _guard = TEST_MUTEX.lock().await;
    let _nocfg = crate::config::TestNocfgGuard::set(true);
    let temp_dir = tempfile::tempdir().unwrap();
    let ext_dir = temp_dir.path().join("bibdir");
    std::fs::create_dir_all(&ext_dir).unwrap();
    std::fs::write(
        ext_dir.join("ext.bib"),
        "@article{ext_key, author = {E}, title = {External}, journal = {J}, year = {2022}}\n",
    )
    .unwrap();
    let _bibinputs = crate::config::TestEnvGuard::set("BIBINPUTS", &ext_dir);
    let tex = temp_dir.path().join("paper.tex");
    std::fs::write(&tex, "\\cite{ext_key}\n\\bibliography{ext}\n").unwrap();
    let opts = ExtractOptions {
        no_compile: true,
        no_enrich: true,
        offline: true,
        no_ai: true,
        ..ExtractOptions::default()
    };
    run_extract(tex.to_str().unwrap(), &[], None, opts)
        .await
        .unwrap();
    let written = std::fs::read_to_string(temp_dir.path().join("paper.bib")).unwrap();
    assert!(written.contains("@article{ext_key,"), "{written}");
}

#[tokio::test]
async fn test_extract_excludes_target_from_declared_and_falls_back_to_main_bib() {
    let _guard = TEST_MUTEX.lock().await;
    let _nocfg = crate::config::TestNocfgGuard::set(false);
    let temp_dir = tempfile::tempdir().unwrap();
    let (_main_bib, _cfg, _env_guard) = setup_test_config_and_bib(temp_dir.path(), THREE_ENTRY_BIB);
    let tex = temp_dir.path().join("paper.tex");
    std::fs::write(&tex, "\\cite{a}\n\\bibliography{paper}\n").unwrap();
    let opts = ExtractOptions {
        no_compile: true,
        no_enrich: true,
        offline: true,
        no_ai: true,
        ..ExtractOptions::default()
    };
    // Before paper.bib exists.
    run_extract(tex.to_str().unwrap(), &[], None, opts)
        .await
        .unwrap();
    let first = std::fs::read_to_string(temp_dir.path().join("paper.bib")).unwrap();
    assert!(first.contains("@article{a,"), "{first}");

    // When paper.bib already exists as target with different content, exclude self
    // and still pull `a` from main_bib.
    std::fs::write(
        temp_dir.path().join("paper.bib"),
        "@misc{existing, title = {Keep}}\n",
    )
    .unwrap();
    run_extract(tex.to_str().unwrap(), &[], None, opts)
        .await
        .unwrap();
    let second = std::fs::read_to_string(temp_dir.path().join("paper.bib")).unwrap();
    assert!(second.contains("@misc{existing,"), "{second}");
    assert!(second.contains("@article{a,"), "{second}");
}

#[tokio::test]
async fn test_extract_explicit_source_overrides_declared_bib() {
    let _guard = TEST_MUTEX.lock().await;
    let _nocfg = crate::config::TestNocfgGuard::set(true);
    let temp_dir = tempfile::tempdir().unwrap();
    let tex = temp_dir.path().join("paper.tex");
    std::fs::write(&tex, "\\cite{k}\n\\bibliography{refs}\n").unwrap();
    std::fs::write(
        temp_dir.path().join("refs.bib"),
        "@misc{k, title = {FromDeclared}}\n",
    )
    .unwrap();
    let explicit = temp_dir.path().join("override.bib");
    std::fs::write(&explicit, "@misc{k, title = {FromExplicit}}\n").unwrap();
    let opts = ExtractOptions {
        no_compile: true,
        no_enrich: true,
        offline: true,
        no_ai: true,
        ..ExtractOptions::default()
    };
    run_extract(
        tex.to_str().unwrap(),
        &[explicit.to_string_lossy().into_owned()],
        None,
        opts,
    )
    .await
    .unwrap();
    let written = std::fs::read_to_string(temp_dir.path().join("paper.bib")).unwrap();
    assert!(written.contains("FromExplicit"), "{written}");
    assert!(!written.contains("FromDeclared"), "{written}");
}
