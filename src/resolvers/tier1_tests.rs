use super::*;
use crate::resolvers::Candidate;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::Barrier;

const TITLE: &str = "Planar Separators and Parallel Polygon Triangulation";

/// How a local mock provider answers each request.
#[derive(Clone)]
enum Reply {
    Json(serde_json::Value),
    Status(u16),
    Drop,
}

#[derive(Clone)]
struct MockProvider {
    reply: Reply,
    delay: Duration,
    hits: Arc<AtomicUsize>,
    /// When set, the server answers only after every holder has received a
    /// request: a sequential client would wait here forever.
    rendezvous: Option<Arc<Barrier>>,
}

impl MockProvider {
    fn new(reply: Reply, delay_ms: u64) -> Self {
        Self {
            reply,
            delay: Duration::from_millis(delay_ms),
            hits: Arc::new(AtomicUsize::new(0)),
            rendezvous: None,
        }
    }

    fn with_rendezvous(mut self, barrier: &Arc<Barrier>) -> Self {
        self.rendezvous = Some(barrier.clone());
        self
    }
}

async fn answer(mut socket: tokio::net::TcpStream, mock: MockProvider) {
    let mut buf = [0u8; 2048];
    let _ = socket.read(&mut buf).await;
    mock.hits.fetch_add(1, Ordering::SeqCst);
    if let Some(barrier) = &mock.rendezvous {
        barrier.wait().await;
    }
    tokio::time::sleep(mock.delay).await;
    let (status, body) = match &mock.reply {
        Reply::Json(v) => (200, v.to_string()),
        Reply::Status(code) => (*code, String::new()),
        Reply::Drop => return,
    };
    let response = format!(
        "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = socket.write_all(response.as_bytes()).await;
}

/// Starts a local HTTP server and returns its URL.
async fn serve(mock: MockProvider) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        while let Ok((socket, _)) = listener.accept().await {
            tokio::spawn(answer(socket, mock.clone()));
        }
    });
    format!("http://{addr}/works")
}

fn client(timeout_ms: u64) -> reqwest::Client {
    reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_millis(timeout_ms))
        .build()
        .unwrap()
}

/// Test stand-in for a resolver: one GET, errors yield no candidates.
async fn fetch_candidates(
    client: reqwest::Client,
    url: Option<String>,
    provider: Tier1Provider,
) -> Vec<Candidate> {
    let Some(url) = url else {
        return Vec::new();
    };
    let Ok(res) = client.get(&url).send().await else {
        return Vec::new();
    };
    if !res.status().is_success() {
        return Vec::new();
    }
    let Ok(items) = res.json::<Vec<serde_json::Value>>().await else {
        return Vec::new();
    };
    items
        .iter()
        .map(|v| Candidate {
            source: format!("{provider:?}"),
            title: v["title"].as_str().map(str::to_string),
            authors: v["authors"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default(),
            year: v["year"].as_str().map(str::to_string),
            doi: v["doi"].as_str().map(str::to_string),
            ..Default::default()
        })
        .collect()
}

fn record(author: &str, doi: &str) -> serde_json::Value {
    serde_json::json!([{ "title": TITLE, "authors": [author], "year": "1995", "doi": doi }])
}

fn article(sources_book: bool) -> BibEntry {
    let kind = if sources_book { "book" } else { "article" };
    let mut entry = BibEntry::new("goodrich1995", kind);
    entry.fields.insert("title".into(), TITLE.into());
    entry
        .fields
        .insert("author".into(), "Michael T. Goodrich".into());
    entry.fields.insert("year".into(), "1995".into());
    entry
}

fn sources(names: &[&str]) -> Vec<String> {
    names.iter().map(|s| s.to_string()).collect()
}

fn no_breakers(_: Upstream) -> bool {
    false
}

type Urls = HashMap<Tier1Provider, String>;

/// Runs the production fan-out and merge against local mock servers.
async fn run_tier1(
    entry: &BibEntry,
    plan: &Tier1Plan,
    urls: &Urls,
    http: &reqwest::Client,
) -> Option<(Candidate, f64)> {
    let prepared = Matcher::prepare_entry(entry);
    let mut ranking = Ranking::default();
    resolve(plan, &prepared, 0.82, &mut ranking, |p| {
        fetch_candidates(http.clone(), urls.get(&p).cloned(), p)
    })
    .await;
    ranking.best
}

/// The pre-concurrency behaviour: query and merge one provider at a time.
async fn sequential_reference(
    entry: &BibEntry,
    plan: &Tier1Plan,
    urls: &Urls,
    http: &reqwest::Client,
) -> Option<(Candidate, f64)> {
    let prepared = Matcher::prepare_entry(entry);
    let mut best = None;
    for p in MERGE_ORDER {
        let fallback =
            p == Tier1Provider::OpenLibrary && plan.openlibrary_fallback() && best.is_none();
        if !plan.launches(p) && !fallback {
            continue;
        }
        for c in fetch_candidates(http.clone(), urls.get(&p).cloned(), p).await {
            let score = Matcher::score_prepared(&prepared, &c);
            crate::enricher::Enricher::consider_best(&mut best, c, score, 0.82);
        }
    }
    best
}

fn describe(best: &Option<(Candidate, f64)>) -> String {
    format!("{best:?}")
}

#[test]
fn test_plan_follows_sources_and_breakers() {
    let all = sources(&["dblp", "crossref", "arxiv", "openalex", "semanticscholar"]);
    let plan = Tier1Plan::new(&article(false), &all, no_breakers);
    for p in [
        Tier1Provider::Crossref,
        Tier1Provider::Dblp,
        Tier1Provider::OpenAlex,
        Tier1Provider::SemanticScholar,
        Tier1Provider::Arxiv,
    ] {
        assert!(plan.launches(p), "{p:?} must be launched");
    }
    assert!(!plan.launches(Tier1Provider::OpenLibrary));
    assert!(!plan.launches(Tier1Provider::ZbMath));
    assert!(plan.openlibrary_fallback());

    let open = |u: Upstream| matches!(u, Upstream::OpenAlex | Upstream::SemanticScholar);
    let tripped = Tier1Plan::new(&article(false), &all, open);
    assert!(!tripped.launches(Tier1Provider::OpenAlex));
    assert!(!tripped.launches(Tier1Provider::SemanticScholar));
    assert!(tripped.launches(Tier1Provider::Crossref));
}

#[test]
fn test_plan_book_and_identifier_triggers() {
    let book = Tier1Plan::new(&article(true), &sources(&["crossref"]), no_breakers);
    assert!(book.launches(Tier1Provider::OpenLibrary));
    assert!(!book.openlibrary_fallback());

    let mut entry = article(false);
    entry.fields.insert("eprint".into(), "2101.00001".into());
    entry.fields.insert("zbl".into(), "0123.45678".into());
    let plan = Tier1Plan::new(&entry, &[], no_breakers);
    assert!(plan.launches(Tier1Provider::Arxiv));
    assert!(plan.launches(Tier1Provider::ZbMath));
    assert!(!plan.launches(Tier1Provider::Crossref));
    assert!(!plan.openlibrary_fallback());
    let zb_open = Tier1Plan::new(&entry, &[], |u| u == Upstream::ZbMath);
    assert!(!zb_open.launches(Tier1Provider::ZbMath));
}

#[tokio::test]
async fn test_providers_are_in_flight_together() {
    // Each server answers only once all three requests have arrived, so the
    // run can finish only if the providers are queried concurrently.
    let barrier = Arc::new(Barrier::new(3));
    let mut urls = Urls::new();
    for (p, author) in [
        (Tier1Provider::Crossref, "M. T. Goodrich"),
        (Tier1Provider::Dblp, "Michael T. Goodrich"),
        (Tier1Provider::OpenAlex, "Michael Goodrich"),
    ] {
        let mock = MockProvider::new(Reply::Json(record(author, "10.1000/x")), 0)
            .with_rendezvous(&barrier);
        urls.insert(p, serve(mock).await);
    }
    let entry = article(false);
    let plan = Tier1Plan::new(
        &entry,
        &sources(&["crossref", "dblp", "openalex"]),
        no_breakers,
    );
    let best = tokio::time::timeout(
        Duration::from_secs(10),
        run_tier1(&entry, &plan, &urls, &client(20_000)),
    )
    .await
    .expect("providers were queried one after another");
    assert!(best.is_some());
}

#[tokio::test]
async fn test_elapsed_time_tracks_slowest_provider_not_sum() {
    let delay = 400;
    let mut urls = Urls::new();
    let providers = [
        Tier1Provider::Crossref,
        Tier1Provider::Dblp,
        Tier1Provider::OpenAlex,
        Tier1Provider::SemanticScholar,
    ];
    for p in providers {
        let mock = MockProvider::new(
            Reply::Json(record("Michael T. Goodrich", "10.1000/x")),
            delay,
        );
        urls.insert(p, serve(mock).await);
    }
    let entry = article(false);
    let names = sources(&["crossref", "dblp", "openalex", "semanticscholar"]);
    let plan = Tier1Plan::new(&entry, &names, no_breakers);
    let started = Instant::now();
    let best = run_tier1(&entry, &plan, &urls, &client(10_000)).await;
    let elapsed = started.elapsed();
    assert!(best.is_some());
    assert!(elapsed >= Duration::from_millis(delay));
    assert!(
        elapsed < Duration::from_millis(delay * 4 - 500),
        "took {elapsed:?}; the sequential sum is {}ms",
        delay * 4
    );
}

#[tokio::test]
async fn test_merge_is_deterministic_for_every_completion_order() {
    let entry = article(false);
    let prepared = Matcher::prepare_entry(&entry);
    let cand = |author: &str| Candidate {
        title: Some(TITLE.into()),
        authors: vec![author.into()],
        year: Some("1995".into()),
        ..Default::default()
    };
    // Equal scores make the tie-break (earlier provider wins) and the
    // same-title author merge observable.
    assert_eq!(
        Matcher::score_prepared(&prepared, &cand("M. T. Goodrich")),
        Matcher::score_prepared(&prepared, &cand("Michael T. Goodrich")),
    );
    let replies = [
        (
            Tier1Provider::Crossref,
            record("M. T. Goodrich", "10.1000/crossref"),
        ),
        (
            Tier1Provider::Dblp,
            record("Michael T. Goodrich", "10.1000/dblp"),
        ),
        (
            Tier1Provider::OpenAlex,
            record("Michael Goodrich", "10.1000/openalex"),
        ),
    ];
    let plan = Tier1Plan::new(
        &entry,
        &sources(&["crossref", "dblp", "openalex"]),
        no_breakers,
    );
    let delay_orders: [[u64; 3]; 6] = [
        [0, 100, 200],
        [0, 200, 100],
        [100, 0, 200],
        [100, 200, 0],
        [200, 0, 100],
        [200, 100, 0],
    ];
    let http = client(10_000);
    let mut outcomes = Vec::new();
    let mut reference = None;
    for delays in delay_orders {
        let mut urls = Urls::new();
        for ((p, body), delay) in replies.iter().zip(delays) {
            urls.insert(
                *p,
                serve(MockProvider::new(Reply::Json(body.clone()), delay)).await,
            );
        }
        outcomes.push(describe(&run_tier1(&entry, &plan, &urls, &http).await));
        if reference.is_none() {
            reference = Some(describe(
                &sequential_reference(&entry, &plan, &urls, &http).await,
            ));
        }
    }
    let reference = reference.unwrap();
    assert!(reference.contains("10.1000/crossref"), "{reference}");
    for outcome in &outcomes {
        assert_eq!(outcome, &reference, "completion order changed the merge");
    }
}

#[tokio::test]
async fn test_failing_providers_do_not_cancel_the_others() {
    let mut urls = Urls::new();
    let failing = [
        (
            Tier1Provider::Crossref,
            MockProvider::new(Reply::Status(500), 0),
        ),
        (Tier1Provider::Dblp, MockProvider::new(Reply::Drop, 0)),
        (
            Tier1Provider::OpenAlex,
            MockProvider::new(Reply::Json(serde_json::json!([])), 30_000),
        ),
    ];
    for (p, mock) in failing {
        urls.insert(p, serve(mock).await);
    }
    let good = MockProvider::new(
        Reply::Json(record("Michael T. Goodrich", "10.1000/arxiv")),
        150,
    );
    let good_hits = good.hits.clone();
    urls.insert(Tier1Provider::Arxiv, serve(good).await);

    let entry = article(false);
    let names = sources(&["crossref", "dblp", "openalex", "arxiv"]);
    let plan = Tier1Plan::new(&entry, &names, no_breakers);
    let started = Instant::now();
    let best = run_tier1(&entry, &plan, &urls, &client(600)).await;
    assert!(started.elapsed() < Duration::from_secs(5));
    let (cand, _) = best.expect("the healthy provider's candidate must survive");
    assert_eq!(cand.source, "Arxiv");
    assert_eq!(cand.doi.as_deref(), Some("10.1000/arxiv"));
    assert_eq!(good_hits.load(Ordering::SeqCst), 1);
}

async fn openlibrary_hits_after(crossref_reply: serde_json::Value) -> (usize, Option<String>) {
    let mut urls = Urls::new();
    urls.insert(
        Tier1Provider::Crossref,
        serve(MockProvider::new(Reply::Json(crossref_reply), 0)).await,
    );
    let library = MockProvider::new(Reply::Json(record("Michael T. Goodrich", "10.1000/ol")), 0);
    let hits = library.hits.clone();
    urls.insert(Tier1Provider::OpenLibrary, serve(library).await);
    let entry = article(false);
    let plan = Tier1Plan::new(&entry, &sources(&["crossref"]), no_breakers);
    let best = run_tier1(&entry, &plan, &urls, &client(10_000)).await;
    (hits.load(Ordering::SeqCst), best.map(|(c, _)| c.source))
}

#[tokio::test]
async fn test_openlibrary_fallback_only_when_nothing_matched() {
    let (hits, source) =
        openlibrary_hits_after(record("Michael T. Goodrich", "10.1000/crossref")).await;
    assert_eq!(hits, 0, "a Crossref match must not trigger Open Library");
    assert_eq!(source.as_deref(), Some("Crossref"));

    let (hits, source) = openlibrary_hits_after(serde_json::json!([])).await;
    assert_eq!(hits, 1, "no match: Open Library is asked exactly once");
    assert_eq!(source.as_deref(), Some("OpenLibrary"));
}

#[tokio::test]
async fn test_book_queries_openlibrary_concurrently() {
    let barrier = Arc::new(Barrier::new(2));
    let mut urls = Urls::new();
    for p in [Tier1Provider::Crossref, Tier1Provider::OpenLibrary] {
        let mock =
            MockProvider::new(Reply::Json(serde_json::json!([])), 0).with_rendezvous(&barrier);
        urls.insert(p, serve(mock).await);
    }
    let entry = article(true);
    let plan = Tier1Plan::new(&entry, &sources(&["crossref"]), no_breakers);
    let best = tokio::time::timeout(
        Duration::from_secs(10),
        run_tier1(&entry, &plan, &urls, &client(20_000)),
    )
    .await
    .expect("Open Library must run alongside Crossref for books");
    assert!(best.is_none());
}

#[tokio::test]
async fn test_gather_slots_follow_merge_order() {
    let mut entry = article(true);
    entry.fields.insert("zbl".into(), "0123.45678".into());
    let names = sources(&["crossref", "dblp", "openalex", "semanticscholar", "arxiv"]);
    let plan = Tier1Plan::new(&entry, &names, no_breakers);
    for p in MERGE_ORDER {
        assert!(plan.launches(p), "{p:?} must be launched");
    }
    let query = |p: Tier1Provider| async move {
        vec![Candidate {
            source: format!("{p:?}"),
            ..Default::default()
        }]
    };
    let slots = gather(&plan, &query).await;
    for (i, p) in MERGE_ORDER.into_iter().enumerate() {
        assert_eq!(p.index(), i, "enum order must equal MERGE_ORDER");
        assert_eq!(slots[i].len(), 1);
        assert_eq!(slots[i][0].source, format!("{p:?}"), "slot {i}");
    }
}

#[tokio::test]
async fn test_resolve_keeps_plausible_candidates_of_every_provider_in_merge_order() {
    // Alternatives (`*_alt`) need every plausible candidate, not only the
    // best one: each provider's record must reach `ranking.considered`.
    let entry = article(false);
    let names = sources(&["crossref", "dblp", "openalex"]);
    let plan = Tier1Plan::new(&entry, &names, no_breakers);
    let prepared = Matcher::prepare_entry(&entry);
    let query = |p: Tier1Provider| async move {
        let pages = match p {
            Tier1Provider::Crossref => "1--10",
            Tier1Provider::Dblp => "1--12",
            _ => "2--10",
        };
        vec![Candidate {
            source: format!("{p:?}"),
            title: Some(TITLE.to_string()),
            authors: vec!["Michael T. Goodrich".to_string()],
            year: Some("1995".to_string()),
            pages: Some(pages.to_string()),
            ..Default::default()
        }]
    };
    let mut ranking = Ranking::default();
    resolve(&plan, &prepared, 0.82, &mut ranking, query).await;

    let sources: Vec<&str> = ranking
        .considered
        .iter()
        .map(|(c, _)| c.source.as_str())
        .collect();
    assert_eq!(sources, ["Crossref", "Dblp", "OpenAlex"]);
    let (best, _) = ranking.best.expect("a best match");
    assert_eq!(best.source, "Crossref", "ties go to the earlier provider");
}
