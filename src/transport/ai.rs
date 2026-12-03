use crate::models::BibEntry;
use crate::pdf_refs_parser::ParsedReference;
use crate::resolvers::Candidate;
use reqwest::Client;
use serde_json::{Value, json};

fn assert_google_endpoint(endpoint: &str) -> Option<()> {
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

fn build_secure_ai_client() -> Option<Client> {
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

async fn send_gemini_request_with_retry(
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

fn sanitize_free_text(s: &str) -> String {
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

pub struct GeminiResolver;

impl GeminiResolver {
    pub async fn resolve(client: &Client, entry: &BibEntry) -> Option<Candidate> {
        if is_gemini_circuit_open() {
            return None;
        }
        let api_key = crate::config::Config::gemini_api_key_resolved()?;
        let config = crate::config::Config::load();
        let endpoint = format!(
            "https://generativelanguage.googleapis.com/v1beta/models/{}:generateContent",
            config.gemini_model
        );
        Self::resolve_with_endpoint(client, entry, &endpoint, &api_key).await
    }

    pub async fn resolve_with_endpoint(
        client: &Client,
        entry: &BibEntry,
        endpoint: &str,
        api_key: &str,
    ) -> Option<Candidate> {
        assert_google_endpoint(endpoint)?;

        let title = entry.fields.get("title")?;
        let author = entry.fields.get("author").cloned().unwrap_or_default();
        let prompt = format!(
            "Find the canonical DOI and year for this paper:\nTitle: {}\nAuthor: {}\nReturn ONLY a JSON object: {{\"doi\": \"10.xxx/xxx\", \"year\": \"YYYY\"}}",
            title, author
        );

        let req_body = json!({
            "contents": [{ "parts": [{ "text": prompt }] }]
        });

        let secure_client = build_secure_ai_client();
        let active_client = secure_client.as_ref().unwrap_or(client);

        let body = post_gemini_request(active_client, endpoint, api_key, &req_body).await?;
        let text = body["candidates"][0]["content"]["parts"][0]["text"].as_str()?;
        Self::parse_candidate_json(text)
    }

    fn parse_candidate_json(text: &str) -> Option<Candidate> {
        let start = text.find('{')?;
        let end = text.rfind('}')?;
        if start > end {
            return None;
        }

        let json_str = &text[start..=end];
        let parsed = serde_json::from_str::<Value>(json_str).ok()?;

        let mut cand = Candidate {
            source: "gemini_ai".to_string(),
            ..Default::default()
        };

        if let Some(doi) = parsed.get("doi").and_then(|v| v.as_str())
            && crate::matcher::DOI_OK.is_match(doi.trim())
        {
            cand.doi = Some(doi.trim().to_string());
        }
        if let Some(year) = parsed.get("year").and_then(|v| v.as_str())
            && year.len() == 4
            && year.bytes().all(|b| b.is_ascii_digit())
        {
            cand.year = Some(year.to_string());
        }
        Some(cand)
    }

    pub async fn verify_paper(client: &Client, entry: &BibEntry) -> Option<Candidate> {
        if is_gemini_circuit_open() {
            return None;
        }
        let api_key = crate::config::Config::gemini_api_key_resolved()?;
        let config = crate::config::Config::load();
        let endpoint = format!(
            "https://generativelanguage.googleapis.com/v1beta/models/{}:generateContent",
            config.gemini_model
        );
        if let Some(cand) =
            Self::verify_paper_with_endpoint(client, entry, &endpoint, &api_key).await
        {
            return Some(cand);
        }

        for fallback_model in ["gemini-3.5-flash-lite", "gemini-3.1-flash-lite"] {
            if fallback_model != config.gemini_model {
                let fallback_ep = format!(
                    "https://generativelanguage.googleapis.com/v1beta/models/{fallback_model}:generateContent"
                );
                if let Some(cand) =
                    Self::verify_paper_with_endpoint(client, entry, &fallback_ep, &api_key).await
                {
                    return Some(cand);
                }
            }
        }
        None
    }

    pub async fn verify_paper_with_endpoint(
        client: &Client,
        entry: &BibEntry,
        endpoint: &str,
        api_key: &str,
    ) -> Option<Candidate> {
        assert_google_endpoint(endpoint)?;

        let title = entry.fields.get("title")?;
        let author = entry.fields.get("author").cloned().unwrap_or_default();
        let year = entry.fields.get("year").cloned().unwrap_or_default();
        let venue = entry
            .fields
            .get("journal")
            .or_else(|| entry.fields.get("booktitle"))
            .cloned()
            .unwrap_or_default();
        let volume = entry.fields.get("volume").cloned().unwrap_or_default();
        let pages = entry.fields.get("pages").cloned().unwrap_or_default();

        let prompt = format!(
            "Verify historical paper: Title: {title}, Author: {author}, Year: {year}, Venue: {venue}, Vol: {volume}, Pages: {pages}. Return ONLY JSON: {{\"verified\": true, \"title\": \"...\", \"author\": \"...\", \"journal\": \"...\", \"year\": \"...\", \"volume\": \"...\", \"pages\": \"...\", \"doi\": \"...\", \"url\": \"...\"}} or {{\"verified\": false}}"
        );

        let req_body = json!({
            "contents": [{ "parts": [{ "text": prompt }] }],
            "generationConfig": {
                "response_mime_type": "application/json"
            }
        });

        let secure_client = build_secure_ai_client();
        let active_client = secure_client.as_ref().unwrap_or(client);

        let body = post_gemini_request(active_client, endpoint, api_key, &req_body).await?;
        let text = body["candidates"][0]["content"]["parts"][0]["text"].as_str()?;
        Self::parse_verification_json(text)
    }

    pub fn parse_verification_json(text: &str) -> Option<Candidate> {
        let start = text.find('{')?;
        let end = text.rfind('}')?;
        if start > end {
            return None;
        }

        let json_str = &text[start..=end];
        let parsed = serde_json::from_str::<Value>(json_str).ok()?;

        if !parsed
            .get("verified")
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
        {
            return None;
        }

        let mut cand = Candidate {
            source: "gemini_ai".to_string(),
            ..Default::default()
        };

        Self::populate_verification_fields(&mut cand, &parsed);
        Some(cand)
    }

    fn populate_verification_fields(cand: &mut Candidate, parsed: &Value) {
        if let Some(t) = parsed.get("title").and_then(|v| v.as_str()) {
            cand.title = Some(t.trim().to_string());
        }
        if let Some(a) = parsed.get("author").and_then(|v| v.as_str()) {
            cand.authors = vec![a.trim().to_string()];
        }
        if let Some(j) = parsed.get("journal").and_then(|v| v.as_str()) {
            cand.journal = Some(j.trim().to_string());
        }
        if let Some(y) = parsed.get("year").and_then(|v| v.as_str()) {
            cand.year = Some(y.trim().to_string());
        }
        if let Some(vol) = parsed.get("volume").and_then(|v| v.as_str()) {
            cand.volume = Some(vol.trim().to_string());
        }
        if let Some(p) = parsed.get("pages").and_then(|v| v.as_str()) {
            cand.pages = Some(p.trim().to_string());
        }
        if let Some(doi) = parsed.get("doi").and_then(|v| v.as_str()) {
            let clean = crate::matcher::Matcher::clean_doi(doi);
            if crate::matcher::DOI_OK.is_match(&clean) {
                cand.doi = Some(clean);
            }
        }
        if let Some(u) = parsed.get("url").and_then(|v| v.as_str()) {
            let trimmed_u = u.trim();
            if trimmed_u.starts_with("http://") || trimmed_u.starts_with("https://") {
                cand.url = Some(trimmed_u.to_string());
            }
        }
    }

    pub async fn batch_verify_papers(
        client: &Client,
        entries: &[BibEntry],
    ) -> Vec<Option<Candidate>> {
        if entries.is_empty() {
            return Vec::new();
        }
        let mut all_results = Vec::with_capacity(entries.len());
        for chunk in entries.chunks(8) {
            let chunk_results = Self::batch_verify_chunk(client, chunk).await;
            all_results.extend(chunk_results);
        }
        all_results
    }

    pub async fn batch_verify_chunk(
        client: &Client,
        entries: &[BibEntry],
    ) -> Vec<Option<Candidate>> {
        if entries.is_empty() {
            return Vec::new();
        }
        if is_gemini_circuit_open() {
            return vec![None; entries.len()];
        }
        let Some(api_key) = crate::config::Config::gemini_api_key_resolved() else {
            return vec![None; entries.len()];
        };
        let config = crate::config::Config::load();
        let endpoint = format!(
            "https://generativelanguage.googleapis.com/v1beta/models/{}:generateContent",
            config.gemini_model
        );

        if let Some(res) =
            Self::batch_verify_chunk_with_endpoint(client, entries, &endpoint, &api_key).await
        {
            return res;
        }

        for fallback_model in ["gemini-3.5-flash-lite", "gemini-3.1-flash-lite"] {
            if fallback_model != config.gemini_model {
                let fallback_ep = format!(
                    "https://generativelanguage.googleapis.com/v1beta/models/{fallback_model}:generateContent"
                );
                if let Some(res) =
                    Self::batch_verify_chunk_with_endpoint(client, entries, &fallback_ep, &api_key)
                        .await
                {
                    return res;
                }
            }
        }

        vec![None; entries.len()]
    }

    pub async fn batch_verify_chunk_with_endpoint(
        client: &Client,
        entries: &[BibEntry],
        endpoint: &str,
        api_key: &str,
    ) -> Option<Vec<Option<Candidate>>> {
        assert_google_endpoint(endpoint)?;
        if entries.is_empty() {
            return Some(Vec::new());
        }

        let items_json: Vec<Value> = entries
            .iter()
            .enumerate()
            .map(|(idx, entry)| {
                json!({
                    "id": idx + 1,
                    "title": entry.fields.get("title").cloned().unwrap_or_default(),
                    "author": entry.fields.get("author").cloned().unwrap_or_default(),
                    "year": entry.fields.get("year").cloned().unwrap_or_default(),
                    "venue": entry.fields.get("journal").or_else(|| entry.fields.get("booktitle")).cloned().unwrap_or_default(),
                    "volume": entry.fields.get("volume").cloned().unwrap_or_default(),
                    "pages": entry.fields.get("pages").cloned().unwrap_or_default()
                })
            })
            .collect();

        let prompt = format!(
            "Verify each academic paper below against the scholarly literature record.\n\
             For each paper by 'id', return verified: true if it is an authentic published work with corrected canonical fields. If it is fabricated or unverified, return verified: false.\n\n\
             Return ONLY a JSON array with one object per paper in the exact schema:\n\
             [\n  {{\n    \"id\": 1,\n    \"verified\": true,\n    \"title\": \"Canonical Title\",\n    \"author\": \"Author List\",\n    \"journal\": \"Venue Name\",\n    \"year\": \"YYYY\",\n    \"volume\": \"Vol\",\n    \"pages\": \"Pages\",\n    \"doi\": \"10.xxx/xxx or null\",\n    \"url\": \"https://... or null\"\n  }}\n]\n\n\
             Papers to verify:\n{}",
            serde_json::to_string(&items_json).ok()?
        );

        let req_body = json!({
            "contents": [{ "parts": [{ "text": prompt }] }],
            "generationConfig": {
                "response_mime_type": "application/json"
            }
        });

        let secure_client = build_secure_ai_client();
        let active_client = secure_client.as_ref().unwrap_or(client);

        let body = post_gemini_request(active_client, endpoint, api_key, &req_body).await?;
        let text = body["candidates"][0]["content"]["parts"][0]["text"].as_str()?;
        Self::parse_batch_verification_json(text, entries.len())
    }

    pub fn parse_batch_verification_json(
        text: &str,
        expected_count: usize,
    ) -> Option<Vec<Option<Candidate>>> {
        let start = text.find('[')?;
        let end = text.rfind(']')?;
        if start > end {
            return None;
        }

        let json_str = &text[start..=end];
        let records: Vec<Value> = serde_json::from_str(json_str).ok()?;
        let mut results = Vec::with_capacity(expected_count);

        for idx in 0..expected_count {
            let id = (idx + 1) as u64;
            let record = records
                .iter()
                .find(|r| r.get("id").and_then(|v| v.as_u64()) == Some(id));

            if let Some(r) = record
                && r.get("verified").and_then(|v| v.as_bool()).unwrap_or(false)
            {
                let mut cand = Candidate {
                    source: "gemini_ai".to_string(),
                    ..Default::default()
                };
                Self::populate_verification_fields(&mut cand, r);
                results.push(Some(cand));
            } else {
                results.push(None);
            }
        }

        Some(results)
    }

    pub async fn extract_from_image(
        client: &Client,
        image_png_bytes: &[u8],
    ) -> Option<ExtractedMetadata> {
        let api_key = crate::config::Config::gemini_api_key_resolved()?;
        let config = crate::config::Config::load();
        let endpoint = format!(
            "https://generativelanguage.googleapis.com/v1beta/models/{}:generateContent",
            config.gemini_model
        );
        Self::extract_from_image_with_endpoint(client, image_png_bytes, &endpoint, &api_key).await
    }

    pub async fn extract_from_image_with_endpoint(
        client: &Client,
        image_png_bytes: &[u8],
        endpoint: &str,
        api_key: &str,
    ) -> Option<ExtractedMetadata> {
        assert_google_endpoint(endpoint)?;

        use base64::prelude::*;
        let b64_data = BASE64_STANDARD.encode(image_png_bytes);
        let prompt = "Extract bibliographic metadata for this academic paper. Return ONLY a JSON object: {\"title\": \"...\", \"authors\": [\"...\"], \"venue\": \"...\", \"year\": \"...\", \"doi\": \"...\", \"arxiv_id\": \"...\"}";

        let req_body = json!({
            "contents": [{
                "parts": [
                    { "text": prompt },
                    {
                        "inline_data": {
                            "mime_type": "image/png",
                            "data": b64_data
                        }
                    }
                ]
            }]
        });

        let secure_client = build_secure_ai_client();
        let active_client = secure_client.as_ref().unwrap_or(client);

        let body = post_gemini_request(active_client, endpoint, api_key, &req_body).await?;
        let text = body["candidates"][0]["content"]["parts"][0]["text"].as_str()?;
        Self::parse_extracted_metadata_json(text)
    }

    pub fn parse_extracted_metadata_json(text: &str) -> Option<ExtractedMetadata> {
        let start = text.find('{')?;
        let end = text.rfind('}')?;
        if start > end {
            return None;
        }

        let json_str = &text[start..=end];
        let parsed = serde_json::from_str::<Value>(json_str).ok()?;

        let title = parsed
            .get("title")
            .and_then(|v| v.as_str())
            .map(sanitize_free_text)
            .filter(|s| !s.is_empty());
        let venue = parsed
            .get("venue")
            .and_then(|v| v.as_str())
            .map(sanitize_free_text)
            .filter(|s| !s.is_empty());
        let year = parsed.get("year").and_then(|v| {
            let raw = v
                .as_str()
                .map(|s| s.to_string())
                .or_else(|| v.as_i64().map(|n| n.to_string()))?;
            let trimmed = raw.trim();
            if trimmed.len() == 4 && trimmed.bytes().all(|b| b.is_ascii_digit()) {
                Some(trimmed.to_string())
            } else {
                None
            }
        });
        let doi = parsed
            .get("doi")
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| crate::matcher::DOI_OK.is_match(s));
        let arxiv_id = parsed
            .get("arxiv_id")
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| {
                !s.is_empty()
                    && s.chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '/')
            });

        let mut authors = Vec::new();
        if let Some(arr) = parsed.get("authors").and_then(|v| v.as_array()) {
            for a in arr {
                if let Some(s) = a.as_str() {
                    let clean = sanitize_free_text(s);
                    if !clean.is_empty() {
                        authors.push(clean);
                    }
                }
            }
        }

        Some(ExtractedMetadata {
            title,
            authors,
            venue,
            year,
            doi,
            arxiv_id,
        })
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ExtractedMetadata {
    pub title: Option<String>,
    pub authors: Vec<String>,
    pub venue: Option<String>,
    pub year: Option<String>,
    pub doi: Option<String>,
    pub arxiv_id: Option<String>,
}

pub struct GeminiRefsParser;

impl GeminiRefsParser {
    pub async fn batch_parse(items: &[String]) -> Option<Vec<ParsedReference>> {
        let api_key = crate::config::Config::gemini_api_key_resolved()?;
        let config = crate::config::Config::load();
        let endpoint = format!(
            "https://generativelanguage.googleapis.com/v1beta/models/{}:generateContent",
            config.gemini_model
        );
        let client = build_secure_ai_client()?;
        Self::batch_parse_with_endpoint(&client, items, &endpoint, &api_key).await
    }

    pub async fn batch_parse_with_endpoint(
        client: &Client,
        items: &[String],
        endpoint: &str,
        api_key: &str,
    ) -> Option<Vec<ParsedReference>> {
        assert_google_endpoint(endpoint)?;
        if items.is_empty() {
            return Some(Vec::new());
        }

        let citations_json: Vec<Value> = items
            .iter()
            .enumerate()
            .map(|(idx, raw)| {
                json!({
                    "id": idx + 1,
                    "raw": raw
                })
            })
            .collect();

        let prompt = format!(
            "Parse each citation string below, repair any OCR errors (e.g. 'Syrup.' -> 'Symp.', 'Imaoing' -> 'Imaging'), and return ONLY a JSON array with one object per citation in the exact order.\n\nJSON Schema:\n[\n  {{\n    \"id\": 1,\n    \"authors\": \"Author names in 'First Last and First Last' or 'Last, First and Last, First' format\",\n    \"title\": \"Title of article or paper\",\n    \"venue\": \"Journal, conference, or book title\",\n    \"volume\": \"Volume or null\",\n    \"year\": \"YYYY or null\",\n    \"pages\": \"Page range or null\",\n    \"doi\": \"10.xxx/xxx or null\",\n    \"arxiv_id\": \"xxxx.xxxxx or null\"\n  }}\n]\n\nCitations to parse:\n{}",
            serde_json::to_string(&citations_json).ok()?
        );

        let req_body = json!({
            "contents": [{ "parts": [{ "text": prompt }] }]
        });

        let body = post_gemini_request(client, endpoint, api_key, &req_body).await?;
        let text = body["candidates"][0]["content"]["parts"][0]["text"].as_str()?;
        Self::parse_batch_response(text, items)
    }

    fn parse_batch_response(text: &str, raw_items: &[String]) -> Option<Vec<ParsedReference>> {
        let start = text.find('[')?;
        let end = text.rfind(']')?;
        if start > end {
            return None;
        }

        let json_str = &text[start..=end];
        let records: Vec<Value> = serde_json::from_str(json_str).ok()?;
        let mut results = Vec::with_capacity(raw_items.len());

        for (idx, raw) in raw_items.iter().enumerate() {
            let id = idx + 1;
            let record = records
                .iter()
                .find(|r| r.get("id").and_then(|v| v.as_u64()) == Some(id as u64));

            if let Some(r) = record {
                results.push(Self::parsed_ref_from_json(r, raw));
            } else {
                results.push(crate::pdf_refs_parser::parse_reference(raw));
            }
        }

        Some(results)
    }

    fn parsed_ref_from_json(r: &Value, raw: &str) -> ParsedReference {
        let (label, _) = crate::pdf_refs_parser::strip_leading_label(raw);
        let title = r
            .get("title")
            .and_then(|v| v.as_str())
            .map(sanitize_free_text)
            .filter(|s| !s.is_empty());
        let authors = r
            .get("authors")
            .and_then(extract_json_authors)
            .filter(|s| !s.is_empty());
        let venue = r
            .get("venue")
            .and_then(|v| v.as_str())
            .map(sanitize_free_text)
            .filter(|s| !s.is_empty());
        let volume = r
            .get("volume")
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let year = r.get("year").and_then(extract_json_year);
        let pages = r
            .get("pages")
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let doi = r
            .get("doi")
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| crate::matcher::DOI_OK.is_match(s));
        let arxiv_id = r
            .get("arxiv_id")
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let is_informal = crate::pdf_refs_parser::INFORMAL_RE.is_match(raw);

        ParsedReference {
            raw: raw.to_string(),
            key: None,
            label,
            authors,
            year,
            title,
            venue,
            volume,
            pages,
            doi,
            arxiv_id,
            is_informal,
        }
    }
}

fn extract_json_authors(v: &Value) -> Option<String> {
    if let Some(s) = v.as_str() {
        Some(sanitize_free_text(s))
    } else if let Some(arr) = v.as_array() {
        let list: Vec<String> = arr
            .iter()
            .filter_map(|x| x.as_str())
            .map(sanitize_free_text)
            .filter(|s| !s.is_empty())
            .collect();
        if list.is_empty() {
            None
        } else {
            Some(list.join(" and "))
        }
    } else {
        None
    }
}

fn extract_json_year(v: &Value) -> Option<String> {
    let s = v
        .as_str()
        .map(|s| s.to_string())
        .or_else(|| v.as_i64().map(|n| n.to_string()))?;
    let trimmed = s.trim();
    if trimmed.len() == 4 && trimmed.bytes().all(|b| b.is_ascii_digit()) {
        Some(trimmed.to_string())
    } else {
        None
    }
}

pub struct GeminiRefsExtractor;

impl GeminiRefsExtractor {
    pub async fn validate_and_segment(tail_text: &str) -> Option<Vec<String>> {
        let api_key = crate::config::Config::gemini_api_key_resolved()?;
        let config = crate::config::Config::load();
        let endpoint = format!(
            "https://generativelanguage.googleapis.com/v1beta/models/{}:generateContent",
            config.gemini_model
        );
        let client = build_secure_ai_client()?;
        Self::validate_and_segment_with_endpoint(&client, tail_text, &endpoint, &api_key).await
    }

    pub async fn validate_and_segment_with_endpoint(
        client: &Client,
        tail_text: &str,
        endpoint: &str,
        api_key: &str,
    ) -> Option<Vec<String>> {
        assert_google_endpoint(endpoint)?;
        if tail_text.trim().is_empty() {
            return Some(Vec::new());
        }

        let prompt = format!(
            "Determine whether the following academic paper tail text contains a bibliography, references section, or list of citations.\n\
            If the text does NOT contain a references or bibliography section (e.g. if it contains mathematical equations, derivations, proofs like Shannon 1948, or appendix text without literature citations), set \"has_references\" to false and \"references\" to [].\n\
            If the text DOES contain a references or bibliography section, set \"has_references\" to true and extract each distinct reference citation as a separate string in the \"references\" array, repairing OCR and line breaks.\n\n\
            Return ONLY a JSON object:\n\
            {{\n  \"has_references\": boolean,\n  \"references\": [\"citation string 1\", \"citation string 2\"]\n}}\n\n\
            Text:\n{}",
            tail_text
        );

        let req_body = json!({
            "contents": [{ "parts": [{ "text": prompt }] }]
        });

        let body = post_gemini_request(client, endpoint, api_key, &req_body).await?;
        let text = body["candidates"][0]["content"]["parts"][0]["text"].as_str()?;
        Self::parse_validation_response(text)
    }

    pub fn parse_validation_response(text: &str) -> Option<Vec<String>> {
        let start = text.find('{')?;
        let end = text.rfind('}')?;
        if start > end {
            return None;
        }

        let json_str = &text[start..=end];
        let val: Value = serde_json::from_str(json_str).ok()?;

        let has_references = val.get("has_references").and_then(|v| v.as_bool());
        if has_references == Some(false) {
            return Some(Vec::new());
        }

        let refs_arr = val.get("references").and_then(|v| v.as_array())?;
        if has_references == Some(true) || !refs_arr.is_empty() {
            let mut results = Vec::with_capacity(refs_arr.len());
            for r in refs_arr {
                if let Some(s) = r.as_str() {
                    let tr = s.trim();
                    if !tr.is_empty() {
                        results.push(tr.to_string());
                    }
                }
            }
            Some(results)
        } else {
            Some(Vec::new())
        }
    }
}

#[cfg(test)]
#[path = "ai_tests.rs"]
mod tests;
