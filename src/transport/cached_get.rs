use anyhow::Context;
use reqwest::Client;
use std::time::Duration;

use super::{
    DEFAULT_ACADEMIC_TIMEOUT, DEFAULT_USER_AGENT, RequestPolicy, Upstream, current_policy,
    global_registry, pacing, system_now_secs,
};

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
    // The key covers service and Accept header as well as the URL: two
    // requests that differ in anything that changes the response must
    // never share a stored body.
    let key = crate::http_cache::request_key(url, service, accept_header);

    if policy.should_read_cache()
        && let Some(cached) = cache.get(&key)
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
        let _ = cache.set(&key, service, 200, bytes);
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
    *backoff = (*backoff * 2).min(MAX_RETRY_AFTER);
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

#[cfg(test)]
#[path = "cached_get_tests.rs"]
mod tests;
