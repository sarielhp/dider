use comfy_table::Table;
use std::collections::BTreeMap;
use std::path::Path;

/// Coverage figures for one bibliography; percentages are computed only
/// when `total > 0`.
#[derive(Debug, Default, PartialEq, Eq, serde::Serialize)]
pub(crate) struct BibStats {
    pub total: usize,
    pub with_doi: usize,
    pub with_url: usize,
    /// Entry counts by lowercased entry type, in key order.
    pub types: BTreeMap<String, usize>,
}

/// A field counts as present only when its value is not blank (`doi = {}`
/// is not coverage). Entry types are compared case-insensitively, as
/// BibTeX does, so `@Article` and `@article` share a row.
pub(crate) fn collect_stats(bibliography: &crate::models::BibDatabase) -> BibStats {
    let has = |entry: &crate::models::BibEntry, field: &str| {
        entry.fields.get(field).is_some_and(|v| {
            !v.trim()
                .trim_matches(|c| c == '{' || c == '}')
                .trim()
                .is_empty()
        })
    };
    let mut stats = BibStats::default();
    for entry in bibliography.iter() {
        stats.total += 1;
        *stats
            .types
            .entry(entry.entry_type.to_lowercase())
            .or_insert(0) += 1;
        stats.with_doi += usize::from(has(entry, "doi"));
        stats.with_url += usize::from(has(entry, "url"));
    }
    stats
}

/// Shares `find`'s path resolution, so a missing `main_bib` points the user
/// to "dider config set main <path>" the same way.
pub fn run(target_file: Option<&str>, json: bool) -> anyhow::Result<()> {
    let path = crate::commands::find::resolve_bib_path(target_file)?;
    let bibliography = crate::parser::load_bib_file(&path)
        .map_err(|e| anyhow::anyhow!("Failed to parse bib file: {:#}", e))?;

    if json {
        let stats = collect_stats(&bibliography);
        let file = path.display().to_string();
        return crate::ui::print_json(&StatsJson { file, stats });
    }
    display_stats(&path, &bibliography);
    Ok(())
}

/// `bibfile stats --json` document: the resolved bibliography path plus
/// [`BibStats`] flattened into the same object.
#[derive(serde::Serialize)]
struct StatsJson {
    file: String,
    #[serde(flatten)]
    stats: BibStats,
}

fn display_stats(path: &Path, bibliography: &crate::models::BibDatabase) {
    let stats = collect_stats(bibliography);
    let file_name = path.file_name().unwrap_or_default().to_string_lossy();
    println!("Bibliography Stats: {}", file_name);
    println!("Total Entries: {}", stats.total);
    if stats.total == 0 {
        return;
    }
    println!("{}", coverage_line("DOI", stats.with_doi, stats.total));
    println!("{}", coverage_line("URL", stats.with_url, stats.total));
    println!("\nTypes:");
    print_types_table(stats.types);
}

fn coverage_line(label: &str, count: usize, total: usize) -> String {
    let percent = if total == 0 {
        0.0
    } else {
        count as f64 * 100.0 / total as f64
    };
    format!("{label} Coverage: {percent:.1}% ({count}/{total})")
}

fn print_types_table(types_count: BTreeMap<String, usize>) {
    let mut table = Table::new();
    table.set_header(vec!["Type", "Count"]);

    let mut sorted_types: Vec<_> = types_count.into_iter().collect();
    sorted_types.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));

    for (entry_type, count) in sorted_types {
        table.add_row(vec![entry_type, count.to_string()]);
    }

    println!("{table}");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{BibDatabase, BibEntry};

    /// Restores the process working directory on drop (under `TEST_ENV_MUTEX`).
    struct CwdGuard(std::path::PathBuf);

    impl CwdGuard {
        fn enter(dir: &std::path::Path) -> Self {
            let original = std::env::current_dir().unwrap();
            std::env::set_current_dir(dir).unwrap();
            Self(original)
        }
    }

    impl Drop for CwdGuard {
        fn drop(&mut self) {
            let _ = std::env::set_current_dir(&self.0);
        }
    }

    fn entry(key: &str, entry_type: &str, fields: &[(&str, &str)]) -> BibEntry {
        let mut e = BibEntry::new(key, entry_type);
        for (k, v) in fields {
            e.fields.insert((*k).into(), (*v).into());
        }
        e
    }

    #[test]
    fn test_stats_ignore_blank_fields_and_type_case() {
        let mut db = BibDatabase::new();
        db.insert(entry("a", "Article", &[("doi", "10.1/x"), ("url", "")]));
        db.insert(entry("b", "article", &[("doi", "{}"), ("url", " ")]));
        db.insert(entry("c", "misc", &[("url", "https://x")]));
        let stats = collect_stats(&db);
        assert_eq!(stats.total, 3);
        assert_eq!(stats.with_doi, 1, "empty doi = {{}} is not coverage");
        assert_eq!(stats.with_url, 1);
        assert_eq!(stats.types.get("article"), Some(&2));
        assert_eq!(stats.types.get("misc"), Some(&1));
        assert_eq!(stats.types.len(), 2);
    }

    #[test]
    fn test_stats_json_flattens_stats_with_sorted_types() {
        let mut db = BibDatabase::new();
        db.insert(entry("z", "misc", &[]));
        db.insert(entry("a", "Article", &[("doi", "10.1/x")]));
        let doc = StatsJson {
            file: "refs.bib".to_string(),
            stats: collect_stats(&db),
        };
        let text = serde_json::to_string(&doc).unwrap();
        assert_eq!(
            text,
            r#"{"file":"refs.bib","total":2,"with_doi":1,"with_url":0,"types":{"article":1,"misc":1}}"#
        );
    }

    #[test]
    fn test_stats_empty_bibliography_and_coverage_line() {
        let stats = collect_stats(&BibDatabase::new());
        assert_eq!(stats, BibStats::default());
        assert_eq!(coverage_line("DOI", 0, 0), "DOI Coverage: 0.0% (0/0)");
        assert_eq!(coverage_line("URL", 1, 3), "URL Coverage: 33.3% (1/3)");
    }

    /// Regression: `stats` used to demand a global config file before
    /// looking at `main_bib`, so a project-local `main_bib` was ignored.
    #[test]
    fn test_stats_resolves_project_local_main_bib_without_global_config() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let global = tempfile::tempdir().unwrap();
        let _env = crate::config::TestEnvGuard::set("DIDER_CONFIG_DIR", global.path());
        let project = tempfile::tempdir().unwrap();
        std::fs::create_dir(project.path().join(".git")).unwrap();
        std::fs::write(project.path().join("refs.bib"), "@misc{a, title={A}}\n").unwrap();
        let local = crate::config::LocalConfig {
            main_bib: Some("refs.bib".to_string()),
            ..Default::default()
        };
        crate::config::Config::save_local_config(project.path(), &local).unwrap();
        assert!(!crate::config::Config::exists());

        let _cwd = CwdGuard::enter(project.path());
        let resolved = crate::commands::find::resolve_bib_path(None).unwrap();

        let resolved = resolved.canonicalize().unwrap();
        let expected = project.path().join("refs.bib").canonicalize().unwrap();
        assert_eq!(resolved, expected);
    }
}
