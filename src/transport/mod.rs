pub mod ai;
pub mod fetcher;
pub mod http_cache;
mod pacing;

use anyhow::Context;
use reqwest::Client;
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const DEFAULT_ACADEMIC_TIMEOUT: Duration = Duration::from_secs(12);
pub const DEFAULT_CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
pub const DEFAULT_USER_AGENT: &str = concat!(
    "dider/",
    env!("CARGO_PKG_VERSION"),
    " (academic-tools; mailto:sariel@illinois.edu)"
);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Upstream {
    Dblp,
    Crossref,
    Arxiv,
    Gemini,
    OpenAlex,
    SemanticScholar,
    ZbMath,
    Doi,
}

impl Upstream {
    pub fn failure_threshold(&self) -> usize {
        match self {
            Upstream::OpenAlex => 1,
            Upstream::Gemini => 2,
            Upstream::SemanticScholar => 2,
            Upstream::ZbMath => 2,
            _ => 3,
        }
    }

    pub fn cooldown(&self) -> Duration {
        match self {
            Upstream::OpenAlex => Duration::from_secs(600),
            Upstream::SemanticScholar => Duration::from_secs(60),
            Upstream::ZbMath => Duration::from_secs(60),
            _ => Duration::from_secs(30),
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Upstream::Dblp => "dblp",
            Upstream::Crossref => "crossref",
            Upstream::Arxiv => "arxiv",
            Upstream::Gemini => "gemini",
            Upstream::OpenAlex => "openalex",
            Upstream::SemanticScholar => "semanticscholar",
            Upstream::ZbMath => "zbmath",
            Upstream::Doi => "doi",
        }
    }

    pub fn from_service(service: &str) -> Option<Self> {
        match service.to_ascii_lowercase().as_str() {
            "dblp" => Some(Upstream::Dblp),
            "crossref" => Some(Upstream::Crossref),
            "arxiv" => Some(Upstream::Arxiv),
            "gemini" => Some(Upstream::Gemini),
            "openalex" => Some(Upstream::OpenAlex),
            "semanticscholar" | "semantic_scholar" | "s2" => Some(Upstream::SemanticScholar),
            "zbmath" | "zbl" => Some(Upstream::ZbMath),
            "doi" | "doi.org" => Some(Upstream::Doi),
            _ => None,
        }
    }

    pub fn should_trip_immediately_on_429(&self) -> bool {
        matches!(self, Upstream::OpenAlex | Upstream::ZbMath)
    }
}

impl std::fmt::Display for Upstream {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.as_str())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CircuitState {
    Closed,
    Open,
    HalfOpen,
}

#[derive(Debug, Clone)]
pub struct CircuitBreaker {
    pub upstream: Upstream,
    pub state: CircuitState,
    pub consecutive_failures: usize,
    pub cooldown_until: u64,
    pub failure_threshold: usize,
    pub cooldown: Duration,
}

impl CircuitBreaker {
    pub fn new(upstream: Upstream) -> Self {
        Self {
            upstream,
            state: CircuitState::Closed,
            consecutive_failures: 0,
            cooldown_until: 0,
            failure_threshold: upstream.failure_threshold(),
            cooldown: upstream.cooldown(),
        }
    }

    pub fn is_open(&mut self, now_secs: u64) -> bool {
        match self.state {
            CircuitState::Closed => false,
            CircuitState::Open => {
                if now_secs >= self.cooldown_until {
                    self.state = CircuitState::HalfOpen;
                    false
                } else {
                    true
                }
            }
            CircuitState::HalfOpen => false,
        }
    }

    pub fn state(&mut self, now_secs: u64) -> CircuitState {
        let _ = self.is_open(now_secs);
        self.state
    }

    pub fn record_success(&mut self) {
        self.consecutive_failures = 0;
        self.cooldown_until = 0;
        self.state = CircuitState::Closed;
    }

    pub fn record_failure(&mut self, now_secs: u64) {
        self.consecutive_failures = self.consecutive_failures.saturating_add(1);
        if self.state == CircuitState::HalfOpen
            || self.consecutive_failures >= self.failure_threshold
        {
            self.state = CircuitState::Open;
            self.cooldown_until = now_secs.saturating_add(self.cooldown.as_secs());
        }
    }

    pub fn trip(&mut self, now_secs: u64) {
        self.state = CircuitState::Open;
        self.consecutive_failures = self.failure_threshold;
        self.cooldown_until = now_secs.saturating_add(self.cooldown.as_secs());
    }

    pub fn reset(&mut self) {
        self.record_success();
    }
}

#[derive(Debug, Default)]
pub struct CircuitBreakerRegistry {
    breakers: Mutex<HashMap<Upstream, CircuitBreaker>>,
}

impl CircuitBreakerRegistry {
    pub fn new() -> Self {
        let mut map = HashMap::new();
        for upstream in [
            Upstream::Dblp,
            Upstream::Crossref,
            Upstream::Arxiv,
            Upstream::Gemini,
            Upstream::OpenAlex,
            Upstream::SemanticScholar,
            Upstream::ZbMath,
            Upstream::Doi,
        ] {
            map.insert(upstream, CircuitBreaker::new(upstream));
        }
        Self {
            breakers: Mutex::new(map),
        }
    }

    pub fn trip(&self, upstream: Upstream) {
        self.trip_at(upstream, system_now_secs());
    }

    pub fn trip_at(&self, upstream: Upstream, now_secs: u64) {
        let mut map = self.breakers.lock().unwrap_or_else(|e| e.into_inner());
        map.entry(upstream)
            .or_insert_with(|| CircuitBreaker::new(upstream))
            .trip(now_secs);
    }

    pub fn is_open(&self, upstream: Upstream) -> bool {
        self.is_open_at(upstream, system_now_secs())
    }

    pub fn is_open_at(&self, upstream: Upstream, now_secs: u64) -> bool {
        let mut map = self.breakers.lock().unwrap_or_else(|e| e.into_inner());
        map.entry(upstream)
            .or_insert_with(|| CircuitBreaker::new(upstream))
            .is_open(now_secs)
    }

    pub fn state(&self, upstream: Upstream) -> CircuitState {
        self.state_at(upstream, system_now_secs())
    }

    pub fn state_at(&self, upstream: Upstream, now_secs: u64) -> CircuitState {
        let mut map = self.breakers.lock().unwrap_or_else(|e| e.into_inner());
        map.entry(upstream)
            .or_insert_with(|| CircuitBreaker::new(upstream))
            .state(now_secs)
    }

    pub fn record_success(&self, upstream: Upstream) {
        let mut map = self.breakers.lock().unwrap_or_else(|e| e.into_inner());
        map.entry(upstream)
            .or_insert_with(|| CircuitBreaker::new(upstream))
            .record_success();
    }

    pub fn record_failure(&self, upstream: Upstream) {
        self.record_failure_at(upstream, system_now_secs());
    }

    pub fn record_failure_at(&self, upstream: Upstream, now_secs: u64) {
        let mut map = self.breakers.lock().unwrap_or_else(|e| e.into_inner());
        map.entry(upstream)
            .or_insert_with(|| CircuitBreaker::new(upstream))
            .record_failure(now_secs);
    }

    pub fn reset(&self, upstream: Upstream) {
        let mut map = self.breakers.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(breaker) = map.get_mut(&upstream) {
            breaker.reset();
        }
    }

    pub fn reset_all(&self) {
        let mut map = self.breakers.lock().unwrap_or_else(|e| e.into_inner());
        for breaker in map.values_mut() {
            breaker.reset();
        }
    }

    pub fn set_cooldown(&self, upstream: Upstream, cooldown: Duration) {
        let mut map = self.breakers.lock().unwrap_or_else(|e| e.into_inner());
        map.entry(upstream)
            .or_insert_with(|| CircuitBreaker::new(upstream))
            .cooldown = cooldown;
    }

    pub fn set_threshold(&self, upstream: Upstream, threshold: usize) {
        let mut map = self.breakers.lock().unwrap_or_else(|e| e.into_inner());
        map.entry(upstream)
            .or_insert_with(|| CircuitBreaker::new(upstream))
            .failure_threshold = threshold;
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RequestPolicy {
    pub offline: bool,
    pub allow_ai: bool,
    pub allow_web_search: bool,
    pub cache_only: bool,
    pub no_cache: bool,
    pub refresh_cache: bool,
}

impl Default for RequestPolicy {
    fn default() -> Self {
        let nocfg = crate::config::is_nocfg();
        let enable_cache = crate::config::Config::load().enable_cache;
        Self {
            offline: false,
            allow_ai: !nocfg,
            allow_web_search: true,
            cache_only: false,
            no_cache: !enable_cache,
            refresh_cache: false,
        }
    }
}

impl RequestPolicy {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn offline() -> Self {
        Self {
            offline: true,
            allow_ai: false,
            allow_web_search: false,
            cache_only: false,
            no_cache: false,
            refresh_cache: false,
        }
    }

    pub fn cache_only() -> Self {
        Self {
            offline: true,
            allow_ai: false,
            allow_web_search: false,
            cache_only: true,
            no_cache: false,
            refresh_cache: false,
        }
    }

    pub fn with_offline(mut self, offline: bool) -> Self {
        self.offline = offline;
        self
    }

    pub fn with_allow_ai(mut self, allow_ai: bool) -> Self {
        self.allow_ai = allow_ai;
        self
    }

    pub fn with_allow_web_search(mut self, allow_web_search: bool) -> Self {
        self.allow_web_search = allow_web_search;
        self
    }

    pub fn with_cache_only(mut self, cache_only: bool) -> Self {
        self.cache_only = cache_only;
        self
    }

    pub fn with_no_cache(mut self, no_cache: bool) -> Self {
        self.no_cache = no_cache;
        self
    }

    pub fn with_refresh_cache(mut self, refresh_cache: bool) -> Self {
        self.refresh_cache = refresh_cache;
        self
    }

    pub fn should_read_cache(&self) -> bool {
        !self.no_cache && !self.refresh_cache
    }

    pub fn should_write_cache(&self) -> bool {
        !self.no_cache
    }

    pub fn can_request_online(&self) -> bool {
        !self.offline && !self.cache_only
    }

    pub fn can_request_ai(&self) -> bool {
        self.can_request_online() && self.allow_ai
    }

    pub fn can_request_web(&self) -> bool {
        self.can_request_online() && self.allow_web_search
    }
}

#[derive(Clone)]
pub struct Transport {
    client: Client,
    registry: Arc<CircuitBreakerRegistry>,
    policy: RequestPolicy,
}

impl Default for Transport {
    fn default() -> Self {
        Self::new(RequestPolicy::default())
    }
}

impl Transport {
    pub fn global() -> &'static Self {
        global()
    }

    pub fn new(policy: RequestPolicy) -> Self {
        Self {
            client: Self::build_client(DEFAULT_ACADEMIC_TIMEOUT),
            registry: Arc::new(CircuitBreakerRegistry::new()),
            policy,
        }
    }

    pub fn with_registry(policy: RequestPolicy, registry: Arc<CircuitBreakerRegistry>) -> Self {
        Self {
            client: Self::build_client(DEFAULT_ACADEMIC_TIMEOUT),
            registry,
            policy,
        }
    }

    pub fn build_client(timeout: Duration) -> Client {
        Client::builder()
            .timeout(timeout)
            .connect_timeout(DEFAULT_CONNECT_TIMEOUT)
            .pool_idle_timeout(Duration::from_secs(30))
            .tcp_keepalive(Duration::from_secs(15))
            .user_agent(DEFAULT_USER_AGENT)
            .redirect(reqwest::redirect::Policy::custom(|attempt| {
                if attempt.previous().len() >= 10 {
                    attempt.error("too many redirects")
                } else if crate::resolvers::downloader::validate_url_scheme_and_ip(attempt.url())
                    .is_ok()
                {
                    attempt.follow()
                } else {
                    attempt.stop()
                }
            }))
            .build()
            .unwrap_or_else(|_| Client::new())
    }

    pub fn client(&self) -> &Client {
        &self.client
    }

    pub fn registry(&self) -> &CircuitBreakerRegistry {
        &self.registry
    }

    pub fn registry_arc(&self) -> Arc<CircuitBreakerRegistry> {
        Arc::clone(&self.registry)
    }

    pub fn policy(&self) -> &RequestPolicy {
        &self.policy
    }

    pub fn with_policy(&self, policy: RequestPolicy) -> Self {
        Self {
            client: self.client.clone(),
            registry: Arc::clone(&self.registry),
            policy,
        }
    }

    pub fn is_upstream_open(&self, upstream: Upstream) -> bool {
        self.registry.is_open(upstream)
    }

    pub fn record_success(&self, upstream: Upstream) {
        self.registry.record_success(upstream);
    }

    pub fn record_failure(&self, upstream: Upstream) {
        self.registry.record_failure(upstream);
    }
}

static GLOBAL_TRANSPORT: LazyLock<Transport> = LazyLock::new(|| Transport {
    client: Transport::build_client(DEFAULT_ACADEMIC_TIMEOUT),
    registry: Arc::new(CircuitBreakerRegistry::new()),
    policy: RequestPolicy::default(),
});

pub fn global() -> &'static Transport {
    &GLOBAL_TRANSPORT
}

pub fn global_registry() -> &'static CircuitBreakerRegistry {
    GLOBAL_TRANSPORT.registry()
}

pub fn shared_client() -> &'static Client {
    GLOBAL_TRANSPORT.client()
}

static GLOBAL_POLICY: LazyLock<std::sync::RwLock<RequestPolicy>> =
    LazyLock::new(|| std::sync::RwLock::new(RequestPolicy::default()));

pub fn current_policy() -> RequestPolicy {
    *GLOBAL_POLICY.read().unwrap_or_else(|e| e.into_inner())
}

pub fn set_global_policy(policy: RequestPolicy) {
    let mut lock = GLOBAL_POLICY.write().unwrap_or_else(|e| e.into_inner());
    *lock = policy;
}

pub fn set_global_no_cache(no_cache: bool) {
    let mut lock = GLOBAL_POLICY.write().unwrap_or_else(|e| e.into_inner());
    lock.no_cache = no_cache;
}

pub fn set_global_refresh_cache(refresh: bool) {
    let mut lock = GLOBAL_POLICY.write().unwrap_or_else(|e| e.into_inner());
    lock.refresh_cache = refresh;
}

pub fn set_global_offline(offline: bool) {
    let mut lock = GLOBAL_POLICY.write().unwrap_or_else(|e| e.into_inner());
    lock.offline = offline;
}

/// Test-only RAII guard for the global request policy: snapshots the
/// current policy, applies one change, and restores the snapshot on
/// drop (including on panic). Hold `TEST_ENV_MUTEX` alongside it.
#[cfg(test)]
pub struct TestGlobalPolicyGuard {
    previous: RequestPolicy,
}

#[cfg(test)]
impl TestGlobalPolicyGuard {
    pub fn set_no_cache(no_cache: bool) -> Self {
        let previous = current_policy();
        set_global_no_cache(no_cache);
        Self { previous }
    }

    pub fn set_offline(offline: bool) -> Self {
        let previous = current_policy();
        set_global_offline(offline);
        Self { previous }
    }
}

#[cfg(test)]
impl Drop for TestGlobalPolicyGuard {
    fn drop(&mut self) {
        set_global_policy(self.previous);
    }
}

pub async fn cached_get(
    client: &Client,
    url: &str,
    service: &str,
) -> anyhow::Result<Option<Vec<u8>>> {
    cached_get_with_cache(client, url, service, crate::http_cache::global_cache()).await
}

pub async fn cached_get_json(
    client: &Client,
    url: &str,
    service: &str,
) -> anyhow::Result<Option<serde_json::Value>> {
    let bytes = cached_get(client, url, service).await?;
    match bytes {
        Some(b) => {
            let val: serde_json::Value = serde_json::from_slice(&b)?;
            Ok(Some(val))
        }
        None => Ok(None),
    }
}

pub async fn cached_get_with_cache(
    client: &Client,
    url: &str,
    service: &str,
    cache: &crate::http_cache::HttpCache,
) -> anyhow::Result<Option<Vec<u8>>> {
    cached_get_full(client, url, service, None, None, cache, None).await
}

pub async fn cached_get_full(
    client: &Client,
    url: &str,
    service: &str,
    accept_header: Option<&str>,
    timeout: Option<Duration>,
    cache: &crate::http_cache::HttpCache,
    explicit_policy: Option<RequestPolicy>,
) -> anyhow::Result<Option<Vec<u8>>> {
    let policy = explicit_policy.unwrap_or_else(current_policy);

    if policy.should_read_cache()
        && let Some(cached) = cache.get(url)
    {
        return Ok(Some(cached.body));
    }

    if !policy.can_request_online() {
        return Ok(None);
    }

    if let Some(upstream) = Upstream::from_service(service)
        && global_registry().is_open(upstream)
    {
        anyhow::bail!("circuit breaker is open for upstream '{upstream}'");
    }

    let bytes_opt = execute_cached_get_online(client, url, service, accept_header, timeout).await?;
    if let Some(ref bytes) = bytes_opt
        && policy.should_write_cache()
    {
        let _ = cache.set(url, service, 200, bytes);
    }
    Ok(bytes_opt)
}

fn validate_response_payload(service: &str, url: &str, bytes: &[u8]) -> anyhow::Result<()> {
    let first_non_ws = bytes.iter().find(|&&b| !b.is_ascii_whitespace()).copied();
    if service == "dblp" && first_non_ws != Some(b'{') {
        if let Some(upstream) = Upstream::from_service(service) {
            global_registry().record_failure(upstream);
        }
        anyhow::bail!("upstream 'dblp' returned non-JSON response for {url}");
    }
    if let Some(upstream) = Upstream::from_service(service) {
        global_registry().record_success(upstream);
    }
    Ok(())
}

const MAX_ATTEMPTS: u32 = 4;
const INITIAL_BACKOFF: Duration = Duration::from_millis(250);
/// Floor for the wait after an HTTP 429 that carries no usable `Retry-After`.
const RATE_LIMIT_BACKOFF: Duration = Duration::from_secs(1);
/// Longest server-requested `Retry-After` honoured before giving up.
const MAX_RETRY_AFTER: Duration = Duration::from_secs(30);

/// Outcome of one HTTP attempt: a final result, or a retry no sooner than `min_delay`.
enum Attempt {
    Done(anyhow::Result<Option<Vec<u8>>>),
    Retry { min_delay: Duration },
}

async fn wait_before_retry(backoff: &mut Duration, min_delay: Duration) {
    let jitter_ms = (system_now_secs() % 100) + 50;
    let wait = (*backoff).max(min_delay) + Duration::from_millis(jitter_ms);
    tokio::time::sleep(wait).await;
    *backoff = wait * 2;
}

/// Parses a delta-seconds `Retry-After`; HTTP-date forms fall back to backoff.
fn retry_after(res: &reqwest::Response) -> Option<Duration> {
    let secs = res
        .headers()
        .get(reqwest::header::RETRY_AFTER)?
        .to_str()
        .ok()?
        .trim()
        .parse::<u64>()
        .ok()?;
    Some(Duration::from_secs(secs))
}

fn record_upstream_failure(service: &str) {
    if let Some(upstream) = Upstream::from_service(service) {
        global_registry().record_failure(upstream);
    }
}

async fn execute_cached_get_online(
    client: &Client,
    url: &str,
    service: &str,
    accept_header: Option<&str>,
    timeout: Option<Duration>,
) -> anyhow::Result<Option<Vec<u8>>> {
    // Held across retries: a rate-limit backoff also holds back the pool's other callers.
    let slot = pacing::acquire(Upstream::from_service(service)).await;
    let mut backoff = INITIAL_BACKOFF;

    for attempt in 1..=MAX_ATTEMPTS {
        if let Some(slot) = &slot {
            slot.pace().await;
        }
        let mut req = client
            .get(url)
            .header("User-Agent", DEFAULT_USER_AGENT)
            .timeout(timeout.unwrap_or(DEFAULT_ACADEMIC_TIMEOUT));
        if let Some(accept) = accept_header {
            req = req.header("Accept", accept);
        }
        let last = attempt == MAX_ATTEMPTS;
        match attempt_get(req, url, service, last).await {
            Attempt::Done(result) => return result,
            Attempt::Retry { min_delay } => wait_before_retry(&mut backoff, min_delay).await,
        }
    }
    anyhow::bail!(
        "transport request failed for service '{service}' after {MAX_ATTEMPTS} attempts at {url}"
    )
}

async fn attempt_get(
    req: reqwest::RequestBuilder,
    url: &str,
    service: &str,
    last: bool,
) -> Attempt {
    let res = match req.send().await {
        Ok(r) => r,
        Err(e) => {
            let is_transient = e.is_connect() || e.is_timeout() || e.is_request();
            if !last && is_transient {
                return Attempt::Retry {
                    min_delay: Duration::ZERO,
                };
            }
            record_upstream_failure(service);
            return Attempt::Done(Err(e).with_context(|| {
                format!("transport request failed for service '{service}' at {url}")
            }));
        }
    };

    let status = res.status();
    if status.is_success() {
        return read_success_body(res, url, service, last).await;
    }
    if status == reqwest::StatusCode::NOT_FOUND {
        return Attempt::Done(Ok(None));
    }
    if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
        return handle_rate_limited(&res, url, service, last);
    }

    let is_retryable = status == reqwest::StatusCode::SERVICE_UNAVAILABLE
        || status == reqwest::StatusCode::GATEWAY_TIMEOUT;
    if is_retryable && !last {
        return Attempt::Retry {
            min_delay: retry_after(&res).unwrap_or_default().min(MAX_RETRY_AFTER),
        };
    }
    if status.is_server_error() {
        record_upstream_failure(service);
    }
    Attempt::Done(Err(anyhow::anyhow!(
        "upstream '{service}' responded with HTTP {status} for {url}"
    )))
}

async fn read_success_body(
    res: reqwest::Response,
    url: &str,
    service: &str,
    last: bool,
) -> Attempt {
    let bytes = match crate::fetcher::read_body_limited(
        res,
        crate::fetcher::MAX_FETCH_RESPONSE_BYTES,
    )
    .await
    {
        Ok(b) => b,
        Err(e) => return Attempt::Done(Err(e)),
    };
    if service == "arxiv" && bytes.starts_with(b"Rate exceeded") {
        if !last {
            return Attempt::Retry {
                min_delay: RATE_LIMIT_BACKOFF,
            };
        }
        record_upstream_failure(service);
        return Attempt::Done(Err(anyhow::anyhow!(
            "upstream 'arxiv' rate limit exceeded for {url}"
        )));
    }
    Attempt::Done(validate_response_payload(service, url, &bytes).map(|()| Some(bytes)))
}

fn handle_rate_limited(res: &reqwest::Response, url: &str, service: &str, last: bool) -> Attempt {
    if let Some(upstream) = Upstream::from_service(service)
        && upstream.should_trip_immediately_on_429()
    {
        global_registry().trip(upstream);
        return Attempt::Done(Err(anyhow::anyhow!(
            "upstream '{service}' quota exhausted (HTTP 429); circuit breaker tripped for {}s at {url}",
            upstream.cooldown().as_secs()
        )));
    }
    let requested = retry_after(res);
    let within_cap = requested.is_none_or(|d| d <= MAX_RETRY_AFTER);
    if !last && within_cap {
        return Attempt::Retry {
            min_delay: requested.unwrap_or(RATE_LIMIT_BACKOFF),
        };
    }
    record_upstream_failure(service);
    let hint = requested.map_or(String::new(), |d| {
        format!(" (Retry-After {}s)", d.as_secs())
    });
    Attempt::Done(Err(anyhow::anyhow!(
        "upstream '{service}' rate limited (HTTP 429){hint} for {url}"
    )))
}

pub(crate) fn system_now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
#[path = "transport_tests.rs"]
mod tests;
