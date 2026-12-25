use crate::models::BibEntry;
use crate::resolvers::{Candidate, url_encode};
use regex::Regex;
use reqwest::Client;

static SEARCH_DOI_RE: std::sync::LazyLock<Regex> =
    std::sync::LazyLock::new(|| Regex::new(r"10\.\d{4,9}/[-._;()/:a-zA-Z0-9]+").unwrap());

pub struct WebSearchResolver;

impl WebSearchResolver {
    pub async fn resolve(client: &Client, entry: &BibEntry) -> Option<Candidate> {
        let title = entry.fields.get("title")?;
        let author = entry.fields.get("author").cloned().unwrap_or_default();
        let query = format!("{} {}", title, author);

        let url = format!("https://html.duckduckgo.com/html/?q={}", url_encode(&query));
        Self::resolve_with_url(client, &url).await
    }

    pub(crate) async fn resolve_with_url(client: &Client, url: &str) -> Option<Candidate> {
        if !crate::transport::current_policy().can_request_online() {
            return None;
        }
        let res = client.get(url).send().await.ok()?;

        if !res.status().is_success() {
            return None;
        }

        let bytes = crate::fetcher::read_body_limited(res, 2 * 1024 * 1024)
            .await
            .ok()?;
        let body = String::from_utf8_lossy(&bytes);

        if let Some(caps) = SEARCH_DOI_RE.captures(&body) {
            let extracted = caps[0].trim_end_matches(['.', ',', ';', ')']);
            if crate::matcher::DOI_OK.is_match(extracted) {
                return Some(Candidate {
                    source: "duckduckgo".to_string(),
                    doi: Some(extracted.to_string()),
                    ..Default::default()
                });
            }
        }

        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_web_search_resolver_bounds_and_validates() {
        use tokio::io::AsyncWriteExt;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buf = [0u8; 1024];
            let _ = tokio::io::AsyncReadExt::read(&mut socket, &mut buf).await;
            let body =
                "<html><body>Results: https://doi.org/10.1145/12345.6789 (ACM)</body></html>";
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = socket.write_all(response.as_bytes()).await;
        });

        let client = Client::new();
        let url = format!("http://{addr}");
        let cand = WebSearchResolver::resolve_with_url(&client, &url).await;
        assert!(cand.is_some());
        assert_eq!(cand.unwrap().doi.as_deref(), Some("10.1145/12345.6789"));
    }

    #[test]
    fn test_search_doi_regex_matches_and_validates() {
        let sample = "Here is the paper on https://doi.org/10.1000/182. More text.";
        let caps = SEARCH_DOI_RE.captures(sample).unwrap();
        let extracted = caps[0].trim_end_matches(['.', ',', ';', ')']);
        assert_eq!(extracted, "10.1000/182");
        assert!(crate::matcher::DOI_OK.is_match(extracted));

        // Malformed injection attempt should fail DOI_OK
        let bad = "10.1000/evil;DROP TABLE";
        assert!(!crate::matcher::DOI_OK.is_match(bad));
    }
}
