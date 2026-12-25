use crate::models::BibEntry;

use crate::fetcher::Fetcher;
use crate::key_generator::KeyGenerator;
use crate::shortcut_registry::ShortcutRegistry;

use anyhow::Context;
use regex::Regex;
use std::sync::LazyLock;

static DOI_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^10\.\d{4,9}/[-._;()/:\w]+$").unwrap());
static ARXIV_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)arxiv\.org/(?:abs|pdf)/([0-9]{4}\.[0-9]{4,5}|[a-z-]+(?:\.[a-z]{2})?/[0-9]{7})(?:v[0-9]+)?")
        .unwrap()
});
static ARXIV2_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)^(?:arXiv:\s*)?([0-9]{4}\.[0-9]{4,5}|[a-z-]+(?:\.[a-z]{2})?/[0-9]{7})(?:v[0-9]+)?$",
    )
    .unwrap()
});
static DBLP_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(journals|conf)/[a-zA-Z0-9_]+/[a-zA-Z0-9_]+$").unwrap());

pub struct Importer;

impl Importer {
    pub async fn import(
        source: &str,
        _shortcuts: &ShortcutRegistry,
    ) -> anyhow::Result<Option<BibEntry>> {
        let Some(mut entry) = Self::resolve_source(source).await? else {
            return Ok(None);
        };

        // In full parity, we would call Normalizer::normalize(&mut entry, shortcuts);

        let new_key = KeyGenerator::generate(&entry);
        entry.key = new_key;
        Ok(Some(entry))
    }

    pub async fn import_entry(source: &str) -> anyhow::Result<Option<BibEntry>> {
        let shortcuts = ShortcutRegistry::load(None);
        Self::import(source, &shortcuts).await
    }

    async fn resolve_source(source: &str) -> anyhow::Result<Option<BibEntry>> {
        let source = source.trim();
        if source.is_empty() {
            return Ok(None);
        }

        let cleaned_doi = crate::matcher::Matcher::clean_doi(source);
        if DOI_RE.is_match(&cleaned_doi) || crate::matcher::DOI_OK.is_match(&cleaned_doi) {
            return Fetcher::fetch_doi(&cleaned_doi).await;
        }

        if let Some(caps) = ARXIV_RE.captures(source) {
            let id = &caps[1];
            if let Ok(Some(e)) = Fetcher::fetch_doi(&format!("10.48550/arXiv.{}", id)).await {
                return Ok(Some(e));
            }
            return Fetcher::fetch_arxiv(id).await;
        }

        if let Some(caps) = ARXIV2_RE.captures(source) {
            let id = &caps[1];
            if let Ok(Some(e)) = Fetcher::fetch_doi(&format!("10.48550/arXiv.{}", id)).await {
                return Ok(Some(e));
            }
            return Fetcher::fetch_arxiv(id).await;
        }

        if DBLP_RE.is_match(source) {
            return Fetcher::fetch_dblp(source).await;
        }

        if let Some(zbl_id) = crate::resolvers::zbmath::ZbMathResolver::normalize_id(source) {
            let is_explicit = source.to_lowercase().starts_with("zbl")
                || source.to_lowercase().starts_with("zbmath")
                || source.contains("zbmath.org");
            let res = Fetcher::fetch_zbmath(&zbl_id).await;
            if is_explicit {
                return res;
            }
            if let Ok(Some(e)) = res {
                return Ok(Some(e));
            }
        }

        // Title search via Crossref API
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(15))
            .connect_timeout(std::time::Duration::from_secs(10))
            .user_agent(crate::transport::DEFAULT_USER_AGENT)
            .build()?;

        Self::search_crossref_title(&client, source).await
    }

    pub(crate) fn build_crossref_title_url(title: &str) -> String {
        let encoded_source = crate::resolvers::url_encode(title);
        format!(
            "https://api.crossref.org/works?query.title={}&rows=1",
            encoded_source
        )
    }

    async fn search_crossref_title(
        client: &reqwest::Client,
        title: &str,
    ) -> anyhow::Result<Option<BibEntry>> {
        let full_url = Self::build_crossref_title_url(title);
        let key = crate::http_cache::request_key(&full_url, "crossref", None);
        let policy = crate::transport::current_policy();
        if policy.should_read_cache()
            && let Some(cached) = crate::http_cache::global_cache().get(&key)
        {
            return Self::parse_crossref_json_bytes(&cached.body, client).await;
        }
        if !policy.can_request_online() {
            anyhow::bail!("offline: Crossref title query for {title:?} is not in the local cache");
        }
        let res =
            client.get(&full_url).send().await.with_context(|| {
                format!("network request failed for Crossref title query: {title}")
            })?;

        Self::handle_crossref_response(res, title, client).await
    }

    async fn handle_crossref_response(
        res: reqwest::Response,
        title: &str,
        client: &reqwest::Client,
    ) -> anyhow::Result<Option<BibEntry>> {
        let full_url = Self::build_crossref_title_url(title);
        match res.status() {
            s if s.is_success() => {
                let bytes = crate::fetcher::read_body_limited(
                    res,
                    crate::fetcher::MAX_FETCH_RESPONSE_BYTES,
                )
                .await?;
                if crate::transport::current_policy().should_write_cache() {
                    let key = crate::http_cache::request_key(&full_url, "crossref", None);
                    let _ = crate::http_cache::global_cache().set(&key, "crossref", 200, &bytes);
                }
                Self::parse_crossref_json_bytes(&bytes, client).await
            }
            reqwest::StatusCode::NOT_FOUND => Ok(None),
            reqwest::StatusCode::TOO_MANY_REQUESTS => {
                anyhow::bail!(
                    "HTTP 429 Too Many Requests: rate limited by Crossref for query: {title}"
                )
            }
            s if s.is_server_error() => {
                anyhow::bail!("HTTP {s} upstream server error from Crossref for query: {title}")
            }
            s => anyhow::bail!("Crossref query failed with HTTP status {s} for title: {title}"),
        }
    }

    async fn parse_crossref_json_bytes(
        bytes: &[u8],
        client: &reqwest::Client,
    ) -> anyhow::Result<Option<BibEntry>> {
        let json: serde_json::Value = serde_json::from_slice(bytes)?;
        if let Some(items) = json
            .get("message")
            .and_then(|m| m.get("items"))
            .and_then(|i| i.as_array())
            && let Some(first_item) = items.first()
            && let Some(doi) = first_item.get("DOI").and_then(|d| d.as_str())
        {
            return Fetcher::fetch_doi_with_client(client, doi).await;
        }
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_importer_empty_source_returns_none() {
        let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
        let shortcuts = ShortcutRegistry::default();
        let result = Importer::import("   ", &shortcuts).await;
        assert!(result.is_ok());
        assert!(result.unwrap().is_none());
    }

    #[tokio::test]
    async fn test_importer_import_entry_empty_returns_none() {
        let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
        let result = Importer::import_entry("   ").await;
        assert!(result.is_ok());
        assert!(result.unwrap().is_none());
    }

    #[test]
    fn test_importer_build_crossref_url_encodes_reserved_characters() {
        let url =
            Importer::build_crossref_title_url("Systems & Network Security: What / Why? #1 = 100%");
        assert!(url.contains("query.title=Systems%20%26%20Network%20Security%3A%20What%20%2F%20Why%3F%20%231%20%3D%20100%25&rows=1"));
        assert!(!url.contains("&Network"));
        assert!(!url.contains("/Why"));
        assert!(!url.contains("#1"));
    }

    #[tokio::test]
    async fn test_importer_search_crossref_bounded_body() {
        use tokio::io::AsyncWriteExt;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buf = [0u8; 1024];
            let _ = tokio::io::AsyncReadExt::read(&mut socket, &mut buf).await;
            // Over-sized Content-Length header
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                crate::fetcher::MAX_FETCH_RESPONSE_BYTES + 1024
            );
            let _ = socket.write_all(response.as_bytes()).await;
        });

        let client = reqwest::Client::new();
        let res = client.get(format!("http://{addr}")).send().await.unwrap();
        let result =
            crate::fetcher::read_body_limited(res, crate::fetcher::MAX_FETCH_RESPONSE_BYTES).await;
        assert!(result.is_err());
        assert!(result.unwrap_err().to_string().contains("exceeds limit"));
    }

    #[tokio::test]
    async fn test_importer_search_crossref_status_differentiation() {
        let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
        use tokio::io::AsyncWriteExt;

        // 1. Test 429 Too Many Requests produces error
        let listener_429 = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr_429 = listener_429.local_addr().unwrap();
        tokio::spawn(async move {
            let (mut socket, _) = listener_429.accept().await.unwrap();
            let mut buf = [0u8; 1024];
            let _ = tokio::io::AsyncReadExt::read(&mut socket, &mut buf).await;
            let response =
                "HTTP/1.1 429 Too Many Requests\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
            let _ = socket.write_all(response.as_bytes()).await;
        });

        let client = reqwest::Client::new();
        let res_429 = client
            .get(format!("http://{addr_429}"))
            .send()
            .await
            .unwrap();
        let err_429 = Importer::handle_crossref_response(res_429, "Test Paper", &client).await;
        assert!(err_429.is_err());
        assert!(
            err_429
                .unwrap_err()
                .to_string()
                .contains("HTTP 429 Too Many Requests")
        );

        // 2. Test 404 Not Found returns Ok(None)
        let listener_404 = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr_404 = listener_404.local_addr().unwrap();
        tokio::spawn(async move {
            let (mut socket, _) = listener_404.accept().await.unwrap();
            let mut buf = [0u8; 1024];
            let _ = tokio::io::AsyncReadExt::read(&mut socket, &mut buf).await;
            let response =
                "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
            let _ = socket.write_all(response.as_bytes()).await;
        });
        let res_404 = client
            .get(format!("http://{addr_404}"))
            .send()
            .await
            .unwrap();
        let ok_404 = Importer::handle_crossref_response(res_404, "Test Paper", &client).await;
        assert!(ok_404.is_ok());
        assert!(ok_404.unwrap().is_none());
    }

    fn unroutable_client() -> reqwest::Client {
        reqwest::Client::builder()
            .timeout(std::time::Duration::from_millis(50))
            .connect_timeout(std::time::Duration::from_millis(50))
            .build()
            .unwrap()
    }

    #[tokio::test]
    async fn test_importer_offline_cache_miss_errors_without_network() {
        // Regression: the title search read the cache but then went to
        // the network even with offline switched on.
        let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
        let _policy = crate::transport::TestGlobalPolicyGuard::set_offline(true);
        let result = Importer::search_crossref_title(
            &unroutable_client(),
            "An Offline Cache Miss Title 9f3b2a",
        )
        .await;
        let err = result.expect_err("an offline miss must not touch the network");
        assert!(err.to_string().contains("offline"), "got {err:#}");
    }

    #[tokio::test]
    async fn test_importer_title_search_serves_cache_and_no_cache_bypasses() {
        let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
        let title = "A Cached Title Search 7c1d9e";
        let url = Importer::build_crossref_title_url(title);
        let key = crate::http_cache::request_key(&url, "crossref", None);
        crate::http_cache::global_cache()
            .set(&key, "crossref", 200, br#"{"message":{"items":[]}}"#)
            .unwrap();

        // Offline + cache enabled: the seeded answer is served. The
        // snapshot policy is pinned explicitly: whatever the ambient
        // config says, this phase is offline with cache reads on.
        let offline = crate::transport::TestGlobalPolicyGuard::set_offline(true);
        crate::transport::set_global_no_cache(false);
        crate::transport::set_global_refresh_cache(false);
        let hit = Importer::search_crossref_title(&unroutable_client(), title)
            .await
            .expect("cached empty result");
        assert!(
            hit.is_none(),
            "the cached empty item list parses to no entry"
        );
        drop(offline);

        // Offline + --no-cache: the same entry must be bypassed, so the
        // lookup reports the offline miss instead of the cached answer.
        let offline = crate::transport::TestGlobalPolicyGuard::set_offline(true);
        crate::transport::set_global_refresh_cache(false);
        let bypass = crate::transport::TestGlobalPolicyGuard::set_no_cache(true);
        let miss = Importer::search_crossref_title(&unroutable_client(), title).await;
        drop(bypass);
        drop(offline);
        let err = miss.expect_err("--no-cache must bypass the seeded entry");
        assert!(err.to_string().contains("offline"), "got {err:#}");
    }

    #[test]
    fn test_importer_doi_url_recognition() {
        let cases = [
            "10.1007/BF02187823",
            "https://doi.org/10.1007/BF02187823",
            "http://dx.doi.org/10.1007/BF02187823",
            "doi:10.1007/BF02187823",
        ];
        for case in cases {
            let cleaned = crate::matcher::Matcher::clean_doi(case);
            assert!(
                DOI_RE.is_match(&cleaned) || crate::matcher::DOI_OK.is_match(&cleaned),
                "Failed to recognize DOI: {case} -> {cleaned}"
            );
        }
    }

    #[test]
    fn test_importer_arxiv_subcategory_recognition() {
        for url in [
            "https://arxiv.org/abs/math.GT/0309136",
            "https://arxiv.org/pdf/cs.DS/0102003v2",
        ] {
            assert!(ARXIV_RE.is_match(url), "ARXIV_RE missed {url}");
        }
        for id in [
            "arXiv:math.GT/0309136",
            "cs.DS/0102003v2",
            "2001.01234v1",
            "hep-th/9901001",
        ] {
            assert!(ARXIV2_RE.is_match(id), "ARXIV2_RE missed {id}");
        }
    }
}
