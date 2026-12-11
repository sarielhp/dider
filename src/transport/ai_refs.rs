use super::{
    assert_google_endpoint, build_secure_ai_client, post_gemini_request, sanitize_free_text,
};
use crate::pdf_refs_parser::ParsedReference;
use reqwest::Client;
use serde_json::{Value, json};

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
