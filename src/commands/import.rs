//! `dider bibfile import`: converts RIS or CSL-JSON records to BibTeX and
//! appends them the way `bibfile add` does: to `-f <file>` or the
//! configured `main_bib`, or to stdout when neither is set. Keys follow
//! SPECS.md; records already in the target (same DOI or title) are skipped,
//! and a distinct work whose key is taken gets a collision suffix.

use crate::config::Config;
use crate::formatter;
use crate::interchange::{Format, work_to_entry};
use crate::key_generator::KeyGenerator;
use crate::merger::MergeIndex;
use crate::models::{BibDatabase, BibEntry};
use crate::shortcut_registry::ShortcutRegistry;
use anyhow::Context;
use std::collections::HashSet;
use std::path::Path;

pub async fn run(input: &str, target_file: Option<&str>, no_enrich: bool) -> anyhow::Result<()> {
    let input_path = Path::new(input);
    let target_bib_path = crate::commands::add::append_target(target_file);
    if !target_bib_path.is_empty()
        && crate::commands::extract::same_path(Path::new(&target_bib_path), input_path)
    {
        anyhow::bail!(
            "Refusing to overwrite the input file {input} with -f; choose a BibTeX target file"
        );
    }
    let mut entries = read_entries(input_path)?;
    let config = Config::load();
    if !no_enrich && config.auto_enrich {
        enrich_new_entries(&mut entries, target_file, &config).await;
    }
    let total = entries.len();
    let added = write_entries(entries, target_file)?;
    eprintln!("Imported {added} of {total} record(s) from {input}.");
    Ok(())
}

/// Auto-enriches, as `bibfile add` does, the entries the target does not
/// already hold (those are skipped on write anyway).
async fn enrich_new_entries(entries: &mut [BibEntry], target_file: Option<&str>, config: &Config) {
    let target = crate::commands::add::append_target(target_file);
    let existing = Path::new(&target)
        .is_file()
        .then(|| crate::parser::load_bib_file(&target).ok())
        .flatten()
        .unwrap_or_default();
    let index = MergeIndex::build(&existing);
    let fresh: Vec<&mut BibEntry> = entries
        .iter_mut()
        .filter(|e| {
            let mut probe = (*e).clone();
            probe.key.clear();
            index.find_match(&probe).is_none()
        })
        .collect();
    if fresh.is_empty() {
        return;
    }
    eprintln!(
        "Enriching {} entr{} (pass --no-enrich to skip)...",
        fresh.len(),
        if fresh.len() == 1 { "y" } else { "ies" }
    );
    for entry in fresh {
        let allow_ai = !entry.fields.contains_key("doi") && Config::ai_enabled();
        let _ = crate::enricher::Enricher::auto_enrich_single_entry(entry, config, allow_ai).await;
    }
}

/// Reads an RIS or CSL-JSON file (recognized by its content) and converts
/// every record to a BibTeX entry with a SPECS.md key.
pub fn read_entries(path: &Path) -> anyhow::Result<Vec<BibEntry>> {
    let content = std::fs::read_to_string(path)
        .with_context(|| format!("failed to read '{}'", path.display()))?;
    let format = Format::detect(&content).ok_or_else(|| {
        anyhow::anyhow!(
            "'{}' is neither RIS (TY  - ...) nor CSL-JSON (an array of items)",
            path.display()
        )
    })?;
    let works = format
        .parse(&content)
        .with_context(|| format!("failed to read '{}'", path.display()))?;
    anyhow::ensure!(!works.is_empty(), "'{}' has no records", path.display());
    Ok(works
        .iter()
        .map(|work| {
            let mut entry = work_to_entry(work);
            entry.key = KeyGenerator::generate(&entry);
            entry
        })
        .collect())
}

/// Entries accepted for writing, and what happened to the others.
#[derive(Default)]
struct Plan {
    formatted: Vec<String>,
    added: Vec<String>,
    /// `(key, existing key)` of records already present.
    skipped: Vec<(String, String)>,
    /// `(generated key, key used)` for distinct works whose key was taken.
    renamed: Vec<(String, String)>,
    invalid: Vec<String>,
}

fn plan(entries: Vec<BibEntry>, existing: &BibDatabase, shortcuts: &ShortcutRegistry) -> Plan {
    let mut index = MergeIndex::build(existing);
    let mut keys: HashSet<String> = existing.iter().map(|e| e.key.to_lowercase()).collect();
    let mut plan = Plan::default();
    for mut entry in entries {
        // Match on content only: an equal key alone is a collision, not a duplicate.
        let mut probe = entry.clone();
        probe.key.clear();
        if let Some(dup) = index.find_match(&probe) {
            plan.skipped.push((entry.key, dup.to_string()));
            continue;
        }
        if keys.contains(&entry.key.to_lowercase()) {
            let free = free_key(&entry.key, &keys);
            plan.renamed.push((entry.key.clone(), free.clone()));
            entry.key = free;
        }
        let text = formatter::format_entry_internal(&entry, &[], shortcuts, true);
        if !is_one_valid_entry(&text) {
            plan.invalid.push(entry.key);
            continue;
        }
        index.add_entry(&entry);
        keys.insert(entry.key.to_lowercase());
        plan.formatted.push(text);
        plan.added.push(entry.key);
    }
    plan
}

/// The first `key` + collision suffix (`a`, `b`, ...) not yet taken.
fn free_key(key: &str, taken: &HashSet<String>) -> String {
    (0..)
        .map(|i| format!("{key}{}", KeyGenerator::generate_suffix(i)))
        .find(|k| !taken.contains(&k.to_lowercase()))
        .unwrap_or_else(|| key.to_string())
}

/// The text is appended verbatim, so it must parse back as exactly one entry.
fn is_one_valid_entry(text: &str) -> bool {
    crate::parser::parse_bib(text).is_ok_and(|db| db.len() == 1)
}

fn report(plan: &Plan, place: &str, to_stderr: bool) {
    let say = |line: String| {
        if to_stderr {
            eprintln!("{line}");
        } else {
            println!("{line}");
        }
    };
    for (key, dup) in &plan.skipped {
        say(format!(
            "Entry [{key}] already exists in {place} (matches duplicate key/DOI [{dup}]). Skipping."
        ));
    }
    for (old, new) in &plan.renamed {
        say(format!(
            "Key [{old}] is taken by a different work in {place}; adding as [{new}]."
        ));
    }
    for key in &plan.invalid {
        eprintln!(
            "{}",
            crate::ui::warning(&format!("[{key}] does not form valid BibTeX; skipped."))
        );
    }
    if !to_stderr {
        for key in &plan.added {
            say(format!("Added [{key}] to {place}"));
        }
    }
}

/// Appends the entries to the target, or prints them; returns how many
/// were added.
fn write_entries(entries: Vec<BibEntry>, target_file: Option<&str>) -> anyhow::Result<usize> {
    let shortcuts = ShortcutRegistry::load(None);
    let target_bib_path = crate::commands::add::append_target(target_file);
    if target_bib_path.is_empty() {
        crate::commands::add::warn_stdout_fallback();
        let plan = plan(entries, &BibDatabase::new(), &shortcuts);
        report(&plan, "the import", true);
        if !plan.formatted.is_empty() {
            formatter::print_bibtex(&plan.formatted.join("\n\n"));
        }
        return Ok(plan.added.len());
    }

    let target = crate::commands::add::prepare_append_target(&target_bib_path)?;
    let _lock = crate::fs_utils::lock_file_exclusive(&target)?;
    let mut content = if target.exists() {
        std::fs::read_to_string(&target)?
    } else {
        String::new()
    };
    let existing = crate::parser::parse_bib_with_hint(&content, Some(&target_bib_path))?;
    let plan = plan(entries, &existing, &shortcuts);
    if !plan.formatted.is_empty() {
        if !content.is_empty() && !content.ends_with('\n') {
            content.push('\n');
        }
        for text in &plan.formatted {
            content.push_str(text);
            content.push('\n');
        }
        crate::fs_utils::rewrite_with_backup(&target, content.as_bytes(), true)?;
    }
    let display_path = crate::fs_utils::format_display_path(&target_bib_path);
    report(&plan, &display_path, false);
    Ok(plan.added.len())
}

#[cfg(test)]
#[path = "import_tests.rs"]
mod tests;
