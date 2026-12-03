use crate::models::BibEntry;
use crate::resolvers::Candidate;
use reqwest::Client;
use serde_json::Value;

pub struct OpenLibraryResolver;

impl OpenLibraryResolver {
    pub async fn resolve(client: &Client, entry: &BibEntry) -> Vec<Candidate> {
        let title = match entry.fields.get("title") {
            Some(t) if !t.is_empty() => t,
            _ => return Vec::new(),
        };
        let author = entry.fields.get("author").map(|s| s.as_str());
        Self::resolve_by_query(client, title, author).await
    }

    pub async fn resolve_by_query(
        client: &Client,
        title: &str,
        author: Option<&str>,
    ) -> Vec<Candidate> {
        let title_clean = crate::resolvers::strip_html_tags(title);
        let title_trimmed = title_clean.trim();
        if title_trimmed.is_empty() || !crate::resolvers::is_plausible_title(title_trimmed) {
            return Vec::new();
        }

        let mut url = format!(
            "https://openlibrary.org/search.json?title={}&limit=3",
            crate::resolvers::url_encode(title_trimmed)
        );
        if let Some(a) = author {
            let lastnames = crate::matcher::Matcher::extract_lastnames(a);
            let auth_clean = lastnames.join(" ");
            if !auth_clean.is_empty() {
                url.push_str(&format!(
                    "&author={}",
                    crate::resolvers::url_encode(&auth_clean)
                ));
            }
        }

        let bytes = match crate::transport::cached_get(client, &url, "openlibrary").await {
            Ok(Some(b)) => b,
            _ => return Vec::new(),
        };

        let body: Value = match serde_json::from_slice(&bytes) {
            Ok(v) => v,
            Err(_) => return Vec::new(),
        };

        Self::parse_openlibrary_value(&body)
    }

    pub fn parse_openlibrary_response(json_text: &str) -> Vec<Candidate> {
        let parsed: Value = match serde_json::from_str(json_text) {
            Ok(v) => v,
            Err(_) => return Vec::new(),
        };
        Self::parse_openlibrary_value(&parsed)
    }

    pub fn parse_openlibrary_value(parsed: &Value) -> Vec<Candidate> {
        let docs = match parsed.get("docs").and_then(|d| d.as_array()) {
            Some(d) => d,
            None => return Vec::new(),
        };

        let mut candidates = Vec::new();
        for doc in docs {
            if let Some(cand) = Self::build_candidate_from_doc(doc) {
                candidates.push(cand);
            }
        }
        candidates
    }

    fn build_candidate_from_doc(doc: &Value) -> Option<Candidate> {
        let title = doc.get("title").and_then(|t| t.as_str())?.to_string();

        let authors = doc
            .get("author_name")
            .and_then(|a| a.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_str().map(|s| s.to_string()))
                    .collect()
            })
            .unwrap_or_default();

        let year = Self::extract_year_from_doc(doc);
        let publisher = Self::extract_first_string_from_array(doc, "publisher");
        let isbn = Self::extract_isbn_from_doc(doc);

        let pages = doc
            .get("number_of_pages_median")
            .and_then(|p| p.as_i64())
            .or_else(|| doc.get("number_of_pages").and_then(|p| p.as_i64()))
            .map(|p| p.to_string());

        let url = doc
            .get("key")
            .and_then(|k| k.as_str())
            .map(|k| format!("https://openlibrary.org{}", k));

        Some(Candidate {
            source: "openlibrary".to_string(),
            title: Some(title),
            authors,
            year,
            doi: None,
            url,
            pages,
            volume: None,
            publisher,
            journal: None,
            booktitle: None,
            entry_type: Some("book".to_string()),
            isbn,
        })
    }

    fn extract_year_from_doc(doc: &Value) -> Option<String> {
        if let Some(y) = doc.get("first_publish_year").and_then(|y| y.as_i64()) {
            return Some(y.to_string());
        }
        doc.get("publish_year")
            .and_then(|py| py.as_array())
            .and_then(|arr| arr.first())
            .and_then(|y| y.as_i64())
            .map(|y| y.to_string())
    }

    fn extract_first_string_from_array(doc: &Value, field: &str) -> Option<String> {
        doc.get(field)
            .and_then(|p| p.as_array())
            .and_then(|arr| arr.first())
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
    }

    fn extract_isbn_from_doc(doc: &Value) -> Option<String> {
        let arr = doc.get("isbn").and_then(|i| i.as_array())?;
        arr.iter()
            .filter_map(|v| v.as_str())
            .find(|s| s.len() == 13)
            .or_else(|| arr.first().and_then(|v| v.as_str()))
            .map(|s| s.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_openlibrary_mock_json() {
        let mock_json = r#"{
            "numFound": 1,
            "start": 0,
            "docs": [
                {
                    "key": "/works/OL27513W",
                    "title": "Introduction to Algorithms",
                    "author_name": [
                        "Thomas H. Cormen",
                        "Charles E. Leiserson",
                        "Ronald L. Rivest",
                        "Clifford Stein"
                    ],
                    "first_publish_year": 1990,
                    "publish_year": [1990, 2001, 2009, 2022],
                    "publisher": ["MIT Press", "McGraw-Hill"],
                    "isbn": ["0262033844", "9780262033848"],
                    "number_of_pages_median": 1312
                }
            ]
        }"#;

        let candidates = OpenLibraryResolver::parse_openlibrary_response(mock_json);
        assert_eq!(candidates.len(), 1);

        let cand = &candidates[0];
        assert_eq!(cand.source, "openlibrary");
        assert_eq!(cand.title, Some("Introduction to Algorithms".to_string()));
        assert_eq!(
            cand.authors,
            vec![
                "Thomas H. Cormen".to_string(),
                "Charles E. Leiserson".to_string(),
                "Ronald L. Rivest".to_string(),
                "Clifford Stein".to_string()
            ]
        );
        assert_eq!(cand.publisher, Some("MIT Press".to_string()));
        assert_eq!(cand.year, Some("1990".to_string()));
        assert_eq!(cand.isbn, Some("9780262033848".to_string()));
        assert_eq!(cand.pages, Some("1312".to_string()));
        assert_eq!(
            cand.url,
            Some("https://openlibrary.org/works/OL27513W".to_string())
        );
        assert_eq!(cand.entry_type, Some("book".to_string()));

        let entry = cand.synthesize_entry();
        assert_eq!(entry.entry_type, "book");
        assert_eq!(
            entry.fields.get("title").unwrap(),
            "Introduction to Algorithms"
        );
        assert_eq!(
            entry.fields.get("author").unwrap(),
            "Thomas H. Cormen and Charles E. Leiserson and Ronald L. Rivest and Clifford Stein"
        );
        assert_eq!(entry.fields.get("publisher").unwrap(), "MIT Press");
        assert_eq!(entry.fields.get("year").unwrap(), "1990");
        assert_eq!(entry.fields.get("isbn").unwrap(), "9780262033848");
        assert_eq!(entry.fields.get("pages").unwrap(), "1312");
    }

    #[tokio::test]
    #[ignore = "network"]
    async fn test_openlibrary_live_network() {
        let client = Client::new();
        let cands = OpenLibraryResolver::resolve_by_query(
            &client,
            "Introduction to Algorithms",
            Some("Cormen"),
        )
        .await;
        assert!(!cands.is_empty());
        assert!(cands[0].title.as_ref().unwrap().contains("Algorithms"));
    }
}
