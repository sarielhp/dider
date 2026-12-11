use super::crossref_updates;
use crate::models::BibEntry;
use crate::resolvers::{Candidate, strip_html_tags, url_encode};
use reqwest::Client;
use serde_json::Value;
use std::fmt::Write as _;

pub struct CrossrefResolver;

impl CrossrefResolver {
    pub async fn resolve(client: &Client, entry: &BibEntry) -> Vec<Candidate> {
        if let Some(doi) = entry.fields.get("doi")
            && let Some(cand) = Self::resolve_by_doi(client, doi).await
        {
            return vec![cand];
        }
        if let Some(title) = entry.fields.get("title") {
            let author = entry.fields.get("author").map(|s| s.as_str());
            return Self::resolve_by_query(client, title, author).await;
        }
        Vec::new()
    }

    /// Shares the memoized works record with the audit retraction check.
    pub async fn resolve_by_doi(client: &Client, doi: &str) -> Option<Candidate> {
        match crossref_updates::CrossrefWorks::global()
            .lookup(client, doi)
            .await
        {
            crossref_updates::WorkLookup::Found(message) => Self::build_candidate(&message),
            _ => None,
        }
    }

    pub async fn resolve_by_query(
        client: &Client,
        title: &str,
        author: Option<&str>,
    ) -> Vec<Candidate> {
        let mut url = format!(
            "https://api.crossref.org/works?query.title={}&rows=6",
            url_encode(title)
        );
        if let Some(a) = author {
            let _ = write!(url, "&query.author={}", url_encode(a));
        }
        let Ok(Some(bytes)) = crate::transport::cached_get(client, &url, "crossref").await else {
            return Vec::new();
        };
        let body: Value = match serde_json::from_slice(&bytes) {
            Ok(v) => v,
            Err(_) => return Vec::new(),
        };
        let Some(items) = body.pointer("/message/items").and_then(|v| v.as_array()) else {
            return Vec::new();
        };
        let works = crossref_updates::CrossrefWorks::global();
        for item in items {
            works.remember(item).await;
        }
        items.iter().filter_map(Self::build_candidate).collect()
    }

    fn build_candidate(item: &Value) -> Option<Candidate> {
        let raw_title = item.get("title")?.as_array()?.first()?.as_str()?;
        let title = strip_html_tags(raw_title);
        let raw_type = item.get("type").and_then(|v| v.as_str());
        let is_journal = raw_type == Some("journal-article");
        let container = item
            .get("container-title")
            .and_then(|v| v.as_array())
            .and_then(|a| a.first())
            .and_then(|v| v.as_str())
            .map(strip_html_tags);

        let doi = item
            .get("DOI")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());
        let url = item
            .get("URL")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
            .or_else(|| doi.as_ref().map(|d| format!("https://doi.org/{}", d)));

        Some(Candidate {
            source: "crossref".to_string(),
            title: Some(title),
            authors: Self::extract_authors(item.get("author")),
            year: Self::extract_year(item),
            doi,
            url,
            journal: if is_journal { container.clone() } else { None },
            booktitle: if is_journal { None } else { container },
            volume: item
                .get("volume")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string()),
            pages: item
                .get("page")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string()),
            publisher: item
                .get("publisher")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string()),
            entry_type: raw_type.map(|s| s.to_string()),
            isbn: item.get("ISBN").and_then(|v| {
                v.as_str().map(|s| s.to_string()).or_else(|| {
                    v.as_array()
                        .and_then(|a| a.first())
                        .and_then(|s| s.as_str())
                        .map(|s| s.to_string())
                })
            }),
        })
    }

    fn extract_authors(val: Option<&Value>) -> Vec<String> {
        let Some(arr) = val.and_then(|v| v.as_array()) else {
            return Vec::new();
        };
        arr.iter()
            .filter_map(|author| {
                let family = author.get("family")?.as_str()?;
                let given = author.get("given").and_then(|v| v.as_str());
                match given {
                    Some(g) => Some(format!("{} {}", g, family)),
                    None => Some(family.to_string()),
                }
            })
            .collect()
    }

    fn extract_year(item: &Value) -> Option<String> {
        for path in &[
            "/published-print/date-parts/0/0",
            "/issued/date-parts/0/0",
            "/published-online/date-parts/0/0",
        ] {
            if let Some(y) = item.pointer(path)
                && let Some(n) = y.as_i64()
            {
                return Some(n.to_string());
            }
        }
        None
    }
}
