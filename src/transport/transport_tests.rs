use super::*;

/// An explicit online policy, so a test that flips the global offline
/// flag (run concurrently) cannot turn these requests into cache misses.
fn online() -> RequestPolicy {
    RequestPolicy::default().with_offline(false)
}

#[test]
fn test_request_policy_defaults_and_helpers() {
    // `default()` reads the nocfg flag and the loaded config.
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let def = RequestPolicy::default();
    assert!(!def.offline);
    assert!(def.allow_ai);
    assert!(def.allow_web_search);
    assert!(!def.cache_only);
    assert!(def.can_request_online());
    assert!(def.can_request_ai());
    assert!(def.can_request_web());

    let off = RequestPolicy::offline();
    assert!(off.offline);
    assert!(!off.can_request_online());
    assert!(!off.can_request_ai());
    assert!(!off.can_request_web());

    let no_ai = def.with_allow_ai(false);
    assert!(no_ai.can_request_online());
    assert!(!no_ai.can_request_ai());
    assert!(no_ai.can_request_web());

    let cache = RequestPolicy::cache_only();
    assert!(cache.cache_only);
    assert!(!cache.can_request_online());
}

#[test]
fn test_circuit_breaker_threshold_and_cooldown() {
    let mut cb = CircuitBreaker::new(Upstream::Dblp);
    assert_eq!(cb.state, CircuitState::Closed);
    assert_eq!(cb.failure_threshold, 3);

    let t0 = 1000u64;
    assert!(!cb.is_open(t0));

    // 1st failure
    cb.record_failure(t0);
    assert_eq!(cb.state, CircuitState::Closed);
    assert!(!cb.is_open(t0));

    // 2nd failure
    cb.record_failure(t0);
    assert_eq!(cb.state, CircuitState::Closed);
    assert!(!cb.is_open(t0));

    // 3rd failure trips circuit
    cb.record_failure(t0);
    assert_eq!(cb.state, CircuitState::Open);
    assert!(cb.is_open(t0));
    assert!(cb.is_open(t0 + 29));

    // After 30s cooldown elapses, transitions to HalfOpen
    assert!(!cb.is_open(t0 + 30));
    assert_eq!(cb.state, CircuitState::HalfOpen);

    // HalfOpen trial probe failure re-trips circuit
    cb.record_failure(t0 + 30);
    assert_eq!(cb.state, CircuitState::Open);
    assert!(cb.is_open(t0 + 30));

    // HalfOpen trial probe success closes circuit
    assert!(!cb.is_open(t0 + 60));
    assert_eq!(cb.state, CircuitState::HalfOpen);
    cb.record_success();
    assert_eq!(cb.state, CircuitState::Closed);
    assert!(!cb.is_open(t0 + 60));
}

#[test]
fn test_gemini_upstream_trips_after_2_failures() {
    let registry = CircuitBreakerRegistry::new();
    let t0 = 2000u64;

    assert!(!registry.is_open_at(Upstream::Gemini, t0));

    // 1 failure: still closed
    registry.record_failure_at(Upstream::Gemini, t0);
    assert!(!registry.is_open_at(Upstream::Gemini, t0));

    // 2 failures: trips to Open
    registry.record_failure_at(Upstream::Gemini, t0);
    assert!(registry.is_open_at(Upstream::Gemini, t0));
    assert_eq!(registry.state_at(Upstream::Gemini, t0), CircuitState::Open);

    // Reset restores closed
    registry.reset(Upstream::Gemini);
    assert!(!registry.is_open_at(Upstream::Gemini, t0));
    assert_eq!(
        registry.state_at(Upstream::Gemini, t0),
        CircuitState::Closed
    );
}

#[test]
fn test_request_policy_cache_methods() {
    let policy = RequestPolicy::new().with_no_cache(false);
    assert!(policy.should_read_cache());
    assert!(policy.should_write_cache());

    let no_cache = policy.with_no_cache(true);
    assert!(!no_cache.should_read_cache());
    assert!(!no_cache.should_write_cache());

    let refresh = policy.with_refresh_cache(true);
    assert!(!refresh.should_read_cache());
    assert!(refresh.should_write_cache());
}

#[test]
fn test_request_policy_default_follows_config() {
    // Both reads must observe the same config snapshot.
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let policy = RequestPolicy::default();
    let config = crate::config::Config::load();
    assert_eq!(policy.no_cache, !config.enable_cache);
}

#[test]
fn test_upstream_from_service() {
    assert_eq!(Upstream::from_service("crossref"), Some(Upstream::Crossref));
    assert_eq!(Upstream::from_service("CROSSREF"), Some(Upstream::Crossref));
    assert_eq!(Upstream::from_service("dblp"), Some(Upstream::Dblp));
    assert_eq!(Upstream::from_service("arxiv"), Some(Upstream::Arxiv));
    assert_eq!(Upstream::from_service("gemini"), Some(Upstream::Gemini));
    assert_eq!(Upstream::from_service("openalex"), Some(Upstream::OpenAlex));
    assert_eq!(Upstream::from_service("OPENALEX"), Some(Upstream::OpenAlex));
    assert_eq!(
        Upstream::from_service("semanticscholar"),
        Some(Upstream::SemanticScholar)
    );
    assert_eq!(
        Upstream::from_service("semantic_scholar"),
        Some(Upstream::SemanticScholar)
    );
    assert_eq!(
        Upstream::from_service("s2"),
        Some(Upstream::SemanticScholar)
    );
    assert_eq!(Upstream::from_service("doi"), Some(Upstream::Doi));
    assert_eq!(Upstream::Doi.as_str(), "doi");
    assert_eq!(Upstream::from_service("unknown"), None);
}

#[tokio::test]
async fn test_cached_get_hit_bypasses_network() {
    let cache = crate::http_cache::HttpCache::in_memory().unwrap();
    let url = "https://api.crossref.org/works/10.1000/cached";
    cache.set(url, "crossref", 200, b"cached data").unwrap();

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
    let cache = crate::http_cache::HttpCache::in_memory().unwrap();
    let url_hit = "https://dblp/hit";
    let url_miss = "https://dblp/miss";
    cache.set(url_hit, "dblp", 200, b"dblp data").unwrap();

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
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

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
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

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
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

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

#[test]
fn test_semanticscholar_upstream_threshold_and_cooldown() {
    assert_eq!(Upstream::SemanticScholar.as_str(), "semanticscholar");
    assert_eq!(Upstream::SemanticScholar.failure_threshold(), 2);
    assert_eq!(
        Upstream::SemanticScholar.cooldown(),
        Duration::from_secs(60)
    );
    assert!(!Upstream::SemanticScholar.should_trip_immediately_on_429());
    assert!(Upstream::OpenAlex.should_trip_immediately_on_429());
}

#[test]
fn test_circuit_breaker_registry_trip() {
    let registry = CircuitBreakerRegistry::new();
    let t0 = 5000u64;
    assert!(!registry.is_open_at(Upstream::OpenAlex, t0));

    registry.trip_at(Upstream::OpenAlex, t0);
    assert!(registry.is_open_at(Upstream::OpenAlex, t0));
    assert_eq!(
        registry.state_at(Upstream::OpenAlex, t0),
        CircuitState::Open
    );

    // After 600s cooldown expires, moves to HalfOpen
    assert!(!registry.is_open_at(Upstream::OpenAlex, t0 + 600));
    assert_eq!(
        registry.state_at(Upstream::OpenAlex, t0 + 600),
        CircuitState::HalfOpen
    );
}

#[tokio::test]
async fn test_openalex_429_immediately_trips_circuit_breaker() {
    // Trips the process-global OpenAlex breaker: serialize with other
    // global-policy/breaker tests.
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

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
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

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
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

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
