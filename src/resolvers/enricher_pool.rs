use super::{
    AUTO_SOURCES_VEC, DoiCache, ENRICHED_FIELD, EnrichContext, EnrichOptions, Enricher,
    EnrichmentSummary, SHARED_CLIENT, SHARED_DOI_CACHE, SharedEnrichment, current_date_stamp,
    is_entry_enriched,
};
use crate::config::Config;
use crate::models::{BibDatabase, BibEntry};
use crate::shortcut_registry::ShortcutRegistry;
use colored::Colorize;
use reqwest::Client;
use std::sync::Arc;
use tokio::sync::Mutex;

impl Enricher {
    pub async fn enrich(
        bib: BibDatabase,
        shortcuts: &ShortcutRegistry,
        sources: Vec<String>,
        threads: usize,
        options: EnrichOptions,
    ) -> anyhow::Result<BibDatabase> {
        let client = Arc::new(crate::transport::shared_client().clone());
        Self::enrich_with_client(bib, shortcuts, sources, threads, options, client).await
    }

    /// Same as [`Enricher::enrich`] but reuses a caller-owned HTTP client, so
    /// that pipelines which already verified entries share connection pools.
    pub async fn enrich_with_client(
        mut bib: BibDatabase,
        _shortcuts: &ShortcutRegistry,
        sources: Vec<String>,
        threads: usize,
        options: EnrichOptions,
        client: Arc<Client>,
    ) -> anyhow::Result<BibDatabase> {
        let config = Config::load();
        let limit = threads.max(1);
        let total = bib.entries.len();
        let shared = SharedEnrichment {
            client,
            doi_cache: Arc::new(DoiCache::new()),
            sources: Arc::new(sources),
            stats: Arc::new(Mutex::new(EnrichmentSummary::default())),
            mark_enriched: config.mark_enriched,
        };
        bib.entries = Self::run_enrichment_pool(
            bib.entries.into_iter().enumerate(),
            total,
            limit,
            &shared,
            options,
        )
        .await?;

        Self::print_summary(&*shared.stats.lock().await);
        Ok(bib)
    }

    async fn run_enrichment_pool(
        mut entries: impl Iterator<Item = (usize, BibEntry)>,
        total: usize,
        limit: usize,
        shared: &SharedEnrichment,
        options: EnrichOptions,
    ) -> anyhow::Result<Vec<BibEntry>> {
        let mut join_set = tokio::task::JoinSet::new();
        let mut enriched_vec = Vec::with_capacity(total);
        enriched_vec.resize_with(total, || None);

        for _ in 0..limit {
            if let Some((idx, entry)) = entries.next() {
                Self::spawn_enrich_task(&mut join_set, idx, entry, shared, options);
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
                Self::spawn_enrich_task(&mut join_set, idx, entry, shared, options);
            }
        }

        spinner.success(format!("Enrichment processed for {total} entries"));

        Ok(enriched_vec.into_iter().flatten().collect())
    }

    fn spawn_enrich_task(
        join_set: &mut tokio::task::JoinSet<(usize, BibEntry)>,
        idx: usize,
        entry: BibEntry,
        shared: &SharedEnrichment,
        options: EnrichOptions,
    ) {
        let shared = shared.clone();
        join_set.spawn(async move {
            let ctx = EnrichContext {
                client: &shared.client,
                doi_cache: &shared.doi_cache,
                sources: &shared.sources,
            };
            let enriched = Self::enrich_single_entry(
                &ctx,
                entry,
                options,
                shared.stats.clone(),
                shared.mark_enriched,
            )
            .await;
            (idx, enriched)
        });
    }

    pub(crate) async fn enrich_single_entry(
        ctx: &EnrichContext<'_>,
        mut entry: BibEntry,
        options: EnrichOptions,
        stats: Arc<Mutex<EnrichmentSummary>>,
        mark_enriched: bool,
    ) -> BibEntry {
        if !options.force_enrich && is_entry_enriched(&entry) {
            let mut s = stats.lock().await;
            s.skipped += 1;
            return entry;
        }

        if !Self::needs_enrichment(&entry, options.overwrite) {
            if mark_enriched && (!is_entry_enriched(&entry) || options.force_enrich) {
                entry
                    .fields
                    .insert(ENRICHED_FIELD.to_string(), current_date_stamp());
            }
            return entry;
        }

        let had_doi_wrong = entry.fields.contains_key("doi_wrong");
        let (changes, best_cand, best_score) =
            Self::resolve_and_apply(ctx, &mut entry, options).await;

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

            let source = best_cand.map_or_else(|| "api".to_string(), |c| c.source);
            Self::log_enrichment(&entry.key, &source, best_score, &changes);
        }

        if mark_enriched && (!changes.is_empty() || options.force_enrich) {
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

        let ctx = EnrichContext {
            client: &SHARED_CLIENT,
            doi_cache: &SHARED_DOI_CACHE,
            sources: &AUTO_SOURCES_VEC,
        };

        let mut changes = Vec::new();
        let mut best_cand = None;
        let mut best_score = 1.0;

        let has_doi = entry.fields.contains_key("doi");
        let should_web = !has_doi && config.enable_web_search;
        let should_ai = !has_doi && allow_ai && Config::ai_enabled();
        if Self::needs_enrichment(entry, false) {
            let options = EnrichOptions {
                overwrite: false,
                min_score: 0.82,
                web_search: should_web,
                ai: should_ai,
                force_enrich: false,
            };
            let res = Self::resolve_and_apply(&ctx, entry, options).await;
            changes = res.0;
            best_cand = res.1;
            best_score = res.2;
        }

        if !changes.is_empty() {
            let source = best_cand.map_or_else(|| "api".to_string(), |c| c.source);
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
#[path = "enricher_pool_tests.rs"]
mod tests;
