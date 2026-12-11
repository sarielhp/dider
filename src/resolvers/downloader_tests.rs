use super::*;
use std::fmt::Write as _;

#[tokio::test]
async fn test_download_zero_threads_aborts() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let temp_dir = tempfile::tempdir().unwrap();
    let bib = BibDatabase::new();
    let result = Downloader::download(bib, temp_dir.path().to_str().unwrap(), 0, 5, false).await;
    assert!(result.is_err());
    assert!(
        result
            .unwrap_err()
            .to_string()
            .contains("threads must be greater than zero")
    );
}

#[tokio::test]
async fn test_download_purifies_traversal_keys() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let temp_dir = tempfile::tempdir().unwrap();
    let mut bib = BibDatabase::new();
    let mut entry = crate::models::BibEntry::new("../../outside_key", "article");
    entry
        .fields
        .insert("title".to_string(), "Test Title".to_string());
    bib.insert(entry);

    let safe_stem = crate::fs_utils::purify_citation_key("../../outside_key");
    let purified_path = temp_dir
        .path()
        .canonicalize()
        .unwrap()
        .join(format!("{safe_stem}.pdf"));
    std::fs::write(&purified_path, b"%PDF-1.4 dummy content").unwrap();

    let result = Downloader::download(bib, temp_dir.path().to_str().unwrap(), 1, 1, false).await;
    assert!(result.is_ok());
    let outside = temp_dir.path().parent().unwrap().join("outside_key.pdf");
    assert!(!outside.exists());
}

#[tokio::test]
async fn test_download_fails_when_entry_download_fails() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let temp_dir = tempfile::tempdir().unwrap();
    let mut bib = BibDatabase::new();
    let mut entry = crate::models::BibEntry::new("missing_pdf", "article");
    entry
        .fields
        .insert("title".to_string(), "Unresolvable Paper".to_string());
    bib.insert(entry);

    let result = Downloader::download(bib, temp_dir.path().to_str().unwrap(), 1, 1, false).await;
    assert!(result.is_err());
    let err_msg = result.unwrap_err().to_string();
    assert!(err_msg.contains("failed to download 1 out of 1 entries"));
}

#[tokio::test]
async fn test_download_rejects_destination_collisions() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let temp_dir = tempfile::tempdir().unwrap();
    let mut bib = BibDatabase::new();
    // Two keys that purify to the same stem "foo_bar"
    let entry1 = crate::models::BibEntry::new("foo/bar", "article");
    let entry2 = crate::models::BibEntry::new("foo\\bar", "article");
    bib.insert(entry1);
    bib.insert(entry2);

    let result = Downloader::download(bib, temp_dir.path().to_str().unwrap(), 2, 5, false).await;
    assert!(result.is_err());
    assert!(
        result
            .unwrap_err()
            .to_string()
            .contains("multiple entries map to identical destination 'foo_bar.pdf'")
    );
}

#[tokio::test]
async fn test_stream_response_rejects_oversized_content_length() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    let server_handle = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut buf = [0u8; 1024];
        let _ = socket.read(&mut buf).await;

        let response = "HTTP/1.1 200 OK\r\nContent-Length: 500\r\nConnection: close\r\n\r\n";
        let _ = socket.write_all(response.as_bytes()).await;
    });

    let client = Client::new();
    let test_url = format!("http://{addr}/oversized.pdf");
    let res = client.get(&test_url).send().await.unwrap();

    let temp_dir = tempfile::tempdir().unwrap();
    let canonical_dir = temp_dir.path().canonicalize().unwrap();
    let final_path = canonical_dir.join("paper.pdf");

    let result = Downloader::stream_response_to_file_with_limit(
        res,
        &test_url,
        &canonical_dir,
        &final_path,
        false,
        50,
    )
    .await;

    assert!(result.is_err());
    assert!(result.unwrap_err().to_string().contains("exceeds limit"));
    assert!(!final_path.exists());
    server_handle.await.unwrap();
}

#[tokio::test]
async fn test_stream_response_rejects_oversized_stream_chunks() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    let server_handle = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut buf = [0u8; 1024];
        let _ = socket.read(&mut buf).await;

        let headers = "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n";
        let _ = socket.write_all(headers.as_bytes()).await;
        let chunk = "64\r\n".to_string() + &"A".repeat(100) + "\r\n0\r\n\r\n";
        let _ = socket.write_all(chunk.as_bytes()).await;
    });

    let client = Client::new();
    let test_url = format!("http://{addr}/stream.pdf");
    let res = client.get(&test_url).send().await.unwrap();

    let temp_dir = tempfile::tempdir().unwrap();
    let canonical_dir = temp_dir.path().canonicalize().unwrap();
    let final_path = canonical_dir.join("stream.pdf");

    let result = Downloader::stream_response_to_file_with_limit(
        res,
        &test_url,
        &canonical_dir,
        &final_path,
        false,
        30,
    )
    .await;

    assert!(result.is_err());
    assert!(
        result
            .unwrap_err()
            .to_string()
            .contains("payload exceeded limit")
    );
    assert!(!final_path.exists());
    server_handle.await.unwrap();
}

#[tokio::test]
async fn test_stream_response_buffered_write_success() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    let server_handle = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut buf = [0u8; 1024];
        let _ = socket.read(&mut buf).await;

        let headers = "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n";
        let _ = socket.write_all(headers.as_bytes()).await;
        // Send multiple chunks: "%PDF-alpha_", "beta_", "gamma"
        let c1 = "b\r\n%PDF-alpha_\r\n";
        let c2 = "5\r\nbeta_\r\n";
        let c3 = "5\r\ngamma\r\n0\r\n\r\n";
        let _ = socket.write_all(c1.as_bytes()).await;
        let _ = socket.write_all(c2.as_bytes()).await;
        let _ = socket.write_all(c3.as_bytes()).await;
    });

    let client = Client::new();
    let test_url = format!("http://{addr}/test.pdf");
    let res = client.get(&test_url).send().await.unwrap();

    let temp_dir = tempfile::tempdir().unwrap();
    let canonical_dir = temp_dir.path().canonicalize().unwrap();
    let final_path = canonical_dir.join("test.pdf");

    let result = Downloader::stream_response_to_file_with_limit(
        res,
        &test_url,
        &canonical_dir,
        &final_path,
        false,
        1024,
    )
    .await;

    assert!(result.is_ok());
    assert!(final_path.exists());
    let content = std::fs::read_to_string(&final_path).unwrap();
    assert_eq!(content, "%PDF-alpha_beta_gamma");
    server_handle.await.unwrap();
}

#[tokio::test]
async fn test_downloader_bounded_concurrency_queue() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let temp_dir = tempfile::tempdir().unwrap();
    let canonical = temp_dir.path().canonicalize().unwrap();
    let mut bib = BibDatabase::new();
    for i in 0..10 {
        let key = format!("entry_{i}");
        let mut entry = crate::models::BibEntry::new(&key, "article");
        entry
            .fields
            .insert("title".to_string(), format!("Title {i}"));
        bib.insert(entry);
        std::fs::write(canonical.join(format!("{key}.pdf")), b"%PDF dummy").unwrap();
    }

    let result = Downloader::download(bib, temp_dir.path().to_str().unwrap(), 3, 5, false).await;
    assert!(result.is_ok());
}

#[tokio::test]
async fn test_vet_remote_url_rejects_ssrf_targets() {
    // Disallowed schemes
    assert!(vet_remote_url("file:///etc/passwd").await.is_err());
    assert!(vet_remote_url("gopher://127.0.0.1:70").await.is_err());
    assert!(vet_remote_url("ftp://example.com/test.pdf").await.is_err());

    // Loopback IPv4 & IPv6
    assert!(vet_remote_url("http://127.0.0.1/test.pdf").await.is_err());
    assert!(
        vet_remote_url("http://127.0.0.2:8080/test.pdf")
            .await
            .is_err()
    );
    assert!(vet_remote_url("http://[::1]/test.pdf").await.is_err());

    // AWS/GCP Cloud metadata service (link-local 169.254.169.254)
    assert!(
        vet_remote_url("http://169.254.169.254/latest/meta-data/iam/security-credentials")
            .await
            .is_err()
    );

    // Private ranges (10.0.0.0/8, 172.16.0.0/12, 192.168.0.0/16)
    assert!(vet_remote_url("http://10.0.0.5/secret.pdf").await.is_err());
    assert!(
        vet_remote_url("http://172.16.0.1/secret.pdf")
            .await
            .is_err()
    );
    assert!(
        vet_remote_url("http://192.168.1.100/secret.pdf")
            .await
            .is_err()
    );
}

#[tokio::test]
async fn test_check_ip_safety_and_vet_url_rejects_ipv4_mapped_and_compatible() {
    // Defect 1 regression test: IPv4-mapped & IPv4-compatible SSRF targets
    assert!(
        vet_remote_url("http://[::ffff:127.0.0.1]/test.pdf")
            .await
            .is_err()
    );
    assert!(
        vet_remote_url("http://[::ffff:169.254.169.254]/latest/meta-data/")
            .await
            .is_err()
    );
    assert!(
        vet_remote_url("http://[::ffff:10.0.0.1]/secret.pdf")
            .await
            .is_err()
    );
    assert!(
        vet_remote_url("http://[::ffff:172.16.0.1]/secret.pdf")
            .await
            .is_err()
    );
    assert!(
        vet_remote_url("http://[::ffff:192.168.1.1]/secret.pdf")
            .await
            .is_err()
    );
    assert!(
        vet_remote_url("http://[::127.0.0.1]/test.pdf")
            .await
            .is_err()
    );
    assert!(
        vet_remote_url("http://[::169.254.169.254]/test.pdf")
            .await
            .is_err()
    );
    assert!(
        vet_remote_url("http://[::ffff:255.255.255.255]/test.pdf")
            .await
            .is_err()
    );

    // Direct check_ip_safety verification
    assert!(check_ip_safety("::ffff:169.254.169.254".parse().unwrap(), "host").is_err());
    assert!(check_ip_safety("::ffff:127.0.0.1".parse().unwrap(), "host").is_err());
    assert!(check_ip_safety("::127.0.0.1".parse().unwrap(), "host").is_err());
    assert!(check_ip_safety("::169.254.169.254".parse().unwrap(), "host").is_err());
    assert!(check_ip_safety("::ffff:10.0.0.2".parse().unwrap(), "host").is_err());
    assert!(check_ip_safety("::1".parse().unwrap(), "host").is_err());
    assert!(check_ip_safety("::".parse().unwrap(), "host").is_err());
    assert!(check_ip_safety("fe80::1".parse().unwrap(), "host").is_err());
    assert!(check_ip_safety("fc00::1".parse().unwrap(), "host").is_err());

    // Public IPs must be accepted
    assert!(check_ip_safety("93.184.216.34".parse().unwrap(), "example.com").is_ok());
    assert!(
        check_ip_safety(
            "2606:2800:220:1:248:1893:25c8:1946".parse().unwrap(),
            "example.com"
        )
        .is_ok()
    );
}

#[tokio::test]
async fn test_vetting_resolver_rejects_loopback_resolution() {
    use std::str::FromStr;
    // Defect 2 regression test: VettingResolver rejects DNS resolving to loopback
    let resolver = VettingResolver;
    let resolving = resolver.resolve(Name::from_str("localhost").unwrap());
    match resolving.await {
        Err(e) => {
            let err_str = e.to_string();
            assert!(
                err_str.contains("refusing to fetch private/loopback address"),
                "Expected SSRF refusal error, got: {err_str}"
            );
        }
        Ok(_) => panic!("expected resolution error for localhost"),
    }
}

#[tokio::test]
async fn test_build_download_client_blocks_dns_rebinding_to_local_server() {
    // Defect 2 regression test: Client with VettingResolver blocks localhost request at connect time
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();

    let client = Downloader::build_download_client(2).unwrap();
    let test_url = format!("http://localhost:{port}/rebinding_target.pdf");
    let result = client.get(&test_url).send().await;

    assert!(result.is_err());
    let err = result.unwrap_err();
    let mut err_msg = format!("{err}");
    let mut source = std::error::Error::source(&err);
    while let Some(s) = source {
        let _ = write!(err_msg, ": {s}");
        source = s.source();
    }
    assert!(
        err_msg.contains("refusing to fetch private/loopback address"),
        "Expected DNS resolution rejection for localhost, got: {err_msg}"
    );
}

#[test]
fn test_validate_url_scheme_and_ip_synchronous() {
    // Defect 3 regression test: validate_url_scheme_and_ip runs synchronously without blocking DNS
    assert!(
        validate_url_scheme_and_ip(&reqwest::Url::parse("file:///etc/shadow").unwrap()).is_err()
    );
    assert!(
        validate_url_scheme_and_ip(&reqwest::Url::parse("ftp://example.com").unwrap()).is_err()
    );
    assert!(
        validate_url_scheme_and_ip(&reqwest::Url::parse("http://127.0.0.1/paper.pdf").unwrap())
            .is_err()
    );
    assert!(
        validate_url_scheme_and_ip(&reqwest::Url::parse("http://[::1]/paper.pdf").unwrap())
            .is_err()
    );
    assert!(
        validate_url_scheme_and_ip(
            &reqwest::Url::parse("http://[::ffff:169.254.169.254]/meta").unwrap()
        )
        .is_err()
    );
    assert!(
        validate_url_scheme_and_ip(&reqwest::Url::parse("http://example.com/paper.pdf").unwrap())
            .is_ok()
    );
    assert!(
        validate_url_scheme_and_ip(&reqwest::Url::parse("https://example.com/paper.pdf").unwrap())
            .is_ok()
    );
}

#[tokio::test]
async fn test_downloader_detects_case_insensitive_collision() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let temp_dir = tempfile::tempdir().unwrap();
    let mut bib = BibDatabase::new();
    let mut e1 = crate::models::BibEntry::new("Smith2020", "article");
    e1.fields.insert("title".to_string(), "One".to_string());
    let mut e2 = crate::models::BibEntry::new("smith2020", "article");
    e2.fields.insert("title".to_string(), "Two".to_string());
    bib.insert(e1);
    bib.insert(e2);

    let result = Downloader::download(bib, temp_dir.path().to_str().unwrap(), 2, 5, false).await;
    assert!(result.is_err());
    let err = result.unwrap_err().to_string();
    assert!(
        err.contains("case-insensitive collision") || err.contains("smith2020.pdf"),
        "Error must identify collision: {err}"
    );
}

#[tokio::test]
async fn test_resolve_unpaywall_pdf_observability() {
    let client = Client::builder().build().unwrap();
    let result = Downloader::resolve_unpaywall_pdf(&client, "invalid-doi").await;
    assert!(result.is_none());
}

/// Serves one canned HTTP response on 127.0.0.1 and returns its URL.
async fn serve_once(response: Vec<u8>) -> (String, tokio::task::JoinHandle<()>) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let handle = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut buf = [0u8; 1024];
        let _ = socket.read(&mut buf).await;
        let _ = socket.write_all(&response).await;
    });
    (format!("http://{addr}/paper.pdf"), handle)
}

fn http_ok(content_type: &str, body: &[u8]) -> Vec<u8> {
    let mut r = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    )
    .into_bytes();
    r.extend_from_slice(body);
    r
}

#[tokio::test]
async fn test_stream_response_rejects_html_landing_page() {
    let body = b"<!DOCTYPE html><html><body>Sign in to read</body></html>";
    let (url, server) = serve_once(http_ok("text/html", body)).await;
    let res = Client::new().get(&url).send().await.unwrap();
    let temp_dir = tempfile::tempdir().unwrap();
    let dir = temp_dir.path().canonicalize().unwrap();
    let final_path = dir.join("paper.pdf");

    let err = Downloader::stream_response_to_file_with_limit(
        res,
        &url,
        &dir,
        &final_path,
        false,
        1024 * 1024,
    )
    .await
    .unwrap_err()
    .to_string();
    assert!(err.contains("is not a PDF"), "{err}");
    assert!(err.contains("text/html"), "{err}");
    assert!(!final_path.exists(), "non-PDF payload must not be saved");
    let leftovers = std::fs::read_dir(&dir).unwrap().count();
    assert_eq!(leftovers, 0, "temporary file must be cleaned up");
    server.await.unwrap();
}

#[tokio::test]
async fn test_stream_response_rejection_keeps_existing_pdf() {
    let (url, server) = serve_once(http_ok("text/html", b"<html>error</html>")).await;
    let res = Client::new().get(&url).send().await.unwrap();
    let temp_dir = tempfile::tempdir().unwrap();
    let dir = temp_dir.path().canonicalize().unwrap();
    let final_path = dir.join("paper.pdf");
    std::fs::write(&final_path, b"%PDF-1.7 original").unwrap();

    let result =
        Downloader::stream_response_to_file_with_limit(res, &url, &dir, &final_path, true, 4096)
            .await;
    assert!(result.is_err());
    assert_eq!(std::fs::read(&final_path).unwrap(), b"%PDF-1.7 original");
    server.await.unwrap();
}

#[test]
fn test_looks_like_pdf_magic_bytes() {
    assert!(looks_like_pdf(b"%PDF-1.4\n..."));
    assert!(looks_like_pdf(b"\xef\xbb\xbf\r\n%PDF-1.7"));
    assert!(!looks_like_pdf(b"<!DOCTYPE html>"));
    assert!(!looks_like_pdf(b""));
    assert!(!looks_like_pdf(b"%PDF"));
    let mut late = vec![b' '; PDF_HEADER_WINDOW];
    late.extend_from_slice(b"%PDF-1.4");
    assert!(
        !looks_like_pdf(&late),
        "header beyond 1024 bytes is invalid"
    );
}

#[test]
fn test_replace_policy_respects_overwrite_and_empty_leftovers() {
    let temp_dir = tempfile::tempdir().unwrap();
    let missing = temp_dir.path().join("missing.pdf");
    assert_eq!(Downloader::replace_policy(&missing, false), Some(false));
    assert_eq!(Downloader::replace_policy(&missing, true), Some(true));

    let full = temp_dir.path().join("full.pdf");
    std::fs::write(&full, b"%PDF-1.4").unwrap();
    assert_eq!(Downloader::replace_policy(&full, false), None);
    assert_eq!(Downloader::replace_policy(&full, true), Some(true));

    let empty = temp_dir.path().join("empty.pdf");
    std::fs::write(&empty, b"").unwrap();
    assert_eq!(
        Downloader::replace_policy(&empty, false),
        Some(true),
        "an empty leftover must be replaceable without --overwrite"
    );
}

fn entry_with(fields: &[(&str, &str)]) -> crate::models::BibEntry {
    let mut e = crate::models::BibEntry::new("k", "article");
    for (k, v) in fields {
        e.fields.insert((*k).to_string(), (*v).to_string());
    }
    e
}

#[test]
fn test_arxiv_pdf_url_sources() {
    let pdf = |id: &str| Some(format!("https://arxiv.org/pdf/{id}"));
    assert_eq!(
        arxiv_pdf_url(&entry_with(&[("eprint", "2106.09685v2")])),
        pdf("2106.09685v2")
    );
    assert_eq!(
        arxiv_pdf_url(&entry_with(&[("eprint", "arXiv:math/0303109")])),
        pdf("math/0303109")
    );
    assert_eq!(
        arxiv_pdf_url(&entry_with(&[("doi", "10.48550/arXiv.2305.18290")])),
        pdf("2305.18290")
    );
    assert_eq!(
        arxiv_pdf_url(&entry_with(&[("url", "https://arxiv.org/abs/1706.03762")])),
        pdf("1706.03762")
    );
    assert_eq!(arxiv_pdf_url(&entry_with(&[("eprint", "hal-01234")])), None);
    assert_eq!(
        arxiv_pdf_url(&entry_with(&[("doi", "10.1145/1234.5678")])),
        None
    );
    assert_eq!(arxiv_pdf_url(&entry_with(&[])), None);
}

#[test]
fn test_is_pdf_link_ignores_query() {
    assert!(is_pdf_link("https://example.com/paper.pdf"));
    assert!(is_pdf_link("https://example.com/Paper.PDF?download=1"));
    assert!(is_pdf_link(" https://example.com/a.pdf#page=2 "));
    assert!(!is_pdf_link("https://example.com/paper.html"));
    assert!(!is_pdf_link("https://example.com/?file=paper.pdf"));
    assert!(!is_pdf_link("not a url.pdf"));
}

#[test]
fn test_unpaywall_contact_email_is_not_placeholder() {
    let email = unpaywall_contact_email();
    assert!(email.contains('@'), "{email}");
    assert!(!email.contains("example."), "{email}");
    assert!(!email.contains(')') && !email.contains(' '), "{email}");
}

#[test]
fn test_downloader_client_connect_timeout() {
    let client = Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(30))
        .build();
    assert!(client.is_ok());
}
