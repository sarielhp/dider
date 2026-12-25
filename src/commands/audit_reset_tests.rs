//! Reset (`-r`), triage partitioning and generated-comment handling.
//! Child module of `commands::audit::tests`; shared helpers live there.

use super::super::*;

#[test]
fn test_clean_content_for_reset() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let content = r"
% =============================================================================
% 1. VERIFIED ENTRIES (Ready for production use) (1)
% =============================================================================
@article{vaswani2017,
  author = {Vaswani, Ashish},
  title = {Attention Is All You Need},
  year = {2017},
  doi_wrong = {10.1000/182},
  dider_audit = {VERIFIED},
  dider_en = {2026-09-16}
}
";
    let cleaned = clean_content_for_reset(content, false).unwrap();
    assert!(!cleaned.contains("dider_audit"));
    assert!(!cleaned.contains("dider_en"));
    assert!(!cleaned.contains("doi_wrong"));
    assert!(cleaned.contains("10.1000/182"));
    assert!(cleaned.contains("Attention Is All You Need"));
    assert!(
        !cleaned.contains("% ==="),
        "reset must drop dider-generated section headers"
    );
}

#[test]
fn test_is_dider_generated_comment_predicate() {
    for generated in [
        "% =============================================================================",
        "% 1. VERIFIED & CANONICAL ENTRIES (3)",
        "% 1. VERIFIED ENTRIES (Ready for production use) (2)",
        "% 3. UNVERIFIED / UNINDEXED ENTRIES (Needs manual review) (1)",
        "%% dider-audit: [HALLUCINATION: FABRICATED DOI]",
        "%% dider-audit: Cited: \"Fake\" by Nobody",
    ] {
        assert!(is_dider_generated_comment(generated), "{generated}");
    }
    for user in [
        "% My personal bibliography",
        "% TODO: check 1. VERIFIED claims",
        "% === notes ===",
        "@comment{keep me}",
        "% Resolved: nothing (user note)",
        "% ==== my geometry section ====",
        "% Action: ask Boris about the page numbers",
        "% Resolved with coauthor by email",
        "% Cited: \"a famous quote\"",
        "% !!!!",
        "% DOI 10.1/x returned twice in my notes",
        "% 1. VERIFIED by hand (3)",
        "% 2. HISTORICAL notes on Euler (1)",
        "% [HALLUCINATION: FABRICATED DOI]",
    ] {
        assert!(!is_dider_generated_comment(user), "{user}");
    }
    let banner = format_hallucination_banner(
        &HallucinationReason::FabricatedDOI {
            doi: "10.1234/fake".to_string(),
            status_code: Some(404),
        },
        &BibEntry::new("k", "article"),
    );
    assert!(is_dider_generated_comment(&banner));
}

fn partition_twice_fixture() -> (Vec<AuditedItem>, ShortcutRegistry) {
    let mut good = BibEntry::new("good2020", "article");
    good.fields
        .insert("title".to_string(), "A Verified Paper".to_string());
    good.fields
        .insert("doi".to_string(), "10.1000/good".to_string());
    let mut fake = BibEntry::new("fake2021", "article");
    fake.fields
        .insert("title".to_string(), "A Fabricated Paper".to_string());
    fake.fields
        .insert("doi_wrong".to_string(), "10.1234/fake".to_string());
    let reason = HallucinationReason::FabricatedDOI {
        doi: "10.1234/fake".to_string(),
        status_code: Some(404),
    };
    let banner = format_hallucination_banner(&reason, &fake);
    let items = vec![
        AuditedItem {
            entry: good,
            status: AuditStatus::Verified {
                source: "doi".to_string(),
                resolved_title: "A Verified Paper".to_string(),
                fixed_doi: None,
            },
            banner: None,
            updates: UpdateCheck::default(),
            cached_audit: false,
        },
        AuditedItem {
            entry: fake,
            status: AuditStatus::Hallucination(reason),
            banner: Some(banner),
            updates: UpdateCheck::default(),
            cached_audit: false,
        },
    ];
    (items, ShortcutRegistry::default())
}

#[test]
fn test_partition_is_idempotent_and_preserves_user_comments() {
    // `fix_and_parse` loads shortcuts/main bib from the global config.
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let (items, shortcuts) = partition_twice_fixture();
    let mut db = BibDatabase::new();
    db.comments.push("% My personal bibliography".to_string());
    db.macros
        .push(("CACM".to_string(), "Communications of the ACM".to_string()));
    db.preambles.push("\\newcommand{\\noop}[1]{}".to_string());

    let first = partition_and_format_bibliography(&items, &shortcuts, true, &mut db);
    let (mut reparsed, _) = crate::commands::fix::fix_and_parse(&first, true).unwrap();
    let second = partition_and_format_bibliography(&items, &shortcuts, true, &mut reparsed);

    assert_eq!(first, second, "re-auditing must reproduce identical output");
    assert_eq!(
        second
            .matches("%% dider-audit: 1. VERIFIED & CANONICAL ENTRIES (1)")
            .count(),
        1
    );
    assert_eq!(
        second
            .matches("%% dider-audit: [HALLUCINATION: FABRICATED DOI]")
            .count(),
        1
    );
    assert_eq!(second.matches("% My personal bibliography").count(), 1);
    assert!(second.contains("@string{CACM"));
    assert!(second.contains("@preamble{"));
    let preamble_pos = second.find("@preamble{").unwrap();
    let string_pos = second.find("@string{").unwrap();
    assert!(preamble_pos < string_pos, "formatter order must be kept");

    let reset = clean_content_for_reset(&second, false).unwrap();
    assert!(!reset.lines().any(|l| l.starts_with("% ===")));
    assert!(!reset.contains("% [HALLUCINATION"));
    assert!(!reset.contains(AUDIT_COMMENT_SENTINEL));
    assert!(reset.contains("% My personal bibliography"));
}

const USER_COMMENTS_LIKE_AUDIT_OUTPUT: [&str; 7] = [
    "% ==== my geometry section ====",
    "% Action: ask Boris about the page numbers",
    "% Resolved with coauthor by email",
    "% Cited: \"a famous quote\"",
    "% !!!!",
    "% [HALLUCINATION: FABRICATED DOI]",
    "% 1. VERIFIED by hand (3)",
];

#[test]
fn test_audit_keeps_user_comments_resembling_generated_lines() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let (items, shortcuts) = partition_twice_fixture();
    let mut db = BibDatabase::new();
    for c in USER_COMMENTS_LIKE_AUDIT_OUTPUT {
        db.comments.push(c.to_string());
    }
    let first = partition_and_format_bibliography(&items, &shortcuts, true, &mut db);
    let (mut reparsed, _) = crate::commands::fix::fix_and_parse(&first, true).unwrap();
    let second = partition_and_format_bibliography(&items, &shortcuts, true, &mut reparsed);
    let reset = clean_content_for_reset(&second, false).unwrap();
    for out in [&first, &second, &reset] {
        for c in USER_COMMENTS_LIKE_AUDIT_OUTPUT {
            assert_eq!(out.lines().filter(|l| l.trim() == c).count(), 1, "{c}");
        }
    }
    assert_eq!(first, second, "re-auditing must reproduce identical output");
    assert_eq!(second.matches("1. VERIFIED & CANONICAL").count(), 1);
    assert!(!reset.contains(AUDIT_COMMENT_SENTINEL));
}

#[test]
fn test_reset_drops_exact_legacy_audit_output_only() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let legacy = "% =============================================================================\n\
% 4. SUSPECT / PROVEN HALLUCINATIONS (Action required) (1)\n\
% =============================================================================\n\
% !!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!\n\
% [HALLUCINATION: FABRICATED DOI]\n\
% Cited: \"Fake\" by Nobody\n\
% DOI 10.1234/fake returned HTTP 404 on doi.org.\n\
% Action: Remove or replace the invalid DOI.\n\
% !!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!\n\
% Action: ask Boris\n\
@article{fake, title = {Fake}, year = {2020}}\n";
    let reset = clean_content_for_reset(legacy, false).unwrap();
    assert!(!reset.contains("% ===="), "{reset}");
    assert!(!reset.contains("SUSPECT"), "{reset}");
    assert!(!reset.contains("HALLUCINATION"), "{reset}");
    assert!(!reset.contains("returned HTTP 404"), "{reset}");
    assert!(reset.contains("% Action: ask Boris"), "{reset}");
}

#[test]
fn test_reset_with_fixed_doi_drops_doi_wrong_and_keeps_doi() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let content = "@article{k, title={T}, author={A}, doi={10.1000/new}, doi_wrong={10.1000/old}, dider_audit={VERIFIED}, dider_en={2026-01-01}, dider_update={RETRACTION for:10.1000/new}, note={keep me}}\n";
    let cleaned = clean_content_for_reset(content, false).unwrap();
    assert!(cleaned.contains("10.1000/new"), "{cleaned}");
    assert!(!cleaned.contains("10.1000/old"), "{cleaned}");
    assert!(!cleaned.contains("doi_wrong"), "{cleaned}");
    assert!(!cleaned.contains("dider_audit"), "{cleaned}");
    assert!(!cleaned.contains("dider_update"), "{cleaned}");
    assert!(
        cleaned.contains("keep me"),
        "user fields survive: {cleaned}"
    );
}

#[test]
#[ignore = "design_question: triage sections can place a crossref parent before \
            its child (parent verified in section 1, child quarantined in \
            section 4), while `bibfile fix` moves crossref targets last. \
            Should audit keep crossref families together or ordered?"]
fn design_question_crossref_parent_after_child_in_output() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let mut parent = BibEntry::new("proc2020", "proceedings");
    parent
        .fields
        .insert("title".to_string(), "Proc Foo".to_string());
    let mut child = BibEntry::new("child2020", "inproceedings");
    child
        .fields
        .insert("title".to_string(), "Child".to_string());
    child
        .fields
        .insert("crossref".to_string(), "proc2020".to_string());
    let items = vec![
        AuditedItem {
            entry: parent,
            status: AuditStatus::Verified {
                source: "doi".to_string(),
                resolved_title: "Proc Foo".to_string(),
                fixed_doi: None,
            },
            banner: None,
            updates: UpdateCheck::default(),
            cached_audit: false,
        },
        AuditedItem {
            entry: child,
            status: AuditStatus::Hallucination(HallucinationReason::FabricatedDOI {
                doi: "10.1/x".to_string(),
                status_code: Some(404),
            }),
            banner: None,
            updates: UpdateCheck::default(),
            cached_audit: false,
        },
    ];
    let mut db = BibDatabase::new();
    let out =
        partition_and_format_bibliography(&items, &ShortcutRegistry::default(), true, &mut db);
    let child_pos = out.find("child2020").expect("child present");
    let parent_pos = out.find("proc2020").expect("parent present");
    assert!(
        child_pos < parent_pos,
        "desired: crossref child before its target\n{out}"
    );
}

#[test]
fn test_same_bucket_crossref_parent_follows_child() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let mut parent = BibEntry::new("a_proc", "proceedings");
    parent
        .fields
        .insert("title".to_string(), "Proc Foo".to_string());
    let mut child = BibEntry::new("z_child", "inproceedings");
    child
        .fields
        .insert("title".to_string(), "Child".to_string());
    child
        .fields
        .insert("crossref".to_string(), "a_proc".to_string());
    let items = vec![
        AuditedItem {
            entry: parent,
            status: AuditStatus::Verified {
                source: "doi".to_string(),
                resolved_title: "Proc Foo".to_string(),
                fixed_doi: None,
            },
            banner: None,
            updates: UpdateCheck::default(),
            cached_audit: false,
        },
        AuditedItem {
            entry: child,
            status: AuditStatus::Verified {
                source: "doi".to_string(),
                resolved_title: "Child".to_string(),
                fixed_doi: None,
            },
            banner: None,
            updates: UpdateCheck::default(),
            cached_audit: false,
        },
    ];
    let mut db = BibDatabase::new();
    let out =
        partition_and_format_bibliography(&items, &ShortcutRegistry::default(), true, &mut db);
    let child_pos = out.find("z_child").expect("child present");
    let parent_pos = out.find("a_proc").expect("parent present");
    assert!(
        child_pos < parent_pos,
        "expected crossref child before parent in same section:\n{out}"
    );
}

#[test]
fn test_reset_restores_eprint_wrong_and_arxiv_wrong() {
    let mut entry = BibEntry::new("k", "article");
    entry
        .fields
        .insert("eprint_wrong".to_string(), "2401.01234".to_string());
    entry
        .fields
        .insert("arxiv_wrong".to_string(), "math/0601001".to_string());
    entry
        .fields
        .insert("dider_audit".to_string(), "HALLUCINATION: old".to_string());
    reset::reset_entry_dider_fields(&mut entry);
    assert_eq!(
        entry.fields.get("eprint").map(String::as_str),
        Some("2401.01234")
    );
    assert_eq!(
        entry.fields.get("arxiv").map(String::as_str),
        Some("math/0601001")
    );
    assert!(!entry.fields.contains_key("eprint_wrong"));
    assert!(!entry.fields.contains_key("arxiv_wrong"));
    assert!(!entry.fields.contains_key("dider_audit"));
}

#[tokio::test]
async fn test_already_audited_verified_reused_without_network_and_carries_update() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let mut entry = BibEntry::new("cached2025", "article");
    entry
        .fields
        .insert("title".to_string(), "Already Audited Paper".to_string());
    entry
        .fields
        .insert("author".to_string(), "Jane Doe".to_string());
    entry
        .fields
        .insert("doi".to_string(), "10.1000/not-in-cache".to_string());
    entry
        .fields
        .insert("dider_audit".to_string(), "VERIFIED".to_string());
    entry
        .fields
        .insert("dider_en".to_string(), "2025-01-01".to_string());
    entry.fields.insert(
        "dider_update".to_string(),
        "RETRACTION doi:10.1000/ret via:crossref; for:10.1000/not-in-cache".to_string(),
    );
    let mut items = verify_all_entries(
        &[entry],
        Arc::new(super::unreachable_client()),
        Arc::new(vec!["crossref".to_string()]),
        1,
        &DoiCache::new(),
    )
    .await
    .unwrap();
    assert!(items[0].cached_audit);
    assert!(matches!(
        &items[0].status,
        AuditStatus::Verified { source, .. } if source == "cached_audit"
    ));
    let args = super::audit_args(std::path::Path::new("x.bib"), None);
    enrich_and_stamp_entries(&mut items, &args, Arc::new(super::unreachable_client()))
        .await
        .unwrap();
    assert_eq!(
        items[0].entry.fields.get("dider_en").map(String::as_str),
        Some("2025-01-01"),
        "cached audit date must not be overwritten"
    );
    assert!(items[0].updates.has_serious(), "dider_update carried over");
}

#[tokio::test]
async fn test_transient_unreachable_and_replaced_doi_are_reaudited() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let mut transient = BibEntry::new("netdown", "article");
    transient
        .fields
        .insert("title".to_string(), "Offline Paper".to_string());
    transient
        .fields
        .insert("author".to_string(), "Jane Doe".to_string());
    transient
        .fields
        .insert("doi".to_string(), "10.1000/offline".to_string());
    transient.fields.insert(
        "dider_audit".to_string(),
        format!("UNVERIFIED: {DOI_UNREACHABLE_REASON}"),
    );
    let cache =
        super::cache_with_resolved_doi("10.1000/offline", "Offline Paper", "Jane Doe").await;
    let res = audit_single_entry(transient, &super::unreachable_client(), &[], &cache).await;
    assert!(
        !res.cached_audit,
        "transient unreachable must be re-checked"
    );
    assert!(matches!(
        &res.status,
        AuditStatus::Verified { source, .. } if source == "doi"
    ));

    let mut fixed = BibEntry::new("repaired", "article");
    fixed
        .fields
        .insert("title".to_string(), "Fixed Paper".to_string());
    fixed
        .fields
        .insert("author".to_string(), "Jane Doe".to_string());
    fixed
        .fields
        .insert("doi".to_string(), "10.1000/fixed".to_string());
    fixed
        .fields
        .insert("doi_wrong".to_string(), "10.1000/old-bad".to_string());
    fixed.fields.insert(
        "dider_audit".to_string(),
        "HALLUCINATION: FABRICATED_DOI (HTTP 404 on doi.org)".to_string(),
    );
    let cache = super::cache_with_resolved_doi("10.1000/fixed", "Fixed Paper", "Jane Doe").await;
    let res = audit_single_entry(fixed, &super::unreachable_client(), &[], &cache).await;
    assert!(!res.cached_audit, "replaced DOI must be re-audited");
    assert!(matches!(
        &res.status,
        AuditStatus::Verified { source, .. } if source == "doi"
    ));
}

#[tokio::test]
async fn test_incremental_audit_reuses_audited_and_checks_new() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let mut old_entry = BibEntry::new("old2024", "article");
    old_entry
        .fields
        .insert("title".to_string(), "Already Checked".to_string());
    old_entry
        .fields
        .insert("author".to_string(), "Alice".to_string());
    old_entry
        .fields
        .insert("dider_audit".to_string(), "VERIFIED".to_string());
    let mut new_entry = BibEntry::new("new2025", "article");
    new_entry
        .fields
        .insert("title".to_string(), "Brand New Paper".to_string());
    new_entry
        .fields
        .insert("author".to_string(), "Bob".to_string());
    new_entry
        .fields
        .insert("doi".to_string(), "10.1000/new".to_string());
    let cache = super::cache_with_resolved_doi("10.1000/new", "Brand New Paper", "Bob").await;
    let items = verify_all_entries(
        &[old_entry, new_entry],
        Arc::new(super::unreachable_client()),
        Arc::new(Vec::new()),
        1,
        &cache,
    )
    .await
    .unwrap();
    assert!(items[0].cached_audit);
    assert!(!items[1].cached_audit);
    assert!(matches!(items[1].status, AuditStatus::Verified { .. }));
}
