#[allow(unused_imports)]
use super::*;

#[test]
fn test_default_output_path() {
    let pdf = Path::new("sub/paper.pdf");
    assert_eq!(
        default_output_path(pdf),
        PathBuf::from("sub/paper_refs.bib")
    );

    let pdf2 = Path::new("paper.pdf");
    assert_eq!(default_output_path(pdf2), PathBuf::from("paper_refs.bib"));
}

#[test]
fn test_audit_report_statistics_and_risk() {
    let parsed = pdf_refs_parser::parse_reference("[1] Real Paper, 2020.");
    let res1 = ResolvedCitation {
        index: 1,
        parsed: parsed.clone(),
        status: CitationStatus::VerifiedCanonical {
            source: "crossref".to_string(),
            resolved_title: "Real Paper".to_string(),
            is_preprint: false,
            entry: None,
        },
        entry: parsed.synthesize_entry(),
    };

    let res2 = ResolvedCitation {
        index: 2,
        parsed: parsed.clone(),
        status: CitationStatus::FabricatedDOI {
            doi: "10.1234/fake".to_string(),
            status_code: Some(404),
        },
        entry: parsed.synthesize_entry(),
    };

    let resolved = vec![res1, res2];
    print_audit_report(&resolved, "test.pdf", false);
    let counts = AuditCounts::from_resolved(&resolved);
    assert_eq!(counts.verified, 1);
    assert_eq!(counts.bogus, 1);
    assert_eq!(counts.unchecked, 0);
    assert_eq!(counts.unverified_pct(), Some(50.0));
}

fn offline_citation(index: usize, raw: &str) -> ResolvedCitation {
    let parsed = pdf_refs_parser::parse_reference(raw);
    ResolvedCitation {
        index,
        parsed: parsed.clone(),
        status: CitationStatus::OfflineFallback,
        entry: parsed.synthesize_entry(),
    }
}

#[test]
fn test_audit_report_offline_entries_are_unchecked_not_verified() {
    let resolved = vec![
        offline_citation(1, "[1] A. Author. Offline Paper One. J. Nowhere, 2020."),
        offline_citation(2, "[2] B. Author. Offline Paper Two. J. Nowhere, 2021."),
    ];
    let counts = AuditCounts::from_resolved(&resolved);
    assert_eq!(
        counts.verified, 0,
        "offline fallbacks must never count as verified"
    );
    assert_eq!(counts.unchecked, 2);
    assert_eq!(counts.unverified_pct(), None);
    let verdict = counts.verdict();
    assert!(verdict.contains("offline – not verified"), "got {verdict}");
    assert!(!verdict.contains("authentic"));
    print_audit_report(&resolved, "offline.pdf", false);

    let informal = ResolvedCitation {
        status: CitationStatus::InformalWorkingPaper {
            title: "Draft".to_string(),
            authors: None,
            year: None,
            marker: "Informal / Working Paper".to_string(),
        },
        ..offline_citation(3, "[3] C. Author. Draft. Working paper, 2022.")
    };
    let counts = AuditCounts::from_resolved(&[informal]);
    assert_eq!(counts.unchecked, 1);
    assert_eq!(counts.verified, 0);
}

#[test]
fn test_cited_references_skips_paper_entry_at_index_zero() {
    let parsed = pdf_refs_parser::parse_reference("[1] Real Paper, 2020.");
    let paper = ResolvedCitation {
        index: 0,
        parsed: parsed.clone(),
        status: CitationStatus::VerifiedCanonical {
            source: "paper metadata".to_string(),
            resolved_title: "The Paper Itself".to_string(),
            is_preprint: false,
            entry: Some(parsed.synthesize_entry()),
        },
        entry: parsed.synthesize_entry(),
    };
    let citation = ResolvedCitation {
        index: 1,
        parsed: parsed.clone(),
        status: CitationStatus::UnindexedOrHallucinated {
            title: "Real Paper".to_string(),
            authors: None,
            year: Some("2020".to_string()),
        },
        entry: parsed.synthesize_entry(),
    };
    let resolved = vec![paper, citation];

    assert_eq!(cited_references(&resolved, true).len(), 1);
    assert_eq!(cited_references(&resolved, false).len(), 2);
    let counts = AuditCounts::from_resolved(cited_references(&resolved, true));
    assert_eq!(
        counts.verified, 0,
        "the paper's own entry is not a citation"
    );
    assert_eq!(counts.bogus, 1);
    assert_eq!(count_cited_references(&resolved, true), (1, 0));
    print_audit_report(&resolved, "paper.pdf", true);
}

#[tokio::test]
async fn test_write_and_append_entries() {
    let temp = tempfile::tempdir().unwrap();
    let target = temp.path().join("out.bib");

    let entries = vec![
        "@article{K1,\n  author = {A},\n}\n".to_string(),
        "@article{K2,\n  author = {B},\n}\n".to_string(),
    ];

    overwrite_to_file(&target, &entries, true).unwrap();
    let read1 = std::fs::read_to_string(&target).unwrap();
    assert!(read1.contains("K1") && read1.contains("K2"));

    let more = vec!["@article{K3,\n  author = {C},\n}\n".to_string()];
    append_to_file(&target, &more, true).unwrap();
    let read2 = std::fs::read_to_string(&target).unwrap();
    assert!(read2.contains("K1") && read2.contains("K3"));
    // The append backed up the state just before it, for `dider undo`.
    let bak = temp.path().join("out.bib.bak");
    assert_eq!(std::fs::read_to_string(&bak).unwrap(), read1);

    // Without `backup`, the undo state is left alone.
    overwrite_to_file(&target, &entries, false).unwrap();
    assert_eq!(std::fs::read_to_string(&bak).unwrap(), read1);
}

#[tokio::test]
async fn test_refs_missing_file_bails() {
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

#[test]
fn test_evaluate_doi_match_mismatch_and_canonical() {
    let mut fields = std::collections::HashMap::new();
    fields.insert(
        "title".to_string(),
        "Power Grid Resilience in Disasters".to_string(),
    );
    fields.insert("journal".to_string(), "IEEE Trans Smart Grid".to_string());
    let entry = BibEntry {
        key: "Grid2018".to_string(),
        entry_type: "article".to_string(),
        fields,
        former_keys: Vec::new(),
        macro_refs: std::collections::HashMap::new(),
        leading_comments: Vec::new(),
    };

    let parsed_mismatch = pdf_refs_parser::parse_reference(
        "[1] Quantum Optimization for SAT, Knuth, 2024. DOI: 10.1109/TQC.2024.12345",
    );
    let status = evaluate_doi_match("10.1109/TQC.2024.12345", entry, &parsed_mismatch);
    assert!(matches!(status, CitationStatus::SemanticMismatch { .. }));

    let mut fields2 = std::collections::HashMap::new();
    fields2.insert("title".to_string(), "Attention Is All You Need".to_string());
    let entry2 = BibEntry {
        key: "Vaswani2017".to_string(),
        entry_type: "inproceedings".to_string(),
        fields: fields2,
        former_keys: Vec::new(),
        macro_refs: std::collections::HashMap::new(),
        leading_comments: Vec::new(),
    };
    let parsed_match = pdf_refs_parser::parse_reference(
        "[2] A. Vaswani et al. Attention is all you need. NeurIPS 2017.",
    );
    let status2 = evaluate_doi_match("10.48550/arxiv.1706.03762", entry2, &parsed_match);
    assert!(matches!(status2, CitationStatus::VerifiedCanonical { .. }));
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

#[tokio::test]
async fn test_source_bib_lookup_reuses_existing_key() {
    let mut source_db = BibDatabase::new();
    let mut existing_entry = BibEntry::new("my_custom_snoeyink_key_91", "article");
    existing_entry.fields.insert(
        "title".to_string(),
        "The number of views of axis-parallel objects".to_string(),
    );
    existing_entry
        .fields
        .insert("author".to_string(), "J. Snoeyink".to_string());
    existing_entry
        .fields
        .insert("year".to_string(), "1991".to_string());
    existing_entry
        .fields
        .insert("doi".to_string(), "10.1234/snoeyink91".to_string());
    source_db.insert(existing_entry);

    let parsed = ParsedReference {
            raw: "12. J. Snoeyink, The number of views of axis-parallel objects, Algorithms Rev. 2 (1991), 27-32.".to_string(),
            key: None,
            label: Some("12".to_string()),
            authors: Some("J. Snoeyink".to_string()),
            year: Some("1991".to_string()),
            title: Some("The number of views of axis-parallel objects".to_string()),
            venue: Some("Algorithms Rev".to_string()),
            volume: Some("2".to_string()),
            pages: Some("27-32".to_string()),
            doi: None,
            arxiv_id: None,
            is_informal: false,
        };

    let source_arc = Arc::new(source_db);
    let source_idx = Arc::new(crate::merger::MergeIndex::build(&source_arc));
    let resolved =
        resolve_single_citation(1, parsed, Some(source_arc), Some(source_idx), None).await;
    assert_eq!(resolved.entry.key, "my_custom_snoeyink_key_91");
    assert_eq!(
        resolved.entry.fields.get("doi").map(|s| s.as_str()),
        Some("10.1234/snoeyink91")
    );
}

fn build_test_sync_citations() -> Vec<ResolvedCitation> {
    let mut novel_entry = BibEntry::new("novel_key_2024", "article");
    novel_entry
        .fields
        .insert("title".to_string(), "Novel Verified Paper".to_string());
    novel_entry
        .fields
        .insert("doi".to_string(), "10.1000/novel".to_string());
    let novel_res = ResolvedCitation {
        index: 1,
        parsed: ParsedReference::default(),
        status: CitationStatus::VerifiedCanonical {
            source: "test".to_string(),
            resolved_title: "Novel Verified Paper".to_string(),
            is_preprint: false,
            entry: Some(novel_entry.clone()),
        },
        entry: novel_entry,
    };

    let mut unverified_entry = BibEntry::new("UNVERIFIED-bad_ocr", "misc");
    unverified_entry
        .fields
        .insert("title".to_string(), "Corrupted Scanned Note".to_string());
    unverified_entry.fields.insert(
        "dider_note".to_string(),
        "Unverified reference: \"Corrupted Scanned Note\"".to_string(),
    );
    let unverified_res = ResolvedCitation {
        index: 2,
        parsed: ParsedReference::default(),
        status: CitationStatus::OfflineFallback,
        entry: unverified_entry,
    };

    let mut upgraded_entry = BibEntry::new("old_unverified_key", "article");
    upgraded_entry
        .fields
        .insert("title".to_string(), "Existing Paper Title".to_string());
    upgraded_entry
        .fields
        .insert("doi".to_string(), "10.1000/existing_doi".to_string());
    upgraded_entry
        .fields
        .insert("pages".to_string(), "1-10".to_string());
    let upgraded_res = ResolvedCitation {
        index: 3,
        parsed: ParsedReference::default(),
        status: CitationStatus::VerifiedCanonical {
            source: "test".to_string(),
            resolved_title: "Existing Paper Title".to_string(),
            is_preprint: false,
            entry: Some(upgraded_entry.clone()),
        },
        entry: upgraded_entry,
    };

    vec![novel_res, unverified_res, upgraded_res]
}

#[tokio::test]
async fn test_sync_to_main_bib_novel_and_quarantine_unverified() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let temp_dir = tempfile::tempdir().unwrap();
    let config_dir = temp_dir.path().join("config");
    std::fs::create_dir_all(&config_dir).unwrap();
    let _env_guard = crate::config::TestEnvGuard::set("DIDER_CONFIG_DIR", &config_dir);

    let main_bib = temp_dir.path().join("master.bib");

    let initial_content = "@article{old_unverified_key,\n  title = {Existing Paper Title},\n  keywords = {unverified}\n}\n";
    std::fs::write(&main_bib, initial_content).unwrap();

    Config::set("main_bib", &main_bib.to_string_lossy()).unwrap();
    let config = Config::load();

    let resolved = build_test_sync_citations();
    let opts = SyncOptions {
        no_enrich: true,
        no_ai: false,
        offline: false,
    };
    sync_to_main_bib(&resolved, opts, &config).await.unwrap();

    let updated_content = std::fs::read_to_string(&main_bib).unwrap();
    let updated_db = crate::parser::parse_bib(&updated_content).unwrap();

    assert!(updated_db.get("novel_key_2024").is_some());
    assert!(updated_db.get("UNVERIFIED-bad_ocr").is_none());
    let upgraded = updated_db.get("old_unverified_key").unwrap();
    assert_eq!(
        upgraded.fields.get("doi").map(|s| s.as_str()),
        Some("10.1000/existing_doi")
    );
    assert_eq!(
        upgraded.fields.get("pages").map(|s| s.as_str()),
        Some("1-10")
    );
    assert!(
        !upgraded
            .fields
            .get("keywords")
            .is_some_and(|k| k.contains("unverified"))
    );
}

#[tokio::test]
async fn test_sync_to_main_bib_offline_writes_entries_without_enrichment_stamp() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let temp_dir = tempfile::tempdir().unwrap();
    let config_dir = temp_dir.path().join("config");
    std::fs::create_dir_all(&config_dir).unwrap();
    let _env_guard = crate::config::TestEnvGuard::set("DIDER_CONFIG_DIR", &config_dir);

    let main_bib = temp_dir.path().join("master.bib");
    Config::set("main_bib", &main_bib.to_string_lossy()).unwrap();
    let config = Config {
        auto_enrich: true,
        mark_enriched: true,
        ..Config::load()
    };

    let resolved = build_test_sync_citations();
    let opts = SyncOptions {
        no_enrich: false,
        no_ai: true,
        offline: true,
    };
    let started = std::time::Instant::now();
    sync_to_main_bib(&resolved, opts, &config).await.unwrap();
    assert!(started.elapsed() < std::time::Duration::from_secs(30));

    let db = crate::parser::parse_bib(&std::fs::read_to_string(&main_bib).unwrap()).unwrap();
    let novel = db.get("novel_key_2024").expect("verified entry synced");
    assert!(
        !novel.fields.contains_key(crate::enricher::ENRICHED_FIELD),
        "offline sync must not stamp dider_en"
    );
    assert!(db.get("UNVERIFIED-bad_ocr").is_none());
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
fn test_refs_run_log_serialization_and_append() {
    let temp_dir = tempfile::tempdir().unwrap();
    let log_file = temp_dir.path().join("logs").join("batch.jsonl");

    let log1 = RefsRunLog {
        timestamp: "2026-09-05T20:00:00Z".to_string(),
        pdf: "examples/pdfs/0001.pdf".to_string(),
        paper_title: Some("Paper One".to_string()),
        paper_doi: Some("10.1000/1".to_string()),
        paper_verified: true,
        total_refs: 5,
        verified_refs: 4,
        unverified_refs: 1,
        verification_rate: 0.8,
        duration_ms: 1250,
        output_bib: Some("examples/pdfs/0001_refs.bib".to_string()),
        status: "success".to_string(),
        error: None,
    };
    append_run_log(&log_file, &log1).unwrap();

    let log2 = RefsRunLog {
        timestamp: "2026-09-05T20:01:00Z".to_string(),
        pdf: "examples/pdfs/0002.pdf".to_string(),
        paper_title: None,
        paper_doi: None,
        paper_verified: false,
        total_refs: 0,
        verified_refs: 0,
        unverified_refs: 0,
        verification_rate: 0.0,
        duration_ms: 100,
        output_bib: None,
        status: "no_references".to_string(),
        error: None,
    };
    append_run_log(&log_file, &log2).unwrap();

    let content = std::fs::read_to_string(&log_file).unwrap();
    let lines: Vec<&str> = content.lines().collect();
    assert_eq!(lines.len(), 2);

    let parsed1: RefsRunLog = serde_json::from_str(lines[0]).unwrap();
    assert_eq!(parsed1.pdf, "examples/pdfs/0001.pdf");
    assert_eq!(parsed1.verification_rate, 0.8);
    assert_eq!(parsed1.status, "success");

    let parsed2: RefsRunLog = serde_json::from_str(lines[1]).unwrap();
    assert_eq!(parsed2.pdf, "examples/pdfs/0002.pdf");
    assert_eq!(parsed2.status, "no_references");
}

#[tokio::test]
async fn test_resolve_by_search_rejects_formula_or_empty_title_immediately() {
    let client = reqwest::Client::new();

    // 1. Math formula title
    let parsed_formula = ParsedReference {
        title: Some("P(x) = \\sum_{y} P(x, y);".to_string()),
        raw: "P(x) = \\sum_{y} P(x, y);".to_string(),
        ..Default::default()
    };

    let status = resolve_by_search(&parsed_formula, &client).await;
    assert!(
        matches!(status, CitationStatus::UnindexedOrHallucinated { .. }),
        "Expected formula title to be marked unverified immediately without network queries"
    );

    // 2. Empty title
    let parsed_empty = ParsedReference {
        raw: "12345".to_string(),
        ..Default::default()
    };

    let status_empty = resolve_by_search(&parsed_empty, &client).await;
    assert!(
        matches!(status_empty, CitationStatus::UnindexedOrHallucinated { .. }),
        "Expected empty title to be marked unverified immediately"
    );
}

#[tokio::test]
async fn test_resolve_candidate_entry_dblp_no_doi_produces_verified_canonical() {
    let client = reqwest::Client::new();
    let cand = Candidate {
        source: "dblp".to_string(),
        title: Some("The Design and Analysis of Computer Algorithms".to_string()),
        authors: vec![
            "Alfred V. Aho".to_string(),
            "John E. Hopcroft".to_string(),
            "Jeffrey D. Ullman".to_string(),
        ],
        year: Some("1974".to_string()),
        publisher: Some("Addison-Wesley".to_string()),
        isbn: Some("0-201-00029-6".to_string()),
        url: None,
        entry_type: Some("Books and Theses".to_string()),
        doi: None,
        ..Default::default()
    };

    let resolved_entry = resolve_candidate_entry(&cand, &client).await;
    assert!(resolved_entry.is_some());
    let entry = resolved_entry.unwrap();
    assert_eq!(entry.entry_type, "book");
    assert_eq!(
        entry.fields.get("publisher").map(|s| s.as_str()),
        Some("Addison-Wesley")
    );
    assert_eq!(
        entry.fields.get("isbn").map(|s| s.as_str()),
        Some("0-201-00029-6")
    );
    assert!(!entry.key.is_empty());
    assert!(!entry.key.starts_with("temp"));
    assert!(!entry.key.starts_with("UNVERIFIED-"));
}

#[tokio::test]
async fn test_format_single_resolved_citation_dblp_verified_no_doi_key() {
    let cand = Candidate {
        source: "dblp".to_string(),
        title: Some("The Design and Analysis of Computer Algorithms".to_string()),
        authors: vec![
            "Alfred V. Aho".to_string(),
            "John E. Hopcroft".to_string(),
            "Jeffrey D. Ullman".to_string(),
        ],
        year: Some("1974".to_string()),
        publisher: Some("Addison-Wesley".to_string()),
        isbn: Some("0-201-00029-6".to_string()),
        url: None,
        entry_type: Some("Books and Theses".to_string()),
        doi: None,
        ..Default::default()
    };
    let client = reqwest::Client::new();
    let entry = resolve_candidate_entry(&cand, &client).await.unwrap();

    let parsed = pdf_refs_parser::parse_reference(
        "Aho, Hopcroft, Ullman. The Design and Analysis of Computer Algorithms. 1974.",
    );
    let mut citation = ResolvedCitation {
        index: 1,
        parsed,
        status: CitationStatus::VerifiedCanonical {
            source: "dblp".to_string(),
            resolved_title: "The Design and Analysis of Computer Algorithms".to_string(),
            is_preprint: false,
            entry: Some(entry.clone()),
        },
        entry: entry.clone(),
    };

    let config = Config::default();
    let mut used_keys = HashSet::new();
    let (formatted, is_verified) =
        format_single_resolved_citation(&mut citation, &config, &mut used_keys, false, true, false)
            .await;

    assert!(is_verified);
    assert!(!formatted.contains("UNVERIFIED-"));
    assert!(!formatted.contains("unverified"));
    assert!(formatted.contains("@book{"));
    assert!(formatted.contains("Addison-Wesley"));

    let (total, verified) = count_cited_references(&[citation], false);
    assert_eq!(total, 1);
    assert_eq!(verified, 1);
}

#[tokio::test]
#[ignore = "network"]
async fn test_resolve_by_search_dblp_book_network() {
    let Ok(client) = Fetcher::build_resilient_client() else {
        return;
    };
    let parsed = ParsedReference {
        title: Some("The Design and Analysis of Computer Algorithms".to_string()),
        authors: Some("Alfred V. Aho and John E. Hopcroft and Jeffrey D. Ullman".to_string()),
        year: Some("1974".to_string()),
        raw: "Aho, Hopcroft, Ullman. The Design and Analysis of Computer Algorithms. 1974."
            .to_string(),
        ..Default::default()
    };

    let status = resolve_by_search(&parsed, &client).await;
    if let CitationStatus::VerifiedCanonical {
        entry: Some(e),
        source,
        ..
    } = status
    {
        assert_eq!(source, "dblp");
        assert_eq!(e.entry_type, "book");
        assert!(e.fields.contains_key("publisher"));
        assert!(!e.key.starts_with("UNVERIFIED-"));
    }
}

#[tokio::test]
#[ignore = "network"]
async fn test_network_resolve_candidate_entry_dblp_url() {
    let cand = Candidate {
        source: "dblp".to_string(),
        title: Some("The Design and Analysis of Computer Algorithms".to_string()),
        url: Some("https://dblp.org/rec/books/aw/AhoHU74".to_string()),
        ..Default::default()
    };
    let client = reqwest::Client::new();
    let entry = resolve_candidate_entry(&cand, &client).await;
    assert!(entry.is_some());
}

#[tokio::test]
async fn test_techreport_matching_published_doi_receives_canonical_upgrade() {
    let raw = "A. C. Yao, A lower bound to finding convex hulls, Tech. Rep. STAN-CS-79-733, Stanford University, 1979.";
    let parsed = pdf_refs_parser::parse_reference(raw);
    assert!(parsed.is_informal);

    let mut canonical = BibEntry::new("y-lbfch-81", "article");
    canonical.fields.insert(
        "title".to_string(),
        "A Lower Bound to Finding Convex Hulls".to_string(),
    );
    canonical
        .fields
        .insert("author".to_string(), "Andrew Chi-Chih Yao".to_string());
    canonical
        .fields
        .insert("journal".to_string(), "Journal of the ACM".to_string());
    canonical
        .fields
        .insert("volume".to_string(), "28".to_string());
    canonical
        .fields
        .insert("number".to_string(), "4".to_string());
    canonical
        .fields
        .insert("pages".to_string(), "715-724".to_string());
    canonical
        .fields
        .insert("year".to_string(), "1981".to_string());
    canonical
        .fields
        .insert("doi".to_string(), "10.1145/322276.322289".to_string());

    let status = evaluate_doi_match("10.1145/322276.322289", canonical, &parsed);
    let upgraded_entry = match status {
        CitationStatus::VerifiedCanonical {
            ref entry,
            ref source,
            is_preprint,
            ..
        } => {
            assert_eq!(source, "doi");
            assert!(!is_preprint);
            entry.clone().unwrap()
        }
        _ => panic!("Expected VerifiedCanonical status"),
    };

    assert_eq!(upgraded_entry.entry_type, "article");
    assert_eq!(
        upgraded_entry.fields.get("journal").unwrap(),
        "Journal of the ACM"
    );
    assert_eq!(upgraded_entry.fields.get("year").unwrap(), "1981");
    assert!(!upgraded_entry.key.starts_with("UNVERIFIED-"));
    assert!(!upgraded_entry.fields.contains_key("keywords"));
    assert!(!upgraded_entry.fields.contains_key("note"));

    let dider_note = upgraded_entry.fields.get("dider_note").unwrap();
    assert!(dider_note.starts_with("Originally cited as:"));
    assert!(dider_note.contains("Upgraded to canonical publication via doi."));

    let mut citation = ResolvedCitation {
        index: 1,
        parsed,
        status,
        entry: upgraded_entry,
    };

    let config = Config::default();
    let mut used_keys = HashSet::new();
    let (formatted, is_verified) =
        format_single_resolved_citation(&mut citation, &config, &mut used_keys, true, true, false)
            .await;

    assert!(is_verified);
    assert!(!formatted.contains("UNVERIFIED-"));
    assert!(!formatted.contains("keywords = {unverified}"));
    assert!(!formatted.contains("UNVERIFIED REFERENCE"));
    assert!(formatted.contains("dider_note"));
    assert!(formatted.contains("Originally cited as:"));
    assert!(formatted.contains("Upgraded to canonical"));
    assert!(formatted.contains("@article{"));
}

#[tokio::test]
async fn test_unverified_entries_use_dider_note_and_no_keywords() {
    let raw = "[1] Smith, J. (2022). Quantum Graph Automata. Nature Physics.";
    let parsed = pdf_refs_parser::parse_reference(raw);
    let entry = parsed.synthesize_entry();

    assert_eq!(entry.key, "UNVERIFIED-Smith2022");
    assert!(!entry.fields.contains_key("keywords"));
    assert!(!entry.fields.contains_key("note"));
    assert_eq!(
        entry.fields.get("dider_note").unwrap(),
        &format!("Unverified reference: \"{}\"", raw)
    );

    let mut citation = ResolvedCitation {
        index: 1,
        parsed,
        status: CitationStatus::OfflineFallback,
        entry,
    };

    let config = Config::default();
    let mut used_keys = HashSet::new();
    let (formatted, is_verified) =
        format_single_resolved_citation(&mut citation, &config, &mut used_keys, true, true, false)
            .await;

    assert!(!is_verified);
    assert!(formatted.contains("UNVERIFIED-"));
    assert!(formatted.contains("dider_note"));
    assert!(
        formatted.contains("Unverified (offline)"),
        "offline runs must label the note as unchecked: {formatted}"
    );
    assert!(!formatted.contains("keywords"));
    assert!(!formatted.contains("note = {UNVERIFIED REFERENCE"));
}

#[tokio::test]
async fn test_format_single_resolved_citation_promotes_unverified_entry_on_enrichment() {
    let raw = "[1] Smith, J. (2022). Quantum Graph Automata.";
    let parsed = pdf_refs_parser::parse_reference(raw);
    let mut entry = parsed.synthesize_entry();

    let mut is_verified = false;
    entry
        .fields
        .insert("doi".to_string(), "10.1038/s41567-022-001".to_string());
    entry
        .fields
        .insert("journal".to_string(), "Nature Physics".to_string());

    promote_enriched_citation(&mut entry, &mut is_verified, true, &parsed);

    assert!(is_verified);
    let dider_note = entry.fields.get("dider_note").unwrap();
    assert!(dider_note.starts_with("Originally cited as:"));
    assert!(dider_note.contains("Upgraded to canonical publication via crossref."));

    let key = determine_key_candidate(&entry, &CitationStatus::OfflineFallback, is_verified);
    assert!(!key.starts_with("UNVERIFIED-"));
    assert!(!key.is_empty());
}

#[test]
fn test_promote_requires_actual_enrichment_not_just_a_doi() {
    let raw = "[1] Smith, J. (2022). Quantum Graph Automata.";
    let parsed = pdf_refs_parser::parse_reference(raw);
    let mut entry = parsed.synthesize_entry();
    entry
        .fields
        .insert("doi".to_string(), "10.1038/s41567-022-001".to_string());
    entry
        .fields
        .insert("url".to_string(), "https://dblp.org/rec/x".to_string());

    let mut is_verified = false;
    promote_enriched_citation(&mut entry, &mut is_verified, false, &parsed);
    assert!(
        !is_verified,
        "a DOI copied from the PDF text is not registry provenance"
    );
    assert!(
        !entry
            .fields
            .get("dider_note")
            .is_some_and(|n| n.contains("Upgraded to canonical"))
    );
}

#[tokio::test]
async fn test_format_single_resolved_citation_offline_is_not_promoted() {
    let raw = "[1] Smith, J. (2022). Quantum Graph Automata.";
    let parsed = pdf_refs_parser::parse_reference(raw);
    let mut entry = parsed.synthesize_entry();
    entry
        .fields
        .insert("doi".to_string(), "10.1038/s41567-022-001".to_string());

    let mut citation = ResolvedCitation {
        index: 1,
        parsed: parsed.clone(),
        status: CitationStatus::OfflineFallback,
        entry,
    };

    let config = Config::default();
    let mut used_keys = HashSet::new();
    let (formatted, verified_result) =
        format_single_resolved_citation(&mut citation, &config, &mut used_keys, true, true, false)
            .await;

    assert!(!verified_result);
    assert!(matches!(citation.status, CitationStatus::OfflineFallback));
    assert!(formatted.contains("UNVERIFIED-"));
    assert!(formatted.contains("Unverified (offline)"), "{formatted}");
    assert!(!formatted.contains("Upgraded to canonical publication"));
    assert_eq!(
        unverified_note(&parsed, true),
        format!("Unverified (offline): \"{raw}\" was not checked against any registry.")
    );
    assert_eq!(
        unverified_note(&parsed, false),
        format!("Unverified reference: \"{raw}\"")
    );
}

#[tokio::test]
async fn test_write_resolved_entries_offline_does_not_fabricate_verification() {
    let raw = "[1] Jaeschke, G. (1981). Reciprocal Hashing.";
    let parsed = pdf_refs_parser::parse_reference(raw);
    let mut entry = parsed.synthesize_entry();
    entry
        .fields
        .insert("doi".to_string(), "10.1145/358790.358797".to_string());

    let mut resolved = vec![ResolvedCitation {
        index: 1,
        parsed,
        status: CitationStatus::OfflineFallback,
        entry,
    }];

    let temp = tempfile::tempdir().unwrap();
    let pdf_path = temp.path().join("dummy.pdf");
    let out_path = temp.path().join("dummy_refs.bib");

    let opts = WriteResolvedOptions {
        append: false,
        stdout: false,
        no_enrich: true,
        offline: true,
        no_ai: true,
        backup: true,
    };
    write_resolved_entries(
        &mut resolved,
        Some(out_path.to_str().unwrap()),
        &pdf_path,
        opts,
    )
    .await
    .unwrap();

    let (total, verified) = count_cited_references(&resolved, false);
    assert_eq!(total, 1);
    assert_eq!(verified, 0, "offline runs cannot verify anything");
    assert!(matches!(
        resolved[0].status,
        CitationStatus::OfflineFallback
    ));
    let written = std::fs::read_to_string(&out_path).unwrap();
    assert!(written.contains("Unverified (offline)"), "{written}");
    assert!(!written.contains("Upgraded to canonical publication via crossref"));
}

#[test]
fn test_candidate_matching_requires_title_and_author() {
    let empty_title = Candidate {
        title: Some(String::new()),
        authors: vec!["Smith".to_string()],
        year: Some("1978".to_string()),
        ..Default::default()
    };
    assert!(!validate_candidate_has_title_and_author(&empty_title));

    let notitle = Candidate {
        title: Some("Key-NoTitle-1978".to_string()),
        authors: vec!["Smith".to_string()],
        year: Some("1978".to_string()),
        ..Default::default()
    };
    assert!(!validate_candidate_has_title_and_author(&notitle));

    let empty_authors = Candidate {
        title: Some("Convex Hulls in 2D".to_string()),
        authors: vec![],
        year: Some("1977".to_string()),
        ..Default::default()
    };
    assert!(!validate_candidate_has_title_and_author(&empty_authors));

    let valid = Candidate {
        title: Some("Convex Hulls in 2D".to_string()),
        authors: vec!["Preparata".to_string()],
        year: Some("1977".to_string()),
        ..Default::default()
    };
    assert!(validate_candidate_has_title_and_author(&valid));
}

#[test]
fn test_candidate_matching_year_bounds_and_author_overlap() {
    let cand_2018 = Candidate {
        title: Some("Divide and Conquer in Multidimensional Space".to_string()),
        authors: vec!["Vargas, M.".to_string()],
        year: Some("2018".to_string()),
        ..Default::default()
    };
    // Cited 1976 vs 2018 should be rejected on year bounds
    assert!(!check_candidate_year_bounds(&cand_2018, Some("1976")));
    // Cited "Bentley and Shamos" vs "Vargas" should be rejected on author overlap
    assert!(!check_candidate_author_overlap(
        &cand_2018,
        Some("Bentley, J. L. and Shamos, M. I.")
    ));

    let cand_1976 = Candidate {
        title: Some("Divide-and-Conquer in Multidimensional Space".to_string()),
        authors: vec![
            "Jon Louis Bentley".to_string(),
            "Michael Ian Shamos".to_string(),
        ],
        year: Some("1976".to_string()),
        ..Default::default()
    };
    assert!(check_candidate_year_bounds(&cand_1976, Some("1976")));
    assert!(check_candidate_author_overlap(
        &cand_1976,
        Some("Bentley, J. L. and Shamos, M. I.")
    ));
}

#[test]
fn test_find_best_matching_candidate_rejects_false_positives() {
    let false_positives = vec![
        Candidate {
            title: Some("Convex Hulls of Finite Sets".to_string()),
            authors: vec!["Alvarez, R.".to_string()],
            year: Some("2014".to_string()),
            ..Default::default()
        },
        Candidate {
            title: Some("Convex Hulls of Finite Sets".to_string()),
            authors: vec!["Hong, S.".to_string()],
            year: Some("2011".to_string()),
            ..Default::default()
        },
    ];
    let matched = find_best_matching_candidate(
        &false_positives,
        "Convex Hulls of Finite Sets",
        Some("Preparata, F. P. and Hong, S. J."),
        Some("1977"),
        0.80,
    );
    assert!(matched.is_none());
}

#[tokio::test]
async fn test_selective_ai_escalation_offline_behavior() {
    let raw_items = vec![
        "1. Knuth, D. E. (1984). Literate Programming. Comput. J. 27, 97-111.".to_string(),
        "2. [~Math~]".to_string(),
    ];
    let parsed = parse_reference_items(&raw_items, true, true).await;
    assert_eq!(parsed.len(), 2);
    assert!(!pdf_refs_parser::is_suspicious_reference(&parsed[0]));
    assert!(pdf_refs_parser::is_suspicious_reference(&parsed[1]));
}

#[test]
fn test_openlibrary_candidate_matching_for_book() {
    let ol_cand = Candidate {
        source: "openlibrary".to_string(),
        title: Some("Introduction to Algorithms".to_string()),
        authors: vec![
            "Thomas H. Cormen".to_string(),
            "Charles E. Leiserson".to_string(),
        ],
        year: Some("1990".to_string()),
        publisher: Some("MIT Press".to_string()),
        isbn: Some("9780262033848".to_string()),
        entry_type: Some("book".to_string()),
        ..Default::default()
    };
    let cands = vec![ol_cand];
    let matched = find_best_matching_candidate(
        &cands,
        "Introduction to Algorithms",
        Some("Cormen and Leiserson"),
        Some("1990"),
        0.75,
    );
    assert!(matched.is_some());
    let entry = matched.unwrap().synthesize_entry();
    assert_eq!(entry.entry_type, "book");
    assert_eq!(entry.fields.get("isbn").unwrap(), "9780262033848");
    assert_eq!(entry.fields.get("publisher").unwrap(), "MIT Press");
}

#[test]
fn test_candidate_year_bounds_book_edition_tolerance() {
    let journal_cand = Candidate {
        title: Some("Fast Matrix Multiplication".to_string()),
        authors: vec!["Strassen, V.".to_string()],
        year: Some("1969".to_string()),
        entry_type: Some("article".to_string()),
        source: "crossref".to_string(),
        ..Default::default()
    };
    // Strict 2-year bound for journal articles:
    assert!(check_candidate_year_bounds(&journal_cand, Some("1969")));
    assert!(check_candidate_year_bounds(&journal_cand, Some("1971")));
    assert!(!check_candidate_year_bounds(&journal_cand, Some("1972")));
    assert!(!check_candidate_year_bounds(&journal_cand, Some("1966")));

    // Relaxed edition tolerance for books:
    let book_cand = Candidate {
        title: Some("The Hensel lemma in algebraic manipulation".to_string()),
        authors: vec!["David Y. Y. Yun".to_string()],
        year: Some("1973".to_string()),
        entry_type: Some("book".to_string()),
        source: "openlibrary".to_string(),
        ..Default::default()
    };
    // 1980 Garland reprint vs 1973 MIT edition (diff = 7 years <= 50)
    assert!(check_candidate_year_bounds(&book_cand, Some("1980")));
    // Cassels 1959 vs 1971 (diff = 12 years <= 50)
    assert!(check_candidate_year_bounds(&book_cand, Some("1961")));
    // Hardy & Wright 1938 vs 1979 (diff = 41 years <= 50)
    assert!(check_candidate_year_bounds(&book_cand, Some("1938")));
    // Beyond 50 years (diff = 55) fails check_candidate_year_bounds
    assert!(!check_candidate_year_bounds(&book_cand, Some("1918")));
}

#[test]
fn test_yun_candidate_matching_and_canonical_synthesis() {
    // Ref 13: Yun 1980 Garland reprint cited vs 1974 MIT edition on Open Library/DBLP
    let yun_cand = Candidate {
        title: Some("The Hensel lemma in algebraic manipulation".to_string()),
        authors: vec!["David Y. Y. Yun".to_string()],
        year: Some("1974".to_string()),
        entry_type: Some("book".to_string()),
        source: "openlibrary".to_string(),
        publisher: Some("Garland Publishing".to_string()),
        isbn: Some("9780824044190".to_string()),
        ..Default::default()
    };
    let cands = vec![yun_cand];
    let matched = find_best_matching_candidate(
        &cands,
        "The Hensel Lemma in Algebraic Manipulation",
        Some("D. Y. Y. Yun"),
        Some("1980"),
        0.75,
    );
    assert!(matched.is_some(), "Yun candidate matching must succeed");
    let matched_cand = matched.unwrap();
    let entry = matched_cand.synthesize_entry();
    assert_eq!(entry.entry_type, "book");
    assert!(
        !entry.key.starts_with("UNVERIFIED-"),
        "Key must not have UNVERIFIED- prefix: {}",
        entry.key
    );
    assert_eq!(entry.key, "y-hlam-74");

    // Also test determine_key_candidate with VerifiedCanonical status
    let status = CitationStatus::VerifiedCanonical {
        source: "openlibrary".to_string(),
        resolved_title: "The Hensel lemma in algebraic manipulation".to_string(),
        is_preprint: false,
        entry: Some(entry.clone()),
    };
    let key = determine_key_candidate(&entry, &status, true);
    assert!(
        !key.starts_with("UNVERIFIED-"),
        "Canonical key candidate must not have UNVERIFIED- prefix: {}",
        key
    );
    assert_eq!(key, "y-hlam-74");
}

#[test]
fn test_format_title_snippet_multibyte_utf8() {
    let s = "A study of topological spaces \u{2014} Part 2";
    assert!(s.len() > 35);
    let snippet = format_title_snippet(s);
    assert!(snippet.ends_with("..."));
    assert!(std::str::from_utf8(snippet.as_bytes()).is_ok());
    assert_eq!(snippet, "A study of topological spaces ...");

    assert_eq!(format_title_snippet("Short title"), "Short title");

    let cjk = "こんにちは世界、これはテスト用の長いタイトルです";
    let snippet_cjk = format_title_snippet(cjk);
    assert!(snippet_cjk.ends_with("..."));
    assert!(std::str::from_utf8(snippet_cjk.as_bytes()).is_ok());
}

#[tokio::test]
async fn test_resolve_pass2_unverified_joinset_ordering() {
    let pending = vec![
        (1, pdf_refs_parser::parse_reference("[1] Paper One, 2021.")),
        (2, pdf_refs_parser::parse_reference("[2] Paper Two, 2022.")),
        (
            3,
            pdf_refs_parser::parse_reference("[3] Paper Three, 2023."),
        ),
    ];
    let results = resolve_pass2_unverified(pending, None, None, None, None)
        .await
        .unwrap();
    assert_eq!(results.len(), 3);
    assert_eq!(results[0].index, 1);
    assert_eq!(results[1].index, 2);
    assert_eq!(results[2].index, 3);
}
