//! Audit report rendering tests: CLI conflict handling, JSON report shape
//! and summary scoring. Child module of `commands::audit::tests`.

use super::super::*;
use super::{DEAD_DOI, json_test_args};
use crate::resolvers::crossref_updates::{UpdateKind, UpdateNotice, UpdateRelation};

#[test]
fn test_audit_in_place_conflicts_with_output() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    use clap::Parser;

    #[derive(Parser, Debug)]
    struct AuditWrapper {
        #[command(flatten)]
        args: AuditArgs,
    }

    assert!(AuditWrapper::try_parse_from(["audit", "a.bib", "-i", "-o", "x.bib"]).is_err());
    assert!(AuditWrapper::try_parse_from(["audit", "a.bib", "-i"]).is_ok());
    assert!(AuditWrapper::try_parse_from(["audit", "a.bib", "-o", "x.bib"]).is_ok());
    assert!(AuditWrapper::try_parse_from(["audit", "a.bib"]).is_ok());
    assert!(AuditWrapper::try_parse_from(["audit", "a.bib", "-s", "dblp"]).is_err());
    assert!(AuditWrapper::try_parse_from(["audit", "a.bib", "--providers", "dblp"]).is_ok());
    assert!(AuditWrapper::try_parse_from(["audit", "a.bib", "--strip-junk-fields"]).is_ok());
}

#[test]
fn test_audit_format_block_reuses_shortcuts_and_macros() {
    let mut entry = BibEntry::new("knuth1974", "article");
    entry
        .fields
        .insert("author".to_string(), "Donald E. Knuth".to_string());
    entry
        .fields
        .insert("title".to_string(), "Structured Programming".to_string());
    entry
        .fields
        .insert("journal".to_string(), "CACM".to_string());
    entry
        .fields
        .insert("timestamp".to_string(), "2024-01-01".to_string());

    let mut shortcuts = ShortcutRegistry::default();
    shortcuts.parse_content("@string{CACM = {Communications of the ACM}}\n");

    let macros = vec![("CACM".to_string(), "Communications of the ACM".to_string())];
    let item = AuditedItem {
        entry,
        status: AuditStatus::Unverified {
            reason: "x".to_string(),
        },
        banner: None,
        updates: UpdateCheck::default(),
        cached_audit: false,
    };
    let formatted = output::format_block("TEST BLOCK", &[&item], &macros, &shortcuts, true);

    assert!(formatted.contains("%% dider-audit: TEST BLOCK"));
    assert!(formatted.contains("journal"));
    assert!(formatted.contains("= CACM"));
    assert!(!formatted.contains("timestamp"));
}

#[test]
fn test_audit_args_no_visible_check_alias() {
    use clap::CommandFactory;

    #[derive(clap::Parser, Debug)]
    struct AuditWrapper {
        #[command(flatten)]
        args: AuditArgs,
    }

    let mut cmd = AuditWrapper::command();
    let help = cmd.render_help().to_string();
    assert!(help.contains("--in-place"), "help must contain --in-place");
    assert!(
        !help.contains("--check"),
        "help must not advertise --check as a visible alias"
    );
}

#[test]
fn test_format_hallucination_banner_escapes_newlines() {
    let mut entry = BibEntry::new("test_key", "article");
    entry.fields.insert(
        "title".to_string(),
        "Injected Title\n}\n\n@string{bad = {injection}}\n".to_string(),
    );
    entry
        .fields
        .insert("author".to_string(), "Malicious\r\nAuthor".to_string());

    let reason = HallucinationReason::SemanticMismatch {
        identifier: "10.1234/test\nbreakout".to_string(),
        cited_title: "Cited\nTitle".to_string(),
        resolved_title: "Resolved\nTitle".to_string(),
        resolved_venue: Some("Venue\nBreakout".to_string()),
    };

    let banner = format_hallucination_banner(&reason, &entry);
    for line in banner.lines() {
        assert!(
            line.starts_with('%'),
            "Every non-empty line of comment banner must start with '%', got: {line:?}"
        );
    }
    assert!(!banner.contains("\n}\n"));
    assert!(!banner.contains("\n@string"));

    let reason_doi = HallucinationReason::FabricatedDOI {
        doi: "10.1234/fake\n}\n@article{pwned,".to_string(),
        status_code: Some(404),
    };
    let banner_doi = format_hallucination_banner(&reason_doi, &entry);
    for line in banner_doi.lines() {
        assert!(
            line.starts_with('%'),
            "Every non-empty line of comment banner must start with '%', got: {line:?}"
        );
    }
    assert!(!banner_doi.contains("\n@article"));
}

fn audited(key: &str, status: AuditStatus) -> AuditedItem {
    let mut entry = BibEntry::new(key, "article");
    entry
        .fields
        .insert("title".to_string(), format!("Title {key}"));
    AuditedItem {
        entry,
        status,
        banner: None,
        updates: Default::default(),
        cached_audit: false,
    }
}

#[test]
fn test_audit_json_report_shape_for_every_status() {
    let items = vec![
        audited(
            "ok",
            AuditStatus::Verified {
                source: "doi".to_string(),
                resolved_title: "Title ok".to_string(),
                fixed_doi: Some("10.1/x".to_string()),
            },
        ),
        audited(
            "old",
            AuditStatus::Unverified {
                reason: "HISTORICAL_INSUFFICIENT_CONSENSUS".to_string(),
            },
        ),
        audited(
            "fake",
            AuditStatus::Hallucination(HallucinationReason::FabricatedDOI {
                doi: DEAD_DOI.to_string(),
                status_code: Some(404),
            }),
        ),
        audited(
            "swap",
            AuditStatus::Hallucination(HallucinationReason::SemanticMismatch {
                identifier: "10.2/y".to_string(),
                cited_title: "Title swap".to_string(),
                resolved_title: "Other".to_string(),
                resolved_venue: None,
            }),
        ),
    ];
    let outcome = AuditOutcome {
        content: String::new(),
        items,
        dedup: crate::dedup::DedupReport::default(),
    };
    let args = json_test_args();
    let backup = Destination::InPlace {
        backup: Some(std::path::PathBuf::from("refs.bib.bak")),
    };
    let doc = report::build_json_report(&args, &outcome, &backup);
    let v = serde_json::to_value(&doc).unwrap();

    assert_eq!(v["mode"], "in_place");
    assert_eq!(v["written_to"], "refs.bib");
    assert_eq!(v["backup"], "refs.bib.bak");
    assert_eq!(v["updates_unavailable"], 0);
    let s = &v["summary"];
    assert_eq!(s["total"], 4);
    assert_eq!(s["verified"], 1);
    assert_eq!(s["historical_unverified"], 1);
    assert_eq!(s["modern_unverified"], 0);
    assert_eq!(s["hallucinations"], 2);
    assert_eq!(s["serious_notices"], 0);
    assert_eq!(s["integrity_score"], 25.0);
    assert_eq!(s["risk"], "HIGH");
    assert_eq!(
        s["verdict"],
        "Strong evidence of unvetted LLM reference generation."
    );

    let e = &v["entries"];
    assert_eq!(
        e[0],
        serde_json::json!({"key": "ok", "entry_type": "article", "title": "Title ok",
            "status": "verified", "source": "doi", "resolved_title": "Title ok",
            "fixed_doi": "10.1/x", "updates": {"check": "not_checked", "notices": []}})
    );
    assert_eq!(e[1]["status"], "unverified");
    assert_eq!(e[1]["reason"], "HISTORICAL_INSUFFICIENT_CONSENSUS");
    assert_eq!(
        e[2],
        serde_json::json!({"key": "fake", "entry_type": "article", "title": "Title fake",
            "status": "hallucination", "kind": "fabricated_doi", "doi": DEAD_DOI,
            "status_code": 404, "updates": {"check": "not_checked", "notices": []}})
    );
    assert_eq!(e[3]["kind"], "semantic_mismatch");
    assert_eq!(e[3]["identifier"], "10.2/y");
    assert!(e[3]["resolved_venue"].is_null());

    let dry = report::build_json_report(&args, &outcome, &Destination::DryRun);
    let v = serde_json::to_value(&dry).unwrap();
    assert_eq!(v["mode"], "dry_run");
    assert!(v["written_to"].is_null() && v["backup"].is_null());
}

#[test]
fn test_audit_summary_of_empty_bibliography_is_clean() {
    let summary = report::AuditSummary::from_items(&[]);
    assert_eq!(summary.total, 0);
    assert_eq!(summary.integrity_score, 100.0);
    assert_eq!(summary.risk, "LOW");
    assert_eq!(
        summary.verdict,
        "Citations appear authentic and registry-verified."
    );
    assert_eq!(summary.serious_notices, 0);
}

fn summary_notice(kind: UpdateKind) -> UpdateNotice {
    UpdateNotice {
        kind,
        relation: UpdateRelation::UpdatedBy,
        doi: Some("10.1000/notice".to_string()),
        date: Some("2020-01-01".to_string()),
        sources: vec!["publisher".to_string()],
    }
}

fn audited_verified_with_notice(kind: UpdateKind) -> AuditedItem {
    let mut item = audited(
        "noticed",
        AuditStatus::Verified {
            source: "doi".to_string(),
            resolved_title: "Title noticed".to_string(),
            fixed_doi: None,
        },
    );
    item.updates = UpdateCheck::Checked(vec![summary_notice(kind)]);
    item
}

#[test]
fn test_audit_summary_serious_notice_raises_risk_and_changes_verdict() {
    let summary =
        report::AuditSummary::from_items(&[audited_verified_with_notice(UpdateKind::Retraction)]);
    assert_eq!(summary.serious_notices, 1);
    assert_eq!(summary.integrity_score, 100.0);
    assert_eq!(summary.risk, "MEDIUM");
    assert_eq!(
        summary.verdict,
        "Citations are authentic, but some cite retracted or withdrawn work; \
         see the publisher notices section."
    );
}

#[test]
fn test_audit_summary_correction_only_notice_changes_nothing() {
    let summary =
        report::AuditSummary::from_items(&[audited_verified_with_notice(UpdateKind::Correction)]);
    assert_eq!(summary.serious_notices, 0);
    assert_eq!(summary.integrity_score, 100.0);
    assert_eq!(summary.risk, "LOW");
    assert_eq!(
        summary.verdict,
        "Citations appear authentic and registry-verified."
    );
}

#[test]
fn test_audit_summary_hallucination_with_serious_notice_stays_high() {
    let mut item = audited(
        "fake",
        AuditStatus::Hallucination(HallucinationReason::FabricatedDOI {
            doi: DEAD_DOI.to_string(),
            status_code: Some(404),
        }),
    );
    item.updates = UpdateCheck::Checked(vec![summary_notice(UpdateKind::Withdrawal)]);
    let summary = report::AuditSummary::from_items(&[item]);
    assert_eq!(summary.serious_notices, 1);
    assert_eq!(summary.risk, "HIGH");
    assert_eq!(
        summary.verdict,
        "Strong evidence of unvetted LLM reference generation."
    );
}

#[test]
fn test_audit_json_flag_parses() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    use clap::Parser;
    #[derive(Parser)]
    struct W {
        #[command(flatten)]
        a: AuditArgs,
    }
    let w = W::try_parse_from(["t", "refs.bib", "--json"]).unwrap();
    assert!(w.a.json && !w.a.in_place);
}
