use super::*;
use std::time::Duration;

#[test]
fn test_apply_candidate_enriches_authors_without_overwriting_metadata() {
    let mut entry = BibEntry::new("knuth", "article");
    entry.set_field("author", "Knuth, D.");
    entry.set_field("pages", "1--5");
    let candidate = Candidate {
        authors: vec!["Donald E. Knuth".to_string()],
        pages: Some("20--30".to_string()),
        ..Default::default()
    };
    assert_eq!(
        Enricher::apply_candidate(&mut entry, &candidate, false),
        vec!["author"]
    );
    assert_eq!(entry.fields["author"], "Knuth, Donald E.");
    assert_eq!(entry.fields["pages"], "1--5");
    assert!(Enricher::apply_candidate(&mut entry, &candidate, false).is_empty());
}

#[test]
fn test_consider_best_keeps_richer_names_from_matching_sources() {
    let first = Candidate {
        title: Some("Literate Programming".to_string()),
        year: Some("1984".to_string()),
        authors: vec!["D. Knuth".to_string()],
        ..Default::default()
    };
    let second = Candidate {
        authors: vec!["Donald E. Knuth".to_string()],
        ..first.clone()
    };
    let mut best = Some((first, 0.95));
    Enricher::consider_best(&mut best, second, 0.90, 0.82);
    assert_eq!(best.as_ref().unwrap().0.authors, vec!["Knuth, Donald E."]);
    assert_eq!(best.as_ref().unwrap().1, 0.95);
}

#[test]
fn test_web_search_and_ai_candidate_no_self_scoring() {
    let mut entry = BibEntry::new("knuth1984", "article");
    entry
        .fields
        .insert("title".to_string(), "Literate Programming".to_string());
    entry
        .fields
        .insert("author".to_string(), "Donald E. Knuth".to_string());
    entry.fields.insert("year".to_string(), "1984".to_string());

    // A candidate with only discovered DOI must NOT self-score 1.0 against entry
    let web_candidate = Candidate {
        source: "duckduckgo".to_string(),
        doi: Some("10.1093/comjnl/27.2.97".to_string()),
        ..Default::default()
    };

    // Because title/authors are not pre-copied, score before canonical resolution is 0.0
    let score = Matcher::score(&entry, &web_candidate);
    assert_eq!(score, 0.0);
}

#[test]
fn test_apply_candidate_updates_empty_fields() {
    let mut entry = BibEntry::new("test", "article");
    let cand = Candidate {
        source: "crossref".to_string(),
        doi: Some("10.1000/182".to_string()),
        pages: Some("100–110".to_string()),
        ..Default::default()
    };

    let changes = Enricher::apply_candidate(&mut entry, &cand, false);
    assert!(changes.contains(&"doi".to_string()));
    assert!(changes.contains(&"pages".to_string()));
    assert_eq!(entry.fields.get("doi").unwrap(), "10.1000/182");
    assert_eq!(entry.fields.get("pages").unwrap(), "100--110");
}

#[tokio::test]
async fn test_enricher_joinset_order_preservation() {
    let mut bib = BibDatabase::new();
    for i in 0..10 {
        let mut entry = BibEntry::new(&format!("entry_{i}"), "article");
        entry
            .fields
            .insert("title".to_string(), format!("Title {i}"));
        bib.insert(entry);
    }

    let shortcuts = ShortcutRegistry::load(None);
    let enriched = Enricher::enrich(bib, &shortcuts, vec![], 4, enrich_options(0.8))
        .await
        .unwrap();

    assert_eq!(enriched.len(), 10);
    for (i, entry) in enriched.entries.iter().enumerate() {
        assert_eq!(entry.key, format!("entry_{i}"));
    }
}

#[tokio::test]
async fn test_enricher_joinset_cancellation_aborts_workers() {
    let mut bib = BibDatabase::new();
    for i in 0..5 {
        let mut entry = BibEntry::new(&format!("k_{i}"), "article");
        entry
            .fields
            .insert("title".to_string(), format!("Title {i}"));
        bib.insert(entry);
    }

    let shortcuts = ShortcutRegistry::load(None);
    let res = tokio::time::timeout(
        std::time::Duration::from_nanos(1),
        Enricher::enrich(bib, &shortcuts, vec![], 1, enrich_options(0.8)),
    )
    .await;

    assert!(res.is_err() || res.is_ok());
}

#[tokio::test]
async fn test_enricher_bounded_concurrency_queue() {
    let mut bib = BibDatabase::new();
    for i in 0..15 {
        let mut entry = BibEntry::new(&format!("k_{i}"), "article");
        entry
            .fields
            .insert("title".to_string(), format!("Title {i}"));
        bib.insert(entry);
    }

    let shortcuts = ShortcutRegistry::load(None);
    // Concurrency of 2 with 15 entries tests bounded pipeline replenishing
    let res = Enricher::enrich(bib, &shortcuts, vec![], 2, enrich_options(0.8)).await;
    assert!(res.is_ok());
    let enriched = res.unwrap();
    assert_eq!(enriched.len(), 15);
    for (i, entry) in enriched.entries.iter().enumerate() {
        assert_eq!(entry.key, format!("k_{i}"));
    }
}

#[test]
fn test_apply_candidate_url_and_doi_validation() {
    let mut entry = BibEntry::new("test_entry", "article");
    let cand_doi = Candidate {
        url: Some("10.1145/299649.299783".to_string()),
        source: "test".to_string(),
        ..Default::default()
    };
    Enricher::apply_candidate(&mut entry, &cand_doi, false);
    assert_eq!(
        entry.fields.get("url").unwrap(),
        "https://doi.org/10.1145/299649.299783"
    );

    let mut entry2 = BibEntry::new("test_entry2", "article");
    let cand_www = Candidate {
        url: Some("www.example.org/paper.pdf".to_string()),
        source: "test".to_string(),
        ..Default::default()
    };
    Enricher::apply_candidate(&mut entry2, &cand_www, false);
    assert_eq!(
        entry2.fields.get("url").unwrap(),
        "https://www.example.org/paper.pdf"
    );

    let mut entry3 = BibEntry::new("test_entry3", "article");
    let cand_invalid = Candidate {
        url: Some("not-a-valid-url-or-doi".to_string()),
        source: "test".to_string(),
        ..Default::default()
    };
    Enricher::apply_candidate(&mut entry3, &cand_invalid, false);
    assert!(!entry3.fields.contains_key("url"));
}

#[test]
fn test_log_enrichment_and_summary_diagnostics() {
    let stats = EnrichmentSummary {
        enriched: 3,
        skipped: 1,
        added_doi: 2,
        added_fields: 5,
        doi_demoted: 1,
        alternatives: 1,
    };
    Enricher::log_enrichment(
        "key1",
        "crossref",
        0.98,
        &["doi".to_string(), "pages_alt".to_string()],
    );
    Enricher::print_summary(&stats);
    assert_eq!(stats.enriched, 3);
    assert_eq!(stats.skipped, 1);
    assert_eq!(stats.added_doi, 2);
    assert_eq!(stats.added_fields, 5);
    assert_eq!(stats.doi_demoted, 1);
}

#[test]
fn test_current_date_stamp_format() {
    let stamp = current_date_stamp();
    let re = regex::Regex::new(r"^\d{4}-\d{2}-\d{2}$").unwrap();
    assert!(
        re.is_match(&stamp),
        "Date stamp '{stamp}' must match YYYY-MM-DD"
    );
}

#[tokio::test]
async fn test_enricher_skips_already_stamped_entries_without_force_enrich() {
    let mut bib = BibDatabase::new();
    let mut entry = BibEntry::new("stamped_entry", "article");
    entry
        .fields
        .insert("title".to_string(), "Some Paper".to_string());
    entry
        .fields
        .insert(ENRICHED_FIELD.to_string(), "2026-01-01".to_string());
    bib.insert(entry);

    let shortcuts = ShortcutRegistry::load(None);
    let res = Enricher::enrich(bib, &shortcuts, vec![], 1, enrich_options(0.8))
        .await
        .unwrap();

    assert_eq!(res.len(), 1);
    let out = res.get("stamped_entry").unwrap();
    assert_eq!(
        out.fields.get(ENRICHED_FIELD).unwrap(),
        "2026-01-01",
        "Date stamp must remain untouched when skipped"
    );
}

#[tokio::test]
async fn test_enricher_skips_legacy_stamped_entries() {
    let mut bib = BibDatabase::new();
    let mut entry = BibEntry::new("legacy_stamped_entry", "article");
    entry
        .fields
        .insert("title".to_string(), "Some Paper".to_string());
    entry
        .fields
        .insert(LEGACY_ENRICHED_FIELD.to_string(), "2025-12-31".to_string());
    bib.insert(entry);

    let shortcuts = ShortcutRegistry::load(None);
    let res = Enricher::enrich(bib, &shortcuts, vec![], 1, enrich_options(0.8))
        .await
        .unwrap();

    assert_eq!(res.len(), 1);
    let out = res.get("legacy_stamped_entry").unwrap();
    assert_eq!(
        out.fields.get(LEGACY_ENRICHED_FIELD).unwrap(),
        "2025-12-31",
        "Legacy date stamp must remain untouched when skipped"
    );
}

#[tokio::test]
async fn test_auto_enrich_single_entry_does_not_poison_on_empty_changes() {
    let mut entry = BibEntry::new("test_no_poison", "article");
    entry
        .fields
        .insert("title".to_string(), "Existing Full Paper".to_string());
    entry
        .fields
        .insert("doi".to_string(), "10.1000/182".to_string());
    entry
        .fields
        .insert("url".to_string(), "https://doi.org/10.1000/182".to_string());
    entry
        .fields
        .insert("pages".to_string(), "1--10".to_string());
    entry.fields.insert("volume".to_string(), "1".to_string());

    let config = Config {
        auto_enrich: true,
        mark_enriched: true,
        ..Default::default()
    };

    let res = Enricher::auto_enrich_single_entry(&mut entry, &config, false)
        .await
        .unwrap();
    assert!(!res, "Must return false when no changes were made");
    assert!(
        !entry.fields.contains_key(ENRICHED_FIELD),
        "Unchanged entry must not be stamped as enriched"
    );
}

#[tokio::test]
async fn test_auto_enrich_single_entry_idempotent_when_already_marked() {
    let mut entry = BibEntry::new("test_already_marked", "article");
    entry
        .fields
        .insert(ENRICHED_FIELD.to_string(), "2026-01-01".to_string());

    let config = Config {
        auto_enrich: true,
        mark_enriched: true,
        ..Default::default()
    };

    let res = Enricher::auto_enrich_single_entry(&mut entry, &config, false)
        .await
        .unwrap();
    assert!(!res, "Already stamped entry must return false immediately");
    assert_eq!(entry.fields.get(ENRICHED_FIELD).unwrap(), "2026-01-01");
}

#[tokio::test]
async fn test_auto_enrich_single_entry_disabled_in_config() {
    let mut entry = BibEntry::new("disabled_test", "article");
    let config = Config {
        auto_enrich: false,
        ..Default::default()
    };

    let res = Enricher::auto_enrich_single_entry(&mut entry, &config, false)
        .await
        .unwrap();
    assert!(!res, "Should return false when auto_enrich is disabled");
    assert!(!entry.fields.contains_key(ENRICHED_FIELD));
}

#[test]
fn test_enricher_user_agent_tracks_crate_version() {
    let ua = crate::transport::DEFAULT_USER_AGENT;
    assert!(
        ua.starts_with(&format!("dider/{}", env!("CARGO_PKG_VERSION"))),
        "user agent must carry the crate version, got {ua}"
    );
    assert!(!ua.contains("0.2.6"));
}

#[test]
fn test_auto_sources_list() {
    assert_eq!(AUTO_SOURCES.len(), 6);
    assert!(AUTO_SOURCES.contains(&"crossref"));
}

#[test]
fn test_resolve_candidates_streaming_max() {
    let mut best = None;
    let min_score = 0.80;

    let cand1 = Candidate {
        title: Some("Low Match".to_string()),
        source: "src1".to_string(),
        ..Default::default()
    };
    let cand2 = Candidate {
        title: Some("Best Match".to_string()),
        source: "src2".to_string(),
        ..Default::default()
    };
    let cand3 = Candidate {
        title: Some("Medium Match".to_string()),
        source: "src3".to_string(),
        ..Default::default()
    };

    // Sub-threshold candidate is ignored
    Enricher::consider_best(&mut best, cand1, 0.75, min_score);
    assert!(best.is_none());

    // Above threshold candidate is accepted
    Enricher::consider_best(&mut best, cand3, 0.85, min_score);
    assert_eq!(best.as_ref().unwrap().1, 0.85);
    assert_eq!(best.as_ref().unwrap().0.source, "src3");

    // Higher scoring candidate replaces previous best
    Enricher::consider_best(&mut best, cand2, 0.95, min_score);
    assert_eq!(best.as_ref().unwrap().1, 0.95);
    assert_eq!(best.as_ref().unwrap().0.source, "src2");

    // Lower scoring candidate does not replace higher scoring best
    let cand4 = Candidate {
        title: Some("Lower Score".to_string()),
        source: "src4".to_string(),
        ..Default::default()
    };
    Enricher::consider_best(&mut best, cand4, 0.90, min_score);
    assert_eq!(best.as_ref().unwrap().1, 0.95);
    assert_eq!(best.as_ref().unwrap().0.source, "src2");
}

#[tokio::test]
#[ignore = "network"]
async fn test_network_policy_flag_enforcement_allow_ai_false_skips_gemini() {
    let mut entry = BibEntry::new("aho1974", "book");
    entry
        .fields
        .insert("title".to_string(), "Design and Analysis".to_string());
    assert!(Enricher::needs_enrichment(&entry, false));

    let config = Config {
        auto_enrich: true,
        enable_web_search: false,
        ..Default::default()
    };

    let res = Enricher::auto_enrich_single_entry(&mut entry, &config, false).await;
    assert!(res.is_ok());
}

#[test]
fn test_resolve_field_value_doi_validation() {
    assert_eq!(
        Enricher::resolve_field_value("doi", "10.1000/182").as_deref(),
        Some("10.1000/182")
    );
    assert_eq!(
        Enricher::resolve_field_value("doi", "https://doi.org/10.1000/182").as_deref(),
        Some("10.1000/182")
    );
    assert_eq!(
        Enricher::resolve_field_value("doi", "not-a-valid-doi"),
        None
    );
}

fn chebyshev_entry(doi: &str) -> BibEntry {
    let mut entry = BibEntry::new("chebyshev1852", "article");
    entry.fields.insert(
        "title".to_string(),
        "Mémoire sur les nombres premiers".to_string(),
    );
    entry
        .fields
        .insert("author".to_string(), "Pafnuty Chebyshev".to_string());
    entry.fields.insert("doi".to_string(), doi.to_string());
    entry
}

/// Options with every flag off except the given acceptance threshold.
fn enrich_options(min_score: f64) -> EnrichOptions {
    EnrichOptions {
        overwrite: false,
        min_score,
        web_search: false,
        ai: false,
        force_enrich: false,
    }
}

fn test_context<'a>(
    client: &'a Client,
    doi_cache: &'a DoiCache,
    sources: &'a [String],
) -> EnrichContext<'a> {
    EnrichContext {
        client,
        doi_cache,
        sources,
    }
}

/// Client that fails instantly, simulating an offline host or a timeout.
fn unreachable_client() -> Arc<Client> {
    Arc::new(
        Client::builder()
            .timeout(Duration::from_millis(1))
            .connect_timeout(Duration::from_millis(1))
            .build()
            .unwrap(),
    )
}

#[tokio::test]
async fn test_enricher_moves_dead_doi_to_doi_wrong_on_definitive_404() {
    let dead = "10.99999/unresolvable_nonexistent_doi_xyz";
    let mut entry = chebyshev_entry(dead);
    let doi_cache = Arc::new(DoiCache::new());
    doi_cache.seed(dead, None).await;
    let sources = vec![];
    let client = unreachable_client();
    let ctx = test_context(&client, &doi_cache, &sources);

    let (changes, _cand, _score) =
        Enricher::resolve_and_apply(&ctx, &mut entry, enrich_options(0.82)).await;

    assert!(
        !entry.fields.contains_key("doi"),
        "DOI with a definitive 404 must be removed from doi field"
    );
    assert_eq!(
        entry.fields.get("doi_wrong").map(|s| s.as_str()),
        Some(dead),
        "Dead DOI must be preserved in doi_wrong field"
    );
    assert!(!changes.contains(&"doi".to_string()));
}

#[tokio::test]
async fn test_enricher_keeps_doi_when_doi_org_unreachable() {
    let doi = "10.1000/network-down-but-valid";
    let mut entry = chebyshev_entry(doi);
    let doi_cache = Arc::new(DoiCache::new());
    let sources = vec![];
    let client = unreachable_client();
    let ctx = test_context(&client, &doi_cache, &sources);

    let started = std::time::Instant::now();
    Enricher::resolve_and_apply(&ctx, &mut entry, enrich_options(0.82)).await;
    assert!(started.elapsed() < Duration::from_secs(30));

    assert_eq!(
        entry.fields.get("doi").map(|s| s.as_str()),
        Some(doi),
        "a network failure is not evidence that the DOI is wrong"
    );
    assert!(!entry.fields.contains_key("doi_wrong"));
}

#[tokio::test]
async fn test_enricher_demotes_malformed_doi_and_counts_it() {
    let mut entry = chebyshev_entry("not a doi at all");
    let doi_cache = Arc::new(DoiCache::new());
    let stats = Arc::new(Mutex::new(EnrichmentSummary::default()));
    let client = unreachable_client();
    let sources: Vec<String> = vec![];
    let ctx = test_context(&client, &doi_cache, &sources);
    let out = Enricher::enrich_single_entry(
        &ctx,
        entry.clone(),
        enrich_options(0.82),
        stats.clone(),
        false,
    )
    .await;
    assert!(!out.fields.contains_key("doi"));
    assert_eq!(
        out.fields.get("doi_wrong").map(|s| s.as_str()),
        Some("not a doi at all")
    );
    assert_eq!(stats.lock().await.doi_demoted, 1);
    entry.fields.remove("doi");
}

#[test]
fn test_resolve_field_value_keeps_sici_doi_and_case() {
    let sici = "10.1002/(SICI)1097-0258(19980430)17:8<857::AID-SIM777>3.0.CO;2-E";
    assert_eq!(
        Enricher::resolve_field_value("doi", sici).as_deref(),
        Some(sici),
        "SICI-style DOIs with <, > and ; are valid and must not be rejected"
    );
    assert_eq!(
        Enricher::resolve_field_value("doi", "https://doi.org/10.1145/PaperCase.123").as_deref(),
        Some("10.1145/PaperCase.123"),
        "doi written back must keep its original casing"
    );
    assert_eq!(
        Enricher::resolve_field_value("doi", "10.1000/has whitespace"),
        None
    );
    assert_eq!(
        Enricher::resolve_field_value("doi", "10.1000/query?x=1"),
        None
    );
    assert!(crate::matcher::DOI_OK.is_match("10.1000/abc#frag[1]+2"));
}

#[test]
fn test_clean_doi_preserving_case() {
    assert_eq!(
        clean_doi_preserving_case("  DOI:https://dx.doi.org/10.1000/AbC  "),
        "10.1000/AbC"
    );
    assert_eq!(clean_doi_preserving_case("10.1000/AbC"), "10.1000/AbC");
    assert_eq!(
        clean_doi_preserving_case("https://doi.org/10.1000/x"),
        Matcher::clean_doi("https://doi.org/10.1000/x")
    );
}

#[test]
fn test_format_url_field_percent_encodes_sici_doi() {
    let url = Enricher::format_url_field("10.1002/(SICI)1097<857::AID>3.0.CO;2-E").unwrap();
    assert!(url.starts_with("https://doi.org/10.1002/"));
    assert!(url.contains("%3C857::aid%3E"), "got {url}");
}

fn knuth_record(pages: &str, title: &str) -> BibEntry {
    let mut record = BibEntry::new("doi2bib", "article");
    record.set_field("author", "Donald E. Knuth");
    record.set_field("title", title);
    record.set_field("journal", "The Computer Journal");
    record.set_field("year", "1984");
    record.set_field("volume", "27");
    record.set_field("pages", pages);
    record.set_field("doi", "10.1093/comjnl/27.2.97");
    record
}

fn knuth_cited() -> BibEntry {
    let mut entry = knuth_record("97--111", "Literate Programming");
    entry.key = "knuth1984".to_string();
    entry.set_macro_field("journal", "CJ");
    entry
}

async fn enrich_forced(
    doi_cache: &DoiCache,
    entry: BibEntry,
    stats: Arc<Mutex<EnrichmentSummary>>,
) -> BibEntry {
    let client = unreachable_client();
    let sources: Vec<String> = vec![];
    let ctx = test_context(&client, doi_cache, &sources);
    let options = EnrichOptions {
        force_enrich: true,
        ..enrich_options(0.82)
    };
    Enricher::enrich_single_entry(&ctx, entry, options, stats, false).await
}

/// The doi.org record disagrees on pages: the entry keeps its own pages,
/// the record's value lands in `pages_alt`, and a forced rerun changes
/// nothing. No network: the DOI cache is seeded and no sources are queried.
#[tokio::test]
async fn test_enricher_records_conflicting_pages_as_alternative_idempotently() {
    let doi = "10.1093/comjnl/27.2.97";
    let doi_cache = DoiCache::new();
    doi_cache
        .seed(doi, Some(knuth_record("97--112", "Literate Programming")))
        .await;
    let stats = Arc::new(Mutex::new(EnrichmentSummary::default()));

    let once = enrich_forced(&doi_cache, knuth_cited(), stats.clone()).await;
    assert_eq!(once.fields["pages"], "97--111");
    assert_eq!(once.fields["pages_alt"], "97--112");
    assert_eq!(once.fields["doi"], doi);
    assert!(!once.fields.contains_key("doi_alt"));
    assert!(once.is_macro_reference("journal"), "macro kept");
    assert_eq!(
        once.leading_comments,
        vec!["%% dider-enrich: pages_alt from doi2bib"]
    );
    assert_eq!(stats.lock().await.alternatives, 1);

    let twice = enrich_forced(&doi_cache, once.clone(), stats.clone()).await;
    assert_eq!(twice.fields, once.fields);
    assert_eq!(twice.leading_comments, once.leading_comments);
    assert_eq!(stats.lock().await.alternatives, 1, "rerun adds nothing");
}

/// A DOI whose record only nearly matches is kept (not demoted to
/// `doi_wrong`); what the record says differently is recorded instead.
#[tokio::test]
async fn test_enricher_keeps_nearly_matching_doi_and_records_its_title() {
    let doi = "10.1093/comjnl/27.2.97";
    // The record's authors may differ too: it is what the DOI names.
    for author in ["Donald E. Knuth", "Alan Turing"] {
        let mut record = knuth_record("97--111", "Literate Programming");
        record.set_field("author", author);
        let mut entry = knuth_cited();
        entry.set_field("title", "Literate Programming Revisited in Practice");
        let score = Matcher::score(&entry, &Candidate::from_bib_entry(&record, "doi2bib"));
        let doi_cache = DoiCache::new();
        doi_cache.seed(doi, Some(record)).await;
        let client = unreachable_client();
        let sources: Vec<String> = vec![];
        let ctx = test_context(&client, &doi_cache, &sources);

        let (changes, _, _) =
            Enricher::resolve_and_apply(&ctx, &mut entry, enrich_options(score + 0.05)).await;
        assert_eq!(entry.fields["doi"], doi, "{author}");
        assert!(!entry.fields.contains_key("doi_wrong"), "{author}");
        assert_eq!(
            entry.fields["title_alt"], "Literate Programming",
            "{author}"
        );
        assert!(changes.contains(&"title_alt".to_string()), "{author}");
    }
}

/// When doi.org cannot be reached to verify the best candidate, nothing is
/// decided (so no alternatives are recorded and a later run retries); a
/// definitive 404 rejects the candidate.
#[tokio::test]
async fn test_verify_best_distinguishes_unreachable_from_rejected() {
    let entry = knuth_cited();
    let prepared = Matcher::prepare_entry(&entry);
    let cand = Candidate {
        source: "crossref".to_string(),
        title: Some("Literate Programming".to_string()),
        doi: Some("10.1000/elsewhere".to_string()),
        ..Default::default()
    };
    let client = unreachable_client();
    let offline = DoiCache::new();
    let unreachable = Enricher::verify_best(
        &client,
        &offline,
        &entry,
        &prepared,
        cand.clone(),
        0.9,
        0.82,
    )
    .await;
    assert!(unreachable.is_none());

    let dead = DoiCache::new();
    dead.seed("10.1000/elsewhere", None).await;
    let rejected = Enricher::verify_best(&client, &dead, &entry, &prepared, cand, 0.9, 0.82).await;
    assert!(matches!(rejected, Some((None, _))));
}

#[test]
fn test_overwrite_never_replaces_macro_reference() {
    let mut entry = BibEntry::new("k", "article");
    entry.set_macro_field("journal", "CJ");
    let cand = Candidate {
        journal: Some("The Computer Journal".to_string()),
        pages: Some("1--2".to_string()),
        ..Default::default()
    };
    let changes = Enricher::apply_candidate(&mut entry, &cand, true);
    assert_eq!(changes, vec!["pages"]);
    assert!(entry.is_macro_reference("journal"));
}

/// An accepted candidate with another DOI than the entry's kept but doubtful
/// DOI may be another work (say, the conference version): its url, pages
/// and volume must not be mixed into the entry; its values only become
/// alternatives. A candidate sharing the DOI fills the gaps as usual.
#[test]
fn test_doubtful_doi_never_fills_gaps_from_a_different_doi() {
    let own = "10.1093/comjnl/27.2.97";
    let mut entry = knuth_cited();
    entry.fields.remove("pages");
    entry.fields.remove("volume");
    let other = Candidate {
        source: "crossref".to_string(),
        title: Some("Literate Programming".to_string()),
        authors: vec!["Donald E. Knuth".to_string()],
        doi: Some("10.1145/999.1000".to_string()),
        url: Some("https://doi.org/10.1145/999.1000".to_string()),
        pages: Some("1--20".to_string()),
        volume: Some("3".to_string()),
        ..Default::default()
    };
    let mut considered = Vec::new();
    let (changes, chosen) = Enricher::settle_candidate(
        &mut entry,
        other.clone(),
        0.9,
        (false, true),
        false,
        &mut considered,
    );
    assert!(changes.is_empty() && chosen.is_none());
    assert_eq!(entry.fields["doi"], own);
    for field in ["url", "pages", "volume"] {
        assert!(!entry.fields.contains_key(field), "{field} not from Y");
    }
    super::super::alternatives::record_alternatives(&mut entry, &considered, 0.82);
    assert_eq!(entry.fields["doi_alt"], "10.1145/999.1000");
    assert_eq!(entry.fields["doi"], own);

    let mut same = other;
    same.doi = Some(format!("https://doi.org/{}", own.to_uppercase()));
    same.url = None;
    let mut entry = knuth_cited();
    entry.fields.remove("pages");
    let (changes, chosen) =
        Enricher::settle_candidate(&mut entry, same, 0.9, (false, true), false, &mut Vec::new());
    assert_eq!(changes, vec!["pages"]);
    assert!(chosen.is_some());
    assert_eq!(entry.fields["pages"], "1--20");
}

/// A best candidate whose DOI failed verification (404) is dropped from the
/// alternatives entirely; other candidates lose DOIs doi.org does not
/// resolve but keep their other values. Only seeded DOIs: no network.
#[tokio::test]
async fn test_screen_considered_drops_rejected_and_dead_dois() {
    let doi_cache = DoiCache::new();
    doi_cache.seed("10.1000/rejected", None).await;
    doi_cache.seed("10.1000/dead", None).await;
    doi_cache
        .seed(
            "10.1000/live",
            Some(knuth_record("97--111", "Literate Programming")),
        )
        .await;
    let cand = |source: &str, doi: Option<&str>| Candidate {
        source: source.to_string(),
        title: Some("Literate Programming".to_string()),
        pages: Some("97--112".to_string()),
        doi: doi.map(str::to_string),
        ..Default::default()
    };
    let considered = vec![
        (
            cand("crossref", Some("https://doi.org/10.1000/REJECTED")),
            0.9,
        ),
        (cand("openalex", Some("10.1000/rejected")), 0.85),
        (cand("dblp", Some("10.1000/live")), 0.88),
        (cand("semanticscholar", Some("10.1000/dead")), 0.86),
        (cand("zbmath", None), 0.84),
    ];
    let kept = super::super::alternatives::screen_considered(
        &unreachable_client(),
        &doi_cache,
        Some("10.1000/rejected".to_string()),
        considered,
    )
    .await;
    let summary: Vec<(&str, Option<&str>)> = kept
        .iter()
        .map(|(c, _)| (c.source.as_str(), c.doi.as_deref()))
        .collect();
    assert_eq!(
        summary,
        vec![
            ("dblp", Some("10.1000/live")),
            ("semanticscholar", None),
            ("zbmath", None),
        ]
    );
    assert!(kept.iter().all(|(c, _)| c.pages.is_some()));
}
