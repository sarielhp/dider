use crate::models::BibEntry;
use anyhow::{Context, bail};
use reqwest::Client;

pub const MAX_FETCH_RESPONSE_BYTES: usize = 10 * 1024 * 1024; // 10 MiB limit

pub(crate) async fn read_body_limited(
    mut response: reqwest::Response,
    limit: usize,
) -> anyhow::Result<Vec<u8>> {
    if let Some(len) = response.content_length() {
        anyhow::ensure!(
            len <= limit as u64,
            "response Content-Length {len} exceeds limit of {limit} bytes"
        );
    }

    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        let next = body
            .len()
            .checked_add(chunk.len())
            .ok_or_else(|| anyhow::anyhow!("response size overflow"))?;
        anyhow::ensure!(
            next <= limit,
            "response payload exceeded limit of {limit} bytes"
        );
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

pub struct Fetcher;

impl Fetcher {
    pub fn build_resilient_client() -> anyhow::Result<Client> {
        Ok(crate::transport::Transport::build_client(
            crate::transport::DEFAULT_ACADEMIC_TIMEOUT,
        ))
    }

    pub async fn fetch_doi(doi: &str) -> anyhow::Result<Option<BibEntry>> {
        let client = Self::build_resilient_client()?;
        Self::fetch_doi_with_client(&client, doi).await
    }

    /// Resolves a DOI through the shared transport layer (HTTP cache, offline
    /// policy, circuit breaker, retry). `Ok(None)` means a definitive 404 from
    /// doi.org; every other failure (offline, timeout, 429, 5xx) is an `Err`.
    pub async fn fetch_doi_with_client(
        client: &Client,
        doi: &str,
    ) -> anyhow::Result<Option<BibEntry>> {
        Self::fetch_doi_cached(client, doi, crate::http_cache::global_cache(), None).await
    }

    pub(crate) async fn fetch_doi_cached(
        client: &Client,
        doi: &str,
        cache: &crate::http_cache::HttpCache,
        explicit_policy: Option<crate::transport::RequestPolicy>,
    ) -> anyhow::Result<Option<BibEntry>> {
        let clean = crate::matcher::Matcher::clean_doi(doi);
        let url = doi_url(&clean)?;
        let policy = explicit_policy.unwrap_or_else(crate::transport::current_policy);

        let bytes = crate::transport::cached_get_full(
            client,
            &url,
            "doi",
            Some("application/x-bibtex"),
            Some(crate::transport::DEFAULT_ACADEMIC_TIMEOUT),
            cache,
            Some(policy),
        )
        .await
        .with_context(|| format!("network request failed for DOI: {clean}"))?;

        let Some(bytes) = bytes else {
            if !policy.can_request_online() {
                bail!("offline: DOI {clean} is not available in the local cache");
            }
            return Ok(None);
        };
        let body = std::str::from_utf8(&bytes)
            .with_context(|| format!("invalid UTF-8 response for DOI: {clean}"))?;
        parse_doi_bibtex(body)
    }

    pub async fn fetch_dblp_url(
        client: &Client,
        dblp_url: &str,
    ) -> anyhow::Result<Option<BibEntry>> {
        let base_url = dblp_url.trim_end_matches(".bib");
        let primary_url = format!("{}.bib?param=1", base_url);
        let fallback_url = format!("{}.bib", base_url);

        if let Ok(Some(entry)) = Self::fetch_single_dblp_url(client, &primary_url).await {
            return Ok(Some(entry));
        }
        Self::fetch_single_dblp_url(client, &fallback_url).await
    }

    async fn fetch_single_dblp_url(
        client: &Client,
        bib_url: &str,
    ) -> anyhow::Result<Option<BibEntry>> {
        let Some(bytes) = crate::transport::cached_get(client, bib_url, "dblp").await? else {
            return Ok(None);
        };
        let Ok(body) = std::str::from_utf8(&bytes) else {
            return Ok(None);
        };

        let Ok(bib) = crate::parser::parse_bib(body) else {
            return Ok(None);
        };

        let mut entry = bib.into_iter().next();
        if let Some(ref mut e) = entry {
            for (k, v) in &mut e.fields {
                if k != "doi"
                    && k != "url"
                    && k != "eprint"
                    && k != "file"
                    && k != "biburl"
                    && (v.contains('&') || v.contains('<'))
                {
                    *v = crate::resolvers::strip_html_tags(v);
                }
            }
        }
        Ok(entry)
    }

    pub async fn fetch_zbmath(zbl_id: &str) -> anyhow::Result<Option<BibEntry>> {
        let client = Self::build_resilient_client()?;
        Self::fetch_zbmath_with_client(&client, zbl_id).await
    }

    pub async fn fetch_zbmath_with_client(
        client: &Client,
        zbl_id: &str,
    ) -> anyhow::Result<Option<BibEntry>> {
        crate::resolvers::zbmath::ZbMathResolver::resolve_by_id(client, zbl_id).await
    }

    pub async fn fetch_dblp(key: &str) -> anyhow::Result<Option<BibEntry>> {
        let client = Self::build_resilient_client()?;
        let url = format!("https://dblp.org/rec/{}", key);
        Self::fetch_dblp_url(&client, &url).await
    }

    pub async fn fetch_arxiv(id: &str) -> anyhow::Result<Option<BibEntry>> {
        let client = Self::build_resilient_client()?;
        Self::fetch_arxiv_with_client(&client, id).await
    }

    /// Like [`Self::fetch_doi_with_client`]: `Ok(None)` means the arXiv API
    /// definitively has no such ID (HTTP 404, or its `Error` entry for a
    /// malformed/nonexistent ID); offline, timeouts, 429 and 5xx are `Err`,
    /// so callers can tell "no such paper" from "could not be checked".
    pub async fn fetch_arxiv_with_client(
        client: &Client,
        id: &str,
    ) -> anyhow::Result<Option<BibEntry>> {
        let encoded = crate::resolvers::url_encode(id.trim());
        let url = format!("https://export.arxiv.org/api/query?id_list={encoded}");
        let policy = crate::transport::current_policy();
        let Some(bytes) = crate::transport::cached_get(client, &url, "arxiv").await? else {
            if !policy.can_request_online() {
                bail!("offline: arXiv ID {id} is not available in the local cache");
            }
            return Ok(None);
        };
        let body = std::str::from_utf8(&bytes)
            .with_context(|| format!("invalid UTF-8 response for arXiv ID: {id}"))?;
        Ok(parse_arxiv_response(id, body))
    }
}

/// Builds the doi.org resolver URL; reserved characters that legitimately occur
/// in SICI-style DOIs (`<`, `>`, `#`) are percent-encoded by the URL builder.
pub(crate) fn doi_url(clean_doi: &str) -> anyhow::Result<String> {
    anyhow::ensure!(
        crate::matcher::DOI_OK.is_match(clean_doi)
            && !clean_doi.split('/').any(|s| s == "." || s == ".."),
        "refusing malformed DOI: {clean_doi:?}"
    );
    let mut u = reqwest::Url::parse("https://doi.org/").context("invalid base URL")?;
    u.path_segments_mut()
        .map_err(|_| anyhow::anyhow!("cannot mutate path segments"))?
        .extend(clean_doi.split('/'));
    Ok(u.to_string())
}

fn parse_doi_bibtex(body: &str) -> anyhow::Result<Option<BibEntry>> {
    let bib = crate::parser::parse_bib(body)?;
    let mut entry = bib.into_iter().next();
    if let Some(ref mut e) = entry {
        for (k, v) in &mut e.fields {
            if k != "doi"
                && k != "url"
                && k != "eprint"
                && k != "file"
                && (v.contains('&') || v.contains('<'))
            {
                *v = crate::resolvers::strip_html_tags(v);
            }
        }
    }
    Ok(entry)
}

pub(crate) fn parse_arxiv_response(id: &str, body: &str) -> Option<BibEntry> {
    let Ok(doc) = roxmltree::Document::parse(body) else {
        return None;
    };
    let entry_node = doc.descendants().find(|n| n.has_tag_name("entry"))?;

    let title = entry_node
        .descendants()
        .find(|n| n.has_tag_name("title"))
        .and_then(|n| n.text())
        .map(|t| t.trim().replace('\n', " "));
    if let Some(ref t) = title
        && t == "Error"
    {
        return None;
    }

    let mut entry = BibEntry::new(id, "article");
    if let Some(t) = title {
        entry.fields.insert("title".to_string(), t);
    }
    if let Some(summary) = entry_node
        .descendants()
        .find(|n| n.has_tag_name("summary"))
        .and_then(|n| n.text())
    {
        entry
            .fields
            .insert("abstract".to_string(), summary.trim().replace('\n', " "));
    }
    if let Some(published) = entry_node
        .descendants()
        .find(|n| n.has_tag_name("published"))
        .and_then(|n| n.text())
        && let Some(year) = extract_arxiv_year(published)
    {
        entry.fields.insert("year".to_string(), year);
    }

    let authors: Vec<String> = entry_node
        .descendants()
        .filter(|n| n.has_tag_name("author"))
        .filter_map(|n| {
            n.descendants()
                .find(|c| c.has_tag_name("name"))
                .and_then(|c| c.text())
                .map(|t| t.trim().to_string())
        })
        .collect();
    if !authors.is_empty() {
        entry
            .fields
            .insert("author".to_string(), authors.join(" and "));
    }

    entry.fields.insert("eprint".to_string(), id.to_string());
    entry
        .fields
        .insert("archiveprefix".to_string(), "arXiv".to_string());

    Some(entry)
}

pub fn extract_arxiv_year(published: &str) -> Option<String> {
    let prefix = published.get(..4)?;
    if prefix.chars().all(|c| c.is_ascii_digit()) {
        Some(prefix.to_string())
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_fetcher_build_resilient_client_timeouts() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let client = Fetcher::build_resilient_client();
        assert!(client.is_ok());
    }

    #[test]
    fn test_arxiv_safe_year_slicing() {
        assert_eq!(
            extract_arxiv_year("2023-01-15T00:00:00Z"),
            Some("2023".to_string())
        );
        assert_eq!(extract_arxiv_year(""), None);
        assert_eq!(extract_arxiv_year("20"), None);
        assert_eq!(extract_arxiv_year("abcd"), None);
        // Multibyte at boundary should not panic
        assert_eq!(extract_arxiv_year("🌟23"), None);
        assert_eq!(extract_arxiv_year("12🌟4"), None);
    }

    #[tokio::test]
    async fn test_read_body_limited_rejects_oversized_content_length() {
        use tokio::io::AsyncWriteExt;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buf = [0u8; 1024];
            let _ = tokio::io::AsyncReadExt::read(&mut socket, &mut buf).await;
            let response = "HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\nhello";
            let _ = socket.write_all(response.as_bytes()).await;
        });

        let res = reqwest::get(format!("http://{addr}")).await.unwrap();
        let result = read_body_limited(res, 50).await;
        assert!(result.is_err());
        assert!(result.unwrap_err().to_string().contains("exceeds limit"));
    }

    #[tokio::test]
    async fn test_read_body_limited_rejects_stream_exceeding_limit() {
        use tokio::io::AsyncWriteExt;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buf = [0u8; 1024];
            let _ = tokio::io::AsyncReadExt::read(&mut socket, &mut buf).await;
            // No Content-Length header, streamed raw bytes
            let response =
                "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n123456789012345678901234567890";
            let _ = socket.write_all(response.as_bytes()).await;
        });

        let res = reqwest::get(format!("http://{addr}")).await.unwrap();
        let result = read_body_limited(res, 15).await;
        assert!(result.is_err());
        assert!(result.unwrap_err().to_string().contains("exceeded limit"));
    }

    #[tokio::test]
    async fn test_read_body_limited_success() {
        use tokio::io::AsyncWriteExt;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buf = [0u8; 1024];
            let _ = tokio::io::AsyncReadExt::read(&mut socket, &mut buf).await;
            let response = "HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nhello";
            let _ = socket.write_all(response.as_bytes()).await;
        });

        let res = reqwest::get(format!("http://{addr}")).await.unwrap();
        let result = read_body_limited(res, 50).await;
        assert!(result.is_ok());
        assert_eq!(result.unwrap(), b"hello");
    }

    #[tokio::test]
    async fn test_fetch_doi_rejects_malformed_traversal_doi() {
        // `fetch_doi_with_client` reads the global policy and cache.
        let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
        let client = Fetcher::build_resilient_client().unwrap();
        let result = Fetcher::fetch_doi_with_client(&client, "../../../evil/path").await;
        assert!(result.is_err());
        assert!(
            result
                .unwrap_err()
                .to_string()
                .contains("refusing malformed DOI")
        );

        let result2 =
            Fetcher::fetch_doi_with_client(&client, "10.1234/something?foo=bar#baz").await;
        assert!(result2.is_err());
        assert!(
            result2
                .unwrap_err()
                .to_string()
                .contains("refusing malformed DOI")
        );
    }

    #[test]
    fn test_doi_url_percent_encodes_sici_reserved_characters() {
        let sici = "10.1002/(sici)1097-0258(19980430)17:8<857::aid-sim777>3.0.co;2-e";
        let url = doi_url(sici).unwrap();
        assert!(url.starts_with("https://doi.org/10.1002/"));
        assert!(url.contains("%3C857::aid-sim777%3E"), "got {url}");
        assert!(!url.contains('<') && !url.contains('>'));

        let hashed = doi_url("10.1000/abc#def").unwrap();
        assert!(hashed.ends_with("abc%23def"), "got {hashed}");
        assert!(doi_url("10.1000/abc def").is_err());
    }

    fn unroutable_client() -> Client {
        Client::builder()
            .timeout(std::time::Duration::from_millis(1))
            .connect_timeout(std::time::Duration::from_millis(1))
            .build()
            .unwrap()
    }

    #[tokio::test]
    async fn test_fetch_doi_cached_serves_seeded_cache_without_network() {
        let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
        let cache = crate::http_cache::HttpCache::in_memory().unwrap();
        let url = doi_url("10.1000/182").unwrap();
        let body = "@article{seeded, title={Seeded From Cache}, author={Cache, A.}}";
        cache
            .set(
                &crate::http_cache::request_key(&url, "doi", Some("application/x-bibtex")),
                "doi",
                200,
                body.as_bytes(),
            )
            .unwrap();

        let policy = crate::transport::RequestPolicy::default()
            .with_no_cache(false)
            .with_refresh_cache(false);
        let res =
            Fetcher::fetch_doi_cached(&unroutable_client(), "10.1000/182", &cache, Some(policy))
                .await
                .unwrap();
        let entry = res.expect("cached DOI body must be served");
        assert_eq!(
            entry.fields.get("title").map(|s| s.as_str()),
            Some("Seeded From Cache")
        );
    }

    #[tokio::test]
    async fn test_fetch_doi_offline_policy_errors_without_connecting() {
        let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
        let cache = crate::http_cache::HttpCache::in_memory().unwrap();
        let started = std::time::Instant::now();
        let res = Fetcher::fetch_doi_cached(
            &unroutable_client(),
            "10.1000/182",
            &cache,
            Some(crate::transport::RequestPolicy::offline()),
        )
        .await;
        assert!(started.elapsed() < std::time::Duration::from_secs(2));
        let err = res.expect_err("offline lookup must not be reported as a definitive 404");
        assert!(err.to_string().contains("offline"), "got {err:#}");
    }

    #[tokio::test]
    async fn test_fetch_doi_with_client_honours_global_offline_flag() {
        let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
        let _policy_guard = crate::transport::TestGlobalPolicyGuard::set_offline(true);
        let res =
            Fetcher::fetch_doi_with_client(&unroutable_client(), "10.1000/dider-offline-probe")
                .await;
        match res {
            Ok(None) | Err(_) => {}
            Ok(Some(_)) => panic!("offline mode must never resolve a DOI from the network"),
        }
    }
}
