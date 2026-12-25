//! Citation-key synchronisation for the `extract` commands: dependency
//! closure, macro/preamble merging and writing the target bibliography.
//! Child module of `commands::extract`.

use crate::formatter;
use crate::latex_parser::CitedKeys;
use crate::models::BibDatabase;
use regex::Regex;
use std::collections::HashSet;
use std::path::Path;
use std::sync::LazyLock;

static DEFINES_COMMAND_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"\\(?:(?:re)?newcommand|providecommand|DeclareRobustCommand)\*?\s*\{?\s*\\([A-Za-z]+)|\\def\s*\\([A-Za-z]+)",
    )
    .unwrap()
});
static USES_COMMAND_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\\([A-Za-z]+)").unwrap());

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

/// Adds to `target_db` only the source macros and preambles its entries
/// (transitively) reference and that it does not already define. Macros
/// already present in the target are never removed or overridden.
pub(crate) fn sync_macros_and_preambles(source_db: &BibDatabase, target_db: &mut BibDatabase) {
    let required = target_db.required_macros(&source_db.macros);
    push_undefined_macros(required, target_db);
    sync_required_preambles(source_db, target_db);
    // Capture any @string macro referenced via `#` inside a newly selected preamble.
    let required = target_db.required_macros(&source_db.macros);
    push_undefined_macros(required, target_db);
}

/// Merges every header (all macros and preambles) of a source bibliography
/// into a combined database; used when stacking several source files.
pub(crate) fn merge_all_headers(source_db: &BibDatabase, target_db: &mut BibDatabase) {
    push_undefined_macros(source_db.macros.iter().cloned(), target_db);
    sync_all_preambles(source_db, target_db);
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

fn sync_all_preambles(source_db: &BibDatabase, target_db: &mut BibDatabase) {
    for p in &source_db.preambles {
        if !target_db.preambles.contains(p) {
            target_db.preambles.push(p.clone());
        }
    }
}

fn defined_commands(preamble: &str) -> Vec<String> {
    DEFINES_COMMAND_RE
        .captures_iter(preamble)
        .filter_map(|cap| {
            cap.get(1)
                .or_else(|| cap.get(2))
                .map(|m| m.as_str().to_string())
        })
        .collect()
}

fn used_commands_in_preamble(preamble: &str) -> Vec<String> {
    let stripped = DEFINES_COMMAND_RE.replace_all(preamble, "");
    USES_COMMAND_RE
        .captures_iter(&stripped)
        .map(|cap| cap[1].to_string())
        .collect()
}

fn used_commands_in_db(db: &BibDatabase) -> HashSet<String> {
    let mut used = HashSet::new();
    for entry in &db.entries {
        for value in entry.fields.values() {
            for cap in USES_COMMAND_RE.captures_iter(value) {
                used.insert(cap[1].to_string());
            }
        }
    }
    for (_, value) in &db.macros {
        for cap in USES_COMMAND_RE.captures_iter(value) {
            used.insert(cap[1].to_string());
        }
    }
    for preamble in &db.preambles {
        used.extend(used_commands_in_preamble(preamble));
    }
    used
}

fn mark_needed_preambles(
    source_preambles: &[String],
    defs: &[Vec<String>],
    selected: &mut [bool],
    used: &mut HashSet<String>,
) -> bool {
    let mut added = false;
    for (idx, p) in source_preambles.iter().enumerate() {
        if selected[idx] {
            continue;
        }
        let needed = defs[idx].is_empty() || defs[idx].iter().any(|cmd| used.contains(cmd));
        if needed {
            selected[idx] = true;
            used.extend(used_commands_in_preamble(p));
            added = true;
        }
    }
    added
}

/// Copies global non-definition preambles and command-defining preambles
/// transitively used by `target_db`'s entries, macros, or existing preambles.
pub(crate) fn sync_required_preambles(source_db: &BibDatabase, target_db: &mut BibDatabase) {
    let mut used = used_commands_in_db(target_db);
    let defs: Vec<Vec<String>> = source_db
        .preambles
        .iter()
        .map(|p| defined_commands(p))
        .collect();
    let mut selected = vec![false; source_db.preambles.len()];
    while mark_needed_preambles(&source_db.preambles, &defs, &mut selected, &mut used) {}
    for (idx, p) in source_db.preambles.iter().enumerate() {
        if selected[idx] && !target_db.preambles.contains(p) {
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
/// (referrers first), plus the keys (cited or parent) that `source` lacks.
/// Macros and preambles are left to the caller, because enrichment may still
/// add references: finish with `sync_macros_and_preambles`.
pub(crate) fn collect_cited_entries(
    keys: &[String],
    source: &BibDatabase,
) -> (BibDatabase, Vec<String>) {
    let mut extracted = BibDatabase::new();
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
