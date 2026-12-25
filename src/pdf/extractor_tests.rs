use super::*;

#[test]
fn test_extract_doi_regex_and_cleanup() {
    let sample = "See paper https://doi.org/10.1145/3372278.3390678. Also (10.1000/182;).";
    assert_eq!(
        extract_doi(sample),
        Some("10.1145/3372278.3390678".to_string())
    );

    let second = "DOI: 10.1016/j.artint.2020.103348, published in AIJ.";
    assert_eq!(
        extract_doi(second),
        Some("10.1016/j.artint.2020.103348".to_string())
    );
}

#[test]
fn test_extract_doi_strips_trailing_dot_and_glued_http_url() {
    // A DOI never ends with "." (sentence punctuation).
    assert_eq!(
        extract_doi("J. ACM, 1998. doi:10.1145/1008731.1008736."),
        Some("10.1145/1008731.1008736".to_string())
    );
    // A DOI value never contains "http" after its prefix: a URL glued
    // onto the DOI truncates at the nested URL.
    assert_eq!(
        extract_doi(
            "doi:10.4230/LIPIcs.SEA.2017.7.https://drops.dagstuhl.de/opus/volltexte/2017/7632/"
        ),
        Some("10.4230/LIPIcs.SEA.2017.7".to_string())
    );
    assert_eq!(
        extract_doi("doi:10.4230/LIPIcs.ICDT.2017.11.https://doi.org/10.4230/LIPIcs.ICDT.2017.11"),
        Some("10.4230/LIPIcs.ICDT.2017.11".to_string())
    );
}

#[test]
fn test_extract_arxiv_id_regex() {
    let sample1 = "Preprint available at arXiv: 2106.09685v2 [cs.CL].";
    assert_eq!(extract_arxiv_id(sample1), Some("2106.09685v2".to_string()));

    let sample2 = "See https://arxiv.org/abs/2305.18290 for details.";
    assert_eq!(extract_arxiv_id(sample2), Some("2305.18290".to_string()));

    let sample3 = "Classic paper arXiv:math/0303109 on Ricci flow.";
    assert_eq!(extract_arxiv_id(sample3), Some("math/0303109".to_string()));
}

#[test]
fn test_jstor_metadata_and_doi_extraction() {
    let jstor_text = "An Asymptotic Expression for the Number of Solutions of a General Class of Diophantine\nEquations\nAuthor(s): George E. Andrews\nSource: Transactions of the American Mathematical Society, Vol. 99, No. 2 (May, 1961), pp. 272-277\nStable URL: http://www.jstor.org/stable/1993396 .";
    let doi = extract_doi(jstor_text);
    assert_eq!(doi, Some("10.2307/1993396".to_string()));

    let (title, author) = extract_title_and_author(jstor_text);
    assert_eq!(
        title,
        Some(
            "An Asymptotic Expression for the Number of Solutions of a General Class of Diophantine Equations"
                .to_string()
        )
    );
    assert_eq!(author, Some("George E. Andrews".to_string()));
}

#[test]
fn test_extract_title_and_author_heuristic() {
    let text = "arXiv:2106.09685v1 [cs.CL] 17 Jun 2021\nLoRA: Low-Rank Adaptation of Large Language Models\nEdward J. Hu, Yelong Shen, Phillip Wallis\nMicrosoft Corporation\nAbstract\nAn important open problem...";
    let (title, author) = extract_title_and_author(text);
    assert_eq!(
        title,
        Some("LoRA: Low-Rank Adaptation of Large Language Models".to_string())
    );
    assert_eq!(
        author,
        Some("Edward J. Hu, Yelong Shen, Phillip Wallis".to_string())
    );
}

#[test]
fn test_extract_title_scanned_paper_with_journal_headers() {
    let text = "Mathematische\nAnnalen\nMath. Ann. 261, 515-534 (1982)\n© Springer-Verlag 1982\nFactoring Polynomials with Rational Coefficients\nA. K. Lenstra, H. W. Lenstra, Jr., and L. Lovász\nAbstract\nIn this paper...";
    let (title, author) = extract_title_and_author(text);
    assert_eq!(
        title,
        Some("Factoring Polynomials with Rational Coefficients".to_string())
    );
    assert_eq!(
        author,
        Some("A. K. Lenstra, H. W. Lenstra, Jr., and L. Lovász".to_string())
    );
}

#[test]
fn test_compute_relative_pdf_path() {
    let bib = Path::new("sub/refs.bib");
    let pdf = Path::new("sub/papers/doc.pdf");
    assert_eq!(compute_relative_pdf_path(bib, pdf), "papers/doc.pdf");

    let bib2 = Path::new("project/bib/main.bib");
    let pdf2 = Path::new("project/files/doc.pdf");
    assert_eq!(compute_relative_pdf_path(bib2, pdf2), "../files/doc.pdf");

    let bib3 = Path::new("main.bib");
    let pdf3 = Path::new("doc.pdf");
    assert_eq!(compute_relative_pdf_path(bib3, pdf3), "doc.pdf");
}

#[tokio::test]
#[ignore = "tier3"]
async fn test_pdf_digital_extraction_live() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let temp_dir = tempfile::tempdir().unwrap();
    let tex_file = temp_dir.path().join("paper.tex");
    let tex_content = r"
\documentclass{article}
\begin{document}
Title: Fast Matrix Multiplication Analysis
Authors: Virginia Williams and Renfei Xu
DOI: 10.1145/3618260.3649767
arXiv: 2305.18290
Abstract: In this paper we study algorithms and complexity for matrix operations.
\end{document}
";
    std::fs::write(&tex_file, tex_content).unwrap();

    let status = std::process::Command::new("pdflatex")
        .current_dir(temp_dir.path())
        .args(["-interaction=nonstopmode", "paper.tex"])
        .status();

    if let Ok(st) = status
        && st.success()
    {
        let pdf_path = temp_dir.path().join("paper.pdf");
        assert!(pdf_path.exists());
        let result = extract_text(&pdf_path, true).await.unwrap();
        assert!(result.is_digital);
        assert!(result.text.contains("Matrix Multiplication") || result.text.contains("10.1145"));

        let doi = extract_doi(&result.text);
        assert_eq!(doi, Some("10.1145/3618260.3649767".to_string()));

        let arxiv = extract_arxiv_id(&result.text);
        assert_eq!(arxiv, Some("2305.18290".to_string()));
    }
}

#[tokio::test]
async fn test_async_process_extractors() {
    let temp = tempfile::tempdir().unwrap();
    let fake_pdf = temp.path().join("nonexistent.pdf");
    assert!(extract_digital_text(&fake_pdf).await.is_none());
    assert!(render_page_to_png(&fake_pdf, temp.path()).await.is_err());

    let fake_png = temp.path().join("nonexistent.png");
    assert!(run_tesseract(&fake_png).await.is_err());
}

#[tokio::test]
async fn test_extract_text_rejects_non_pdf_input() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let temp = tempfile::tempdir().unwrap();
    let html = temp.path().join("paper.pdf");
    std::fs::write(&html, b"<!DOCTYPE html><html>paywall</html>").unwrap();
    let err = extract_text(&html, true).await.unwrap_err().to_string();
    assert!(err.contains("not a PDF file"), "{err}");
    let pdf = temp.path().join("real.pdf");
    std::fs::write(&pdf, b"%PDF-1.4\n").unwrap();
    assert!(has_pdf_header(&pdf));
    assert!(!has_pdf_header(&temp.path().join("missing.pdf")));
}

#[test]
fn test_cli_path_arg_guards_dash_prefixed_paths() {
    assert_eq!(cli_path_arg(Path::new("-o.pdf")), Path::new("./-o.pdf"));
    assert_eq!(cli_path_arg(Path::new("a/-b.pdf")), Path::new("a/-b.pdf"));
    assert_eq!(cli_path_arg(Path::new("/t/-b.pdf")), Path::new("/t/-b.pdf"));
}

#[test]
fn test_is_scanned_pdf_nonexistent() {
    let fake = PathBuf::from("/nonexistent/file.pdf");
    assert!(!is_scanned_pdf(&fake));
}

#[tokio::test]
async fn test_extract_scanned_pdf_ocr_caching() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let temp = tempfile::tempdir().unwrap();
    let pdf_file = temp.path().join("dummy_scanned.pdf");
    std::fs::write(&pdf_file, b"%PDF-1.4 dummy scanned pdf content").unwrap();

    let hash = crate::fs_utils::sha256_file(&pdf_file).unwrap();
    let cached_text = "Cached OCR text from previous extraction";
    let cache_key = format!("{}:page1", hash);

    crate::http_cache::global_cache()
        .set_ocr(&cache_key, 1, cached_text)
        .unwrap();

    let _policy_guard = crate::transport::TestGlobalPolicyGuard::set_no_cache(false);

    let res = extract_scanned_pdf(&pdf_file, true).await.unwrap();
    assert_eq!(res.text, cached_text);
    assert!(!res.is_digital);

    let res_alias = extract_ocr_fallback(&pdf_file, true).await.unwrap();
    assert_eq!(res_alias.text, cached_text);

    crate::transport::set_global_no_cache(true);
    let res_bypass = extract_scanned_pdf(&pdf_file, true).await;
    assert!(res_bypass.is_err());
}

#[tokio::test]
async fn test_ocr_cache_isolation_ai_vs_local() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let temp = tempfile::tempdir().unwrap();
    let pdf_file = temp.path().join("dummy_cache_isolation.pdf");
    std::fs::write(&pdf_file, b"%PDF-1.4 dummy isolation test").unwrap();

    let hash = crate::fs_utils::sha256_file(&pdf_file).unwrap();
    let local_text = "Local Tesseract OCR text";
    let ai_meta = crate::ai::ExtractedMetadata {
        title: Some("AI Enhanced Paper Title".to_string()),
        authors: vec!["AI Author".to_string()],
        venue: Some("AI Conference".to_string()),
        year: Some("2026".to_string()),
        doi: Some("10.1000/ai.test".to_string()),
        arxiv_id: None,
    };
    let ai_json = serde_json::to_string(&ai_meta).unwrap();

    let key_local = format!("{}:page1:local", hash);
    let key_ai = format!("{}:page1:ai", hash);

    crate::http_cache::global_cache()
        .set_ocr(&key_local, 1, local_text)
        .unwrap();
    crate::http_cache::global_cache()
        .set_ocr(&key_ai, 1, &ai_json)
        .unwrap();

    let _policy_guard = crate::transport::TestGlobalPolicyGuard::set_no_cache(false);

    let res_offline = extract_scanned_pdf(&pdf_file, true).await.unwrap();
    assert_eq!(res_offline.text, local_text);
    assert!(res_offline.ai_metadata.is_none());

    let res_ai = extract_scanned_pdf(&pdf_file, false).await.unwrap();
    assert_eq!(res_ai.ai_metadata, Some(ai_meta));
    assert!(res_ai.text.contains("AI Enhanced Paper Title"));
}

#[tokio::test]
async fn test_extract_title_and_author_0043() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let pdf = Path::new("examples/pdfs/0043.pdf");
    if !pdf.exists() {
        return;
    }
    let txt = extract_digital_text(pdf).await.unwrap();
    let (title, author) = extract_title_and_author(&txt);
    assert_eq!(
        title.as_deref(),
        Some("ON THE CHROMATIC NUMBER OF MULTIPLE INTERVAL GRAPHS AND OVERLAP GRAPHS")
    );
    assert_eq!(author.as_deref(), Some("A. GYARFAS"));
}

#[test]
fn test_fonts_indicate_scan_only_for_missing_or_ocr_fonts() {
    let header = "name                                 type              encoding         emb sub uni object ID\n------------------------------------ ----------------- ---------------- --- --- --- ---------\n";
    let digital_unembedded = format!(
        "{header}Times-Roman                          Type 1            WinAnsi          no  no  no       5  0\nHelvetica-Bold                       Type 1            WinAnsi          no  no  no       7  0\n"
    );
    let digital_embedded = format!(
        "{header}ABCDEF+CMR10                         Type 1C           Builtin          yes yes no       9  0\n"
    );
    let tesseract_layer = format!(
        "{header}GlyphLessFont                        CID TrueType      Identity-H       yes no  yes     12  0\n"
    );
    assert!(
        !fonts_indicate_scan(&digital_unembedded),
        "standard fonts are digital"
    );
    assert!(!fonts_indicate_scan(&digital_embedded));
    assert!(
        fonts_indicate_scan(&tesseract_layer),
        "OCR-only text layer is a scan"
    );
    assert!(
        fonts_indicate_scan(header),
        "no fonts at all means image pages"
    );
}

#[test]
fn test_tool_spawn_error_names_missing_tool_and_package() {
    let missing = std::io::Error::from(std::io::ErrorKind::NotFound);
    let msg = tool_spawn_error("tesseract", "tesseract-ocr", &missing).to_string();
    assert!(msg.contains("'tesseract' is not installed"), "{msg}");
    assert!(msg.contains("tesseract-ocr"), "{msg}");
    let denied = std::io::Error::from(std::io::ErrorKind::PermissionDenied);
    let msg = tool_spawn_error("pdftoppm", "poppler-utils", &denied).to_string();
    assert!(msg.starts_with("failed to run 'pdftoppm'"), "{msg}");
}

#[test]
fn test_extract_arxiv_id_subcategory_and_version() {
    assert_eq!(
        extract_arxiv_id("see arXiv:math.GT/0309136v2 for details"),
        Some("math.GT/0309136v2".to_string())
    );
    assert_eq!(
        extract_arxiv_id("https://arxiv.org/pdf/cs.DS/0102003v1"),
        Some("cs.DS/0102003v1".to_string())
    );
    assert_eq!(
        extract_arxiv_id("arXiv:hep-th/9901001"),
        Some("hep-th/9901001".to_string())
    );
}
