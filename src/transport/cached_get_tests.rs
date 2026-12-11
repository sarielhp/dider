use super::*;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// An explicit online, cache-writing policy, so a test that flips the
/// global offline flag (run concurrently) cannot turn these requests
/// into cache misses, and a config with the cache disabled cannot
/// silently turn off the writes under test.
fn online() -> RequestPolicy {
    RequestPolicy::default()
        .with_offline(false)
        .with_no_cache(false)
        .with_refresh_cache(false)
}

#[tokio::test]
async fn test_cached_get_hit_bypasses_network() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let cache = crate::http_cache::HttpCache::in_memory().unwrap();
    let url = "https://api.crossref.org/works/10.1000/cached";
    cache
        .set(
            &crate::http_cache::request_key(url, "crossref", None),
            "crossref",
            200,
            b"cached data",
        )
        .unwrap();

    let client = Client::builder()
        .timeout(Duration::from_millis(1))
        .build()
        .unwrap();

    let res = cached_get_full(
        &client,
        url,
        "crossref",
        None,
        None,
        &cache,
        Some(RequestPolicy::default().with_no_cache(false)),
    )
    .await
    .expect("fetch success");
    assert_eq!(res, Some(b"cached data".to_vec()));
}

#[tokio::test]
async fn test_cached_get_offline_policy_returns_cached_or_none() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let cache = crate::http_cache::HttpCache::in_memory().unwrap();
    let url_hit = "https://dblp/hit";
    let url_miss = "https://dblp/miss";
    cache
        .set(
            &crate::http_cache::request_key(url_hit, "dblp", None),
            "dblp",
            200,
            b"dblp data",
        )
        .unwrap();

    let client = Client::new();
    let offline_policy = RequestPolicy::offline();

    let hit = cached_get_full(
        &client,
        url_hit,
        "dblp",
        None,
        None,
        &cache,
        Some(offline_policy),
    )
    .await
    .unwrap();
    assert_eq!(hit, Some(b"dblp data".to_vec()));

    let miss = cached_get_full(
        &client,
        url_miss,
        "dblp",
        None,
        None,
        &cache,
        Some(offline_policy),
    )
    .await
    .unwrap();
    assert_eq!(miss, None);
}

#[tokio::test]
async fn test_cached_get_fails_when_circuit_breaker_open() {
    // Trips the process-global Dblp breaker: serialize with other
    // global-policy/breaker tests.
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let cache = crate::http_cache::HttpCache::in_memory().unwrap();
    let client = Client::new();
    global_registry().reset(Upstream::Dblp);
    for _ in 0..Upstream::Dblp.failure_threshold() {
        global_registry().record_failure(Upstream::Dblp);
    }
    assert!(global_registry().is_open(Upstream::Dblp));

    let res = cached_get_full(
        &client,
        "https://dblp.org/test",
        "dblp",
        None,
        None,
        &cache,
        Some(online()),
    )
    .await;
    // Restore the shared breaker before asserting, so a failure here
    // cannot leave it tripped for other tests.
    global_registry().reset(Upstream::Dblp);

    assert!(res.is_err());
    let err_msg = res.unwrap_err().to_string();
    assert!(err_msg.contains("circuit breaker is open"));
}

#[tokio::test]
async fn test_cached_get_propagates_http_server_error() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;

    let cache = crate::http_cache::HttpCache::in_memory().unwrap();
    let client = Client::new();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    tokio::spawn(async move {
        if let Ok((mut socket, _)) = listener.accept().await {
            let mut buf = [0u8; 1024];
            let _ = socket.read(&mut buf).await;
            let resp = "HTTP/1.1 500 Internal Server Error\r\nContent-Length: 0\r\n\r\n";
            let _ = socket.write_all(resp.as_bytes()).await;
        }
    });

    let url = format!("http://{addr}/api");
    let res = cached_get_full(
        &client,
        &url,
        "custom_service",
        None,
        None,
        &cache,
        Some(online()),
    )
    .await;
    assert!(res.is_err());
    let err_msg = res.unwrap_err().to_string();
    assert!(err_msg.contains("500"));
}

#[tokio::test]
async fn test_cached_get_404_returns_ok_none() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;

    let cache = crate::http_cache::HttpCache::in_memory().unwrap();
    let client = Client::new();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    tokio::spawn(async move {
        if let Ok((mut socket, _)) = listener.accept().await {
            let mut buf = [0u8; 1024];
            let _ = socket.read(&mut buf).await;
            let resp = "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n";
            let _ = socket.write_all(resp.as_bytes()).await;
        }
    });

    let url = format!("http://{addr}/not_found");
    let res = cached_get_full(
        &client,
        &url,
        "custom_service",
        None,
        None,
        &cache,
        Some(online()),
    )
    .await;
    assert_eq!(res.unwrap(), None);
}

#[tokio::test]
async fn test_cached_get_retries_on_503_and_succeeds() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;

    let cache = crate::http_cache::HttpCache::in_memory().unwrap();
    let client = Client::new();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    tokio::spawn(async move {
        for i in 0..2 {
            if let Ok((mut socket, _)) = listener.accept().await {
                let mut buf = [0u8; 1024];
                let _ = socket.read(&mut buf).await;
                if i == 0 {
                    let resp = "HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\n\r\n";
                    let _ = socket.write_all(resp.as_bytes()).await;
                } else {
                    let body = "recovered";
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = socket.write_all(resp.as_bytes()).await;
                }
            }
        }
    });

    let url = format!("http://{addr}/flaky");
    let res = cached_get_full(
        &client,
        &url,
        "custom_service",
        None,
        None,
        &cache,
        Some(online()),
    )
    .await;
    assert_eq!(res.unwrap(), Some(b"recovered".to_vec()));
}

#[tokio::test]
async fn test_openalex_429_immediately_trips_circuit_breaker() {
    // Trips the process-global OpenAlex breaker: serialize with other
    // global-policy/breaker tests.
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;

    let cache = crate::http_cache::HttpCache::in_memory().unwrap();
    let client = Client::new();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    tokio::spawn(async move {
        if let Ok((mut socket, _)) = listener.accept().await {
            let mut buf = [0u8; 1024];
            let _ = socket.read(&mut buf).await;
            let resp = "HTTP/1.1 429 Too Many Requests\r\nContent-Length: 0\r\n\r\n";
            let _ = socket.write_all(resp.as_bytes()).await;
        }
    });

    global_registry().reset(Upstream::OpenAlex);
    assert!(!global_registry().is_open(Upstream::OpenAlex));

    let url = format!("http://{addr}/works");
    let res = cached_get_full(
        &client,
        &url,
        "openalex",
        None,
        None,
        &cache,
        Some(online()),
    )
    .await;
    // Verify circuit breaker is now immediately open
    let tripped = global_registry().is_open(Upstream::OpenAlex);

    // Subsequent request should fail immediately without hitting network
    let res2 = cached_get_full(
        &client,
        "http://127.0.0.1:1/works",
        "openalex",
        None,
        None,
        &cache,
        Some(online()),
    )
    .await;
    // Restore the shared breaker before asserting, so a failure here
    // cannot leave it tripped for other tests.
    global_registry().reset(Upstream::OpenAlex);

    assert!(res.is_err());
    let err_msg = res.unwrap_err().to_string();
    assert!(err_msg.contains("circuit breaker tripped") || err_msg.contains("quota exhausted"));
    assert!(tripped);
    assert!(res2.is_err());
    assert!(
        res2.unwrap_err()
            .to_string()
            .contains("circuit breaker is open")
    );
}

#[tokio::test]
async fn test_cached_get_honours_retry_after_on_429() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;

    let cache = crate::http_cache::HttpCache::in_memory().unwrap();
    let client = Client::new();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    tokio::spawn(async move {
        for i in 0..2 {
            if let Ok((mut socket, _)) = listener.accept().await {
                let mut buf = [0u8; 1024];
                let _ = socket.read(&mut buf).await;
                let resp = if i == 0 {
                    "HTTP/1.1 429 Too Many Requests\r\nRetry-After: 1\r\nContent-Length: 0\r\n\r\n"
                        .to_string()
                } else {
                    "HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok".to_string()
                };
                let _ = socket.write_all(resp.as_bytes()).await;
            }
        }
    });

    let started = std::time::Instant::now();
    let url = format!("http://{addr}/limited");
    let res = cached_get_full(
        &client,
        &url,
        "custom_service",
        None,
        None,
        &cache,
        Some(online()),
    )
    .await;
    assert_eq!(res.unwrap(), Some(b"ok".to_vec()));
    assert!(started.elapsed() >= Duration::from_secs(1));
}

#[tokio::test]
async fn test_crossref_pool_requests_never_overlap() {
    // Shares the global Crossref/Doi pacing pool and circuit breakers
    // with other tests: serialize, and start from closed breakers (a
    // breaker tripped by an earlier unreachable-client test would
    // otherwise fail the first request before it reaches the pool).
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    global_registry().reset(Upstream::Crossref);
    global_registry().reset(Upstream::Doi);

    let cache = crate::http_cache::HttpCache::in_memory().unwrap();
    let client = Client::new();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let in_flight = Arc::new(AtomicUsize::new(0));
    let peak = Arc::new(AtomicUsize::new(0));

    let (in_flight_srv, peak_srv) = (in_flight.clone(), peak.clone());
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let (in_flight, peak) = (in_flight_srv.clone(), peak_srv.clone());
            tokio::spawn(async move {
                let mut buf = [0u8; 1024];
                let _ = socket.read(&mut buf).await;
                let now = in_flight.fetch_add(1, Ordering::SeqCst) + 1;
                peak.fetch_max(now, Ordering::SeqCst);
                tokio::time::sleep(Duration::from_millis(50)).await;
                in_flight.fetch_sub(1, Ordering::SeqCst);
                let resp = "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: 2\r\n\r\nok";
                let _ = socket.write_all(resp.as_bytes()).await;
            });
        }
    });

    let tasks: Vec<_> = ["doi", "crossref", "doi"]
        .iter()
        .enumerate()
        .map(|(i, service)| {
            let (client, cache) = (client.clone(), cache.clone());
            let url = format!("http://{addr}/w{i}");
            tokio::spawn(async move {
                cached_get_full(&client, &url, service, None, None, &cache, Some(online())).await
            })
        })
        .collect();
    for task in tasks {
        assert_eq!(task.await.unwrap().unwrap(), Some(b"ok".to_vec()));
    }
    assert_eq!(peak.load(Ordering::SeqCst), 1);
}

/// Serves each queued response on its own connection, counting accepted
/// connections so tests can prove whether the network was touched.
async fn spawn_counting_server(responses: Vec<String>) -> (String, Arc<AtomicUsize>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let count = Arc::new(AtomicUsize::new(0));
    let counter = count.clone();
    tokio::spawn(async move {
        for response in responses {
            let Ok((mut socket, _)) = listener.accept().await else {
                break;
            };
            counter.fetch_add(1, Ordering::SeqCst);
            let mut buf = [0u8; 4096];
            let _ = socket.read(&mut buf).await;
            let _ = socket.write_all(response.as_bytes()).await;
        }
    });
    (format!("http://{addr}"), count)
}

fn ok_response(body: &str) -> String {
    format!(
        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

fn status_response(status: &str, extra_headers: &str) -> String {
    format!("HTTP/1.1 {status}\r\n{extra_headers}Content-Length: 0\r\nConnection: close\r\n\r\n")
}

#[tokio::test]
async fn test_cached_get_never_reads_across_accept_headers() {
    // Regression: the key used to be the bare URL, so a body negotiated
    // as JSON could be served to a BibTeX-negotiating caller (doi.org).
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let cache = crate::http_cache::HttpCache::in_memory().unwrap();
    let url = "https://doi.org/10.1000/negotiated";
    cache
        .set(
            &crate::http_cache::request_key(url, "doi", Some("application/json")),
            "doi",
            200,
            b"json-body",
        )
        .unwrap();
    let client = Client::new();
    let policy = RequestPolicy::offline();

    let miss = cached_get_full(
        &client,
        url,
        "doi",
        Some("application/x-bibtex"),
        None,
        &cache,
        Some(policy),
    )
    .await
    .unwrap();
    assert_eq!(miss, None, "a different Accept must not see the JSON body");

    let miss_none = cached_get_full(&client, url, "doi", None, None, &cache, Some(policy))
        .await
        .unwrap();
    assert_eq!(miss_none, None, "no Accept is yet another request");

    let hit = cached_get_full(
        &client,
        url,
        "doi",
        Some("application/json"),
        None,
        &cache,
        Some(policy),
    )
    .await
    .unwrap();
    assert_eq!(hit, Some(b"json-body".to_vec()));
}

#[tokio::test]
async fn test_cached_get_never_reads_across_services() {
    // Regression: the same URL fetched for two providers shared one
    // entry; the stored service label was never checked on read.
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let cache = crate::http_cache::HttpCache::in_memory().unwrap();
    let url = "https://api.example.org/shared-work";
    cache
        .set(
            &crate::http_cache::request_key(url, "dblp", None),
            "dblp",
            200,
            b"dblp-body",
        )
        .unwrap();
    let client = Client::new();
    let miss = cached_get_full(
        &client,
        url,
        "crossref",
        None,
        None,
        &cache,
        Some(RequestPolicy::offline()),
    )
    .await
    .unwrap();
    assert_eq!(miss, None, "another provider must not reuse the body");
    let hit = cached_get_full(
        &client,
        url,
        "dblp",
        None,
        None,
        &cache,
        Some(RequestPolicy::offline()),
    )
    .await
    .unwrap();
    assert_eq!(hit, Some(b"dblp-body".to_vec()));
}

#[tokio::test]
async fn test_no_cache_bypasses_reads_and_writes() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let cache = crate::http_cache::HttpCache::in_memory().unwrap();
    let (base, count) = spawn_counting_server(vec![ok_response("fresh")]).await;
    let url = format!("{base}/works/1");
    let key = crate::http_cache::request_key(&url, "crossref", None);
    cache.set(&key, "crossref", 200, b"stale").unwrap();

    let policy = RequestPolicy::default()
        .with_offline(false)
        .with_no_cache(true);
    let res = cached_get_full(
        &Client::new(),
        &url,
        "crossref",
        None,
        None,
        &cache,
        Some(policy),
    )
    .await
    .unwrap();
    assert_eq!(
        res,
        Some(b"fresh".to_vec()),
        "--no-cache ignores the stale entry"
    );
    assert_eq!(count.load(Ordering::SeqCst), 1, "the network was consulted");
    assert_eq!(
        cache.get(&key).unwrap().body,
        b"stale",
        "--no-cache must not write over the entry either"
    );
}

#[tokio::test]
async fn test_refresh_cache_bypasses_read_and_rewrites() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let cache = crate::http_cache::HttpCache::in_memory().unwrap();
    let (base, count) = spawn_counting_server(vec![ok_response("fresh")]).await;
    let url = format!("{base}/works/1");
    let key = crate::http_cache::request_key(&url, "crossref", None);
    cache.set(&key, "crossref", 200, b"stale").unwrap();

    let policy = RequestPolicy::default()
        .with_offline(false)
        .with_no_cache(false)
        .with_refresh_cache(true);
    let res = cached_get_full(
        &Client::new(),
        &url,
        "crossref",
        None,
        None,
        &cache,
        Some(policy),
    )
    .await
    .unwrap();
    assert_eq!(
        res,
        Some(b"fresh".to_vec()),
        "--refresh-cache ignores the stale entry"
    );
    assert_eq!(cache.get(&key).unwrap().body, b"fresh", "and rewrites it");

    // The refreshed entry now serves offline reads with no network use.
    let offline = cached_get_full(
        &Client::new(),
        &url,
        "crossref",
        None,
        None,
        &cache,
        Some(RequestPolicy::offline()),
    )
    .await
    .unwrap();
    assert_eq!(offline, Some(b"fresh".to_vec()));
    assert_eq!(count.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn test_404_answer_is_not_cached() {
    // No negative caching: a 404 stays a live question for the next run,
    // so callers can tell "not found" from "never asked offline".
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let cache = crate::http_cache::HttpCache::in_memory().unwrap();
    let not_found = || status_response("404 Not Found", "");
    let (base, count) = spawn_counting_server(vec![not_found(), not_found()]).await;
    let url = format!("{base}/missing");
    let key = crate::http_cache::request_key(&url, "crossref", None);
    for _ in 0..2 {
        let res = cached_get_full(
            &Client::new(),
            &url,
            "crossref",
            None,
            None,
            &cache,
            Some(online()),
        )
        .await
        .unwrap();
        assert_eq!(res, None);
    }
    assert_eq!(
        count.load(Ordering::SeqCst),
        2,
        "every 404 call reaches the upstream"
    );
    assert!(cache.get(&key).is_none());
}

#[tokio::test]
async fn test_500_answer_is_not_cached() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let cache = crate::http_cache::HttpCache::in_memory().unwrap();
    let broken = || status_response("500 Internal Server Error", "");
    let (base, count) = spawn_counting_server(vec![broken(), broken()]).await;
    let url = format!("{base}/broken");
    let key = crate::http_cache::request_key(&url, "custom_service", None);
    for _ in 0..2 {
        let res = cached_get_full(
            &Client::new(),
            &url,
            "custom_service",
            None,
            None,
            &cache,
            Some(online()),
        )
        .await;
        assert!(res.is_err(), "a 500 is an error, never a cached answer");
        assert!(res.unwrap_err().to_string().contains("500"));
    }
    assert_eq!(count.load(Ordering::SeqCst), 2);
    assert!(cache.get(&key).is_none());
}

#[tokio::test]
async fn test_429_answer_is_not_cached() {
    // Retry-After beyond the honoured cap fails fast: still an error,
    // and still not a cacheable answer.
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let cache = crate::http_cache::HttpCache::in_memory().unwrap();
    let limited = || status_response("429 Too Many Requests", "Retry-After: 3600\r\n");
    let (base, count) = spawn_counting_server(vec![limited(), limited()]).await;
    let url = format!("{base}/limited");
    let key = crate::http_cache::request_key(&url, "custom_service", None);
    for _ in 0..2 {
        let res = cached_get_full(
            &Client::new(),
            &url,
            "custom_service",
            None,
            None,
            &cache,
            Some(online()),
        )
        .await;
        assert!(res.is_err());
        assert!(res.unwrap_err().to_string().contains("429"));
    }
    assert_eq!(count.load(Ordering::SeqCst), 2);
    assert!(cache.get(&key).is_none());
}

#[tokio::test]
async fn test_timeout_answer_is_not_cached() {
    // A stalling upstream: attempts time out and are retried, the call
    // fails, and nothing is stored as though it were an answer.
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let cache = crate::http_cache::HttpCache::in_memory().unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let count = Arc::new(AtomicUsize::new(0));
    let counter = count.clone();
    tokio::spawn(async move {
        for _ in 0..8 {
            let Ok((mut socket, _)) = listener.accept().await else {
                break;
            };
            counter.fetch_add(1, Ordering::SeqCst);
            let mut buf = [0u8; 1024];
            let _ = socket.read(&mut buf).await;
            tokio::time::sleep(Duration::from_millis(400)).await;
        }
    });
    let url = format!("http://{addr}/stalling");
    let key = crate::http_cache::request_key(&url, "custom_service", None);
    let res = cached_get_full(
        &Client::new(),
        &url,
        "custom_service",
        None,
        Some(Duration::from_millis(100)),
        &cache,
        Some(online()),
    )
    .await;
    assert!(res.is_err(), "a stalling upstream must fail, not cache");
    assert!(count.load(Ordering::SeqCst) >= 1, "the upstream was tried");
    assert!(cache.get(&key).is_none(), "timeouts are never cached");
}

#[tokio::test]
async fn test_recovered_503_response_is_cached() {
    // The retry that finally succeeds stores its real body; the 503
    // that preceded it leaves nothing behind.
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let cache = crate::http_cache::HttpCache::in_memory().unwrap();
    let (base, _count) = spawn_counting_server(vec![
        status_response("503 Service Unavailable", "Retry-After: 0\r\n"),
        ok_response("recovered"),
    ])
    .await;
    let url = format!("{base}/flaky");
    let key = crate::http_cache::request_key(&url, "custom_service", None);
    let res = cached_get_full(
        &Client::new(),
        &url,
        "custom_service",
        None,
        None,
        &cache,
        Some(online()),
    )
    .await
    .unwrap();
    assert_eq!(res, Some(b"recovered".to_vec()));
    assert_eq!(cache.get(&key).unwrap().body, b"recovered");
}
