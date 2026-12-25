use super::*;
use std::fs;

const KNUTH: &str = "@article{knuth1984,\n  author = {Donald E. Knuth},\n  title = {Literate Programming},\n  journal = {The Computer Journal},\n  year = {1984}\n}\n";
const LAMPORT: &str = "@book{lamport94,\n  author = {Leslie Lamport},\n  title = {LaTeX: A Document Preparation System},\n  year = {1994}\n}\n";

fn opts() -> FixKeysOptions {
    FixKeysOptions {
        key_style: Some("specs".to_string()),
        ..FixKeysOptions::default()
    }
}

fn run_real(tex: &Path, opts: &FixKeysOptions) -> anyhow::Result<()> {
    let mut swap = crate::fs_utils::persist_staged;
    let mut env = RunEnv {
        protected_bib: None,
        swap: &mut swap,
    };
    run_with(tex.to_str().unwrap(), opts, &mut env)
}

fn read(p: &Path) -> String {
    fs::read_to_string(p).unwrap()
}

/// A paper `main.tex` with `\bibliography{refs}` and `chapters/intro.tex`.
fn paper(dir: &Path, bib: &str) -> (PathBuf, PathBuf, PathBuf) {
    let refs = dir.join("refs.bib");
    fs::write(&refs, bib).unwrap();
    let chapters = dir.join("chapters");
    fs::create_dir_all(&chapters).unwrap();
    let intro = chapters.join("intro.tex");
    fs::write(&intro, "Intro \\citep[p. 3]{lamport94, knuth1984}.\n").unwrap();
    let main = dir.join("main.tex");
    fs::write(
        &main,
        "\\documentclass{article}\n\\begin{document}\nSee \\cite{knuth1984}.\n\\input{chapters/intro}\n\\bibliography{refs}\n\\end{document}\n",
    )
    .unwrap();
    (main, refs, intro)
}

#[test]
fn test_fix_keys_rekeys_bib_and_rewrites_cites_in_input_files() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let dir = tempfile::tempdir().unwrap();
    let (main, refs, intro) = paper(dir.path(), &format!("{KNUTH}\n{LAMPORT}"));

    run_real(&main, &opts()).unwrap();

    let bib = read(&refs);
    assert!(bib.contains("% former-key: knuth1984"), "{bib}");
    assert!(bib.contains("% former-key: lamport94"), "{bib}");
    assert!(bib.contains("@article{k-lp-84,"), "{bib}");
    assert!(!bib.contains("{knuth1984,"), "{bib}");
    assert!(read(&main).contains(r"See \cite{k-lp-84}."));
    let intro_text = read(&intro);
    assert!(intro_text.contains(r"\citep[p. 3]{l-"), "{intro_text}");
    assert!(intro_text.contains(", k-lp-84}"), "{intro_text}");
    // Pre-run originals are saved to .bak.
    assert_eq!(
        read(&dir.path().join("refs.bib.bak")),
        format!("{KNUTH}\n{LAMPORT}")
    );
    assert!(dir.path().join("main.tex.bak").exists());
    assert!(!dir.path().join("refs.bib.lock").exists());
}

#[test]
fn test_fix_keys_second_run_changes_nothing() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let dir = tempfile::tempdir().unwrap();
    let (main, refs, intro) = paper(dir.path(), &format!("{KNUTH}\n{LAMPORT}"));
    run_real(&main, &opts()).unwrap();
    let after = (read(&main), read(&refs), read(&intro));
    run_real(&main, &opts()).unwrap();
    assert_eq!(after, (read(&main), read(&refs), read(&intro)));
}

#[test]
fn test_fix_keys_key_moved_to_another_entry_is_rewritten_once_and_stays_stable() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    // `k-lp-84` wrongly names Lamport's book; Knuth's paper owns it after
    // re-keying. Citations must follow the entries, also on a second run.
    let dir = tempfile::tempdir().unwrap();
    let wrong = LAMPORT.replace("lamport94", "k-lp-84");
    let (main, refs, _) = paper(dir.path(), &format!("{KNUTH}\n{wrong}"));
    fs::write(
        &main,
        "\\cite{k-lp-84} and \\cite{knuth1984}\n\\bibliography{refs}\n",
    )
    .unwrap();

    run_real(&main, &opts()).unwrap();
    let bib = read(&refs);
    let lamport_key = bib
        .lines()
        .find_map(|l| l.strip_prefix("@book{"))
        .unwrap()
        .trim_end_matches(',')
        .to_string();
    assert_ne!(lamport_key, "k-lp-84");
    let expected =
        format!("\\cite{{{lamport_key}}} and \\cite{{k-lp-84}}\n\\bibliography{{refs}}\n");
    assert_eq!(read(&main), expected);

    run_real(&main, &opts()).unwrap();
    assert_eq!(read(&main), expected);
    assert_eq!(read(&refs), bib);
}

#[test]
fn test_moved_keys_empty_without_chain_and_finds_moved_key() {
    assert!(moved_keys(&[("a", "b"), ("c", "d")]).is_empty());
    assert_eq!(moved_keys(&[("a", "b"), ("c", "a")]), vec!["a"]);
}

#[test]
fn test_fix_keys_conflicting_keys_across_bib_files_change_nothing() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let dir = tempfile::tempdir().unwrap();
    let a = dir.path().join("a.bib");
    let b = dir.path().join("b.bib");
    fs::write(&a, KNUTH).unwrap();
    // The same work under another key in a second file: both become k-lp-84.
    fs::write(&b, KNUTH.replace("knuth1984", "knuth-lp")).unwrap();
    let main = dir.path().join("main.tex");
    let tex = "\\cite{knuth1984,knuth-lp}\n\\bibliography{a,b}\n";
    fs::write(&main, tex).unwrap();

    let err = run_real(&main, &opts()).unwrap_err().to_string();
    assert!(err.contains("Key collision"), "{err}");
    assert!(err.contains("k-lp-84"), "{err}");
    assert_eq!(read(&a), KNUTH);
    assert_eq!(read(&main), tex);
    assert!(!dir.path().join("a.bib.bak").exists());
}

#[test]
fn test_fix_keys_duplicate_key_in_one_file_changes_nothing() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let dir = tempfile::tempdir().unwrap();
    // Two different works share `foo`; BibTeX would cite the first one.
    let bib = format!(
        "{}\n{}",
        KNUTH.replace("knuth1984", "foo"),
        LAMPORT.replace("lamport94", "foo")
    );
    let refs = dir.path().join("refs.bib");
    fs::write(&refs, &bib).unwrap();
    let main = dir.path().join("main.tex");
    let tex = "\\cite{foo}\n\\bibliography{refs}\n";
    fs::write(&main, tex).unwrap();

    // Refused on every run, before anything is written.
    for _ in 0..2 {
        let err = run_real(&main, &opts()).unwrap_err().to_string();
        assert!(err.contains("Duplicate key 'foo'"), "{err}");
        assert_eq!(read(&refs), bib);
        assert_eq!(read(&main), tex);
        assert!(!dir.path().join("refs.bib.bak").exists());
        assert!(!dir.path().join("main.tex.bak").exists());
    }
}

#[test]
fn test_fix_keys_same_key_in_two_files_must_agree() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let dir = tempfile::tempdir().unwrap();
    let a = dir.path().join("a.bib");
    let b = dir.path().join("b.bib");
    fs::write(&a, KNUTH).unwrap();
    fs::write(&b, LAMPORT.replace("lamport94", "knuth1984")).unwrap();
    let main = dir.path().join("main.tex");
    fs::write(&main, "\\cite{knuth1984}\n\\bibliography{a,b}\n").unwrap();

    let err = run_real(&main, &opts()).unwrap_err().to_string();
    assert!(err.contains("appears in"), "{err}");
    assert_eq!(read(&a), KNUTH);
}

#[test]
fn test_fix_keys_several_bib_files_with_explicit_b() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let dir = tempfile::tempdir().unwrap();
    let a = dir.path().join("a.bib");
    let b = dir.path().join("b.bib");
    fs::write(&a, KNUTH).unwrap();
    fs::write(&b, LAMPORT).unwrap();
    let main = dir.path().join("main.tex");
    fs::write(&main, "\\cite{knuth1984, lamport94}\n").unwrap();
    let o = FixKeysOptions {
        bibs: vec![a.display().to_string(), b.display().to_string()],
        no_backup: true,
        ..opts()
    };
    run_real(&main, &o).unwrap();
    assert!(read(&a).contains("@article{k-lp-84,"));
    assert!(read(&b).contains("% former-key: lamport94"));
    assert!(read(&main).starts_with("\\cite{k-lp-84, l-"));
    assert!(!dir.path().join("a.bib.bak").exists());
}

#[test]
fn test_fix_keys_swap_failure_restores_every_file() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let dir = tempfile::tempdir().unwrap();
    let original_bib = format!("{KNUTH}\n{LAMPORT}");
    let (main, refs, intro) = paper(dir.path(), &original_bib);
    let before = (read(&main), read(&intro));
    let mut calls = 0;
    let mut failing = |temp: tempfile::NamedTempFile, path: &Path| {
        calls += 1;
        anyhow::ensure!(calls < 2, "simulated disk failure");
        crate::fs_utils::persist_staged(temp, path)
    };
    let mut env = RunEnv {
        protected_bib: None,
        swap: &mut failing,
    };
    let err = run_with(main.to_str().unwrap(), &opts(), &mut env).unwrap_err();
    assert!(format!("{err:#}").contains("simulated disk failure"));
    assert!(format!("{err:#}").contains("nothing was changed"));
    assert_eq!(read(&refs), original_bib);
    assert_eq!(before, (read(&main), read(&intro)));
    let leftovers: Vec<_> = fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
        .filter(|n| n.starts_with(".tmp"))
        .collect();
    assert!(leftovers.is_empty(), "{leftovers:?}");
}

#[test]
fn test_fix_keys_failure_after_rename_restores_that_file_too() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    // The last swap renames its file into place and then fails (as a failed
    // directory sync would); every file, that one included, is restored.
    let dir = tempfile::tempdir().unwrap();
    let original_bib = format!("{KNUTH}\n{LAMPORT}");
    let (main, refs, intro) = paper(dir.path(), &original_bib);
    let before = (read(&main), read(&intro));
    let mut calls = 0;
    let mut failing = |temp: tempfile::NamedTempFile, path: &Path| {
        calls += 1;
        crate::fs_utils::persist_staged(temp, path)?;
        anyhow::ensure!(calls < 3, "simulated sync failure");
        Ok(())
    };
    let mut env = RunEnv {
        protected_bib: None,
        swap: &mut failing,
    };
    let err = run_with(main.to_str().unwrap(), &opts(), &mut env).unwrap_err();
    assert!(format!("{err:#}").contains("simulated sync failure"));
    assert_eq!(read(&refs), original_bib);
    assert_eq!(before, (read(&main), read(&intro)));
}

#[test]
fn test_fix_keys_dry_run_writes_nothing() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let dir = tempfile::tempdir().unwrap();
    let original_bib = format!("{KNUTH}\n{LAMPORT}");
    let (main, refs, intro) = paper(dir.path(), &original_bib);
    let before = (read(&main), read(&intro));
    let o = FixKeysOptions {
        dry_run: true,
        ..opts()
    };
    run_real(&main, &o).unwrap();
    assert_eq!(read(&refs), original_bib);
    assert_eq!(before, (read(&main), read(&intro)));
    let names: Vec<_> = fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
        .collect();
    assert!(
        names
            .iter()
            .all(|n| !n.ends_with(".bak") && !n.ends_with(".lock")),
        "{names:?}"
    );
}

const MACRO_BIB: &str = r#"% user header comment
@preamble{ " \providecommand{\Erdos}{Erd{\H o}s} " }
@string{IPL = {Inform. Process. Lett.}}
@string{UNUSED = "Never referenced"}
@string{redefined = "first"}
@string{redefined = "second"}

% note above the entry
@article{erdos46,
  author = {Paul Erd{\H o}s},
  title = {On Sets of Distances},
  journal = IPL,
  month = jan,
  year = 1946
}
"#;

#[test]
fn test_fix_keys_preserves_macros_preambles_and_comments() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let dir = tempfile::tempdir().unwrap();
    let refs = dir.path().join("refs.bib");
    fs::write(&refs, MACRO_BIB).unwrap();
    let main = dir.path().join("main.tex");
    fs::write(&main, "\\cite{erdos46}\n\\bibliography{refs}\n").unwrap();

    run_real(&main, &opts()).unwrap();
    let bib = read(&refs);
    for needle in [
        "% user header comment",
        "\\providecommand{\\Erdos}",
        "Inform. Process. Lett.",
        "Never referenced",
        "@string{redefined = {first}}",
        "@string{redefined = {second}}",
        "% note above the entry",
        "% former-key: erdos46",
    ] {
        assert!(bib.contains(needle), "missing {needle:?} in:\n{bib}");
    }
    let journal = bib
        .lines()
        .find(|l| l.trim_start().starts_with("journal"))
        .unwrap();
    assert!(
        journal.trim_end().trim_end_matches(',').ends_with("= IPL"),
        "{journal}"
    );
    let month = bib
        .lines()
        .find(|l| l.trim_start().starts_with("month"))
        .unwrap();
    assert!(
        month.trim_end().trim_end_matches(',').ends_with("= jan"),
        "{month}"
    );
    assert!(!read(&main).contains("erdos46"));
}

#[test]
fn test_fix_keys_requires_a_bibliography() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let dir = tempfile::tempdir().unwrap();
    let main = dir.path().join("main.tex");
    fs::write(&main, "\\cite{x}\n\\bibliography{missing}\n").unwrap();
    let err = run_real(&main, &opts()).unwrap_err().to_string();
    assert!(err.contains("No bibliography found"), "{err}");
    assert!(err.contains("-b"), "{err}");
}

#[test]
fn test_fix_keys_refuses_discovered_main_bibliography() {
    let dir = tempfile::tempdir().unwrap();
    let (main, refs, _) = paper(dir.path(), KNUTH);
    let protected = refs.canonicalize().unwrap();
    let err = resolve_bib_paths(&main, &[], Some(&protected))
        .unwrap_err()
        .to_string();
    assert!(err.contains("main bibliography"), "{err}");
    let explicit = [refs.display().to_string()];
    let ok = resolve_bib_paths(&main, &explicit, Some(&protected)).unwrap();
    assert_eq!(ok, vec![protected]);
}

#[test]
fn test_fix_keys_keeps_historical_former_keys() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    // A rename recorded by an earlier run still updates stale citations.
    let dir = tempfile::tempdir().unwrap();
    let refs = dir.path().join("refs.bib");
    fs::write(
        &refs,
        format!(
            "% former-key: knuth-old\n{}",
            KNUTH.replace("knuth1984", "k-lp-84")
        ),
    )
    .unwrap();
    let main = dir.path().join("main.tex");
    fs::write(&main, "\\cite{knuth-old}\n\\bibliography{refs}\n").unwrap();
    run_real(&main, &opts()).unwrap();
    assert_eq!(read(&main), "\\cite{k-lp-84}\n\\bibliography{refs}\n");
}

#[test]
fn test_fix_keys_backup_replaces_older_bak_so_undo_reverts_this_run() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let dir = tempfile::tempdir().unwrap();
    let original = format!("{KNUTH}\n{LAMPORT}");
    let (main, refs, _intro) = paper(dir.path(), &original);
    let bak = dir.path().join("refs.bib.bak");
    fs::write(&bak, "stale backup from an earlier write\n").unwrap();

    run_real(&main, &opts()).unwrap();
    assert_eq!(read(&bak), original);

    // A second run changes nothing, so the undo state stays.
    let rekeyed = read(&refs);
    run_real(&main, &opts()).unwrap();
    assert_eq!(read(&refs), rekeyed);
    assert_eq!(read(&bak), original);
}

#[test]
fn test_fix_keys_failed_run_keeps_the_earlier_backup() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    // A failing run restores every file and must not overwrite the undo
    // state of an earlier write.
    let dir = tempfile::tempdir().unwrap();
    let original_bib = format!("{KNUTH}\n{LAMPORT}");
    let (main, refs, _intro) = paper(dir.path(), &original_bib);
    let bak = dir.path().join("refs.bib.bak");
    fs::write(&bak, "OLDER STATE\n").unwrap();
    let mut calls = 0;
    let mut failing = |temp: tempfile::NamedTempFile, path: &Path| {
        calls += 1;
        anyhow::ensure!(calls < 2, "simulated disk failure");
        crate::fs_utils::persist_staged(temp, path)
    };
    let mut env = RunEnv {
        protected_bib: None,
        swap: &mut failing,
    };
    run_with(main.to_str().unwrap(), &opts(), &mut env).unwrap_err();
    assert_eq!(read(&refs), original_bib);
    assert_eq!(read(&bak), "OLDER STATE\n");
    assert!(!dir.path().join("main.tex.bak").exists());
    assert!(!dir.path().join("chapters/intro.tex.bak").exists());
}

#[test]
fn test_fix_keys_refuses_keys_differing_only_in_case() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    // BibTeX resolves `Smith20` and `smith20` to the same (\cite cites the
    // first), so no single rewrite is correct: the run must stop and
    // change nothing, as it does for exact duplicate keys.
    let dir = tempfile::tempdir().unwrap();
    let bib = "@article{Smith20, author = {Ann Smith}, title = {Alpha Results}, year = {2020}}\n\
               @article{smith20, author = {Bob Jones}, title = {Beta Methods}, year = {2021}}\n";
    let (main, refs, _intro) = paper(dir.path(), bib);
    let tex_before = read(&main);
    let err = run_real(&main, &opts()).unwrap_err().to_string();
    assert!(err.contains("Duplicate key 'smith20'"), "{err}");
    assert_eq!(read(&refs), bib);
    assert_eq!(read(&main), tex_before);
    assert!(!dir.path().join("refs.bib.bak").exists());
}

#[test]
fn test_fix_keys_dry_run_creates_no_lock_or_backup_files() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let dir = tempfile::tempdir().unwrap();
    let (main, _refs, _intro) = paper(dir.path(), &format!("{KNUTH}\n{LAMPORT}"));
    let mut o = opts();
    o.dry_run = true;
    run_real(&main, &o).unwrap();
    for stray in [
        "refs.bib.lock",
        "main.tex.lock",
        "refs.bib.bak",
        "main.tex.bak",
    ] {
        assert!(
            !dir.path().join(stray).exists(),
            "{stray} must not be created"
        );
    }
}

#[test]
fn test_fix_keys_saves_report_and_detects_staleness() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let dir = tempfile::tempdir().unwrap();
    let cache_dir = dir.path().join("reports");
    let _cache_env = crate::config::TestEnvGuard::set("DIDER_REPORT_CACHE_DIR", &cache_dir);
    let (main, refs, _intro) = paper(dir.path(), &format!("{KNUTH}\n{LAMPORT}"));

    run_real(&main, &opts()).unwrap();
    let loaded = crate::report_cache::load_report("latex_rekey", &main).unwrap();
    assert!(loaded.is_fresh());
    assert_eq!(
        loaded.report.status,
        crate::report_cache::ReportStatus::Passed
    );
    assert!(loaded.report.headline.starts_with("PASSED"));

    // Modify refs.bib -> cached rekey report becomes stale.
    let mut updated = read(&refs);
    updated.push_str("\n@misc{extra, title={Extra}}\n");
    fs::write(&refs, updated).unwrap();
    let stale = crate::report_cache::load_report("latex_rekey", &main).unwrap();
    assert!(!stale.is_fresh());
    assert_eq!(stale.stale_files, vec!["refs.bib"]);
}
