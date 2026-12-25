//! `dider latex fix-keys`: re-keys a paper's bibliography files (as
//! `dider bibfile format keys -i` does) and rewrites the paper's `\cite` keys
//! in one step. Everything is computed in memory first; files are then
//! staged beside their targets and swapped in together, so a failure leaves
//! the bibliography and the paper consistent.

use crate::commands::fix_keys_one::{merge_fixes, replace_citation_keys};
use crate::commands::format_keys::{Rekeyed, rekey_bib_text};
use crate::fs_utils::{FileLockGuard, format_display_path, write_backup};
use crate::key_generator::KeyGenerator;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

/// User-facing options of `dider latex fix-keys`.
#[derive(Debug, Clone, Default)]
pub struct FixKeysOptions {
    /// Bibliography files given with `-b`; empty means discover them.
    pub bibs: Vec<String>,
    pub key_style: Option<String>,
    pub dry_run: bool,
    pub no_backup: bool,
}

/// Swaps one staged file over its target (injectable for failure tests).
pub(crate) type Swap<'a> = dyn FnMut(tempfile::NamedTempFile, &Path) -> anyhow::Result<()> + 'a;

/// What the run depends on besides the options: the bibliography that must
/// not be re-keyed unless named with `-b`, and the final file swap.
pub(crate) struct RunEnv<'a> {
    pub protected_bib: Option<PathBuf>,
    pub swap: &'a mut Swap<'a>,
}

/// One bibliography file read and re-keyed in memory.
pub(crate) struct BibPlan {
    pub path: PathBuf,
    pub original: String,
    pub rekeyed: Rekeyed,
}

impl BibPlan {
    /// `(old, new)` for every entry, in entry order.
    fn key_pairs(&self) -> impl Iterator<Item = (&str, &str)> {
        self.rekeyed
            .original_keys
            .iter()
            .zip(&self.rekeyed.db.entries)
            .map(|(old, entry)| (old.as_str(), entry.key.as_str()))
    }

    fn renames(&self) -> impl Iterator<Item = (&str, &str)> {
        self.key_pairs().filter(|(old, new)| old != new)
    }
}

/// A file whose content changes, with its current bytes for rollback.
pub(crate) struct PendingWrite {
    pub path: PathBuf,
    pub original: String,
    pub updated: String,
}

pub fn run(file_path: &str, opts: FixKeysOptions) -> anyhow::Result<()> {
    let protected_bib = protected_main_bib();
    let mut swap = crate::fs_utils::persist_staged;
    let mut env = RunEnv {
        protected_bib,
        swap: &mut swap,
    };
    let result = run_with(file_path, &opts, &mut env);
    if let Err(err) = &result
        && !opts.dry_run
        && !file_path.is_empty()
    {
        save_rekey_failure_report(Path::new(file_path), &opts, err);
    }
    result
}

/// The globally configured main bibliography (empty under `--nocfg`).
fn protected_main_bib() -> Option<PathBuf> {
    let config = crate::config::Config::load();
    let main = config.global_main_bib.trim();
    if main.is_empty() {
        return None;
    }
    let expanded = crate::config::expand_tilde(main);
    Path::new(&expanded).canonicalize().ok()
}

pub(crate) fn run_with(
    file_path: &str,
    opts: &FixKeysOptions,
    env: &mut RunEnv<'_>,
) -> anyhow::Result<()> {
    anyhow::ensure!(
        !file_path.is_empty(),
        "Usage: dider latex rekey <file.tex> [-b <file.bib>]"
    );
    let raw = Path::new(file_path);
    anyhow::ensure!(raw.exists(), "file not found: {}", file_path);
    let tex_path = crate::fs_utils::resolved_write_target(raw)?;
    let bib_paths = resolve_bib_paths(&tex_path, &opts.bibs, env.protected_bib.as_deref())?;
    let docs = crate::latex_parser::LatexParser::extract_document_files(&tex_path)
        .unwrap_or_else(|_| vec![tex_path.clone()]);
    let style = opts
        .key_style
        .clone()
        .unwrap_or_else(crate::config::Config::key_style_resolved);

    // A dry run creates nothing on disk, not even lock files.
    let _locks = if opts.dry_run {
        Vec::new()
    } else {
        lock_all(&bib_paths, &docs)?
    };
    let spinner = crate::Spinner::new_interactive("Re-keying bibliography and LaTeX citations...");
    let plans = plan_bibs(&bib_paths, &style)?;
    check_key_collisions(&plans)?;
    let fixes = build_cite_mapping(&plans)?;
    let writes = collect_writes(&plans, &docs, &fixes)?;

    if opts.dry_run {
        drop(spinner);
        report_renames(&plans);
        report_dry_run(&writes);
        return Ok(());
    }
    if writes.is_empty() {
        if let Some(mut sp) = spinner {
            sp.finish_and_clear();
        }
        report_renames(&plans);
        println!("No changes: bibliography keys and \\cite commands are already up to date.");
        save_rekey_success_report(&tex_path, &bib_paths, &docs, &writes, &plans, &style);
        return Ok(());
    }
    commit_writes(&writes, env.swap)?;
    // Backups are written only once every file is in place, so a failed run
    // leaves the earlier undo state (`<file>.bak`) untouched.
    if !opts.no_backup {
        for w in &writes {
            write_backup(&w.path, w.original.as_bytes()).map_err(|e| {
                e.context("the files were rewritten, but an undo backup could not be written")
            })?;
        }
    }
    if let Some(mut sp) = spinner {
        let renamed: usize = plans.iter().map(|p| p.renames().count()).sum();
        sp.success(format!(
            "Re-keyed {renamed} entry(ies) across {} file(s)",
            writes.len()
        ));
    }
    report_renames(&plans);
    report_written(&writes, &plans);
    save_rekey_success_report(&tex_path, &bib_paths, &docs, &writes, &plans, &style);
    Ok(())
}

fn save_rekey_success_report(
    tex_path: &Path,
    bib_paths: &[PathBuf],
    docs: &[PathBuf],
    writes: &[PendingWrite],
    plans: &[BibPlan],
    style: &str,
) {
    use crate::report_cache::{CachedReport, ReportStatus, fingerprint_file, save_report};

    let mut files = Vec::new();
    let mut seen = HashSet::new();
    for p in bib_paths.iter().chain(docs.iter()) {
        if let Some(fp) = fingerprint_file(p)
            && seen.insert(fp.path.clone())
        {
            files.push(fp);
        }
    }
    let renames: Vec<(String, String)> = plans
        .iter()
        .flat_map(|p| p.renames().map(|(o, n)| (o.to_string(), n.to_string())))
        .collect();
    let headline = if writes.is_empty() {
        "PASSED · all keys already up to date".to_string()
    } else {
        format!(
            "PASSED · {} key(s) renamed across {} file(s)",
            renames.len(),
            writes.len()
        )
    };
    let mut lines = vec![format!("Key style: {style}")];
    if writes.is_empty() {
        lines.push("No files changed; bibliography and \\cite keys match style.".to_string());
    } else {
        lines.push(format!("Updated {} file(s):", writes.len()));
        for w in writes {
            lines.push(format!("  {}", format_display_path(&w.path)));
        }
    }
    if !renames.is_empty() {
        lines.push(String::new());
        lines.push("Renamed keys:".to_string());
        for (old, new) in renames.iter().take(50) {
            lines.push(format!("  {old} -> {new}"));
        }
        if renames.len() > 50 {
            lines.push(format!("  ... ({} more)", renames.len() - 50));
        }
    }
    save_report(&CachedReport::new(
        "latex_rekey",
        tex_path,
        ReportStatus::Passed,
        headline,
        format!("dider latex rekey {}", format_display_path(tex_path)),
        files,
        lines,
    ));
}

fn save_rekey_failure_report(tex_path: &Path, opts: &FixKeysOptions, err: &anyhow::Error) {
    use crate::report_cache::{CachedReport, ReportStatus, fingerprint_file, save_report};

    let mut files = Vec::new();
    if let Some(fp) = fingerprint_file(tex_path) {
        files.push(fp);
    }
    for b in &opts.bibs {
        if let Some(fp) = fingerprint_file(Path::new(b)) {
            files.push(fp);
        }
    }
    if opts.bibs.is_empty()
        && let Some(dir) = tex_path.parent()
        && let Ok(entries) = std::fs::read_dir(dir)
    {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_file()
                && p.extension().is_some_and(|e| e == "bib")
                && let Some(fp) = fingerprint_file(&p)
            {
                files.push(fp);
            }
        }
    }
    save_report(&CachedReport::new(
        "latex_rekey",
        tex_path,
        ReportStatus::Failed,
        "FAIL · re-key failed".to_string(),
        format!("dider latex rekey {}", format_display_path(tex_path)),
        files,
        vec![format!("[ERROR] {err:#}")],
    ));
}

/// The `.bib` files to re-key: those given with `-b`, or else the ones the
/// document names in `\bibliography` / `\addbibresource` (following
/// `\input`). Discovery never picks the configured main bibliography.
pub(crate) fn resolve_bib_paths(
    tex_path: &Path,
    explicit: &[String],
    protected: Option<&Path>,
) -> anyhow::Result<Vec<PathBuf>> {
    if !explicit.is_empty() {
        let mut seen = BTreeSet::new();
        let mut out = Vec::new();
        for b in explicit {
            let p = Path::new(b);
            anyhow::ensure!(p.exists(), "Specified bibliography file not found: {b}");
            let resolved = p.canonicalize()?;
            if seen.insert(resolved.clone()) {
                out.push(resolved);
            }
        }
        return Ok(out);
    }
    let found = crate::latex_parser::LatexParser::extract_bib_files(tex_path)?;
    anyhow::ensure!(
        !found.is_empty(),
        "No bibliography found: {} names no existing .bib file in \\bibliography or \\addbibresource \
         (files outside the document's directory are ignored). Pass it with -b <file.bib>.",
        tex_path.display()
    );
    if let Some(main) = protected
        && let Some(hit) = found.iter().find(|p| p.as_path() == main)
    {
        anyhow::bail!(
            "Refusing to re-key the configured main bibliography {} found through the document; \
             pass it with -b to re-key it on purpose.",
            hit.display()
        );
    }
    Ok(found)
}

/// Locks every file that may be written, in a fixed order.
fn lock_all(bibs: &[PathBuf], docs: &[PathBuf]) -> anyhow::Result<Vec<FileLockGuard>> {
    let ordered: BTreeSet<&PathBuf> = bibs.iter().chain(docs).collect();
    ordered
        .into_iter()
        .map(|p| crate::fs_utils::lock_file_exclusive(p))
        .collect()
}

pub(crate) fn plan_bibs(paths: &[PathBuf], style: &str) -> anyhow::Result<Vec<BibPlan>> {
    paths
        .iter()
        .map(|path| {
            let original = std::fs::read_to_string(path).map_err(|e| {
                anyhow::anyhow!("failed to read bib file '{}': {e}", path.display())
            })?;
            let rekeyed = rekey_bib_text(&original, path, style)?;
            Ok(BibPlan {
                path: path.clone(),
                original,
                rekeyed,
            })
        })
        .collect()
}

/// A key used by two entries of one file is refused: BibTeX resolves
/// `\cite{dup}` to the first entry, but each entry gets its own new key, so
/// no single rewrite is correct.
fn check_duplicate_keys(plan: &BibPlan) -> anyhow::Result<()> {
    // BibTeX keys are case-insensitive (see `bibfile lint`), so `Smith20`
    // and `smith20` are the same key as far as `\cite` resolution goes.
    let mut seen = HashSet::new();
    for (old, _) in plan.key_pairs() {
        anyhow::ensure!(
            seen.insert(old.to_lowercase()),
            "Duplicate key '{old}' in {}: two entries share it, so its \\cite commands \
             cannot be rewritten. Rename or remove one of the entries first.",
            plan.path.display()
        );
    }
    Ok(())
}

/// No key may appear twice in one file. Two bibliography files must not end
/// with the same key for different entries, and a key shared by two files
/// (the same entry kept in both) must become the same new key in each.
pub(crate) fn check_key_collisions(plans: &[BibPlan]) -> anyhow::Result<()> {
    for plan in plans {
        check_duplicate_keys(plan)?;
    }
    // Keys compare case-insensitively, as BibTeX resolves them.
    let mut by_new: HashMap<String, (&Path, &str)> = HashMap::new();
    let mut by_old: HashMap<String, (&Path, &str)> = HashMap::new();
    for plan in plans {
        for (old, new) in plan.key_pairs() {
            let here = plan.path.as_path();
            if let Some(&(file, other_old)) = by_new.get(&new.to_lowercase())
                && file != here
                && other_old.to_lowercase() != old.to_lowercase()
            {
                anyhow::bail!(
                    "Key collision: '{old}' in {} and '{other_old}' in {} would both become '{new}'. \
                     Re-key the files separately or merge them first.",
                    here.display(),
                    file.display()
                );
            }
            if let Some(&(file, other_new)) = by_old.get(&old.to_lowercase())
                && file != here
                && other_new.to_lowercase() != new.to_lowercase()
            {
                anyhow::bail!(
                    "Key '{old}' appears in {} and {} but would become '{other_new}' and '{new}'. \
                     Remove the duplicate entry first.",
                    file.display(),
                    here.display()
                );
            }
            by_new.entry(new.to_lowercase()).or_insert((here, old));
            by_old.entry(old.to_lowercase()).or_insert((here, new));
        }
    }
    Ok(())
}

/// The `\cite` rewrite map: this run's renames, plus older `% former-key:`
/// records whose key is no longer used by any entry. All keys are replaced
/// in one pass, so a key that moved to another entry in this run is safe.
pub(crate) fn build_cite_mapping(plans: &[BibPlan]) -> anyhow::Result<HashMap<String, String>> {
    let live: HashSet<&str> = plans
        .iter()
        .flat_map(|p| p.key_pairs())
        .map(|(_, n)| n)
        .collect();
    let mut renames = HashMap::new();
    for plan in plans {
        let own = plan
            .renames()
            .map(|(o, n)| (o.to_string(), n.to_string()))
            .collect();
        merge_fixes(&mut renames, own)?;
    }
    let mut historical = HashMap::new();
    for plan in plans {
        let mut own = HashMap::new();
        for entry in &plan.rekeyed.db.entries {
            for former in &entry.former_keys {
                let usable = former != &entry.key
                    && !live.contains(former.as_str())
                    && !renames.contains_key(former)
                    && KeyGenerator::is_valid_citation_key(former);
                if usable && let Some(prev) = own.insert(former.clone(), entry.key.clone()) {
                    anyhow::ensure!(
                        prev == entry.key,
                        "Conflicting former-key mappings in {}: key '{former}' is claimed by both '{prev}' and '{}'",
                        plan.path.display(),
                        entry.key
                    );
                }
            }
        }
        merge_fixes(&mut historical, own)?;
    }
    renames.extend(historical);
    Ok(renames)
}

/// Every file whose content changes: re-keyed `.bib` files first, then the
/// document and its `\input` files.
pub(crate) fn collect_writes(
    plans: &[BibPlan],
    docs: &[PathBuf],
    fixes: &HashMap<String, String>,
) -> anyhow::Result<Vec<PendingWrite>> {
    let mut writes: Vec<PendingWrite> = plans
        .iter()
        .filter(|p| p.rekeyed.formatted != p.original)
        .map(|p| PendingWrite {
            path: p.path.clone(),
            original: p.original.clone(),
            updated: p.rekeyed.formatted.clone(),
        })
        .collect();
    if fixes.is_empty() {
        return Ok(writes);
    }
    for doc in docs {
        let original = std::fs::read_to_string(doc)
            .map_err(|e| anyhow::anyhow!("failed to read {}: {e}", doc.display()))?;
        let updated = replace_citation_keys(&original, fixes);
        if updated != original {
            writes.push(PendingWrite {
                path: doc.clone(),
                original,
                updated,
            });
        }
    }
    Ok(writes)
}

/// Stages every new file beside its target, then swaps them in. A staging
/// failure changes nothing; a swap failure restores, from their original
/// content, the files already swapped and the failing one (a swap may fail
/// after its rename, e.g. while syncing the directory).
pub(crate) fn commit_writes(writes: &[PendingWrite], swap: &mut Swap<'_>) -> anyhow::Result<()> {
    let staged = writes
        .iter()
        .map(|w| crate::fs_utils::stage_replacement(&w.path, w.updated.as_bytes()))
        .collect::<anyhow::Result<Vec<_>>>()
        .map_err(|e| e.context("could not stage the new files; nothing was changed"))?;
    for (done, (temp, w)) in staged.into_iter().zip(writes).enumerate() {
        if let Err(err) = swap(temp, &w.path) {
            return Err(rollback(&writes[..=done], err));
        }
    }
    Ok(())
}

fn rollback(done: &[PendingWrite], err: anyhow::Error) -> anyhow::Error {
    let failed: Vec<String> = done
        .iter()
        .filter_map(|w| {
            crate::fs_utils::replace_atomically(&w.path, w.original.as_bytes())
                .err()
                .map(|e| format!("{}: {e}", w.path.display()))
        })
        .collect();
    if failed.is_empty() {
        err.context("rekey failed; every file was restored, nothing was changed")
    } else {
        err.context(format!(
            "rekey failed and could not restore: {}",
            failed.join("; ")
        ))
    }
}

fn report_renames(plans: &[BibPlan]) {
    for plan in plans {
        let renames: Vec<_> = plan.renames().collect();
        if renames.is_empty() {
            continue;
        }
        println!(
            "{}: {} key(s) renamed",
            format_display_path(&plan.path),
            renames.len()
        );
        for (old, new) in renames {
            println!("  {old} -> {new}");
        }
    }
}

fn report_dry_run(writes: &[PendingWrite]) {
    if writes.is_empty() {
        println!("Dry run: nothing would change.");
        return;
    }
    println!("Dry run: would update {} file(s):", writes.len());
    for w in writes {
        println!("  {}", format_display_path(&w.path));
    }
}

/// Keys of this run's renames that are also new keys of this run's renames:
/// the key moved from one entry to another, so citations of it in other
/// documents are ambiguous and cannot be rewritten automatically.
fn moved_keys<'a>(renames: &[(&'a str, &'a str)]) -> Vec<&'a str> {
    let new_keys: HashSet<&str> = renames.iter().map(|(_, new)| *new).collect();
    renames
        .iter()
        .map(|(old, _)| *old)
        .filter(|old| new_keys.contains(old))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

fn report_written(writes: &[PendingWrite], plans: &[BibPlan]) {
    for w in writes {
        println!("Updated {}.", format_display_path(&w.path));
    }
    for plan in plans {
        let renames: Vec<_> = plan.renames().collect();
        if renames.is_empty() {
            continue;
        }
        let moved = moved_keys(&renames);
        if moved.is_empty() {
            println!(
                "Other documents citing {0} can be updated with 'dider latex rekey --tex-only <file.tex> -b {0}'.",
                format_display_path(&plan.path)
            );
        } else {
            println!(
                "Other documents citing {} cannot be updated automatically: these keys now name a different entry: {}. Update their \\cite commands by hand.",
                format_display_path(&plan.path),
                moved.join(", ")
            );
        }
    }
}

#[cfg(test)]
#[path = "fix_keys_tests.rs"]
mod tests;
