use super::{DoiCache, DoiLookup, EnrichContext, EnrichOptions, Enricher, Ranking, Triage};
use crate::matcher::Matcher;
use crate::models::BibEntry;
use crate::resolvers::Candidate;
use reqwest::Client;

impl Enricher {
    pub(crate) async fn resolve_and_apply(
        ctx: &EnrichContext<'_>,
        entry: &mut BibEntry,
        options: EnrichOptions,
    ) -> (Vec<String>, Option<Candidate>, f64) {
        let triage = Self::triage_existing_doi(
            ctx.client,
            ctx.doi_cache,
            entry,
            options.overwrite,
            options.min_score,
        )
        .await;
        let (mut changes, mut best_cand, dead_doi) =
            (triage.changes, triage.applied, triage.demoted);
        // A DOI whose record only nearly matches stays, but is not trusted
        // when ranking the other candidates.
        let doubtful_doi = triage.considered.is_some() && best_cand.is_none();
        // An applied own-DOI record carries its real score; defaulting to
        // 1.0 here would print a misleading 100% when only alternatives
        // from weaker candidates were recorded.
        let mut best_score = triage
            .considered
            .as_ref()
            .map(|(_, score)| *score)
            .unwrap_or(0.0);
        let mut considered: Vec<(Candidate, f64)> = triage.considered.into_iter().collect();

        if options.force_enrich
            || dead_doi
            || doubtful_doi
            || Self::needs_enrichment(entry, options.overwrite)
        {
            let (cand_opt, score, plausible) =
                Self::resolve_candidates(ctx, entry, options, dead_doi || doubtful_doi).await;
            considered.extend(plausible);
            if let Some(cand) = cand_opt {
                best_score = score;
                let cand = Self::prepare_candidate_for_enrichment(ctx.client, cand).await;
                let (applied, chosen) = Self::settle_candidate(
                    entry,
                    cand,
                    score,
                    (dead_doi, doubtful_doi),
                    options.overwrite,
                    &mut considered,
                );
                changes.extend(applied);
                best_cand = chosen.or(best_cand);
            }
        }

        if best_cand.is_none()
            && let Some((_, score)) = considered
                .iter()
                .max_by(|left, right| left.1.total_cmp(&right.1))
        {
            best_score = *score;
        }

        changes.extend(super::super::alternatives::record_alternatives(
            entry,
            &considered,
            options.min_score,
        ));
        changes.sort();
        changes.dedup();
        (changes, best_cand, best_score)
    }

    /// Applies the accepted candidate and adds it to `considered`. When the
    /// entry keeps a doubtful DOI (`doi_state.1`) that the candidate does not
    /// share, the candidate may describe a different work: filling the
    /// entry's gaps from it would mix two records, so its values are only
    /// recorded as alternatives. A dead DOI (`doi_state.0`) gives way to the
    /// candidate's DOI. Returns the changed fields and the applied candidate.
    fn settle_candidate(
        entry: &mut BibEntry,
        cand: Candidate,
        score: f64,
        doi_state: (bool, bool),
        overwrite: bool,
        considered: &mut Vec<(Candidate, f64)>,
    ) -> (Vec<String>, Option<Candidate>) {
        let (dead_doi, doubtful_doi) = doi_state;
        if doubtful_doi && !Self::shares_own_doi(entry, &cand) {
            eprintln!(
                "  [UNSURE] Best match for entry '{}' ({}) does not share its doubtful DOI; recording its values as *_alt fields only.",
                entry.key, cand.source
            );
            considered.push((cand, score));
            return (Vec::new(), None);
        }
        if dead_doi && cand.doi.is_some() {
            entry.fields.remove("doi");
        }
        let changes = Self::apply_candidate(entry, &cand, overwrite);
        considered.push((cand.clone(), score));
        (changes, Some(cand))
    }

    /// Whether the candidate carries the same DOI as the entry.
    fn shares_own_doi(entry: &BibEntry, cand: &Candidate) -> bool {
        let own = entry.fields.get("doi").map(|d| Matcher::clean_doi(d));
        let theirs = cand.doi.as_deref().map(Matcher::clean_doi);
        matches!((own, theirs), (Some(a), Some(b)) if !a.is_empty() && a == b)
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
                let cand = Candidate::from_bib_entry(
                    &canonical,
                    super::super::alternatives::OWN_DOI_SOURCE,
                );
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
                if score >= super::super::alternatives::plausible_floor(min_score) {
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

    /// Tier 1: queries the direct academic APIs concurrently and merges their
    /// candidates in a fixed provider order (see [`super::super::tier1`]).
    async fn resolve_academic_apis(
        client: &Client,
        entry: &BibEntry,
        prepared: &crate::matcher::PreparedEntry<'_>,
        sources: &[String],
        min_score: f64,
        ranking: &mut Ranking,
    ) {
        let registry = crate::transport::global_registry();
        let plan = super::super::tier1::Tier1Plan::new(entry, sources, |u| registry.is_open(u));
        super::super::tier1::resolve(&plan, prepared, min_score, ranking, |provider| {
            super::super::tier1::query_provider(client, entry, provider)
        })
        .await;
    }

    async fn resolve_candidates(
        ctx: &EnrichContext<'_>,
        entry: &BibEntry,
        options: EnrichOptions,
        dead_doi: bool,
    ) -> (Option<Candidate>, f64, Vec<(Candidate, f64)>) {
        let EnrichContext {
            client,
            doi_cache,
            sources,
        } = ctx;
        let EnrichOptions {
            min_score,
            web_search,
            ai,
            ..
        } = options;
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

        let best_doi = ranking
            .best
            .as_ref()
            .and_then(|(c, _)| c.doi.as_deref())
            .map(Matcher::clean_doi);
        let verified = match ranking.best {
            Some((cand, score)) => {
                Self::verify_best(client, doi_cache, entry, &prepared, cand, score, min_score).await
            }
            None => Some((None, 0.0)),
        };
        // doi.org unreachable: record no alternatives either.
        let Some((chosen, score)) = verified else {
            return (None, 0.0, Vec::new());
        };
        let rejected_doi = if chosen.is_none() { best_doi } else { None };
        let considered = super::super::alternatives::screen_considered(
            client,
            doi_cache,
            rejected_doi,
            ranking.considered,
        )
        .await;
        (chosen, score, considered)
    }

    /// Verifies the best candidate's DOI against doi.org and fills gaps from
    /// the record it resolves to. A DOI that fails verification rejects the
    /// candidate, which is then dropped from the alternatives as well. `None`
    /// means doi.org could not be reached: nothing is decided, so a later run
    /// can retry.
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
        if let Some(authors) = super::super::author_names::merge_author_names(
            &cand.authors.join(" and "),
            &verified_cand.authors.join(" and "),
        ) {
            cand.authors = vec![authors];
        }
        Some((Some(cand), verified_score.max(score)))
    }

    pub(crate) fn consider_best(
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
            if let Some(authors) = super::super::author_names::merge_author_names(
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
}

#[cfg(test)]
#[path = "enricher_resolve_tests.rs"]
mod tests;
