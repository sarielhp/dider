use super::*;
use serde_json::json;

/// Crossref works records recorded from `api.crossref.org/works/{doi}`
/// (trimmed to the fields dider reads).
const RETRACTED_WITH_CORRECTION: &str =
    include_str!("../../test_fixtures/crossref/retracted_with_correction.json");
const RETRACTION_NOTICE: &str = include_str!("../../test_fixtures/crossref/retraction_notice.json");
const RETRACTED_IN_PLACE: &str =
    include_str!("../../test_fixtures/crossref/retracted_in_place.json");
const RETRACTED_TWO_SOURCES: &str =
    include_str!("../../test_fixtures/crossref/retracted_two_sources.json");

fn message(fixture: &str) -> Value {
    let body: Value = serde_json::from_str(fixture).expect("fixture is JSON");
    body["message"].clone()
}

#[test]
fn test_parse_retracted_work_with_correction() {
    let notices = parse_update_notices(&message(RETRACTED_WITH_CORRECTION));
    assert_eq!(notices.len(), 2);
    let retraction = &notices[0];
    assert_eq!(retraction.kind, UpdateKind::Retraction);
    assert_eq!(retraction.relation, UpdateRelation::UpdatedBy);
    assert!(retraction.is_serious());
    assert_eq!(
        retraction.doi.as_deref(),
        Some("10.1016/s0140-6736(10)60175-4")
    );
    assert_eq!(retraction.date.as_deref(), Some("2010-02-06"));
    assert_eq!(retraction.sources, vec!["retraction-watch".to_string()]);

    let correction = &notices[1];
    assert_eq!(correction.kind, UpdateKind::Correction);
    assert_eq!(correction.severity(), UpdateSeverity::Informational);
    assert_eq!(correction.date.as_deref(), Some("2004-03-06"));
}

#[test]
fn test_parse_notice_itself_is_informational() {
    let notices = parse_update_notices(&message(RETRACTION_NOTICE));
    assert_eq!(notices.len(), 1);
    let n = &notices[0];
    assert_eq!(n.relation, UpdateRelation::NoticeFor);
    assert_eq!(n.kind, UpdateKind::Retraction);
    assert!(!n.is_serious());
    assert_eq!(n.doi.as_deref(), Some("10.1016/s0140-6736(97)11096-0"));
    assert!(n.describe().contains("itself a RETRACTION notice for"));
}

#[test]
fn test_parse_work_retracted_in_place_reports_once() {
    let notices = parse_update_notices(&message(RETRACTED_IN_PLACE));
    assert_eq!(notices.len(), 1, "{notices:?}");
    assert_eq!(notices[0].relation, UpdateRelation::UpdatedBy);
    assert!(notices[0].is_serious());
    assert_eq!(notices[0].date.as_deref(), Some("2011-03-23"));
}

#[test]
fn test_parse_merges_publisher_and_retraction_watch_sources() {
    let notices = parse_update_notices(&message(RETRACTED_TWO_SOURCES));
    assert_eq!(notices.len(), 1);
    assert_eq!(
        notices[0].sources,
        vec!["retraction-watch".to_string(), "publisher".to_string()]
    );
    assert_eq!(
        notices[0].describe(),
        "RETRACTION notice 10.1177/17588359211061903 (2021-12-15, via retraction-watch, publisher)"
    );
}

#[test]
fn test_parse_is_defensive_about_absent_and_malformed_fields() {
    assert!(parse_update_notices(&json!({})).is_empty());
    assert!(parse_update_notices(&json!({"updated-by": "retraction"})).is_empty());
    assert!(parse_update_notices(&json!({"updated-by": [42, null, {}]})).is_empty());
    let msg = json!({
        "DOI": "10.1000/work",
        "updated-by": [
            {"type": "new_version", "DOI": "10.1000/v2"},
            {"type": "Expression-of-Concern"},
            {"type": "erratum", "DOI": "10.1000/err", "updated": {"date-parts": [[2020, 7]]}},
            {"type": "withdrawal", "DOI": 7, "updated": {"date-time": "2019-01-02T00:00:00Z"}},
            {"type": "correction", "DOI": "10.1000/c", "updated": {"date-parts": [[null]]}}
        ]
    });
    let notices = parse_update_notices(&msg);
    let kinds: Vec<UpdateKind> = notices.iter().map(|n| n.kind).collect();
    assert_eq!(
        kinds,
        vec![
            UpdateKind::ExpressionOfConcern,
            UpdateKind::Withdrawal,
            UpdateKind::Correction,
            UpdateKind::Erratum
        ]
    );
    assert_eq!(notices[0].doi, None);
    assert_eq!(notices[0].date, None);
    assert_eq!(notices[1].doi, None);
    assert_eq!(notices[1].date.as_deref(), Some("2019-01-02"));
    assert_eq!(notices[2].date, None);
    assert_eq!(notices[3].date.as_deref(), Some("2020-07"));
    assert_eq!(
        notices[0].describe(),
        "EXPRESSION OF CONCERN notice (no DOI)"
    );
}

#[test]
fn test_update_field_round_trip() {
    let mut notices = parse_update_notices(&message(RETRACTED_WITH_CORRECTION));
    notices.extend(parse_update_notices(&message(RETRACTION_NOTICE)));
    notices.push(UpdateNotice {
        kind: UpdateKind::Erratum,
        relation: UpdateRelation::UpdatedBy,
        doi: Some("10.1002/(sici)1097-0258(19980815)17:15<1661::aid-sim968>3.0.co;2-2".into()),
        date: None,
        sources: Vec::new(),
    });
    let encoded = encode_update_field("https://doi.org/10.1016/S0140-6736(97)11096-0", &notices);
    assert!(encoded.starts_with(
        "RETRACTION doi:10.1016/s0140-6736(10)60175-4 date:2010-02-06 via:retraction-watch; "
    ));
    assert!(encoded.ends_with("; for:10.1016/s0140-6736(97)11096-0"));
    assert!(encoded.contains("RETRACTION_NOTICE_FOR doi:10.1016/s0140-6736(97)11096-0"));
    assert_eq!(decode_update_field(&encoded), notices);

    // A wrapped or BibTeX-escaped value still decodes; junk items are skipped.
    let wrapped = encoded.replace("; ", ";\n    ").replace('_', "\\_");
    assert_eq!(decode_update_field(&wrapped), notices);
    let noisy = format!("BOGUS doi:10.1/x; {encoded}");
    assert_eq!(decode_update_field(&noisy), notices);
    assert!(decode_update_field("").is_empty());

    // The `for:` item binds the field to the DOI it was read for.
    assert!(update_field_is_for(
        &encoded,
        "10.1016/s0140-6736(97)11096-0"
    ));
    assert!(update_field_is_for(
        &wrapped,
        "doi:10.1016/S0140-6736(97)11096-0"
    ));
    assert!(!update_field_is_for(
        &encoded,
        "10.1016/s0140-6736(97)11096"
    ));
    assert!(!update_field_is_for(&encoded, ""));
    let without_for = encoded.rsplit_once("; for:").unwrap().0;
    assert!(!update_field_is_for(
        without_for,
        "10.1016/s0140-6736(97)11096-0"
    ));
    let escaped = encode_update_field("10.1007/978-3-540_1", &notices).replace('_', "\\_");
    assert!(update_field_is_for(&escaped, "10.1007/978-3-540\\_1"));
}

#[test]
fn test_united_update_field() {
    let doi = "10.1000/ABC";
    let ret = "RETRACTION doi:10.1000/ret; for:10.1000/abc";
    let cor = "CORRECTION doi:10.1000/cor; for:10.1000/abc";
    let stale = "ERRATUM doi:10.1000/err; for:10.1000/old";
    // Missing or stale own field: the incoming one is taken as is.
    assert_eq!(united_update_field(None, ret, doi).as_deref(), Some(ret));
    assert_eq!(
        united_update_field(Some(stale), ret, doi).as_deref(),
        Some(ret)
    );
    // Incoming field for another DOI, or nothing new: no change.
    assert_eq!(united_update_field(None, stale, doi), None);
    assert_eq!(united_update_field(Some(ret), ret, doi), None);
    // Both current: notices united, own first, re-encoded for the DOI.
    let united = united_update_field(Some(cor), ret, doi).unwrap();
    let kinds: Vec<_> = decode_update_field(&united)
        .into_iter()
        .map(|n| n.kind)
        .collect();
    assert_eq!(kinds, vec![UpdateKind::Correction, UpdateKind::Retraction]);
    assert!(update_field_is_for(&united, doi));
}

#[test]
fn test_update_kind_mapping() {
    assert_eq!(
        UpdateKind::from_crossref("expression_of_concern"),
        Some(UpdateKind::ExpressionOfConcern)
    );
    assert_eq!(
        UpdateKind::from_crossref("Partial Retraction"),
        Some(UpdateKind::PartialRetraction)
    );
    assert_eq!(UpdateKind::from_crossref("new_edition"), None);
    assert_eq!(UpdateKind::Withdrawal.severity(), UpdateSeverity::Serious);
    assert_eq!(
        UpdateKind::Corrigendum.severity(),
        UpdateSeverity::Informational
    );
    assert_eq!(
        UpdateKind::ExpressionOfConcern.label(),
        "EXPRESSION OF CONCERN"
    );
}

#[test]
fn test_works_url_encodes_doi_path_segments() {
    assert_eq!(
        works_url("10.1000/abc").unwrap(),
        "https://api.crossref.org/works/10.1000/abc"
    );
    let sici = works_url("10.1002/(sici)1097#x<y>").unwrap();
    assert!(sici.starts_with("https://api.crossref.org/works/10.1002/"));
    assert!(!sici.contains('#'));
    assert!(works_url("not a doi").is_err());
}

fn offline_client() -> Client {
    Client::builder()
        .timeout(std::time::Duration::from_millis(1))
        .connect_timeout(std::time::Duration::from_millis(1))
        .build()
        .unwrap()
}

#[tokio::test]
async fn test_fetch_work_message_reads_recorded_fixture_from_cache() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let cache = crate::http_cache::HttpCache::in_memory().unwrap();
    let doi = "10.1016/s0140-6736(97)11096-0";
    let url = works_url(doi).unwrap();
    cache
        .set(
            &crate::http_cache::request_key(&url, "crossref", None),
            "crossref",
            200,
            RETRACTED_WITH_CORRECTION.as_bytes(),
        )
        .unwrap();
    let policy = crate::transport::RequestPolicy::cache_only();

    let msg = fetch_work_message(&offline_client(), doi, &cache, policy)
        .await
        .unwrap()
        .expect("cached record");
    assert_eq!(parse_update_notices(&msg).len(), 2);

    let miss = fetch_work_message(&offline_client(), "10.1000/uncached", &cache, policy).await;
    assert!(miss.is_err(), "an offline cache miss is not a 404");

    cache
        .set(
            &crate::http_cache::request_key(
                &works_url("10.1000/garbage").unwrap(),
                "crossref",
                None,
            ),
            "crossref",
            200,
            b"<html>",
        )
        .unwrap();
    assert!(
        fetch_work_message(&offline_client(), "10.1000/garbage", &cache, policy)
            .await
            .is_err()
    );
}

#[tokio::test]
async fn test_crossref_works_memo_serves_seeded_answers() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let works = CrossrefWorks::new();
    works
        .seed(
            "10.1016/S0140-6736(97)11096-0",
            Some(message(RETRACTED_WITH_CORRECTION)),
        )
        .await;
    works.seed("10.48550/arXiv.1234.5678", None).await;
    let client = offline_client();
    match works
        .lookup(&client, "https://doi.org/10.1016/s0140-6736(97)11096-0")
        .await
    {
        WorkLookup::Found(msg) => assert_eq!(parse_update_notices(&msg).len(), 2),
        other => panic!("expected memoized record, got {other:?}"),
    }
    assert!(matches!(
        works.lookup(&client, "10.48550/arxiv.1234.5678").await,
        WorkLookup::NotFound
    ));
    assert!(matches!(
        works.lookup(&client, "not a doi").await,
        WorkLookup::Unavailable
    ));
}

#[tokio::test]
async fn test_remembered_search_item_serves_later_lookup_without_request() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let works = CrossrefWorks::new();
    let item = message(RETRACTED_IN_PLACE);
    works.remember(&item).await;
    works.remember(&json!({"title": ["no DOI"]})).await;
    // A remembered answer never replaces an existing one.
    works.seed("10.1000/known", None).await;
    works
        .remember(&json!({"DOI": "10.1000/KNOWN", "updated-by": []}))
        .await;

    let client = offline_client();
    match works.lookup(&client, "10.1007/S11558-011-9105-X").await {
        WorkLookup::Found(msg) => assert!(parse_update_notices(&msg)[0].is_serious()),
        other => panic!("expected remembered record, got {other:?}"),
    }
    assert!(matches!(
        works.lookup(&client, "10.1000/known").await,
        WorkLookup::NotFound
    ));
}
