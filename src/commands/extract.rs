use crate::config::Config;
use crate::formatter;
use crate::latex_parser::{CitedKeys, LatexParser};
use crate::models::BibDatabase;
use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};

pub use super::extract_keys::extract_aux_and_bcf_keys;

/// Behavioural switches of `dider bibfile extract`.
#[derive(Debug, Clone, Copy, Default)]
pub struct ExtractOptions {
    pub prune: bool,
    pub no_compile: bool,
    pub is_global: bool,
    pub no_enrich: bool,
    pub offline: bool,
    pub no_ai: bool,
}

/// Behavioural switches of `dider latex extract`.
#[derive(Debug, Clone, Copy, Default)]
pub struct LatexExtractOptions {
    pub no_enrich: bool,
    pub offline: bool,
}

pub async fn run_bibfile_extract(
    latex_file: &str,
    sources: &[String],
    target_bib: Option<&str>,
    prune: bool,
    no_compile: bool,
    is_global: bool,
    no_enrich: bool,
) -> anyhow::Result<()> {
    let opts = ExtractOptions {
        prune,
        no_compile,
        is_global,
        no_enrich,
        ..ExtractOptions::default()
    };
    run_extract(latex_file, sources, target_bib, opts).await
}

pub async fn run_extract(
    latex_file: &str,
    sources: &[String],
    target_bib: Option<&str>,
    opts: ExtractOptions,
) -> anyhow::Result<()> {
    if latex_file.is_empty() {
        anyhow::bail!(
            "Usage: dider bibfile extract <latex-file> [-s <source.bib>...] [-o <target.bib>] [--prune] [--no-compile] [--no-enrich]"
        );
    }

    let tex_path = Path::new(latex_file);
    if !tex_path.exists() {
        anyhow::bail!("LaTeX document not found: {}", tex_path.display());
    }

    let target_path = resolve_target_bib(tex_path, target_bib, opts.is_global)?;
    if opts.prune && is_target_main_bib(&target_path)? {
        anyhow::bail!(
            "Refusing to prune main bibliography: {}",
            target_path.display()
        );
    }

    let is_embedded_bib = crate::latex_bib_extractor::has_thebibliography(tex_path)?;

    if !is_embedded_bib && !opts.no_compile && !is_latexmk_installed() {
        anyhow::bail!("latexmk is not installed or not found in PATH");
    }

    let _lock = if is_embedded_bib {
        None
    } else {
        Some(crate::fs_utils::lock_file_exclusive(&target_path)?)
    };
    let original_content = if target_path.exists() {
        Some(std::fs::read(&target_path)?)
    } else {
        None
    };

    let sources_db = resolve_sources_db(is_embedded_bib, sources, opts.is_global)?;

    let pipeline_res = if is_embedded_bib {
        execute_embedded_bib_pipeline(tex_path, &target_path, &sources_db, opts).await
    } else {
        let mut target_db = load_or_init_target_bib(&target_path, &sources_db)?;
        execute_extraction_pipeline(tex_path, &target_path, &sources_db, &mut target_db, opts).await
    };

    // The backup is recorded after the run; if that fails, the run is rolled
    // back so the previous contents are never left without a copy.
    let outcome =
        pipeline_res.and_then(|()| backup_run_original(&target_path, original_content.as_deref()));
    if let Err(e) = outcome {
        let note = rollback_target_bib(&target_path, original_content.as_deref());
        return Err(anyhow::anyhow!("{e:#}\n{note}"));
    }

    if !is_embedded_bib && target_bib.is_none() && !opts.is_global && original_content.is_none() {
        println!("Created: {}", target_path.display());
    }

    if opts.no_compile || is_embedded_bib {
        println!(
            "Target bibliography updated: {}",
            crate::fs_utils::format_display_path(&target_path)
        );
    } else {
        println!(
            "Extraction and LaTeX compilation completed for {}.",
            tex_path.display()
        );
    }
    Ok(())
}

fn resolve_sources_db(
    is_embedded_bib: bool,
    sources: &[String],
    is_global: bool,
) -> anyhow::Result<BibDatabase> {
    if is_embedded_bib {
        if !sources.is_empty() {
            load_sources(sources)
        } else if is_global {
            let (_path, db) = load_main_bib()?;
            Ok(db)
        } else if let Ok((_path, db)) = load_main_bib() {
            Ok(db)
        } else {
            Ok(BibDatabase::new())
        }
    } else {
        load_sources(sources)
    }
}

async fn execute_embedded_bib_pipeline(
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
        let cited_keys = LatexParser::extract_keys(tex_path)?;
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

async fn execute_extraction_pipeline(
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
fn backup_run_original(target: &Path, original: Option<&[u8]>) -> anyhow::Result<()> {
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
fn rollback_target_bib(target_path: &Path, original_content: Option<&[u8]>) -> String {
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

async fn auto_enrich_missing_entries(db: &mut BibDatabase, config: &Config) -> bool {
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

async fn perform_extraction(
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
    let cited_keys = LatexParser::extract_keys(tex_path)?;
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

/// Returns `true` when `target_path` is one of the configured, protected
/// bibliographies: the (possibly local) `main_bib`, the global `main_bib`, or
/// `shortcuts_bib`.
pub fn is_target_main_bib(target_path: &Path) -> anyhow::Result<bool> {
    is_protected_bib(target_path, &Config::load())
}

fn is_protected_bib(target_path: &Path, config: &Config) -> anyhow::Result<bool> {
    let current_dir = std::env::current_dir()?;
    let target_abs = absolute_or_canonical(target_path, &current_dir);
    let protected = [
        &config.main_bib,
        &config.global_main_bib,
        &config.shortcuts_bib,
    ];
    Ok(protected
        .into_iter()
        .filter(|p| !p.is_empty())
        .map(|p| absolute_or_canonical(Path::new(p), &current_dir))
        .any(|p| p == target_abs))
}

fn absolute_or_canonical(path: &Path, current_dir: &Path) -> PathBuf {
    if let Ok(canonical) = path.canonicalize() {
        return canonical;
    }
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        current_dir.join(path)
    };
    // A missing file in an existing (possibly symlinked) directory still
    // resolves through its parent, so `linkdir/main.bib` compares equal to
    // the real `main.bib` it names.
    if let (Some(parent), Some(name)) = (absolute.parent(), absolute.file_name())
        && let Ok(canonical_parent) = parent.canonicalize()
    {
        return canonical_parent.join(name);
    }
    normalize_path_lexically(&absolute)
}

/// Resolves `.` and `..` components without touching the filesystem, so
/// spellings like `sub/../main.bib` compare equal to `main.bib` even when
/// the file (or `sub`) does not exist.
fn normalize_path_lexically(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                let last_is_normal =
                    matches!(out.components().next_back(), Some(Component::Normal(_)));
                if last_is_normal {
                    out.pop();
                } else if !path.is_absolute() {
                    out.push(component.as_os_str());
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

pub fn load_sources(sources: &[String]) -> anyhow::Result<BibDatabase> {
    if sources.is_empty() {
        let (_path, db) = load_main_bib()?;
        return Ok(db);
    }

    let mut combined = BibDatabase::new();
    let mut seen_keys = HashSet::new();

    for src in sources {
        let path = Path::new(src);
        if !path.exists() {
            anyhow::bail!("Source bibliography file not found: {}", src);
        }
        let db = crate::parser::load_bib_file(path)
            .map_err(|e| anyhow::anyhow!("Failed to parse source bib {src}: {e:#}"))?;

        merge_all_headers(&db, &mut combined);

        for entry in db.entries {
            if !seen_keys.contains(&entry.key) {
                seen_keys.insert(entry.key.clone());
                combined.entries.push(entry);
            }
        }
    }

    Ok(combined)
}

pub async fn run(file: &str, out: Option<String>, opts: LatexExtractOptions) -> anyhow::Result<()> {
    run_legacy(file, out, opts).await
}

pub fn is_latexmk_installed() -> bool {
    std::process::Command::new("latexmk")
        .arg("-v")
        .output()
        .is_ok_and(|o| o.status.success())
}

pub fn resolve_target_bib(
    tex_path: &Path,
    target_bib: Option<&str>,
    is_global: bool,
) -> anyhow::Result<PathBuf> {
    if let Some(f) = target_bib {
        Ok(PathBuf::from(f))
    } else if is_global {
        let main_bib = Config::get("main_bib").unwrap_or_default();
        if main_bib.is_empty() {
            anyhow::bail!("main_bib is not configured. Run 'dider config set main <path>'");
        }
        Ok(PathBuf::from(main_bib))
    } else {
        Ok(tex_path.with_extension("bib"))
    }
}

/// The configured bibliography `latex extract` reads by default: the global
/// `main_bib` (`global_main_bib`), else the effective `main_bib`; empty when
/// neither is set.
pub(crate) fn configured_source_bib() -> String {
    let global_main = Config::get("global_main_bib").unwrap_or_default();
    if global_main.is_empty() {
        Config::get("main_bib").unwrap_or_default()
    } else {
        global_main
    }
}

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

fn load_main_bib() -> anyhow::Result<(PathBuf, BibDatabase)> {
    let main_bib_path = configured_source_bib();
    if main_bib_path.is_empty() {
        if Config::exists() {
            eprintln!("{}", crate::ui::error("main_bib not configured."));
            eprintln!(
                "{}",
                crate::ui::hint("Run \"dider config set main <path>\".")
            );
        } else {
            eprintln!(
                "{}",
                crate::ui::hint("Configuration file does not exist. Run \"dider config init\".")
            );
        }
        anyhow::bail!("main_bib not configured");
    }

    let path = PathBuf::from(&main_bib_path);
    if !path.exists() {
        anyhow::bail!("Main bibliography file not found: {}", main_bib_path);
    }

    let db = crate::parser::load_bib_file(&path)
        .map_err(|e| anyhow::anyhow!("Failed to parse main bib file: {e:#}"))?;
    Ok((path, db))
}

fn load_or_init_target_bib(
    target_path: &Path,
    source_db: &BibDatabase,
) -> anyhow::Result<BibDatabase> {
    if target_path.exists() {
        crate::parser::load_bib_file(target_path)
            .map_err(|e| anyhow::anyhow!("Failed to parse target bib file: {e:#}"))
    } else {
        if let Some(parent) = target_path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)?;
        }
        // Macros are added later, restricted to those the extracted entries
        // actually reference (see `sync_macros_and_preambles`).
        let mut db = BibDatabase::new();
        db.preambles = source_db.preambles.clone();
        Ok(db)
    }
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
        if !seen.insert(key.clone()) {
            continue;
        }
        pending.push((key.clone(), true));
        if let Some(entry) = target_map
            .get(key.as_str())
            .or_else(|| source_map.get(key.as_str()))
        {
            pending.extend(entry.referenced_keys().into_iter().map(|key| (key, false)));
        }
    }
    // Reverse postorder keeps referring entries before their dependencies.
    required.reverse();
    required
}

fn sync_keys_to_db(keys: &[String], source_db: &BibDatabase, target_db: &mut BibDatabase) -> usize {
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
fn sync_macros_and_preambles(source_db: &BibDatabase, target_db: &mut BibDatabase) {
    let required = target_db.required_macros(&source_db.macros);
    push_undefined_macros(required, target_db);
    sync_preambles(source_db, target_db);
}

/// Merges every header (all macros and preambles) of a source bibliography
/// into a combined database; used when stacking several source files.
fn merge_all_headers(source_db: &BibDatabase, target_db: &mut BibDatabase) {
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

async fn run_latexmk_once(tex_path: &Path) -> std::io::Result<std::process::Output> {
    tokio::process::Command::new("latexmk")
        // Honor the host's latexmkrc so the engine, biber, and output directory
        // are chosen exactly as they would be for a direct invocation. Only
        // default the PDF route to pdflatex when no rc file selected one.
        .arg("-e")
        .arg("$pdf_mode ||= 1;")
        .arg("-recorder")
        .arg("-interaction=nonstopmode")
        .arg("-cd")
        .arg(tex_path)
        .output()
        .await
}

async fn execute_latexmk_flow(
    tex_path: &Path,
    target_path: &Path,
    source_db: &BibDatabase,
    target_db: &mut BibDatabase,
    no_enrich: bool,
) -> anyhow::Result<()> {
    let mut lmk_spinner = crate::Spinner::new(format!(
        "Compiling '{}' with latexmk to discover citations...",
        tex_path.display()
    ));

    let first_out = run_latexmk_once(tex_path)
        .await
        .map_err(|e| anyhow::anyhow!("Failed to execute latexmk: {e}"))?;

    let aux_keys = extract_aux_and_bcf_keys(tex_path);
    let mut keys_vec: Vec<String> = aux_keys.into_iter().collect();
    keys_vec.sort();
    let added_from_aux = sync_keys_to_db(&keys_vec, source_db, target_db);

    if added_from_aux > 0 {
        lmk_spinner.set_message(format!(
            "Discovered {} citation(s) from aux/bcf; running second latexmk pass...",
            added_from_aux
        ));
        let config = Config::load();
        if !no_enrich && config.auto_enrich {
            auto_enrich_missing_entries(target_db, &config).await;
        }
        write_target_db(target_path, target_db)?;
        let second_out = run_latexmk_once(tex_path)
            .await
            .map_err(|e| anyhow::anyhow!("Failed to execute latexmk second pass: {e}"))?;
        lmk_spinner.success("LaTeX compilation and key sync completed");
        check_latexmk_status(&second_out)?;
    } else {
        lmk_spinner.success("LaTeX compilation completed");
        check_latexmk_status(&first_out)?;
    }

    Ok(())
}

fn check_latexmk_status(output: &std::process::Output) -> anyhow::Result<()> {
    if !output.status.success() {
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        anyhow::bail!(
            "latexmk compilation failed with exit status {:?}:\n--- stdout ---\n{}\n--- stderr ---\n{}",
            output.status.code(),
            stdout,
            stderr
        );
    }
    Ok(())
}

pub(crate) const LEGACY_DEFAULT_OUTPUT: &str = "extracted.bib";

async fn run_legacy(
    file: &str,
    out: Option<String>,
    opts: LatexExtractOptions,
) -> anyhow::Result<()> {
    if file.is_empty() {
        anyhow::bail!("Usage: dider latex extract <file.tex> [-o <out.bib>]");
    }

    let tex_path = Path::new(file);
    if !tex_path.exists() {
        anyhow::bail!("LaTeX document not found: {}", tex_path.display());
    }

    let out_path = PathBuf::from(out.as_deref().unwrap_or(LEGACY_DEFAULT_OUTPUT));
    if is_target_main_bib(&out_path)? {
        anyhow::bail!(
            "Refusing to overwrite the configured main bibliography: {}",
            out_path.display()
        );
    }

    if crate::latex_bib_extractor::has_thebibliography(tex_path)? {
        // An embedded bibliography is converted locally: no resolver or
        // enrichment traffic unless requested through `bibfile extract`.
        let embedded_opts = ExtractOptions {
            no_compile: true,
            no_enrich: true,
            offline: true,
            no_ai: true,
            ..ExtractOptions::default()
        };
        let out_str = out_path.to_str().ok_or_else(|| {
            anyhow::anyhow!("Output path is not valid UTF-8: {}", out_path.display())
        })?;
        run_extract(file, &[], Some(out_str), embedded_opts).await?;
        println!("Verify the converted entries against registries with: dider audit {out_str}");
        return Ok(());
    }

    let (_main_path, main_bib) = load_main_bib()?;
    let keys = effective_cited_keys(LatexParser::extract_citations(tex_path)?, &main_bib);

    let (mut extracted_bib, missing) = collect_cited_entries(&keys, &main_bib);
    for key in &missing {
        eprintln!(
            "{}",
            crate::ui::warning(&format!("Key {} not found in main bibliography.", key))
        );
    }
    let count = extracted_bib.entries.len();

    let config = Config::load();
    if !opts.no_enrich && !opts.offline && config.auto_enrich {
        auto_enrich_missing_entries(&mut extracted_bib, &config).await;
    }
    extracted_bib.macros = extracted_bib.required_macros(&main_bib.macros);

    let formatted = formatter::format_bibliography(&extracted_bib);
    crate::fs_utils::backup_before_rewrite(&out_path, formatted.as_bytes())?;
    crate::fs_utils::replace_atomically(&out_path, formatted.as_bytes())?;
    println!(
        "Extracted {} entries to {}.",
        count,
        crate::fs_utils::format_display_path(&out_path)
    );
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

#[cfg(test)]
#[path = "extract_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "extract_guard_tests.rs"]
mod guard_tests;
