//! Extraction pipelines for `dider bibfile extract`: embedded-bibliography
//! conversion, citation-key extraction and the backup/rollback bookkeeping
//! around a run. Child module of `commands::extract`; the options and
//! entry points live there.

use super::ExtractOptions;
use super::latexmk::execute_latexmk_flow;
use super::sources::{load_main_bib, load_sources};
use super::sync::{dependency_keys, sync_keys_to_db, sync_macros_and_preambles, write_target_db};
use crate::config::Config;
use crate::latex_parser::LatexParser;
use crate::models::BibDatabase;
use std::collections::HashSet;
use std::path::Path;

pub(crate) fn resolve_sources_db(
    tex_path: &Path,
    target_path: &Path,
    is_embedded_bib: bool,
    sources: &[String],
    is_global: bool,
) -> anyhow::Result<BibDatabase> {
    if !sources.is_empty() {
        return load_sources(sources);
    }
    if let Ok((declared, _unresolved)) =
        crate::commands::check_citations::declared_bibliographies(tex_path)
    {
        let external: Vec<String> = declared
            .into_iter()
            .filter(|p| !super::sources::same_path(p, target_path))
            .map(|p| p.to_string_lossy().into_owned())
            .collect();
        if !external.is_empty() {
            return load_sources(&external);
        }
    }
    if is_embedded_bib {
        if is_global {
            let (_path, db) = load_main_bib()?;
            Ok(db)
        } else if let Ok((_path, db)) = load_main_bib() {
            Ok(db)
        } else {
            Ok(BibDatabase::new())
        }
    } else {
        load_main_bib().map(|(_path, db)| db)
    }
}

pub(crate) async fn execute_embedded_bib_pipeline(
    tex_path: &Path,
    target_path: &Path,
    sources_db: &BibDatabase,
    opts: ExtractOptions,
) -> anyhow::Result<()> {
    let mut scan_spinner = crate::Spinner::new(format!(
        "Scanning '{}' for embedded bibliography...",
        tex_path.display()
    ));

    let mut parsed_refs = crate::latex_bib_extractor::extract_and_parse_thebibliography(tex_path)?;
    if parsed_refs.is_empty() {
        scan_spinner.warn(format!(
            "No \\bibitem entries found in \\begin{{thebibliography}} in '{}'.",
            tex_path.display()
        ));
        return Ok(());
    }

    scan_spinner.success(format!(
        "Found embedded \\begin{{thebibliography}} ({} references)",
        parsed_refs.len()
    ));

    if opts.prune {
        let mut prune_spinner = crate::Spinner::new("Pruning uncited references...");
        let cited_keys = super::sync::effective_cited_keys(
            LatexParser::extract_citations(tex_path)?,
            sources_db,
        );
        let cited_set: HashSet<&str> = cited_keys.iter().map(|s| s.as_str()).collect();
        let initial_count = parsed_refs.len();
        parsed_refs.retain(|r| r.key.as_deref().is_some_and(|k| cited_set.contains(k)));
        prune_spinner.success(format!(
            "Pruned to {} cited references (omitted {})",
            parsed_refs.len(),
            initial_count.saturating_sub(parsed_refs.len())
        ));
    }

    let source_arc = if sources_db.is_empty() {
        None
    } else {
        Some(std::sync::Arc::new(sources_db.clone()))
    };

    let mut resolved =
        crate::commands::refs::resolve_all_references(parsed_refs, source_arc, opts.offline)
            .await?;

    let write_opts = crate::commands::refs_writer::WriteResolvedOptions {
        append: false,
        stdout: false,
        no_enrich: opts.no_enrich,
        offline: opts.offline,
        no_ai: opts.no_ai,
        // run_extract backs up the pre-run target once the whole run succeeds.
        backup: false,
    };

    let target_str = target_path.to_string_lossy();
    crate::commands::refs_writer::write_resolved_entries(
        &mut resolved,
        Some(&target_str),
        tex_path,
        write_opts,
    )
    .await?;

    fill_cited_keys_from_sources(tex_path, target_path, sources_db)
}

/// Copies keys cited in the text but absent from `thebibliography` (with
/// their crossref parents and macros) from the source bibliographies.
fn fill_cited_keys_from_sources(
    tex_path: &Path,
    target_path: &Path,
    sources_db: &BibDatabase,
) -> anyhow::Result<()> {
    let mut target_db = crate::parser::load_bib_file(target_path)?;
    let present: HashSet<&str> = target_db.entries.iter().map(|e| e.key.as_str()).collect();
    let missing: Vec<String> = LatexParser::extract_keys(tex_path)?
        .into_iter()
        .filter(|k| !present.contains(k.as_str()))
        .collect();
    if missing.is_empty() {
        return Ok(());
    }
    let added = sync_keys_to_db(&missing, sources_db, &mut target_db);
    if added > 0 {
        write_target_db(target_path, &target_db)?;
        println!(
            "Added {added} cited entr(ies) missing from \\begin{{thebibliography}} from the source bibliography."
        );
    }
    Ok(())
}

pub(crate) async fn execute_extraction_pipeline(
    tex_path: &Path,
    target_path: &Path,
    sources_db: &BibDatabase,
    target_db: &mut BibDatabase,
    opts: ExtractOptions,
) -> anyhow::Result<()> {
    perform_extraction(
        tex_path,
        target_path,
        sources_db,
        target_db,
        opts.prune,
        opts.no_enrich,
    )
    .await?;

    if !opts.no_compile {
        execute_latexmk_flow(tex_path, target_path, sources_db, target_db, opts.no_enrich).await?;
    }
    Ok(())
}

/// Saves the target as it was before this run to `<target>.bak` once the
/// run has succeeded and changed it, so `dider undo` reverts the whole run
/// (which may write the target several times) in one step. The backup is
/// left untouched while the run is in progress, so a rollback needs no
/// backup bookkeeping.
pub(crate) fn backup_run_original(target: &Path, original: Option<&[u8]>) -> anyhow::Result<()> {
    let Some(original) = original else {
        return Ok(());
    };
    let resolved =
        crate::fs_utils::resolved_write_target(target).unwrap_or_else(|_| target.to_path_buf());
    if std::fs::read(&resolved).ok().as_deref() != Some(original) {
        crate::fs_utils::write_backup(&resolved, original)?;
    }
    Ok(())
}

/// Restores the target bibliography after a failed pipeline and returns a
/// note describing what was done, for inclusion in the error message.
pub(crate) fn rollback_target_bib(target_path: &Path, original_content: Option<&[u8]>) -> String {
    let display = crate::fs_utils::format_display_path(target_path);
    if let Some(orig) = original_content {
        let _ = crate::fs_utils::replace_atomically(target_path, orig);
        format!("Target bibliography {display} restored to its previous state.")
    } else {
        if target_path.exists() {
            let _ = crate::fs_utils::remove_durably(target_path);
        }
        format!("Target bibliography {display} removed (it did not exist before this run).")
    }
}

pub(crate) async fn auto_enrich_missing_entries(db: &mut BibDatabase, config: &Config) -> bool {
    let mut enriched_any = false;
    for entry in &mut db.entries {
        if !crate::enricher::is_entry_enriched(entry)
            && let Ok(true) = crate::enricher::Enricher::auto_enrich_single_entry(
                entry,
                config,
                Config::ai_enabled(),
            )
            .await
        {
            enriched_any = true;
        }
    }
    enriched_any
}

pub(crate) async fn perform_extraction(
    tex_path: &Path,
    target_path: &Path,
    sources_db: &BibDatabase,
    target_db: &mut BibDatabase,
    prune: bool,
    no_enrich: bool,
) -> anyhow::Result<()> {
    let mut scan_spinner = crate::Spinner::new(format!(
        "Scanning '{}' for citation keys...",
        tex_path.display()
    ));
    let cited_keys =
        super::sync::effective_cited_keys(LatexParser::extract_citations(tex_path)?, sources_db);
    scan_spinner.success(format!("Found {} cited key(s)", cited_keys.len()));

    let mut pruned = 0;
    if prune {
        let required_keys = dependency_keys(&cited_keys, sources_db, target_db);
        let cited_set: HashSet<&str> = required_keys.iter().map(|s| s.as_str()).collect();
        let before = target_db.entries.len();
        target_db
            .entries
            .retain(|e| cited_set.contains(e.key.as_str()));
        pruned = before - target_db.entries.len();
    }

    let added = sync_keys_to_db(&cited_keys, sources_db, target_db);
    let mut enriched_any = false;
    let config = Config::load();
    if !no_enrich && config.auto_enrich {
        let mut enrich_spinner = crate::Spinner::new("Auto-enriching missing entries...");
        enriched_any = auto_enrich_missing_entries(target_db, &config).await;
        if enriched_any {
            enrich_spinner.success("Enriched missing entries");
        } else {
            enrich_spinner.finish_and_clear();
        }
    }

    let should_write = pruned > 0 || added > 0 || enriched_any || !target_path.exists();
    if should_write {
        // Enrichment may have introduced new venue macro references.
        sync_macros_and_preambles(sources_db, target_db);
        write_target_db(target_path, target_db)?;
    }
    Ok(())
}
