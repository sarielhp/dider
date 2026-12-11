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
