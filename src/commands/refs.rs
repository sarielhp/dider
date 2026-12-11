use crate::config::Config;
use crate::fetcher::Fetcher;
use crate::matcher::Matcher;
use crate::models::{BibDatabase, BibEntry};
use crate::pdf_refs_extractor;
use crate::pdf_refs_parser::{self, ParsedReference};
use crate::resolvers::Candidate;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::sync::Semaphore;

pub use super::refs_matcher::*;
pub use super::refs_report::*;
pub use super::refs_sync::*;
pub use super::refs_writer::*;
pub use std::collections::HashSet;

#[derive(Debug, Clone)]
pub enum CitationStatus {
    VerifiedCanonical {
        source: String,
        resolved_title: String,
        is_preprint: bool,
        entry: Option<BibEntry>,
    },
    SemanticMismatch {
        doi: String,
        cited_title: String,
        resolved_title: String,
        resolved_venue: Option<String>,
    },
    FabricatedDOI {
        doi: String,
        status_code: Option<u16>,
    },
    UnindexedOrHallucinated {
        title: String,
        authors: Option<String>,
        year: Option<String>,
    },
    InformalWorkingPaper {
        title: String,
        authors: Option<String>,
        year: Option<String>,
        marker: String,
    },
    OfflineFallback,
}

#[derive(Debug, Clone)]
pub struct ResolvedCitation {
    pub index: usize,
    pub parsed: ParsedReference,
    pub status: CitationStatus,
    pub entry: BibEntry,
}

/// Arguments of `dider bibfile refs`, borrowed from the parsed CLI action.
#[derive(Debug, Clone, Copy)]
pub struct RefsArgs<'a> {
    pub pdf_file: &'a str,
    pub source: &'a [String],
    pub output: Option<&'a str>,
    pub main: bool,
    pub audit: bool,
    pub append: bool,
    pub stdout: bool,
    pub offline: bool,
    pub no_enrich: bool,
    pub no_ai: bool,
    pub force_ocr: bool,
    pub log: Option<&'a str>,
}

pub async fn run(args: &RefsArgs<'_>) -> anyhow::Result<()> {
    let RefsArgs {
        pdf_file,
        output,
        offline,
        log,
        ..
    } = *args;
    let start_time = std::time::Instant::now();
    // Offline must reach the transport layer: every DOI, registry and Gemini
    // request consults the global policy, so flip it for the whole run.
    let previous_offline = crate::transport::current_policy().offline;
    if offline {
        crate::transport::set_global_offline(true);
    }
    let res = run_pipeline(args).await;
    crate::transport::set_global_offline(previous_offline);

    if let Some(log_file) = log {
        let duration_ms = start_time.elapsed().as_millis();
        record_run_log(log_file, pdf_file, output, &res, duration_ms);
    }

    res.map(|_| ())
}

fn validate_refs_inputs(
    pdf_path: &Path,
    main: bool,
    audit: bool,
    stdout: bool,
) -> anyhow::Result<()> {
    anyhow::ensure!(
        pdf_path.exists(),
        "PDF paper file not found: {}",
        pdf_path.display()
    );
    if main {
        let main_bib = Config::get("main_bib").unwrap_or_default();
        if main_bib.is_empty() {
            anyhow::bail!("main_bib is not configured. Run 'dider config set main <path>'");
        }
    }
    if audit {
        eprintln!("==> Auditing citations in '{}'...", pdf_path.display());
    } else if !stdout {
        eprintln!(
            "==> Extracting references from PDF: '{}'...",
            pdf_path.display()
        );
    }
    Ok(())
}

async fn extract_and_parse_references(
    pdf_path: &Path,
    offline: bool,
    no_ai: bool,
    force_ocr: bool,
    stdout: bool,
) -> anyhow::Result<Vec<ParsedReference>> {
    let mut spinner = if stdout {
        None
    } else {
        Some(crate::Spinner::new(format!(
            "Extracting references from '{}'...",
            pdf_path.display()
        )))
    };

    let raw_items =
        pdf_refs_extractor::extract_references(pdf_path, offline || no_ai, force_ocr).await?;
    if raw_items.is_empty() {
        if let Some(ref mut s) = spinner {
            s.warn("No references section detected in PDF");
        }
        return Ok(Vec::new());
    }

    if let Some(ref s) = spinner {
        s.set_message(format!(
            "Parsing {} extracted reference items...",
            raw_items.len()
        ));
    }

    let parsed_refs = parse_reference_items(&raw_items, offline, no_ai).await;
    if let Some(ref mut s) = spinner {
        s.success(format!(
            "Found {} references in '{}'",
            parsed_refs.len(),
            pdf_path.display()
        ));
    }
    Ok(parsed_refs)
}

async fn run_pipeline(args: &RefsArgs<'_>) -> anyhow::Result<RefsPipelineSummary> {
    let RefsArgs {
        pdf_file,
        source,
        output,
        main,
        audit,
        append,
        stdout,
        offline,
        no_enrich,
        no_ai,
        force_ocr,
        log: _,
    } = *args;
    let pdf_path = Path::new(pdf_file);
    validate_refs_inputs(pdf_path, main, audit, stdout)?;

    let parsed_refs =
        extract_and_parse_references(pdf_path, offline, no_ai, force_ocr, stdout).await?;
    if parsed_refs.is_empty() {
        eprintln!("No references section detected in '{}'.", pdf_file);
        return Ok(RefsPipelineSummary::empty());
    }

    let source_db = load_source_db(source).map(Arc::new);
    let mut resolved =
        resolve_all_references(&parsed_refs, source_db.as_ref().map(Arc::clone), offline).await?;

    let (paper_title, paper_doi, paper_verified) =
        attach_paper_entry(pdf_path, output, offline, no_ai, &mut resolved).await;

    if audit {
        print_audit_report(&resolved, pdf_file, paper_title.is_some());
        if output.is_none() && !stdout {
            let (tot, ver) = count_cited_references(&resolved, paper_title.is_some());
            return Ok(RefsPipelineSummary {
                paper_title,
                paper_doi,
                paper_verified,
                total_refs: tot,
                verified_refs: ver,
                output_path: None,
            });
        }
    }

    let opts = WriteResolvedOptions {
        append,
        stdout,
        no_enrich,
        offline,
        no_ai,
        backup: true,
    };
    let target_path = write_resolved_entries(&mut resolved, output, pdf_path, opts).await?;

    if main {
        let config = Config::load();
        let sync_opts = SyncOptions {
            no_enrich,
            no_ai,
            offline,
        };
        sync_to_main_bib(&resolved, sync_opts, &config).await?;
    }

    let (tot, ver) = count_cited_references(&resolved, paper_title.is_some());
    Ok(RefsPipelineSummary {
        paper_title,
        paper_doi,
        paper_verified,
        total_refs: tot,
        verified_refs: ver,
        output_path: target_path.map(|p| p.to_string_lossy().to_string()),
    })
}

async fn attach_paper_entry(
    pdf_path: &Path,
    output: Option<&str>,
    offline: bool,
    no_ai: bool,
    resolved: &mut Vec<ResolvedCitation>,
) -> (Option<String>, Option<String>, bool) {
    if let Some(paper_entry) =
        crate::commands::pdf::extract_paper_single_entry(pdf_path, no_ai, offline).await
    {
        let paper_title = paper_entry.fields.get("title").cloned();
        let paper_doi = paper_entry.fields.get("doi").cloned();
        let paper_verified = paper_entry.fields.contains_key("doi") && !offline;

        let paper_res = build_paper_resolved_citation(paper_entry, pdf_path, output, offline);
        resolved.insert(0, paper_res);
        (paper_title, paper_doi, paper_verified)
    } else {
        (None, None, false)
    }
}

fn count_cited_references(resolved: &[ResolvedCitation], has_paper: bool) -> (usize, usize) {
    let cited = cited_references(resolved, has_paper);
    let verified = cited
        .iter()
        .filter(|r| {
            matches!(
                &r.status,
                CitationStatus::VerifiedCanonical { entry: Some(_), .. }
            )
        })
        .count();
    (cited.len(), verified)
}

fn record_run_log(
    log_file: &str,
    pdf_file: &str,
    output: Option<&str>,
    res: &anyhow::Result<RefsPipelineSummary>,
    duration_ms: u128,
) {
    let now = jiff::Timestamp::now().to_string();
    let stats = match res {
        Ok(summary) => {
            let total = summary.total_refs;
            let verified = summary.verified_refs;
            let unverified = total.saturating_sub(verified);
            let rate = if total > 0 {
                (verified as f64) / (total as f64)
            } else {
                0.0
            };
            let status = if total == 0 {
                "no_references".to_string()
            } else {
                "success".to_string()
            };
            RefsRunLog {
                timestamp: now,
                pdf: pdf_file.to_string(),
                paper_title: summary.paper_title.clone(),
                paper_doi: summary.paper_doi.clone(),
                paper_verified: summary.paper_verified,
                total_refs: total,
                verified_refs: verified,
                unverified_refs: unverified,
                verification_rate: rate,
                duration_ms,
                output_bib: summary.output_path.clone(),
                status,
                error: None,
            }
        }
        Err(err) => RefsRunLog {
            timestamp: now,
            pdf: pdf_file.to_string(),
            paper_title: None,
            paper_doi: None,
            paper_verified: false,
            total_refs: 0,
            verified_refs: 0,
            unverified_refs: 0,
            verification_rate: 0.0,
            duration_ms,
            output_bib: output.map(|s| s.to_string()),
            status: "error".to_string(),
            error: Some(err.to_string()),
        },
    };

    if let Err(e) = append_run_log(Path::new(log_file), &stats) {
        eprintln!("Warning: Failed to write to log file '{}': {}", log_file, e);
    }
}

fn append_run_log(log_path: &Path, stats: &RefsRunLog) -> anyhow::Result<()> {
    use std::io::Write;
    if let Some(parent) = log_path.parent()
        && !parent.as_os_str().is_empty()
    {
        let _ = std::fs::create_dir_all(parent);
    }
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log_path)?;
    let line = serde_json::to_string(stats)?;
    writeln!(file, "{}", line)?;
    Ok(())
}

fn build_paper_resolved_citation(
    mut entry: BibEntry,
    pdf_path: &Path,
    output: Option<&str>,
    offline: bool,
) -> ResolvedCitation {
    let target_path = output.map_or_else(|| default_output_path(pdf_path), PathBuf::from);
    let rel_file = crate::pdf_extractor::compute_relative_pdf_path(&target_path, pdf_path);
    entry.fields.insert("file".to_string(), rel_file);

    let is_verified = entry.fields.contains_key("doi") && !offline;
    let status = if is_verified {
        CitationStatus::VerifiedCanonical {
            source: "paper metadata".to_string(),
            resolved_title: entry.fields.get("title").cloned().unwrap_or_default(),
            is_preprint: false,
            entry: Some(entry.clone()),
        }
    } else {
        CitationStatus::OfflineFallback
    };

    ResolvedCitation {
        index: 0,
        parsed: ParsedReference {
            raw: format!("Paper: {}", entry.fields.get("title").unwrap_or(&entry.key)),
            title: entry.fields.get("title").cloned(),
            authors: entry.fields.get("author").cloned(),
            year: entry.fields.get("year").cloned(),
            doi: entry.fields.get("doi").cloned(),
            ..Default::default()
        },
        status,
        entry,
    }
}

fn load_source_db(source: &[String]) -> Option<BibDatabase> {
    if source.is_empty() {
        let main_bib = Config::get("main_bib").unwrap_or_default();
        if !main_bib.is_empty() {
            let p = Path::new(&main_bib);
            if p.exists()
                && let Ok(db) = crate::commands::extract::load_sources(&[main_bib])
            {
                return Some(db);
            }
        }
    } else {
        match crate::commands::extract::load_sources(source) {
            Ok(db) => return Some(db),
            Err(e) => eprintln!("Warning: Failed to load source bibliographies: {e}"),
        }
    }
    None
}

async fn escalate_suspicious_references(
    parsed: &mut [ParsedReference],
    offline: bool,
    no_ai: bool,
) {
    if offline || no_ai || !Config::ai_enabled() || Config::gemini_api_key_resolved().is_none() {
        return;
    }

    let mut suspicious_indices = Vec::new();
    let mut suspicious_raw = Vec::new();
    for (idx, p) in parsed.iter().enumerate() {
        if pdf_refs_parser::is_suspicious_reference(p) {
            suspicious_indices.push(idx);
            suspicious_raw.push(p.raw.clone());
        }
    }

    if suspicious_raw.is_empty() {
        return;
    }

    if let Some(ai_parsed) = crate::ai::GeminiRefsParser::batch_parse(&suspicious_raw).await {
        for (target_idx, fixed) in suspicious_indices.into_iter().zip(ai_parsed) {
            if let Some(item) = parsed.get_mut(target_idx) {
                *item = fixed;
            }
        }
    }
}

async fn parse_reference_items(
    raw_items: &[String],
    offline: bool,
    no_ai: bool,
) -> Vec<ParsedReference> {
    let mut parsed: Vec<ParsedReference> = raw_items
        .iter()
        .map(|s| pdf_refs_parser::parse_reference(s))
        .collect();

    escalate_suspicious_references(&mut parsed, offline, no_ai).await;
    parsed
}

fn try_match_local_dblp(parsed: &ParsedReference) -> Option<(Candidate, BibEntry)> {
    if crate::config::is_nocfg() {
        return None;
    }
    let title = parsed.title.as_deref()?;
    if !crate::resolvers::is_plausible_title(title) {
        return None;
    }
    let db_path = crate::dblp_local::dblp_db_path();
    let cands =
        crate::dblp_local::query_local_dblp(&db_path, title, parsed.authors.as_deref(), 10).ok()?;

    let best = find_best_matching_candidate(
        &cands,
        title,
        parsed.authors.as_deref(),
        parsed.year.as_deref(),
        0.85,
    )?;

    let mut entry = best.synthesize_entry();
    ensure_standard_key(&mut entry);
    Some((best, entry))
}

fn resolve_pass1_single(
    index: usize,
    parsed: &ParsedReference,
    source_db: Option<&BibDatabase>,
    source_index: Option<&crate::merger::MergeIndex>,
) -> Option<ResolvedCitation> {
    if let (Some(db), Some(idx)) = (source_db, source_index) {
        let matched_opt = if let Some(ref k) = parsed.key {
            db.get(k).or_else(|| find_in_source_db(parsed, db, idx))
        } else {
            find_in_source_db(parsed, db, idx)
        };
        if let Some(matched) = matched_opt {
            let is_unverified = matched.key.starts_with("UNVERIFIED-")
                || matched
                    .fields
                    .get("dider_note")
                    .is_some_and(|n| n.to_lowercase().contains("unverified"))
                || !matched.fields.contains_key("doi");
            if !is_unverified {
                let entry = matched.clone();
                let status = CitationStatus::VerifiedCanonical {
                    entry: Some(entry.clone()),
                    source: "local source bibliography".to_string(),
                    resolved_title: entry.fields.get("title").cloned().unwrap_or_default(),
                    is_preprint: false,
                };
                return Some(ResolvedCitation {
                    index,
                    parsed: parsed.clone(),
                    status,
                    entry,
                });
            }
        }
    }

    if let Some((best, entry)) = try_match_local_dblp(parsed) {
        let resolved_title = best
            .title
            .unwrap_or_else(|| parsed.title.clone().unwrap_or_default());
        let status = CitationStatus::VerifiedCanonical {
            entry: Some(entry.clone()),
            source: "dblp".to_string(),
            resolved_title,
            is_preprint: false,
        };
        return Some(ResolvedCitation {
            index,
            parsed: parsed.clone(),
            status,
            entry,
        });
    }

    None
}

fn format_title_snippet(title_snippet: &str) -> String {
    if title_snippet.len() > 35 {
        let cut = title_snippet.floor_char_boundary(32);
        format!("{}...", &title_snippet[..cut])
    } else {
        title_snippet.to_string()
    }
}

fn resolve_pass1_all(
    refs: &[ParsedReference],
    source_db: Option<&BibDatabase>,
    source_index: Option<&crate::merger::MergeIndex>,
    progress: Option<&crate::ProgressHandle>,
) -> (Vec<ResolvedCitation>, Vec<(usize, ParsedReference)>) {
    let mut verified = Vec::new();
    let mut pending = Vec::new();
    let total = refs.len();

    for (idx, parsed) in refs.iter().enumerate() {
        let index = idx + 1;
        if let Some(p) = progress {
            let title_snippet = parsed.title.as_deref().unwrap_or(&parsed.raw);
            let snippet = format_title_snippet(title_snippet);
            p.set_message(format!(
                "Resolving references (Pass 1: local cache) ({index}/{total}): {snippet}"
            ));
        }
        if let Some(res) = resolve_pass1_single(index, parsed, source_db, source_index) {
            verified.push(res);
        } else {
            pending.push((index, parsed.clone()));
        }
    }

    (verified, pending)
}

async fn resolve_pass2_unverified(
    pending: Vec<(usize, ParsedReference)>,
    source_db: Option<Arc<BibDatabase>>,
    source_index: Option<Arc<crate::merger::MergeIndex>>,
    client: Option<Arc<reqwest::Client>>,
    progress: Option<crate::ProgressHandle>,
) -> anyhow::Result<Vec<ResolvedCitation>> {
    let semaphore = Arc::new(Semaphore::new(5));
    let total = pending.len();
    let completed = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let mut join_set = tokio::task::JoinSet::new();

    for (seq, (index, parsed)) in pending.into_iter().enumerate() {
        let sem = Arc::clone(&semaphore);
        let client_clone = client.clone();
        let db_clone = source_db.as_ref().map(Arc::clone);
        let index_clone = source_index.as_ref().map(Arc::clone);
        let completed_clone = Arc::clone(&completed);
        let progress_clone = progress.clone();
        let title_snippet = parsed.title.as_deref().unwrap_or(&parsed.raw);
        let snippet = format_title_snippet(title_snippet);

        join_set.spawn(async move {
            let _permit = sem.acquire().await;
            let res = resolve_single_citation(
                index,
                parsed,
                db_clone,
                index_clone,
                client_clone.as_deref(),
            )
            .await;
            let count = completed_clone.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
            if let Some(ref p) = progress_clone {
                p.set_message(format!(
                    "Resolving online references ({count}/{total}): {snippet}"
                ));
            }
            (seq, res)
        });
    }

    let mut indexed_results = Vec::with_capacity(total);
    while let Some(res) = join_set.join_next().await {
        let (seq, citation) = res?;
        indexed_results.push((seq, citation));
    }
    indexed_results.sort_by_key(|(seq, _)| *seq);
    let results = indexed_results.into_iter().map(|(_, c)| c).collect();
    Ok(results)
}

pub(crate) async fn resolve_all_references(
    refs: &[ParsedReference],
    source_db: Option<Arc<BibDatabase>>,
    offline: bool,
) -> anyhow::Result<Vec<ResolvedCitation>> {
    let source_index = source_db
        .as_ref()
        .map(|db| Arc::new(crate::merger::MergeIndex::build(db)));

    let mut spinner = crate::Spinner::new(format!(
        "Resolving {} references (Pass 1: local cache)...",
        refs.len()
    ));

    let handle = spinner.handle();
    let (mut verified, pending) = resolve_pass1_all(
        refs,
        source_db.as_deref(),
        source_index.as_deref(),
        Some(&handle),
    );

    if pending.is_empty() {
        spinner.success(format!("Resolved all {} references locally", refs.len()));
        verified.sort_by_key(|r| r.index);
        return Ok(verified);
    }

    if offline {
        spinner.warn(format!(
            "Resolved {}/{} references locally (offline mode)",
            verified.len(),
            refs.len()
        ));
        let pass2_results =
            resolve_pass2_unverified(pending, source_db, source_index, None, None).await?;
        verified.extend(pass2_results);
        verified.sort_by_key(|r| r.index);
        return Ok(verified);
    }

    spinner.set_message(format!(
        "Resolving online references (0/{})...",
        pending.len()
    ));

    let client = Fetcher::build_resilient_client().ok().map(Arc::new);
    let handle = spinner.handle();
    let pass2_results =
        resolve_pass2_unverified(pending, source_db, source_index, client, Some(handle)).await?;
    spinner.success(format!("Resolved {} references", refs.len()));
    verified.extend(pass2_results);
    verified.sort_by_key(|r| r.index);
    Ok(verified)
}

async fn resolve_single_citation(
    index: usize,
    parsed: ParsedReference,
    source_db: Option<Arc<BibDatabase>>,
    source_index: Option<Arc<crate::merger::MergeIndex>>,
    client: Option<&reqwest::Client>,
) -> ResolvedCitation {
    if let (Some(ref db), Some(ref idx)) = (source_db, source_index) {
        let matched_opt = if let Some(ref k) = parsed.key {
            db.get(k).or_else(|| find_in_source_db(&parsed, db, idx))
        } else {
            find_in_source_db(&parsed, db, idx)
        };
        if let Some(matched) = matched_opt {
            return resolve_source_match(index, parsed, matched, client).await;
        }
    }

    let status = match client {
        Some(c) => resolve_online(&parsed, c).await,
        None => resolve_offline(&parsed),
    };

    let entry = match &status {
        CitationStatus::VerifiedCanonical { entry: Some(e), .. } => e.clone(),
        _ => parsed.synthesize_entry(),
    };

    ResolvedCitation {
        index,
        parsed,
        status,
        entry,
    }
}

fn find_in_source_db<'a>(
    parsed: &ParsedReference,
    source_db: &'a BibDatabase,
    source_index: &crate::merger::MergeIndex,
) -> Option<&'a BibEntry> {
    let candidate = parsed.synthesize_entry();
    source_index.find_duplicate_entry(&candidate, source_db)
}

async fn resolve_source_match(
    index: usize,
    parsed: ParsedReference,
    matched: &BibEntry,
    client: Option<&reqwest::Client>,
) -> ResolvedCitation {
    let is_unverified = matched.key.starts_with("UNVERIFIED-")
        || matched
            .fields
            .get("dider_note")
            .is_some_and(|n| n.to_lowercase().contains("unverified"))
        || !matched.fields.contains_key("doi");

    if is_unverified && let Some(c) = client {
        let online_status = resolve_online(&parsed, c).await;
        if let CitationStatus::VerifiedCanonical {
            entry: Some(canonical),
            source,
            is_preprint,
            ..
        } = online_status
        {
            let mut entry = matched.clone();
            apply_field_enrichment(&mut entry, &canonical);
            if !is_preprint {
                entry.fields.insert(
                    "dider_note".to_string(),
                    format!(
                        "Originally cited as: {:?}. Upgraded to canonical publication via {}.",
                        parsed.raw, source
                    ),
                );
            }
            let status = CitationStatus::VerifiedCanonical {
                entry: Some(entry.clone()),
                source,
                resolved_title: entry.fields.get("title").cloned().unwrap_or_default(),
                is_preprint,
            };
            return ResolvedCitation {
                index,
                parsed,
                status,
                entry,
            };
        }
    }

    let entry = matched.clone();
    let status = CitationStatus::VerifiedCanonical {
        entry: Some(entry.clone()),
        source: "local source bibliography".to_string(),
        resolved_title: entry.fields.get("title").cloned().unwrap_or_default(),
        is_preprint: false,
    };
    ResolvedCitation {
        index,
        parsed,
        status,
        entry,
    }
}

fn resolve_offline(parsed: &ParsedReference) -> CitationStatus {
    if parsed.is_informal {
        CitationStatus::InformalWorkingPaper {
            title: parsed.title.clone().unwrap_or_default(),
            authors: parsed.authors.clone(),
            year: parsed.year.clone(),
            marker: "Informal / Working Paper".to_string(),
        }
    } else {
        CitationStatus::OfflineFallback
    }
}

async fn resolve_online(parsed: &ParsedReference, client: &reqwest::Client) -> CitationStatus {
    if let Some(doi) = &parsed.doi {
        return resolve_doi_identifier(doi, parsed, client).await;
    }

    if let Some(title) = &parsed.title
        && !title.is_empty()
        && crate::resolvers::is_plausible_title(title)
    {
        let status = resolve_by_search(parsed, client).await;
        if matches!(&status, CitationStatus::VerifiedCanonical { .. }) {
            return status;
        }
    }

    if let Some(arxiv) = &parsed.arxiv_id {
        return resolve_arxiv_identifier(arxiv, parsed, client).await;
    }

    if parsed.is_informal {
        return CitationStatus::InformalWorkingPaper {
            title: parsed.title.clone().unwrap_or_default(),
            authors: parsed.authors.clone(),
            year: parsed.year.clone(),
            marker: "Informal / Working Paper".to_string(),
        };
    }

    CitationStatus::UnindexedOrHallucinated {
        title: parsed.title.clone().unwrap_or_else(|| parsed.raw.clone()),
        authors: parsed.authors.clone(),
        year: parsed.year.clone(),
    }
}

async fn resolve_doi_identifier(
    doi: &str,
    parsed: &ParsedReference,
    client: &reqwest::Client,
) -> CitationStatus {
    match Fetcher::fetch_doi_with_client(client, doi).await {
        Ok(Some(entry)) => evaluate_doi_match(doi, entry, parsed),
        Ok(None) => CitationStatus::FabricatedDOI {
            doi: doi.to_string(),
            status_code: Some(404),
        },
        Err(e) if e.to_string().contains("404") => CitationStatus::FabricatedDOI {
            doi: doi.to_string(),
            status_code: Some(404),
        },
        Err(_) => CitationStatus::UnindexedOrHallucinated {
            title: parsed.title.clone().unwrap_or_else(|| parsed.raw.clone()),
            authors: parsed.authors.clone(),
            year: parsed.year.clone(),
        },
    }
}

fn is_preprint_or_informal(parsed: &ParsedReference) -> bool {
    if parsed.is_informal || parsed.arxiv_id.is_some() {
        return true;
    }
    if let Some(v) = &parsed.venue {
        let v_lower = v.to_lowercase();
        if v_lower.contains("tech")
            || v_lower.contains("report")
            || v_lower.contains("preprint")
            || v_lower.contains("arxiv")
            || v_lower.contains("working paper")
        {
            return true;
        }
    }
    let raw_lower = parsed.raw.to_lowercase();
    raw_lower.contains("technical report")
        || raw_lower.contains("tech rep")
        || raw_lower.contains("tech. rep")
        || raw_lower.contains("preprint")
        || raw_lower.contains("arxiv")
        || raw_lower.contains("working paper")
}

fn evaluate_doi_match(doi: &str, mut entry: BibEntry, parsed: &ParsedReference) -> CitationStatus {
    let resolved_title = entry.fields.get("title").cloned().unwrap_or_default();
    let sim = Matcher::score_similarity(&resolved_title, parsed.title.as_deref().unwrap_or(""));
    let text_sim = Matcher::score_similarity(&resolved_title, &parsed.raw);
    let max_sim = sim.max(text_sim);

    let is_verified_match = if max_sim >= 0.65 {
        true
    } else if max_sim < 0.40 {
        false
    } else {
        check_author_overlap(&entry, parsed.authors.as_deref())
    };

    if is_verified_match {
        let is_preprint = entry.entry_type == "misc"
            || entry
                .fields
                .get("journal")
                .is_some_and(|j| j.to_lowercase().contains("arxiv"))
            || doi.to_lowercase().contains("arxiv");

        if !is_preprint && is_preprint_or_informal(parsed) {
            entry.fields.insert(
                "dider_note".to_string(),
                format!(
                    "Originally cited as: {:?}. Upgraded to canonical publication via doi.",
                    parsed.raw
                ),
            );
        }
        ensure_standard_key(&mut entry);
        CitationStatus::VerifiedCanonical {
            source: "doi".to_string(),
            resolved_title,
            is_preprint,
            entry: Some(entry),
        }
    } else {
        CitationStatus::SemanticMismatch {
            doi: doi.to_string(),
            cited_title: parsed.title.clone().unwrap_or_else(|| parsed.raw.clone()),
            resolved_title,
            resolved_venue: entry
                .fields
                .get("journal")
                .or(entry.fields.get("booktitle"))
                .cloned(),
        }
    }
}

async fn resolve_arxiv_identifier(
    arxiv_id: &str,
    parsed: &ParsedReference,
    _client: &reqwest::Client,
) -> CitationStatus {
    match Fetcher::fetch_arxiv(arxiv_id).await {
        Ok(Some(entry)) => {
            let resolved_title = entry.fields.get("title").cloned().unwrap_or_default();
            let sim =
                Matcher::score_similarity(&resolved_title, parsed.title.as_deref().unwrap_or(""));
            let max_sim = sim.max(Matcher::score_similarity(&resolved_title, &parsed.raw));

            if max_sim >= 0.55 {
                CitationStatus::VerifiedCanonical {
                    source: "arxiv".to_string(),
                    resolved_title,
                    is_preprint: true,
                    entry: Some(entry),
                }
            } else {
                CitationStatus::SemanticMismatch {
                    doi: format!("arXiv:{}", arxiv_id),
                    cited_title: parsed.title.clone().unwrap_or_else(|| parsed.raw.clone()),
                    resolved_title,
                    resolved_venue: Some("arXiv preprint".to_string()),
                }
            }
        }
        Ok(None) => CitationStatus::FabricatedDOI {
            doi: format!("arXiv:{}", arxiv_id),
            status_code: Some(404),
        },
        Err(_) => CitationStatus::UnindexedOrHallucinated {
            title: parsed.title.clone().unwrap_or_else(|| parsed.raw.clone()),
            authors: parsed.authors.clone(),
            year: parsed.year.clone(),
        },
    }
}

async fn search_all_registries(
    parsed: &ParsedReference,
    client: &reqwest::Client,
    title: &str,
) -> Option<Candidate> {
    let candidates =
        crate::resolvers::resolve_by_search(client, title, parsed.authors.as_deref()).await;

    let mut best = find_best_matching_candidate(
        &candidates,
        title,
        parsed.authors.as_deref(),
        parsed.year.as_deref(),
        0.80,
    );

    let is_book_query = parsed.synthesize_entry().entry_type == "book";
    if best.is_none() || is_book_query {
        let ol_candidates = crate::openlibrary::OpenLibraryResolver::resolve_by_query(
            client,
            title,
            parsed.authors.as_deref(),
        )
        .await;
        if let Some(ol_best) = find_best_matching_candidate(
            &ol_candidates,
            title,
            parsed.authors.as_deref(),
            parsed.year.as_deref(),
            0.75,
        ) && (best.is_none() || is_book_query)
        {
            best = Some(ol_best);
        }
    }
    best
}

async fn resolve_by_search(parsed: &ParsedReference, client: &reqwest::Client) -> CitationStatus {
    let title = match &parsed.title {
        Some(t) if !t.is_empty() && crate::resolvers::is_plausible_title(t) => t,
        _ => {
            return CitationStatus::UnindexedOrHallucinated {
                title: parsed.title.clone().unwrap_or_else(|| parsed.raw.clone()),
                authors: parsed.authors.clone(),
                year: parsed.year.clone(),
            };
        }
    };

    if let Some(best) = search_all_registries(parsed, client, title).await {
        let is_preprint = best.url.as_ref().is_some_and(|u| u.contains("arxiv"))
            || best
                .doi
                .as_ref()
                .is_some_and(|d| d.to_lowercase().contains("arxiv"));
        let resolved_title = best.title.clone().unwrap_or_else(|| title.clone());
        let mut entry = resolve_candidate_entry(&best, client).await;

        if let Some(ref mut e) = entry
            && !is_preprint
            && (best.source == "crossref" || best.source == "dblp" || best.source == "openlibrary")
        {
            e.fields.insert(
                "dider_note".to_string(),
                format!(
                    "Originally cited as: {:?}. Upgraded to canonical publication via {}.",
                    parsed.raw, best.source
                ),
            );
        }

        CitationStatus::VerifiedCanonical {
            source: best.source,
            resolved_title,
            is_preprint,
            entry,
        }
    } else {
        CitationStatus::UnindexedOrHallucinated {
            title: title.clone(),
            authors: parsed.authors.clone(),
            year: parsed.year.clone(),
        }
    }
}

#[cfg(test)]
#[path = "refs_tests.rs"]
mod tests;
