use crate::models::BibDatabase;
use anyhow::Context;
use colored::*;
use reqwest::Client;
use reqwest::dns::{Name, Resolve, Resolving};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use tokio::time::Duration;

pub(crate) fn check_ip_safety(ip: std::net::IpAddr, host: &str) -> anyhow::Result<()> {
    use std::net::IpAddr;
    let ip = ip.to_canonical();
    let is_forbidden = ip.is_loopback()
        || ip.is_unspecified()
        || ip.is_multicast()
        || matches!(ip, IpAddr::V4(v4) if v4.is_private() || v4.is_link_local() || v4.is_broadcast())
        || matches!(ip, IpAddr::V6(v6) if v6.is_unique_local() || v6.is_unicast_link_local())
        || matches!(ip, IpAddr::V6(v6) if v6.to_ipv4().is_some_and(|v4| {
            v4.is_loopback() || v4.is_unspecified() || v4.is_private() || v4.is_link_local() || v4.is_broadcast()
        }));

    if is_forbidden {
        anyhow::bail!("refusing to fetch private/loopback address {ip} for {host}");
    }
    Ok(())
}

pub(crate) fn validate_url_scheme_and_ip(u: &reqwest::Url) -> anyhow::Result<()> {
    anyhow::ensure!(
        matches!(u.scheme(), "http" | "https"),
        "disallowed scheme: {}",
        u.scheme()
    );
    let host = u
        .host_str()
        .ok_or_else(|| anyhow::anyhow!("missing host in URL: {u}"))?;

    let unbracketed = host.trim_start_matches('[').trim_end_matches(']');
    if let Ok(ip) = unbracketed.parse::<std::net::IpAddr>() {
        check_ip_safety(ip, host)?;
    }
    Ok(())
}

pub async fn vet_remote_url(raw: &str) -> anyhow::Result<reqwest::Url> {
    let u = reqwest::Url::parse(raw)?;
    validate_url_scheme_and_ip(&u)?;

    let host = u
        .host_str()
        .ok_or_else(|| anyhow::anyhow!("missing host in URL: {raw}"))?;

    let unbracketed = host.trim_start_matches('[').trim_end_matches(']');
    if unbracketed.parse::<std::net::IpAddr>().is_ok() {
        return Ok(u);
    }

    let port = u.port_or_known_default().unwrap_or(443);
    let addrs: Vec<_> = tokio::net::lookup_host((host, port)).await?.collect();
    anyhow::ensure!(!addrs.is_empty(), "no addresses resolved for host {host}");
    for addr in addrs {
        check_ip_safety(addr.ip(), host)?;
    }
    Ok(u)
}

#[derive(Debug, Clone, Copy)]
pub struct VettingResolver;

impl Resolve for VettingResolver {
    fn resolve(&self, name: Name) -> Resolving {
        Box::pin(async move {
            let addrs: Vec<_> = tokio::net::lookup_host((name.as_str(), 0)).await?.collect();
            if addrs.is_empty() {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::NotFound,
                    format!("no addresses found for host {}", name.as_str()),
                )
                .into());
            }
            for a in &addrs {
                check_ip_safety(a.ip(), name.as_str())
                    .map_err(|e| std::io::Error::other(e.to_string()))?;
            }
            Ok(Box::new(addrs.into_iter())
                as Box<dyn Iterator<Item = std::net::SocketAddr> + Send>)
        })
    }
}

/// Bytes of the response searched for the `%PDF-` header. The PDF spec lets
/// the header appear anywhere in the first 1024 bytes.
const PDF_HEADER_WINDOW: usize = 1024;

/// True when `head` (the first bytes of a payload) carries a PDF header.
/// Landing pages, paywalls and error documents are rejected.
pub(crate) fn looks_like_pdf(head: &[u8]) -> bool {
    let window = &head[..head.len().min(PDF_HEADER_WINDOW)];
    window.windows(5).any(|w| w == b"%PDF-")
}

static ARXIV_ID_RE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
    regex::Regex::new(r"(?i)^(?:arxiv:)?([0-9]{4}\.[0-9]{4,5}(?:v[0-9]+)?|[a-z-]+(?:\.[a-z]{2})?/[0-9]{7}(?:v[0-9]+)?)$")
        .unwrap()
});

static ARXIV_URL_RE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
    regex::Regex::new(r"(?i)arxiv\.org/(?:abs|pdf)/([0-9]{4}\.[0-9]{4,5}(?:v[0-9]+)?|[a-z-]+(?:\.[a-z]{2})?/[0-9]{7}(?:v[0-9]+)?)")
        .unwrap()
});

/// Direct arXiv PDF link for an entry that identifies an arXiv preprint via
/// `eprint`, an arXiv DOI (10.48550/arXiv.*), or an arxiv.org `url`.
pub(crate) fn arxiv_pdf_url(entry: &crate::models::BibEntry) -> Option<String> {
    let field = |k: &str| entry.fields.get(k).map(|v| v.trim());
    let from_eprint = field("eprint")
        .and_then(|e| ARXIV_ID_RE.captures(e))
        .map(|c| c[1].to_string());
    let from_doi = field("doi")
        .map(crate::matcher::Matcher::clean_doi)
        .and_then(|d| d.strip_prefix("10.48550/arxiv.").map(str::to_string))
        .filter(|id| ARXIV_ID_RE.is_match(id));
    let from_url = field("url")
        .and_then(|u| ARXIV_URL_RE.captures(u))
        .map(|c| c[1].trim_end_matches(".pdf").to_string());
    let id = from_eprint.or(from_doi).or(from_url)?;
    Some(format!("https://arxiv.org/pdf/{id}"))
}

/// True when the URL's path (ignoring query and fragment) names a .pdf file.
pub(crate) fn is_pdf_link(raw: &str) -> bool {
    reqwest::Url::parse(raw.trim()).is_ok_and(|u| u.path().to_ascii_lowercase().ends_with(".pdf"))
}

/// Contact address sent to Unpaywall, which rejects placeholder domains.
/// Reuses the `mailto:` of the shared user agent.
pub(crate) fn unpaywall_contact_email() -> &'static str {
    let ua = crate::transport::DEFAULT_USER_AGENT;
    ua.split_once("mailto:")
        .map_or("", |(_, rest)| rest.trim_end_matches(')').trim())
}

pub struct Downloader;

impl Downloader {
    pub async fn download(
        bib: BibDatabase,
        target_dir: &str,
        threads: usize,
        timeout: u64,
        overwrite: bool,
    ) -> anyhow::Result<()> {
        let concurrency = std::num::NonZeroUsize::new(threads)
            .ok_or_else(|| anyhow::anyhow!("threads must be greater than zero (got 0)"))?;

        Self::check_destination_collisions(&bib)?;

        let dir = Path::new(target_dir);
        if !dir.exists() {
            std::fs::create_dir_all(dir)?;
        }
        let canonical_dir = Arc::new(dir.canonicalize()?);
        let client = Arc::new(Self::build_download_client(timeout)?);

        let limit = concurrency.get();
        let mut join_set = tokio::task::JoinSet::new();
        let total = bib.len();
        let failed_count = Arc::new(AtomicUsize::new(0));
        let mut entries = bib.into_iter();

        for _ in 0..limit {
            if let Some(entry) = entries.next() {
                Self::spawn_download_task(
                    &mut join_set,
                    entry,
                    &canonical_dir,
                    overwrite,
                    &client,
                    &failed_count,
                );
            }
        }

        while let Some(res) = join_set.join_next().await {
            res??;
            if let Some(entry) = entries.next() {
                Self::spawn_download_task(
                    &mut join_set,
                    entry,
                    &canonical_dir,
                    overwrite,
                    &client,
                    &failed_count,
                );
            }
        }

        let failed = failed_count.load(Ordering::Relaxed);
        println!("\nDownload complete: {} total, {} failed", total, failed);
        if failed > 0 {
            anyhow::bail!("failed to download {} out of {} entries", failed, total);
        }

        Ok(())
    }

    fn check_destination_collisions(bib: &BibDatabase) -> anyhow::Result<()> {
        let mut destinations = std::collections::HashSet::new();
        for entry in bib.iter() {
            let stem = crate::fs_utils::purify_citation_key(&entry.key);
            let fs_key = stem.to_lowercase();
            if !destinations.insert(fs_key) {
                anyhow::bail!(
                    "multiple entries map to identical destination '{stem}.pdf' (case-insensitive collision)"
                );
            }
        }
        Ok(())
    }

    fn build_download_client(timeout: u64) -> anyhow::Result<Client> {
        Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(timeout))
            .dns_resolver(Arc::new(VettingResolver))
            .redirect(reqwest::redirect::Policy::custom(|attempt| {
                if attempt.previous().len() >= 10 {
                    attempt.error("too many redirects")
                } else if validate_url_scheme_and_ip(attempt.url()).is_ok() {
                    attempt.follow()
                } else {
                    attempt.stop()
                }
            }))
            .build()
            .map_err(Into::into)
    }

    fn spawn_download_task(
        join_set: &mut tokio::task::JoinSet<anyhow::Result<()>>,
        entry: crate::models::BibEntry,
        dir: &Arc<std::path::PathBuf>,
        overwrite: bool,
        client: &Arc<Client>,
        failed_count: &Arc<AtomicUsize>,
    ) {
        let c = client.clone();
        let d = dir.clone();
        let f = failed_count.clone();
        join_set.spawn(async move {
            if let Err(e) = Self::download_single_entry(&entry, &d, overwrite, &c).await {
                eprintln!("  [{}] {}: {:#}", "FAILED".red(), entry.key, e);
                f.fetch_add(1, Ordering::Relaxed);
            }
            Ok::<(), anyhow::Error>(())
        });
    }

    async fn resolve_unpaywall_pdf(client: &Client, doi: &str) -> Option<String> {
        if !crate::transport::current_policy().can_request_online() {
            return None;
        }
        let mut u = reqwest::Url::parse("https://api.unpaywall.org/v2/").ok()?;
        u.path_segments_mut().ok()?.extend(doi.split('/'));
        u.query_pairs_mut()
            .append_pair("email", unpaywall_contact_email());
        let unpaywall_url = u.to_string();

        match client.get(&unpaywall_url).send().await {
            Ok(res) if res.status().is_success() => {
                if let Ok(bytes) = crate::fetcher::read_body_limited(res, 1024 * 1024).await
                    && let Ok(json) = serde_json::from_slice::<serde_json::Value>(&bytes)
                    && let Some(best) = json.get("best_oa_location").and_then(|v| v.as_object())
                    && let Some(url) = best.get("url_for_pdf").and_then(|v| v.as_str())
                    && vet_remote_url(url).await.is_ok()
                {
                    return Some(url.to_string());
                }
            }
            Ok(res) if res.status() == reqwest::StatusCode::TOO_MANY_REQUESTS => {
                eprintln!("  [WARN] Unpaywall rate limit (HTTP 429) hit for DOI {doi}");
            }
            Ok(res) if res.status().is_server_error() => {
                eprintln!(
                    "  [WARN] Unpaywall upstream server error ({}) for DOI {doi}",
                    res.status()
                );
            }
            Err(e) => {
                eprintln!("  [WARN] Unpaywall network error for DOI {doi}: {e}");
            }
            _ => {}
        }
        None
    }

    async fn resolve_pdf_url(entry: &crate::models::BibEntry, client: &Client) -> Option<String> {
        if let Some(doi) = entry
            .fields
            .get("doi")
            .map(|d| crate::matcher::Matcher::clean_doi(d))
            .filter(|d| crate::matcher::DOI_OK.is_match(d))
        {
            if let Some(url) = Self::resolve_unpaywall_pdf(client, &doi).await {
                return Some(url);
            }
            if let Some(url) =
                crate::resolvers::openalex::OpenAlexResolver::resolve_oa_pdf(client, &doi).await
            {
                return Some(url);
            }
        }

        if let Some(url) = arxiv_pdf_url(entry) {
            return Some(url);
        }

        if let Some(url) = entry.fields.get("url").map(|u| u.trim())
            && is_pdf_link(url)
            && vet_remote_url(url).await.is_ok()
        {
            return Some(url.to_string());
        }

        None
    }

    async fn download_single_entry(
        entry: &crate::models::BibEntry,
        canonical_dir: &Path,
        overwrite: bool,
        client: &Client,
    ) -> anyhow::Result<()> {
        let safe_stem = crate::fs_utils::purify_citation_key(&entry.key);
        let final_path =
            crate::fs_utils::construct_contained_target(canonical_dir, &safe_stem, "pdf")
                .map_err(|e| anyhow::anyhow!("containment verification failed: {e}"))?;

        let Some(replace_existing) = Self::replace_policy(&final_path, overwrite) else {
            println!(
                "  [{}] {} -> {}",
                "EXISTS".yellow(),
                entry.key,
                final_path.display()
            );
            return Ok(());
        };

        let pdf_url = Self::resolve_pdf_url(entry, client)
            .await
            .ok_or_else(|| anyhow::anyhow!("no PDF URL or open-access location found"))?;

        vet_remote_url(&pdf_url)
            .await
            .with_context(|| format!("refusing unsafe PDF URL: {pdf_url}"))?;

        if !crate::transport::current_policy().can_request_online() {
            anyhow::bail!("offline: cannot download PDF from {pdf_url}");
        }

        let res = client
            .get(&pdf_url)
            .send()
            .await
            .with_context(|| format!("failed to request PDF from {pdf_url}"))?;

        if !res.status().is_success() {
            anyhow::bail!(
                "HTTP status {} while downloading from {pdf_url}",
                res.status()
            );
        }

        Self::stream_response_to_file(res, &pdf_url, canonical_dir, &final_path, replace_existing)
            .await
            .with_context(|| format!("failed to write PDF to {}", final_path.display()))?;

        println!(
            "  [{}] {} -> {}",
            "OK".green(),
            entry.key,
            final_path.display()
        );
        Ok(())
    }

    /// Decides what to do with the destination: `None` skips a non-empty
    /// existing file (no --overwrite); `Some(true)` replaces an existing file
    /// (--overwrite, or an empty leftover of an interrupted run);
    /// `Some(false)` creates a new file without clobbering a concurrent writer.
    pub(crate) fn replace_policy(final_path: &Path, overwrite: bool) -> Option<bool> {
        match std::fs::metadata(final_path) {
            Ok(m) if m.len() > 0 && !overwrite => None,
            Ok(_) => Some(true),
            Err(_) => Some(overwrite),
        }
    }

    pub const MAX_PDF_BYTES: usize = 100 * 1024 * 1024; // 100 MB

    pub(crate) async fn stream_response_to_file(
        res: reqwest::Response,
        pdf_url: &str,
        canonical_dir: &Path,
        final_path: &Path,
        overwrite: bool,
    ) -> anyhow::Result<()> {
        Self::stream_response_to_file_with_limit(
            res,
            pdf_url,
            canonical_dir,
            final_path,
            overwrite,
            Self::MAX_PDF_BYTES,
        )
        .await
    }

    pub(crate) async fn stream_response_to_file_with_limit(
        mut res: reqwest::Response,
        pdf_url: &str,
        canonical_dir: &Path,
        final_path: &Path,
        overwrite: bool,
        max_bytes: usize,
    ) -> anyhow::Result<()> {
        use tokio::io::{AsyncWriteExt, BufWriter};
        if let Some(len) = res.content_length()
            && len > max_bytes as u64
        {
            anyhow::bail!(
                "download aborted: Content-Length {len} exceeds limit of {max_bytes} bytes"
            );
        }

        let content_type = res
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("unknown")
            .to_string();

        let temp = tempfile::NamedTempFile::new_in(canonical_dir)?;
        let mut head: Vec<u8> = Vec::with_capacity(PDF_HEADER_WINDOW);
        let std_file = temp.reopen()?;
        let async_file = tokio::fs::File::from_std(std_file);
        let mut writer = BufWriter::with_capacity(128 * 1024, async_file);
        let mut downloaded: usize = 0;

        while let Some(chunk) = res
            .chunk()
            .await
            .with_context(|| format!("failed reading chunk from {pdf_url}"))?
        {
            downloaded = downloaded
                .checked_add(chunk.len())
                .ok_or_else(|| anyhow::anyhow!("download size overflow"))?;
            if downloaded > max_bytes {
                anyhow::bail!("download aborted: payload exceeded limit of {max_bytes} bytes");
            }
            if head.len() < PDF_HEADER_WINDOW {
                let take = (PDF_HEADER_WINDOW - head.len()).min(chunk.len());
                head.extend_from_slice(&chunk[..take]);
            }
            writer.write_all(&chunk).await?;
        }

        anyhow::ensure!(
            looks_like_pdf(&head),
            "response from {pdf_url} is not a PDF (Content-Type: {content_type}); nothing saved"
        );

        writer.flush().await?;
        writer.get_ref().sync_all().await?;
        drop(writer);

        let final_path = final_path.to_owned();
        tokio::task::spawn_blocking(move || {
            crate::fs_utils::persist_temp_file_contained(temp, &final_path, overwrite)
        })
        .await?
    }
}

#[cfg(test)]
#[path = "downloader_tests.rs"]
mod tests;
