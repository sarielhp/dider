use super::{
    assert_google_endpoint, build_secure_ai_client, is_gemini_circuit_open, post_gemini_request,
    sanitize_free_text,
};
use crate::models::BibEntry;
use crate::resolvers::Candidate;
use reqwest::Client;
use serde_json::{Value, json};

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

    pub(crate) fn parse_candidate_json(text: &str) -> Option<Candidate> {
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
        use base64::prelude::*;
        assert_google_endpoint(endpoint)?;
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
