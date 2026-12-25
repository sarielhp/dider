use crate::models::BibEntry;
use crate::resolvers::{Candidate, url_encode};
use reqwest::Client;
use serde_json::Value;

#[cfg(test)]
pub fn is_dblp_circuit_open() -> bool {
    crate::transport::global_registry().is_open(crate::transport::Upstream::Dblp)
}

#[cfg(test)]
pub fn record_dblp_success() {
    crate::transport::global_registry().record_success(crate::transport::Upstream::Dblp);
}

#[cfg(test)]
pub fn record_dblp_failure() {
    crate::transport::global_registry().record_failure(crate::transport::Upstream::Dblp);
}

#[cfg(test)]
pub fn reset_dblp_circuit_breaker() {
    crate::transport::global_registry().reset(crate::transport::Upstream::Dblp);
}

pub struct DblpResolver;

impl DblpResolver {
    pub async fn resolve(client: &Client, entry: &BibEntry) -> Vec<Candidate> {
        let Some(title) = entry.fields.get("title") else {
            return Vec::new();
        };

        let local_matches = Self::resolve_local(entry, title).await;
        if !local_matches.is_empty() {
            return local_matches;
        }

        let query = match entry.fields.get("author") {
            Some(authors) => {
                let first_last = crate::matcher::Matcher::extract_lastnames(authors)
                    .into_iter()
                    .next()
                    .unwrap_or_default();
                format!("{} {}", first_last, title)
            }
            None => title.clone(),
        };

        let url = format!(
            "https://dblp.org/search/publ/api?format=json&h=10&q={}",
            url_encode(&query)
        );
        Self::resolve_publ_url(client, &url).await
    }

    /// Queries the local DBLP database on the blocking pool: the SQLite query
    /// is synchronous and would otherwise stall the Tier 1 providers that run
    /// concurrently with it on the same task.
    pub(crate) async fn resolve_local(entry: &BibEntry, title: &str) -> Vec<Candidate> {
        if crate::config::is_nocfg() {
            return Vec::new();
        }
        let db_path = crate::dblp_local::dblp_db_path();
        let title = title.to_string();
        let author = entry.fields.get("author").cloned();
        tokio::task::spawn_blocking(move || {
            crate::dblp_local::query_local_dblp(&db_path, &title, author.as_deref(), 10)
                .unwrap_or_default()
        })
        .await
        .unwrap_or_default()
    }

    pub async fn resolve_publ_url(client: &Client, url: &str) -> Vec<Candidate> {
        let Ok(Some(bytes)) = crate::transport::cached_get(client, url, "dblp").await else {
            return Vec::new();
        };

        let body: Value = match serde_json::from_slice(&bytes) {
            Ok(v) => v,
            Err(_) => return Vec::new(),
        };

        let hits = match body.pointer("/result/hits/hit") {
            Some(Value::Array(a)) => a.clone(),
            Some(obj @ Value::Object(_)) => vec![obj.clone()],
            _ => return Vec::new(),
        };

        hits.iter()
            .filter_map(|hit| hit.get("info").and_then(Self::build_candidate))
            .collect()
    }

    fn build_candidate(info: &Value) -> Option<Candidate> {
        let raw_title = info.get("title")?.as_str()?;
        let title = raw_title.trim_end_matches(".").trim().to_string();
        let raw_type = info.get("type").and_then(|v| v.as_str());
        let is_journal = raw_type == Some("Journal Articles");
        let is_book = raw_type == Some("Books and Theses");
        let venue = info
            .get("venue")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());

        let dblp_url = info
            .get("url")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());
        let ee_urls = Self::extract_ee_urls(info.get("ee"));

        let mut doi = info
            .get("doi")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());
        if doi.is_none() {
            doi = ee_urls
                .iter()
                .find_map(|ee| crate::pdf_extractor::extract_doi(ee));
        }

        let publisher = info
            .get("publisher")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());
        let isbn = Self::extract_isbn(info);

        Some(Candidate {
            source: "dblp".to_string(),
            title: Some(title),
            authors: Self::extract_authors(info.pointer("/authors/author")),
            year: info
                .get("year")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string()),
            doi,
            url: dblp_url.or_else(|| ee_urls.into_iter().next()),
            journal: if is_journal { venue.clone() } else { None },
            booktitle: if !is_journal && !is_book { venue } else { None },
            volume: info
                .get("volume")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string()),
            pages: info
                .get("pages")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string()),
            publisher,
            isbn,
            entry_type: raw_type.map(|s| s.to_string()),
        })
    }

    fn extract_ee_urls(val: Option<&Value>) -> Vec<String> {
        match val {
            Some(Value::String(s)) if !s.trim().is_empty() => vec![s.trim().to_string()],
            Some(Value::Array(arr)) => arr
                .iter()
                .filter_map(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToString::to_string)
                .collect(),
            _ => Vec::new(),
        }
    }

    fn extract_isbn(info: &Value) -> Option<String> {
        if let Some(isbn) = info.get("isbn") {
            if let Some(s) = isbn.as_str() {
                return Some(s.to_string());
            }
            if let Some(arr) = isbn.as_array()
                && let Some(s) = arr.first().and_then(|v| v.as_str())
            {
                return Some(s.to_string());
            }
        }
        if let Some(isbns) = info.pointer("/isbns/isbn") {
            if let Some(s) = isbns.as_str() {
                return Some(s.to_string());
            }
            if let Some(arr) = isbns.as_array()
                && let Some(s) = arr.first().and_then(|v| v.as_str())
            {
                return Some(s.to_string());
            }
        }
        None
    }

    fn extract_authors(val: Option<&Value>) -> Vec<String> {
        let items: Vec<&Value> = match val {
            Some(Value::Array(a)) => a.iter().collect(),
            Some(obj) => vec![obj],
            None => return Vec::new(),
        };

        items
            .into_iter()
            .filter_map(|item| {
                let name = match item {
                    Value::String(s) => s.as_str(),
                    Value::Object(map) => map.get("text")?.as_str()?,
                    _ => return None,
                };
                let parts: Vec<&str> = name.split_whitespace().collect();
                if let Some(last) = parts.last()
                    && last.len() == 4
                    && last.chars().all(|c| c.is_ascii_digit())
                {
                    return Some(parts[..parts.len() - 1].join(" "));
                }
                Some(name.to_string())
            })
            .collect()
    }
}

#[cfg(test)]
#[path = "dblp_tests.rs"]
mod tests;
