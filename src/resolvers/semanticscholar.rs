use crate::matcher::Matcher;
use crate::models::BibEntry;
use crate::resolvers::{Candidate, audit_title_similarity, check_author_mismatch, url_encode};
use reqwest::Client;
use serde_json::Value;

/// Resolver for the Semantic Scholar Graph API (https://api.semanticscholar.org).
pub struct SemanticScholarResolver;

impl SemanticScholarResolver {
    pub async fn resolve(client: &Client, entry: &BibEntry) -> Vec<Candidate> {
        if let Some(doi) = entry.fields.get("doi")
            && let Some(cand) = Self::resolve_by_doi(client, doi).await
        {
            return vec![cand];
        }

        if let Some(arxiv) = entry
            .fields
            .get("eprint")
            .or_else(|| entry.fields.get("arxiv"))
            && let Some(cand) = Self::resolve_by_arxiv(client, arxiv).await
        {
            return vec![cand];
        }

        if let Some(title) = entry.fields.get("title") {
            let author = entry.fields.get("author").map(|s| s.as_str());
            let year = entry.fields.get("year").map(|s| s.as_str());
            return Self::resolve_by_title(client, title, author, year).await;
        }

        Vec::new()
    }

    pub async fn resolve_by_doi(client: &Client, doi: &str) -> Option<Candidate> {
        let clean = Matcher::clean_doi(doi);
        if clean.is_empty() {
            return None;
        }
        let url = format!(
            "https://api.semanticscholar.org/graph/v1/paper/DOI:{}?fields=title,authors,year,venue,externalIds,url,openAccessPdf",
            url_encode(&clean)
        );
        let bytes = crate::transport::cached_get(client, &url, "semanticscholar")
            .await
            .ok()??;
        let body: Value = serde_json::from_slice(&bytes).ok()?;
        Self::build_candidate(&body)
    }

    pub async fn resolve_by_arxiv(client: &Client, arxiv_id: &str) -> Option<Candidate> {
        let clean = arxiv_id.trim();
        if clean.is_empty() {
            return None;
        }
        let url = format!(
            "https://api.semanticscholar.org/graph/v1/paper/ARXIV:{}?fields=title,authors,year,venue,externalIds,url,openAccessPdf",
            url_encode(clean)
        );
        let bytes = crate::transport::cached_get(client, &url, "semanticscholar")
            .await
            .ok()??;
        let body: Value = serde_json::from_slice(&bytes).ok()?;
        Self::build_candidate(&body)
    }

    pub async fn resolve_by_title(
        client: &Client,
        title: &str,
        author: Option<&str>,
        year: Option<&str>,
    ) -> Vec<Candidate> {
        let clean_title = Matcher::strip_latex(title);
        let trimmed = clean_title.trim();
        if trimmed.is_empty() || !crate::resolvers::is_plausible_title(trimmed) {
            return Vec::new();
        }

        let url = format!(
            "https://api.semanticscholar.org/graph/v1/paper/search/match?query={}&fields=title,authors,year,venue,externalIds,url,openAccessPdf",
            url_encode(trimmed)
        );

        let bytes = match crate::transport::cached_get(client, &url, "semanticscholar").await {
            Ok(Some(b)) => b,
            _ => return Vec::new(),
        };

        let body: Value = match serde_json::from_slice(&bytes) {
            Ok(v) => v,
            Err(_) => return Vec::new(),
        };

        Self::parse_search_match_response(&body, trimmed, author, year)
    }

    pub fn parse_search_match_response(
        body: &Value,
        cited_title: &str,
        author: Option<&str>,
        year: Option<&str>,
    ) -> Vec<Candidate> {
        let items = match body.get("data").and_then(|d| d.as_array()) {
            Some(arr) => arr,
            None => return Vec::new(),
        };

        let mut candidates = Vec::new();
        for item in items {
            if let Some(cand) = Self::build_candidate(item)
                && Self::is_candidate_match(&cand, cited_title, author, year)
            {
                candidates.push(cand);
            }
        }
        candidates
    }

    pub fn build_candidate(item: &Value) -> Option<Candidate> {
        let title = item.get("title").and_then(|t| t.as_str())?.trim();
        if title.is_empty() {
            return None;
        }

        let mut authors = Vec::new();
        if let Some(arr) = item.get("authors").and_then(|a| a.as_array()) {
            for a in arr {
                if let Some(name) = a.get("name").and_then(|n| n.as_str()) {
                    authors.push(name.trim().to_string());
                }
            }
        }

        let year = item
            .get("year")
            .and_then(|y| y.as_u64())
            .map(|y| y.to_string());

        let venue = item
            .get("venue")
            .and_then(|v| v.as_str())
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty());

        let ext_ids = item.get("externalIds");
        let doi = ext_ids
            .and_then(|e| e.get("DOI"))
            .and_then(|d| d.as_str())
            .map(Matcher::clean_doi)
            .filter(|d| crate::matcher::DOI_OK.is_match(d));

        let s2_url = item
            .get("url")
            .and_then(|u| u.as_str())
            .map(|u| u.trim().to_string());

        Some(Candidate {
            source: "semanticscholar".to_string(),
            title: Some(title.to_string()),
            authors,
            year,
            journal: venue,
            doi,
            url: s2_url,
            ..Default::default()
        })
    }

    fn is_candidate_match(
        cand: &Candidate,
        cited_title: &str,
        cited_author: Option<&str>,
        cited_year: Option<&str>,
    ) -> bool {
        let cand_title = cand.title.as_deref().unwrap_or("");
        let sim = audit_title_similarity(cand_title, cited_title);
        if sim < 0.70 {
            return false;
        }

        let cand_author = cand.authors.first().map(|s| s.as_str());
        if check_author_mismatch(cited_author, cand_author) && sim < 0.88 {
            return false;
        }

        let y1 = cited_year.and_then(|y| y.trim().parse::<u32>().ok());
        let y2 = cand
            .year
            .as_deref()
            .and_then(|y| y.trim().parse::<u32>().ok());
        if let (Some(year1), Some(year2)) = (y1, y2)
            && year1.abs_diff(year2) > 2
        {
            return false;
        }

        true
    }
}

#[cfg(test)]
#[path = "semanticscholar_tests.rs"]
mod tests;
