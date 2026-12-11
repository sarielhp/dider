use super::super::tests::enrich_options;
use super::*;
use crate::matcher::Matcher;
use crate::models::BibEntry;
use crate::resolvers::Candidate;
use crate::resolvers::enricher::{DoiCache, EnrichOptions, EnrichmentSummary};
use reqwest::Client;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Mutex;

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
fn test_ranking_rejects_bogus_but_accepts_genuine_candidate() {
    // Feed hand-built candidates through the same Ranking the enricher
    // uses (Tier 1 merge -> Ranking::offer): bogus Doe/generic-title hit
    // scores below the threshold and never becomes best; the genuine
    // candidate (case/punctuation/LaTeX differences, initials) does.
    let mut bogus_entry = BibEntry::new("d-ttw-19", "article");
    bogus_entry.set_field("author", "Jane Doe");
    bogus_entry.set_field("title", "Test Title Words");
    bogus_entry.set_field("journal", "Journal");
    bogus_entry.set_field("year", "2019");
    let bogus = Candidate {
        source: "crossref".to_string(),
        title: Some("Test Title Words".to_string()),
        authors: vec!["John Doe".to_string()],
        year: Some("2019".to_string()),
        doi: Some("10.1000/bogus".to_string()),
        journal: Some("Journal of Examples".to_string()),
        ..Default::default()
    };
    let bogus_score = Matcher::score(&bogus_entry, &bogus);
    let mut ranking = Ranking::default();
    ranking.offer(bogus, bogus_score, 0.82);
    assert!(ranking.best.is_none(), "bogus score was {bogus_score}");

    let mut entry = BibEntry::new("williams2023", "article");
    entry.set_field("title", r"{\em Fast Matrix Multiplication}: Revisited!");
    entry.set_field("author", "V. Williams and R. Xu");
    entry.set_field("year", "2023");
    let genuine = Candidate {
        source: "crossref".to_string(),
        title: Some("Fast Matrix Multiplication Revisited".to_string()),
        authors: vec!["Virginia Williams".to_string(), "Renfei Xu".to_string()],
        year: Some("2023".to_string()),
        doi: Some("10.1145/3618260.3649767".to_string()),
        ..Default::default()
    };
    let genuine_score = Matcher::score(&entry, &genuine);
    let mut ranking = Ranking::default();
    ranking.offer(genuine, genuine_score, 0.82);
    let (best, score) = ranking.best.expect("genuine candidate accepted");
    assert_eq!(best.source, "crossref");
    assert_eq!(score, 1.0);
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
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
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
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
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
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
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
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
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
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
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
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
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
    crate::resolvers::alternatives::record_alternatives(&mut entry, &considered, 0.82);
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
    let kept = crate::resolvers::alternatives::screen_considered(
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
