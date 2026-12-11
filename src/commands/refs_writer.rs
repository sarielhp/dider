use super::refs::{CitationStatus, ResolvedCitation};
use crate::config::Config;
use crate::formatter;
use crate::key_generator::KeyGenerator;
use crate::models::BibEntry;
use crate::pdf_refs_parser::{self, ParsedReference};
use colored::Colorize;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, Default)]
pub struct WriteResolvedOptions {
    pub append: bool,
    pub stdout: bool,
    pub no_enrich: bool,
    pub offline: bool,
    pub no_ai: bool,
    /// Save the previous contents of an existing target to its undo backup.
    pub backup: bool,
}

pub async fn write_resolved_entries(
    resolved: &mut [ResolvedCitation],
    output: Option<&str>,
    pdf_path: &Path,
    opts: WriteResolvedOptions,
) -> anyhow::Result<Option<PathBuf>> {
    let config = Config::load();
    let mut used_keys = HashSet::new();
    let mut formatted_entries = Vec::with_capacity(resolved.len());
    let mut unverified_count = 0;

    let total_count = resolved.len();
    let show_spinner = !opts.stdout && total_count > 1;
    let mut enrich_spinner = if show_spinner {
        Some(crate::Spinner::new(format!(
            "Formatting and verifying {} references...",
            total_count
        )))
    } else {
        None
    };

    for (idx, r) in resolved.iter_mut().enumerate() {
        if let Some(ref s) = enrich_spinner {
            s.set_message(format!(
                "Formatting reference ({}/{}): {}",
                idx + 1,
                total_count,
                r.entry.key
            ));
        }
        let (formatted, is_verified) = format_single_resolved_citation(
            r,
            &config,
            &mut used_keys,
            opts.no_enrich,
            opts.offline,
            opts.no_ai,
        )
        .await;
        if !is_verified {
            unverified_count += 1;
        }
        formatted_entries.push(formatted);
    }

    if let Some(ref mut s) = enrich_spinner {
        s.finish_and_clear();
    }

    if unverified_count > 0 {
        let has_explicit_keys = resolved.iter().any(|r| r.parsed.key.is_some());
        let note_suffix = if has_explicit_keys {
            "Marked with 'dider_note'."
        } else {
            "Marked with 'UNVERIFIED-' key prefix and 'dider_note'."
        };
        eprintln!(
            "{}",
            format!(
                "⚠️  WARNING: {}/{} written entr(ies), including the paper's own entry if present, could NOT be verified against registries! {}",
                unverified_count,
                resolved.len(),
                note_suffix
            )
            .yellow()
            .bold()
        );
    }

    if opts.stdout {
        for entry_str in formatted_entries {
            formatter::print_bibtex(&entry_str);
        }
        return Ok(None);
    }

    let target_path = output.map_or_else(|| default_output_path(pdf_path), PathBuf::from);

    if opts.append {
        append_to_file(&target_path, &formatted_entries, opts.backup)?;
    } else {
        overwrite_to_file(&target_path, &formatted_entries, opts.backup)?;
    }

    if output.is_none() {
        println!("Created: {}", target_path.display());
    }

    eprintln!(
        "==> Extracted {} references to {}",
        formatted_entries.len(),
        target_path.display()
    );
    Ok(Some(target_path))
}

pub async fn format_single_resolved_citation(
    r: &mut ResolvedCitation,
    config: &Config,
    used_keys: &mut HashSet<String>,
    no_enrich: bool,
    offline: bool,
    no_ai: bool,
) -> (String, bool) {
    let mut entry = r.entry.clone();
    let mut is_verified = matches!(
        &r.status,
        CitationStatus::VerifiedCanonical { entry: Some(_), .. }
    );

    if !no_enrich && !offline && config.auto_enrich {
        let enriched =
            crate::enricher::Enricher::auto_enrich_single_entry(&mut entry, config, !no_ai)
                .await
                .unwrap_or(false);
        promote_enriched_citation(&mut entry, &mut is_verified, enriched, &r.parsed);
    }

    if !is_verified {
        entry.fields.insert(
            "dider_note".to_string(),
            unverified_note(&r.parsed, offline),
        );
    } else if !matches!(&r.status, CitationStatus::VerifiedCanonical { .. }) {
        let source = if entry
            .fields
            .get("doi")
            .is_some_and(|d| !d.trim().is_empty())
        {
            "crossref".to_string()
        } else {
            "dblp".to_string()
        };
        r.status = CitationStatus::VerifiedCanonical {
            entry: Some(entry.clone()),
            source,
            resolved_title: entry.fields.get("title").cloned().unwrap_or_default(),
            is_preprint: false,
        };
    }

    let key_candidate = if let Some(ref explicit_key) = r.parsed.key {
        explicit_key.clone()
    } else {
        let cand = determine_key_candidate(&entry, &r.status, is_verified);
        pdf_refs_parser::disambiguate_key(&cand, used_keys)
    };
    used_keys.insert(key_candidate.clone());
    entry.key = key_candidate;

    let formatted = formatter::format_entry(&entry);
    r.entry = entry;
    (formatted, is_verified)
}

/// Note recorded on entries that could not be verified. Offline runs are
/// labelled explicitly so the file never implies a registry check happened.
pub fn unverified_note(parsed: &ParsedReference, offline: bool) -> String {
    if offline {
        format!(
            "Unverified (offline): \"{}\" was not checked against any registry.",
            parsed.raw
        )
    } else {
        format!("Unverified reference: \"{}\"", parsed.raw)
    }
}

/// Upgrades an unverified citation only when the enricher actually resolved it
/// against a registry (`enriched`) and the result carries a DOI or DBLP record.
/// A DOI merely copied from the PDF text is not provenance.
pub fn promote_enriched_citation(
    entry: &mut BibEntry,
    is_verified: &mut bool,
    enriched: bool,
    parsed: &ParsedReference,
) {
    if !enriched || *is_verified {
        return;
    }
    let has_doi = entry
        .fields
        .get("doi")
        .is_some_and(|d| !d.trim().is_empty());
    let has_dblp = entry
        .fields
        .get("url")
        .is_some_and(|u| u.contains("dblp.org"));

    if has_doi || has_dblp {
        *is_verified = true;
        let source = if has_doi { "crossref" } else { "dblp" };
        entry.fields.insert(
            "dider_note".to_string(),
            format!(
                "Originally cited as: {:?}. Upgraded to canonical publication via {}.",
                parsed.raw, source
            ),
        );
    }
}

pub fn determine_key_candidate(
    entry: &BibEntry,
    status: &CitationStatus,
    is_verified: bool,
) -> String {
    let base_key = match status {
        CitationStatus::VerifiedCanonical { source, .. }
            if source == "local source bibliography" =>
        {
            if entry.key.is_empty() {
                KeyGenerator::generate(entry)
            } else if is_verified && entry.key.starts_with("UNVERIFIED-") {
                entry
                    .key
                    .strip_prefix("UNVERIFIED-")
                    .unwrap_or(&entry.key)
                    .to_string()
            } else {
                entry.key.clone()
            }
        }
        _ => {
            let generated_key = KeyGenerator::generate(entry);
            if generated_key.is_empty() {
                entry
                    .key
                    .strip_prefix("UNVERIFIED-")
                    .unwrap_or(&entry.key)
                    .to_string()
            } else {
                generated_key
            }
        }
    };

    if is_verified {
        if let Some(stripped) = base_key.strip_prefix("UNVERIFIED-") {
            stripped.to_string()
        } else if base_key.is_empty() {
            entry
                .key
                .strip_prefix("UNVERIFIED-")
                .unwrap_or(&entry.key)
                .to_string()
        } else {
            base_key
        }
    } else if base_key.starts_with("UNVERIFIED-") {
        base_key
    } else {
        format!("UNVERIFIED-{}", base_key)
    }
}

pub fn default_output_path(pdf_path: &Path) -> PathBuf {
    let parent = pdf_path.parent().unwrap_or(Path::new(""));
    let stem = pdf_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("references");
    parent.join(format!("{}_refs.bib", stem))
}

pub fn append_to_file(target: &Path, entries: &[String], backup: bool) -> anyhow::Result<()> {
    if let Some(parent) = target.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    let write_target =
        crate::fs_utils::resolved_write_target(target).unwrap_or_else(|_| target.to_path_buf());
    let _lock = crate::fs_utils::lock_file_exclusive(&write_target)?;

    let mut content = if write_target.exists() {
        std::fs::read_to_string(&write_target)?
    } else {
        String::new()
    };

    if !content.is_empty() && !content.ends_with('\n') {
        content.push('\n');
    }

    for e in entries {
        content.push_str(e);
        content.push('\n');
    }

    if backup {
        crate::fs_utils::backup_before_rewrite(&write_target, content.as_bytes())?;
    }
    crate::fs_utils::replace_atomically(&write_target, content.as_bytes())?;
    Ok(())
}

pub fn overwrite_to_file(target: &Path, entries: &[String], backup: bool) -> anyhow::Result<()> {
    if let Some(parent) = target.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    let write_target =
        crate::fs_utils::resolved_write_target(target).unwrap_or_else(|_| target.to_path_buf());
    let _lock = crate::fs_utils::lock_file_exclusive(&write_target)?;

    let mut content = String::new();
    for e in entries {
        content.push_str(e);
        content.push('\n');
    }

    if backup {
        crate::fs_utils::backup_before_rewrite(&write_target, content.as_bytes())?;
    }
    crate::fs_utils::replace_atomically(&write_target, content.as_bytes())?;
    Ok(())
}

#[cfg(test)]
#[path = "refs_writer_tests.rs"]
mod tests;
