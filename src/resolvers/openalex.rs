use crate::models::BibEntry;
use crate::resolvers::{Candidate, is_plausible_title, strip_html_tags, url_encode};
use reqwest::Client;
use serde_json::Value;

/// Resolver for OpenAlex (https://openalex.org), providing metadata enrichment
/// and open-access PDF discovery.
pub struct OpenAlexResolver;

impl OpenAlexResolver {
    /// Resolves candidates for a BibTeX entry, trying DOI first and title query second.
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

    /// Resolves metadata for a work given its DOI.
    pub async fn resolve_by_doi(client: &Client, doi: &str) -> Option<Candidate> {
        let clean = crate::matcher::Matcher::clean_doi(doi);
        let url = Self::openalex_doi_url(&clean)?;
        let bytes = crate::transport::cached_get(client, &url, "openalex")
            .await
            .ok()??;
        let body: Value = serde_json::from_slice(&bytes).ok()?;
        Self::build_candidate(&body)
    }

    /// Resolves candidates by searching work titles in OpenAlex.
    pub async fn resolve_by_query(
        client: &Client,
        title: &str,
        _author: Option<&str>,
    ) -> Vec<Candidate> {
        let title_clean = strip_html_tags(title);
        let title_trimmed = title_clean.trim();
        if title_trimmed.is_empty() || !is_plausible_title(title_trimmed) {
            return Vec::new();
        }

        // Commas separate filter clauses in OpenAlex; url_encode encodes them as %2C
        let url = format!(
            "https://api.openalex.org/works?filter=title.search:{}&per-page=3",
            url_encode(title_trimmed)
        );

        let Ok(Some(bytes)) = crate::transport::cached_get(client, &url, "openalex").await else {
            return Vec::new();
        };

        let body: Value = match serde_json::from_slice(&bytes) {
            Ok(v) => v,
            Err(_) => return Vec::new(),
        };

        Self::parse_openalex_value(&body)
    }

    /// Resolves an open-access PDF URL for a given DOI if available.
    pub async fn resolve_oa_pdf(client: &Client, doi: &str) -> Option<String> {
        let clean = crate::matcher::Matcher::clean_doi(doi);
        let url = Self::openalex_doi_url(&clean)?;
        let bytes = crate::transport::cached_get(client, &url, "openalex")
            .await
            .ok()??;
        let body: Value = serde_json::from_slice(&bytes).ok()?;
        let pdf_url = Self::extract_oa_pdf(&body)?;
        if crate::resolvers::downloader::vet_remote_url(&pdf_url)
            .await
            .is_ok()
        {
            Some(pdf_url)
        } else {
            None
        }
    }

    /// Builds the OpenAlex DOI lookup URL, percent-encoding each path segment
    /// while preserving `/` between the DOI prefix and suffix.
    fn openalex_doi_url(clean_doi: &str) -> Option<String> {
        if !crate::matcher::DOI_OK.is_match(clean_doi)
            || clean_doi.split('/').any(|s| s == "." || s == "..")
        {
            return None;
        }
        let mut segments = clean_doi.split('/');
        let first = segments.next()?;
        let mut u = reqwest::Url::parse("https://api.openalex.org/works/").ok()?;
        u.path_segments_mut()
            .ok()?
            .pop_if_empty()
            .push(&format!("doi:{first}"))
            .extend(segments);
        Some(u.to_string())
    }

    /// Parses raw OpenAlex JSON into a list of candidates.
    pub fn parse_openalex_response(json_text: &str) -> Vec<Candidate> {
        let parsed: Value = match serde_json::from_str(json_text) {
            Ok(v) => v,
            Err(_) => return Vec::new(),
        };
        Self::parse_openalex_value(&parsed)
    }

    /// Parses a JSON Value from OpenAlex (handles both single work and results list).
    pub fn parse_openalex_value(parsed: &Value) -> Vec<Candidate> {
        if parsed.get("id").is_some() && parsed.get("results").is_none() {
            return Self::build_candidate(parsed).into_iter().collect();
        }

        let Some(results) = parsed.get("results").and_then(|r| r.as_array()) else {
            return Vec::new();
        };

        results.iter().filter_map(Self::build_candidate).collect()
    }

    /// Builds a Candidate from an OpenAlex work JSON object.
    pub fn build_candidate(work: &Value) -> Option<Candidate> {
        let title_raw = work.get("title").and_then(|t| t.as_str())?;
        let title = strip_html_tags(title_raw);
        if title.is_empty() {
            return None;
        }

        let authors = Self::extract_authors(work);
        let year = Self::extract_year(work);
        let doi = work
            .get("doi")
            .and_then(|d| d.as_str())
            .map(crate::matcher::Matcher::clean_doi);

        let (journal, booktitle, source_type) = Self::extract_venue(work);
        let work_type = work.get("type").and_then(|t| t.as_str());
        let entry_type = Self::determine_entry_type(work_type, source_type);

        let biblio = work.get("biblio");
        let volume = Self::extract_volume(biblio);
        let pages = Self::extract_pages(biblio);
        let publisher = Self::extract_publisher(work);
        let url = Self::extract_url(work);

        Some(Candidate {
            source: "openalex".to_string(),
            title: Some(title),
            authors,
            year,
            doi,
            url,
            pages,
            volume,
            publisher,
            journal,
            booktitle,
            entry_type: Some(entry_type),
            isbn: None,
        })
    }

    /// Extracts open-access PDF URL from work JSON, inspecting best OA location, locations, and open_access.
    pub fn extract_oa_pdf(work: &Value) -> Option<String> {
        if let Some(best) = work.get("best_oa_location")
            && let Some(pdf) = best.get("pdf_url").and_then(|u| u.as_str())
            && !pdf.is_empty()
        {
            return Some(pdf.to_string());
        }

        if let Some(locations) = work.get("locations").and_then(|l| l.as_array()) {
            for loc in locations {
                if let Some(pdf) = loc.get("pdf_url").and_then(|u| u.as_str())
                    && !pdf.is_empty()
                {
                    return Some(pdf.to_string());
                }
            }
        }

        if let Some(oa) = work.get("open_access")
            && let Some(url) = oa.get("oa_url").and_then(|u| u.as_str())
            && url.to_lowercase().ends_with(".pdf")
        {
            return Some(url.to_string());
        }

        None
    }

    fn extract_venue(work: &Value) -> (Option<String>, Option<String>, Option<&str>) {
        let primary_loc = work.get("primary_location");
        let source_obj = primary_loc.and_then(|loc| loc.get("source"));

        let venue = source_obj
            .and_then(|s| s.get("display_name"))
            .and_then(|v| v.as_str())
            .or_else(|| {
                primary_loc
                    .and_then(|loc| loc.get("raw_source_name"))
                    .and_then(|v| v.as_str())
            })
            .map(strip_html_tags);

        let source_type = source_obj
            .and_then(|s| s.get("type"))
            .and_then(|t| t.as_str());
        let work_type = work.get("type").and_then(|t| t.as_str());

        let is_journal = source_type == Some("journal") || work_type == Some("article");
        if is_journal {
            (venue, None, source_type)
        } else {
            (None, venue, source_type)
        }
    }

    fn extract_volume(biblio: Option<&Value>) -> Option<String> {
        let b = biblio?;
        let vol = b.get("volume")?;
        vol.as_str()
            .map(ToString::to_string)
            .or_else(|| vol.as_i64().map(|n| n.to_string()))
    }

    fn extract_publisher(work: &Value) -> Option<String> {
        work.pointer("/primary_location/source/host_organization_name")
            .and_then(|h| h.as_str())
            .map(ToString::to_string)
    }

    fn extract_url(work: &Value) -> Option<String> {
        work.pointer("/primary_location/landing_page_url")
            .and_then(|u| u.as_str())
            .or_else(|| work.get("doi").and_then(|d| d.as_str()))
            .map(ToString::to_string)
    }

    fn determine_entry_type(work_type: Option<&str>, source_type: Option<&str>) -> String {
        match work_type {
            Some("article") | Some("journal-article") => "article".to_string(),
            Some("conference-paper") | Some("proceedings-article") => "inproceedings".to_string(),
            Some("book") => "book".to_string(),
            Some("book-chapter") => "incollection".to_string(),
            Some("dissertation") => "phdthesis".to_string(),
            Some("report") => "techreport".to_string(),
            _ => {
                if source_type == Some("journal") {
                    "article".to_string()
                } else if source_type == Some("conference") {
                    "inproceedings".to_string()
                } else {
                    "misc".to_string()
                }
            }
        }
    }

    fn extract_authors(work: &Value) -> Vec<String> {
        let Some(authorships) = work.get("authorships").and_then(|a| a.as_array()) else {
            return Vec::new();
        };

        authorships
            .iter()
            .filter_map(|auth| {
                auth.pointer("/author/display_name")
                    .and_then(|n| n.as_str())
                    .or_else(|| auth.get("raw_author_name").and_then(|n| n.as_str()))
                    .map(|s| s.trim().to_string())
            })
            .collect()
    }

    fn extract_year(work: &Value) -> Option<String> {
        if let Some(y) = work.get("publication_year").and_then(|y| y.as_i64()) {
            return Some(y.to_string());
        }
        if let Some(d) = work.get("publication_date").and_then(|d| d.as_str())
            && d.as_bytes()
                .get(..4)
                .is_some_and(|b| b.iter().all(u8::is_ascii_digit))
        {
            return Some(d[..4].to_string());
        }
        None
    }

    fn extract_pages(biblio: Option<&Value>) -> Option<String> {
        let b = biblio?;
        let first = b.get("first_page").and_then(|p| p.as_str())?;
        let last = b.get("last_page").and_then(|p| p.as_str());
        match last {
            Some(l) if !l.is_empty() && l != first => Some(format!("{}--{}", first, l)),
            _ => Some(first.to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_openalex_single_work() {
        let json = r#"{
            "id": "https://openalex.org/W12345",
            "doi": "https://doi.org/10.1145/3318464.3389700",
            "title": "Estimating Numerical Distributions under Local Differential Privacy",
            "publication_year": 2020,
            "type": "conference-paper",
            "authorships": [
                {"author": {"display_name": "Zitao Li"}},
                {"author": {"display_name": "Tianhao Wang"}}
            ],
            "primary_location": {
                "source": {
                    "display_name": "Proceedings of the 2020 ACM SIGMOD International Conference",
                    "type": "conference",
                    "host_organization_name": "ACM"
                },
                "landing_page_url": "https://doi.org/10.1145/3318464.3389700"
            },
            "biblio": {
                "volume": "10",
                "first_page": "621",
                "last_page": "635"
            },
            "best_oa_location": {
                "pdf_url": "https://arxiv.org/pdf/2001.00001.pdf"
            }
        }"#;

        let candidates = OpenAlexResolver::parse_openalex_response(json);
        assert_eq!(candidates.len(), 1);
        let cand = &candidates[0];
        assert_eq!(cand.source, "openalex");
        assert_eq!(
            cand.title.as_deref(),
            Some("Estimating Numerical Distributions under Local Differential Privacy")
        );
        assert_eq!(cand.doi.as_deref(), Some("10.1145/3318464.3389700"));
        assert_eq!(cand.year.as_deref(), Some("2020"));
        assert_eq!(cand.authors, vec!["Zitao Li", "Tianhao Wang"]);
        assert_eq!(cand.entry_type.as_deref(), Some("inproceedings"));
        assert_eq!(
            cand.booktitle.as_deref(),
            Some("Proceedings of the 2020 ACM SIGMOD International Conference")
        );
        assert_eq!(cand.journal, None);
        assert_eq!(cand.pages.as_deref(), Some("621--635"));
        assert_eq!(cand.volume.as_deref(), Some("10"));
        assert_eq!(cand.publisher.as_deref(), Some("ACM"));
        assert_eq!(
            cand.url.as_deref(),
            Some("https://doi.org/10.1145/3318464.3389700")
        );

        let val: Value = serde_json::from_str(json).unwrap();
        let pdf = OpenAlexResolver::extract_oa_pdf(&val);
        assert_eq!(pdf.as_deref(), Some("https://arxiv.org/pdf/2001.00001.pdf"));
    }

    #[test]
    fn test_parse_openalex_search_results() {
        let json = r#"{
            "meta": {"count": 1},
            "results": [
                {
                    "id": "https://openalex.org/W999",
                    "doi": "https://doi.org/10.1000/182",
                    "title": "A Journal Study on Graphs",
                    "publication_year": 2021,
                    "type": "article",
                    "authorships": [
                        {"author": {"display_name": "Alice Smith"}},
                        {"raw_author_name": "Bob Jones"}
                    ],
                    "primary_location": {
                        "source": {
                            "display_name": "Journal of Graph Theory",
                            "type": "journal"
                        }
                    },
                    "biblio": {
                        "first_page": "15"
                    }
                }
            ]
        }"#;

        let candidates = OpenAlexResolver::parse_openalex_response(json);
        assert_eq!(candidates.len(), 1);
        let cand = &candidates[0];
        assert_eq!(cand.title.as_deref(), Some("A Journal Study on Graphs"));
        assert_eq!(cand.entry_type.as_deref(), Some("article"));
        assert_eq!(cand.journal.as_deref(), Some("Journal of Graph Theory"));
        assert_eq!(cand.booktitle, None);
        assert_eq!(cand.authors, vec!["Alice Smith", "Bob Jones"]);
        assert_eq!(cand.pages.as_deref(), Some("15"));
    }

    #[test]
    fn test_determine_entry_type_variants() {
        assert_eq!(
            OpenAlexResolver::determine_entry_type(Some("article"), None),
            "article"
        );
        assert_eq!(
            OpenAlexResolver::determine_entry_type(Some("journal-article"), None),
            "article"
        );
        assert_eq!(
            OpenAlexResolver::determine_entry_type(Some("conference-paper"), None),
            "inproceedings"
        );
        assert_eq!(
            OpenAlexResolver::determine_entry_type(Some("book"), None),
            "book"
        );
        assert_eq!(
            OpenAlexResolver::determine_entry_type(Some("book-chapter"), None),
            "incollection"
        );
        assert_eq!(
            OpenAlexResolver::determine_entry_type(Some("dissertation"), None),
            "phdthesis"
        );
        assert_eq!(
            OpenAlexResolver::determine_entry_type(Some("report"), None),
            "techreport"
        );
        assert_eq!(
            OpenAlexResolver::determine_entry_type(None, Some("journal")),
            "article"
        );
        assert_eq!(
            OpenAlexResolver::determine_entry_type(None, Some("conference")),
            "inproceedings"
        );
        assert_eq!(OpenAlexResolver::determine_entry_type(None, None), "misc");
    }

    #[test]
    fn test_extract_oa_pdf_fallbacks() {
        let json_loc = r#"{
            "locations": [
                {"pdf_url": null},
                {"pdf_url": "https://example.com/loc.pdf"}
            ]
        }"#;
        let val: Value = serde_json::from_str(json_loc).unwrap();
        assert_eq!(
            OpenAlexResolver::extract_oa_pdf(&val).as_deref(),
            Some("https://example.com/loc.pdf")
        );

        let json_oa = r#"{
            "open_access": {
                "oa_url": "https://example.com/oa.pdf"
            }
        }"#;
        let val: Value = serde_json::from_str(json_oa).unwrap();
        assert_eq!(
            OpenAlexResolver::extract_oa_pdf(&val).as_deref(),
            Some("https://example.com/oa.pdf")
        );

        let json_empty = r"{}";
        let val: Value = serde_json::from_str(json_empty).unwrap();
        assert_eq!(OpenAlexResolver::extract_oa_pdf(&val), None);
    }

    #[test]
    fn test_extract_year_non_ascii_publication_date_does_not_panic() {
        let val: Value = serde_json::from_str(r#"{"publication_date": "aéé"}"#).unwrap();
        assert_eq!(OpenAlexResolver::extract_year(&val), None);
        let valid: Value = serde_json::from_str(r#"{"publication_date": "2023-05-01"}"#).unwrap();
        assert_eq!(
            OpenAlexResolver::extract_year(&valid).as_deref(),
            Some("2023")
        );
    }

    #[test]
    fn test_openalex_doi_url_preserves_slash_and_encodes_segments() {
        assert_eq!(
            OpenAlexResolver::openalex_doi_url("10.1145/123.456").as_deref(),
            Some("https://api.openalex.org/works/doi:10.1145/123.456")
        );
        let sici = OpenAlexResolver::openalex_doi_url(
            "10.1002/(SICI)1097-0266(1999)10:1<50::AID-SMJ1>3.0.CO;2-A",
        )
        .unwrap();
        assert!(
            sici.starts_with("https://api.openalex.org/works/doi:10.1002/"),
            "{sici}"
        );
        assert!(sici.contains("%3C50::AID-SMJ1%3E"), "{sici}");
        assert!(
            OpenAlexResolver::openalex_doi_url("10.1000/a#b")
                .unwrap()
                .contains("%23")
        );
        assert_eq!(OpenAlexResolver::openalex_doi_url("not-a-doi"), None);
        assert_eq!(
            OpenAlexResolver::openalex_doi_url("10.1000/../../etc"),
            None
        );
        assert_eq!(OpenAlexResolver::openalex_doi_url(""), None);
    }
}
