use crate::linter::Linter;
use crate::shortcut_registry::ShortcutRegistry;
use clap::Parser;
use std::path::Path;

#[derive(Parser, Debug, Clone)]
#[command(
    about = "Strict structural & syntax validation",
    long_about = "Performs strict structural, syntactic, and semantic validation on <file.bib>.\n\nChecks for:\n  - Unbalanced braces and quotes\n  - Missing required fields (author, title, year/date)\n  - Missing citation keys\n  - Duplicate citation keys within the database (BibTeX ignores case)\n  - % comments inside entries, repeated fields, and stray '@' between entries\n  - Duplicate entries 'clean fix' would merge, and suspected duplicates\n  - Unresolved leeni --bib-fix conflict entries/macros (*_leeni_alt_N)\n  - @string definitions out of dependency order, in cycles, or redefined differently\n  - crossref targets missing or placed before the entries citing them\n  - Empty fields\n  - Names and acronyms in titles 'clean fix' would brace (from its title-word cache; no network)\n  - Hyphenated surnames not written Har{-}Peled\n  - Journal or booktitle values with at most one letter\n  - Unicode, and accents or math not in braces, which 'clean fix' converts to LaTeX\n  - Unknown venue names that should use canonical @string macro shortcuts\n\nAlso lists, as [INFO] lines, entries with unresolved <field>_alt alternatives left by 'dider clean enrich'; they are not problems.\n\nExits with status code 1 if errors are found. With --json, prints one JSON document ({file, ok, errors, warnings, infos}) on stdout instead of the text report; the exit status is unchanged."
)]
pub struct LintArgs {
    #[arg(help = "Path to .bib file to validate")]
    pub file: String,
    #[arg(long = "json", help = "Print findings as JSON on stdout")]
    pub json: bool,
}

pub fn run(args: &LintArgs) -> anyhow::Result<()> {
    let file_path = args.file.as_str();
    if file_path.is_empty() {
        anyhow::bail!("Usage: dider clean lint <file.bib>");
    }

    let path = Path::new(file_path);
    if !path.exists() {
        anyhow::bail!("file not found: {}", file_path);
    }

    let content = std::fs::read_to_string(path)
        .map_err(|e| anyhow::anyhow!("failed to read '{}': {e}", path.display()))?;
    let results = match lint_content(&content, file_path) {
        Ok(results) => results,
        // --json promises one JSON document on stdout even when the file
        // cannot be parsed; the parse error still fails the command.
        Err(e) if args.json => {
            let results = crate::linter::LintResult {
                errors: vec![e.to_string()],
                warnings: Vec::new(),
                infos: Vec::new(),
            };
            crate::ui::print_json(&LintJson {
                file: file_path,
                ok: false,
                results: &results,
            })?;
            return Err(e);
        }
        Err(e) => return Err(e),
    };
    if args.json {
        return report_lint_json(file_path, &results);
    }
    report_lint_results(file_path, &results)
}

/// Lints BibTeX source text (`name` labels parse diagnostics); shared by
/// `bibfile lint` and `latex preflight`.
pub(crate) fn lint_content(content: &str, name: &str) -> anyhow::Result<crate::linter::LintResult> {
    let (cleaned, source) = crate::source_cleanup::clean_source(content);
    let bib = crate::parser::parse_bib_with_hint(&cleaned, Some(name))
        .map_err(|e| anyhow::anyhow!("Failed to parse bib file: {:#}", e))?;

    let shortcuts = ShortcutRegistry::load(None);
    let mut results = Linter::lint(&bib, Some(&shortcuts));
    add_source_findings(&source, &mut results);
    Ok(results)
}

/// `bibfile lint --json` document: the file name plus the linter findings,
/// verbatim. `ok` is false exactly when the exit status is 1.
#[derive(serde::Serialize)]
struct LintJson<'a> {
    file: &'a str,
    ok: bool,
    #[serde(flatten)]
    results: &'a crate::linter::LintResult,
}

fn report_lint_json(file: &str, results: &crate::linter::LintResult) -> anyhow::Result<()> {
    let ok = results.errors.is_empty();
    crate::ui::print_json(&LintJson { file, ok, results })?;
    if !ok {
        anyhow::bail!("{} lint error(s) found in {}", results.errors.len(), file);
    }
    Ok(())
}

/// Problems that make BibTeX itself fail are errors; repeats with the
/// same value are warnings.
fn add_source_findings(
    source: &crate::source_cleanup::SourceReport,
    results: &mut crate::linter::LintResult,
) {
    if source.comments_hoisted > 0 {
        results.errors.push(format!(
            "{} % comment line(s) inside entries (BibTeX has no comments there)",
            source.comments_hoisted
        ));
    }
    for (key, field) in &source.duplicate_fields_conflicting {
        results.errors.push(format!(
            "[{key}] field '{field}' repeated with a different value (BibTeX keeps the first)"
        ));
    }
    for (key, field) in &source.duplicate_fields_removed {
        results
            .warnings
            .push(format!("[{key}] field '{field}' repeated"));
    }
    if source.stray_at_signs > 0 {
        results.errors.push(format!(
            "{} '@' in text between entries that BibTeX would read as an entry",
            source.stray_at_signs
        ));
    }
    for (key, field) in &source.unwrapped_values {
        results.errors.push(format!(
            "[{key}] field '{field}' value is missing its outer braces (BibTeX cannot read it)"
        ));
    }
}

fn report_lint_results(file: &str, results: &crate::linter::LintResult) -> anyhow::Result<()> {
    for info in &results.infos {
        println!("[INFO]  {}", info);
    }
    if results.errors.is_empty() && results.warnings.is_empty() {
        println!("No issues found.");
    } else {
        for err in &results.errors {
            println!("[ERROR] {}", err);
        }
        for warn in &results.warnings {
            println!("[WARN]  {}", warn);
        }
        if !results.errors.is_empty() {
            anyhow::bail!("{} lint error(s) found in {}", results.errors.len(), file);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lint_args(file: &str, json: bool) -> LintArgs {
        LintArgs {
            file: file.to_string(),
            json,
        }
    }

    #[test]
    fn test_lint_empty_file_arg_is_error() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let err = run(&lint_args("", false)).unwrap_err().to_string();
        assert!(err.contains("Usage: dider clean lint <file.bib>"), "{err}");
    }

    #[test]
    fn test_lint_missing_file_is_error() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let err = run(&lint_args("/nonexistent/nope.bib", false))
            .unwrap_err()
            .to_string();
        assert!(
            err.contains("file not found: /nonexistent/nope.bib"),
            "{err}"
        );
    }

    #[test]
    fn test_lint_warnings_only_is_ok() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        // Warnings alone exit 0, in text and JSON mode (documented).
        let dir = tempfile::tempdir().unwrap();
        let bib = dir.path().join("warn.bib");
        std::fs::write(
            &bib,
            "@article{k, author={A}, title={T}, journal={Journal of Tests}, year={2020}, pages={10-20}}\n",
        )
        .unwrap();
        let path = bib.to_str().unwrap();
        for json in [false, true] {
            run(&lint_args(path, json)).expect("warnings alone must not fail");
        }
    }

    #[test]
    fn test_lint_parse_error_keeps_original_message() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        // An unparseable file fails in both modes; --json additionally
        // prints the JSON document (stdout itself is not capturable here,
        // but the original parse error, not a lint count, is reported).
        let dir = tempfile::tempdir().unwrap();
        let bib = dir.path().join("paren.bib");
        std::fs::write(
            &bib,
            "@article(k, author={A}, title={T}, journal={JOT}, year={2020})\n",
        )
        .unwrap();
        let path = bib.to_str().unwrap();
        for json in [false, true] {
            let err = run(&lint_args(path, json)).unwrap_err().to_string();
            assert!(err.contains("legacy delimiter"), "json={json}: {err}");
        }
    }

    #[test]
    fn test_lint_errors_found_is_error() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let dir = tempfile::tempdir().unwrap();
        let bib = dir.path().join("bad.bib");
        std::fs::write(&bib, "@misc{x, title={T}, title={U}}\n").unwrap();
        let path = bib.to_str().unwrap();
        for json in [false, true] {
            let err = run(&lint_args(path, json)).unwrap_err().to_string();
            assert!(err.contains("lint error(s) found"), "json={json}: {err}");
        }
    }
}
