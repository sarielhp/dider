use crate::config::Config;
use crate::matcher::Matcher;

use colored::*;
use std::path::Path;

/// Fields searched besides the citation key.
const SEARCH_FIELDS: [&str; 4] = ["author", "title", "year", "date"];

pub fn run(query: &[String], target_file: Option<&str>) -> anyhow::Result<()> {
    if query.is_empty() {
        anyhow::bail!("Usage: dider bib find <query>... [-f <file>]");
    }

    let path = resolve_bib_path(target_file)?;
    let bib = crate::parser::load_bib_file(&path)
        .map_err(|e| anyhow::anyhow!("Failed to parse bib file: {:#}", e))?;

    let results = search_entries(&bib, query);
    display_search_results(&results);
    Ok(())
}

/// Returns the entries matching every query term. Each term (one command-line
/// argument, so a quoted phrase stays one term) must occur in the key,
/// author, title, or year; matching ignores case, LaTeX markup, and accents.
pub(crate) fn search_entries<'a>(
    bib: &'a crate::models::BibDatabase,
    query: &[String],
) -> Vec<&'a crate::models::BibEntry> {
    let terms: Vec<String> = query
        .iter()
        .map(|t| fold_for_search(t))
        .filter(|t| !t.is_empty())
        .collect();
    if terms.is_empty() {
        return Vec::new();
    }
    bib.iter()
        .filter(|entry| {
            let haystack = searchable_text(entry);
            terms.iter().all(|term| haystack.contains(term.as_str()))
        })
        .collect()
}

fn searchable_text(entry: &crate::models::BibEntry) -> String {
    let mut parts = vec![fold_for_search(&entry.key)];
    for field in SEARCH_FIELDS {
        if let Some(value) = entry.fields.get(field) {
            parts.push(fold_for_search(value));
        }
    }
    // A separator no folded term can contain keeps matches inside one field.
    parts.join("\u{1f}")
}

/// Lowercases `text`, removes LaTeX markup and accents, and collapses
/// whitespace, so `G{\"o}del`, `Gödel`, and `godel` compare equal.
pub(crate) fn fold_for_search(text: &str) -> String {
    // Bare letter commands (`{\o}`, `{\ss}`, `{\L}`) survive `strip_latex`;
    // dropping the backslash leaves their ASCII spelling, except `\aa{}`/`\aa`
    // (`COMMAND_RE` in `strip_latex` would erase `\aa{}` to empty string).
    let pre = text.replace(r"\aa{}", "a").replace(r"\AA{}", "a");
    let plain = Matcher::strip_latex(&pre)
        .replace(r"\aa", "a")
        .replace(r"\AA", "a");
    let mut out = String::with_capacity(plain.len());
    for c in plain.chars() {
        push_folded_char(&mut out, c);
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn push_folded_char(out: &mut String, c: char) {
    match c {
        '\\' | '\u{0300}'..='\u{036f}' => {}
        'ß' => out.push_str("ss"),
        'æ' | 'Æ' => out.push_str("ae"),
        'œ' | 'Œ' => out.push_str("oe"),
        'ł' | 'Ł' => out.push('l'),
        'đ' | 'Đ' => out.push('d'),
        _ => out.extend(Matcher::fold_diacritic_to_ascii(c).to_lowercase()),
    }
}

/// Resolves the bibliography for read-only commands: `-f <file>` when given,
/// otherwise the effective (project-local or global) `main_bib`.
pub(crate) fn resolve_bib_path(target_file: Option<&str>) -> anyhow::Result<std::path::PathBuf> {
    if let Some(f) = target_file {
        let path = Path::new(f);
        if !path.exists() {
            anyhow::bail!("bibliography file does not exist: {}", f);
        }
        return Ok(path.to_path_buf());
    }

    let main_bib_path = Config::get("main_bib").unwrap_or_default();
    if main_bib_path.is_empty() {
        if crate::config::is_nocfg() {
            anyhow::bail!("--nocfg ignores main_bib; pass the bibliography with -f <file>.");
        }
        if Config::exists() || Config::find_local_config_file().is_some() {
            eprintln!(
                "{}",
                crate::ui::hint("Run \"dider config set main <path>\".")
            );
            anyhow::bail!("main_bib not configured.");
        }
        anyhow::bail!("Configuration file does not exist. Run \"dider config init\".");
    }

    let path = Path::new(&main_bib_path);
    if !path.exists() {
        anyhow::bail!("main_bib file does not exist: {}", main_bib_path);
    }
    Ok(path.to_path_buf())
}

fn display_search_results(results: &[&crate::models::BibEntry]) {
    if results.is_empty() {
        println!("No matches found.");
    } else {
        println!("Found {} matches:\n", results.len());
        for entry in results {
            println!("[{}]", entry.key.green());
            if let Some(author) = entry.fields.get("author") {
                println!("  Author: {}", author.yellow());
            }
            if let Some(title) = entry.fields.get("title") {
                println!("  Title:  {}", title.cyan());
            }
            if let Some(year) = entry.fields.get("year").or(entry.fields.get("date")) {
                println!("  Year:   {}", year);
            }
            println!();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{BibDatabase, BibEntry};

    fn entry(key: &str, author: &str, title: &str, year: &str) -> BibEntry {
        let mut e = BibEntry::new(key, "article");
        e.fields.insert("author".into(), author.into());
        e.fields.insert("title".into(), title.into());
        e.fields.insert("year".into(), year.into());
        e
    }

    fn sample() -> BibDatabase {
        let mut db = BibDatabase::new();
        db.insert(entry(
            "vaswani-17",
            "Ashish Vaswani and Noam Shazeer",
            "Attention Is All You Need",
            "2017",
        ));
        db.insert(entry(
            "godel-31",
            r#"Kurt G{\"o}del"#,
            r#"{\"U}ber formal unentscheidbare S{\"a}tze"#,
            "1931",
        ));
        db.insert(entry(
            "erdos-24",
            "Erdős, Paul and {\\L}ukasiewicz, Jan",
            "Note",
            "2024",
        ));
        db
    }

    fn keys(db: &BibDatabase, query: &[&str]) -> Vec<String> {
        let q: Vec<String> = query.iter().map(|s| s.to_string()).collect();
        search_entries(db, &q)
            .into_iter()
            .map(|e| e.key.clone())
            .collect()
    }

    #[test]
    fn test_find_without_query_is_error() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let err = run(&[], Some("x.bib")).unwrap_err().to_string();
        assert!(err.contains("Usage: dider bib find"), "{err}");
    }

    #[test]
    fn test_find_missing_file_is_error() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let query = vec!["x".to_string()];
        let err = run(&query, Some("/nonexistent/nope.bib"))
            .unwrap_err()
            .to_string();
        assert!(
            err.contains("bibliography file does not exist: /nonexistent/nope.bib"),
            "{err}"
        );
        let err = resolve_bib_path(Some("/nonexistent/nope.bib"))
            .unwrap_err()
            .to_string();
        assert!(err.contains("bibliography file does not exist"), "{err}");
    }

    #[test]
    fn test_find_multiple_terms_match_across_fields() {
        let db = sample();
        // Terms are ANDed and may hit different fields (author + title + year).
        assert_eq!(keys(&db, &["attention", "vaswani"]), vec!["vaswani-17"]);
        assert_eq!(
            keys(&db, &["vaswani", "attention", "2017"]),
            vec!["vaswani-17"]
        );
        assert!(keys(&db, &["attention", "godel"]).is_empty());
        // A quoted phrase is one term and must stay contiguous.
        assert_eq!(keys(&db, &["all you need"]), vec!["vaswani-17"]);
        assert!(keys(&db, &["need all"]).is_empty());
    }

    #[test]
    fn test_find_ignores_case_latex_accents_and_unicode() {
        let db = sample();
        assert_eq!(keys(&db, &["godel"]), vec!["godel-31"]);
        assert_eq!(keys(&db, &["Gödel"]), vec!["godel-31"]);
        assert_eq!(keys(&db, &["uber", "satze"]), vec!["godel-31"]);
        assert_eq!(keys(&db, &["ERDOS"]), vec!["erdos-24"]);
        assert_eq!(keys(&db, &["Łukasiewicz"]), vec!["erdos-24"]);
        assert_eq!(keys(&db, &["lukasiewicz"]), vec!["erdos-24"]);
        assert_eq!(keys(&db, &["VASWANI-17"]), vec!["vaswani-17"]);
        assert_eq!(keys(&db, &["1931"]), vec!["godel-31"]);
    }

    #[test]
    fn test_fold_for_search_normalizes_markup() {
        assert_eq!(fold_for_search(r#"G{\"o}del"#), "godel");
        assert_eq!(fold_for_search("Gödel"), "godel");
        assert_eq!(fold_for_search("Go\u{308}del"), "godel");
        assert_eq!(fold_for_search(r"Stra{\ss}e"), "strasse");
        assert_eq!(fold_for_search("Straße"), "strasse");
        assert_eq!(fold_for_search(r"\aa{}rhus"), "arhus");
        assert_eq!(fold_for_search(r"{\aa}rhus"), "arhus");
        assert_eq!(fold_for_search(r"\AA{}rhus"), "arhus");
        assert_eq!(fold_for_search("  Many\n   Spaces "), "many spaces");
        assert!(keys(&sample(), &["   "]).is_empty());
    }
}
