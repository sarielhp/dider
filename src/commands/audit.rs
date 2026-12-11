use crate::enricher::{DoiCache, DoiLookup, Enricher};
use crate::fetcher::Fetcher;
use crate::formatter;
use crate::matcher::Matcher;
use crate::models::{BibDatabase, BibEntry};
use crate::resolvers::{
    apply_consensus_fixes, audit_title_similarity, check_author_mismatch, verify_by_consensus,
};
use crate::shortcut_registry::ShortcutRegistry;
use anyhow::Context;
use clap::Args;
use std::path::Path;
use std::sync::Arc;

#[derive(Args, Debug, Clone)]
pub struct AuditArgs {
    #[arg(help = "Path to .bib file to audit")]
    pub file: String,

    #[arg(
        short = 'c',
        long = "dry-run",
        conflicts_with = "output",
        help = "Preview report without modifying files"
    )]
    pub dry_run: bool,

    #[arg(short = 'r', long = "reset", help = "Re-audit from clean copy")]
    pub reset: bool,

    #[arg(short = 'o', long = "output", help = "Write output to specified file")]
    pub output: Option<String>,

    #[arg(long = "no-backup", help = "Skip creating .bak file")]
    pub no_backup: bool,

    #[arg(
        long = "keep-junk-fields",
        help = "Do not strip crawler metadata fields"
    )]
    pub keep_junk_fields: bool,

    #[arg(
        short = 't',
        long = "threads",
        default_value_t = 5,
        help = "Number of worker threads"
    )]
    pub threads: usize,

    #[arg(
        short = 's',
        long = "sources",
        help = "Comma-separated sources (dblp,crossref,...)",
        long_help = "Comma-separated sources (dblp,crossref,arxiv,openalex,semanticscholar)"
    )]
    pub sources: Option<String>,
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub enum AuditStatus {
    Verified {
        source: String,
        resolved_title: String,
        fixed_doi: Option<String>,
    },
    Unverified {
        reason: String,
    },
    Hallucination(HallucinationReason),
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub enum HallucinationReason {
    SemanticMismatch {
        identifier: String,
        cited_title: String,
        resolved_title: String,
        resolved_venue: Option<String>,
    },
    FabricatedDOI {
        doi: String,
        status_code: Option<u16>,
    },
}

#[derive(Debug, Clone)]
pub struct AuditedItem {
    pub entry: BibEntry,
    pub status: AuditStatus,
    pub banner: Option<String>,
}

pub async fn run(args: AuditArgs) -> anyhow::Result<()> {
    let raw_path = Path::new(&args.file);
    if !raw_path.exists() {
        eprintln!(
            "{}",
            crate::ui::error(&format!("file not found: {}", args.file))
        );
        std::process::exit(1);
    }
    let target_path = crate::fs_utils::resolved_write_target(raw_path)?;
    let should_in_place = !args.dry_run && args.output.is_none();

    let _lock = if should_in_place {
        Some(crate::fs_utils::lock_file_exclusive(&target_path)?)
    } else {
        None
    };

    let content = std::fs::read_to_string(&target_path)
        .with_context(|| format!("failed to read '{}'", target_path.display()))?;

    let effective_content = if args.reset {
        clean_content_for_reset(&content, args.keep_junk_fields)?
    } else {
        content
    };

    let (output_content, audited_items) = run_audit_pipeline(&args, &effective_content).await?;
    write_or_print_results(&args, &target_path, &output_content, &audited_items)
}

pub fn clean_content_for_reset(content: &str, keep_junk: bool) -> anyhow::Result<String> {
    let (mut db, _) = crate::commands::fix::fix_and_parse(content, !keep_junk)?;
    for entry in &mut db.entries {
        reset_entry_dider_fields(entry);
    }
    drop_dider_generated_comments(&mut db);
    Ok(crate::formatter::format_bibliography_with_options(
        &db, !keep_junk,
    ))
}

/// Every comment line `dider audit` writes starts with this sentinel, so a
/// later run can drop exactly its own lines and nothing the user wrote.
pub(crate) const AUDIT_COMMENT_SENTINEL: &str = "%% dider-audit:";

const LEGACY_SECTION_SEPARATOR: &str =
    "% =============================================================================";
const LEGACY_BANNER_SEPARATOR: &str =
    "% !!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!";

/// Exact section titles written by earlier dider versions (no sentinel).
static LEGACY_SECTION_TITLE_RE: std::sync::LazyLock<regex::Regex> =
    std::sync::LazyLock::new(|| {
        regex::Regex::new(concat!(
            r"^% [1-4]\. (?:VERIFIED & CANONICAL ENTRIES",
            r"|VERIFIED ENTRIES \(Ready for production use\)",
            r"|HISTORICAL / CLASSICAL WORKS \(<1950, Manual archive check\)",
            r"|UNVERIFIED / UNINDEXED ENTRIES \(Needs manual review\)",
            r"|SUSPECT / PROVEN HALLUCINATIONS \(Action required\)) \(\d+\)$"
        ))
        .unwrap()
    });

/// Recognizes a single comment line emitted by `dider audit` itself: any
/// line carrying [`AUDIT_COMMENT_SENTINEL`], plus the exact section
/// separator and section titles of earlier versions. Never a prefix match on
/// ordinary `%` text: every other comment is the user's and is kept verbatim.
pub(crate) fn is_dider_generated_comment_line(line: &str) -> bool {
    let line = line.trim();
    line.starts_with(AUDIT_COMMENT_SENTINEL)
        || line == LEGACY_SECTION_SEPARATOR
        || LEGACY_SECTION_TITLE_RE.is_match(line)
}

/// A parsed comment item is dider-generated when every one of its non-empty
/// lines is; comments are stored line-granular by the parser, but multi-line
/// blobs are handled too.
pub(crate) fn is_dider_generated_comment(comment: &str) -> bool {
    let mut lines = comment.lines().filter(|l| !l.trim().is_empty());
    let Some(first) = lines.next() else {
        return false;
    };
    is_dider_generated_comment_line(first) && lines.all(is_dider_generated_comment_line)
}

/// Marks the six-line hallucination banners of earlier versions: an exact
/// `!` separator, an exact `[HALLUCINATION: ...]` tag, the cited line, one
/// detail line, the action line and a closing exact separator. Only that
/// complete shape is recognized; a lone line of the same text is kept.
fn mark_legacy_banners(comments: &[String], drop: &mut [bool]) {
    const TAGS: [&str; 2] = [
        "% [HALLUCINATION: SEMANTIC IDENTIFIER MISMATCH]",
        "% [HALLUCINATION: FABRICATED DOI]",
    ];
    let line = |i: usize| comments[i].trim();
    for start in 0..comments.len().saturating_sub(5) {
        if line(start) == LEGACY_BANNER_SEPARATOR
            && TAGS.contains(&line(start + 1))
            && line(start + 2).starts_with("% Cited: \"")
            && line(start + 4).starts_with("% Action: ")
            && line(start + 5) == LEGACY_BANNER_SEPARATOR
        {
            drop[start..=start + 5].fill(true);
        }
    }
}

/// Drops dider-generated lines from the file-level comments and from the
/// comments attached above each entry (banners sit right above entries).
fn drop_dider_generated_comments(db: &mut BibDatabase) {
    retain_user_comments(&mut db.comments);
    for entry in &mut db.entries {
        retain_user_comments(&mut entry.leading_comments);
    }
}

fn retain_user_comments(comments: &mut Vec<String>) {
    let mut drop: Vec<bool> = comments
        .iter()
        .map(|c| is_dider_generated_comment(c))
        .collect();
    mark_legacy_banners(comments, &mut drop);
    let mut flags = drop.into_iter();
    comments.retain(|_| !flags.next().unwrap_or(false));
}

pub(crate) fn reset_entry_dider_fields(entry: &mut BibEntry) {
    if let Some(wrong_doi) = entry.fields.remove("doi_wrong")
        && !entry.fields.contains_key("doi")
    {
        entry.fields.insert("doi".to_string(), wrong_doi);
    }
    entry.fields.retain(|k, _| !k.starts_with("dider_"));
}

async fn run_audit_pipeline(
    args: &AuditArgs,
    content: &str,
) -> anyhow::Result<(String, Vec<AuditedItem>)> {
    // Stage 1: Syntax & entity normalization
    let (mut db, _fix_report) =
        crate::commands::fix::fix_and_parse(content, !args.keep_junk_fields)?;
    drop_dider_generated_comments(&mut db);

    // Stage 1b: Collapse duplicate entries before any network verification
    let dedup = crate::dedup::remove_duplicates(&mut db);
    for line in crate::dedup::summarize(&dedup) {
        eprintln!("{}", crate::ui::warning(&line));
    }

    // Stage 2: Registry verification & hallucination audit
    let client = Arc::new(Fetcher::build_resilient_client()?);
    let src_list = Arc::new(audit_sources(args.sources.as_deref()));
    let doi_cache = DoiCache::new();
    let mut audited_items = verify_all_entries(
        &db.entries,
        client.clone(),
        src_list,
        args.threads,
        &doi_cache,
    )
    .await?;

    // Stage 3: Metadata enrichment & field stamping
    enrich_and_stamp_entries(&mut audited_items, args, client).await?;

    // Stage 4: Triage partitioning & formatting
    let shortcuts = ShortcutRegistry::load(None);
    let output_content = partition_and_format_bibliography(
        &audited_items,
        &shortcuts,
        !args.keep_junk_fields,
        &mut db,
    );

    Ok((output_content, audited_items))
}

/// Registries `dider audit` queries: `requested` (comma-separated) or the
/// default set, which includes AI only when it is enabled.
pub(crate) fn audit_sources(requested: Option<&str>) -> Vec<String> {
    let base = "dblp,crossref,arxiv,openalex,semanticscholar,openlibrary,wikipedia,gallica";
    let default = if crate::config::Config::load().enable_ai {
        format!("{base},gemini_ai")
    } else {
        base.to_string()
    };
    let list = requested.map_or(default, str::to_string);
    list.split(',').map(|s| s.trim().to_string()).collect()
}

pub(crate) async fn verify_all_entries(
    entries: &[BibEntry],
    client: Arc<reqwest::Client>,
    sources: Arc<Vec<String>>,
    threads: usize,
    doi_cache: &DoiCache,
) -> anyhow::Result<Vec<AuditedItem>> {
    let initial_sources: Arc<Vec<String>> = Arc::new(
        sources
            .iter()
            .filter(|s| !s.eq_ignore_ascii_case("gemini_ai") && !s.eq_ignore_ascii_case("ai"))
            .cloned()
            .collect(),
    );

    let mut join_set = tokio::task::JoinSet::new();
    let sem = Arc::new(tokio::sync::Semaphore::new(threads.max(1)));
    let total = entries.len();
    let mut results = Vec::with_capacity(total);
    results.resize_with(total, || None);

    for (idx, entry) in entries.iter().enumerate() {
        let sem_clone = sem.clone();
        let client_clone = client.clone();
        let sources_clone = initial_sources.clone();
        let entry_clone = entry.clone();
        let cache_clone = doi_cache.clone();

        join_set.spawn(async move {
            // INVARIANT: Semaphore is never closed in this process; acquire succeeds
            let _permit = sem_clone.acquire().await.expect("semaphore is open"); // INVARIANT: Semaphore is never closed
            let audited =
                audit_single_entry(entry_clone, &client_clone, &sources_clone, &cache_clone).await;
            (idx, audited)
        });
    }

    while let Some(res) = join_set.join_next().await {
        let (idx, audited) = res.map_err(|e| anyhow::anyhow!("Audit worker task failed: {e}"))?;
        results[idx] = Some(audited);
    }

    let mut audited_items: Vec<AuditedItem> = results.into_iter().flatten().collect();
    batch_verify_unverified_items(&mut audited_items, &client, &sources).await;
    Ok(audited_items)
}

async fn batch_verify_unverified_items(
    audited_items: &mut [AuditedItem],
    client: &reqwest::Client,
    sources: &[String],
) {
    let ai_enabled = sources
        .iter()
        .any(|s| s.eq_ignore_ascii_case("gemini_ai") || s.eq_ignore_ascii_case("ai"))
        && crate::transport::current_policy().can_request_ai()
        && !crate::ai::is_gemini_circuit_open();

    if !ai_enabled {
        return;
    }

    let mut unverified_indices = Vec::new();
    let mut unverified_entries = Vec::new();

    for (idx, item) in audited_items.iter().enumerate() {
        if matches!(item.status, AuditStatus::Unverified { .. }) {
            unverified_indices.push(idx);
            unverified_entries.push(item.entry.clone());
        }
    }

    if unverified_entries.is_empty() {
        return;
    }

    let candidates =
        crate::ai::GeminiResolver::batch_verify_papers(client, &unverified_entries).await;

    for (cand_opt, &orig_idx) in candidates.into_iter().zip(unverified_indices.iter()) {
        if let Some(cand) = cand_opt {
            apply_consensus_fixes(&mut audited_items[orig_idx].entry, &cand);
            let resolved_title = cand.title.clone().unwrap_or_default();
            audited_items[orig_idx].status = AuditStatus::Verified {
                source: "gemini_ai".to_string(),
                resolved_title,
                fixed_doi: cand.doi.clone(),
            };
            cleanup_audit_entry_fields(
                &mut audited_items[orig_idx].entry,
                &audited_items[orig_idx].status,
                None,
            );
        }
    }
}

async fn audit_single_entry(
    mut entry: BibEntry,
    client: &reqwest::Client,
    sources: &[String],
    doi_cache: &DoiCache,
) -> AuditedItem {
    let cited_title = entry.fields.get("title").cloned().unwrap_or_default();
    let author = entry.fields.get("author").cloned();

    let url_doi = entry
        .fields
        .get("url")
        .and_then(|u| Matcher::extract_doi_from_url(u));

    if entry.is_manually_verified() {
        return audit_manually_verified_entry(
            entry,
            client,
            doi_cache,
            &cited_title,
            author.as_deref(),
            url_doi.as_deref(),
        )
        .await;
    }

    let declared_doi = entry.fields.get("doi").or(url_doi.as_ref()).cloned();
    let (status, consensus_cand) = if let Some(doi) = declared_doi {
        (
            verify_declared_doi(
                client,
                doi_cache,
                &doi,
                &cited_title,
                author.as_deref(),
                sources,
            )
            .await,
            None,
        )
    } else if let Some(arxiv_id) = entry
        .fields
        .get("eprint")
        .or_else(|| entry.fields.get("arxiv"))
    {
        (
            verify_declared_arxiv(arxiv_id, &cited_title, client, doi_cache, author.as_deref())
                .await,
            None,
        )
    } else {
        verify_by_consensus(client, &entry, sources).await
    };

    if let Some(cand) = consensus_cand {
        apply_consensus_fixes(&mut entry, &cand);
    }

    let banner = match &status {
        AuditStatus::Hallucination(reason) => Some(format_hallucination_banner(reason, &entry)),
        _ => None,
    };

    cleanup_audit_entry_fields(&mut entry, &status, url_doi.as_deref());

    AuditedItem {
        entry,
        status,
        banner,
    }
}

async fn audit_manually_verified_entry(
    mut entry: BibEntry,
    client: &reqwest::Client,
    doi_cache: &DoiCache,
    cited_title: &str,
    author: Option<&str>,
    url_doi: Option<&str>,
) -> AuditedItem {
    let declared_doi = entry.fields.get("doi").map(|s| s.as_str()).or(url_doi);
    if let Some(raw_doi) = declared_doi {
        let clean_doi = Matcher::clean_doi(raw_doi);
        if !clean_doi.is_empty() && crate::matcher::DOI_OK.is_match(&clean_doi) {
            let status =
                verify_declared_doi(client, doi_cache, &clean_doi, cited_title, author, &[]).await;
            if matches!(status, AuditStatus::Hallucination(_)) {
                let banner = match &status {
                    AuditStatus::Hallucination(reason) => {
                        Some(format_hallucination_banner(reason, &entry))
                    }
                    _ => None,
                };
                cleanup_audit_entry_fields(&mut entry, &status, url_doi);
                return AuditedItem {
                    entry,
                    status,
                    banner,
                };
            }
        }
    }

    let status = AuditStatus::Verified {
        source: "manual".to_string(),
        resolved_title: cited_title.to_string(),
        fixed_doi: None,
    };
    cleanup_audit_entry_fields(&mut entry, &status, url_doi);
    AuditedItem {
        entry,
        status,
        banner: None,
    }
}

fn cleanup_audit_entry_fields(entry: &mut BibEntry, status: &AuditStatus, url_doi: Option<&str>) {
    match status {
        AuditStatus::Verified {
            fixed_doi: Some(new_doi),
            ..
        } => {
            if let Some(old_doi) = entry.fields.get("doi").cloned()
                && old_doi != *new_doi
            {
                entry.fields.insert("doi_wrong".to_string(), old_doi);
            } else if let Some(doi_from_url) = url_doi
                && doi_from_url != new_doi
            {
                entry
                    .fields
                    .insert("doi_wrong".to_string(), doi_from_url.to_string());
            }
            entry.fields.insert("doi".to_string(), new_doi.clone());
            delete_doi_url_if_present(entry);
        }
        AuditStatus::Verified {
            fixed_doi: None, ..
        } => {
            if !entry.fields.contains_key("doi")
                && let Some(doi_from_url) = url_doi
            {
                entry
                    .fields
                    .insert("doi".to_string(), doi_from_url.to_string());
            }
            if let Some(url) = entry.fields.get("url")
                && let Some(u_doi) = Matcher::extract_doi_from_url(url)
                && let Some(declared) = entry.fields.get("doi")
                && Matcher::clean_doi(&u_doi) != Matcher::clean_doi(declared)
            {
                entry.fields.remove("url");
            }
        }
        AuditStatus::Hallucination(_) => {
            if let Some(bad_doi) = entry.fields.remove("doi") {
                entry.fields.insert("doi_wrong".to_string(), bad_doi);
            } else if let Some(doi_from_url) = url_doi {
                entry
                    .fields
                    .insert("doi_wrong".to_string(), doi_from_url.to_string());
            }
            delete_doi_url_if_present(entry);
        }
        AuditStatus::Unverified { .. } => {
            if entry.fields.contains_key("doi_wrong") && !entry.fields.contains_key("doi") {
                delete_doi_url_if_present(entry);
            }
        }
    }
}

fn delete_doi_url_if_present(entry: &mut BibEntry) {
    if let Some(url) = entry.fields.get("url")
        && Matcher::is_doi_link(url)
    {
        entry.fields.remove("url");
    }
}

pub(crate) const DOI_UNREACHABLE_REASON: &str = "DOI_UNREACHABLE";

/// Verifies a declared DOI. Only a definitive 404 (or malformed syntax) can
/// classify the DOI as fabricated; when doi.org cannot be reached (offline,
/// timeout, 429, 5xx) the entry is reported as unverified and left untouched.
async fn verify_declared_doi(
    client: &reqwest::Client,
    doi_cache: &DoiCache,
    doi: &str,
    cited_title: &str,
    author: Option<&str>,
    sources: &[String],
) -> AuditStatus {
    let clean_doi = Matcher::clean_doi(doi);
    if clean_doi.is_empty() || !crate::matcher::DOI_OK.is_match(&clean_doi) {
        return verify_dead_doi_or_search(client, &clean_doi, cited_title, author, sources, None)
            .await;
    }

    match doi_cache.lookup(client, &clean_doi).await {
        DoiLookup::Found(resolved) => {
            let resolved_title = resolved.fields.get("title").cloned().unwrap_or_default();
            let sim = audit_title_similarity(&resolved_title, cited_title);
            let author_mismatch =
                check_author_mismatch(author, resolved.fields.get("author").map(|s| s.as_str()));

            if sim < 0.50 || (author_mismatch && sim < 0.85) {
                AuditStatus::Hallucination(HallucinationReason::SemanticMismatch {
                    identifier: format!("DOI {}", clean_doi),
                    cited_title: cited_title.to_string(),
                    resolved_title,
                    resolved_venue: resolved
                        .fields
                        .get("journal")
                        .or(resolved.fields.get("booktitle"))
                        .cloned(),
                })
            } else {
                AuditStatus::Verified {
                    source: "doi".to_string(),
                    resolved_title,
                    fixed_doi: None,
                }
            }
        }
        DoiLookup::NotFound => {
            verify_dead_doi_or_search(client, &clean_doi, cited_title, author, sources, Some(404))
                .await
        }
        DoiLookup::Unreachable | DoiLookup::Malformed => AuditStatus::Unverified {
            reason: DOI_UNREACHABLE_REASON.to_string(),
        },
    }
}

async fn verify_dead_doi_or_search(
    client: &reqwest::Client,
    clean_doi: &str,
    cited_title: &str,
    author: Option<&str>,
    sources: &[String],
    status_code: Option<u16>,
) -> AuditStatus {
    let mut query_entry = BibEntry::new("temp", "article");
    query_entry
        .fields
        .insert("title".to_string(), cited_title.to_string());
    if let Some(a) = author {
        query_entry
            .fields
            .insert("author".to_string(), a.to_string());
    }

    let (status, cand) = verify_by_consensus(client, &query_entry, sources).await;
    if matches!(status, AuditStatus::Verified { .. })
        && let Some(c) = cand
        && c.doi.is_some()
    {
        status
    } else {
        AuditStatus::Hallucination(HallucinationReason::FabricatedDOI {
            doi: clean_doi.to_string(),
            status_code,
        })
    }
}

/// Human-readable explanation of why a DOI was classified as fabricated.
pub(crate) fn describe_doi_failure(status_code: Option<u16>) -> String {
    match status_code {
        Some(code) => format!("HTTP {code} on doi.org"),
        None => "malformed DOI syntax".to_string(),
    }
}

async fn verify_declared_arxiv(
    arxiv_id: &str,
    cited_title: &str,
    client: &reqwest::Client,
    doi_cache: &DoiCache,
    author: Option<&str>,
) -> AuditStatus {
    let clean_id = arxiv_id
        .trim()
        .trim_start_matches("arXiv:")
        .trim_start_matches("arxiv:")
        .trim();

    let resolved_entry = match Fetcher::fetch_arxiv(clean_id).await {
        Ok(Some(entry)) => Some(entry),
        _ => {
            let arxiv_doi = format!("10.48550/arXiv.{}", clean_id);
            doi_cache.get_or_fetch(client, &arxiv_doi).await
        }
    };

    if let Some(resolved) = resolved_entry {
        let resolved_title = resolved.fields.get("title").cloned().unwrap_or_default();
        let sim = audit_title_similarity(&resolved_title, cited_title);
        let author_mismatch =
            check_author_mismatch(author, resolved.fields.get("author").map(|s| s.as_str()));

        if sim < 0.50 || (author_mismatch && sim < 0.85) {
            return AuditStatus::Hallucination(HallucinationReason::SemanticMismatch {
                identifier: format!("arXiv:{}", clean_id),
                cited_title: cited_title.to_string(),
                resolved_title,
                resolved_venue: Some("arXiv preprint".to_string()),
            });
        }
        return AuditStatus::Verified {
            source: "arxiv".to_string(),
            resolved_title,
            fixed_doi: None,
        };
    }

    let mut query_entry = BibEntry::new("temp", "article");
    query_entry
        .fields
        .insert("title".to_string(), cited_title.to_string());
    if let Some(a) = author {
        query_entry
            .fields
            .insert("author".to_string(), a.to_string());
    }
    let (status, _) = verify_by_consensus(client, &query_entry, &[]).await;
    status
}

/// Enriches verified entries with missing metadata. Already-stamped entries
/// are left alone (no forced re-query), and a DOI that verification just
/// confirmed is never demoted by the enricher's own DOI triage.
async fn enrich_verified_entries(
    audited_items: &mut [AuditedItem],
    args: &AuditArgs,
    client: Arc<reqwest::Client>,
) {
    let mut verified_indices = Vec::new();
    let mut verified_db = BibDatabase::new();

    for (idx, item) in audited_items.iter().enumerate() {
        if let AuditStatus::Verified { source, .. } = &item.status
            && !source.starts_with("manual")
        {
            verified_indices.push(idx);
            verified_db.entries.push(item.entry.clone());
        }
    }

    if verified_db.entries.is_empty() {
        return;
    }

    let shortcuts = ShortcutRegistry::load(None);
    let src_list = args
        .sources
        .clone()
        .unwrap_or_else(|| "dblp,crossref,arxiv,openalex,semanticscholar".to_string())
        .split(',')
        .map(|s| s.trim().to_string())
        .collect::<Vec<_>>();

    let Ok(enriched) = Enricher::enrich_with_client(
        verified_db,
        &shortcuts,
        src_list,
        args.threads,
        false,
        0.82,
        false,
        false,
        false,
        client,
    )
    .await
    else {
        return;
    };

    for (idx_pos, mut enriched_entry) in enriched.entries.into_iter().enumerate() {
        let orig_idx = verified_indices[idx_pos];
        restore_verified_doi(&audited_items[orig_idx].entry, &mut enriched_entry);
        audited_items[orig_idx].entry = enriched_entry;
    }
}

/// Keeps the DOI that the audit verified: enrichment may add a missing DOI but
/// must never remove or replace a verified one.
fn restore_verified_doi(verified: &BibEntry, enriched: &mut BibEntry) {
    let Some(verified_doi) = verified.fields.get("doi") else {
        return;
    };
    if enriched.fields.get("doi") == Some(verified_doi) {
        return;
    }
    if enriched.fields.get("doi_wrong") == Some(verified_doi)
        && !verified.fields.contains_key("doi_wrong")
    {
        enriched.fields.remove("doi_wrong");
    }
    enriched
        .fields
        .insert("doi".to_string(), verified_doi.clone());
}

fn stamp_audit_metadata(audited_items: &mut [AuditedItem]) {
    let date_stamp = crate::enricher::current_date_stamp();
    for item in audited_items.iter_mut() {
        match &item.status {
            AuditStatus::Verified { source, .. } => {
                let audit_val = if source.starts_with("manual") {
                    "MANUAL".to_string()
                } else {
                    "VERIFIED".to_string()
                };
                item.entry
                    .fields
                    .insert("dider_audit".to_string(), audit_val);
                item.entry
                    .fields
                    .insert("dider_en".to_string(), date_stamp.clone());
            }
            AuditStatus::Unverified { reason } => {
                item.entry
                    .fields
                    .insert("dider_audit".to_string(), format!("UNVERIFIED: {reason}"));
            }
            AuditStatus::Hallucination(reason) => {
                let stamp = match reason {
                    HallucinationReason::SemanticMismatch {
                        identifier,
                        resolved_title,
                        ..
                    } => {
                        format!(
                            "HALLUCINATION: SEMANTIC_MISMATCH ({identifier} resolves to '{resolved_title}')"
                        )
                    }
                    HallucinationReason::FabricatedDOI { status_code, .. } => {
                        format!(
                            "HALLUCINATION: FABRICATED_DOI ({})",
                            describe_doi_failure(*status_code)
                        )
                    }
                };
                item.entry.fields.insert("dider_audit".to_string(), stamp);
            }
        }
    }
}

async fn enrich_and_stamp_entries(
    audited_items: &mut [AuditedItem],
    args: &AuditArgs,
    client: Arc<reqwest::Client>,
) -> anyhow::Result<()> {
    enrich_verified_entries(audited_items, args, client).await;
    stamp_audit_metadata(audited_items);
    Ok(())
}

fn sanitize_banner_text(s: &str) -> String {
    s.replace(['\r', '\n'], " ")
}

fn format_hallucination_banner(reason: &HallucinationReason, entry: &BibEntry) -> String {
    let sep = "%% dider-audit: !!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!";
    let raw_title = entry
        .fields
        .get("title")
        .map(|s| s.as_str())
        .unwrap_or("Untitled");
    let raw_author = entry
        .fields
        .get("author")
        .map(|s| s.as_str())
        .unwrap_or("Unknown");
    let title = sanitize_banner_text(raw_title);
    let author = sanitize_banner_text(raw_author);

    match reason {
        HallucinationReason::SemanticMismatch {
            identifier,
            resolved_title,
            resolved_venue,
            ..
        } => {
            let clean_id = sanitize_banner_text(identifier);
            let clean_res_title = sanitize_banner_text(resolved_title);
            let mut s =
                format!("{sep}\n%% dider-audit: [HALLUCINATION: SEMANTIC IDENTIFIER MISMATCH]\n");
            s.push_str(&format!("%% dider-audit: Cited: \"{title}\" by {author}\n"));
            s.push_str(&format!(
                "%% dider-audit: Resolved {clean_id} -> \"{clean_res_title}\""
            ));
            if let Some(v) = resolved_venue {
                let clean_venue = sanitize_banner_text(v);
                s.push_str(&format!(" ({clean_venue})"));
            }
            s.push('\n');
            let action = if clean_id.to_lowercase().contains("arxiv")
                || clean_id.to_lowercase().contains("eprint")
            {
                "Remove or replace the bogus eprint field."
            } else {
                "Remove or replace the bogus DOI field."
            };
            s.push_str(&format!("%% dider-audit: Action: {action}\n{sep}\n"));
            s
        }
        HallucinationReason::FabricatedDOI { doi, status_code } => {
            let clean_doi = sanitize_banner_text(doi);
            let failure = describe_doi_failure(*status_code);
            let mut s = format!("{sep}\n%% dider-audit: [HALLUCINATION: FABRICATED DOI]\n");
            s.push_str(&format!("%% dider-audit: Cited: \"{title}\" by {author}\n"));
            s.push_str(&format!(
                "%% dider-audit: DOI {clean_doi} returned {failure}.\n"
            ));
            s.push_str(&format!(
                "%% dider-audit: Action: Remove or replace the invalid DOI.\n{sep}\n"
            ));
            s
        }
    }
}

fn partition_and_format_bibliography(
    audited_items: &[AuditedItem],
    shortcuts: &ShortcutRegistry,
    prune_junk: bool,
    db: &mut BibDatabase,
) -> String {
    let mut verified = Vec::new();
    let mut historical = Vec::new();
    let mut unverified = Vec::new();
    let mut hallucinations = Vec::new();

    for item in audited_items {
        match &item.status {
            AuditStatus::Verified { .. } => verified.push(item.entry.clone()),
            AuditStatus::Unverified { reason } if reason.starts_with("HISTORICAL") => {
                historical.push(item.entry.clone());
            }
            AuditStatus::Unverified { .. } => unverified.push(item.entry.clone()),
            AuditStatus::Hallucination(_) => hallucinations.push(item.clone()),
        }
    }

    verified.sort_by_key(|a| a.key.to_lowercase());
    historical.sort_by_key(|a| a.key.to_lowercase());
    unverified.sort_by_key(|a| a.key.to_lowercase());
    hallucinations.sort_by_key(|a| a.entry.key.to_lowercase());

    let mut sections = Vec::new();

    // Top-level comments, preambles, and macros. Section headers and banners
    // emitted by a previous audit run are dropped so re-auditing is idempotent.
    db.resolve_macros_from_shortcuts(shortcuts, None);
    db.sync_matching_preambles(shortcuts);
    drop_dider_generated_comments(db);
    let mut top_parts = Vec::new();
    crate::formatter::format_comments(&db.comments, &mut top_parts);
    crate::formatter::format_preambles(&db.preambles, &mut top_parts);
    crate::formatter::format_macros(&db.macros, &mut top_parts);
    if !top_parts.is_empty() {
        sections.push(top_parts.join("\n\n"));
    }

    // Block 1: Verified
    if !verified.is_empty() {
        sections.push(format_block(
            &format!("1. VERIFIED & CANONICAL ENTRIES ({})", verified.len()),
            &verified,
            &db.macros,
            shortcuts,
            prune_junk,
        ));
    }

    // Block 2: Historical / Classical Works (<1950)
    if !historical.is_empty() {
        sections.push(format_block(
            &format!(
                "2. HISTORICAL / CLASSICAL WORKS (<1950, Manual archive check) ({})",
                historical.len()
            ),
            &historical,
            &db.macros,
            shortcuts,
            prune_junk,
        ));
    }

    // Block 3: Unverified Modern
    if !unverified.is_empty() {
        sections.push(format_block(
            &format!(
                "3. UNVERIFIED / UNINDEXED ENTRIES (Needs manual review) ({})",
                unverified.len()
            ),
            &unverified,
            &db.macros,
            shortcuts,
            prune_junk,
        ));
    }

    // Block 4: Hallucinations
    if !hallucinations.is_empty() {
        sections.push(format_hallucination_block(
            &format!(
                "4. SUSPECT / PROVEN HALLUCINATIONS (Action required) ({})",
                hallucinations.len()
            ),
            &hallucinations,
            &db.macros,
            shortcuts,
            prune_junk,
        ));
    }

    sections.join("\n\n") + "\n"
}

fn format_block_header(title: &str) -> String {
    let sep = "%% dider-audit: ==============================================================";
    format!("{sep}\n%% dider-audit: {title}\n{sep}")
}

fn format_block(
    header_title: &str,
    entries: &[BibEntry],
    macros: &[(String, String)],
    shortcuts: &ShortcutRegistry,
    prune_junk: bool,
) -> String {
    let mut parts = Vec::with_capacity(entries.len() + 1);
    parts.push(format_block_header(header_title));
    for entry in entries {
        parts.push(formatter::format_entry_internal(
            entry, macros, shortcuts, prune_junk,
        ));
    }
    parts.join("\n\n")
}

fn format_hallucination_block(
    header_title: &str,
    items: &[AuditedItem],
    macros: &[(String, String)],
    shortcuts: &ShortcutRegistry,
    prune_junk: bool,
) -> String {
    let mut parts = Vec::with_capacity(items.len() + 1);
    parts.push(format_block_header(header_title));
    for item in items {
        let mut entry_str = String::new();
        if let Some(banner) = &item.banner {
            entry_str.push_str(banner);
        }
        entry_str.push_str(&formatter::format_entry_internal(
            &item.entry,
            macros,
            shortcuts,
            prune_junk,
        ));
        parts.push(entry_str);
    }
    parts.join("\n\n")
}

fn write_or_print_results(
    args: &AuditArgs,
    target_path: &Path,
    output_content: &str,
    audited_items: &[AuditedItem],
) -> anyhow::Result<()> {
    if args.dry_run {
        formatter::print_bibtex(output_content);
        print_citation_integrity_report(audited_items, None, Some("[Dry run: no files modified]"));
    } else if let Some(out_path) = &args.output {
        let out_target = crate::fs_utils::resolved_write_target(Path::new(out_path))?;
        crate::fs_utils::replace_atomically(&out_target, output_content.as_bytes())?;
        print_citation_integrity_report(
            audited_items,
            None,
            Some(&format!("Audited bibliography written to {out_path}.")),
        );
    } else {
        let bak_path = if !args.no_backup {
            crate::fs_utils::ensure_backup_file(target_path)?
        } else {
            None
        };
        crate::fs_utils::replace_atomically(target_path, output_content.as_bytes())?;
        print_citation_integrity_report(
            audited_items,
            bak_path.as_deref(),
            Some(&format!(
                "Saved audited bibliography in place to {}.",
                args.file
            )),
        );
    }
    Ok(())
}

#[path = "audit_report.rs"]
mod report;
use report::print_citation_integrity_report;

#[cfg(test)]
#[path = "audit_tests.rs"]
mod tests;
