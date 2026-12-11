use crate::linter::Linter;
use crate::shortcut_registry::ShortcutRegistry;
use clap::Parser;
use std::path::Path;

#[derive(Parser, Debug, Clone)]
#[command(
    about = "Strict structural & syntax validation",
    long_about = "Performs strict structural, syntactic, and semantic validation on <file.bib>.\n\nChecks for:\n  - Unbalanced braces and quotes\n  - Missing required fields (author, title, year/date)\n  - Missing citation keys\n  - Duplicate citation keys within the database (BibTeX ignores case)\n  - % comments inside entries, repeated fields, and stray '@' between entries\n  - Duplicate entries 'bibfile fix' would merge, and suspected duplicates\n  - @string definitions out of dependency order, in cycles, or redefined differently\n  - crossref targets missing or placed before the entries citing them\n  - Empty fields\n  - Names and acronyms in titles 'bibfile fix' would brace (from its title-word cache; no network)\n  - Hyphenated surnames not written Har{-}Peled\n  - Journal or booktitle values with at most one letter\n  - Unicode, and accents or math not in braces, which 'bibfile fix' converts to LaTeX\n  - Unknown venue names that should use canonical @string macro shortcuts\n\nAlso lists, as [INFO] lines, entries with unresolved <field>_alt alternatives left by 'dider enrich'; they are not problems.\n\nExits with status code 1 if errors are found. With --json, prints one JSON document ({file, ok, errors, warnings, infos}) on stdout instead of the text report; the exit status is unchanged."
)]
pub struct LintArgs {
    #[arg(help = "Path to .bib file to validate")]
    pub file: String,
    #[arg(long = "json", help = "Print findings as JSON on stdout")]
    pub json: bool,
}

pub async fn run(args: &LintArgs) -> anyhow::Result<()> {
    let file_path = args.file.as_str();
    if file_path.is_empty() {
        eprintln!("Usage: dider bibfile lint <file.bib>");
        std::process::exit(1);
    }

    let path = Path::new(file_path);
    if !path.exists() {
        eprintln!(
            "{}",
            crate::ui::error(&format!("file not found: {}", file_path))
        );
        std::process::exit(1);
    }

    let content = std::fs::read_to_string(path)
        .map_err(|e| anyhow::anyhow!("failed to read '{}': {e}", path.display()))?;
    let results = lint_content(&content, file_path)?;
    if args.json {
        return report_lint_json(file_path, &results);
    }
    report_lint_results(&results)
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
        std::process::exit(1);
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

fn report_lint_results(results: &crate::linter::LintResult) -> anyhow::Result<()> {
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
            std::process::exit(1);
        }
    }

    Ok(())
}
