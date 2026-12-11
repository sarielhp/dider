use super::refs::{CitationStatus, ResolvedCitation};
use crate::config::Config;
use crate::formatter;
use crate::key_generator::KeyGenerator;
use crate::models::BibEntry;
use crate::pdf_refs_parser::ParsedReference;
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

/// First free key for `base_key`, comparing case-insensitively (BibTeX
/// ignores key case, so `Smith2020` and `smith2020` collide). Suffixes
/// follow `pdf_refs_parser::disambiguate_key`: `a`..`z`, then `_1`, `_2`.
/// The chosen key is inserted into `used_keys` in its original case.
pub fn disambiguate_key_case_insensitive(
    base_key: &str,
    used_keys: &mut HashSet<String>,
) -> String {
    let taken = |candidate: &str, used: &HashSet<String>| {
        used.contains(candidate) || used.iter().any(|k| k.eq_ignore_ascii_case(candidate))
    };
    if !taken(base_key, used_keys) {
        used_keys.insert(base_key.to_string());
        return base_key.to_string();
    }
    for suffix in b'a'..=b'z' {
        let candidate = format!("{}{}", base_key, suffix as char);
        if !taken(&candidate, used_keys) {
            used_keys.insert(candidate.clone());
            return candidate;
        }
    }
    let mut counter = 1;
    loop {
        let candidate = format!("{base_key}_{counter}");
        if !taken(&candidate, used_keys) {
            used_keys.insert(candidate.clone());
            return candidate;
        }
        counter += 1;
    }
}

/// Parses the append target (or an empty database when it does not exist
/// yet) so keys and content already present can be honoured. An unparsable
/// target is an error before anything is written, leaving it unchanged.
fn load_existing_append_target(target: &Path) -> anyhow::Result<crate::models::BibDatabase> {
    let resolved =
        crate::fs_utils::resolved_write_target(target).unwrap_or_else(|_| target.to_path_buf());
    if !resolved.exists() {
        return Ok(crate::models::BibDatabase::new());
    }
    let content = std::fs::read_to_string(&resolved)?;
    crate::parser::parse_bib_with_hint(&content, Some(&target.to_string_lossy()))
}

pub async fn write_resolved_entries(
    resolved: &mut [ResolvedCitation],
    output: Option<&str>,
    pdf_path: &Path,
    opts: WriteResolvedOptions,
) -> anyhow::Result<Option<PathBuf>> {
    let config = Config::load();
    let mut used_keys = HashSet::new();
    let target_path = if opts.stdout {
        None
    } else {
        Some(output.map_or_else(|| default_output_path(pdf_path), PathBuf::from))
    };
    // Appending to an existing bibliography: seed the used keys and a
    // content index from it, so a distinct work whose key is taken gets a
    // suffix and a work already present (same DOI or title) is not appended
    // twice. Overwriting and stdout start fresh, as before.
    let mut append_index: Option<crate::merger::MergeIndex> = None;
    if opts.append
        && let Some(target) = &target_path
    {
        append_index = Some(append_seed(target, &mut used_keys)?);
    }
    let (formatted_entries, unverified_count, skipped_duplicates) =
        format_all_resolved(resolved, &config, &mut used_keys, opts, &mut append_index).await;
    warn_if_unverified(unverified_count, formatted_entries.len(), resolved);

    if opts.stdout {
        for entry_str in formatted_entries {
            formatter::print_bibtex(&entry_str);
        }
        return Ok(None);
    }

    let Some(target_path) = target_path else {
        return Ok(None);
    };
    if skipped_duplicates > 0 {
        eprintln!(
            "Skipped {skipped_duplicates} duplicate entr(ies) already present in {}",
            target_path.display()
        );
    }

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

fn append_seed(
    target: &Path,
    used_keys: &mut HashSet<String>,
) -> anyhow::Result<crate::merger::MergeIndex> {
    let existing = load_existing_append_target(target)?;
    used_keys.extend(existing.entries.iter().map(|e| e.key.clone()));
    Ok(crate::merger::MergeIndex::build(&existing))
}

/// Formats every citation in order, assigning keys against `used_keys`.
/// When `append_index` is present, citations duplicating its content
/// (same DOI or title, key cleared for the probe) are skipped and every
/// written entry is added to the index for the ones that follow. Returns
/// the formatted entries, the unverified count among them, and how many
/// duplicates were skipped.
async fn format_all_resolved(
    resolved: &mut [ResolvedCitation],
    config: &Config,
    used_keys: &mut HashSet<String>,
    opts: WriteResolvedOptions,
    append_index: &mut Option<crate::merger::MergeIndex>,
) -> (Vec<String>, usize, usize) {
    let total_count = resolved.len();
    let mut enrich_spinner = if !opts.stdout && total_count > 1 {
        Some(crate::Spinner::new(format!(
            "Formatting and verifying {total_count} references..."
        )))
    } else {
        None
    };
    let mut formatted_entries = Vec::with_capacity(total_count);
    let mut unverified_count = 0;
    let mut skipped_duplicates = 0usize;
    for (idx, r) in resolved.iter_mut().enumerate() {
        if let Some(index) = &append_index {
            let mut probe = r.entry.clone();
            probe.key.clear();
            if index.find_match(&probe).is_some() {
                skipped_duplicates += 1;
                continue;
            }
        }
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
            config,
            used_keys,
            opts.no_enrich,
            opts.offline,
            opts.no_ai,
        )
        .await;
        if !is_verified {
            unverified_count += 1;
        }
        if let Some(index) = append_index {
            index.add_entry(&r.entry);
        }
        formatted_entries.push(formatted);
    }
    if let Some(ref mut s) = enrich_spinner {
        s.finish_and_clear();
    }
    (formatted_entries, unverified_count, skipped_duplicates)
}

fn warn_if_unverified(
    unverified_count: usize,
    written_count: usize,
    resolved: &[ResolvedCitation],
) {
    if unverified_count == 0 {
        return;
    }
    let has_explicit_keys = resolved.iter().any(|r| r.parsed.key.is_some());
    let note_suffix = if has_explicit_keys {
        "Marked with 'dider_note'."
    } else {
        "Marked with 'UNVERIFIED-' key prefix and 'dider_note'."
    };
    eprintln!(
        "{}",
        format!(
            "⚠️  WARNING: {unverified_count}/{written_count} written entr(ies), including the paper's own entry if present, could NOT be verified against registries! {note_suffix}"
        )
        .yellow()
        .bold()
    );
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

    // An explicit key from the paper is honoured when it is a usable
    // citation key; empty or invalid values fall back to the generated key.
    // Either way the key is disambiguated case-insensitively against every
    // key already used (seeded from the append target when appending).
    let explicit_key = r
        .parsed
        .key
        .as_deref()
        .map(str::trim)
        .filter(|k| KeyGenerator::is_valid_citation_key(k));
    let key_candidate = if let Some(explicit_key) = explicit_key {
        disambiguate_key_case_insensitive(explicit_key, used_keys)
    } else {
        let cand = determine_key_candidate(&entry, &r.status, is_verified);
        disambiguate_key_case_insensitive(&cand, used_keys)
    };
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
