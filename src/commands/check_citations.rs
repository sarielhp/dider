use crate::config::Config;
use crate::latex_parser::LatexParser;
use crate::models::BibDatabase;

use std::path::Path;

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

pub async fn run(file: &str, bib_arg: Option<String>, json: bool) -> anyhow::Result<()> {
    if file.is_empty() {
        anyhow::bail!("Usage: dider latex check <file.tex> [--bib local.bib]");
    }

    let tex_path = Path::new(file);
    if !tex_path.exists() {
        anyhow::bail!("LaTeX document not found: {}", tex_path.display());
    }

    let bib_path = resolve_bib_path(bib_arg)?;
    let check = check_citations(tex_path, &bib_path)?;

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

pub(crate) fn check_citations(tex_path: &Path, bib_path: &str) -> anyhow::Result<CitationCheck> {
    let keys = LatexParser::extract_keys(tex_path)?;
    if keys.is_empty() {
        eprintln!(
            "{}",
            crate::ui::warning(&format!("No citations found in {}", tex_path.display()))
        );
    }

    let bib = crate::parser::load_bib_file(bib_path)
        .map_err(|e| anyhow::anyhow!("Failed to parse bib file: {:#}", e))?;

    let total_citations = keys.len();
    let missing = missing_keys(&keys, &bib);

    Ok(CitationCheck {
        tex_file: tex_path.display().to_string(),
        bib_file: bib_path.to_string(),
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

/// The bibliography the `latex` commands check against: the explicit `--bib`
/// file, else the configured `main_bib` (unavailable under `--nocfg`).
pub(crate) fn resolve_bib_path(bib_arg: Option<String>) -> anyhow::Result<String> {
    resolve_bib_path_with(bib_arg, || Config::get("main_bib").unwrap_or_default())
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
    if !Config::exists() {
        anyhow::bail!("Configuration file does not exist. Run \"dider config init\".");
    }
    let p = configured();
    if p.is_empty() {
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

    #[tokio::test]
    async fn test_check_citations_missing_file_fails() {
        let result = run(
            "nonexistent_manuscript.tex",
            Some("dummy.bib".to_string()),
            false,
        )
        .await;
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

    #[test]
    fn test_check_citations_report_serializes_missing_keys() {
        let dir = tempfile::tempdir().unwrap();
        let tex = dir.path().join("doc.tex");
        let bib = dir.path().join("refs.bib");
        std::fs::write(&tex, "\\cite{known,absent}\n").unwrap();
        std::fs::write(&bib, "@misc{known, title={K}}\n").unwrap();

        let check = check_citations(&tex, bib.to_str().unwrap()).unwrap();
        assert_eq!(check.total_citations, 2);
        assert_eq!(check.missing, vec!["absent".to_string()]);
        assert!(!check.ok);

        let value = serde_json::to_value(&check).unwrap();
        assert_eq!(value["total_citations"], 2);
        assert_eq!(value["missing"], serde_json::json!(["absent"]));
        assert_eq!(value["ok"], false);
        assert_eq!(value["bib_file"], bib.to_str().unwrap());
    }
}
