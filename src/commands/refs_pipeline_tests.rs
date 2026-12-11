#[allow(unused_imports)]
use super::*;
#[allow(unused_imports)]
use crate::commands::refs::CitationStatus;
#[allow(unused_imports)]
use crate::commands::refs_report::RefsRunLog;
#[allow(unused_imports)]
use crate::models::BibEntry;
#[allow(unused_imports)]
use std::path::Path;

#[tokio::test]
async fn test_refs_missing_file_bails() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    // `run` flips the global offline flag for its duration; restore the
    // policy captured here on drop (including on panic).
    let _policy_guard = crate::transport::TestGlobalPolicyGuard::set_offline(false);
    let temp_dir = tempfile::tempdir().unwrap();
    let log_file = temp_dir.path().join("missing_log.jsonl");
    let log_str = log_file.to_string_lossy().to_string();

    let res = run(&RefsArgs {
        pdf_file: "missing_paper.pdf",
        source: &[],
        output: None,
        main: false,
        audit: false,
        append: false,
        stdout: false,
        offline: true,
        no_enrich: true,
        no_ai: true,
        force_ocr: false,
        log: Some(&log_str),
    })
    .await;
    assert!(res.is_err());
    assert!(
        res.unwrap_err()
            .to_string()
            .contains("PDF paper file not found")
    );

    let content = std::fs::read_to_string(&log_file).unwrap();
    let logged: RefsRunLog = serde_json::from_str(content.trim()).unwrap();
    assert_eq!(logged.status, "error");
    assert!(logged.error.unwrap().contains("PDF paper file not found"));
}

fn generate_test_pdf(temp_dir: &Path) -> bool {
    let tex_file = temp_dir.join("paper.tex");
    let tex_content = r"
\documentclass{article}
\begin{document}
Test document.
\section*{References}
[1] D. E. Knuth. Literate Programming. The Computer Journal, 1984.
[2] A. Vaswani et al. Attention is all you need. NeurIPS, 2017.
\end{document}
";
    if std::fs::write(&tex_file, tex_content).is_err() {
        return false;
    }

    std::process::Command::new("pdflatex")
        .current_dir(temp_dir)
        .args(["-interaction=nonstopmode", "paper.tex"])
        .status()
        .is_ok_and(|st| st.success())
}

#[tokio::test]
#[ignore = "tier3"]
async fn test_refs_run_offline_and_audit_live_pdf() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let _policy_guard = crate::transport::TestGlobalPolicyGuard::set_offline(false);
    let temp_dir = tempfile::tempdir().unwrap();
    if generate_test_pdf(temp_dir.path()) {
        let pdf_path = temp_dir.path().join("paper.pdf");
        let out_bib = temp_dir.path().join("extracted.bib");
        let pdf_str = pdf_path.to_string_lossy().to_string();
        let out_str = out_bib.to_string_lossy().to_string();

        let res = run(&RefsArgs {
            pdf_file: &pdf_str,
            source: &[],
            output: Some(&out_str),
            main: false,
            audit: false,
            append: false,
            stdout: false,
            offline: true,
            no_enrich: true,
            no_ai: true,
            force_ocr: false,
            log: None,
        })
        .await;
        assert!(res.is_ok());
        assert!(out_bib.exists());
        let content = std::fs::read_to_string(&out_bib).unwrap();
        let db = crate::parser::parse_bib(&content).unwrap();
        assert_eq!(db.len(), 3);
        assert!(db.entries.iter().any(|e| e.fields.contains_key("file")));

        let res_audit = run(&RefsArgs {
            pdf_file: &pdf_str,
            source: &[],
            output: None,
            main: false,
            audit: true,
            append: false,
            stdout: false,
            offline: true,
            no_enrich: true,
            no_ai: true,
            force_ocr: false,
            log: None,
        })
        .await;
        assert!(res_audit.is_ok());

        let res_stdout = run(&RefsArgs {
            pdf_file: &pdf_str,
            source: &[],
            output: None,
            main: false,
            audit: false,
            append: false,
            stdout: true,
            offline: true,
            no_enrich: true,
            no_ai: true,
            force_ocr: false,
            log: None,
        })
        .await;
        assert!(res_stdout.is_ok());
    }
}

#[test]
fn test_build_paper_resolved_citation_sets_file_and_status() {
    let pdf_path = Path::new("/tmp/test_paper.pdf");
    let mut entry = BibEntry::new("smith2024test", "article");
    entry
        .fields
        .insert("title".to_string(), "A Great Paper".to_string());
    entry
        .fields
        .insert("doi".to_string(), "10.1234/test".to_string());

    let res = build_paper_resolved_citation(entry.clone(), pdf_path, None, false);
    assert_eq!(res.index, 0);
    assert_eq!(
        res.entry.fields.get("file").map(|s| s.as_str()),
        Some("test_paper.pdf")
    );
    assert!(matches!(
        res.status,
        CitationStatus::VerifiedCanonical { .. }
    ));

    let res_offline = build_paper_resolved_citation(entry, pdf_path, None, true);
    assert!(matches!(
        res_offline.status,
        CitationStatus::OfflineFallback
    ));
}

#[test]
fn test_build_paper_resolved_citation_empty_doi_is_not_verified() {
    let pdf_path = Path::new("/tmp/test_paper.pdf");
    let mut entry = BibEntry::new("smith2024test", "article");
    entry
        .fields
        .insert("title".to_string(), "A Great Paper".to_string());
    entry.fields.insert("doi".to_string(), String::new());
    let res = build_paper_resolved_citation(entry, pdf_path, None, false);
    assert!(matches!(res.status, CitationStatus::OfflineFallback));
}

fn refs_args<'a>(
    pdf_file: &'a str,
    output: Option<&'a str>,
    main: bool,
    append: bool,
    stdout: bool,
) -> RefsArgs<'a> {
    RefsArgs {
        pdf_file,
        source: &[],
        output,
        main,
        audit: false,
        append,
        stdout,
        offline: true,
        no_enrich: true,
        no_ai: true,
        force_ocr: false,
        log: None,
    }
}

#[tokio::test]
async fn output_equal_to_pdf_path_is_refused_before_any_write() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let _policy_guard = crate::transport::TestGlobalPolicyGuard::set_offline(false);
    let temp_dir = tempfile::tempdir().unwrap();
    let pdf_path = temp_dir.path().join("paper.pdf");
    std::fs::write(&pdf_path, b"%PDF-fake-content").unwrap();
    let pdf_str = pdf_path.to_string_lossy().to_string();
    let spellings = [
        pdf_str.clone(),
        format!("{}/./paper.pdf", temp_dir.path().display()),
        format!("{}/sub/../paper.pdf", temp_dir.path().display()),
    ];
    for output in &spellings {
        let args = refs_args(&pdf_str, Some(output), false, false, false);
        let err = run(&args).await.unwrap_err().to_string();
        assert!(
            err.contains("Refusing to overwrite the input PDF"),
            "{output} -> {err}"
        );
        assert_eq!(std::fs::read(&pdf_path).unwrap(), b"%PDF-fake-content");
    }
    assert!(!temp_dir.path().join("paper_refs.bib").exists());
}

#[tokio::test]
async fn output_equal_to_main_bib_is_refused_when_overwriting_or_with_main() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let _policy_guard = crate::transport::TestGlobalPolicyGuard::set_offline(false);
    let temp_dir = tempfile::tempdir().unwrap();
    let config_dir = temp_dir.path().join("config");
    std::fs::create_dir_all(&config_dir).unwrap();
    let _env_guard = crate::config::TestEnvGuard::set("DIDER_CONFIG_DIR", &config_dir);
    let main_bib = temp_dir.path().join("master.bib");
    let original = "@article{keep2020,\n  title = {Keep Me}\n}\n";
    std::fs::write(&main_bib, original).unwrap();
    crate::config::Config::set("main_bib", &main_bib.to_string_lossy()).unwrap();
    let pdf_path = temp_dir.path().join("paper.pdf");
    std::fs::write(&pdf_path, b"%PDF-fake-content").unwrap();
    let pdf_str = pdf_path.to_string_lossy().to_string();
    let main_str = main_bib.to_string_lossy().to_string();

    let overwrite = refs_args(&pdf_str, Some(&main_str), false, false, false);
    let err = run(&overwrite).await.unwrap_err().to_string();
    assert!(
        err.contains("Refusing to overwrite the configured main bibliography"),
        "{err}"
    );

    let with_main = refs_args(&pdf_str, Some(&main_str), true, true, false);
    let err = run(&with_main).await.unwrap_err().to_string();
    assert!(
        err.contains("configured main bibliography as -o while --main"),
        "{err}"
    );

    #[cfg(unix)]
    {
        let link = temp_dir.path().join("link.bib");
        std::os::unix::fs::symlink(&main_bib, &link).unwrap();
        let link_str = link.to_string_lossy().to_string();
        let via_link = refs_args(&pdf_str, Some(&link_str), false, false, false);
        let err = run(&via_link).await.unwrap_err().to_string();
        assert!(
            err.contains("Refusing to overwrite the configured main bibliography"),
            "{err}"
        );
    }

    assert_eq!(std::fs::read_to_string(&main_bib).unwrap(), original);
    assert!(!temp_dir.path().join("master.bib.bak").exists());
}

#[tokio::test]
async fn append_with_stdout_is_refused_before_any_write() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let _policy_guard = crate::transport::TestGlobalPolicyGuard::set_offline(false);
    let temp_dir = tempfile::tempdir().unwrap();
    let pdf_path = temp_dir.path().join("paper.pdf");
    std::fs::write(&pdf_path, b"%PDF-fake-content").unwrap();
    let pdf_str = pdf_path.to_string_lossy().to_string();
    let args = refs_args(&pdf_str, None, false, true, true);
    let err = run(&args).await.unwrap_err().to_string();
    assert!(err.contains("--append"), "{err}");
    assert!(err.contains("stdout"), "{err}");
    assert_eq!(std::fs::read(&pdf_path).unwrap(), b"%PDF-fake-content");
    assert!(!temp_dir.path().join("paper_refs.bib").exists());
}

#[tokio::test]
#[ignore = "design_question: `bibfile refs -E` shows `-o main.bib --append`, so appending to the configured main bibliography may be intended, yet naming main_bib as -o at all is dangerous (the overwrite form is refused); decide whether -o <main_bib> should be refused in every mode or only when overwriting/with --main"]
async fn design_question_output_equal_main_bib_with_append_is_refused() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let _policy_guard = crate::transport::TestGlobalPolicyGuard::set_offline(false);
    let temp_dir = tempfile::tempdir().unwrap();
    let config_dir = temp_dir.path().join("config");
    std::fs::create_dir_all(&config_dir).unwrap();
    let _env_guard = crate::config::TestEnvGuard::set("DIDER_CONFIG_DIR", &config_dir);
    let main_bib = temp_dir.path().join("master.bib");
    std::fs::write(&main_bib, "@article{keep2020,\n  title = {Keep Me}\n}\n").unwrap();
    crate::config::Config::set("main_bib", &main_bib.to_string_lossy()).unwrap();
    let pdf_path = temp_dir.path().join("paper.pdf");
    std::fs::write(&pdf_path, b"%PDF-fake-content").unwrap();
    let pdf_str = pdf_path.to_string_lossy().to_string();
    let main_str = main_bib.to_string_lossy().to_string();
    let args = refs_args(&pdf_str, Some(&main_str), false, true, false);
    let err = run(&args).await.unwrap_err().to_string();
    assert!(err.contains("main bibliography"), "{err}");
}

fn refs_cli_parse(args: &[&str]) -> Result<(), String> {
    use clap::Parser;
    let owned: Vec<String> = args.iter().map(|s| s.to_string()).collect();
    let proc = crate::cli::preprocess_args(&owned);
    crate::cli::Cli::try_parse_from(&proc)
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[test]
fn refs_cli_rejects_invalid_flag_combinations() {
    let rejected: Vec<Vec<&str>> = vec![
        vec!["dider", "bibfile", "refs"],
        vec!["dider", "bibfile", "refs", "paper.pdf", "extra.pdf"],
        vec!["dider", "bibfile", "refs", "paper.pdf", "--bogus"],
        vec![
            "dider",
            "bibfile",
            "refs",
            "paper.pdf",
            "-o",
            "a.bib",
            "-o",
            "b.bib",
        ],
        vec![
            "dider",
            "bibfile",
            "refs",
            "paper.pdf",
            "--log",
            "a.jsonl",
            "--log",
            "b.jsonl",
        ],
        vec![
            "dider",
            "bibfile",
            "refs",
            "paper.pdf",
            "--append",
            "--append",
        ],
        vec!["dider", "bibfile", "refs", "paper.pdf", "--main", "--main"],
        vec!["dider", "bibfile", "refs", "paper.pdf", "-o"],
        vec!["dider", "bibfile", "refs", "paper.pdf", "--source"],
    ];
    for args in &rejected {
        assert!(
            refs_cli_parse(args).is_err(),
            "should be rejected: {args:?}"
        );
    }
}

#[test]
fn refs_cli_accepts_documented_flag_combinations() {
    let accepted: Vec<Vec<&str>> = vec![
        vec!["dider", "bibfile", "refs", "paper.pdf"],
        vec!["dider", "bibfile", "refs", "paper.pdf", "-o", "-"],
        vec![
            "dider",
            "bibfile",
            "refs",
            "paper.pdf",
            "--main",
            "--offline",
            "--no-enrich",
            "--no-ai",
        ],
        vec![
            "dider",
            "bibfile",
            "refs",
            "paper.pdf",
            "--audit",
            "-o",
            "out.bib",
        ],
        vec!["dider", "bibfile", "refs", "paper.pdf", "--audit", "--main"],
        vec![
            "dider",
            "bibfile",
            "refs",
            "paper.pdf",
            "--append",
            "-o",
            "out.bib",
        ],
        vec![
            "dider",
            "bibfile",
            "refs",
            "paper.pdf",
            "-s",
            "a.bib",
            "-s",
            "b.bib",
        ],
        vec![
            "dider",
            "bibfile",
            "refs",
            "paper.pdf",
            "--force-ocr",
            "--no-ai",
            "--offline",
        ],
        vec![
            "dider",
            "bibfile",
            "refs",
            "paper.pdf",
            "--log",
            "run.jsonl",
            "--offline",
        ],
    ];
    for args in &accepted {
        assert!(refs_cli_parse(args).is_ok(), "should parse: {args:?}");
    }
}

#[tokio::test]
async fn maybe_sync_to_main_only_syncs_when_main_requested() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let temp_dir = tempfile::tempdir().unwrap();
    let config_dir = temp_dir.path().join("config");
    std::fs::create_dir_all(&config_dir).unwrap();
    let _env_guard = crate::config::TestEnvGuard::set("DIDER_CONFIG_DIR", &config_dir);
    let main_bib = temp_dir.path().join("master.bib");
    crate::config::Config::set("main_bib", &main_bib.to_string_lossy()).unwrap();

    fn hand_citation(key: &str, title: &str, verified: bool) -> ResolvedCitation {
        let mut entry = BibEntry::new(key, "article");
        entry.set_field("title", title);
        entry.set_field("author", "John Smith");
        entry.set_field("year", "2020");
        let status = if verified {
            CitationStatus::VerifiedCanonical {
                source: "crossref".to_string(),
                resolved_title: title.to_string(),
                is_preprint: false,
                entry: Some(entry.clone()),
            }
        } else {
            CitationStatus::OfflineFallback
        };
        ResolvedCitation {
            index: 1,
            parsed: ParsedReference::default(),
            status,
            entry,
        }
    }

    let resolved = vec![
        hand_citation("novel2020", "Novel Paper", true),
        hand_citation("bad2020", "Bad Paper", false),
    ];
    // Without --main (the audit-only path without it) nothing is written.
    let no_main = refs_args("paper.pdf", None, false, false, false);
    maybe_sync_to_main(&resolved, &no_main).await.unwrap();
    assert!(!main_bib.exists());

    // With --main, even on the audit-only path, verified entries sync and
    // unverified ones are quarantined by the sync itself.
    let with_main = refs_args("paper.pdf", None, true, false, false);
    maybe_sync_to_main(&resolved, &with_main).await.unwrap();
    let db = crate::parser::parse_bib(&std::fs::read_to_string(&main_bib).unwrap()).unwrap();
    assert_eq!(db.len(), 1);
    assert!(db.get("novel2020").is_some());
}
