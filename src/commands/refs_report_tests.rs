#[allow(unused_imports)]
use super::*;
#[allow(unused_imports)]
use crate::commands::refs::CitationStatus;
#[allow(unused_imports)]
use crate::commands::refs_pipeline::count_cited_references;
#[allow(unused_imports)]
use crate::models::BibEntry;
use crate::pdf_refs_parser::{self, ParsedReference};

#[allow(unused_imports)]
use std::path::Path;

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

fn citation_with_status(index: usize, status: CitationStatus) -> ResolvedCitation {
    let mut entry = BibEntry::new(&format!("k{index}"), "article");
    entry.set_field("title", "Some Title");
    ResolvedCitation {
        index,
        parsed: ParsedReference {
            raw: "Some Author. Some Title. 2020.".to_string(),
            title: Some("Some Title".to_string()),
            ..Default::default()
        },
        status,
        entry,
    }
}

fn verified_citation(index: usize) -> ResolvedCitation {
    let mut entry = BibEntry::new(&format!("k{index}"), "article");
    entry.set_field("title", "Some Title");
    citation_with_status(
        index,
        CitationStatus::VerifiedCanonical {
            source: "crossref".to_string(),
            resolved_title: "Some Title".to_string(),
            is_preprint: false,
            entry: Some(entry),
        },
    )
}

#[test]
fn audit_report_and_counts_handle_zero_references() {
    let counts = AuditCounts::default();
    assert_eq!(counts.total(), 0);
    assert_eq!(counts.pct(0), 0.0);
    assert_eq!(counts.unverified_pct(), None);
    assert!(counts.verdict().contains("offline"));
    assert_eq!(cited_references(&[], true).len(), 0);
    assert_eq!(count_cited_references(&[], true), (0, 0));
    print_audit_report(&[], "empty.pdf", false);
    print_audit_report(&[], "empty.pdf", true);
}

#[test]
fn audit_counts_add_up_over_all_statuses() {
    let resolved = vec![
        verified_citation(1),
        citation_with_status(
            2,
            CitationStatus::SemanticMismatch {
                doi: "10.1000/x".to_string(),
                cited_title: "Some Title".to_string(),
                resolved_title: "Other Title".to_string(),
                resolved_venue: None,
            },
        ),
        citation_with_status(
            3,
            CitationStatus::FabricatedDOI {
                doi: "10.1000/fake".to_string(),
                status_code: Some(404),
            },
        ),
        citation_with_status(
            4,
            CitationStatus::UnindexedOrHallucinated {
                title: "Some Title".to_string(),
                authors: None,
                year: None,
            },
        ),
        citation_with_status(
            5,
            CitationStatus::InformalWorkingPaper {
                title: "Draft".to_string(),
                authors: None,
                year: None,
                marker: "Informal / Working Paper".to_string(),
            },
        ),
        citation_with_status(6, CitationStatus::OfflineFallback),
    ];
    let counts = AuditCounts::from_resolved(&resolved);
    assert_eq!(counts.verified, 1);
    assert_eq!(counts.mismatch, 1);
    assert_eq!(counts.bogus, 2);
    assert_eq!(counts.unchecked, 2);
    assert_eq!(counts.total(), resolved.len());
    assert_eq!(count_cited_references(&resolved, false), (6, 1));
    print_audit_report(&resolved, "mixed.pdf", false);
}

#[test]
fn audit_report_handles_unicode_and_very_long_titles() {
    let long_title = format!(
        "École {} — 日本語のタイトル{}",
        "Très longue étude des graphes quantiques. ".repeat(30),
        "とても長い".repeat(20)
    );
    let mut citation = citation_with_status(
        1,
        CitationStatus::SemanticMismatch {
            doi: "10.1000/x".to_string(),
            cited_title: long_title.clone(),
            resolved_title: long_title.clone(),
            resolved_venue: Some(long_title.clone()),
        },
    );
    citation.parsed.title = Some(long_title.clone());
    citation.parsed.authors = Some("Élodie Üserhot — 日本語著者".to_string());
    let counts = AuditCounts::from_resolved(std::slice::from_ref(&citation));
    assert_eq!(counts.mismatch, 1);
    assert_eq!(counts.total(), 1);
    print_audit_report(&[citation], "ünïcode.pdf", false);
}

#[test]
fn run_log_counts_add_up_and_preserve_unicode_titles() {
    let temp_dir = tempfile::tempdir().unwrap();
    let log_file = temp_dir.path().join("deep/nested/run.jsonl");
    let log_str = log_file.to_string_lossy().to_string();
    let paper_title = format!(
        "École Polythechnique — {} 日本語",
        "Très long titre. ".repeat(40)
    );
    record_run_log(
        &log_str,
        "paper.pdf",
        None,
        Some(RefsPipelineSummary {
            paper_title: Some(paper_title.clone()),
            paper_doi: Some("10.1000/paper".to_string()),
            paper_verified: true,
            total_refs: 3,
            verified_refs: 2,
            output_path: Some("résultats/out.bib".to_string()),
        }),
        None,
        42,
    );
    record_run_log(
        &log_str,
        "empty.pdf",
        Some("ignored.bib"),
        Some(RefsPipelineSummary::empty()),
        None,
        7,
    );

    let content = std::fs::read_to_string(&log_file).unwrap();
    let lines: Vec<&str> = content.lines().collect();
    assert_eq!(lines.len(), 2);
    let first: RefsRunLog = serde_json::from_str(lines[0]).unwrap();
    assert_eq!(first.paper_title.as_deref(), Some(paper_title.as_str()));
    assert_eq!(first.total_refs, 3);
    assert_eq!(
        first.verified_refs + first.unverified_refs,
        first.total_refs
    );
    assert!((first.verification_rate - 2.0 / 3.0).abs() < 1e-12);
    assert_eq!(first.output_bib.as_deref(), Some("résultats/out.bib"));
    assert_eq!(first.status, "success");

    let second: RefsRunLog = serde_json::from_str(lines[1]).unwrap();
    assert_eq!(second.total_refs, 0);
    assert_eq!(second.verified_refs, 0);
    assert_eq!(second.unverified_refs, 0);
    assert_eq!(second.verification_rate, 0.0);
    assert_eq!(second.status, "no_references");
}

#[test]
fn run_log_to_unwritable_path_warns_instead_of_panicking() {
    let temp_dir = tempfile::tempdir().unwrap();
    let blocker = temp_dir.path().join("blocker");
    std::fs::write(&blocker, "not a directory").unwrap();
    let log_file = blocker.join("run.jsonl");
    record_run_log(
        &log_file.to_string_lossy(),
        "paper.pdf",
        None,
        Some(RefsPipelineSummary::empty()),
        None,
        1,
    );
    assert!(!log_file.exists());
}

#[test]
fn audit_report_to_writes_to_the_given_sink() {
    let mut buf: Vec<u8> = Vec::new();
    print_audit_report_to(&[verified_citation(1)], "paper.pdf", false, &mut buf);
    let text = String::from_utf8(buf).unwrap();
    assert!(text.contains("Total Citations: 1"), "{text}");
    assert!(text.contains("Verified Canonical"), "{text}");
}

#[test]
#[ignore = "design_question: VerifiedCanonical{entry: None} is counted as verified by the audit report, but pipeline/log counts (like the writer and sync, which require entry: Some) do not count it; decide the single definition of verified"]
fn design_question_verified_without_entry_counts_consistently() {
    let citation = citation_with_status(
        1,
        CitationStatus::VerifiedCanonical {
            source: "crossref".to_string(),
            resolved_title: "Some Title".to_string(),
            is_preprint: false,
            entry: None,
        },
    );
    let counts = AuditCounts::from_resolved(std::slice::from_ref(&citation));
    let (total, verified) = count_cited_references(&[citation], false);
    assert_eq!(counts.total(), total);
    assert_eq!(counts.verified, verified);
}
