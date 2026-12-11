use crate::commands::extract;
use crate::config::Config;
use crate::latex_parser::LatexParser;
use crate::models::BibDatabase;

use regex::Regex;
use std::collections::HashSet;
use std::collections::hash_map::Entry;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

/// The `\bibliography`/`\addbibresource` commands, as in the LaTeX parser:
/// an optional `[...]` argument, then the brace group naming the files.
static BIBLIOGRAPHY_CMD_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\\(?:bibliography|addbibresource)\s*(?:\[[^\]]*\])?\s*\{([^}]+)\}").unwrap()
});

/// Outcome of `dider latex check`: which cited keys the bibliography lacks.
/// The text report and the `--json` document are both rendered from it.
#[derive(Debug, PartialEq, Eq, serde::Serialize)]
pub(crate) struct CitationCheck {
    pub tex_file: String,
    pub bib_file: String,
    /// Number of distinct cited keys (including those that are missing).
    pub total_citations: usize,
    /// Cited keys absent from the bibliography, sorted.
    pub missing: Vec<String>,
    /// True exactly when `missing` is empty (exit status 0).
    pub ok: bool,
}

pub fn run(file: &str, bib_arg: Option<String>, json: bool) -> anyhow::Result<()> {
    if file.is_empty() {
        anyhow::bail!("Usage: dider latex check <file.tex> [--bib local.bib]");
    }

    let tex_path = Path::new(file);
    if !tex_path.exists() {
        anyhow::bail!("LaTeX document not found: {}", tex_path.display());
    }
    if !tex_path.is_file() {
        anyhow::bail!(
            "LaTeX document is not a regular file: {}",
            tex_path.display()
        );
    }

    let (bib_paths, _) = resolve_bib_files(tex_path, bib_arg)?;
    let check = check_citations(tex_path, &bib_paths)?;

    if json {
        crate::ui::print_json(&check)?;
    } else {
        print_check_report(&check);
    }
    if !check.ok {
        anyhow::bail!(
            "{} citation(s) missing from {}",
            check.missing.len(),
            check.bib_file
        );
    }
    Ok(())
}

pub(crate) fn check_citations(
    tex_path: &Path,
    bib_paths: &[PathBuf],
) -> anyhow::Result<CitationCheck> {
    let bib = load_source_bibs(bib_paths)?;
    // `\nocite{*}`/`\cite{*}` cite every entry, as in BibTeX and as
    // preflight counts them; the explicit keys alone would report 0.
    let keys = extract::effective_cited_keys(LatexParser::extract_citations(tex_path)?, &bib);
    if keys.is_empty() {
        eprintln!(
            "{}",
            crate::ui::warning(&format!("No citations found in {}", tex_path.display()))
        );
    }

    let total_citations = keys.len();
    let missing = missing_keys(&keys, &bib);

    Ok(CitationCheck {
        tex_file: tex_path.display().to_string(),
        bib_file: bib_paths
            .iter()
            .map(|p| p.display().to_string())
            .collect::<Vec<_>>()
            .join(", "),
        total_citations,
        ok: missing.is_empty(),
        missing,
    })
}

fn print_check_report(check: &CitationCheck) {
    if check.ok {
        println!(
            "All {} citations are present in the bibliography.",
            check.total_citations
        );
        return;
    }
    println!("Found {} missing citations:", check.missing.len());
    for m in &check.missing {
        println!("  - {}", m);
    }
}

/// The bibliography files the `latex` checks (`check` and `preflight`) check
/// against, in priority order: an explicit `-b` file, else the `.bib` files
/// the document declares in `\bibliography` / `\addbibresource`, else the
/// configured `main_bib` that `latex extract` reads. The bool marks a
/// paper's own bibliography (explicit or declared), whose unused entries
/// preflight reports; `latex check` ignores it.
///
/// A declared bibliography that cannot be resolved inside the document
/// tree is an error naming it (and where it was declared), never a silent
/// drop or the `main_bib` fallback: checking against a different file
/// than the paper names could pass a paper whose bibliography is absent.
pub(crate) fn resolve_bib_files(
    tex_path: &Path,
    bib: Option<String>,
) -> anyhow::Result<(Vec<PathBuf>, bool)> {
    if let Some(bib) = bib {
        let path = PathBuf::from(bib);
        ensure_bib_file(&path)?;
        return Ok((vec![path], true));
    }
    let (declared, unresolved) = declared_bibliographies(tex_path)?;
    if !unresolved.is_empty() {
        anyhow::bail!(
            "Bibliography file(s) named by the paper could not be found in the \
             document tree: {}. Pass --bib to check against a bibliography elsewhere.",
            unresolved.join(", ")
        );
    }
    if !declared.is_empty() {
        return Ok((declared, true));
    }
    let bib_path = resolve_bib_path(None)?;
    Ok((vec![PathBuf::from(bib_path)], false))
}

/// Whether `path` is a readable-as-a-file bibliography: it exists and is a
/// regular file (a directory or FIFO named as a bibliography is reported,
/// not parsed).
fn ensure_bib_file(path: &Path) -> anyhow::Result<()> {
    if !path.exists() {
        anyhow::bail!("Bibliography file not found: {}", path.display());
    }
    if !path.is_file() {
        anyhow::bail!(
            "Bibliography file is not a regular file: {}",
            path.display()
        );
    }
    Ok(())
}

/// The `.bib` files the document (and the files it `\input`s) declares,
/// resolved as the parser resolves them — against the root document's
/// directory first, then the declaring file's — plus each declared name
/// that resolves nowhere, formatted with its declaring file. Unlike
/// [`LatexParser::extract_bib_files`], unresolved names are kept so the
/// caller can report them instead of silently dropping them.
fn declared_bibliographies(tex_path: &Path) -> anyhow::Result<(Vec<PathBuf>, Vec<String>)> {
    let docs = LatexParser::extract_document_files(tex_path)?;
    let canonical_tex = tex_path.canonicalize()?;
    let root_dir = canonical_tex
        .parent()
        .unwrap_or(Path::new("."))
        .to_path_buf();
    let mut resolved: Vec<PathBuf> = Vec::new();
    let mut seen: HashSet<PathBuf> = HashSet::new();
    let mut unresolved: Vec<String> = Vec::new();
    let mut unresolved_seen: HashSet<String> = HashSet::new();
    for doc in &docs {
        let including_dir = doc.parent().unwrap_or(&root_dir);
        for name in declared_bib_names_in(doc)? {
            match crate::latex_parser::resolve_tex_resource(&root_dir, including_dir, &name, "bib")
            {
                Some(path) if seen.insert(path.clone()) => resolved.push(path),
                Some(_) => {}
                None => {
                    let entry = format!("'{name}' declared in {}", doc.display());
                    if unresolved_seen.insert(entry.clone()) {
                        unresolved.push(entry);
                    }
                }
            }
        }
    }
    Ok((resolved, unresolved))
}

/// The bibliography names declared in one `.tex` file, in order, comments
/// and literal (verbatim) regions stripped as the parser strips them.
fn declared_bib_names_in(doc: &Path) -> anyhow::Result<Vec<String>> {
    let raw = read_tex_lossy(doc)?;
    let content = crate::latex_parser::strip_latex_comments(&raw);
    let mut names = Vec::new();
    for cap in BIBLIOGRAPHY_CMD_RE.captures_iter(&content) {
        if cap
            .get(0)
            .is_some_and(|m| preceded_by_odd_backslashes(content.as_bytes(), m.start()))
        {
            continue;
        }
        let Some(arg) = cap.get(1) else { continue };
        for name in arg.as_str().split(',') {
            let name = name.trim();
            if !name.is_empty() {
                names.push(name.to_string());
            }
        }
    }
    Ok(names)
}

/// Reads a `.tex` source decoding invalid UTF-8 lossily, as the parser
/// does; a read failure (unreadable file) is reported, not swallowed.
fn read_tex_lossy(path: &Path) -> anyhow::Result<String> {
    let bytes = std::fs::read(path)
        .map_err(|e| anyhow::anyhow!("Failed to read LaTeX file {}: {e}", path.display()))?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

fn preceded_by_odd_backslashes(bytes: &[u8], idx: usize) -> bool {
    let mut count = 0usize;
    let mut j = idx;
    while j > 0 && bytes[j - 1] == b'\\' {
        count += 1;
        j -= 1;
    }
    count % 2 == 1
}

/// Loads the source bibliography: a single file exactly as
/// `crate::parser::load_bib_file` loads it, several files stacked in order
/// with the first key winning and headers merged (as
/// `extract::load_sources` stacks them) — never through the
/// duplicate-merging `Merger`, which would drop or fold entries. A key
/// repeated across files is reported on stderr (within one file the
/// parser already warns); stacking keeps the first entry, as BibTeX
/// keeps the first definition it reads.
pub(crate) fn load_source_bibs(paths: &[PathBuf]) -> anyhow::Result<BibDatabase> {
    anyhow::ensure!(!paths.is_empty(), "no bibliography file to check against");
    for path in paths {
        ensure_bib_file(path)?;
    }
    if paths.len() == 1 {
        return crate::parser::load_bib_file(&paths[0])
            .map_err(|e| anyhow::anyhow!("Failed to parse bib file: {:#}", e));
    }
    stack_source_bibs(paths)
}

/// Stacks several bibliography files in order (see [`load_source_bibs`]),
/// warning about each key defined by more than one of them.
fn stack_source_bibs(paths: &[PathBuf]) -> anyhow::Result<BibDatabase> {
    let mut combined = BibDatabase::new();
    let mut first_file: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    let mut warned: HashSet<String> = HashSet::new();
    for (index, path) in paths.iter().enumerate() {
        let db = crate::parser::load_bib_file(path)
            .map_err(|e| anyhow::anyhow!("Failed to parse bib file {}: {:#}", path.display(), e))?;
        extract::merge_all_headers(&db, &mut combined);
        for entry in db.entries {
            match first_file.entry(entry.key.clone()) {
                Entry::Vacant(slot) => {
                    slot.insert(index);
                    combined.entries.push(entry);
                }
                Entry::Occupied(slot) => {
                    let first = *slot.get();
                    if first != index && warned.insert(entry.key.clone()) {
                        eprintln!(
                            "Warning: duplicate citation key '{}' detected in bibliographies {} and {}",
                            entry.key,
                            paths[first].display(),
                            path.display()
                        );
                    }
                }
            }
        }
    }
    Ok(combined)
}

/// The configured bibliography the `latex` checks fall back to: the explicit
/// `--bib` file, else the configured `main_bib` that `latex extract` reads
/// (the global `main_bib`, else the effective one; unavailable under
/// `--nocfg`).
pub(crate) fn resolve_bib_path(bib_arg: Option<String>) -> anyhow::Result<String> {
    resolve_bib_path_with(bib_arg, extract::configured_source_bib)
}

/// [`resolve_bib_path`] with the configured default bibliography taken from
/// `configured` (empty when unset).
pub(crate) fn resolve_bib_path_with(
    bib_arg: Option<String>,
    configured: impl FnOnce() -> String,
) -> anyhow::Result<String> {
    if let Some(b) = bib_arg {
        return Ok(b);
    }
    if crate::config::is_nocfg() {
        anyhow::bail!("--nocfg ignores main_bib; pass the bibliography with --bib.");
    }
    // The configured value first: a project-local main_bib is valid even
    // when no global configuration file exists.
    let p = configured();
    if p.is_empty() {
        if !Config::exists() && Config::find_local_config_file().is_none() {
            anyhow::bail!("Configuration file does not exist. Run \"dider config init\".");
        }
        eprintln!(
            "{}",
            crate::ui::hint("Run \"dider config set main <path>\" or pass --bib.")
        );
        anyhow::bail!("main_bib not configured.");
    }
    Ok(p)
}

/// The cited `keys` that `bib` does not define, in the order given.
pub(crate) fn missing_keys(keys: &[String], bib: &BibDatabase) -> Vec<String> {
    let existing = bib.key_set();
    keys.iter()
        .filter(|k| !existing.contains(k.as_str()))
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_check_citations_missing_file_fails() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let result = run(
            "nonexistent_manuscript.tex",
            Some("dummy.bib".to_string()),
            false,
        );
        assert!(result.is_err());
        assert!(
            result
                .unwrap_err()
                .to_string()
                .contains("LaTeX document not found")
        );
    }

    #[test]
    fn test_missing_keys_keeps_order_of_cited_keys() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let bib = crate::parser::parse_bib("@misc{b, title={B}}\n").unwrap();
        let keys = vec!["c".to_string(), "b".to_string(), "a".to_string()];
        assert_eq!(missing_keys(&keys, &bib), vec!["c", "a"]);
    }

    #[tokio::test]
    async fn test_resolve_bib_path_under_nocfg_requires_bib() {
        let _lock = crate::config::TEST_ENV_MUTEX.lock().await;
        let _nocfg = crate::config::TestNocfgGuard::set(true);
        let err = resolve_bib_path(None).unwrap_err().to_string();
        assert!(err.contains("--bib"), "{err}");
        assert_eq!(resolve_bib_path(Some("x.bib".into())).unwrap(), "x.bib");
    }

    #[tokio::test]
    async fn test_resolve_bib_path_configured_without_global_file() {
        let _lock = crate::config::TEST_ENV_MUTEX.lock().await;
        let _nocfg = crate::config::TestNocfgGuard::set(false);
        let global = tempfile::tempdir().unwrap();
        let _env = crate::config::TestEnvGuard::set("DIDER_CONFIG_DIR", global.path());
        assert!(!Config::exists());
        // A configured (e.g. project-local) main is used even though no
        // global configuration file exists.
        let resolved = resolve_bib_path_with(None, || "/proj/local.bib".to_string()).unwrap();
        assert_eq!(resolved, "/proj/local.bib");
        // Nothing configured anywhere: the init guidance, not used under
        // the wrong heading.
        let err = resolve_bib_path_with(None, String::new)
            .unwrap_err()
            .to_string();
        assert!(err.contains("config init"), "{err}");
    }

    #[test]
    fn test_check_citations_report_serializes_missing_keys() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let dir = tempfile::tempdir().unwrap();
        let tex = dir.path().join("doc.tex");
        let bib = dir.path().join("refs.bib");
        std::fs::write(&tex, "\\cite{known,absent}\n").unwrap();
        std::fs::write(&bib, "@misc{known, title={K}}\n").unwrap();

        let check = check_citations(&tex, std::slice::from_ref(&bib)).unwrap();
        assert_eq!(check.total_citations, 2);
        assert_eq!(check.missing, vec!["absent".to_string()]);
        assert!(!check.ok);

        let value = serde_json::to_value(&check).unwrap();
        assert_eq!(value["total_citations"], 2);
        assert_eq!(value["missing"], serde_json::json!(["absent"]));
        assert_eq!(value["ok"], false);
        assert_eq!(value["bib_file"], bib.to_str().unwrap());
    }

    fn write_two_bib_paper() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let tex = dir.path().join("paper.tex");
        std::fs::write(
            &tex,
            "\\cite{alpha,beta}\n\\bibliography{refs}\n\\addbibresource{other.bib}\n",
        )
        .unwrap();
        std::fs::write(dir.path().join("refs.bib"), "@misc{alpha, title={A}}\n").unwrap();
        std::fs::write(dir.path().join("other.bib"), "@misc{beta, title={B}}\n").unwrap();
        (dir, tex)
    }

    #[tokio::test]
    async fn test_declared_bibliography_used_without_bib_under_nocfg() {
        let _lock = crate::config::TEST_ENV_MUTEX.lock().await;
        let _nocfg = crate::config::TestNocfgGuard::set(true);
        let dir = tempfile::tempdir().unwrap();
        let tex = dir.path().join("paper.tex");
        let bib = dir.path().join("refs.bib");
        std::fs::write(&tex, "\\cite{known}\n\\bibliography{refs}\n").unwrap();
        std::fs::write(&bib, "@misc{known, title={K}}\n").unwrap();

        let (paths, explicit) = resolve_bib_files(&tex, None).unwrap();
        assert!(explicit);
        assert_eq!(paths, vec![bib.canonicalize().unwrap()]);
        let check = check_citations(&tex, &paths).unwrap();
        assert!(check.ok, "{check:?}");
        assert_eq!(check.bib_file, paths[0].display().to_string());

        run(tex.to_str().unwrap(), None, false).unwrap();
    }

    #[test]
    fn test_two_declared_bibliographies_are_loaded_together() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let (_dir, tex) = write_two_bib_paper();

        let (paths, explicit) = resolve_bib_files(&tex, None).unwrap();
        assert!(explicit);
        assert_eq!(paths.len(), 2);
        let check = check_citations(&tex, &paths).unwrap();
        assert!(check.ok, "{check:?}");
        assert_eq!(check.total_citations, 2);
        assert!(check.missing.is_empty());
    }

    #[tokio::test]
    async fn test_explicit_bib_wins_over_declared_bibliography() {
        let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
        let dir = tempfile::tempdir().unwrap();
        let tex = dir.path().join("paper.tex");
        let refs = dir.path().join("refs.bib");
        let explicit_bib = dir.path().join("explicit.bib");
        std::fs::write(&tex, "\\cite{known}\n\\bibliography{refs}\n").unwrap();
        std::fs::write(&refs, "@misc{declared_only, title={D}}\n").unwrap();
        std::fs::write(&explicit_bib, "@misc{known, title={K}}\n").unwrap();

        let (paths, explicit) =
            resolve_bib_files(&tex, Some(explicit_bib.to_string_lossy().to_string())).unwrap();
        assert!(explicit);
        assert_eq!(paths, vec![explicit_bib.clone()]);
        let check = check_citations(&tex, &paths).unwrap();
        assert!(check.ok, "{check:?}");
        assert_eq!(check.bib_file, explicit_bib.display().to_string());

        run(
            tex.to_str().unwrap(),
            Some(explicit_bib.to_string_lossy().to_string()),
            false,
        )
        .unwrap();
    }

    #[tokio::test]
    async fn test_no_declared_bibliography_under_nocfg_keeps_existing_error() {
        let _lock = crate::config::TEST_ENV_MUTEX.lock().await;
        let _nocfg = crate::config::TestNocfgGuard::set(true);
        let dir = tempfile::tempdir().unwrap();
        let tex = dir.path().join("paper.tex");
        std::fs::write(&tex, "\\cite{known}\n").unwrap();

        let err = resolve_bib_files(&tex, None).unwrap_err().to_string();
        assert!(
            err.contains("--nocfg ignores main_bib; pass the bibliography with --bib."),
            "{err}"
        );
        let err = run(tex.to_str().unwrap(), None, false)
            .unwrap_err()
            .to_string();
        assert!(
            err.contains("--nocfg ignores main_bib; pass the bibliography with --bib."),
            "{err}"
        );
    }

    #[test]
    fn test_json_bib_file_joins_two_declared_files() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let (_dir, tex) = write_two_bib_paper();
        let (paths, _explicit) = resolve_bib_files(&tex, None).unwrap();
        let check = check_citations(&tex, &paths).unwrap();

        let expected = format!("{}, {}", paths[0].display(), paths[1].display());
        assert_eq!(check.bib_file, expected);
        let value = serde_json::to_value(&check).unwrap();
        assert_eq!(value["bib_file"], expected);
    }

    #[tokio::test]
    async fn test_missing_declared_bibliography_among_existing_is_reported() {
        let _lock = crate::config::TEST_ENV_MUTEX.lock().await;
        let _nocfg = crate::config::TestNocfgGuard::set(true);
        let dir = tempfile::tempdir().unwrap();
        let tex = dir.path().join("paper.tex");
        std::fs::write(&tex, "\\cite{alpha}\n\\bibliography{refs,ghost}\n").unwrap();
        std::fs::write(dir.path().join("refs.bib"), "@misc{alpha, title={A}}\n").unwrap();

        // The missing file is named with its declaring file, not dropped
        // (and not masked by the configured main_bib fallback).
        let err = resolve_bib_files(&tex, None).unwrap_err().to_string();
        assert!(err.contains("'ghost'"), "{err}");
        assert!(err.contains(&tex.display().to_string()), "{err}");
        assert!(!err.contains("--nocfg ignores main_bib"), "{err}");
        let err = run(tex.to_str().unwrap(), None, false)
            .unwrap_err()
            .to_string();
        assert!(err.contains("'ghost'"), "{err}");
    }

    #[tokio::test]
    async fn test_all_declared_bibliographies_missing_is_reported_not_fallen_back() {
        let _lock = crate::config::TEST_ENV_MUTEX.lock().await;
        let _nocfg = crate::config::TestNocfgGuard::set(true);
        let dir = tempfile::tempdir().unwrap();
        let tex = dir.path().join("paper.tex");
        std::fs::write(&tex, "\\cite{alpha}\n\\bibliography{ghost}\n").unwrap();

        let err = resolve_bib_files(&tex, None).unwrap_err().to_string();
        assert!(err.contains("'ghost'"), "{err}");
        assert!(!err.contains("--nocfg ignores main_bib"), "{err}");
    }

    #[test]
    fn test_declared_bibliography_in_included_file_resolves_next_to_it() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let dir = tempfile::tempdir().unwrap();
        let tex = dir.path().join("paper.tex");
        std::fs::create_dir_all(dir.path().join("chapters")).unwrap();
        std::fs::write(&tex, "\\input{chapters/intro}\n\\bibliography{refs}\n").unwrap();
        std::fs::write(
            dir.path().join("chapters/intro.tex"),
            "\\cite{localkey,rootkey}\n\\bibliography{local}\n",
        )
        .unwrap();
        std::fs::write(
            dir.path().join("chapters/local.bib"),
            "@misc{localkey, title={L}}\n",
        )
        .unwrap();
        std::fs::write(dir.path().join("refs.bib"), "@misc{rootkey, title={R}}\n").unwrap();

        let (paths, explicit) = resolve_bib_files(&tex, None).unwrap();
        assert!(explicit);
        assert!(paths.contains(&dir.path().join("refs.bib").canonicalize().unwrap()));
        assert!(
            paths.contains(
                &dir.path()
                    .join("chapters/local.bib")
                    .canonicalize()
                    .unwrap()
            )
        );
        assert!(check_citations(&tex, &paths).unwrap().ok);
    }

    #[tokio::test]
    async fn test_bibliography_only_in_a_subdirectory_is_not_found_by_bare_name() {
        let _lock = crate::config::TEST_ENV_MUTEX.lock().await;
        let _nocfg = crate::config::TestNocfgGuard::set(true);
        let dir = tempfile::tempdir().unwrap();
        let tex = dir.path().join("paper.tex");
        std::fs::create_dir_all(dir.path().join("chapters")).unwrap();
        std::fs::write(&tex, "\\cite{onlysub}\n\\bibliography{onlysub}\n").unwrap();
        std::fs::write(
            dir.path().join("chapters/onlysub.bib"),
            "@misc{onlysub, title={S}}\n",
        )
        .unwrap();

        // No recursive search: the bare name resolves next to the paper
        // (or the declaring file) only, and the miss is reported as such.
        let err = resolve_bib_files(&tex, None).unwrap_err().to_string();
        assert!(err.contains("'onlysub'"), "{err}");
        assert!(!err.contains("--nocfg ignores main_bib"), "{err}");
    }

    #[tokio::test]
    async fn test_declared_bibliography_outside_document_tree_is_reported() {
        let _lock = crate::config::TEST_ENV_MUTEX.lock().await;
        let _nocfg = crate::config::TestNocfgGuard::set(true);
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("paper")).unwrap();
        let tex = dir.path().join("paper/paper.tex");
        std::fs::write(&tex, "\\cite{alpha}\n\\bibliography{../shared}\n").unwrap();
        std::fs::write(dir.path().join("shared.bib"), "@misc{alpha, title={A}}\n").unwrap();

        let err = resolve_bib_files(&tex, None).unwrap_err().to_string();
        assert!(err.contains("'../shared'"), "{err}");
        assert!(!err.contains("--nocfg ignores main_bib"), "{err}");
    }

    #[test]
    fn test_explicit_bib_must_exist_and_be_a_regular_file() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let dir = tempfile::tempdir().unwrap();
        let tex = dir.path().join("paper.tex");
        std::fs::write(&tex, "\\cite{alpha}\n").unwrap();
        let missing = dir.path().join("nope.bib");
        let err = resolve_bib_files(&tex, Some(missing.to_string_lossy().to_string()))
            .unwrap_err()
            .to_string();
        assert!(err.contains("Bibliography file not found:"), "{err}");
        assert!(err.contains(&missing.display().to_string()), "{err}");

        let err = resolve_bib_files(&tex, Some(dir.path().to_string_lossy().to_string()))
            .unwrap_err()
            .to_string();
        assert!(err.contains("not a regular file"), "{err}");
    }

    #[test]
    fn test_load_source_bibs_names_a_missing_file() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("gone.bib");
        let err = load_source_bibs(std::slice::from_ref(&missing))
            .unwrap_err()
            .to_string();
        assert!(err.contains("Bibliography file not found:"), "{err}");
        assert!(err.contains(&missing.display().to_string()), "{err}");
    }

    #[test]
    fn test_tex_path_that_is_a_directory_is_reported() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let dir = tempfile::tempdir().unwrap();
        let err = run(dir.path().to_str().unwrap(), None, false)
            .unwrap_err()
            .to_string();
        assert!(err.contains("not a regular file"), "{err}");
    }

    #[tokio::test]
    async fn test_declared_bibliography_that_is_a_directory_is_reported() {
        let _lock = crate::config::TEST_ENV_MUTEX.lock().await;
        let _nocfg = crate::config::TestNocfgGuard::set(true);
        let dir = tempfile::tempdir().unwrap();
        let tex = dir.path().join("paper.tex");
        std::fs::write(&tex, "\\cite{alpha}\n\\bibliography{refs}\n").unwrap();
        std::fs::create_dir_all(dir.path().join("refs.bib")).unwrap();

        let err = resolve_bib_files(&tex, None).unwrap_err().to_string();
        assert!(err.contains("'refs'"), "{err}");
        assert!(!err.contains("--nocfg ignores main_bib"), "{err}");
    }

    #[cfg(unix)]
    #[test]
    fn test_unreadable_declared_bibliography_is_reported() {
        use std::os::unix::fs::PermissionsExt;
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let dir = tempfile::tempdir().unwrap();
        let bib = dir.path().join("a.bib");
        std::fs::write(&bib, "@misc{alpha, title={A}}\n").unwrap();
        std::fs::set_permissions(&bib, std::fs::Permissions::from_mode(0o000)).unwrap();
        let result = load_source_bibs(std::slice::from_ref(&bib));
        std::fs::set_permissions(&bib, std::fs::Permissions::from_mode(0o644)).unwrap();
        let err = result.unwrap_err().to_string();
        assert!(err.contains(&bib.display().to_string()), "{err}");
        assert!(err.contains("Permission denied"), "{err}");
    }

    #[test]
    fn test_nocite_star_counts_every_bibliography_entry() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let dir = tempfile::tempdir().unwrap();
        let tex = dir.path().join("paper.tex");
        let bib = dir.path().join("a.bib");
        std::fs::write(&tex, "\\cite{one}\n\\nocite{*}\n\\bibliography{a}\n").unwrap();
        std::fs::write(&bib, "@misc{one, title={1}}\n@misc{two, title={2}}\n").unwrap();

        let check = check_citations(&tex, std::slice::from_ref(&bib)).unwrap();
        assert_eq!(check.total_citations, 2);
        assert!(check.missing.is_empty());
        assert!(check.ok);
        // Text and JSON renderings are built from the same outcome.
        let value = serde_json::to_value(&check).unwrap();
        assert_eq!(value["total_citations"], 2);
        assert_eq!(value["missing"], serde_json::json!([]));
        assert_eq!(value["ok"], true);
    }

    #[test]
    fn test_duplicate_keys_across_bibliographies_keep_the_first_entry() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a.bib");
        let b = dir.path().join("b.bib");
        std::fs::write(&a, "@misc{alpha, title={From A}}\n").unwrap();
        std::fs::write(&b, "@misc{alpha, title={From B}}\n@misc{beta, title={B}}\n").unwrap();

        let db = load_source_bibs(&[a, b]).unwrap();
        assert_eq!(db.entries.len(), 2);
        assert_eq!(db.get("alpha").unwrap().fields["title"], "From A");
        assert!(db.get("beta").is_some());
    }

    #[test]
    fn test_crlf_tex_and_bib_check_passes() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let dir = tempfile::tempdir().unwrap();
        let tex = dir.path().join("paper.tex");
        let bib = dir.path().join("refs.bib");
        std::fs::write(&tex, b"\\cite{alpha}\r\n\\bibliography{refs}\r\n").unwrap();
        std::fs::write(&bib, b"@misc{alpha, title={A}}\r\n").unwrap();

        let (paths, _) = resolve_bib_files(&tex, None).unwrap();
        assert!(check_citations(&tex, &paths).unwrap().ok);
    }

    #[test]
    fn test_unicode_bibliography_name_and_keys_check_passes() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let dir = tempfile::tempdir().unwrap();
        let tex = dir.path().join("paper.tex");
        let bib = dir.path().join("réfs.bib");
        std::fs::write(&tex, "\\cite{café2020}\n\\bibliography{réfs}\n").unwrap();
        std::fs::write(&bib, "@misc{café2020, title={T}}\n").unwrap();

        let (paths, _) = resolve_bib_files(&tex, None).unwrap();
        let check = check_citations(&tex, &paths).unwrap();
        assert!(check.ok, "{check:?}");
        assert!(check.bib_file.contains("réfs.bib"), "{}", check.bib_file);
    }

    #[test]
    #[ignore = "design question: BibTeX/Biber key lookup ignores case, but every dider lookup (BibDatabase::get and friends) is exact-case; making latex check/preflight case-insensitive is a cross-command decision (cf. the ignored verify test)"]
    fn test_design_question_cited_key_differing_only_in_case_counts_as_found() {
        let dir = tempfile::tempdir().unwrap();
        let tex = dir.path().join("paper.tex");
        let bib = dir.path().join("refs.bib");
        std::fs::write(&tex, "\\cite{ALPHA}\n\\bibliography{refs}\n").unwrap();
        std::fs::write(&bib, "@misc{alpha, title={A}}\n").unwrap();

        let check = check_citations(&tex, std::slice::from_ref(&bib)).unwrap();
        assert!(check.ok, "{check:?}");
    }
}
