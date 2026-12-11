//! Shared, coalescing cache of doi.org lookups.

use crate::matcher::Matcher;
use crate::models::BibEntry;
use reqwest::Client;
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::{Mutex, OnceCell};

/// Outcome of a DOI resolution against doi.org. Only `NotFound` is a
/// definitive answer (HTTP 404); `Unreachable` covers offline mode, timeouts,
/// rate limiting and upstream errors and must never be treated as evidence
/// that the DOI is fabricated.
#[derive(Debug, Clone)]
pub enum DoiLookup {
    Found(BibEntry),
    NotFound,
    Unreachable,
    Malformed,
}

impl DoiLookup {
    pub fn into_found(self) -> Option<BibEntry> {
        match self {
            DoiLookup::Found(entry) => Some(entry),
            _ => None,
        }
    }
}

type CacheCell = Arc<OnceCell<Option<BibEntry>>>;

#[derive(Clone, Default)]
pub struct DoiCache {
    entries: Arc<Mutex<HashMap<String, CacheCell>>>,
}

impl DoiCache {
    pub fn new() -> Self {
        Self::default()
    }

    pub async fn get_or_fetch(&self, client: &Client, doi: &str) -> Option<BibEntry> {
        self.lookup(client, doi).await.into_found()
    }

    pub async fn lookup(&self, client: &Client, doi: &str) -> DoiLookup {
        let clean = Matcher::clean_doi(doi);
        if clean.is_empty() || !crate::matcher::DOI_OK.is_match(&clean) {
            return DoiLookup::Malformed;
        }

        let cell = {
            let mut map = self.entries.lock().await;
            map.entry(clean.clone())
                .or_insert_with(|| Arc::new(OnceCell::new()))
                .clone()
        };

        let result = cell
            .get_or_try_init(|| async {
                crate::fetcher::Fetcher::fetch_doi_with_client(client, &clean).await
            })
            .await;

        match result {
            Ok(Some(entry)) => DoiLookup::Found(entry.clone()),
            Ok(None) => DoiLookup::NotFound,
            Err(e) => {
                eprintln!("  [WARN] Failed to fetch canonical metadata for DOI {clean}: {e:#}");
                let mut map = self.entries.lock().await;
                map.remove(&clean);
                DoiLookup::Unreachable
            }
        }
    }

    /// Pre-seeds a definitive answer (`None` = HTTP 404) for tests, so that
    /// resolution paths can be exercised without network access.
    #[cfg(test)]
    pub(crate) async fn seed(&self, doi: &str, value: Option<BibEntry>) {
        let clean = Matcher::clean_doi(doi);
        let cell = Arc::new(OnceCell::new());
        cell.set(value).expect("fresh cell");
        self.entries.lock().await.insert(clean, cell);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[tokio::test]
    async fn test_doi_cache_coalescing_and_reuse() {
        // Misses go through the global policy/cache (fetch_doi_with_client).
        let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
        let cache = DoiCache::new();
        let client = Client::new();

        assert!(cache.get_or_fetch(&client, "invalid-doi").await.is_none());
        assert!(cache.get_or_fetch(&client, "").await.is_none());

        let test_doi = "10.1000/182";
        let clean = Matcher::clean_doi(test_doi);
        let cell = Arc::new(OnceCell::new());
        let mut sample_entry = BibEntry::new("sample_key", "article");
        sample_entry
            .fields
            .insert("title".to_string(), "Cached DOI Title".to_string());
        cell.set(Some(sample_entry)).unwrap();
        cache.entries.lock().await.insert(clean.clone(), cell);

        let fetched = cache.get_or_fetch(&client, test_doi).await;
        assert!(fetched.is_some());
        assert_eq!(
            fetched.unwrap().fields.get("title").unwrap(),
            "Cached DOI Title"
        );
    }

    #[tokio::test]
    async fn test_doi_cache_eviction_on_transient_error() {
        let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
        let cache = DoiCache::new();
        // Client configured with immediate 1ms timeout so fetch_doi_with_client fails immediately
        let failing_client = Client::builder()
            .timeout(Duration::from_millis(1))
            .build()
            .unwrap();

        let doi = "10.1000/182";
        let clean = Matcher::clean_doi(doi);

        let res = cache.get_or_fetch(&failing_client, doi).await;
        assert!(res.is_none());

        // Invariant: The failed DOI lookup must be evicted from the cache map so future attempts can retry
        assert!(
            !cache.entries.lock().await.contains_key(&clean),
            "Failed DOI lookup must be evicted from cache map so future attempts can retry"
        );
    }
}
