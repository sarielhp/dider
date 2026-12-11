use reqwest::Client;
use serde_json::Value;

pub(crate) fn assert_google_endpoint(endpoint: &str) -> Option<()> {
    let u = reqwest::Url::parse(endpoint).ok()?;
    if u.scheme() == "https" && u.host_str() == Some("generativelanguage.googleapis.com") {
        return Some(());
    }
    #[cfg(test)]
    if (u.scheme() == "http" || u.scheme() == "https")
        && (u.host_str() == Some("127.0.0.1") || u.host_str() == Some("localhost"))
    {
        return Some(());
    }
    None
}

pub(crate) fn build_secure_ai_client() -> Option<Client> {
    Client::builder()
        .user_agent(crate::transport::DEFAULT_USER_AGENT)
        .redirect(reqwest::redirect::Policy::none())
        .timeout(std::time::Duration::from_secs(35))
        .connect_timeout(crate::transport::DEFAULT_CONNECT_TIMEOUT)
        .build()
        .ok()
}

pub fn is_gemini_circuit_open() -> bool {
    crate::transport::global_registry().is_open(crate::transport::Upstream::Gemini)
}

pub fn record_gemini_success() {
    crate::transport::global_registry().record_success(crate::transport::Upstream::Gemini);
}

pub fn record_gemini_failure() {
    crate::transport::global_registry().record_failure(crate::transport::Upstream::Gemini);
}

#[cfg(test)]
pub fn reset_gemini_circuit_breaker() {
    crate::transport::global_registry().reset(crate::transport::Upstream::Gemini);
}

#[cfg(not(test))]
static GEMINI_GATE: std::sync::LazyLock<tokio::sync::Mutex<()>> =
    std::sync::LazyLock::new(|| tokio::sync::Mutex::new(()));

pub fn hash_gemini_request(endpoint: &str, req_body: &Value) -> String {
    let body_bytes = serde_json::to_vec(req_body).unwrap_or_default();
    let digest = crate::fs_utils::sha256_digest(&body_bytes);
    format!("gemini:{endpoint}:{digest}")
}

pub(crate) async fn send_gemini_request_with_retry(
    client: &Client,
    endpoint: &str,
    api_key: &str,
    req_body: &Value,
) -> Option<reqwest::Response> {
    let mut attempts = 0;
    let max_attempts = 3;
    let mut backoff = std::time::Duration::from_millis(300);

    loop {
        attempts += 1;
        #[cfg(not(test))]
        let req = client
            .post(endpoint)
            .header("x-goog-api-key", api_key)
            .timeout(std::time::Duration::from_secs(35))
            .json(req_body);
        #[cfg(test)]
        let req = client
            .post(endpoint)
            .header("x-goog-api-key", api_key)
            .json(req_body);

        let res = match req.send().await {
            Ok(r) => r,
            Err(e) => {
                use std::error::Error;
                record_gemini_failure();
                eprintln!(
                    "Warning: Gemini API network request failed: {e}; inner: {:?}",
                    e.source()
                );
                return None;
            }
        };

        let status = res.status();
        if (status == reqwest::StatusCode::TOO_MANY_REQUESTS
            || status == reqwest::StatusCode::SERVICE_UNAVAILABLE)
            && attempts < max_attempts
        {
            #[cfg(not(test))]
            let delay = std::time::Duration::from_secs(attempts as u64 * 2);
            #[cfg(test)]
            let delay = backoff + std::time::Duration::from_millis(50);
            tokio::time::sleep(delay).await;
            backoff *= 2;
            continue;
        }

        return Some(res);
    }
}

pub(crate) async fn post_gemini_request(
    client: &Client,
    endpoint: &str,
    api_key: &str,
    req_body: &Value,
) -> Option<Value> {
    let cache_key = hash_gemini_request(endpoint, req_body);
    let policy = crate::transport::current_policy();

    if policy.should_read_cache()
        && let Some(cached) = crate::http_cache::global_cache().get(&cache_key)
        && let Ok(val) = serde_json::from_slice(&cached.body)
    {
        return Some(val);
    }

    if is_gemini_circuit_open() {
        eprintln!(
            "Warning: Gemini API circuit breaker is open (cooldown active), skipping request."
        );
        return None;
    }

    if !policy.can_request_ai() {
        return None;
    }

    #[cfg(not(test))]
    let _gate = GEMINI_GATE.lock().await;
    #[cfg(not(test))]
    if is_gemini_circuit_open() {
        return None;
    }

    let res = send_gemini_request_with_retry(client, endpoint, api_key, req_body).await?;

    #[cfg(not(test))]
    tokio::time::sleep(std::time::Duration::from_millis(600)).await;

    if !res.status().is_success() {
        let status = res.status();
        let body = if let Ok(bytes) = crate::fetcher::read_body_limited(res, 64 * 1024).await {
            String::from_utf8_lossy(&bytes).to_string()
        } else {
            String::new()
        };
        let summary = serde_json::from_str::<Value>(&body)
            .ok()
            .and_then(|v| {
                v.pointer("/error/message")
                    .and_then(|m| m.as_str())
                    .map(str::to_string)
            })
            .unwrap_or_else(|| {
                body.lines()
                    .find(|l| !l.trim().is_empty() && l.trim() != "{")
                    .unwrap_or(&body)
                    .trim()
                    .to_string()
            });

        if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
            record_gemini_failure();
            eprintln!(
                "Warning: Gemini API rate limit reached (HTTP 429) for {endpoint}: {summary}"
            );
        } else {
            if status.is_server_error() {
                record_gemini_failure();
            }
            eprintln!("Warning: Gemini API request failed with HTTP {status}: {summary}");
        }
        return None;
    }

    record_gemini_success();
    let bytes = crate::fetcher::read_body_limited(res, crate::fetcher::MAX_FETCH_RESPONSE_BYTES)
        .await
        .ok()?;

    if policy.should_write_cache() {
        let _ = crate::http_cache::global_cache().set(&cache_key, "gemini", 200, &bytes);
    }

    serde_json::from_slice(&bytes).ok()
}

pub(crate) fn sanitize_free_text(s: &str) -> String {
    let trimmed = s.trim();
    let mut depth = 0i32;
    for c in trimmed.chars() {
        match c {
            '{' => depth += 1,
            '}' => depth -= 1,
            _ => {}
        }
        if depth < 0 {
            return String::new();
        }
    }
    if depth != 0
        || trimmed.contains('\\')
        || trimmed.contains('%')
        || trimmed.contains('#')
        || trimmed.contains('$')
    {
        return String::new();
    }
    trimmed.to_string()
}
