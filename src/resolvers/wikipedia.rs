use crate::matcher::Matcher;
use crate::resolvers::{Candidate, audit_title_similarity};
use reqwest::Client;
use serde_json::Value;

pub struct WikipediaResolver;

impl WikipediaResolver {
    pub async fn resolve_by_query(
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

        let norm_title = crate::resolvers::consensus::normalize_for_consensus(title);
        let title_words: Vec<&str> = norm_title
            .split_whitespace()
            .filter(|w| w.len() >= 4 && *w != "dans" && *w != "avec" && *w != "pour")
            .collect();

        let lastname = author.and_then(|a| {
            let lasts = Matcher::extract_lastnames(a);
            lasts.into_iter().next()
        });

        let queries = Self::build_queries(lastname.as_deref(), year, &title_words, trimmed);

        for q in queries {
            let cands = Self::query_endpoint(client, "en", &q, trimmed, author, year).await;
            if !cands.is_empty() {
                return cands;
            }
        }

        Self::fallback_multilingual(
            client,
            trimmed,
            lastname.as_deref(),
            author,
            year,
            &title_words,
        )
        .await
    }

    fn build_queries(
        lastname: Option<&str>,
        year: Option<&str>,
        words: &[&str],
        fallback_trimmed: &str,
    ) -> Vec<String> {
        let mut queries = Vec::new();
        if let Some(l) = lastname {
            if let Some(first) = words.first() {
                queries.push(format!("{l} {first}"));
            }
            if let Some(y) = year {
                if let Some(first) = words.first() {
                    queries.push(format!("{l} {y} {first}"));
                }
                queries.push(format!("{l} {y}"));
            }
            if words.len() >= 2 {
                queries.push(format!("{l} {} {}", words[0], words[1]));
            }
        } else if let Some(first) = words.first() {
            queries.push((*first).to_string());
        } else {
            queries.push(fallback_trimmed.to_string());
        }
        queries
    }

    async fn fallback_multilingual(
        client: &Client,
        trimmed: &str,
        lastname: Option<&str>,
        author: Option<&str>,
        year: Option<&str>,
        words: &[&str],
    ) -> Vec<Candidate> {
        let is_french =
            trimmed.contains('\u{e9}') || trimmed.contains('\u{e8}') || trimmed.contains('\u{e0}');
        let is_german = trimmed.contains('\u{e4}')
            || trimmed.contains('\u{f6}')
            || trimmed.contains('\u{fc}')
            || trimmed.contains('\u{df}');
        let alt_lang = if is_french {
            "fr"
        } else if is_german {
            "de"
        } else {
            ""
        };

        if !alt_lang.is_empty()
            && let Some(l) = lastname
        {
            let q = if let Some(first) = words.first() {
                format!("{l} {first}")
            } else {
                format!("{l} {trimmed}")
            };
            let cands = Self::query_endpoint(client, alt_lang, &q, trimmed, author, year).await;
            if !cands.is_empty() {
                return cands;
            }
        }

        Vec::new()
    }

    async fn query_endpoint(
        client: &Client,
        lang: &str,
        query: &str,
        cited_title: &str,
        author: Option<&str>,
        year: Option<&str>,
    ) -> Vec<Candidate> {
        let url = format!(
            "https://{}.wikipedia.org/w/api.php?action=query&list=search&srsearch={}&format=json&srlimit=5",
            lang,
            crate::resolvers::url_encode(query)
        );

        let bytes = match crate::transport::cached_get(client, &url, "wikipedia").await {
            Ok(Some(b)) => b,
            _ => return Vec::new(),
        };

        let body: Value = match serde_json::from_slice(&bytes) {
            Ok(v) => v,
            Err(_) => return Vec::new(),
        };

        Self::parse_wikipedia_results(&body, cited_title, author, year, lang)
    }

    pub fn parse_wikipedia_results(
        body: &Value,
        cited_title: &str,
        author: Option<&str>,
        year: Option<&str>,
        lang: &str,
    ) -> Vec<Candidate> {
        let search_items = match body["query"]["search"].as_array() {
            Some(arr) => arr,
            None => return Vec::new(),
        };

        let mut candidates = Vec::new();
        for item in search_items {
            let page_title = item.get("title").and_then(|t| t.as_str()).unwrap_or("");
            let snippet = item.get("snippet").and_then(|s| s.as_str()).unwrap_or("");
            let clean_snippet = crate::resolvers::strip_html_tags(snippet);

            if Self::is_snippet_match(&clean_snippet, page_title, cited_title, author, year) {
                let wiki_url = format!(
                    "https://{}.wikipedia.org/wiki/{}",
                    lang,
                    crate::resolvers::url_encode(page_title)
                );
                candidates.push(Candidate {
                    source: "wikipedia".to_string(),
                    title: Some(cited_title.to_string()),
                    authors: author.map(|a| vec![a.to_string()]).unwrap_or_default(),
                    year: year.map(|y| y.to_string()),
                    url: Some(wiki_url),
                    ..Default::default()
                });
                break;
            }
        }
        candidates
    }

    fn is_snippet_match(
        snippet: &str,
        page_title: &str,
        cited_title: &str,
        author: Option<&str>,
        year: Option<&str>,
    ) -> bool {
        let clean_snippet = crate::resolvers::consensus::normalize_for_consensus(snippet);
        let clean_page = crate::resolvers::consensus::normalize_for_consensus(page_title);
        let clean_cited = crate::resolvers::consensus::normalize_for_consensus(cited_title);
        let title_sim = audit_title_similarity(&clean_snippet, &clean_cited);

        let title_words: Vec<&str> = clean_cited
            .split_whitespace()
            .filter(|w| w.len() > 3)
            .collect();
        let word_matches = title_words
            .iter()
            .filter(|w| clean_snippet.contains(*w))
            .count();
        let word_ratio = if title_words.is_empty() {
            1.0
        } else {
            word_matches as f64 / title_words.len() as f64
        };

        if title_sim < 0.35 && word_ratio < 0.30 {
            return false;
        }

        if let Some(a) = author {
            let lasts = Matcher::extract_lastnames(a);
            let author_found = lasts.iter().any(|l| {
                let norm_l = crate::resolvers::consensus::normalize_for_consensus(l);
                clean_snippet.contains(&norm_l) || clean_page.contains(&norm_l)
            });
            if !author_found {
                return false;
            }
        }

        if let Some(y) = year
            && !snippet.contains(y)
            && !page_title.contains(y)
        {
            return false;
        }

        true
    }
}

#[cfg(test)]
#[path = "wikipedia_tests.rs"]
mod tests;
