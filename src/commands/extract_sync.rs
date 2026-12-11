//! Citation-key synchronisation for the `extract` commands: dependency
//! closure, macro/preamble merging and writing the target bibliography.
//! Child module of `commands::extract`.

use crate::formatter;
use crate::latex_parser::CitedKeys;
use crate::models::BibDatabase;
use std::collections::HashSet;
use std::path::Path;

/// The keys a document cites: its explicit keys, or with `\nocite{*}`
/// also every `source` entry (explicit keys first, then the rest in
/// bibliography order), as BibTeX does.
pub(crate) fn effective_cited_keys(cited: CitedKeys, source: &BibDatabase) -> Vec<String> {
    let mut keys = cited.keys;
    if cited.all {
        let mut seen: HashSet<String> = keys.iter().cloned().collect();
        for entry in &source.entries {
            if seen.insert(entry.key.clone()) {
                keys.push(entry.key.clone());
            }
        }
    }
    keys
}

pub(crate) fn dependency_keys(
    keys: &[String],
    source: &BibDatabase,
    target: &BibDatabase,
) -> Vec<String> {
    let source_map = source.key_map();
    let target_map = target.key_map();
    let mut pending: Vec<_> = keys.iter().cloned().map(|key| (key, false)).collect();
    let mut seen = HashSet::new();
    let mut required = Vec::new();
    while let Some((key, expanded)) = pending.pop() {
        if expanded {
            required.push(key);
            continue;
        }
        // Resolve case differences and former keys to the entry's own key,
        // so citing both spellings yields the entry once, under its
        // current key (the maps fold keys and know former keys).
        let canonical = target_map
            .get(key.as_str())
            .or_else(|| source_map.get(key.as_str()))
            .map(|entry| entry.key.clone())
            .unwrap_or_else(|| key.clone());
        if !seen.insert(canonical.clone()) {
            continue;
        }
        pending.push((canonical.clone(), true));
        if let Some(entry) = target_map
            .get(canonical.as_str())
            .or_else(|| source_map.get(canonical.as_str()))
        {
            pending.extend(entry.referenced_keys().into_iter().map(|key| (key, false)));
        }
    }
    // Reverse postorder keeps referring entries before their dependencies.
    required.reverse();
    required
}

pub(crate) fn sync_keys_to_db(
    keys: &[String],
    source_db: &BibDatabase,
    target_db: &mut BibDatabase,
) -> usize {
    let mut roots = keys.to_vec();
    roots.extend(target_db.entries.iter().map(|entry| entry.key.clone()));
    let required = dependency_keys(&roots, source_db, target_db);
    let mut existing: HashSet<String> = target_db.entries.iter().map(|e| e.key.clone()).collect();
    let source_map = source_db.key_map();
    let mut added = 0;

    for key in &required {
        if existing.contains(key.as_str()) {
            continue;
        }
        if let Some(&entry) = source_map.get(key.as_str()) {
            target_db.insert(entry.clone());
            existing.insert(entry.key.clone());
            added += 1;
        } else {
            eprintln!(
                "{}",
                crate::ui::warning(&format!(
                    "Citation key '{key}' not found in source bibliographies."
                ))
            );
        }
    }

    if added > 0 {
        sync_macros_and_preambles(source_db, target_db);
    }
    added
}

/// Adds to `target_db` only the source macros its entries (transitively)
/// reference and that it does not already define. Macros already present in
/// the target are never removed or overridden.
pub(crate) fn sync_macros_and_preambles(source_db: &BibDatabase, target_db: &mut BibDatabase) {
    // Preambles first: macros they reference are then part of the
    // required set computed below.
    sync_preambles(source_db, target_db);
    let required = target_db.required_macros(&source_db.macros);
    push_undefined_macros(required, target_db);
}

/// Merges every header (all macros and preambles) of a source bibliography
/// into a combined database; used when stacking several source files.
pub(crate) fn merge_all_headers(source_db: &BibDatabase, target_db: &mut BibDatabase) {
    push_undefined_macros(source_db.macros.iter().cloned(), target_db);
    sync_preambles(source_db, target_db);
}

/// Appends, in source order, every definition whose name the target did not
/// define before this call. Redefinitions within the source are all kept (a
/// later `@string` legitimately overrides an earlier one), while a name the
/// target already defines is never overridden. Names compare
/// case-insensitively, as in BibTeX.
fn push_undefined_macros(
    macros: impl IntoIterator<Item = (String, String)>,
    target_db: &mut BibDatabase,
) {
    let predefined: HashSet<String> = target_db
        .macros
        .iter()
        .map(|(name, _)| name.to_ascii_lowercase())
        .collect();
    for m in macros {
        if !predefined.contains(&m.0.to_ascii_lowercase()) {
            target_db.macros.push(m);
        }
    }
}

fn sync_preambles(source_db: &BibDatabase, target_db: &mut BibDatabase) {
    for p in &source_db.preambles {
        if !target_db.preambles.contains(p) {
            target_db.preambles.push(p.clone());
        }
    }
}

pub(crate) fn write_target_db(target_path: &Path, target_db: &BibDatabase) -> anyhow::Result<()> {
    let formatted = formatter::format_bibliography(target_db);
    crate::fs_utils::replace_atomically(target_path, formatted.as_bytes())?;
    Ok(())
}

/// The entries of `source` cited by `keys`, with their crossref/xdata parents
/// (referrers first) and every source preamble, plus the keys (cited or
/// parent) that `source` lacks. Macros are left to the caller, because
/// enrichment may still add references: finish with
/// `db.macros = db.required_macros(&source.macros)`.
pub(crate) fn collect_cited_entries(
    keys: &[String],
    source: &BibDatabase,
) -> (BibDatabase, Vec<String>) {
    let mut extracted = BibDatabase::new();
    extracted.preambles = source.preambles.clone();
    let mut missing = Vec::new();
    let entry_map = source.key_map();
    for key in dependency_keys(keys, source, &extracted) {
        if let Some(&entry) = entry_map.get(key.as_str()) {
            extracted.insert(entry.clone());
        } else {
            missing.push(key);
        }
    }
    (extracted, missing)
}
