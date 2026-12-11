#[allow(unused_imports)]
use super::*;
#[allow(unused_imports)]
use crate::commands::refs::CitationStatus;
#[allow(unused_imports)]
use crate::commands::refs_pipeline::count_cited_references;
#[allow(unused_imports)]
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
