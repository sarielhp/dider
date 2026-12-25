//! Publisher update notices in `dider audit`, driven by recorded Crossref
//! fixtures; no test touches the network.

use super::super::*;
use super::unreachable_client;
use crate::resolvers::crossref_updates::{
    CrossrefWorks, UPDATE_FIELD, UpdateKind, decode_update_field, parse_update_notices,
};

const WAKEFIELD_DOI: &str = "10.1016/S0140-6736(97)11096-0";
const RETRACTED_WITH_CORRECTION: &str =
    include_str!("../../test_fixtures/crossref/retracted_with_correction.json");
const RETRACTED_IN_PLACE: &str =
    include_str!("../../test_fixtures/crossref/retracted_in_place.json");

fn fixture_message(fixture: &str) -> serde_json::Value {
    let body: serde_json::Value = serde_json::from_str(fixture).unwrap();
    body["message"].clone()
}

fn verified_item(key: &str, doi: &str) -> AuditedItem {
    let mut entry = BibEntry::new(key, "article");
    entry
        .fields
        .insert("title".to_string(), format!("Title of {key}"));
    entry.fields.insert("doi".to_string(), doi.to_string());
    AuditedItem {
        entry,
        status: AuditStatus::Verified {
            source: "doi".to_string(),
            resolved_title: format!("Title of {key}"),
            fixed_doi: None,
        },
        banner: None,
        updates: UpdateCheck::default(),
        cached_audit: false,
    }
}

/// A `dider_update` value an earlier audit recorded for `doi`.
fn recorded_field(doi: &str) -> String {
    format!("RETRACTION doi:10.1000/old-notice date:2001; for:{doi}")
}

fn with_recorded(mut item: AuditedItem, for_doi: &str) -> AuditedItem {
    item.entry
        .fields
        .insert(UPDATE_FIELD.to_string(), recorded_field(for_doi));
    item
}

async fn seeded_works() -> CrossrefWorks {
    let works = CrossrefWorks::new();
    works
        .seed(
            WAKEFIELD_DOI,
            Some(fixture_message(RETRACTED_WITH_CORRECTION)),
        )
        .await;
    works.seed("10.1000/not-in-crossref", None).await;
    works
        .seed(
            "10.1000/clean",
            Some(serde_json::json!({"DOI": "10.1000/clean", "title": ["Clean"]})),
        )
        .await;
    works
}

/// Items: retracted, Crossref 404 with a stale field, clean record with a
/// stale field, hallucination with a stale field, arXiv DataCite DOI.
fn mixed_items() -> Vec<AuditedItem> {
    let retracted = verified_item("wakefield1998", WAKEFIELD_DOI);
    let missing = with_recorded(
        verified_item("missing", "10.1000/not-in-crossref"),
        "10.1000/not-in-crossref",
    );
    let clean = with_recorded(verified_item("clean", "10.1000/clean"), "10.1000/clean");
    let mut fake = with_recorded(verified_item("fake", "10.1000/fake"), "10.1000/fake");
    fake.status = AuditStatus::Hallucination(HallucinationReason::FabricatedDOI {
        doi: "10.1000/fake".to_string(),
        status_code: Some(404),
    });
    let arxiv = verified_item("arxiv", "10.48550/arXiv.2101.00001");
    vec![retracted, missing, clean, fake, arxiv]
}

#[tokio::test]
async fn test_check_publisher_updates_classifies_and_stamps() {
    let mut items = mixed_items();
    let works = seeded_works().await;
    let client = Arc::new(unreachable_client());
    updates::check_publisher_updates(&mut items, client, &works, 2, true).await;
    items.iter_mut().for_each(updates::stamp_update_field);

    let retracted = &items[0];
    assert!(retracted.updates.has_serious());
    let kinds: Vec<UpdateKind> = retracted.updates.notices().iter().map(|n| n.kind).collect();
    assert_eq!(kinds, vec![UpdateKind::Retraction, UpdateKind::Correction]);
    let field = retracted.entry.fields.get(UPDATE_FIELD).expect("stamped");
    assert!(field.starts_with("RETRACTION doi:10.1016/s0140-6736(10)60175-4 date:2010-02-06"));
    assert!(
        field.ends_with("; for:10.1016/s0140-6736(97)11096-0"),
        "{field}"
    );
    assert_eq!(decode_update_field(field), retracted.updates.notices());

    for cleared in &items[1..4] {
        assert_eq!(cleared.updates, UpdateCheck::Checked(Vec::new()));
        assert!(
            !cleared.entry.fields.contains_key(UPDATE_FIELD),
            "{}: definitive answer clears the stale field",
            cleared.entry.key
        );
    }
    assert_eq!(items[4].updates, UpdateCheck::NotChecked, "DataCite DOI");
}

#[tokio::test]
async fn test_unconsulted_crossref_keeps_recorded_notices() {
    let mut items = mixed_items();
    let works = seeded_works().await;
    let client = Arc::new(unreachable_client());
    updates::check_publisher_updates(&mut items, client, &works, 2, false).await;
    items.iter_mut().for_each(updates::stamp_update_field);

    let missing = &items[1];
    assert!(matches!(missing.updates, UpdateCheck::Carried(_)));
    assert!(missing.updates.has_serious());
    assert_eq!(
        missing.entry.fields.get(UPDATE_FIELD),
        Some(&recorded_field("10.1000/not-in-crossref")),
        "a serious flag is never erased without a definitive answer"
    );
    assert_eq!(items[0].updates, UpdateCheck::NotChecked);
    assert!(!items[3].entry.fields.contains_key(UPDATE_FIELD));

    let banner = updates::format_update_banner(&missing.updates).unwrap();
    assert!(banner.contains("Recorded by an earlier audit; not re-checked this run."));
    assert!(!banner.contains("unavailable"));
    assert!(updates::unavailable_summary(&items).is_none());
}

/// Regression: a recorded flag must not outlive the DOI it was computed
/// for. An entry edited in place to cite a work without a DOI, or with a
/// different DOI, loses the old notices instead of carrying them forever.
#[tokio::test]
async fn test_recorded_notices_for_another_doi_are_dropped() {
    let mut no_doi = with_recorded(verified_item("replaced", "unused"), WAKEFIELD_DOI);
    no_doi.entry.fields.remove("doi");
    let new_doi = with_recorded(verified_item("redirected", "10.1000/clean"), WAKEFIELD_DOI);
    let unverified_other = {
        let mut item = with_recorded(verified_item("moved", "10.1000/other"), WAKEFIELD_DOI);
        item.status = AuditStatus::Unverified {
            reason: "not found".to_string(),
        };
        item
    };
    let legacy = {
        let mut item = verified_item("legacy", "10.1000/clean");
        item.entry.fields.insert(
            UPDATE_FIELD.to_string(),
            "RETRACTION doi:10.1000/old-notice".to_string(),
        );
        item
    };
    let works = seeded_works().await;
    for enabled in [true, false] {
        let mut items = vec![
            no_doi.clone(),
            new_doi.clone(),
            unverified_other.clone(),
            legacy.clone(),
        ];
        let client = Arc::new(unreachable_client());
        updates::check_publisher_updates(&mut items, client, &works, 2, enabled).await;
        items.iter_mut().for_each(updates::stamp_update_field);
        for item in &items {
            assert!(
                item.updates.notices().is_empty(),
                "{} (crossref {enabled}): {:?}",
                item.entry.key,
                item.updates
            );
            assert!(!item.entry.fields.contains_key(UPDATE_FIELD));
            assert!(updates::format_update_banner(&item.updates).is_none());
        }
    }
}

/// A DOI written in another form (URL, upper case) still matches the
/// recorded `for:` item, so the notices are carried.
#[tokio::test]
async fn test_recorded_notices_match_doi_spelling_variants() {
    let item = with_recorded(
        verified_item(
            "wakefield1998",
            "https://doi.org/10.1016/S0140-6736(97)11096-0",
        ),
        "10.1016/s0140-6736(97)11096-0",
    );
    let mut items = vec![item];
    let client = Arc::new(unreachable_client());
    updates::check_publisher_updates(&mut items, client, &CrossrefWorks::new(), 1, false).await;
    assert!(matches!(items[0].updates, UpdateCheck::Carried(_)));
    assert!(items[0].updates.has_serious());
}

/// Regression: a failed Crossref lookup is reported, never silent, and a
/// recorded flag for the same DOI is kept with an accurate note.
#[tokio::test]
async fn test_failed_lookups_are_reported() {
    // `?` is outside the DOI grammar, so the lookup fails without a request.
    const UNREACHABLE: &str = "10.1000/unreachable?x";
    let fresh = verified_item("fresh", UNREACHABLE);
    let flagged = with_recorded(verified_item("flagged", UNREACHABLE), UNREACHABLE);
    let mut items = vec![fresh, flagged];
    let works = seeded_works().await;
    let client = Arc::new(unreachable_client());
    updates::check_publisher_updates(&mut items, client, &works, 2, true).await;
    items.iter_mut().for_each(updates::stamp_update_field);

    assert_eq!(items[0].updates, UpdateCheck::Unavailable(Vec::new()));
    assert!(updates::format_update_banner(&items[0].updates).is_none());
    assert!(!items[0].entry.fields.contains_key(UPDATE_FIELD));

    assert!(items[1].updates.lookup_failed() && items[1].updates.has_serious());
    assert_eq!(
        items[1].entry.fields.get(UPDATE_FIELD),
        Some(&recorded_field(UNREACHABLE))
    );
    let banner = updates::format_update_banner(&items[1].updates).unwrap();
    assert!(banner.contains("Recorded by an earlier audit; Crossref was unavailable this run."));

    let summary = updates::unavailable_summary(&items).expect("failures reported");
    assert!(
        summary.starts_with("2 verified DOIs were not checked"),
        "{summary}"
    );
    assert!(
        updates::unavailable_summary(&items[..1])
            .unwrap()
            .starts_with("1 verified DOI was")
    );
}

#[test]
fn test_crossref_requested_follows_sources() {
    assert!(updates::crossref_requested(None));
    assert!(updates::crossref_requested(Some("dblp, Crossref")));
    assert!(!updates::crossref_requested(Some("dblp,arxiv")));
}

#[test]
fn test_update_banners_carry_the_sentinel() {
    let serious = UpdateCheck::Checked(parse_update_notices(&fixture_message(
        RETRACTED_WITH_CORRECTION,
    )));
    let banner = updates::format_update_banner(&serious).unwrap();
    assert!(banner.starts_with("%% dider-audit: !!!"));
    assert!(banner.contains("[PUBLISHER NOTICE: RETRACTION]"));
    assert!(banner.contains("RETRACTION notice 10.1016/s0140-6736(10)60175-4 (2010-02-06"));
    assert!(banner.contains("CORRECTION notice 10.1016/s0140-6736(04)15715-2"));
    for line in banner.lines() {
        assert!(is_dider_generated_comment(line), "{line}");
    }

    let mut informational = serious.notices().to_vec();
    informational.remove(0);
    let banner = updates::format_update_banner(&UpdateCheck::Checked(informational)).unwrap();
    assert!(!banner.contains("!!!"));
    assert!(banner.contains("[PUBLISHER NOTICE: CORRECTION]"));
    assert!(updates::format_update_banner(&UpdateCheck::Checked(Vec::new())).is_none());
}

/// Notice DOI with characters that BibTeX tooling likes to rewrite.
const ODD_NOTICE_DOI: &str = "10.1007/978-3-540_12345_6<x>&y#z~w;2-2";

/// Two retracted entries (one with a user comment), an untouched one and
/// an erratum whose notice DOI has special characters, all Verified.
fn flagged_items() -> Vec<AuditedItem> {
    let mut wakefield = verified_item("wakefield1998", WAKEFIELD_DOI);
    wakefield.updates = UpdateCheck::Checked(parse_update_notices(&fixture_message(
        RETRACTED_WITH_CORRECTION,
    )));
    wakefield
        .entry
        .leading_comments
        .push("% keep: discussed in Section 2".to_string());
    let mut in_place = verified_item("leopard2011", "10.1007/s11558-011-9105-x");
    in_place.updates =
        UpdateCheck::Checked(parse_update_notices(&fixture_message(RETRACTED_IN_PLACE)));
    let plain = verified_item("plain2020", "10.1000/plain");
    let mut odd = verified_item("odd2019", "10.1007/978-3-540_1");
    odd.updates = UpdateCheck::Checked(parse_update_notices(&serde_json::json!({
        "DOI": "10.1007/978-3-540_1",
        "updated-by": [{
            "type": "erratum",
            "DOI": ODD_NOTICE_DOI,
            "source": "publisher",
            "updated": {"date-parts": [[2019, 4]]}
        }]
    })));
    let mut items = vec![wakefield, in_place, plain, odd];
    items.iter_mut().for_each(updates::stamp_update_field);
    items
}

/// Simulates a re-run with the same Crossref answers on a reparsed file.
fn reaudit(previous: &[AuditedItem], mut db: BibDatabase) -> String {
    drop_dider_generated_comments(&mut db);
    let items: Vec<AuditedItem> = previous
        .iter()
        .map(|old| {
            let entry = db.get(&old.entry.key).expect("entry survives").clone();
            AuditedItem {
                entry,
                ..old.clone()
            }
        })
        .collect();
    partition_and_format_bibliography(&items, &ShortcutRegistry::default(), true, &mut db)
}

#[test]
fn test_update_annotations_are_idempotent_under_both_parsers() {
    // `fix_and_parse` loads shortcuts/main bib from the global config.
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let items = flagged_items();
    let mut db = BibDatabase::new();
    db.comments.push("% My bibliography".to_string());
    db.macros
        .push(("LANCET".to_string(), "The Lancet".to_string()));
    db.macros
        .push(("UNUSED".to_string(), "Never referenced".to_string()));
    db.preambles.push("\\newcommand{\\noop}[1]{}".to_string());
    let first =
        partition_and_format_bibliography(&items, &ShortcutRegistry::default(), true, &mut db);

    assert_eq!(first.matches("[PUBLISHER NOTICE: RETRACTION]").count(), 2);
    assert_eq!(first.matches("dider_update").count(), 3);
    assert!(first.contains(&format!("ERRATUM notice {ODD_NOTICE_DOI} (2019-04")));
    let banner_pos = first.find("[PUBLISHER NOTICE: RETRACTION]").unwrap();
    let comment_pos = first.find("% keep: discussed in Section 2").unwrap();
    let entry_pos = first.find("@article{wakefield1998,").unwrap();
    assert!(banner_pos < comment_pos && comment_pos < entry_pos);

    let nom = reaudit(&items, crate::parser::Engine::Nom.parse(&first).unwrap());
    let biblatex = reaudit(
        &items,
        crate::parser::Engine::Biblatex.parse(&first).unwrap(),
    );
    let (fixed, _) = crate::commands::fix::fix_and_parse(&first, true).unwrap();
    let pipeline = reaudit(&items, fixed);
    assert_eq!(nom, first, "nom re-audit must be byte-identical");
    assert_eq!(biblatex, first, "biblatex re-audit must be byte-identical");
    assert_eq!(pipeline, first, "fix + re-audit must be byte-identical");
    assert!(first.contains("@string{UNUSED"));

    let reset = clean_content_for_reset(&first, false).unwrap();
    assert!(!reset.contains("PUBLISHER NOTICE"));
    assert!(!reset.contains(UPDATE_FIELD));
    assert!(reset.contains("% keep: discussed in Section 2"));
    assert!(reset.contains("% My bibliography"));
}

#[test]
fn test_recorded_field_survives_reparse() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let items = flagged_items();
    let mut db = BibDatabase::new();
    let out =
        partition_and_format_bibliography(&items, &ShortcutRegistry::default(), true, &mut db);
    let parses = [
        crate::commands::fix::fix_and_parse(&out, true).unwrap().0,
        crate::parser::Engine::Nom.parse(&out).unwrap(),
        crate::parser::Engine::Biblatex.parse(&out).unwrap(),
    ];
    for parsed in &parses {
        for item in items.iter().filter(|i| !i.updates.notices().is_empty()) {
            let field = parsed
                .get(&item.entry.key)
                .and_then(|e| e.fields.get(UPDATE_FIELD))
                .expect("field written");
            assert_eq!(decode_update_field(field), item.updates.notices());
        }
    }
}

/// Simulates a re-run in which Crossref is not consulted: recorded notices
/// are carried from the reparsed `dider_update` field.
async fn carried_reaudit(previous: &[AuditedItem], mut db: BibDatabase) -> String {
    drop_dider_generated_comments(&mut db);
    let mut items: Vec<AuditedItem> = previous
        .iter()
        .map(|old| AuditedItem {
            entry: db.get(&old.entry.key).expect("entry survives").clone(),
            ..old.clone()
        })
        .collect();
    let works = CrossrefWorks::new();
    let client = Arc::new(unreachable_client());
    updates::check_publisher_updates(&mut items, client, &works, 1, false).await;
    items.iter_mut().for_each(updates::stamp_update_field);
    partition_and_format_bibliography(&items, &ShortcutRegistry::default(), true, &mut db)
}

#[tokio::test]
async fn test_carried_notices_are_idempotent_under_both_parsers() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let items = flagged_items();
    let mut db = BibDatabase::new();
    let first =
        partition_and_format_bibliography(&items, &ShortcutRegistry::default(), true, &mut db);
    let parse_all = |content: &str| {
        [
            crate::commands::fix::fix_and_parse(content, true)
                .unwrap()
                .0,
            crate::parser::Engine::Nom.parse(content).unwrap(),
            crate::parser::Engine::Biblatex.parse(content).unwrap(),
        ]
    };
    let [fixed, nom, biblatex] = parse_all(&first);
    let carried = carried_reaudit(&items, fixed).await;
    assert_eq!(carried_reaudit(&items, nom).await, carried);
    assert_eq!(carried_reaudit(&items, biblatex).await, carried);
    assert_eq!(carried.matches("Recorded by an earlier audit").count(), 3);
    assert!(carried.contains(&format!("ERRATUM notice {ODD_NOTICE_DOI} (2019-04")));
    for line in first.lines().filter(|l| !l.starts_with("%%")) {
        assert!(carried.contains(line), "field text must not drift: {line}");
    }
    for again in parse_all(&carried) {
        assert_eq!(carried_reaudit(&items, again).await, carried);
    }
}

#[tokio::test]
async fn test_retracted_title_marker_is_not_a_semantic_mismatch() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let cache = DoiCache::new();
    let mut resolved = BibEntry::new("x", "article");
    resolved.fields.insert(
        "title".to_string(),
        "RETRACTED ARTICLE: Trust and conditionality".to_string(),
    );
    resolved
        .fields
        .insert("author".to_string(), "Ngaire Woods".to_string());
    cache
        .seed("10.1007/s11558-011-9105-x", Some(resolved))
        .await;
    let mut entry = BibEntry::new("leopard2011", "article");
    entry
        .fields
        .insert("title".to_string(), "Trust and conditionality".to_string());
    entry
        .fields
        .insert("author".to_string(), "Ngaire Woods".to_string());
    entry
        .fields
        .insert("doi".to_string(), "10.1007/s11558-011-9105-x".to_string());
    let audited = audit_single_entry(entry, &unreachable_client(), &[], &cache).await;
    assert!(
        matches!(audited.status, AuditStatus::Verified { .. }),
        "{:?}",
        audited.status
    );
}

#[test]
fn test_audit_json_lists_publisher_notices_per_entry() {
    let mut retracted = verified_item("wakefield", WAKEFIELD_DOI);
    retracted.updates = UpdateCheck::Checked(parse_update_notices(&fixture_message(
        RETRACTED_WITH_CORRECTION,
    )));
    let mut failed = verified_item("later", "10.1/later");
    failed.updates = UpdateCheck::Unavailable(Vec::new());
    let outcome = report::AuditOutcome {
        content: String::new(),
        items: vec![retracted, failed],
        dedup: crate::dedup::DedupReport::default(),
    };
    let mut args = super::json_test_args();
    args.json = true;
    let doc = report::build_json_report(&args, &outcome, &report::Destination::DryRun);
    let v = serde_json::to_value(&doc).unwrap();

    assert_eq!(v["updates_unavailable"], 1);
    let updates = &v["entries"][0]["updates"];
    assert_eq!(updates["check"], "checked");
    let notices = updates["notices"].as_array().unwrap();
    let retraction = notices
        .iter()
        .find(|n| n["kind"] == "retraction")
        .expect("retraction notice");
    assert_eq!(retraction["serious"], true);
    assert_eq!(retraction["relation"], "updated_by");
    assert!(notices.iter().any(|n| n["serious"] == false), "{updates}");
    assert_eq!(v["entries"][1]["updates"]["check"], "unavailable");
}
