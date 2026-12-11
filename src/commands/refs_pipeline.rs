use super::refs::{CitationStatus, ResolvedCitation};
use super::refs_extract::extract_and_parse_references;
use super::refs_report::{
    RefsPipelineSummary, cited_references, print_audit_report, print_audit_report_to,
    record_run_log,
};
use super::refs_resolve::resolve_all_references;
use super::refs_sync::{SyncOptions, sync_to_main_bib};
use super::refs_writer::{WriteResolvedOptions, default_output_path, write_resolved_entries};
use crate::config::Config;
use crate::models::{BibDatabase, BibEntry};
use crate::pdf_refs_parser::ParsedReference;
use std::path::{Path, PathBuf};
use std::sync::Arc;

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
        // Consume the result into the log record (moving its fields)
        // instead of cloning them out of a borrowed summary.
        return match res {
            Ok(summary) => {
                record_run_log(log_file, pdf_file, output, Some(summary), None, duration_ms);
                Ok(())
            }
            Err(err) => {
                record_run_log(
                    log_file,
                    pdf_file,
                    output,
                    None,
                    Some(err.to_string()),
                    duration_ms,
                );
                Err(err)
            }
        };
    }

    res.map(|_| ())
}

/// True when two paths name the same file, through symlinks when they
/// exist and through lexical normalization (`./`, `sub/../`) otherwise.
fn same_path(a: &Path, b: &Path) -> bool {
    if let (Ok(pa), Ok(pb)) = (
        crate::fs_utils::resolved_write_target(a),
        crate::fs_utils::resolved_write_target(b),
    ) && pa == pb
    {
        return true;
    }
    normalized_absolute(a) == normalized_absolute(b)
}

fn normalized_absolute(path: &Path) -> PathBuf {
    let mut out = if path.is_absolute() {
        PathBuf::new()
    } else {
        std::env::current_dir().unwrap_or_default()
    };
    for component in path.components() {
        match component {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

fn validate_refs_inputs(
    pdf_path: &Path,
    output: Option<&str>,
    main: bool,
    audit: bool,
    append: bool,
    stdout: bool,
) -> anyhow::Result<()> {
    anyhow::ensure!(
        pdf_path.exists(),
        "PDF paper file not found: {}",
        pdf_path.display()
    );
    anyhow::ensure!(
        !(stdout && append),
        "--append has no effect with -o - (stdout); remove --append to print entries to stdout"
    );
    if !stdout {
        let target = output.map_or_else(|| default_output_path(pdf_path), PathBuf::from);
        anyhow::ensure!(
            !same_path(&target, pdf_path),
            "Refusing to overwrite the input PDF {} with -o; choose another output file",
            pdf_path.display()
        );
        if crate::commands::extract::is_target_main_bib(&target)? {
            if main {
                anyhow::bail!(
                    "Refusing to use the configured main bibliography as -o while --main is set: {}; --main already writes it",
                    target.display()
                );
            }
            anyhow::ensure!(
                append,
                "Refusing to overwrite the configured main bibliography: {}; use --main to sync into it, --append to append to it, or choose another -o file",
                target.display()
            );
        }
    }
    if main {
        let main_bib = Config::get("main_bib").unwrap_or_default();
        if main_bib.is_empty() {
            if crate::config::is_nocfg() {
                anyhow::bail!(
                    "--nocfg ignores main_bib; syncing to it needs the configuration, so remove --nocfg or omit --main."
                );
            }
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

/// Syncs resolved citations into the configured main bibliography when
/// `--main` was given. Used by both the normal path and the audit-only
/// path, so `--audit --main` without `-o` still syncs instead of silently
/// skipping the requested sync.
async fn maybe_sync_to_main(
    resolved: &[ResolvedCitation],
    args: &RefsArgs<'_>,
) -> anyhow::Result<()> {
    if !args.main {
        return Ok(());
    }
    let config = Config::load();
    let sync_opts = SyncOptions {
        no_enrich: args.no_enrich,
        no_ai: args.no_ai,
        offline: args.offline,
    };
    sync_to_main_bib(resolved, sync_opts, &config).await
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
    validate_refs_inputs(pdf_path, output, main, audit, append, stdout)?;

    let parsed_refs =
        extract_and_parse_references(pdf_path, offline, no_ai, force_ocr, stdout).await?;
    if parsed_refs.is_empty() {
        eprintln!("No references section detected in '{}'.", pdf_file);
        return Ok(RefsPipelineSummary::empty());
    }

    let source_db = load_source_db(source).map(Arc::new);
    let mut resolved = resolve_all_references(parsed_refs, source_db, offline).await?;

    let (paper_title, paper_doi, paper_verified) =
        attach_paper_entry(pdf_path, output, offline, no_ai, &mut resolved).await;

    if audit {
        if stdout {
            // The BibTeX itself goes to stdout (-o -); keep the report off
            // that stream so piped entries stay parseable.
            let mut err = std::io::stderr().lock();
            print_audit_report_to(&resolved, pdf_file, paper_title.is_some(), &mut err);
        } else {
            print_audit_report(&resolved, pdf_file, paper_title.is_some());
        }
        if output.is_none() && !stdout {
            maybe_sync_to_main(&resolved, args).await?;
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

    maybe_sync_to_main(&resolved, args).await?;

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
        let paper_verified = paper_entry
            .fields
            .get("doi")
            .is_some_and(|d| !d.trim().is_empty())
            && !offline;

        let paper_res = build_paper_resolved_citation(paper_entry, pdf_path, output, offline);
        resolved.insert(0, paper_res);
        (paper_title, paper_doi, paper_verified)
    } else {
        (None, None, false)
    }
}

pub(crate) fn count_cited_references(
    resolved: &[ResolvedCitation],
    has_paper: bool,
) -> (usize, usize) {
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

pub(crate) fn build_paper_resolved_citation(
    mut entry: BibEntry,
    pdf_path: &Path,
    output: Option<&str>,
    offline: bool,
) -> ResolvedCitation {
    let target_path = output.map_or_else(|| default_output_path(pdf_path), PathBuf::from);
    let rel_file = crate::pdf_extractor::compute_relative_pdf_path(&target_path, pdf_path);
    entry.fields.insert("file".to_string(), rel_file);

    let is_verified = entry
        .fields
        .get("doi")
        .is_some_and(|d| !d.trim().is_empty())
        && !offline;
    let status = if is_verified {
        CitationStatus::VerifiedCanonical {
            source: "paper metadata".to_string(),
            resolved_title: entry.fields.get("title").cloned().unwrap_or_default(),
            is_preprint: false,
            // The status duplicates the entry stored on the citation, so
            // this copy is required.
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

#[cfg(test)]
#[path = "refs_pipeline_tests.rs"]
mod tests;
