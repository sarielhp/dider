use super::*;

#[test]
fn test_check_citations_missing_file_fails() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let result = run(
        "nonexistent_manuscript.tex",
        Some("dummy.bib".to_string()),
        false,
    );
    assert!(result.is_err());
    assert!(
        result
            .unwrap_err()
            .to_string()
            .contains("LaTeX document not found")
    );
}

#[test]
fn test_missing_keys_keeps_order_of_cited_keys() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let bib = crate::parser::parse_bib("@misc{b, title={B}}\n").unwrap();
    let keys = vec!["c".to_string(), "b".to_string(), "a".to_string()];
    assert_eq!(missing_keys(&keys, &bib), vec!["c", "a"]);
}

#[tokio::test]
async fn test_resolve_bib_path_under_nocfg_requires_bib() {
    let _lock = crate::config::TEST_ENV_MUTEX.lock().await;
    let _nocfg = crate::config::TestNocfgGuard::set(true);
    let err = resolve_bib_path(None).unwrap_err().to_string();
    assert!(err.contains("--bib"), "{err}");
    assert_eq!(resolve_bib_path(Some("x.bib".into())).unwrap(), "x.bib");
}

#[tokio::test]
async fn test_resolve_bib_path_configured_without_global_file() {
    let _lock = crate::config::TEST_ENV_MUTEX.lock().await;
    let _nocfg = crate::config::TestNocfgGuard::set(false);
    let global = tempfile::tempdir().unwrap();
    let _env = crate::config::TestEnvGuard::set("DIDER_CONFIG_DIR", global.path());
    assert!(!Config::exists());
    // A configured (e.g. project-local) main is used even though no
    // global configuration file exists.
    let resolved = resolve_bib_path_with(None, || "/proj/local.bib".to_string()).unwrap();
    assert_eq!(resolved, "/proj/local.bib");
    // Nothing configured anywhere: the init guidance, not used under
    // the wrong heading.
    let err = resolve_bib_path_with(None, String::new)
        .unwrap_err()
        .to_string();
    assert!(err.contains("config init"), "{err}");
}

#[test]
fn test_check_citations_report_serializes_missing_keys() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let dir = tempfile::tempdir().unwrap();
    let tex = dir.path().join("doc.tex");
    let bib = dir.path().join("refs.bib");
    std::fs::write(&tex, "\\cite{known,absent}\n").unwrap();
    std::fs::write(&bib, "@misc{known, title={K}}\n").unwrap();

    let check = check_citations(&tex, std::slice::from_ref(&bib)).unwrap();
    assert_eq!(check.total_citations, 2);
    assert_eq!(check.missing, vec!["absent".to_string()]);
    assert!(!check.ok);

    let value = serde_json::to_value(&check).unwrap();
    assert_eq!(value["total_citations"], 2);
    assert_eq!(value["missing"], serde_json::json!(["absent"]));
    assert_eq!(value["ok"], false);
    assert_eq!(value["bib_file"], bib.to_str().unwrap());
}

/// Pins `BIBINPUTS` to an empty directory and `PATH` to one without
/// `kpsewhich`, so a test's declared names resolve only next to the
/// paper — never through the machine's TeX installation.
fn isolate_bib_lookup(root: &Path) -> (crate::config::TestEnvGuard, crate::config::TestEnvGuard) {
    let empty_bib = root.join("empty-bibinputs");
    let empty_bin = root.join("empty-bin");
    std::fs::create_dir_all(&empty_bib).unwrap();
    std::fs::create_dir_all(&empty_bin).unwrap();
    (
        crate::config::TestEnvGuard::set("BIBINPUTS", &empty_bib),
        crate::config::TestEnvGuard::set("PATH", &empty_bin),
    )
}

fn write_two_bib_paper() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let tex = dir.path().join("paper.tex");
    std::fs::write(
        &tex,
        "\\cite{alpha,beta}\n\\bibliography{refs}\n\\addbibresource{other.bib}\n",
    )
    .unwrap();
    std::fs::write(dir.path().join("refs.bib"), "@misc{alpha, title={A}}\n").unwrap();
    std::fs::write(dir.path().join("other.bib"), "@misc{beta, title={B}}\n").unwrap();
    (dir, tex)
}

#[tokio::test]
async fn test_declared_bibliography_used_without_bib_under_nocfg() {
    let _lock = crate::config::TEST_ENV_MUTEX.lock().await;
    let _nocfg = crate::config::TestNocfgGuard::set(true);
    let dir = tempfile::tempdir().unwrap();
    let tex = dir.path().join("paper.tex");
    let bib = dir.path().join("refs.bib");
    std::fs::write(&tex, "\\cite{known}\n\\bibliography{refs}\n").unwrap();
    std::fs::write(&bib, "@misc{known, title={K}}\n").unwrap();

    let (paths, explicit) = resolve_bib_files(&tex, None).unwrap();
    assert!(explicit);
    assert_eq!(paths, vec![bib.canonicalize().unwrap()]);
    let check = check_citations(&tex, &paths).unwrap();
    assert!(check.ok, "{check:?}");
    assert_eq!(check.bib_file, paths[0].display().to_string());

    run(tex.to_str().unwrap(), None, false).unwrap();
}

#[test]
fn test_two_declared_bibliographies_are_loaded_together() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let (_dir, tex) = write_two_bib_paper();

    let (paths, explicit) = resolve_bib_files(&tex, None).unwrap();
    assert!(explicit);
    assert_eq!(paths.len(), 2);
    let check = check_citations(&tex, &paths).unwrap();
    assert!(check.ok, "{check:?}");
    assert_eq!(check.total_citations, 2);
    assert!(check.missing.is_empty());
}

#[tokio::test]
async fn test_explicit_bib_wins_over_declared_bibliography() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let tex = dir.path().join("paper.tex");
    let refs = dir.path().join("refs.bib");
    let explicit_bib = dir.path().join("explicit.bib");
    std::fs::write(&tex, "\\cite{known}\n\\bibliography{refs}\n").unwrap();
    std::fs::write(&refs, "@misc{declared_only, title={D}}\n").unwrap();
    std::fs::write(&explicit_bib, "@misc{known, title={K}}\n").unwrap();

    let (paths, explicit) =
        resolve_bib_files(&tex, Some(explicit_bib.to_string_lossy().to_string())).unwrap();
    assert!(explicit);
    assert_eq!(paths, vec![explicit_bib.clone()]);
    let check = check_citations(&tex, &paths).unwrap();
    assert!(check.ok, "{check:?}");
    assert_eq!(check.bib_file, explicit_bib.display().to_string());

    run(
        tex.to_str().unwrap(),
        Some(explicit_bib.to_string_lossy().to_string()),
        false,
    )
    .unwrap();
}

#[tokio::test]
async fn test_no_declared_bibliography_under_nocfg_keeps_existing_error() {
    let _lock = crate::config::TEST_ENV_MUTEX.lock().await;
    let _nocfg = crate::config::TestNocfgGuard::set(true);
    let dir = tempfile::tempdir().unwrap();
    let tex = dir.path().join("paper.tex");
    std::fs::write(&tex, "\\cite{known}\n").unwrap();

    let err = resolve_bib_files(&tex, None).unwrap_err().to_string();
    assert!(
        err.contains("--nocfg ignores main_bib; pass the bibliography with --bib."),
        "{err}"
    );
    let err = run(tex.to_str().unwrap(), None, false)
        .unwrap_err()
        .to_string();
    assert!(
        err.contains("--nocfg ignores main_bib; pass the bibliography with --bib."),
        "{err}"
    );
}

#[test]
fn test_json_bib_file_joins_two_declared_files() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let (_dir, tex) = write_two_bib_paper();
    let (paths, _explicit) = resolve_bib_files(&tex, None).unwrap();
    let check = check_citations(&tex, &paths).unwrap();

    let expected = format!("{}, {}", paths[0].display(), paths[1].display());
    assert_eq!(check.bib_file, expected);
    let value = serde_json::to_value(&check).unwrap();
    assert_eq!(value["bib_file"], expected);
}

#[tokio::test]
async fn test_missing_declared_bibliography_among_existing_warns_and_uses_existing() {
    let _lock = crate::config::TEST_ENV_MUTEX.lock().await;
    let _nocfg = crate::config::TestNocfgGuard::set(true);
    let dir = tempfile::tempdir().unwrap();
    let tex = dir.path().join("paper.tex");
    std::fs::write(&tex, "\\cite{alpha}\n\\bibliography{refs,ghost}\n").unwrap();
    std::fs::write(dir.path().join("refs.bib"), "@misc{alpha, title={A}}\n").unwrap();
    let (_bibinputs, _path) = isolate_bib_lookup(dir.path());

    // One declared file resolves, so the missing one (an alternative
    // branch's file, say) is a single stderr warning from
    // `resolve_bib_files`, not an error: the resolved file is used
    // and the exit status is unchanged.
    let (paths, explicit) = resolve_bib_files(&tex, None).unwrap();
    assert!(explicit);
    assert_eq!(
        paths,
        vec![dir.path().join("refs.bib").canonicalize().unwrap()]
    );
    assert!(check_citations(&tex, &paths).unwrap().ok);
    run(tex.to_str().unwrap(), None, false).unwrap();
}

#[tokio::test]
async fn test_all_declared_bibliographies_missing_is_reported_not_fallen_back() {
    let _lock = crate::config::TEST_ENV_MUTEX.lock().await;
    let _nocfg = crate::config::TestNocfgGuard::set(true);
    let dir = tempfile::tempdir().unwrap();
    let tex = dir.path().join("paper.tex");
    std::fs::write(&tex, "\\cite{alpha}\n\\bibliography{ghost}\n").unwrap();
    let (_bibinputs, _path) = isolate_bib_lookup(dir.path());

    // None resolves: the miss is an error naming the file and where
    // it was declared, with the --bib/--nocfg hints, and the
    // configured main_bib is not silently substituted.
    let err = resolve_bib_files(&tex, None).unwrap_err().to_string();
    assert!(err.contains("'ghost'"), "{err}");
    assert!(err.contains("could not be found"), "{err}");
    assert!(err.contains(&tex.display().to_string()), "{err}");
    assert!(err.contains("--bib"), "{err}");
    assert!(err.contains("--nocfg"), "{err}");
    assert!(!err.contains("--nocfg ignores main_bib"), "{err}");
}

#[test]
fn test_declared_bibliography_in_included_file_resolves_next_to_it() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let dir = tempfile::tempdir().unwrap();
    let tex = dir.path().join("paper.tex");
    std::fs::create_dir_all(dir.path().join("chapters")).unwrap();
    std::fs::write(&tex, "\\input{chapters/intro}\n\\bibliography{refs}\n").unwrap();
    std::fs::write(
        dir.path().join("chapters/intro.tex"),
        "\\cite{localkey,rootkey}\n\\bibliography{local}\n",
    )
    .unwrap();
    std::fs::write(
        dir.path().join("chapters/local.bib"),
        "@misc{localkey, title={L}}\n",
    )
    .unwrap();
    std::fs::write(dir.path().join("refs.bib"), "@misc{rootkey, title={R}}\n").unwrap();

    let (paths, explicit) = resolve_bib_files(&tex, None).unwrap();
    assert!(explicit);
    assert!(paths.contains(&dir.path().join("refs.bib").canonicalize().unwrap()));
    assert!(
        paths.contains(
            &dir.path()
                .join("chapters/local.bib")
                .canonicalize()
                .unwrap()
        )
    );
    assert!(check_citations(&tex, &paths).unwrap().ok);
}

#[tokio::test]
async fn test_bibliography_only_in_a_subdirectory_is_not_found_by_bare_name() {
    let _lock = crate::config::TEST_ENV_MUTEX.lock().await;
    let _nocfg = crate::config::TestNocfgGuard::set(true);
    let dir = tempfile::tempdir().unwrap();
    let tex = dir.path().join("paper.tex");
    std::fs::create_dir_all(dir.path().join("chapters")).unwrap();
    std::fs::write(&tex, "\\cite{onlysub}\n\\bibliography{onlysub}\n").unwrap();
    std::fs::write(
        dir.path().join("chapters/onlysub.bib"),
        "@misc{onlysub, title={S}}\n",
    )
    .unwrap();

    let (_bibinputs, _path) = isolate_bib_lookup(dir.path());
    // No recursive search: the bare name resolves next to the paper
    // (or the declaring file) only, and the miss is reported as such.
    let err = resolve_bib_files(&tex, None).unwrap_err().to_string();
    assert!(err.contains("'onlysub'"), "{err}");
    assert!(!err.contains("--nocfg ignores main_bib"), "{err}");
}

#[tokio::test]
async fn test_declared_bibliography_outside_document_tree_is_reported() {
    let _lock = crate::config::TEST_ENV_MUTEX.lock().await;
    let _nocfg = crate::config::TestNocfgGuard::set(true);
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("paper")).unwrap();
    let tex = dir.path().join("paper/paper.tex");
    std::fs::write(&tex, "\\cite{alpha}\n\\bibliography{../shared}\n").unwrap();
    std::fs::write(dir.path().join("shared.bib"), "@misc{alpha, title={A}}\n").unwrap();
    let (_bibinputs, _path) = isolate_bib_lookup(dir.path());

    let err = resolve_bib_files(&tex, None).unwrap_err().to_string();
    assert!(err.contains("'../shared'"), "{err}");
    assert!(!err.contains("--nocfg ignores main_bib"), "{err}");
}

#[test]
fn test_explicit_bib_must_exist_and_be_a_regular_file() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let dir = tempfile::tempdir().unwrap();
    let tex = dir.path().join("paper.tex");
    std::fs::write(&tex, "\\cite{alpha}\n").unwrap();
    let missing = dir.path().join("nope.bib");
    let err = resolve_bib_files(&tex, Some(missing.to_string_lossy().to_string()))
        .unwrap_err()
        .to_string();
    assert!(err.contains("Bibliography file not found:"), "{err}");
    assert!(err.contains(&missing.display().to_string()), "{err}");

    let err = resolve_bib_files(&tex, Some(dir.path().to_string_lossy().to_string()))
        .unwrap_err()
        .to_string();
    assert!(err.contains("not a regular file"), "{err}");
}

#[test]
fn test_load_source_bibs_names_a_missing_file() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let dir = tempfile::tempdir().unwrap();
    let missing = dir.path().join("gone.bib");
    let err = load_source_bibs(std::slice::from_ref(&missing))
        .unwrap_err()
        .to_string();
    assert!(err.contains("Bibliography file not found:"), "{err}");
    assert!(err.contains(&missing.display().to_string()), "{err}");
}

#[test]
fn test_tex_path_that_is_a_directory_is_reported() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let dir = tempfile::tempdir().unwrap();
    let err = run(dir.path().to_str().unwrap(), None, false)
        .unwrap_err()
        .to_string();
    assert!(err.contains("not a regular file"), "{err}");
}

#[tokio::test]
async fn test_declared_bibliography_that_is_a_directory_is_reported() {
    let _lock = crate::config::TEST_ENV_MUTEX.lock().await;
    let _nocfg = crate::config::TestNocfgGuard::set(true);
    let dir = tempfile::tempdir().unwrap();
    let tex = dir.path().join("paper.tex");
    std::fs::write(&tex, "\\cite{alpha}\n\\bibliography{refs}\n").unwrap();
    std::fs::create_dir_all(dir.path().join("refs.bib")).unwrap();
    let (_bibinputs, _path) = isolate_bib_lookup(dir.path());

    let err = resolve_bib_files(&tex, None).unwrap_err().to_string();
    assert!(err.contains("'refs'"), "{err}");
    assert!(!err.contains("--nocfg ignores main_bib"), "{err}");
}

#[cfg(unix)]
#[test]
fn test_unreadable_declared_bibliography_is_reported() {
    use std::os::unix::fs::PermissionsExt;
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let dir = tempfile::tempdir().unwrap();
    let bib = dir.path().join("a.bib");
    std::fs::write(&bib, "@misc{alpha, title={A}}\n").unwrap();
    std::fs::set_permissions(&bib, std::fs::Permissions::from_mode(0o000)).unwrap();
    let result = load_source_bibs(std::slice::from_ref(&bib));
    std::fs::set_permissions(&bib, std::fs::Permissions::from_mode(0o644)).unwrap();
    let err = result.unwrap_err().to_string();
    assert!(err.contains(&bib.display().to_string()), "{err}");
    assert!(err.contains("Permission denied"), "{err}");
}

#[test]
fn test_nocite_star_counts_every_bibliography_entry() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let dir = tempfile::tempdir().unwrap();
    let tex = dir.path().join("paper.tex");
    let bib = dir.path().join("a.bib");
    std::fs::write(&tex, "\\cite{one}\n\\nocite{*}\n\\bibliography{a}\n").unwrap();
    std::fs::write(&bib, "@misc{one, title={1}}\n@misc{two, title={2}}\n").unwrap();

    let check = check_citations(&tex, std::slice::from_ref(&bib)).unwrap();
    assert_eq!(check.total_citations, 2);
    assert!(check.missing.is_empty());
    assert!(check.ok);
    // Text and JSON renderings are built from the same outcome.
    let value = serde_json::to_value(&check).unwrap();
    assert_eq!(value["total_citations"], 2);
    assert_eq!(value["missing"], serde_json::json!([]));
    assert_eq!(value["ok"], true);
}

#[test]
fn test_duplicate_keys_across_bibliographies_keep_the_first_entry() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let dir = tempfile::tempdir().unwrap();
    let a = dir.path().join("a.bib");
    let b = dir.path().join("b.bib");
    std::fs::write(&a, "@misc{alpha, title={From A}}\n").unwrap();
    std::fs::write(&b, "@misc{alpha, title={From B}}\n@misc{beta, title={B}}\n").unwrap();

    let db = load_source_bibs(&[a, b]).unwrap();
    assert_eq!(db.entries.len(), 2);
    assert_eq!(db.get("alpha").unwrap().fields["title"], "From A");
    assert!(db.get("beta").is_some());
}

#[test]
fn test_crlf_tex_and_bib_check_passes() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let dir = tempfile::tempdir().unwrap();
    let tex = dir.path().join("paper.tex");
    let bib = dir.path().join("refs.bib");
    std::fs::write(&tex, b"\\cite{alpha}\r\n\\bibliography{refs}\r\n").unwrap();
    std::fs::write(&bib, b"@misc{alpha, title={A}}\r\n").unwrap();

    let (paths, _) = resolve_bib_files(&tex, None).unwrap();
    assert!(check_citations(&tex, &paths).unwrap().ok);
}

#[test]
fn test_unicode_bibliography_name_and_keys_check_passes() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let dir = tempfile::tempdir().unwrap();
    let tex = dir.path().join("paper.tex");
    let bib = dir.path().join("réfs.bib");
    std::fs::write(&tex, "\\cite{café2020}\n\\bibliography{réfs}\n").unwrap();
    std::fs::write(&bib, "@misc{café2020, title={T}}\n").unwrap();

    let (paths, _) = resolve_bib_files(&tex, None).unwrap();
    let check = check_citations(&tex, &paths).unwrap();
    assert!(check.ok, "{check:?}");
    assert!(check.bib_file.contains("réfs.bib"), "{}", check.bib_file);
}

#[test]
fn test_parse_bibinputs_splits_default_and_recursive_elements() {
    let parsed = parse_bibinputs(":/a/bib//:/c:");
    assert_eq!(parsed.len(), 4, "{parsed:?}");
    assert_eq!(parsed[0].dir, PathBuf::from("."));
    assert!(!parsed[0].recursive);
    assert_eq!(parsed[1].dir, PathBuf::from("/a/bib"));
    assert!(parsed[1].recursive);
    assert_eq!(parsed[2].dir, PathBuf::from("/c"));
    assert!(!parsed[2].recursive);
    assert_eq!(parsed[3].dir, PathBuf::from("."));
}

#[tokio::test]
async fn test_declared_bibliographies_resolve_through_bibinputs() {
    let _lock = crate::config::TEST_ENV_MUTEX.lock().await;
    let _nocfg = crate::config::TestNocfgGuard::set(true);
    let dir = tempfile::tempdir().unwrap();
    let paper_dir = dir.path().join("paper");
    let bib_dir = dir.path().join("shared-bib");
    std::fs::create_dir_all(&paper_dir).unwrap();
    std::fs::create_dir_all(&bib_dir).unwrap();
    let tex = paper_dir.join("paper.tex");
    std::fs::write(
        &tex,
        "\\cite{alpha,beta}\n\\bibliography{shortcuts,geometry}\n",
    )
    .unwrap();
    // `shortcuts` exists next to the paper (and wins there); `geometry`
    // only in the BIBINPUTS directory — the shape of most real papers.
    std::fs::write(
        paper_dir.join("shortcuts.bib"),
        "@misc{alpha, title={Local}}\n",
    )
    .unwrap();
    std::fs::write(bib_dir.join("geometry.bib"), "@misc{beta, title={G}}\n").unwrap();
    let (_empty_bibinputs, _path) = isolate_bib_lookup(dir.path());
    // Empty elements (here: both ends) mean the default directory.
    let bibinputs = format!(":{}:", bib_dir.display());
    let _bibinputs = crate::config::TestEnvGuard::set("BIBINPUTS", bibinputs.as_str());

    let (paths, explicit) = resolve_bib_files(&tex, None).unwrap();
    assert!(explicit);
    assert_eq!(
        paths,
        vec![
            paper_dir.join("shortcuts.bib").canonicalize().unwrap(),
            bib_dir.join("geometry.bib").canonicalize().unwrap(),
        ]
    );
    assert!(check_citations(&tex, &paths).unwrap().ok);
    run(tex.to_str().unwrap(), None, false).unwrap();
}

#[tokio::test]
async fn test_declared_bibliography_resolves_recursively_through_bibinputs() {
    let _lock = crate::config::TEST_ENV_MUTEX.lock().await;
    let _nocfg = crate::config::TestNocfgGuard::set(true);
    let dir = tempfile::tempdir().unwrap();
    let bib_dir = dir.path().join("shared-bib");
    let nested = bib_dir.join("deep/nested");
    std::fs::create_dir_all(&nested).unwrap();
    let tex = dir.path().join("paper.tex");
    std::fs::write(&tex, "\\cite{alpha}\n\\bibliography{geo}\n").unwrap();
    std::fs::write(nested.join("geo.bib"), "@misc{alpha, title={A}}\n").unwrap();
    let (_empty_bibinputs, _path) = isolate_bib_lookup(dir.path());
    let bibinputs = format!("{}//", bib_dir.display());
    let _bibinputs = crate::config::TestEnvGuard::set("BIBINPUTS", bibinputs.as_str());

    let (paths, _) = resolve_bib_files(&tex, None).unwrap();
    assert_eq!(paths, vec![nested.join("geo.bib").canonicalize().unwrap()]);
    assert!(check_citations(&tex, &paths).unwrap().ok);
}

#[cfg(unix)]
fn write_fake_kpsewhich(bin: &Path, body: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    std::fs::create_dir_all(bin).unwrap();
    let script = bin.join("kpsewhich");
    std::fs::write(&script, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    script
}

#[cfg(unix)]
#[tokio::test]
async fn test_declared_bibliography_resolves_through_kpsewhich() {
    let _lock = crate::config::TEST_ENV_MUTEX.lock().await;
    let _nocfg = crate::config::TestNocfgGuard::set(true);
    let dir = tempfile::tempdir().unwrap();
    let bib_dir = dir.path().join("shared-bib");
    let bin_dir = dir.path().join("bin");
    std::fs::create_dir_all(&bib_dir).unwrap();
    let tex = dir.path().join("paper.tex");
    std::fs::write(&tex, "\\cite{alpha}\n\\bibliography{geometry}\n").unwrap();
    let target = bib_dir.join("geometry.bib");
    std::fs::write(&target, "@misc{alpha, title={A}}\n").unwrap();
    write_fake_kpsewhich(&bin_dir, &format!("printf '%s\n' '{}'", target.display()));
    let (_bibinputs, _empty_path) = isolate_bib_lookup(dir.path());
    let _path = crate::config::TestEnvGuard::set("PATH", &bin_dir);

    let (paths, explicit) = resolve_bib_files(&tex, None).unwrap();
    assert!(explicit);
    assert_eq!(paths, vec![target.canonicalize().unwrap()]);
    assert!(check_citations(&tex, &paths).unwrap().ok);
    run(tex.to_str().unwrap(), None, false).unwrap();
}

#[cfg(unix)]
#[test]
fn test_kpsewhich_lookup_failures_and_timeout_are_not_found() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let dir = tempfile::tempdir().unwrap();
    let missing_program = dir.path().join("no-kpsewhich");
    assert_eq!(
        kpsewhich_lookup(&missing_program, "geometry.bib", Duration::from_millis(100)),
        None
    );
    let bin_dir = dir.path().join("bin");
    let failing = write_fake_kpsewhich(&bin_dir, "exit 1");
    assert_eq!(
        kpsewhich_lookup(&failing, "geometry.bib", Duration::from_millis(500)),
        None
    );
    let slow = write_fake_kpsewhich(&bin_dir, "sleep 10");
    let started = Instant::now();
    assert_eq!(
        kpsewhich_lookup(&slow, "geometry.bib", Duration::from_millis(100)),
        None
    );
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "lookup must time out"
    );
}

#[test]
fn test_declared_name_matching_main_bib_basename_resolves_to_main_bib() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let dir = tempfile::tempdir().unwrap();
    let tex = dir.path().join("paper.tex");
    std::fs::write(&tex, "\\cite{alpha}\n\\bibliography{geometry}\n").unwrap();
    let main_dir = dir.path().join("elsewhere");
    std::fs::create_dir_all(&main_dir).unwrap();
    let main_bib = main_dir.join("geometry.bib");
    std::fs::write(&main_bib, "@misc{alpha, title={A}}\n").unwrap();
    let absent = dir.path().join("no-kpsewhich");

    let (paths, unresolved) = declared_bibliographies_with(
        &tex,
        &[],
        Some(&main_bib),
        &absent,
        Duration::from_millis(10),
    )
    .unwrap();
    assert!(unresolved.is_empty(), "{unresolved:?}");
    assert_eq!(paths, vec![main_bib.canonicalize().unwrap()]);

    // A differently named main_bib does not claim the declared name.
    let other = main_dir.join("other.bib");
    std::fs::write(&other, "@misc{alpha, title={A}}\n").unwrap();
    let (paths, unresolved) =
        declared_bibliographies_with(&tex, &[], Some(&other), &absent, Duration::from_millis(10))
            .unwrap();
    assert!(paths.is_empty(), "{paths:?}");
    assert_eq!(unresolved.len(), 1, "{unresolved:?}");
    assert!(unresolved[0].contains("'geometry'"), "{unresolved:?}");
}

#[tokio::test]
async fn test_declared_name_matching_configured_main_bib_resolves() {
    let _lock = crate::config::TEST_ENV_MUTEX.lock().await;
    let _nocfg = crate::config::TestNocfgGuard::set(false);
    let dir = tempfile::tempdir().unwrap();
    let tex = dir.path().join("paper.tex");
    std::fs::write(&tex, "\\cite{alpha}\n\\bibliography{geometry}\n").unwrap();
    let main_bib = dir.path().join("main/geometry.bib");
    std::fs::create_dir_all(main_bib.parent().unwrap()).unwrap();
    std::fs::write(&main_bib, "@misc{alpha, title={A}}\n").unwrap();
    let config_dir = dir.path().join("config");
    std::fs::create_dir_all(&config_dir).unwrap();
    std::fs::write(
        config_dir.join("config.toml"),
        format!("main_bib = {:?}\n", main_bib.to_string_lossy()),
    )
    .unwrap();
    let (_bibinputs, _path) = isolate_bib_lookup(dir.path());
    let _config = crate::config::TestEnvGuard::set("DIDER_CONFIG_DIR", &config_dir);

    let (paths, explicit) = resolve_bib_files(&tex, None).unwrap();
    assert!(explicit);
    assert_eq!(paths, vec![main_bib.canonicalize().unwrap()]);
    assert!(check_citations(&tex, &paths).unwrap().ok);

    // Under --nocfg the configured main_bib is ignored again.
    {
        let _nocfg = crate::config::TestNocfgGuard::set(true);
        let err = resolve_bib_files(&tex, None).unwrap_err().to_string();
        assert!(err.contains("'geometry'"), "{err}");
        assert!(err.contains("could not be found"), "{err}");
    }
}

#[tokio::test]
async fn test_alternative_branch_typo_bibliography_warns_and_uses_existing() {
    let _lock = crate::config::TEST_ENV_MUTEX.lock().await;
    let _nocfg = crate::config::TestNocfgGuard::set(true);
    let dir = tempfile::tempdir().unwrap();
    let tex = dir.path().join("paper.tex");
    // arXiv vs journal branches: `max_leve` (the typo) exists in
    // neither branch's build, `max_level` does.
    std::fs::write(
        &tex,
        "\\cite{alpha}\n\
         \\ifjournal\n\\bibliography{max_level}\n\
         \\else\n\\bibliography{max_leve}\n\\fi\n",
    )
    .unwrap();
    std::fs::write(
        dir.path().join("max_level.bib"),
        "@misc{alpha, title={A}}\n",
    )
    .unwrap();
    let (_bibinputs, _path) = isolate_bib_lookup(dir.path());

    let (paths, explicit) = resolve_bib_files(&tex, None).unwrap();
    assert!(explicit);
    assert_eq!(
        paths,
        vec![dir.path().join("max_level.bib").canonicalize().unwrap()]
    );
    assert!(check_citations(&tex, &paths).unwrap().ok);
    run(tex.to_str().unwrap(), None, false).unwrap();
}

#[tokio::test]
async fn test_closest_pair_alternative_with_shared_bibliographies_warns_and_passes() {
    let _lock = crate::config::TEST_ENV_MUTEX.lock().await;
    let _nocfg = crate::config::TestNocfgGuard::set(true);
    let dir = tempfile::tempdir().unwrap();
    let bib_dir = dir.path().join("shared-bib");
    std::fs::create_dir_all(&bib_dir).unwrap();
    let tex = dir.path().join("paper.tex");
    std::fs::write(
        &tex,
        "\\cite{alpha,beta}\n\
         \\bibliography{closest_pair}\n\\bibliography{shortcuts,geometry}\n",
    )
    .unwrap();
    std::fs::write(bib_dir.join("shortcuts.bib"), "@misc{alpha, title={A}}\n").unwrap();
    std::fs::write(bib_dir.join("geometry.bib"), "@misc{beta, title={B}}\n").unwrap();
    let (_empty_bibinputs, _path) = isolate_bib_lookup(dir.path());
    let _bibinputs = crate::config::TestEnvGuard::set("BIBINPUTS", &bib_dir);

    // `closest_pair` resolves nowhere; the shared files do, so the
    // check uses them (warning only) and still passes.
    let (paths, explicit) = resolve_bib_files(&tex, None).unwrap();
    assert!(explicit);
    assert_eq!(
        paths,
        vec![
            bib_dir.join("shortcuts.bib").canonicalize().unwrap(),
            bib_dir.join("geometry.bib").canonicalize().unwrap(),
        ]
    );
    assert!(check_citations(&tex, &paths).unwrap().ok);
    run(tex.to_str().unwrap(), None, false).unwrap();
}

#[test]
#[ignore = "design question: BibTeX/Biber key lookup ignores case, but every dider lookup (BibDatabase::get and friends) is exact-case; making latex check/preflight case-insensitive is a cross-command decision (cf. the ignored verify test)"]
fn test_design_question_cited_key_differing_only_in_case_counts_as_found() {
    let dir = tempfile::tempdir().unwrap();
    let tex = dir.path().join("paper.tex");
    let bib = dir.path().join("refs.bib");
    std::fs::write(&tex, "\\cite{ALPHA}\n\\bibliography{refs}\n").unwrap();
    std::fs::write(&bib, "@misc{alpha, title={A}}\n").unwrap();

    let check = check_citations(&tex, std::slice::from_ref(&bib)).unwrap();
    assert!(check.ok, "{check:?}");
}

#[test]
fn test_identical_copies_of_an_entry_are_not_conflicts() {
    let mut a = BibEntry::new("alpha", "article");
    a.fields.insert("title".into(), "On  the\n  Plane".into());
    let mut b = BibEntry::new("alpha", "Article");
    b.fields.insert("title".into(), "On the Plane".into());
    assert!(super::same_entry(&a, &b));
    b.fields.insert("year".into(), "2020".into());
    assert!(!super::same_entry(&a, &b));
}

#[test]
fn test_suggest_similar_key_variants_and_json_compat() {
    let bib = crate::parser::parse_bib(concat!(
        "@misc{smith20, title={S}}\n",
        "@misc{Knuth1984, title={K}}\n",
        "@misc{har-peled20, title={H}}\n",
        "@misc{abd, title={Short}}\n",
    ))
    .unwrap();
    assert_eq!(
        suggest_similar_key("Smith20", &bib),
        Some(KeySuggestion::CaseOnly(vec!["smith20".to_string()]))
    );
    assert_eq!(
        suggest_similar_key("Knuht1984", &bib),
        Some(KeySuggestion::Close(vec!["Knuth1984".to_string()]))
    );
    assert_eq!(
        suggest_similar_key("har_peled20", &bib),
        Some(KeySuggestion::Close(vec!["har-peled20".to_string()]))
    );
    assert_eq!(suggest_similar_key("abc", &bib), None);

    let dir = tempfile::tempdir().unwrap();
    let tex = dir.path().join("doc.tex");
    let bib_path = dir.path().join("refs.bib");
    std::fs::write(&tex, "\\cite{Smith20,Knuht1984}\n").unwrap();
    std::fs::write(
        &bib_path,
        "@misc{smith20, title={S}}\n@misc{Knuth1984, title={K}}\n",
    )
    .unwrap();
    let check = check_citations(&tex, std::slice::from_ref(&bib_path)).unwrap();
    assert_eq!(check.suggestions.len(), 2);
    let json = serde_json::to_value(&check).unwrap();
    let obj = json.as_object().unwrap();
    assert_eq!(obj.len(), 5, "JSON keys must stay unchanged: {obj:?}");
    assert!(!obj.contains_key("suggestions"));
}

#[test]
fn test_latex_check_saves_cached_report_and_detects_staleness() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let dir = tempfile::tempdir().unwrap();
    let cache_dir = dir.path().join("reports");
    let _cache_env = crate::config::TestEnvGuard::set("DIDER_REPORT_CACHE_DIR", &cache_dir);
    let tex = dir.path().join("doc.tex");
    let bib = dir.path().join("refs.bib");
    std::fs::write(&tex, "\\cite{known,missing}\n\\bibliography{refs}\n").unwrap();
    std::fs::write(&bib, "@misc{known, title={K}}\n").unwrap();

    assert!(run(tex.to_str().unwrap(), None, false).is_err());
    let loaded = crate::report_cache::load_report("latex_check", &tex).unwrap();
    assert!(loaded.is_fresh());
    assert_eq!(
        loaded.report.status,
        crate::report_cache::ReportStatus::Failed
    );
    assert!(loaded.report.headline.contains("1 missing"));

    std::fs::write(&bib, "@misc{known, title={K}}\n@misc{missing, title={M}}\n").unwrap();
    let stale = crate::report_cache::load_report("latex_check", &tex).unwrap();
    assert!(!stale.is_fresh());
    assert_eq!(stale.stale_files, vec!["refs.bib"]);
}
