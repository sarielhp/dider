use crate::enricher::DoiCache;
use crate::fetcher::Fetcher;
use crate::formatter;
use crate::models::BibEntry;
use crate::shortcut_registry::ShortcutRegistry;
use anyhow::Context;
use clap::Args;
use std::path::Path;
use std::sync::Arc;

#[cfg(test)]
use crate::models::BibDatabase;
#[cfg(test)]
use crate::resolvers::audit_title_similarity;
#[derive(Args, Debug, Clone)]
pub struct AuditArgs {
    #[arg(help = "Path to .bib file to audit")]
    pub file: String,

    #[arg(
        short = 'i',
        long = "in-place",
        conflicts_with = "output",
        help = "Overwrite the input file in place"
    )]
    pub in_place: bool,

    #[arg(short = 'r', long = "reset", help = "Re-audit from clean copy")]
    pub reset: bool,

    #[arg(short = 'o', long = "output", help = "Write output to specified file")]
    pub output: Option<String>,

    #[arg(long = "no-backup", help = "Skip creating .bak file")]
    pub no_backup: bool,

    #[arg(
        long = "strip-junk-fields",
        help = "Prune non-standard crawler metadata fields"
    )]
    pub strip_junk_fields: bool,

    #[arg(
        short = 't',
        long = "threads",
        default_value_t = 5,
        help = "Number of worker threads"
    )]
    pub threads: usize,

    #[arg(
        long = "providers",
        help = "Comma-separated API providers (dblp,...)",
        long_help = "Comma-separated list of API providers (dblp,crossref,arxiv,openalex,semanticscholar)"
    )]
    pub providers: Option<String>,

    #[arg(long = "json", help = "Print the audit report as JSON on stdout")]
    pub json: bool,
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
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

#[derive(Debug, Clone, serde::Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum HallucinationReason {
    SemanticMismatch {
        identifier: String,
        cited_title: String,
        resolved_title: String,
        resolved_venue: Option<String>,
    },
    #[serde(rename = "fabricated_doi")]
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
    /// Publisher update notices (retraction, correction, ...); orthogonal to
    /// `status`, filled after enrichment.
    pub updates: UpdateCheck,
    /// True when the verdict was reused from an existing `dider_audit` stamp
    /// without re-querying registries.
    pub cached_audit: bool,
}

pub async fn run(args: AuditArgs) -> anyhow::Result<()> {
    let raw_path = Path::new(&args.file);
    if !raw_path.exists() {
        anyhow::bail!("file not found: {}", args.file);
    }
    let target_path = crate::fs_utils::resolved_write_target(raw_path)?;
    // `-o` that resolves back to the input file rewrites it just like an
    // in-place audit, so it takes the same exclusive lock for the whole run.
    let output_is_input = args
        .output
        .as_ref()
        .is_some_and(|out| output_targets_input(Path::new(out), &target_path));
    let should_lock = args.in_place || output_is_input;

    let _lock = if should_lock {
        Some(crate::fs_utils::lock_file_exclusive(&target_path)?)
    } else {
        None
    };

    let content = std::fs::read_to_string(&target_path)
        .with_context(|| format!("failed to read '{}'", target_path.display()))?;
    let original_content = content.clone();

    let effective_content = if args.reset {
        clean_content_for_reset(&content, !args.strip_junk_fields)?
    } else {
        content
    };

    let outcome = run_audit_pipeline(&args, &effective_content).await?;
    write_or_print_results(&args, &target_path, &original_content, &outcome)
}

/// Whether an `-o` output path resolves to the same file as the audited
/// input (relative spellings and symlinks included).
fn output_targets_input(output: &Path, target: &Path) -> bool {
    match (output.canonicalize(), target.canonicalize()) {
        (Ok(out), Ok(input)) => out == input,
        _ => false,
    }
}

async fn run_audit_pipeline(args: &AuditArgs, content: &str) -> anyhow::Result<AuditOutcome> {
    // Stage 1: Syntax & entity normalization
    let (mut db, _fix_report) =
        crate::commands::fix::fix_and_parse(content, args.strip_junk_fields)?;
    drop_dider_generated_comments(&mut db);

    // Stage 1b: Collapse duplicate entries before any network verification
    let dedup = crate::dedup::remove_duplicates(&mut db);
    for line in crate::dedup::summarize(&dedup) {
        eprintln!("{}", crate::ui::warning(&line));
    }

    // Stage 2: Registry verification & hallucination audit
    let client = Arc::new(Fetcher::build_resilient_client()?);
    let src_list = Arc::new(audit_sources(args.providers.as_deref()));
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
        args.strip_junk_fields,
        &mut db,
    );

    Ok(AuditOutcome {
        content: output_content,
        items: audited_items,
        dedup,
    })
}

fn write_or_print_results(
    args: &AuditArgs,
    target_path: &Path,
    original_content: &str,
    outcome: &AuditOutcome,
) -> anyhow::Result<()> {
    let all_cached = !args.reset
        && !outcome.items.is_empty()
        && outcome.items.iter().all(|i| i.cached_audit)
        && outcome.dedup.removed.is_empty()
        && outcome.content == original_content;
    let destination = if let Some(out_path) = &args.output {
        let out_target = crate::fs_utils::prepare_output_target(Path::new(out_path))?;
        let backup = crate::fs_utils::rewrite_with_backup(
            &out_target,
            outcome.content.as_bytes(),
            !args.no_backup,
        )?;
        Destination::Output {
            path: out_path.clone(),
            backup,
        }
    } else if args.in_place && all_cached {
        Destination::AlreadyAudited
    } else if args.in_place {
        let backup = crate::fs_utils::rewrite_with_backup(
            target_path,
            outcome.content.as_bytes(),
            !args.no_backup,
        )?;
        Destination::InPlace { backup }
    } else {
        // Default is a non-mutating preview; `--json` keeps stdout for JSON only.
        if !args.json {
            formatter::print_bibtex(&outcome.content);
        }
        Destination::DryRun
    };
    report::emit_report(args, outcome, &destination)?;
    report::save_audit_report(args, target_path, outcome, &destination);
    let hallucinations = outcome
        .items
        .iter()
        .filter(|item| matches!(item.status, AuditStatus::Hallucination(_)))
        .count();
    if hallucinations > 0 {
        anyhow::bail!("{hallucinations} citation hallucination(s) detected");
    }
    Ok(())
}

#[path = "audit_report.rs"]
mod report;
use report::{AuditOutcome, Destination};

#[path = "audit_output.rs"]
mod output;
use output::format_hallucination_banner;
use output::partition_and_format_bibliography;

#[path = "audit_reset.rs"]
mod reset;
pub use reset::clean_content_for_reset;
use reset::drop_dider_generated_comments;
#[cfg(test)]
pub(crate) use reset::{AUDIT_COMMENT_SENTINEL, is_dider_generated_comment};

#[path = "audit_verify.rs"]
mod verify;
pub(crate) use verify::{
    ARXIV_ID_NOT_FOUND_REASON, ARXIV_UNREACHABLE_REASON, DOI_UNREACHABLE_REASON,
    INSUFFICIENT_EVIDENCE_REASON, audit_sources, describe_doi_failure, verify_all_entries,
};
#[cfg(test)]
use verify::{
    arxiv_candidate_matches_id, audit_single_entry, cleanup_audit_entry_fields, normalize_arxiv_id,
    strip_arxiv_version,
};

#[path = "audit_enrich.rs"]
mod enrich;
use enrich::enrich_and_stamp_entries;
#[cfg(test)]
use enrich::{enrich_verified_entries, restore_verified_doi};

#[path = "audit_updates.rs"]
pub(crate) mod updates;
pub use updates::UpdateCheck;

#[cfg(test)]
#[path = "audit_tests.rs"]
mod tests;
