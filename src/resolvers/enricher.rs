use crate::config::Config;
use crate::matcher::Matcher;
use crate::models::{BibDatabase, BibEntry};
use crate::resolvers::{Candidate, CrossrefResolver, DblpResolver};
use crate::shortcut_registry::ShortcutRegistry;
use colored::Colorize;
use reqwest::Client;
use std::collections::HashMap;
use std::sync::{Arc, LazyLock};
use tokio::sync::{Mutex, OnceCell};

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
struct Ranking {
    best: Option<(Candidate, f64)>,
    considered: Vec<(Candidate, f64)>,
}

impl Ranking {
    fn offer(&mut self, candidate: Candidate, score: f64, min_score: f64) {
        if score >= super::alternatives::plausible_floor(min_score) {
            self.considered.push((candidate.clone(), score));
        }
        Enricher::consider_best(&mut self.best, candidate, score, min_score);
    }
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

impl Enricher {
    #[allow(clippy::too_many_arguments)]
    pub async fn enrich(
        bib: BibDatabase,
        shortcuts: &ShortcutRegistry,
        sources: Vec<String>,
        threads: usize,
        overwrite: bool,
        min_score: f64,
        web_search: bool,
        ai: bool,
        force_enrich: bool,
    ) -> anyhow::Result<BibDatabase> {
        let client = Arc::new(crate::transport::shared_client().clone());
        Self::enrich_with_client(
            bib,
            shortcuts,
            sources,
            threads,
            overwrite,
            min_score,
            web_search,
            ai,
            force_enrich,
            client,
        )
        .await
    }

    /// Same as [`Enricher::enrich`] but reuses a caller-owned HTTP client, so
    /// that pipelines which already verified entries share connection pools.
    #[allow(clippy::too_many_arguments)]
    pub async fn enrich_with_client(
        mut bib: BibDatabase,
        _shortcuts: &ShortcutRegistry,
        sources: Vec<String>,
        threads: usize,
        overwrite: bool,
        min_score: f64,
        web_search: bool,
        ai: bool,
        force_enrich: bool,
        client: Arc<Client>,
    ) -> anyhow::Result<BibDatabase> {
        let config = Config::load();
        let limit = threads.max(1);
        let total = bib.entries.len();
        let stats = Arc::new(Mutex::new(EnrichmentSummary::default()));
        bib.entries = Self::run_enrichment_pool(
            bib.entries.into_iter().enumerate(),
            total,
            limit,
            client,
            Arc::new(DoiCache::new()),
            Arc::new(sources),
            overwrite,
            min_score,
            stats.clone(),
            web_search,
            ai,
            force_enrich,
            config.mark_enriched,
        )
        .await?;

        Self::print_summary(&*stats.lock().await);
        Ok(bib)
    }

    #[allow(clippy::too_many_arguments)]
    async fn run_enrichment_pool(
        mut entries: impl Iterator<Item = (usize, BibEntry)>,
        total: usize,
        limit: usize,
        client: Arc<Client>,
        doi_cache: Arc<DoiCache>,
        sources: Arc<Vec<String>>,
        overwrite: bool,
        min_score: f64,
        stats: Arc<Mutex<EnrichmentSummary>>,
        web_search: bool,
        ai: bool,
        force_enrich: bool,
        mark_enriched: bool,
    ) -> anyhow::Result<Vec<BibEntry>> {
        let mut join_set = tokio::task::JoinSet::new();
        let mut enriched_vec = Vec::with_capacity(total);
        enriched_vec.resize_with(total, || None);

        for _ in 0..limit {
            if let Some((idx, entry)) = entries.next() {
                Self::spawn_enrich_task(
                    &mut join_set,
                    idx,
                    entry,
                    &client,
                    &doi_cache,
                    &sources,
                    overwrite,
                    min_score,
                    &stats,
                    web_search,
                    ai,
                    force_enrich,
                    mark_enriched,
                );
            }
        }

        let mut spinner = crate::Spinner::new(format!(
            "Enriching {total} entries using live API resolvers..."
        ));
        let mut completed = 0;

        while let Some(res) = join_set.join_next().await {
            let (idx, entry) =
                res.map_err(|e| anyhow::anyhow!("enrichment worker task failed: {e}"))?;
            enriched_vec[idx] = Some(entry);
            completed += 1;
            spinner.set_message(format!("Enriching entries ({completed}/{total})..."));

            if let Some((idx, entry)) = entries.next() {
                Self::spawn_enrich_task(
                    &mut join_set,
                    idx,
                    entry,
                    &client,
                    &doi_cache,
                    &sources,
                    overwrite,
                    min_score,
                    &stats,
                    web_search,
                    ai,
                    force_enrich,
                    mark_enriched,
                );
            }
        }

        spinner.success(format!("Enrichment processed for {total} entries"));

        Ok(enriched_vec.into_iter().flatten().collect())
    }

    #[allow(clippy::too_many_arguments)]
    fn spawn_enrich_task(
        join_set: &mut tokio::task::JoinSet<(usize, BibEntry)>,
        idx: usize,
        entry: BibEntry,
        client: &Arc<Client>,
        doi_cache: &Arc<DoiCache>,
        sources: &Arc<Vec<String>>,
        overwrite: bool,
        min_score: f64,
        stats: &Arc<Mutex<EnrichmentSummary>>,
        web_search: bool,
        ai: bool,
        force_enrich: bool,
        mark_enriched: bool,
    ) {
        let c = client.clone();
        let dc = doi_cache.clone();
        let s = sources.clone();
        let st = stats.clone();
        join_set.spawn(async move {
            let enriched = Self::enrich_single_entry(
                &c,
                &dc,
                entry,
                &s,
                overwrite,
                min_score,
                st,
                web_search,
                ai,
                force_enrich,
                mark_enriched,
            )
            .await;
            (idx, enriched)
        });
    }

    #[allow(clippy::too_many_arguments)]
    async fn resolve_and_apply(
        client: &Client,
        doi_cache: &DoiCache,
        entry: &mut BibEntry,
        sources: &[String],
        overwrite: bool,
        min_score: f64,
        web_search: bool,
        ai: bool,
        force_resolve: bool,
    ) -> (Vec<String>, Option<Candidate>, f64) {
        let triage =
            Self::triage_existing_doi(client, doi_cache, entry, overwrite, min_score).await;
        let (mut changes, mut best_cand, dead_doi) =
            (triage.changes, triage.applied, triage.demoted);
        // A DOI whose record only nearly matches stays, but is not trusted
        // when ranking the other candidates.
        let doubtful_doi = triage.considered.is_some() && best_cand.is_none();
        let mut considered: Vec<(Candidate, f64)> = triage.considered.into_iter().collect();
        let mut best_score = 1.0;

        if force_resolve || dead_doi || doubtful_doi || Self::needs_enrichment(entry, overwrite) {
            let (cand_opt, score, plausible) = Self::resolve_candidates(
                client,
                doi_cache,
                entry,
                sources,
                min_score,
                web_search,
                ai,
                dead_doi || doubtful_doi,
            )
            .await;
            considered.extend(plausible);
            if let Some(cand) = cand_opt {
                best_score = score;
                let cand_to_apply = Self::prepare_candidate_for_enrichment(client, cand).await;
                if dead_doi && cand_to_apply.doi.is_some() {
                    entry.fields.remove("doi");
                }
                changes.extend(Self::apply_candidate(entry, &cand_to_apply, overwrite));
                considered.push((cand_to_apply.clone(), score));
                best_cand = Some(cand_to_apply);
            }
        }

        changes.extend(super::alternatives::record_alternatives(
            entry,
            &considered,
            min_score,
        ));
        changes.sort();
        changes.dedup();
        (changes, best_cand, best_score)
    }

    fn demote_doi(entry: &mut BibEntry, doi: String, why: &str) {
        eprintln!(
            "  [WARN] Existing DOI {} in entry '{}' {}; moving to doi_wrong.",
            doi.trim(),
            entry.key,
            why
        );
        entry.fields.remove("doi");
        entry.fields.insert("doi_wrong".to_string(), doi);
    }

    /// Checks the entry's declared DOI against doi.org. Demotion to
    /// `doi_wrong` only happens on malformed syntax, a definitive 404, or a
    /// resolved record far below the acceptance threshold. A record that
    /// nearly matches (within the plausible margin) is unsure: the DOI stays
    /// and the record's differing values become `<field>_alt` alternatives.
    /// Network failures leave the `doi` field untouched.
    async fn triage_existing_doi(
        client: &Client,
        doi_cache: &DoiCache,
        entry: &mut BibEntry,
        overwrite: bool,
        min_score: f64,
    ) -> Triage {
        let Some(doi) = entry.fields.get("doi").cloned() else {
            return Triage::default();
        };
        let clean_doi = Matcher::clean_doi(&doi);
        let demoted = Triage {
            demoted: true,
            ..Triage::default()
        };
        if clean_doi.is_empty() || !crate::matcher::DOI_OK.is_match(&clean_doi) {
            Self::demote_doi(entry, doi, "is not a syntactically valid DOI");
            return demoted;
        }

        match doi_cache.lookup(client, &clean_doi).await {
            DoiLookup::Found(canonical) => {
                let cand =
                    Candidate::from_bib_entry(&canonical, super::alternatives::OWN_DOI_SOURCE);
                let prepared = Matcher::prepare_entry(entry);
                let score = Matcher::score_prepared(&prepared, &cand);
                if score >= min_score {
                    return Triage {
                        changes: Self::apply_candidate(entry, &cand, overwrite),
                        applied: Some(cand.clone()),
                        considered: Some((cand, score)),
                        demoted: false,
                    };
                }
                if score >= super::alternatives::plausible_floor(min_score) {
                    eprintln!(
                        "  [UNSURE] DOI {} in entry '{}' nearly matches its record (score: {score:.2} < {min_score:.2}); keeping it and recording differing values as *_alt fields.",
                        doi.trim(),
                        entry.key
                    );
                    return Triage {
                        considered: Some((cand, score)),
                        ..Triage::default()
                    };
                }
                let why = format!(
                    "does not match the record it resolves to (score: {score:.2} < {min_score:.2})"
                );
                Self::demote_doi(entry, doi, &why);
                demoted
            }
            DoiLookup::NotFound => {
                Self::demote_doi(entry, doi, "does not resolve (HTTP 404 on doi.org)");
                demoted
            }
            DoiLookup::Unreachable | DoiLookup::Malformed => {
                eprintln!(
                    "  [WARN] Could not verify DOI {} in entry '{}' (doi.org unreachable); leaving it unchanged.",
                    clean_doi, entry.key
                );
                Triage::default()
            }
        }
    }

    async fn prepare_candidate_for_enrichment(client: &Client, cand: Candidate) -> Candidate {
        if cand.doi.is_none()
            && let Some(u) = &cand.url
            && u.contains("dblp.org/rec/")
            && let Ok(Some(dblp_entry)) = crate::fetcher::Fetcher::fetch_dblp_url(client, u).await
        {
            let mut dblp_cand = Candidate::from_bib_entry(&dblp_entry, "dblp");
            if dblp_cand.url.is_none() {
                dblp_cand.url = cand.url;
            }
            if dblp_cand.publisher.is_none() {
                dblp_cand.publisher = cand.publisher;
            }
            if dblp_cand.isbn.is_none() {
                dblp_cand.isbn = cand.isbn;
            }
            dblp_cand
        } else {
            cand
        }
    }

    #[allow(clippy::too_many_arguments)]
    async fn enrich_single_entry(
        client: &Client,
        doi_cache: &DoiCache,
        mut entry: BibEntry,
        sources: &[String],
        overwrite: bool,
        min_score: f64,
        stats: Arc<Mutex<EnrichmentSummary>>,
        web_search: bool,
        ai: bool,
        force_enrich: bool,
        mark_enriched: bool,
    ) -> BibEntry {
        if !force_enrich && is_entry_enriched(&entry) {
            let mut s = stats.lock().await;
            s.skipped += 1;
            return entry;
        }

        if !Self::needs_enrichment(&entry, overwrite) {
            if mark_enriched && (!is_entry_enriched(&entry) || force_enrich) {
                entry
                    .fields
                    .insert(ENRICHED_FIELD.to_string(), current_date_stamp());
            }
            return entry;
        }

        let had_doi_wrong = entry.fields.contains_key("doi_wrong");
        let (changes, best_cand, best_score) = Self::resolve_and_apply(
            client,
            doi_cache,
            &mut entry,
            sources,
            overwrite,
            min_score,
            web_search,
            ai,
            force_enrich,
        )
        .await;

        if !had_doi_wrong && entry.fields.contains_key("doi_wrong") {
            stats.lock().await.doi_demoted += 1;
        }

        if !changes.is_empty() {
            let mut s = stats.lock().await;
            s.enriched += 1;
            if changes.contains(&"doi".to_string()) {
                s.added_doi += 1;
            }
            let alternatives = changes
                .iter()
                .filter(|f| crate::alt_fields::is_alt_field(f))
                .count();
            s.added_fields += changes.len() - alternatives;
            if alternatives > 0 {
                s.alternatives += 1;
            }

            let source = best_cand
                .map(|c| c.source)
                .unwrap_or_else(|| "api".to_string());
            Self::log_enrichment(&entry.key, &source, best_score, &changes);
        }

        if mark_enriched && (!changes.is_empty() || force_enrich) {
            entry
                .fields
                .insert(ENRICHED_FIELD.to_string(), current_date_stamp());
        }

        entry
    }

    pub async fn auto_enrich_single_entry(
        entry: &mut BibEntry,
        config: &Config,
        allow_ai: bool,
    ) -> anyhow::Result<bool> {
        if is_entry_enriched(entry) || !config.auto_enrich {
            return Ok(false);
        }

        let client = &SHARED_CLIENT;
        let doi_cache = &SHARED_DOI_CACHE;
        let sources = &AUTO_SOURCES_VEC;

        let mut changes = Vec::new();
        let mut best_cand = None;
        let mut best_score = 1.0;

        let has_doi = entry.fields.contains_key("doi");
        let should_web = !has_doi && config.enable_web_search;
        let should_ai = !has_doi && allow_ai && Config::ai_enabled();
        if Self::needs_enrichment(entry, false) {
            let res = Self::resolve_and_apply(
                client, doi_cache, entry, sources, false, 0.82, should_web, should_ai, false,
            )
            .await;
            changes = res.0;
            best_cand = res.1;
            best_score = res.2;
        }

        if !changes.is_empty() {
            let source = best_cand
                .map(|c| c.source)
                .unwrap_or_else(|| "api".to_string());
            Self::log_enrichment(&entry.key, &source, best_score, &changes);
        }

        if config.mark_enriched && !changes.is_empty() {
            entry
                .fields
                .insert(ENRICHED_FIELD.to_string(), current_date_stamp());
            Ok(true)
        } else {
            Ok(!changes.is_empty())
        }
    }

    async fn verify_discovered_doi(
        client: &Client,
        doi_cache: &DoiCache,
        prepared: &crate::matcher::PreparedEntry<'_>,
        doi: &str,
        source: &str,
        min_score: f64,
    ) -> Option<(Candidate, f64)> {
        let canonical = doi_cache.get_or_fetch(client, doi).await?;

        let mut candidate = Candidate::from_bib_entry(&canonical, source);
        if candidate.doi.is_none() {
            candidate.doi = Some(doi.to_string());
        }
        let score = Matcher::score_prepared(prepared, &candidate);

        (score >= min_score).then_some((candidate, score))
    }

    async fn resolve_academic_apis(
        client: &Client,
        entry: &BibEntry,
        prepared: &crate::matcher::PreparedEntry<'_>,
        sources: &[String],
        min_score: f64,
        ranking: &mut Ranking,
    ) {
        if sources.iter().any(|s| s == "crossref") {
            for c in CrossrefResolver::resolve(client, entry).await {
                let score = Matcher::score_prepared(prepared, &c);
                ranking.offer(c, score, min_score);
            }
        }
        if sources.iter().any(|s| s == "dblp") {
            for c in DblpResolver::resolve(client, entry).await {
                let score = Matcher::score_prepared(prepared, &c);
                ranking.offer(c, score, min_score);
            }
        }
        if sources.iter().any(|s| s == "openalex")
            && !crate::transport::global_registry().is_open(crate::transport::Upstream::OpenAlex)
        {
            for c in crate::resolvers::openalex::OpenAlexResolver::resolve(client, entry).await {
                let score = Matcher::score_prepared(prepared, &c);
                ranking.offer(c, score, min_score);
            }
        }
        if sources.iter().any(|s| s == "semanticscholar" || s == "s2")
            && !crate::transport::global_registry()
                .is_open(crate::transport::Upstream::SemanticScholar)
        {
            for c in
                crate::resolvers::semanticscholar::SemanticScholarResolver::resolve(client, entry)
                    .await
            {
                let score = Matcher::score_prepared(prepared, &c);
                ranking.offer(c, score, min_score);
            }
        }
        if sources.iter().any(|s| s == "arxiv")
            || entry.fields.contains_key("eprint")
            || entry
                .fields
                .get("journal")
                .is_some_and(|j| j.to_lowercase().contains("arxiv"))
        {
            for c in crate::resolvers::ArxivResolver::resolve(client, entry).await {
                let score = Matcher::score_prepared(prepared, &c);
                ranking.offer(c, score, min_score);
            }
        }
        if entry.entry_type.eq_ignore_ascii_case("book")
            || sources.iter().any(|s| s == "openlibrary")
            || (ranking.best.is_none() && sources.iter().any(|s| s == "crossref" || s == "dblp"))
        {
            for c in crate::openlibrary::OpenLibraryResolver::resolve(client, entry).await {
                let score = Matcher::score_prepared(prepared, &c);
                ranking.offer(c, score, min_score);
            }
        }
        if (sources.iter().any(|s| s == "zbmath" || s == "zbl") || entry.fields.contains_key("zbl"))
            && !crate::transport::global_registry().is_open(crate::transport::Upstream::ZbMath)
        {
            for c in crate::resolvers::zbmath::ZbMathResolver::resolve(client, entry).await {
                let score = Matcher::score_prepared(prepared, &c);
                ranking.offer(c, score, min_score);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    async fn resolve_candidates(
        client: &Client,
        doi_cache: &DoiCache,
        entry: &BibEntry,
        sources: &[String],
        min_score: f64,
        web_search: bool,
        ai: bool,
        dead_doi: bool,
    ) -> (Option<Candidate>, f64, Vec<(Candidate, f64)>) {
        let mut ranking = Ranking::default();
        let mut prepared = Matcher::prepare_entry(entry);
        if dead_doi {
            prepared.cleaned_doi = None;
        }

        Self::resolve_academic_apis(client, entry, &prepared, sources, min_score, &mut ranking)
            .await;

        let has_doi = prepared.cleaned_doi.is_some()
            || ranking
                .best
                .as_ref()
                .and_then(|(c, _)| c.doi.as_deref())
                .is_some();

        if !has_doi
            && web_search
            && let Some(cand) = crate::web_search::WebSearchResolver::resolve(client, entry).await
            && let Some(doi) = cand.doi.as_deref()
            && let Some((verified, score)) = Self::verify_discovered_doi(
                client,
                doi_cache,
                &prepared,
                doi,
                "duckduckgo",
                min_score,
            )
            .await
        {
            ranking.offer(verified, score, min_score);
        }

        let has_doi_after_web = has_doi
            || ranking
                .best
                .as_ref()
                .and_then(|(c, _)| c.doi.as_deref())
                .is_some();

        if !has_doi_after_web
            && ai
            && let Some(cand) = crate::ai::GeminiResolver::resolve(client, entry).await
            && let Some(doi) = cand.doi.as_deref()
            && let Some((verified, score)) = Self::verify_discovered_doi(
                client,
                doi_cache,
                &prepared,
                doi,
                "gemini_ai",
                min_score,
            )
            .await
        {
            ranking.offer(verified, score, min_score);
        }

        let verified = match ranking.best {
            Some((cand, score)) => {
                Self::verify_best(client, doi_cache, entry, &prepared, cand, score, min_score).await
            }
            None => Some((None, 0.0)),
        };
        match verified {
            Some((chosen, score)) => (chosen, score, ranking.considered),
            // doi.org unreachable: record no alternatives either.
            None => (None, 0.0, Vec::new()),
        }
    }

    /// Verifies the best candidate's DOI against doi.org and fills gaps from
    /// the record it resolves to. A DOI that fails verification rejects the
    /// candidate; it stays among the considered ones and may be recorded as
    /// an alternative. `None` means doi.org could not be reached: nothing is
    /// decided, so a later run can retry.
    async fn verify_best(
        client: &Client,
        doi_cache: &DoiCache,
        entry: &BibEntry,
        prepared: &crate::matcher::PreparedEntry<'_>,
        mut cand: Candidate,
        score: f64,
        min_score: f64,
    ) -> Option<(Option<Candidate>, f64)> {
        let Some(d) = cand.doi.clone() else {
            return Some((Some(cand), score));
        };
        let clean_d = Matcher::clean_doi(&d);
        if clean_d.is_empty() || !crate::matcher::DOI_OK.is_match(&clean_d) {
            cand.doi = None;
            return Some((Some(cand), score));
        }
        if matches!(
            doi_cache.lookup(client, &clean_d).await,
            DoiLookup::Unreachable
        ) {
            eprintln!(
                "  [WARN] Could not verify discovered DOI {} for entry '{}' (doi.org unreachable); leaving the entry unchanged.",
                clean_d, entry.key
            );
            return None;
        }
        let verified = Self::verify_discovered_doi(
            client,
            doi_cache,
            prepared,
            &clean_d,
            &cand.source,
            min_score,
        )
        .await;
        let Some((verified_cand, verified_score)) = verified else {
            eprintln!(
                "  [REJECT] Discovered DOI {} failed verification against entry '{}'; rejecting candidate to prevent contamination.",
                clean_d, entry.key
            );
            return Some((None, 0.0));
        };
        cand.doi = Some(clean_d);
        if cand.journal.is_none() {
            cand.journal = verified_cand.journal;
        }
        if cand.volume.is_none() {
            cand.volume = verified_cand.volume;
        }
        if cand.pages.is_none() {
            cand.pages = verified_cand.pages;
        }
        if let Some(authors) = super::author_names::merge_author_names(
            &cand.authors.join(" and "),
            &verified_cand.authors.join(" and "),
        ) {
            cand.authors = vec![authors];
        }
        Some((Some(cand), verified_score.max(score)))
    }

    fn consider_best(
        best: &mut Option<(Candidate, f64)>,
        mut candidate: Candidate,
        score: f64,
        min_score: f64,
    ) {
        let is_higher = match best {
            Some((_, best_score)) => score > *best_score,
            None => true,
        };
        if score < min_score {
            return;
        }
        if let Some((previous, _)) = best
            && previous.year == candidate.year
            && previous
                .title
                .as_deref()
                .zip(candidate.title.as_deref())
                .is_some_and(|(left, right)| Matcher::score_similarity(left, right) >= 0.95)
        {
            let (target, source) = if is_higher {
                (&mut candidate, &*previous)
            } else {
                (previous, &candidate)
            };
            if let Some(authors) = super::author_names::merge_author_names(
                &target.authors.join(" and "),
                &source.authors.join(" and "),
            ) {
                target.authors = vec![authors];
            }
        }
        if is_higher {
            *best = Some((candidate, score));
        }
    }

    fn needs_enrichment(entry: &BibEntry, overwrite: bool) -> bool {
        if overwrite {
            return true;
        }
        let is_book = entry.entry_type.eq_ignore_ascii_case("book");
        if is_book
            && (!entry.fields.contains_key("publisher") || !entry.fields.contains_key("isbn"))
        {
            return true;
        }
        !entry.fields.contains_key("doi")
            || !entry.fields.contains_key("url")
            || !entry.fields.contains_key("pages")
            || !entry.fields.contains_key("volume")
    }

    pub(crate) fn resolve_field_value(field: &str, clean: &str) -> Option<String> {
        if field == "pages" {
            Some(Self::normalize_pages(clean))
        } else if field == "url" {
            Self::format_url_field(clean)
        } else if field == "doi" {
            let cleaned = clean_doi_preserving_case(clean);
            if crate::matcher::DOI_OK.is_match(&cleaned) {
                Some(cleaned)
            } else {
                None
            }
        } else {
            Some(clean.to_string())
        }
    }

    fn apply_candidate(entry: &mut BibEntry, cand: &Candidate, overwrite: bool) -> Vec<String> {
        let mut changes = Vec::new();
        if super::author_names::enrich_author_names(entry, cand) {
            changes.push("author".to_string());
        }
        let field_map = [
            ("doi", cand.doi.as_deref()),
            ("url", cand.url.as_deref()),
            ("pages", cand.pages.as_deref()),
            ("volume", cand.volume.as_deref()),
            ("publisher", cand.publisher.as_deref()),
            ("journal", cand.journal.as_deref()),
            ("booktitle", cand.booktitle.as_deref()),
            ("isbn", cand.isbn.as_deref()),
        ];

        for (field, val_opt) in field_map {
            let Some(val) = val_opt else {
                continue;
            };
            let clean = val.trim();
            // `--overwrite` never replaces an `@string` reference with text.
            if clean.is_empty()
                || entry.is_macro_reference(field)
                || (!overwrite && entry.fields.contains_key(field))
            {
                continue;
            }
            if let Some(final_val) = Self::resolve_field_value(field, clean) {
                entry.fields.insert(field.to_string(), final_val);
                changes.push(field.to_string());
            }
        }
        changes
    }

    fn format_url_field(clean: &str) -> Option<String> {
        if clean.starts_with("http://")
            || clean.starts_with("https://")
            || clean.starts_with("ftp://")
        {
            return Some(clean.to_string());
        }
        if clean.starts_with("www.") {
            return Some(format!("https://{}", clean));
        }
        let cleaned_doi = Matcher::clean_doi(clean);
        if crate::matcher::DOI_OK.is_match(&cleaned_doi) {
            return crate::fetcher::doi_url(&cleaned_doi).ok();
        }
        None
    }

    fn normalize_pages(pages: &str) -> String {
        let replaced = pages.replace(['\u{2013}', '\u{2014}'], "--");
        if replaced.contains("--") {
            replaced
        } else if let Some(pos) = replaced.find('-') {
            format!("{}--{}", replaced[..pos].trim(), replaced[pos + 1..].trim())
        } else {
            replaced
        }
    }

    fn log_enrichment(key: &str, source: &str, score: f64, changes: &[String]) {
        let pct = (score * 100.0).round();
        let fields_str = changes
            .iter()
            .map(|f| {
                if crate::alt_fields::is_alt_field(f) {
                    format!("?{}", f).yellow().to_string()
                } else {
                    format!("+{}", f).green().to_string()
                }
            })
            .collect::<Vec<_>>()
            .join(" ");

        eprintln!(
            "  [{}] {} ({:.1}% match): {}",
            source.to_uppercase().cyan(),
            key.bold(),
            pct,
            fields_str
        );
    }

    fn print_summary(stats: &EnrichmentSummary) {
        eprintln!("\nEnrichment complete:");
        eprintln!("  Enriched entries: {}", stats.enriched.to_string().green());
        if stats.skipped > 0 {
            eprintln!(
                "  Skipped (already stamped): {}",
                stats.skipped.to_string().cyan()
            );
        }
        eprintln!(
            "  DOIs added/updated: {}",
            stats.added_doi.to_string().green()
        );
        eprintln!(
            "  Total fields added: {}",
            stats.added_fields.to_string().green()
        );
        if stats.alternatives > 0 {
            eprintln!(
                "  Entries with unresolved alternatives (*_alt fields): {}; review them by hand ('dider bibfile lint' lists them).",
                stats.alternatives.to_string().yellow()
            );
        }
        if stats.doi_demoted > 0 {
            eprintln!(
                "  {} {} DOI(s) moved to doi_wrong (malformed, HTTP 404, or mismatching record); review them before relying on this bibliography.",
                "WARNING:".yellow().bold(),
                stats.doi_demoted.to_string().yellow()
            );
        }
    }
}

#[cfg(test)]
#[path = "enricher_tests.rs"]
mod tests;
