use crate::models::BibEntry;
use crate::resolvers::Candidate;
use reqwest::Client;
use std::sync::{Arc, LazyLock};
use tokio::sync::Mutex;

pub use super::doi_cache::{DoiCache, DoiLookup};

pub const ENRICHED_FIELD: &str = "dider_en";
pub const LEGACY_ENRICHED_FIELD: &str = "dider_enriched";

pub fn is_entry_enriched(entry: &BibEntry) -> bool {
    entry.fields.contains_key(ENRICHED_FIELD) || entry.fields.contains_key(LEGACY_ENRICHED_FIELD)
}

pub fn current_date_stamp() -> String {
    jiff::Zoned::now().strftime("%Y-%m-%d").to_string()
}

/// Strips doi.org / `doi:` prefixes without lowercasing the identifier, so the
/// DOI written back into a `doi` field keeps the registrant's casing. Use
/// `Matcher::clean_doi` (lowercasing) only for comparisons and URLs.
pub fn clean_doi_preserving_case(doi: &str) -> String {
    const PREFIXES: &[&str] = &[
        "https://doi.org/",
        "http://doi.org/",
        "https://dx.doi.org/",
        "http://dx.doi.org/",
        "https://www.doi.org/",
        "http://www.doi.org/",
        "doi.org/",
        "dx.doi.org/",
        "doi:",
    ];
    let mut s = doi.trim();
    let mut stripped = true;
    while stripped {
        stripped = false;
        for prefix in PREFIXES {
            if s.len() >= prefix.len()
                && s.is_char_boundary(prefix.len())
                && s[..prefix.len()].eq_ignore_ascii_case(prefix)
            {
                s = &s[prefix.len()..];
                stripped = true;
            }
        }
    }
    s.trim().to_string()
}

static SHARED_CLIENT: LazyLock<Arc<Client>> =
    LazyLock::new(|| Arc::new(crate::transport::Transport::global().client().clone()));

static SHARED_DOI_CACHE: LazyLock<DoiCache> = LazyLock::new(DoiCache::new);

pub const AUTO_SOURCES: &[&str] = &[
    "dblp",
    "crossref",
    "arxiv",
    "openalex",
    "semanticscholar",
    "zbmath",
];

static AUTO_SOURCES_VEC: LazyLock<Vec<String>> =
    LazyLock::new(|| AUTO_SOURCES.iter().map(|s| s.to_string()).collect());

pub struct Enricher;

#[derive(Default, Debug, Clone, PartialEq, Eq)]
pub struct EnrichmentSummary {
    pub enriched: usize,
    pub skipped: usize,
    pub added_doi: usize,
    pub added_fields: usize,
    pub doi_demoted: usize,
    /// Entries that gained or changed `<field>_alt` alternatives.
    pub alternatives: usize,
}

/// Best candidate so far plus every candidate plausible enough to be
/// recorded as an alternative (see [`super::alternatives`]).
#[derive(Default)]
pub(crate) struct Ranking {
    pub(crate) best: Option<(Candidate, f64)>,
    pub(crate) considered: Vec<(Candidate, f64)>,
}

impl Ranking {
    pub(crate) fn offer(&mut self, candidate: Candidate, score: f64, min_score: f64) {
        if score >= super::alternatives::plausible_floor(min_score) {
            self.considered.push((candidate.clone(), score));
        }
        Enricher::consider_best(&mut self.best, candidate, score, min_score);
    }
}

/// Caller-selected enrichment policy for one entry (or a whole run): which
/// fields may be overwritten, the acceptance threshold, which fallback
/// tiers may run, and whether already-stamped entries are forcefully
/// re-enriched. Grouping these flags keeps call sites from passing a run
/// of easily transposed `bool`s.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EnrichOptions {
    /// Replace existing non-empty fields with candidate values.
    pub overwrite: bool,
    /// Minimum match score for a candidate to be accepted.
    pub min_score: f64,
    /// Tier 2: allow web-search DOI discovery.
    pub web_search: bool,
    /// Tier 3: allow AI DOI discovery.
    pub ai: bool,
    /// Re-enrich already-stamped entries / force a resolution pass.
    pub force_enrich: bool,
}

impl Default for EnrichOptions {
    /// The `dider enrich` defaults: no overwriting, `0.82` minimum score,
    /// and no fallback tiers or forced re-enrichment.
    fn default() -> Self {
        Self {
            overwrite: false,
            min_score: 0.82,
            web_search: false,
            ai: false,
            force_enrich: false,
        }
    }
}

/// Shared, borrowed environment for resolving one entry: the HTTP client,
/// the DOI cache, and the enabled Tier 1 source names. Borrowing avoids
/// cloning the client or the source list per entry; the concurrent pool
/// wraps the same values in `Arc`s (see `SharedEnrichment`) only where
/// they must be moved into worker tasks.
pub(crate) struct EnrichContext<'a> {
    client: &'a Client,
    doi_cache: &'a DoiCache,
    sources: &'a [String],
}

/// Owned environment shared by the enrichment pool's worker tasks. The
/// `Arc`s already existed for spawning; this struct only groups them
/// (plus the run statistics and the config-derived stamping flag) so the
/// pool helpers take one argument instead of seven.
#[derive(Clone)]
struct SharedEnrichment {
    client: Arc<Client>,
    doi_cache: Arc<DoiCache>,
    sources: Arc<Vec<String>>,
    stats: Arc<Mutex<EnrichmentSummary>>,
    /// Stamp enriched entries with `dider_en` (from config).
    mark_enriched: bool,
}

/// Result of checking the entry's declared DOI against doi.org.
#[derive(Default)]
struct Triage {
    changes: Vec<String>,
    /// The doi.org record, when it matched and was applied.
    applied: Option<Candidate>,
    /// The doi.org record with its score, when it was at least plausible.
    considered: Option<(Candidate, f64)>,
    /// The DOI was demoted to `doi_wrong`.
    demoted: bool,
}

#[path = "enricher_pool.rs"]
mod pool;

#[path = "enricher_resolve.rs"]
mod resolve;

#[path = "enricher_apply.rs"]
mod apply;

#[cfg(test)]
#[path = "enricher_tests.rs"]
mod tests;
