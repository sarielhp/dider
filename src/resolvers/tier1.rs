//! Tier 1 enrichment: the direct academic APIs (Crossref, DBLP, OpenAlex,
//! Semantic Scholar, arXiv, Open Library, zbMATH) are queried concurrently
//! for one entry, and their results are merged afterwards in a fixed order.
//!
//! The merge order is the order in which the providers used to be queried one
//! after another, so the chosen candidate does not depend on which provider
//! answers first. Every provider future runs to completion: a failing or slow
//! provider only yields no candidates and never cancels the others. Per-host
//! pacing, caching, offline mode and retries stay in `crate::transport`, which
//! each resolver still goes through.

use crate::enricher::Ranking;
use crate::matcher::{Matcher, PreparedEntry};
use crate::models::BibEntry;
use crate::resolvers::{ArxivResolver, Candidate, CrossrefResolver, DblpResolver};
use crate::transport::Upstream;
use reqwest::Client;
use std::future::Future;

/// One Tier 1 provider. The declaration order is the merge order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Tier1Provider {
    Crossref,
    Dblp,
    OpenAlex,
    SemanticScholar,
    Arxiv,
    OpenLibrary,
    ZbMath,
}

/// Fixed merge order. A tie in score keeps the earlier provider's candidate.
pub(crate) const MERGE_ORDER: [Tier1Provider; 7] = [
    Tier1Provider::Crossref,
    Tier1Provider::Dblp,
    Tier1Provider::OpenAlex,
    Tier1Provider::SemanticScholar,
    Tier1Provider::Arxiv,
    Tier1Provider::OpenLibrary,
    Tier1Provider::ZbMath,
];

impl Tier1Provider {
    fn index(self) -> usize {
        self as usize
    }
}

/// Which providers run for one entry. Built once, before any request, from
/// the entry, the requested sources and a snapshot of the circuit breakers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Tier1Plan {
    launch: [bool; 7],
    /// Open Library is asked only when no earlier provider produced a match.
    /// This depends on the merged result, so it cannot run concurrently.
    openlibrary_fallback: bool,
}

fn wants(sources: &[String], names: &[&str]) -> bool {
    sources.iter().any(|s| names.contains(&s.as_str()))
}

fn looks_like_arxiv(entry: &BibEntry) -> bool {
    entry.fields.contains_key("eprint")
        || entry
            .fields
            .get("journal")
            .is_some_and(|j| j.to_lowercase().contains("arxiv"))
}

impl Tier1Plan {
    /// `breaker_open` reports whether an upstream's circuit breaker is open;
    /// production passes the global registry, tests pass a pure function.
    pub(crate) fn new(
        entry: &BibEntry,
        sources: &[String],
        breaker_open: impl Fn(Upstream) -> bool,
    ) -> Self {
        let is_book = entry.entry_type.eq_ignore_ascii_case("book");
        let openlibrary_now = is_book || wants(sources, &["openlibrary"]);
        let zbmath_wanted = wants(sources, &["zbmath", "zbl"]) || entry.fields.contains_key("zbl");
        let mut launch = [false; 7];
        launch[Tier1Provider::Crossref.index()] = wants(sources, &["crossref"]);
        launch[Tier1Provider::Dblp.index()] = wants(sources, &["dblp"]);
        launch[Tier1Provider::OpenAlex.index()] =
            wants(sources, &["openalex"]) && !breaker_open(Upstream::OpenAlex);
        launch[Tier1Provider::SemanticScholar.index()] =
            wants(sources, &["semanticscholar", "s2"]) && !breaker_open(Upstream::SemanticScholar);
        launch[Tier1Provider::Arxiv.index()] =
            wants(sources, &["arxiv"]) || looks_like_arxiv(entry);
        launch[Tier1Provider::OpenLibrary.index()] = openlibrary_now;
        launch[Tier1Provider::ZbMath.index()] = zbmath_wanted && !breaker_open(Upstream::ZbMath);
        Self {
            launch,
            openlibrary_fallback: !openlibrary_now && wants(sources, &["crossref", "dblp"]),
        }
    }

    /// True when `provider` is queried in the concurrent fan-out.
    pub(crate) fn launches(&self, provider: Tier1Provider) -> bool {
        self.launch[provider.index()]
    }

    /// True when Open Library is asked after the merge if nothing matched.
    pub(crate) fn openlibrary_fallback(&self) -> bool {
        self.openlibrary_fallback
    }
}

/// Queries one provider through its production resolver.
pub(crate) async fn query_provider(
    client: &Client,
    entry: &BibEntry,
    provider: Tier1Provider,
) -> Vec<Candidate> {
    match provider {
        Tier1Provider::Crossref => CrossrefResolver::resolve(client, entry).await,
        Tier1Provider::Dblp => DblpResolver::resolve(client, entry).await,
        Tier1Provider::OpenAlex => {
            crate::resolvers::openalex::OpenAlexResolver::resolve(client, entry).await
        }
        Tier1Provider::SemanticScholar => {
            crate::resolvers::semanticscholar::SemanticScholarResolver::resolve(client, entry).await
        }
        Tier1Provider::Arxiv => ArxivResolver::resolve(client, entry).await,
        Tier1Provider::OpenLibrary => {
            crate::openlibrary::OpenLibraryResolver::resolve(client, entry).await
        }
        Tier1Provider::ZbMath => {
            crate::resolvers::zbmath::ZbMathResolver::resolve(client, entry).await
        }
    }
}

/// Runs every launched provider concurrently and returns their candidates
/// indexed by merge order. All futures are polled to completion (`join!`, not
/// `try_join!` or `select!`), so one provider cannot cancel another.
pub(crate) async fn gather<F, Fut>(plan: &Tier1Plan, query: &F) -> [Vec<Candidate>; 7]
where
    F: Fn(Tier1Provider) -> Fut,
    Fut: Future<Output = Vec<Candidate>>,
{
    let run = |provider: Tier1Provider| {
        let launched = plan.launches(provider);
        async move {
            if launched {
                query(provider).await
            } else {
                Vec::new()
            }
        }
    };
    let (crossref, dblp, openalex, s2, arxiv, openlibrary, zbmath) = tokio::join!(
        run(Tier1Provider::Crossref),
        run(Tier1Provider::Dblp),
        run(Tier1Provider::OpenAlex),
        run(Tier1Provider::SemanticScholar),
        run(Tier1Provider::Arxiv),
        run(Tier1Provider::OpenLibrary),
        run(Tier1Provider::ZbMath),
    );
    [crossref, dblp, openalex, s2, arxiv, openlibrary, zbmath]
}

fn merge_candidates(
    ranking: &mut Ranking,
    prepared: &PreparedEntry<'_>,
    candidates: Vec<Candidate>,
    min_score: f64,
) {
    for c in candidates {
        let score = Matcher::score_prepared(prepared, &c);
        ranking.offer(c, score, min_score);
    }
}

/// Fans out the planned providers, then offers their candidates to `ranking`
/// (best match plus every plausible alternative) in [`MERGE_ORDER`]. The Open Library fallback is queried at its merge
/// position, after the earlier providers' results are known, exactly as the
/// sequential pipeline did.
pub(crate) async fn resolve<F, Fut>(
    plan: &Tier1Plan,
    prepared: &PreparedEntry<'_>,
    min_score: f64,
    ranking: &mut Ranking,
    query: F,
) where
    F: Fn(Tier1Provider) -> Fut,
    Fut: Future<Output = Vec<Candidate>>,
{
    let results = gather(plan, &query).await;
    for (provider, mut candidates) in MERGE_ORDER.into_iter().zip(results) {
        if provider == Tier1Provider::OpenLibrary
            && plan.openlibrary_fallback()
            && ranking.best.is_none()
        {
            candidates = query(provider).await;
        }
        merge_candidates(ranking, prepared, candidates, min_score);
    }
}

#[cfg(test)]
#[path = "tier1_tests.rs"]
mod tests;
