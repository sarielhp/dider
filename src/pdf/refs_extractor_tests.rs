#[allow(unused_imports)]
use super::*;

#[test]
fn test_references_section_boundary_detection() {
    let doc = r"
1. Introduction
Modern machine learning relies heavily on attention mechanisms.

2. Related Work
Many variants exist.

References
[1] D. E. Knuth. Literate Programming. The Computer Journal, 1984.
[2] A. Vaswani et al. Attention is all you need. NeurIPS, 2017.

Appendix A. Proofs
Here are mathematical proofs.
";
    let sec = find_references_section(doc).expect("should find references section");
    assert!(sec.contains("[1] D. E. Knuth"));
    assert!(sec.contains("[2] A. Vaswani"));
    assert!(!sec.contains("Appendix A. Proofs"));
    assert!(!sec.contains("1. Introduction"));
}

#[test]
fn test_references_numbered_header_and_works_cited() {
    let doc = r"
Text before.
7. References
[1] Vaswani et al. 2017.
";
    let sec = find_references_section(doc).unwrap();
    assert!(sec.contains("[1] Vaswani"));

    let doc2 = r"
Works Cited
1. Smith, J. (2020). Title.
";
    let sec2 = find_references_section(doc2).unwrap();
    assert!(sec2.contains("1. Smith"));
}

#[test]
fn test_segmentation_bracketed_numeric_and_alpha() {
    let text = r"
[1] A. Vaswani, N. Shazeer, N. Parmar. Attention is all you need.
In NeurIPS, 2017.
[Knu84] Donald E. Knuth. Literate
Programming. The Computer Journal, 1984.
[Vas+17] A. Vaswani et al. Attention. 2017.
";
    let items = segment_reference_items(text);
    assert_eq!(items.len(), 3);
    assert!(items[0].starts_with("[1]"));
    assert!(items[0].contains("Attention is all you need. In NeurIPS, 2017."));
    assert!(items[1].starts_with("[Knu84]"));
    assert!(items[1].contains("Literate Programming."));
    assert!(items[2].starts_with("[Vas+17]"));
}

#[test]
fn test_segmentation_numbered_dot() {
    let text = r"
1. Knuth, D. E. (1984). Literate Programming.
   The Computer Journal, 27(2), 97-111.
2. Vaswani, A., et al. (2017). Attention is all you need.
   Advances in NIPS, 30.
";
    let items = segment_reference_items(text);
    assert_eq!(items.len(), 2);
    assert!(items[0].starts_with("1. Knuth"));
    assert!(items[1].starts_with("2. Vaswani"));
}

#[test]
fn test_segmentation_numbered_with_ocr_commas() {
    let text = r"
2. V. Barnett, The ordering of multivariate data, 1976.
3, J. L. Bentley, Decomposable searching problems, 1979.
4. J. L. Bentley, Divide and conquer, 1978.
";
    let items = segment_reference_items(text);
    assert_eq!(items.len(), 3);
    assert!(items[0].starts_with("2. V. Barnett"));
    assert!(items[1].starts_with("3, J. L. Bentley"));
    assert!(items[2].starts_with("4. J. L. Bentley"));
}

#[test]
fn test_segmentation_hanging_indent() {
    let text = r"
Knuth, D. E. (1984). Literate programming.
  The Computer Journal, 27(2), 97-111.
Vaswani, A. (2017). Attention is all you need.
  NeurIPS, 30.
";
    let items = segment_reference_items(text);
    assert_eq!(items.len(), 2);
    assert!(items[0].starts_with("Knuth, D. E."));
    assert!(items[1].starts_with("Vaswani, A."));
}

#[test]
fn test_clean_and_unwrap_hyphenation() {
    let raw = "A. Vaswani et al. Transfor-\n  mers in modern natural language pro-\ncessing. 2017.";
    let cleaned = clean_and_unwrap_reference(raw);
    assert_eq!(
        cleaned,
        "A. Vaswani et al. Transformers in modern natural language processing. 2017."
    );
}

#[tokio::test]
#[ignore = "tier3"]
async fn test_pdf_digital_references_extraction_live() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let temp_dir = tempfile::tempdir().unwrap();
    let tex_file = temp_dir.path().join("paper.tex");
    let tex_content = r"
\documentclass{article}
\begin{document}
Introduction to quantum computation and cryptography.
\section*{References}
[1] D. E. Knuth. Literate Programming. The Computer Journal, 1984.
[2] A. Vaswani et al. Attention is all you need. NeurIPS, 2017.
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
        let refs = extract_references(&pdf_path, true, false).await.unwrap();
        assert_eq!(refs.len(), 2);
        assert!(refs[0].contains("Knuth"));
        assert!(refs[1].contains("Vaswani"));
    }
}

#[test]
fn test_is_plausible_reference_accepts_valid_citations() {
    assert!(is_plausible_reference(
        "[1] D. E. Knuth. Literate Programming. The Computer Journal, 1984."
    ));
    assert!(is_plausible_reference(
        "Vaswani, A., et al. (2017). Attention is all you need. NeurIPS, 30."
    ));
    assert!(is_plausible_reference(
        "C. E. Shannon. A Mathematical Theory of Communication. Bell System Technical Journal, 1948."
    ));
}

#[test]
fn test_is_plausible_reference_rejects_math_formulas_and_proofs() {
    // Shannon 1948 equations / proofs
    let formula1 = "P(x) = \\sum_{y} P(x, y); H(X) = - \\sum P(x) \\log P(x);";
    assert!(!is_plausible_reference(formula1));

    let formula2 = "where \\int_{-\\infty}^{\\infty} f(x) dx = 1 and \\lambda \\ge 0;";
    assert!(!is_plausible_reference(formula2));

    let formula3 = "\\sum_{i=1}^{n} p_i = 1; \\quad \\lim_{n \\to \\infty} \\frac{1}{n} = 0;";
    assert!(!is_plausible_reference(formula3));
}

#[test]
fn test_is_plausible_reference_rejects_junk_lacking_tokens() {
    // Lacks 4-digit year and author / citation tokens
    assert!(!is_plausible_reference(
        "Just some general text in the appendix section."
    ));
    assert!(!is_plausible_reference(
        "Page 45 of document without reference header."
    ));
}

#[test]
fn test_is_ambiguous_reference_set() {
    assert!(is_ambiguous_reference_set(&[]));
    assert!(is_ambiguous_reference_set(&[
        "Single short line".to_string()
    ]));
    assert!(!is_ambiguous_reference_set(&[
        "[1] D. E. Knuth. Literate Programming. The Computer Journal, 1984.".to_string(),
        "[2] A. Vaswani et al. Attention is all you need. NeurIPS, 2017.".to_string(),
        "[3] C. E. Shannon. Communication theory. Bell System Tech J, 1948.".to_string(),
    ]));
}

#[test]
fn test_segmentation_single_letter_and_corrupt_brackets() {
    let text = r"
[C] S. A. Cook. The complexity of theorem-proving procedures. STOC, 1971.
[E] J. Edmonds. Paths, trees and flowers. Canad. J. Math., 1965.
[HI F. Harary. Graph Theory. Addison-Wesley, 1970.
ILl J. M. Lewis. Maximum subgraph problem. STOC, 1978.
IS] T. J. Schaefer. Complexity of satisfiability. STOC, 1978.
";
    let items = segment_reference_items(text);
    assert_eq!(items.len(), 5);
    assert!(items[0].contains("Cook"));
    assert!(items[1].contains("Edmonds"));
    assert!(items[2].contains("Harary"));
    assert!(items[3].contains("Lewis"));
    assert!(items[4].contains("Schaefer"));
}

#[test]
fn test_fuzzy_references_header_and_tail_termination() {
    let text = r"
Some earlier section of the paper.
REFF&ENCES
1. C. E. Kim. Cellular convexity. IEEE PAMI, 1981.
2. M. Minsky and S. Papert. Perceptrons. MIT Press, 1968.
Author's address:
J. Sklansky, UC Irvine, CA.
";
    let items = extract_items_from_text(text);
    assert_eq!(items.len(), 2);
    assert!(items[0].contains("C. E. Kim"));
    assert!(items[1].contains("Minsky"));
    assert!(!items.iter().any(|i| i.contains("Irvine")));
}

#[tokio::test]
async fn test_extract_tail_ocr_fallback_caching() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let temp = tempfile::tempdir().unwrap();
    let pdf_file = temp.path().join("dummy_tail_ocr.pdf");
    std::fs::write(&pdf_file, b"%PDF-1.4 dummy pdf for tail ocr").unwrap();

    let hash = crate::fs_utils::sha256_file(&pdf_file).unwrap();
    let cached_text =
        "[1] J. Doe. Paper Title. Nature, 2020.\n[2] B. Smith. Book Title. MIT Press, 2021.\n";
    let cache_key = format!("{}:tail_refs", hash);

    crate::http_cache::global_cache()
        .set_ocr(&cache_key, 2, cached_text)
        .unwrap();

    let _policy_guard = crate::transport::TestGlobalPolicyGuard::set_no_cache(false);

    let res = extract_tail_ocr_fallback(&pdf_file, true).await.unwrap();
    assert_eq!(res, cached_text);

    crate::transport::set_global_no_cache(true);
    let res_bypass = extract_tail_ocr_fallback(&pdf_file, true).await;
    assert!(res_bypass.is_err());
}

#[tokio::test]
async fn test_scoped_ocr_cache_keys_page1_and_tail_refs_independence() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let temp = tempfile::tempdir().unwrap();
    let pdf_file = temp.path().join("dummy_scoped_independence.pdf");
    std::fs::write(&pdf_file, b"%PDF-1.4 dummy scoped pdf").unwrap();

    let hash = crate::fs_utils::sha256_file(&pdf_file).unwrap();
    let page1_text = "Title: Scanned Paper Title\nAuthor: First Author\n";
    let tail_refs_text = "[1] Reference A. 2020.\n[2] Reference B. 2021.\n";

    let page1_key = format!("{}:page1", hash);
    let tail_key = format!("{}:tail_refs", hash);

    crate::http_cache::global_cache()
        .set_ocr(&page1_key, 1, page1_text)
        .unwrap();
    crate::http_cache::global_cache()
        .set_ocr(&tail_key, 2, tail_refs_text)
        .unwrap();

    let _policy_guard = crate::transport::TestGlobalPolicyGuard::set_no_cache(false);

    let res_page1 = crate::pdf_extractor::extract_scanned_pdf(&pdf_file, true)
        .await
        .unwrap();
    let res_tail = extract_tail_ocr_fallback(&pdf_file, true).await.unwrap();

    assert_eq!(res_page1.text, page1_text);
    assert_eq!(res_tail, tail_refs_text);
    assert_ne!(res_page1.text, res_tail);
}

#[test]
fn test_references_header_preceded_by_column_text() {
    let text = "Previous line in column 1.\n...point of intersec- References\n[1] A. Vaswani et al. Attention is all you need. 2017.\n[2] D. E. Knuth. Literate Programming. 1984.\n";
    let sec = find_references_section(text).expect("should find references section");
    assert!(sec.starts_with("[1] A. Vaswani"));
    assert!(sec.contains("[2] D. E. Knuth"));
    assert!(!sec.contains("point of intersec"));
}

#[test]
fn test_first_header_in_tail_cluster_selection() {
    let p1 = "Content of document before bibliography...\n".repeat(50);
    let p235_header = "\nBIBLIOGRAPHY\n[1] Author A. Title A. 1980.\n";
    let p236_running = "\n236 Bibliography\n[2] Author B. Title B. 1981.\n";
    let doc = format!("{}{}{}", p1, p235_header, p236_running);

    let sec = find_references_section(&doc).expect("should find bibliography section");
    assert!(sec.contains("[1] Author A"));
    assert!(sec.contains("[2] Author B"));
}

#[test]
fn test_hanging_indent_does_not_split_publisher_or_venue() {
    let text = r"
Tarjan, R. E. (1983).
Data Structures and Network Algorithms.
Cambridge Univ Press.
Yao, A. C. (1979).
Should tables be sorted?
Commun. ACM 22:560-570.
Alexandroff, P. (1935).
Topologie, vol. 1.
Translated H. Popova.
";
    let items = segment_reference_items(text);
    assert_eq!(items.len(), 3);
    assert!(items[0].contains("Tarjan, R. E."));
    assert!(items[0].contains("Cambridge Univ Press."));
    assert!(items[1].contains("Yao, A. C."));
    assert!(items[1].contains("Commun. ACM 22:560-570."));
    assert!(items[2].contains("Alexandroff, P."));
    assert!(items[2].contains("Translated H. Popova."));
}

#[test]
fn test_deinterlace_text_lines() {
    let raw = "[16] LAZARD, M. Sur les groupes...   [32] TURK, J. Multiplicative properties...\n[18] LEHMER, D. H. Factorization...   [34] WAGSTAFF, S. S. Divisors...\n";
    let deinterlaced = deinterlace_text_lines(raw);
    let lines: Vec<&str> = deinterlaced.lines().collect();
    assert_eq!(lines.len(), 4);
    assert!(lines[0].starts_with("[16] LAZARD"));
    assert!(lines[1].starts_with("[18] LEHMER"));
    assert!(lines[2].starts_with("[32] TURK"));
    assert!(lines[3].starts_with("[34] WAGSTAFF"));
}

#[tokio::test]
async fn test_extract_references_0041_layout_multicolumn() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let path = std::path::Path::new("examples/pdfs/0041.pdf");
    if !path.exists() {
        return;
    }
    let items = extract_references(path, true, false).await.unwrap();
    assert_eq!(items.len(), 16);
}

#[tokio::test]
async fn test_extract_references_0042() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let path = std::path::Path::new("examples/pdfs/0042.pdf");
    if !path.exists() {
        return;
    }
    let items = extract_references(path, true, false).await.unwrap();
    println!("0042 items count: {}", items.len());
    for (i, it) in items.iter().enumerate() {
        println!("  [{}] {}", i + 1, it);
    }
    let s = "\x0c34                                   ROBERT        E. J A M 1 S O N";
    println!("is_running_header: {}", is_running_header(s));
    println!(
        "RUNNING_HEADER_RE: {}",
        RUNNING_HEADER_RE.is_match(s.trim())
    );
    assert_eq!(items.len(), 14);
    assert!(!items[11].ends_with("ROBERT"));
}

#[tokio::test]
async fn test_extract_references_0046() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let path = std::path::Path::new("examples/pdfs/0046.pdf");
    if !path.exists() {
        return;
    }
    let items = extract_references(path, true, false).await.unwrap();
    assert_eq!(items.len(), 7);
}

#[tokio::test]
async fn test_extract_references_0047() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let path = std::path::Path::new("examples/pdfs/0047.pdf");
    if !path.exists() {
        return;
    }
    let items = extract_references(path, true, false).await.unwrap();
    println!("0047 items count: {}", items.len());
    for (i, it) in items.iter().enumerate() {
        println!("  [{}] {}", i + 1, it);
    }
    assert!(items.len() >= 13);
}

#[tokio::test]
async fn test_extract_references_0048() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let path = std::path::Path::new("examples/pdfs/0048.pdf");
    if !path.exists() {
        return;
    }
    let items = extract_references(path, true, false).await.unwrap();
    assert_eq!(items.len(), 37);
}

#[tokio::test]
async fn test_extract_references_0044() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let path = std::path::Path::new("examples/pdfs/0044.pdf");
    if !path.exists() {
        return;
    }
    let items = extract_references(path, true, false).await.unwrap();
    assert_eq!(items.len(), 21);
}

#[tokio::test]
async fn test_extract_references_0049() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let path = std::path::Path::new("examples/pdfs/0049.pdf");
    if !path.exists() {
        return;
    }
    let items = extract_references(path, true, false).await.unwrap();
    assert_eq!(items.len(), 11);
}

#[tokio::test]
async fn test_extract_references_0050() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let path = std::path::Path::new("examples/pdfs/0050.pdf");
    if !path.exists() {
        return;
    }
    let items = extract_references(path, true, false).await.unwrap();
    println!("0050 items count: {}", items.len());
    for (i, it) in items.iter().enumerate() {
        println!("  [{}] {}", i + 1, it);
    }
    assert!(items.len() >= 24);
}

#[tokio::test]
async fn test_extract_references_0003() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let path = std::path::Path::new("examples/pdfs/0003.pdf");
    if !path.exists() {
        return;
    }
    let items = extract_references(path, true, false).await.unwrap();
    println!("0003 items count: {}", items.len());
    for (i, it) in items.iter().enumerate() {
        println!("  [{}] {}", i + 1, it);
    }
}

#[test]
fn adversarial_segmentation_natbib_suffixed_years() {
    let text = "Smith, J. (2019a). Sorting networks revisited.\n  J. ACM.\nJones, K. (2019b). Searching revisited.\n  SIAM.";
    let items = segment_reference_items(text);
    assert_eq!(items.len(), 2, "{items:?}");
    assert!(
        items[0].contains("Smith") && items[0].contains("2019a"),
        "{items:?}"
    );
    assert!(
        items[1].contains("Jones") && items[1].contains("2019b"),
        "{items:?}"
    );
}

#[test]
fn adversarial_segmentation_hanging_unicode_and_particles() {
    // Unicode-initial and lowercase-particle surnames as the *second*
    // and *third* references must still start new items.
    let text = "Smith, J. Sorting networks.\n  J. ACM, 1998.\nŁ. Kowalski. Discrete geometry results.\n  Discrete Math., 2020.\nvan der Berg, J. Geometry results here.\n  Discrete Comput. Geom., 2001.";
    let items = segment_reference_items(text);
    assert_eq!(items.len(), 3, "{items:?}");
    assert!(items[0].contains("Smith"), "{items:?}");
    assert!(items[1].contains("Kowalski"), "{items:?}");
    assert!(items[2].contains("van der Berg"), "{items:?}");
}

#[test]
fn adversarial_segmentation_numbered_unicode_start() {
    let text = "1. Ł. Kowalski. Discrete geometry results. Discrete Math., 2020.\n2. Smith, J. Sorting networks. J. ACM, 1998.";
    let items = segment_reference_items(text);
    assert_eq!(items.len(), 2, "{items:?}");
    assert!(items[0].contains("Kowalski"), "{items:?}");
    assert!(items[1].contains("Smith"), "{items:?}");
}

#[test]
fn adversarial_clean_hyphenation_and_identifier_breaks() {
    // Soft hyphenation inside a word is removed.
    let cleaned = clean_and_unwrap_reference("J. Smith. Algo-\nrithms for sorting. J. ACM, 1998.");
    assert!(cleaned.contains("Algorithms"), "{cleaned}");

    // A break at an existing compound hyphen keeps the hyphen.
    let cleaned = clean_and_unwrap_reference("J. Smith. State-of-\nthe-art sorting. J. ACM, 1998.");
    assert!(cleaned.contains("State-of-the-art"), "{cleaned}");

    // A hyphen inside a DOI is part of the identifier.
    let cleaned = clean_and_unwrap_reference("J. Smith. Sorting. doi:10.1000/xyz-\nabc123, 1998.");
    assert!(cleaned.contains("xyz-abc123"), "{cleaned}");
    let p = crate::pdf::refs_parser::parse_reference(&cleaned);
    assert_eq!(p.doi.as_deref(), Some("10.1000/xyz-abc123"));

    // A DOI split across lines without a hyphen rejoins exactly.
    let text = "[1] J. Smith. Sorting. J. ACM, 1998. https://doi.org/10.1145/279232.\n279235\n[2] K. Jones. Searching. SIAM, 1999.";
    let items = segment_reference_items(text);
    assert_eq!(items.len(), 2, "{items:?}");
    assert!(items[0].contains("279232.279235"), "{items:?}");
    let p = crate::pdf::refs_parser::parse_reference(&items[0]);
    assert_eq!(p.doi.as_deref(), Some("10.1145/279232.279235"));

    // An arXiv identifier split across lines rejoins exactly.
    let cleaned =
        clean_and_unwrap_reference("[1] J. Smith. Sorting. arXiv:1512.\n04349 [cs.CG], 2015.");
    assert!(cleaned.contains("arXiv:1512.04349"), "{cleaned}");
    let p = crate::pdf::refs_parser::parse_reference(&cleaned);
    assert_eq!(p.arxiv_id.as_deref(), Some("1512.04349"));
}

#[test]
fn doi_url_line_break_joining_stops_at_sentence_ends() {
    // A DOI ending a sentence at end of line: the next reference's
    // author on the following line is not glued onto the DOI, and the
    // sentence "." is stripped from the DOI.
    let text = "[1] J. Smith. Sorting. J. ACM, 1998. doi:10.1145/1008731.1008736.\nTimothy M. Chan, Discrete geometry. SIAM, 2000.\n[2] K. Jones. Searching. SIAM, 2001.";
    let items = segment_reference_items(text);
    assert_eq!(items.len(), 2, "{items:?}");
    assert!(items[0].contains("1008736 Timothy"), "{items:?}");
    assert!(!items[0].contains("1008736.Timothy"), "{items:?}");
    let p = crate::pdf::refs_parser::parse_reference(&items[0]);
    assert_eq!(p.doi.as_deref(), Some("10.1145/1008731.1008736"));

    // A DOI followed on the next line by a separate URL: the URL line
    // (starting "https://") never continues the DOI.
    let text = "[1] J. Smith. Sorting. In Proc. SEA 2017, pages 1-10, 2017. doi:10.4230/LIPIcs.SEA.2017.7.\nhttps://drops.dagstuhl.de/opus/volltexte/2017/7632/\n[2] K. Jones. Searching. SIAM, 2019.";
    let items = segment_reference_items(text);
    assert_eq!(items.len(), 2, "{items:?}");
    assert!(
        items[0].contains("2017.7 https://drops.dagstuhl.de"),
        "{items:?}"
    );
    assert!(!items[0].contains("2017.7.https"), "{items:?}");
    let p = crate::pdf::refs_parser::parse_reference(&items[0]);
    assert_eq!(p.doi.as_deref(), Some("10.4230/LIPIcs.SEA.2017.7"));

    let text = "[1] J. Smith. Sorting. In Proc. ICDT 2017, 2017. doi:10.4230/LIPIcs.ICDT.2017.11.\nhttps://doi.org/10.4230/LIPIcs.ICDT.2017.11\n[2] K. Jones. Searching. SIAM, 2019.";
    let items = segment_reference_items(text);
    assert_eq!(items.len(), 2, "{items:?}");
    assert!(
        items[0].contains("2017.11 https://doi.org/10.4230/LIPIcs.ICDT.2017.11"),
        "{items:?}"
    );
    let p = crate::pdf::refs_parser::parse_reference(&items[0]);
    assert_eq!(p.doi.as_deref(), Some("10.4230/LIPIcs.ICDT.2017.11"));

    // A bare DOI (no "doi:" prefix) followed by a URL line.
    let text = "[1] J. Smith. Sorting. J. ACM, 1998. 10.4230/LIPIcs.SEA.2017.7.\nhttps://drops.dagstuhl.de/opus/volltexte/2017/7632/\n[2] K. Jones. Searching. SIAM, 2019.";
    let items = segment_reference_items(text);
    assert_eq!(items.len(), 2, "{items:?}");
    let p = crate::pdf::refs_parser::parse_reference(&items[0]);
    assert_eq!(p.doi.as_deref(), Some("10.4230/LIPIcs.SEA.2017.7"));

    // A URL ending a sentence: the next line's author names stay
    // separate tokens instead of gluing onto the URL.
    let text = "[1] Some Authors. A paper title here. URL: https://arxiv.org/abs/2207.07211.\nPankaj K. Agarwal, Sariel Har-Peled, and Kasturi R. Varadarajan. Another title here. J. ACM, 2020.\n[2] K. Jones. Searching. SIAM, 2019.";
    let items = segment_reference_items(text);
    assert_eq!(items.len(), 2, "{items:?}");
    assert!(items[0].contains("2207.07211 Pankaj"), "{items:?}");
    assert!(!items[0].contains("2207.07211.Pankaj"), "{items:?}");
    let p = crate::pdf::refs_parser::parse_reference(&items[0]);
    assert_eq!(p.arxiv_id.as_deref(), Some("2207.07211"));
    let entry = p.synthesize_entry();
    assert!(
        !entry
            .fields
            .get("title")
            .is_some_and(|t| t.contains("2207.07211.Pankaj")),
        "{entry:?}"
    );

    // A page footer ("23:8") between a URL and the next text is noise:
    // it is dropped, never glued onto the URL.
    let text = "[1] J. Smith. Sorting survey. URL: http://sarielhp.org/p/04/survey/.\n23:8\nOn the Budgeted Coverage Problem. J. ACM, 2020.\n[2] K. Jones. Searching. SIAM, 2021.";
    let items = segment_reference_items(text);
    assert_eq!(items.len(), 2, "{items:?}");
    assert!(!items[0].contains("23:8"), "{items:?}");
    assert!(
        items[0].contains("sarielhp.org/p/04/survey/ On the Budgeted"),
        "{items:?}"
    );

    // The same footer fused to the next line's first word by text
    // extraction still does not glue onto the preceding URL.
    let text = "[1] J. Smith. Sorting survey. URL: http://sarielhp.org/p/04/survey/.\n23:8On the Budgeted Coverage Problem. J. ACM, 2020.\n[2] K. Jones. Searching. SIAM, 2021.";
    let items = segment_reference_items(text);
    assert_eq!(items.len(), 2, "{items:?}");
    assert!(!items[0].contains("survey/.23:8On"), "{items:?}");
    assert!(items[0].contains("survey/ 23:8On"), "{items:?}");
}

#[test]
fn doi_url_line_break_joining_blocked_starts() {
    // Each of these next lines starts a new token/sentence/label and
    // must be space-joined (with any sentence "." stripped), while
    // plausible identifier continuations below still glue.
    let blocked: [(&str, &str, &str); 6] = [
        (
            "J. Smith. Sorting. doi:10.1145/1008731.1008736.\ndoi:10.1145/9999999.9999999, 1998.",
            "1008736 doi:10.1145/9999999.9999999",
            "1008736.doi:",
        ),
        (
            "J. Smith. Sorting. https://arxiv.org/abs/2207.07211.\narXiv:2207.07211 [cs.CG], 2022.",
            "2207.07211 arXiv:2207.07211",
            "2207.07211.arXiv:",
        ),
        (
            "J. Smith. Sorting. doi:10.1145/1008731.1008736.\n[cs.CG] Discrete geometry, 1998.",
            "1008736 [cs.CG]",
            "1008736.[cs.CG]",
        ),
        (
            "J. Smith. Sorting. doi:10.1145/1008731.1008736.\n[2] K. Jones. Searching. SIAM, 2001.",
            "1008736 [2] K. Jones",
            "1008736.[2]",
        ),
        (
            "J. Smith. Sorting. doi:10.1145/1008731.1008736.\n2. K. Jones. Searching. SIAM, 2001.",
            "1008736 2. K. Jones",
            "10087362.",
        ),
        (
            "J. Smith. Sorting. doi:10.1000/xyz-\nTimothy M. Chan, Discrete geometry, 1998.",
            "xyz- Timothy",
            "xyz-Timothy",
        ),
    ];
    for (raw, expected, forbidden) in blocked {
        let cleaned = clean_and_unwrap_reference(raw);
        assert!(cleaned.contains(expected), "{raw:?} -> {cleaned}");
        assert!(!cleaned.contains(forbidden), "{raw:?} -> {cleaned}");
    }
}

#[test]
fn doi_url_line_break_continuations_still_join() {
    // Digit continuation of a DOI split right after its dot.
    let text = "[1] J. Smith. Sorting. J. ACM, 1998. https://doi.org/10.1145/279232.\n279235\n[2] K. Jones. Searching. SIAM, 1999.";
    let items = segment_reference_items(text);
    assert_eq!(items.len(), 2, "{items:?}");
    let p = crate::pdf::refs_parser::parse_reference(&items[0]);
    assert_eq!(p.doi.as_deref(), Some("10.1145/279232.279235"));

    // Hyphen continuation inside a DOI (next line starts lowercase).
    let cleaned = clean_and_unwrap_reference("J. Smith. Sorting. doi:10.1000/xyz-\nabc123, 1998.");
    assert!(cleaned.contains("xyz-abc123"), "{cleaned}");
    let p = crate::pdf::refs_parser::parse_reference(&cleaned);
    assert_eq!(p.doi.as_deref(), Some("10.1000/xyz-abc123"));

    // Digit continuation of an arXiv id, glued token only.
    let cleaned =
        clean_and_unwrap_reference("[1] J. Smith. Sorting. arXiv:1512.\n04349 [cs.CG], 2015.");
    assert!(cleaned.contains("arXiv:1512.04349 [cs.CG]"), "{cleaned}");
    let p = crate::pdf::refs_parser::parse_reference(&cleaned);
    assert_eq!(p.arxiv_id.as_deref(), Some("1512.04349"));

    // Lowercase continuation of a URL path, glued token only.
    let text = "[1] J. Smith. Sorting. See https://example.org/a/\nb/c.html for details. J. ACM, 1998.\n[2] K. Jones. Searching. SIAM, 2019.";
    let items = segment_reference_items(text);
    assert_eq!(items.len(), 2, "{items:?}");
    assert!(
        items[0].contains("https://example.org/a/b/c.html for details"),
        "{items:?}"
    );

    // Slash- and query-led continuations of a URL.
    let cleaned =
        clean_and_unwrap_reference("J. Smith. Sorting. https://example.org/a\n/b/c.html. 1998.");
    assert!(
        cleaned.contains("https://example.org/a/b/c.html"),
        "{cleaned}"
    );
    let cleaned =
        clean_and_unwrap_reference("J. Smith. Sorting. https://example.org/a\n?query=1&x=2, 1998.");
    assert!(
        cleaned.contains("https://example.org/a?query=1&x=2"),
        "{cleaned}"
    );

    // A trailing sentence "." on a final URL token is stripped.
    let cleaned = clean_and_unwrap_reference("J. Smith. Sorting. See https://example.org/a/b.");
    assert_eq!(
        cleaned, "J. Smith. Sorting. See https://example.org/a/b",
        "{cleaned}"
    );
}
