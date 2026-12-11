use super::*;
use crate::config::TEST_ENV_MUTEX;
use crate::models::BibEntry;

/// A paper bibliography exercising macros (one transitive, one unused, one
/// redefined), a preamble, a user comment, a crossref parent, and an
/// uncited entry.
const PAPER_BIB: &str = r#"% my notes on the paper bibliography
@preamble{"\providecommand{\noopsort}[1]{}"}
@string{JBASE = "Journal of"}
@string{JCG = JBASE # " Computational Geometry"}
@string{JCG = JBASE # " Comp. Geometry"}
@string{UNUSEDMAC = "Never Referenced"}

@article{alpha,
  author = {Ann Author},
  title = {Alpha Results},
  journal = JCG,
  year = {2020},
  volume = {1},
  pages = {1--10},
}

@inproceedings{beta,
  author = {Bob Writer},
  title = {Beta Methods},
  booktitle = {Proceedings of the Conference},
  year = {2020},
  crossref = {conf20},
  pages = {11--20},
}

@proceedings{conf20,
  title = {Proceedings of the Conference},
  booktitle = {Proceedings of the Conference},
  editor = {Carl Editor},
  year = {2020},
  publisher = {Pub},
}

@misc{gamma,
  author = {Gil Uncited},
  title = {Gamma Notes},
  year = {2019},
}
"#;

struct Paper {
    dir: tempfile::TempDir,
    tex: PathBuf,
    bib: PathBuf,
}

/// `paper.tex` cites `alpha` and `\input`s `sec/intro.tex`, which cites
/// `beta` plus `extra_cite` when given.
fn write_paper(extra_cite: Option<&str>) -> Paper {
    let dir = tempfile::tempdir().unwrap();
    let tex = dir.path().join("paper.tex");
    let bib = dir.path().join("refs.bib");
    std::fs::create_dir_all(dir.path().join("sec")).unwrap();
    std::fs::write(
        &tex,
        "\\documentclass{article}\n\\begin{document}\nSee \\cite{alpha}.\n\\input{sec/intro}\n\\bibliography{refs}\n\\end{document}\n",
    )
    .unwrap();
    let extra = extra_cite.map_or(String::new(), |k| format!(" and \\cite{{{k}}}"));
    std::fs::write(
        dir.path().join("sec/intro.tex"),
        format!("Intro \\citep{{beta}}{extra}.\n"),
    )
    .unwrap();
    std::fs::write(&bib, PAPER_BIB).unwrap();
    Paper { dir, tex, bib }
}

fn args(paper: &Paper, output: Option<&Path>) -> PreflightArgs {
    PreflightArgs {
        file: paper.tex.to_string_lossy().to_string(),
        bib: Some(paper.bib.to_string_lossy().to_string()),
        output: output.map(|p| p.to_string_lossy().to_string()),
        no_audit: true,
    }
}

fn args_without_bib(paper: &Paper, output: Option<&Path>) -> PreflightArgs {
    let mut cmd = args(paper, output);
    cmd.bib = None;
    cmd
}

fn snapshot(paper: &Paper) -> (String, String, String) {
    (
        std::fs::read_to_string(&paper.tex).unwrap(),
        std::fs::read_to_string(paper.dir.path().join("sec/intro.tex")).unwrap(),
        std::fs::read_to_string(&paper.bib).unwrap(),
    )
}

#[tokio::test]
async fn test_preflight_passes_writes_minimal_bib_and_keeps_inputs() {
    let _lock = TEST_ENV_MUTEX.lock().await;
    let paper = write_paper(None);
    let before = snapshot(&paper);
    let out = paper.dir.path().join("submission.bib");

    run(args(&paper, Some(&out))).await.unwrap();

    assert_eq!(snapshot(&paper), before, "inputs must stay byte-identical");
    let written = std::fs::read_to_string(&out).unwrap();
    let db = crate::parser::parse_bib(&written).unwrap();
    let keys: Vec<&str> = db.entries.iter().map(|e| e.key.as_str()).collect();
    assert_eq!(keys, ["alpha", "beta", "conf20"], "{written}");
    let macro_names: Vec<&str> = db.macros.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(macro_names, ["JBASE", "JCG", "JCG"], "{written}");
    assert!(written.contains("Comp. Geometry"), "{written}");
    assert!(!written.contains("UNUSEDMAC"), "{written}");
    assert!(written.contains("\\noopsort"), "{written}");
    assert_eq!(
        crate::formatter::format_bibliography(&db),
        written,
        "the extracted bibliography must already be in canonical form"
    );
}

#[tokio::test]
async fn test_preflight_passes_when_crossref_parent_supplies_required_fields() {
    let _lock = TEST_ENV_MUTEX.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let tex = dir.path().join("paper.tex");
    let bib = dir.path().join("refs.bib");
    std::fs::write(&tex, "\\cite{paper}\n\\bibliography{refs}\n").unwrap();
    // `paper` has no booktitle or year of its own: both come from the
    // crossref parent (its title is the booktitle, its year inherited).
    std::fs::write(
        &bib,
        "@inproceedings{paper,\n\
           author = {Ann Author},\n\
           title = {Beta Methods},\n\
           crossref = {conf20},\n\
           pages = {1--10},\n\
         }\n\n\
         @proceedings{conf20,\n\
           title = {Proceedings of the Conference},\n\
           editor = {Carl Editor},\n\
           year = {2020},\n\
           publisher = {Pub},\n\
         }\n",
    )
    .unwrap();
    let paper = Paper { dir, tex, bib };
    let out = paper.dir.path().join("submission.bib");

    run(args(&paper, Some(&out))).await.unwrap();

    // The extraction includes the crossref target, after its referrer.
    let written = std::fs::read_to_string(&out).unwrap();
    let db = crate::parser::parse_bib(&written).unwrap();
    let keys: Vec<&str> = db.entries.iter().map(|e| e.key.as_str()).collect();
    assert_eq!(keys, ["paper", "conf20"], "{written}");
}

#[tokio::test]
async fn test_preflight_without_output_writes_nothing() {
    let _lock = TEST_ENV_MUTEX.lock().await;
    let paper = write_paper(None);
    let listing = |dir: &Path| {
        let mut names: Vec<_> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        names.sort();
        names
    };
    let before = listing(paper.dir.path());
    run(args(&paper, None)).await.unwrap();
    assert_eq!(listing(paper.dir.path()), before);
}

#[tokio::test]
async fn test_preflight_fails_on_missing_citation_in_input_file() {
    let _lock = TEST_ENV_MUTEX.lock().await;
    let paper = write_paper(Some("nosuchkey"));
    let before = snapshot(&paper);
    let out = paper.dir.path().join("submission.bib");

    let err = run(args(&paper, Some(&out))).await.unwrap_err().to_string();

    assert!(err.contains("1 missing citation(s)"), "{err}");
    assert_eq!(snapshot(&paper), before);
    // The extracted bibliography of the resolvable keys is still produced.
    let written = std::fs::read_to_string(&out).unwrap();
    assert!(written.contains("@article{alpha,"), "{written}");
}

#[tokio::test]
async fn test_preflight_refuses_to_overwrite_inputs() {
    let _lock = TEST_ENV_MUTEX.lock().await;
    let paper = write_paper(None);
    let before = snapshot(&paper);
    let input = paper.dir.path().join("sec/intro.tex");
    for target in [paper.bib.clone(), paper.tex.clone(), input] {
        let err = run(args(&paper, Some(&target)))
            .await
            .unwrap_err()
            .to_string();
        assert!(err.contains("Refusing to overwrite"), "{err}");
    }
    assert_eq!(snapshot(&paper), before);
    assert!(!paper.dir.path().join("refs.bib.bak").exists());
}

#[tokio::test]
async fn test_preflight_output_creates_missing_parent_directory() {
    let _lock = TEST_ENV_MUTEX.lock().await;
    let paper = write_paper(None);
    let out = paper.dir.path().join("sub/dir/submission.bib");
    run(args(&paper, Some(&out))).await.unwrap();
    assert!(
        std::fs::read_to_string(&out)
            .unwrap()
            .contains("@article{alpha,")
    );
}

#[tokio::test]
async fn test_preflight_output_to_existing_directory_fails_without_writing() {
    let _lock = TEST_ENV_MUTEX.lock().await;
    let paper = write_paper(None);
    let before = snapshot(&paper);
    let out_dir = paper.dir.path().join("outdir.bib");
    std::fs::create_dir(&out_dir).unwrap();
    let res = run(args(&paper, Some(&out_dir))).await;
    assert!(res.is_err());
    assert!(out_dir.is_dir());
    assert_eq!(snapshot(&paper), before);
}

#[cfg(unix)]
#[tokio::test]
async fn test_preflight_refuses_output_symlink_to_source_bib() {
    let _lock = TEST_ENV_MUTEX.lock().await;
    let paper = write_paper(None);
    let before = snapshot(&paper);
    let link = paper.dir.path().join("link.bib");
    std::os::unix::fs::symlink(&paper.bib, &link).unwrap();
    let err = run(args(&paper, Some(&link)))
        .await
        .unwrap_err()
        .to_string();
    assert!(err.contains("Refusing to overwrite"), "{err}");
    assert_eq!(snapshot(&paper), before);
    assert!(!paper.dir.path().join("refs.bib.bak").exists());
}

#[tokio::test]
async fn test_preflight_rejects_embedded_thebibliography() {
    let _lock = TEST_ENV_MUTEX.lock().await;
    let paper = write_paper(None);
    std::fs::write(
        &paper.tex,
        "\\begin{document}\\cite{a}\n\\begin{thebibliography}{1}\n\\bibitem{a} A. Author. Title. 2020.\n\\end{thebibliography}\n\\end{document}\n",
    )
    .unwrap();
    let err = run(args(&paper, None)).await.unwrap_err().to_string();
    assert!(err.contains("thebibliography"), "{err}");
}

#[tokio::test]
async fn test_preflight_without_bib_uses_declared_bib_under_nocfg() {
    let _lock = TEST_ENV_MUTEX.lock().await;
    let _nocfg = crate::config::TestNocfgGuard::set(true);
    // `paper.tex` declares `\bibliography{refs}` next to `refs.bib`.
    let paper = write_paper(None);

    let (paths, explicit) = check_citations::resolve_bib_files(&paper.tex, None).unwrap();
    assert!(explicit, "a declared bibliography is the paper's own");
    assert_eq!(paths, vec![paper.bib.canonicalize().unwrap()]);
    let source = check_citations::load_source_bibs(&paths).unwrap();
    let cited =
        extract::effective_cited_keys(LatexParser::extract_citations(&paper.tex).unwrap(), &source);
    let citations = check(cited, &source, explicit);
    assert!(citations.missing.is_empty(), "{:?}", citations.missing);
    assert_eq!(citations.unused, Some(vec!["gamma".to_string()]));

    // End to end under `--nocfg`: no `-b` and no configuration needed.
    let out = paper.dir.path().join("submission.bib");
    run(args_without_bib(&paper, Some(&out))).await.unwrap();
    let written = std::fs::read_to_string(&out).unwrap();
    assert!(written.contains("@article{alpha,"), "{written}");
    assert!(!written.contains("@misc{gamma,"), "{written}");
}

#[tokio::test]
async fn test_preflight_without_bib_uses_every_declared_bib() {
    let _lock = TEST_ENV_MUTEX.lock().await;
    let _nocfg = crate::config::TestNocfgGuard::set(true);
    let dir = tempfile::tempdir().unwrap();
    let tex = dir.path().join("paper.tex");
    let refs = dir.path().join("refs.bib");
    let other = dir.path().join("other.bib");
    std::fs::write(
        &tex,
        "\\cite{alpha} \\cite{beta}\n\\bibliography{refs}\n\\addbibresource{other.bib}\n",
    )
    .unwrap();
    std::fs::write(
        &refs,
        "@misc{alpha, author = {Ann Author}, title = {Alpha Results}, year = {2020}}\n\
         @misc{refs_unused, author = {Rae Unused}, title = {Refs Unused}, year = {2019}}\n",
    )
    .unwrap();
    std::fs::write(
        &other,
        "@misc{beta, author = {Bob Writer}, title = {Beta Methods}, year = {2020}}\n\
         @misc{other_unused, author = {Otto Unused}, title = {Other Unused}, year = {2019}}\n",
    )
    .unwrap();
    let paper = Paper {
        dir,
        tex: tex.clone(),
        bib: refs.clone(),
    };

    let (paths, explicit) = check_citations::resolve_bib_files(&tex, None).unwrap();
    assert!(explicit);
    assert_eq!(paths.len(), 2, "{paths:?}");
    let source = check_citations::load_source_bibs(&paths).unwrap();
    assert!(source.get("alpha").is_some(), "first declared bib used");
    assert!(source.get("beta").is_some(), "second declared bib used");
    let cited =
        extract::effective_cited_keys(LatexParser::extract_citations(&tex).unwrap(), &source);
    let citations = check(cited, &source, explicit);
    assert!(citations.missing.is_empty(), "{:?}", citations.missing);
    assert_eq!(
        citations.unused,
        Some(vec!["refs_unused".to_string(), "other_unused".to_string()])
    );

    // `-o` must be refused against every declared bib, not just the first.
    let err = run(args_without_bib(&paper, Some(&other)))
        .await
        .unwrap_err()
        .to_string();
    assert!(err.contains("Refusing to overwrite"), "{err}");

    let out = paper.dir.path().join("submission.bib");
    run(args_without_bib(&paper, Some(&out))).await.unwrap();
    let written = std::fs::read_to_string(&out).unwrap();
    assert!(written.contains("@misc{alpha,"), "{written}");
    assert!(written.contains("@misc{beta,"), "{written}");
    assert!(!written.contains("refs_unused"), "{written}");
    assert!(!written.contains("other_unused"), "{written}");
}

#[tokio::test]
async fn test_preflight_explicit_bib_wins_over_declared_bib() {
    let _lock = TEST_ENV_MUTEX.lock().await;
    let paper = write_paper(None);
    let explicit_bib = paper.dir.path().join("explicit.bib");
    std::fs::write(
        &explicit_bib,
        "@article{alpha, author = {Ann Author}, title = {Explicit Alpha Title}, \
         journal = {Journal}, year = {2020}}\n\
         @inproceedings{beta, author = {Bob Writer}, title = {Beta Methods}, \
         booktitle = {Proceedings}, year = {2020}}\n",
    )
    .unwrap();

    let (paths, explicit) = check_citations::resolve_bib_files(
        &paper.tex,
        Some(explicit_bib.to_string_lossy().to_string()),
    )
    .unwrap();
    assert!(explicit);
    assert_eq!(paths, vec![explicit_bib.clone()]);

    let out = paper.dir.path().join("submission.bib");
    let mut cmd = args_without_bib(&paper, Some(&out));
    cmd.bib = Some(explicit_bib.to_string_lossy().to_string());
    run(cmd).await.unwrap();
    let written = std::fs::read_to_string(&out).unwrap();
    assert!(written.contains("Explicit Alpha Title"), "{written}");
    assert!(!written.contains("Alpha Results"), "{written}");
    assert!(!written.contains("@misc{gamma,"), "{written}");
}

#[tokio::test]
async fn test_preflight_without_declared_bib_or_config_keeps_nocfg_error() {
    let _lock = TEST_ENV_MUTEX.lock().await;
    let _nocfg = crate::config::TestNocfgGuard::set(true);
    let paper = write_paper(None);
    std::fs::write(&paper.tex, "\\cite{alpha}\n").unwrap();

    let err = check_citations::resolve_bib_files(&paper.tex, None)
        .unwrap_err()
        .to_string();
    assert!(
        err.contains("--nocfg ignores main_bib; pass the bibliography with --bib."),
        "{err}"
    );
    let err = run(args_without_bib(&paper, None))
        .await
        .unwrap_err()
        .to_string();
    assert!(
        err.contains("--nocfg ignores main_bib; pass the bibliography with --bib."),
        "{err}"
    );
}

#[test]
fn test_unused_entries_reported_only_for_explicit_bib() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let source = crate::parser::parse_bib(PAPER_BIB).unwrap();
    let cited = vec!["alpha".to_string(), "beta".to_string()];
    let own = check(cited.clone(), &source, true);
    assert_eq!(own.unused, Some(vec!["gamma".to_string()]));
    assert!(own.missing.is_empty());
    assert_eq!(check(cited, &source, false).unused, None);
}

#[test]
fn test_extraction_is_identical_under_both_parsers() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let cited = vec!["alpha".to_string(), "beta".to_string()];
    let render = |engine: crate::parser::Engine| {
        let source = engine.parse(PAPER_BIB).unwrap();
        crate::formatter::format_bibliography(&extract_minimal(&cited, &source))
    };
    let nom = render(crate::parser::Engine::Nom);
    assert_eq!(nom, render(crate::parser::Engine::Biblatex));
    assert!(nom.contains("@inproceedings{beta,"), "{nom}");
}

fn report_with(audit: AuditOutcome) -> Report {
    let source = crate::parser::parse_bib(PAPER_BIB).unwrap();
    let citations = check(vec!["alpha".to_string()], &source, true);
    let extracted = extract_minimal(&citations.cited, &source);
    Report {
        tex: "paper.tex".to_string(),
        tex_files: 1,
        bib: "refs.bib".to_string(),
        citations,
        extracted,
        destination: "not written".to_string(),
        lint: LintResult::default(),
        audit,
    }
}

const DEAD_DOI: &str = "10.1234/preflight_dead_doi_for_tests";

/// A client that fails instantly, so no lookup leaves the machine.
fn unreachable_client() -> Arc<reqwest::Client> {
    Arc::new(
        reqwest::Client::builder()
            .timeout(std::time::Duration::from_millis(1))
            .connect_timeout(std::time::Duration::from_millis(1))
            .build()
            .unwrap(),
    )
}

/// A source list naming no known registry: title searches query nothing
/// (an empty list would mean "all sources").
fn no_registries() -> Arc<Vec<String>> {
    Arc::new(vec!["none".to_string()])
}

fn entry_with_doi(key: &str) -> BibEntry {
    let mut entry = BibEntry::new(key, "article");
    for (field, value) in [
        (
            "title",
            "Xyzabc123 Nonexistent Fictional Preflight Query Qqqzzz",
        ),
        ("author", "Zzznonexistent Author"),
        ("year", "2024"),
        ("doi", DEAD_DOI),
    ] {
        entry.fields.insert(field.to_string(), value.to_string());
    }
    entry
}

#[tokio::test]
async fn test_fabricated_doi_fails_preflight() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let cache = DoiCache::new();
    cache.seed(DEAD_DOI, None).await;
    let sources = no_registries();
    let outcome = audit_entries(
        &[entry_with_doi("fake24")],
        unreachable_client(),
        sources,
        &cache,
        &CrossrefWorks::new(),
    )
    .await;

    let report = report_with(outcome);
    let text = report.render();
    assert!(text.contains("[ERROR] [fake24] DOI"), "{text}");
    assert!(text.contains("HTTP 404 on doi.org"), "{text}");
    assert!(
        text.trim_end()
            .ends_with("Result: FAIL (1 audit finding(s))"),
        "{text}"
    );
    assert_eq!(report.failures(), ["1 audit finding(s)"]);
}

#[tokio::test]
async fn test_unreachable_registries_pass_with_note() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let sources = no_registries();
    let outcome = audit_entries(
        &[entry_with_doi("offline24")],
        unreachable_client(),
        sources,
        &DoiCache::new(),
        &CrossrefWorks::new(),
    )
    .await;

    let report = report_with(outcome);
    let text = report.render();
    assert!(
        text.contains("0 verified, 1 unverified, 0 flagged"),
        "{text}"
    );
    assert!(text.contains("[WARN]  unverified: offline24"), "{text}");
    assert!(text.contains("Note: doi.org unreachable"), "{text}");
    assert!(text.trim_end().ends_with("Result: PASS"), "{text}");
}

#[test]
fn test_report_sections_and_failure_reasons() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let mut report = report_with(AuditOutcome::Skipped("skipped (--no-audit)".to_string()));
    report.citations.missing = vec!["ghost".to_string()];
    report.lint.errors.push("[alpha] broken".to_string());
    let text = report.render();
    for section in [
        "== Citations ==",
        "== Extracted bibliography ==",
        "== Lint ==",
        "== Registry audit ==",
    ] {
        assert!(text.contains(section), "{text}");
    }
    assert!(text.contains("[ERROR] missing: ghost"), "{text}");
    assert!(
        text.contains("[WARN]  3 unused entr(ies): beta, conf20, gamma"),
        "{text}"
    );
    assert!(text.contains("skipped (--no-audit)"), "{text}");
    assert!(
        text.trim_end()
            .ends_with("Result: FAIL (1 missing citation(s), 1 lint error(s))"),
        "{text}"
    );
}

#[test]
fn test_audit_skip_reasons() {
    use crate::transport::RequestPolicy;
    let online = RequestPolicy::offline().with_offline(false);
    assert_eq!(
        audit_skip_reason(true, &online, 3).as_deref(),
        Some("skipped (--no-audit)")
    );
    assert_eq!(
        audit_skip_reason(false, &RequestPolicy::offline(), 3).as_deref(),
        Some("skipped (network requests disabled)")
    );
    assert_eq!(
        audit_skip_reason(false, &RequestPolicy::cache_only(), 3).as_deref(),
        Some("skipped (network requests disabled)")
    );
    assert_eq!(
        audit_skip_reason(false, &online, 0).as_deref(),
        Some("skipped (no entries to verify)")
    );
    assert_eq!(audit_skip_reason(false, &online, 3), None);
}

fn verified_item(entry: BibEntry, fixed_doi: Option<&str>) -> AuditedItem {
    AuditedItem {
        entry,
        status: AuditStatus::Verified {
            source: "crossref".to_string(),
            resolved_title: "Alpha Results".to_string(),
            fixed_doi: fixed_doi.map(str::to_string),
        },
        banner: None,
        updates: Default::default(),
    }
}

#[test]
fn test_wrong_doi_of_verified_entry_fails_preflight() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let declared = entry_with_doi("alpha");
    let mut corrected = declared.clone();
    corrected
        .fields
        .insert("doi_wrong".to_string(), DEAD_DOI.to_string());
    corrected
        .fields
        .insert("doi".to_string(), "10.5555/real.record".to_string());
    let found = wrong_doi(
        &declared,
        &verified_item(corrected, Some("10.5555/real.record")),
    );
    assert_eq!(
        found,
        Some(WrongDoi {
            key: "alpha".to_string(),
            declared: DEAD_DOI.to_string(),
            registered: "10.5555/real.record".to_string(),
        })
    );

    // A doi_wrong recorded by an earlier `dider audit` run is not a new finding.
    let mut audited_before = declared.clone();
    audited_before
        .fields
        .insert("doi_wrong".to_string(), "10.1/old".to_string());
    assert_eq!(
        wrong_doi(
            &audited_before,
            &verified_item(audited_before.clone(), None)
        ),
        None
    );

    let report = report_with(AuditOutcome::Done {
        items: vec![verified_item(declared, None)],
        wrong_dois: found.into_iter().collect(),
        notes: Vec::new(),
    });
    let text = report.render();
    assert!(
        text.contains(&format!(
            "[ERROR] [alpha] DOI {DEAD_DOI} belongs to another record"
        )),
        "{text}"
    );
    assert!(
        text.contains("0 verified, 0 unverified, 1 flagged"),
        "{text}"
    );
    assert_eq!(report.failures(), ["1 audit finding(s)"]);
}

#[tokio::test]
async fn test_recorded_retraction_fails_preflight_without_crossref() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    // An earlier `dider audit` recorded a retraction; Crossref is not
    // queried this run (no registries), so the notice is carried over. The
    // DOI resolves from the seeded cache, so no request is sent.
    let mut entry = entry_with_doi("retracted24");
    let cache = DoiCache::new();
    cache.seed(DEAD_DOI, Some(entry.clone())).await;
    entry.fields.insert(
        "dider_update".to_string(),
        format!("RETRACTION doi:10.1000/ret via:crossref; for:{DEAD_DOI}"),
    );
    let outcome = audit_entries(
        &[entry],
        unreachable_client(),
        no_registries(),
        &cache,
        &CrossrefWorks::new(),
    )
    .await;
    let report = report_with(outcome);
    let text = report.render();
    assert!(
        text.contains("[ERROR] [retracted24] RETRACTION notice 10.1000/ret"),
        "{text}"
    );
    assert!(text.contains("not re-checked this run"), "{text}");
    assert!(
        text.contains("0 verified, 0 unverified, 1 flagged"),
        "{text}"
    );
    assert_eq!(report.failures(), ["1 audit finding(s)"]);
}

#[test]
fn test_recorded_retraction_fails_preflight_when_audit_is_skipped() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let mut report = report_with(AuditOutcome::Skipped("skipped (--no-audit)".to_string()));
    let alpha = report
        .extracted
        .entries
        .iter_mut()
        .find(|e| e.key == "alpha")
        .unwrap();
    alpha
        .fields
        .insert("doi".to_string(), "10.1000/alpha".to_string());
    alpha.fields.insert(
        "dider_update".to_string(),
        "RETRACTION doi:10.1000/ret; for:10.1000/alpha".to_string(),
    );
    let text = report.render();
    assert!(text.contains("skipped (--no-audit)"), "{text}");
    assert!(
        text.contains("[ERROR] [alpha] RETRACTION notice 10.1000/ret"),
        "{text}"
    );
    assert_eq!(report.failures(), ["1 audit finding(s)"]);

    // A field recorded for another DOI is stale and ignored.
    let alpha = report
        .extracted
        .entries
        .iter_mut()
        .find(|e| e.key == "alpha")
        .unwrap();
    alpha
        .fields
        .insert("doi".to_string(), "10.1000/other".to_string());
    assert!(report.failures().is_empty());
}

fn crossref_message(fixture: &str) -> serde_json::Value {
    let doc: serde_json::Value = serde_json::from_str(fixture).unwrap();
    doc["message"].clone()
}

#[tokio::test]
async fn test_crossref_retraction_fails_and_correction_is_a_note() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    const RETRACTED: &str =
        include_str!("../../test_fixtures/crossref/retracted_with_correction.json");
    const NOTICE: &str = include_str!("../../test_fixtures/crossref/retraction_notice.json");
    let works = CrossrefWorks::new();
    let (retracted_doi, notice_doi) = (
        "10.1016/s0140-6736(97)11096-0",
        "10.1016/s0140-6736(10)60175-4",
    );
    works
        .seed(retracted_doi, Some(crossref_message(RETRACTED)))
        .await;
    works.seed(notice_doi, Some(crossref_message(NOTICE))).await;
    let item = |key: &str, doi: &str| {
        let mut entry = entry_with_doi(key);
        entry.fields.insert("doi".to_string(), doi.to_string());
        verified_item(entry, None)
    };
    let mut items = vec![item("wakefield", retracted_doi), item("notice", notice_doi)];
    // Seeded answers: the check sends no request.
    audit::updates::check_publisher_updates(&mut items, unreachable_client(), &works, 2, true)
        .await;

    let report = report_with(AuditOutcome::Done {
        items,
        wrong_dois: Vec::new(),
        notes: Vec::new(),
    });
    let text = report.render();
    assert!(
        text.contains("[ERROR] [wakefield] RETRACTION notice 10.1016/s0140-6736(10)60175-4"),
        "{text}"
    );
    assert!(text.contains("CORRECTION notice"), "{text}");
    assert!(
        text.contains("Note: [notice] this DOI is itself a RETRACTION notice"),
        "{text}"
    );
    assert!(
        text.contains("1 verified, 0 unverified, 1 flagged"),
        "{text}"
    );
    assert_eq!(report.failures(), ["1 audit finding(s)"]);
}

#[tokio::test]
async fn test_audit_without_any_verification_is_noted_inconclusive() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let mut entry = entry_with_doi("nodoi24");
    entry.fields.remove("doi");
    let outcome = audit_entries(
        &[entry],
        unreachable_client(),
        no_registries(),
        &DoiCache::new(),
        &CrossrefWorks::new(),
    )
    .await;
    let report = report_with(outcome);
    let text = report.render();
    assert!(text.contains("Note: no entry could be verified"), "{text}");
    assert!(text.trim_end().ends_with("Result: PASS"), "{text}");
}

#[test]
fn test_long_key_lists_are_shortened() {
    let keys: Vec<String> = (0..25).map(|i| format!("k{i}")).collect();
    let listed = list_keys(&keys);
    assert!(listed.starts_with("k0, k1, "), "{listed}");
    assert!(listed.ends_with("k19, ... (5 more)"), "{listed}");
    assert_eq!(list_keys(&keys[..2]), "k0, k1");
}

#[tokio::test]
async fn test_nocfg_audit_notes_degraded_sources() {
    let _lock = TEST_ENV_MUTEX.lock().await;
    let _nocfg = crate::config::TestNocfgGuard::set(true);
    assert!(!audit::audit_sources(None).iter().any(|s| s == "gemini_ai"));
    let outcome = audit_entries(
        &[],
        unreachable_client(),
        no_registries(),
        &DoiCache::new(),
        &CrossrefWorks::new(),
    )
    .await;
    let AuditOutcome::Done { notes, .. } = outcome else {
        panic!("audit of no entries must complete");
    };
    assert!(notes.iter().any(|n| n.starts_with("--nocfg")), "{notes:?}");
}

#[tokio::test]
async fn test_nocite_star_cites_every_entry() {
    let _lock = TEST_ENV_MUTEX.lock().await;
    let paper = write_paper(None);
    std::fs::write(
        paper.dir.path().join("sec/intro.tex"),
        "Intro.\\nocite{*}\n",
    )
    .unwrap();
    let source = crate::parser::parse_bib(PAPER_BIB).unwrap();
    let cited =
        extract::effective_cited_keys(LatexParser::extract_citations(&paper.tex).unwrap(), &source);
    let citations = check(cited, &source, true);
    assert_eq!(citations.unused, Some(Vec::new()));
    assert!(citations.missing.is_empty());

    let out = paper.dir.path().join("submission.bib");
    run(args(&paper, Some(&out))).await.unwrap();
    let db = crate::parser::parse_bib(&std::fs::read_to_string(&out).unwrap()).unwrap();
    let mut keys: Vec<&str> = db.entries.iter().map(|e| e.key.as_str()).collect();
    keys.sort_unstable();
    assert_eq!(keys, ["alpha", "beta", "conf20", "gamma"]);
}

/// Restores the process working directory on drop (use under
/// `TEST_ENV_MUTEX`).
struct CwdGuard(PathBuf);

impl CwdGuard {
    fn enter(dir: &Path) -> Self {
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
async fn test_default_bib_is_the_one_latex_extract_reads() {
    let _lock = TEST_ENV_MUTEX.lock().await;
    let paper = write_paper(None);
    let config_dir = paper.dir.path().join("config");
    std::fs::create_dir_all(&config_dir).unwrap();
    std::fs::write(
        config_dir.join("config.toml"),
        format!("main_bib = {:?}\n", paper.bib.to_string_lossy()),
    )
    .unwrap();
    // A project main_bib that lacks every cited key: `latex extract` ignores
    // it in favour of the global main_bib, and so must preflight.
    let project = paper.dir.path().join("project");
    std::fs::create_dir_all(&project).unwrap();
    std::fs::write(project.join("local.bib"), "@misc{other, title={O}}\n").unwrap();
    let local = crate::config::LocalConfig {
        main_bib: Some("local.bib".to_string()),
        ..Default::default()
    };
    crate::config::Config::save_local_config(&project, &local).unwrap();
    let _env = crate::config::TestEnvGuard::set("DIDER_CONFIG_DIR", &config_dir);
    let _cwd = CwdGuard::enter(&project);

    let effective = crate::config::Config::get("main_bib").unwrap();
    assert!(effective.ends_with("local.bib"), "{effective}");
    let resolved = check_citations::resolve_bib_path_with(None, extract::configured_source_bib);
    assert_eq!(resolved.unwrap(), paper.bib.to_string_lossy());
    let mut no_bib = args(&paper, None);
    no_bib.bib = None;
    run(no_bib).await.unwrap();
}
