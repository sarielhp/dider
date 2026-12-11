use crate::matcher::Matcher;
use crate::models::BibEntry;
use crate::resolvers::{Candidate, audit_title_similarity, url_encode};
use reqwest::Client;
use std::sync::LazyLock;
use std::time::{Duration, Instant};
use tokio::sync::Mutex;

static ZBL_PREFIX_RE: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(r"(?i)^(?:zbl|zbmath)[\.\s:]+([0-9]{3,4}\.[0-9]{4,5}|[0-9]{7,8})$").unwrap()
});

static BARE_ZBL_RE: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(r"^([0-9]{3,4}\.[0-9]{4,5})$").unwrap());

static ZBMATH_URL_RE: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(r"(?i)zbmath\.org/(?:bibtex/)?([0-9]{3,4}\.[0-9]{4,5}|[0-9]{7,8})").unwrap()
});

static ZBMATH_QUERY_URL_RE: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(r"(?i)zbmath\.org/\?q=an:([0-9]{3,4}\.[0-9]{4,5}|[0-9]{7,8})").unwrap()
});

static ZBMATH_RATE_PACER: LazyLock<Mutex<Option<Instant>>> = LazyLock::new(|| Mutex::new(None));

pub struct ZbMathResolver;

impl ZbMathResolver {
    pub fn normalize_id(source: &str) -> Option<String> {
        let trimmed = source.trim();
        if trimmed.is_empty() {
            return None;
        }

        if let Some(caps) = ZBL_PREFIX_RE.captures(trimmed) {
            return Some(caps[1].to_string());
        }

        if let Some(caps) = ZBMATH_URL_RE.captures(trimmed) {
            return Some(caps[1].to_string());
        }

        if let Some(caps) = ZBMATH_QUERY_URL_RE.captures(trimmed) {
            return Some(caps[1].to_string());
        }

        if BARE_ZBL_RE.is_match(trimmed) {
            return Some(trimmed.to_string());
        }

        None
    }

    pub async fn pace_request() {
        let mut pacer = ZBMATH_RATE_PACER.lock().await;
        if let Some(prev) = *pacer {
            let min_interval = Duration::from_millis(350);
            let elapsed = prev.elapsed();
            if elapsed < min_interval {
                tokio::time::sleep(min_interval - elapsed).await;
            }
        }
        *pacer = Some(Instant::now());
    }

    pub async fn resolve_by_id(client: &Client, zbl_id: &str) -> anyhow::Result<Option<BibEntry>> {
        let Some(clean_id) = Self::normalize_id(zbl_id) else {
            return Ok(None);
        };

        let url = format!("https://api.zbmath.org/v1/document/{clean_id}");
        let policy = crate::transport::current_policy();
        let key = crate::http_cache::request_key(&url, "zbmath", None);
        if !policy.should_read_cache() || crate::http_cache::global_cache().get(&key).is_none() {
            Self::pace_request().await;
        }

        let bytes_opt = crate::transport::cached_get(client, &url, "zbmath").await?;
        let Some(bytes) = bytes_opt else {
            return Ok(None);
        };

        let json_val: serde_json::Value = serde_json::from_slice(&bytes)?;
        let is_ok = json_val
            .get("status")
            .and_then(|s| s.get("execution_bool"))
            .and_then(|b| b.as_bool())
            .unwrap_or(false);

        if !is_ok || json_val.get("result").is_none() || json_val["result"].is_null() {
            return Ok(None);
        }

        Ok(Self::doc_to_bib_entry(&json_val["result"]))
    }

    pub async fn search_by_query(
        client: &Client,
        query: &str,
        limit: usize,
    ) -> anyhow::Result<Vec<BibEntry>> {
        let encoded_q = url_encode(query);
        let url = format!(
            "https://api.zbmath.org/v1/document/_search?search_string={encoded_q}&results_per_page={limit}"
        );

        let policy = crate::transport::current_policy();
        let key = crate::http_cache::request_key(&url, "zbmath", None);
        if !policy.should_read_cache() || crate::http_cache::global_cache().get(&key).is_none() {
            Self::pace_request().await;
        }

        let bytes_opt = crate::transport::cached_get(client, &url, "zbmath").await?;
        let Some(bytes) = bytes_opt else {
            return Ok(Vec::new());
        };

        let json_val: serde_json::Value = serde_json::from_slice(&bytes)?;
        let Some(results) = json_val.get("result").and_then(|r| r.as_array()) else {
            return Ok(Vec::new());
        };

        let mut entries = Vec::with_capacity(results.len());
        for item in results {
            if let Some(entry) = Self::doc_to_bib_entry(item) {
                entries.push(entry);
            }
        }
        Ok(entries)
    }

    pub async fn resolve(client: &Client, entry: &BibEntry) -> Vec<Candidate> {
        if let Some(zbl) = entry.fields.get("zbl")
            && let Ok(Some(resolved)) = Self::resolve_by_id(client, zbl).await
        {
            return vec![Candidate::from_bib_entry(&resolved, "zbmath")];
        }

        let title = match entry.fields.get("title") {
            Some(t) if !t.trim().is_empty() => t.as_str(),
            _ => return Vec::new(),
        };

        let query = if let Some(author) = entry.fields.get("author") {
            let first_author = author.split(" and ").next().unwrap_or(author).trim();
            format!("ti:{title} au:{first_author}")
        } else {
            format!("ti:{title}")
        };

        let Ok(found) = Self::search_by_query(client, &query, 3).await else {
            return Vec::new();
        };

        let mut candidates = Vec::new();
        for item in found {
            let item_title = item.fields.get("title").map_or("", |s| s.as_str());
            if audit_title_similarity(title, item_title) >= 0.85 {
                candidates.push(Candidate::from_bib_entry(&item, "zbmath"));
            }
        }
        candidates
    }

    pub fn doc_to_bib_entry(doc: &serde_json::Value) -> Option<BibEntry> {
        let type_code = doc
            .get("document_type")
            .and_then(|d| d.get("code"))
            .and_then(|c| c.as_str())
            .unwrap_or("j");

        let entry_type = match type_code {
            "j" => "article",
            "b" => "book",
            "c" => "inproceedings",
            _ => "misc",
        };

        let mut entry = BibEntry::new("temp", entry_type);

        Self::extract_contributors(doc, &mut entry);
        Self::extract_titles_and_dates(doc, &mut entry);
        Self::extract_source_series(doc, &mut entry, entry_type);
        Self::extract_identifiers(doc, &mut entry);

        let gen_key = crate::key_generator::KeyGenerator::generate(&entry);
        if !gen_key.is_empty() {
            entry.key = gen_key;
        }

        Some(entry)
    }

    fn extract_contributors(doc: &serde_json::Value, entry: &mut BibEntry) {
        if let Some(authors) = doc
            .get("contributors")
            .and_then(|c| c.get("authors"))
            .and_then(|a| a.as_array())
        {
            let names: Vec<String> = authors
                .iter()
                .filter_map(|a| {
                    a.get("name")
                        .and_then(|n| n.as_str())
                        .map(|s| s.to_string())
                })
                .collect();
            if !names.is_empty() {
                entry
                    .fields
                    .insert("author".to_string(), names.join(" and "));
                return;
            }
        }

        if let Some(editors) = doc
            .get("contributors")
            .and_then(|c| c.get("editors"))
            .and_then(|e| e.as_array())
        {
            let names: Vec<String> = editors
                .iter()
                .filter_map(|e| {
                    e.get("name")
                        .and_then(|n| n.as_str())
                        .map(|s| s.to_string())
                })
                .collect();
            if !names.is_empty() {
                entry
                    .fields
                    .insert("editor".to_string(), names.join(" and "));
            }
        }
    }

    fn extract_titles_and_dates(doc: &serde_json::Value, entry: &mut BibEntry) {
        if let Some(title) = doc
            .get("title")
            .and_then(|t| t.get("title"))
            .and_then(|t| t.as_str())
        {
            entry
                .fields
                .insert("title".to_string(), title.trim().to_string());
        }

        if let Some(year) = doc.get("year").and_then(|y| y.as_str()) {
            entry
                .fields
                .insert("year".to_string(), year.trim().to_string());
        }
    }

    fn extract_source_series(doc: &serde_json::Value, entry: &mut BibEntry, entry_type: &str) {
        if let Some(source) = doc.get("source") {
            if let Some(pages) = source.get("pages").and_then(|p| p.as_str()) {
                entry
                    .fields
                    .insert("pages".to_string(), pages.trim().to_string());
            }

            if let Some(series) = source
                .get("series")
                .and_then(|s| s.as_array())
                .and_then(|a| a.first())
            {
                if let Some(title) = series.get("title").and_then(|t| t.as_str()) {
                    if entry_type == "article" {
                        entry
                            .fields
                            .insert("journal".to_string(), title.trim().to_string());
                    } else if entry_type == "inproceedings" {
                        entry
                            .fields
                            .insert("booktitle".to_string(), title.trim().to_string());
                    }
                }
                if let Some(vol) = series.get("volume").and_then(|v| v.as_str()) {
                    entry
                        .fields
                        .insert("volume".to_string(), vol.trim().to_string());
                }
                if let Some(issue) = series.get("issue").and_then(|i| i.as_str()) {
                    entry
                        .fields
                        .insert("number".to_string(), issue.trim().to_string());
                }
                if let Some(publisher) = series.get("publisher").and_then(|p| p.as_str()) {
                    entry
                        .fields
                        .insert("publisher".to_string(), publisher.trim().to_string());
                }
            }

            if let Some(book) = source
                .get("book")
                .and_then(|b| b.as_array())
                .and_then(|a| a.first())
            {
                if let Some(publ) = book.get("publisher").and_then(|p| p.as_str()) {
                    entry
                        .fields
                        .insert("publisher".to_string(), publ.trim().to_string());
                }
                if let Some(isbns) = book.get("isbn").and_then(|i| i.as_array())
                    && let Some(first_isbn) = isbns
                        .first()
                        .and_then(|i| i.get("number"))
                        .and_then(|n| n.as_str())
                {
                    entry
                        .fields
                        .insert("isbn".to_string(), first_isbn.trim().to_string());
                }
            }
        }
    }

    fn extract_identifiers(doc: &serde_json::Value, entry: &mut BibEntry) {
        if let Some(id) = doc.get("identifier").and_then(|i| i.as_str()) {
            entry
                .fields
                .insert("zbl".to_string(), id.trim().to_string());
            entry
                .fields
                .insert("url".to_string(), format!("https://zbmath.org/{id}"));
        }

        if let Some(links) = doc.get("links").and_then(|l| l.as_array()) {
            for link in links {
                if link.get("type").and_then(|t| t.as_str()) == Some("doi")
                    && let Some(doi) = link.get("identifier").and_then(|i| i.as_str())
                {
                    let cleaned = Matcher::clean_doi(doi);
                    entry.fields.insert("doi".to_string(), cleaned);
                    break;
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "zbmath_tests.rs"]
mod tests;
