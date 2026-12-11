use crate::commands::extract;
use crate::config::Config;
use crate::latex_parser::LatexParser;
use crate::models::BibDatabase;

use std::path::{Path, PathBuf};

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
    let keys = LatexParser::extract_keys(tex_path)?;
    if keys.is_empty() {
        eprintln!(
            "{}",
            crate::ui::warning(&format!("No citations found in {}", tex_path.display()))
        );
    }

    let bib = load_source_bibs(bib_paths)?;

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
/// against, in priority order: an explicit `-b` file, else the existing
/// `.bib` files the document declares in `\bibliography` / `\addbibresource`,
/// else the configured `main_bib` that `latex extract` reads. The bool marks
/// a paper's own bibliography (explicit or declared), whose unused entries
/// preflight reports; `latex check` ignores it.
pub(crate) fn resolve_bib_files(
    tex_path: &Path,
    bib: Option<String>,
) -> anyhow::Result<(Vec<PathBuf>, bool)> {
    if let Some(bib) = bib {
        return Ok((vec![PathBuf::from(bib)], true));
    }
    let declared: Vec<PathBuf> = LatexParser::extract_bib_files(tex_path)?
        .into_iter()
        .filter(|p| p.is_file())
        .collect();
    if !declared.is_empty() {
        return Ok((declared, true));
    }
    let bib_path = resolve_bib_path(None)?;
    Ok((vec![PathBuf::from(bib_path)], false))
}

/// Loads the source bibliography: a single file exactly as
/// `crate::parser::load_bib_file` loads it, several files stacked by
/// `extract::load_sources` (each loaded with `load_bib_file`, entries in
/// order with the first key winning, headers merged) — never through the
/// duplicate-merging `Merger`, which would drop or fold entries.
pub(crate) fn load_source_bibs(paths: &[PathBuf]) -> anyhow::Result<BibDatabase> {
    anyhow::ensure!(!paths.is_empty(), "no bibliography file to check against");
    if paths.len() == 1 {
        return crate::parser::load_bib_file(&paths[0])
            .map_err(|e| anyhow::anyhow!("Failed to parse bib file: {:#}", e));
    }
    let sources: Vec<String> = paths
        .iter()
        .map(|p| p.to_string_lossy().into_owned())
        .collect();
    extract::load_sources(&sources)
        .map_err(|e| anyhow::anyhow!("Failed to parse bib file: {:#}", e))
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
}
