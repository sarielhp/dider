use crate::config::Config;
use crate::formatter;
use crate::importer::Importer;
use crate::models::{BibDatabase, BibEntry};
use crate::shortcut_registry::ShortcutRegistry;
use std::path::{Path, PathBuf};

pub async fn run(source: &str, target_file: Option<&str>, no_enrich: bool) -> anyhow::Result<()> {
    if source.is_empty() {
        anyhow::bail!("Usage: dider bib add <source_id_or_url> [-f <file>] [--no-enrich]");
    }

    add_from_source(source, target_file, no_enrich).await
}

pub async fn run_pull(keys: &[String], target_file: &str, no_enrich: bool) -> anyhow::Result<()> {
    if keys.is_empty() {
        anyhow::bail!(
            "'dider bib pull' requires at least one citation key.\nUsage: dider bib pull <key>... -f <target.bib>"
        );
    }
    add_keys_from_main_bib(keys, Some(target_file), no_enrich).await
}

async fn add_from_source(
    source: &str,
    target_file: Option<&str>,
    no_enrich: bool,
) -> anyhow::Result<()> {
    let shortcuts = ShortcutRegistry::load(None);
    println!("Resolving {}...", source);

    let maybe_entry = match Importer::import(source, &shortcuts).await {
        Ok(entry) => entry,
        Err(e) => {
            anyhow::bail!("resolving source '{}': {:#}", source, e);
        }
    };

    if let Some(mut entry) = maybe_entry {
        let config = Config::load();
        let has_doi = entry.fields.contains_key("doi");
        if !no_enrich && config.auto_enrich {
            let allow_ai = !has_doi && Config::ai_enabled();
            let _ =
                crate::enricher::Enricher::auto_enrich_single_entry(&mut entry, &config, allow_ai)
                    .await;
        }
        append_entry_to_target(&entry, target_file)?;
    } else {
        anyhow::bail!("Failed to resolve source: no matching record found.");
    }

    Ok(())
}

fn validate_target_and_load_main(
    target_file: Option<&str>,
) -> anyhow::Result<(String, PathBuf, BibDatabase)> {
    let target_str = if let Some(f) = target_file {
        f.to_string()
    } else {
        anyhow::bail!(
            "Target bibliography file must be specified with -f/--file.\nUsage: dider bib pull <key>... -f <target.bib>"
        );
    };

    let main_bib_path_str = Config::get("main_bib").unwrap_or_default();
    if main_bib_path_str.is_empty() {
        if crate::config::is_nocfg() {
            anyhow::bail!(
                "--nocfg ignores main_bib; importing by key needs a source bibliography, so remove --nocfg."
            );
        }
        eprintln!("{}", crate::ui::hint("Run 'dider config set main <path>'."));
        anyhow::bail!("main_bib not configured.");
    }
    let main_bib_path = Path::new(&main_bib_path_str);
    if !main_bib_path.exists() {
        anyhow::bail!("main_bib file not found: {}", main_bib_path_str);
    }

    let target_path = Path::new(&target_str);
    if let (Ok(t_canon), Ok(m_canon)) = (target_path.canonicalize(), main_bib_path.canonicalize())
        && t_canon == m_canon
    {
        anyhow::bail!("Target bibliography cannot be the main bibliography itself.");
    }

    let main_db = crate::parser::load_bib_file(main_bib_path)
        .map_err(|e| anyhow::anyhow!("Failed to parse main_bib: {e}"))?;

    let target_resolved = crate::fs_utils::resolved_write_target(target_path)
        .unwrap_or_else(|_| target_path.to_path_buf());

    Ok((target_str, target_resolved, main_db))
}

fn load_or_init_target_db(target_resolved: &Path) -> anyhow::Result<crate::models::BibDatabase> {
    if target_resolved.exists() {
        crate::parser::load_bib_file(target_resolved)
            .map_err(|e| anyhow::anyhow!("Failed to parse target bib file: {e}"))
    } else {
        if let Some(parent) = target_resolved.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)?;
        }
        Ok(crate::models::BibDatabase::new())
    }
}

fn insert_crossref_chain(
    root_entry: &BibEntry,
    main_map: &crate::models::KeyMap<'_>,
    target_db: &mut BibDatabase,
    target_str: &str,
) {
    let mut visited = std::collections::HashSet::new();
    let mut next_parent = root_entry.fields.get("crossref").cloned();
    while let Some(parent_key) = next_parent {
        if !visited.insert(parent_key.clone()) || target_db.get(&parent_key).is_some() {
            break;
        }
        let Some(&parent_entry) = main_map.get(parent_key.as_str()) else {
            break;
        };
        next_parent = parent_entry.fields.get("crossref").cloned();
        target_db.insert(parent_entry.clone());
        println!(
            "Added crossref dependency [{}] to {}.",
            parent_key, target_str
        );
    }
}

async fn insert_matched_entries(
    keys: &[String],
    target_str: &str,
    main_db: &BibDatabase,
    target_db: &mut BibDatabase,
    no_enrich: bool,
    config: &Config,
) -> (usize, Vec<String>) {
    let main_map = main_db.key_map();
    let mut added_count = 0;
    let mut missing_keys = Vec::new();
    let main_bib_path_str = Config::get("main_bib").unwrap_or_default();

    for key in keys {
        if target_db.get(key).is_some() {
            println!(
                "Entry [{}] already exists in {}. Skipping.",
                key, target_str
            );
            continue;
        }

        if let Some(&entry) = main_map.get(key.as_str()) {
            let mut new_entry = entry.clone();
            if !no_enrich && config.auto_enrich {
                let _ = crate::enricher::Enricher::auto_enrich_single_entry(
                    &mut new_entry,
                    config,
                    Config::ai_enabled(),
                )
                .await;
            }
            target_db.insert(new_entry.clone());
            println!("Added [{}] to {}.", key, target_str);
            added_count += 1;
            insert_crossref_chain(&new_entry, &main_map, target_db, target_str);
        } else {
            eprintln!(
                "Warning: Citation key '{}' not found in main_bib ({}).",
                key, main_bib_path_str
            );
            missing_keys.push(key.clone());
        }
    }
    (added_count, missing_keys)
}

fn sync_macros_and_persist(
    target_db: &mut BibDatabase,
    main_db: &BibDatabase,
    target_resolved: &Path,
    added_count: usize,
) -> anyhow::Result<()> {
    let shortcuts = ShortcutRegistry::load(None);
    let resolved_macros = target_db.resolve_macros_from_shortcuts(&shortcuts, Some(main_db));
    target_db.sync_matching_preambles(&shortcuts);
    if !resolved_macros.is_empty() {
        println!(
            "Pulled {} missing macro(s) from shortcuts.bib: {}",
            resolved_macros.len(),
            resolved_macros.join(", ")
        );
    }

    // Nothing added and nothing resolved means nothing to write: do not
    // create an empty target or churn a backup.
    if added_count > 0 || !resolved_macros.is_empty() {
        crate::cleanup::order_crossrefs(target_db);
        let formatted = formatter::format_bibliography(target_db);
        crate::fs_utils::backup_before_rewrite(target_resolved, formatted.as_bytes())?;
        crate::fs_utils::replace_atomically(target_resolved, formatted.as_bytes())?;
    }
    Ok(())
}

pub async fn add_keys_from_main_bib(
    keys: &[String],
    target_file: Option<&str>,
    no_enrich: bool,
) -> anyhow::Result<()> {
    let (target_str, target_resolved, main_db) = validate_target_and_load_main(target_file)?;
    let _lock = crate::fs_utils::lock_file_exclusive(&target_resolved)?;

    let mut target_db = load_or_init_target_db(&target_resolved)?;
    let config = Config::load();

    let (added_count, missing_keys) = insert_matched_entries(
        keys,
        &target_str,
        &main_db,
        &mut target_db,
        no_enrich,
        &config,
    )
    .await;

    sync_macros_and_persist(&mut target_db, &main_db, &target_resolved, added_count)?;

    if !missing_keys.is_empty() {
        // Return an error so the lock guard is dropped
        // and its lock file removed.
        anyhow::bail!(
            "{} key(s) not found in main_bib: {}",
            missing_keys.len(),
            missing_keys.join(", ")
        );
    }
    Ok(())
}

/// The bibliography new entries are appended to: `-f <file>`, else the
/// configured `main_bib`; empty when neither is set (entries go to stdout).
pub(crate) fn append_target(target_file: Option<&str>) -> String {
    match target_file {
        Some(f) => f.to_string(),
        None => Config::get("main_bib").unwrap_or_default(),
    }
}

/// Explains on stderr why entries are printed instead of written.
pub(crate) fn warn_stdout_fallback() {
    if crate::config::is_nocfg() {
        eprintln!("{}", crate::ui::hint("--nocfg ignores main_bib."));
    } else if !Config::exists() && Config::find_local_config_file().is_none() {
        eprintln!(
            "{}",
            crate::ui::hint("Configuration file does not exist. Run \"dider config init\".")
        );
    }
    eprintln!(
        "{}",
        crate::ui::warning("main_bib not configured. Outputting to stdout.")
    );
}

/// Creates the target's directory and resolves symlinks to the real file.
pub(crate) fn prepare_append_target(target_bib_path: &str) -> anyhow::Result<PathBuf> {
    let raw_target = Path::new(target_bib_path);
    if let Some(parent) = raw_target.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    Ok(crate::fs_utils::resolved_write_target(raw_target)
        .unwrap_or_else(|_| raw_target.to_path_buf()))
}

fn append_entry_to_target(entry: &BibEntry, target_file: Option<&str>) -> anyhow::Result<()> {
    let target_bib_path = append_target(target_file);
    let formatted = formatter::format_entry(entry);

    if target_bib_path.is_empty() {
        warn_stdout_fallback();
        formatter::print_bibtex(&formatted);
        return Ok(());
    }

    let target = prepare_append_target(&target_bib_path)?;
    let _lock = crate::fs_utils::lock_file_exclusive(&target)?;
    let display_path = crate::fs_utils::format_display_path(&target_bib_path);
    if let Some(dup_key) = check_existing_duplicate(entry, &target)? {
        println!(
            "Entry [{}] already exists in {} (matches duplicate key/DOI [{}]). Skipping.",
            entry.key, display_path, dup_key
        );
        return Ok(());
    }

    let mut content = if target.exists() {
        std::fs::read_to_string(&target)?
    } else {
        String::new()
    };
    if !content.is_empty() && !content.ends_with('\n') {
        content.push('\n');
    }
    content.push_str(&formatted);
    content.push('\n');

    crate::fs_utils::backup_before_rewrite(&target, content.as_bytes())?;
    crate::fs_utils::replace_atomically(&target, content.as_bytes())?;
    println!("Added [{}] to {}", entry.key, display_path);
    Ok(())
}

pub fn check_existing_duplicate(
    entry: &BibEntry,
    target_path: &Path,
) -> anyhow::Result<Option<String>> {
    if !target_path.exists() {
        return Ok(None);
    }
    let content = std::fs::read_to_string(target_path)?;
    let existing_bib = crate::parser::parse_bib(&content)?;

    if let Some(match_entry) = crate::merger::Merger::find_duplicate(entry, &existing_bib) {
        return Ok(Some(match_entry.key.clone()));
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_add_empty_source_and_pull_without_keys_are_errors() {
        let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
        let err = run("", None, true).await.unwrap_err().to_string();
        assert!(err.contains("Usage: dider bib add"), "{err}");

        let err = run_pull(&[], "target.bib", true)
            .await
            .unwrap_err()
            .to_string();
        assert!(
            err.contains("'dider bib pull' requires at least one citation key."),
            "{err}"
        );
        assert!(
            err.contains("Usage: dider bib pull <key>... -f <target.bib>"),
            "{err}"
        );
    }

    #[test]
    fn test_validate_target_without_file_is_error() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let err = validate_target_and_load_main(None)
            .err()
            .unwrap()
            .to_string();
        assert!(
            err.contains("Target bibliography file must be specified with -f/--file."),
            "{err}"
        );
        assert!(
            err.contains("Usage: dider bib pull <key>... -f <target.bib>"),
            "{err}"
        );
    }

    #[test]
    fn test_add_deduplicates_key_and_doi() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let temp_dir = tempfile::tempdir().unwrap();
        let bib_path = temp_dir.path().join("main.bib");

        // Non-existent target file
        let mut entry = BibEntry::new("Knuth1984", "article");
        entry
            .fields
            .insert("doi".to_string(), "10.1000/182".to_string());
        assert!(
            check_existing_duplicate(&entry, &bib_path)
                .unwrap()
                .is_none()
        );

        // Write existing bib file
        std::fs::write(
            &bib_path,
            "@article{Knuth1984,\n  doi = {10.1000/182},\n  title = {Literate Programming}\n}\n",
        )
        .unwrap();

        // 1. Same key duplicate
        let dup_key_entry = BibEntry::new("Knuth1984", "misc");
        assert_eq!(
            check_existing_duplicate(&dup_key_entry, &bib_path).unwrap(),
            Some("Knuth1984".to_string())
        );

        // 2. Same DOI duplicate with different key
        let mut dup_doi_entry = BibEntry::new("DifferentKey", "article");
        dup_doi_entry
            .fields
            .insert("doi".to_string(), "https://doi.org/10.1000/182".to_string());
        assert_eq!(
            check_existing_duplicate(&dup_doi_entry, &bib_path).unwrap(),
            Some("Knuth1984".to_string())
        );

        // 3. Completely new entry
        let mut new_entry = BibEntry::new("Lamport1994", "book");
        new_entry.fields.insert(
            "title".to_string(),
            "LaTeX: A Document Preparation System".to_string(),
        );
        assert!(
            check_existing_duplicate(&new_entry, &bib_path)
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn test_atomic_append_entry() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let temp_dir = tempfile::tempdir().unwrap();
        let target = temp_dir.path().join("main.bib");

        let entry1 = BibEntry::new("Knuth1984", "article");
        let formatted1 = formatter::format_entry(&entry1);
        crate::fs_utils::replace_atomically(&target, formatted1.as_bytes()).unwrap();

        let entry2 = BibEntry::new("Lamport1994", "book");
        let formatted2 = formatter::format_entry(&entry2);

        let mut content = std::fs::read_to_string(&target).unwrap();
        if !content.is_empty() && !content.ends_with('\n') {
            content.push('\n');
        }
        content.push_str(&formatted2);
        content.push('\n');
        crate::fs_utils::replace_atomically(&target, content.as_bytes()).unwrap();

        let final_content = std::fs::read_to_string(&target).unwrap();
        let parsed = crate::parser::parse_bib(&final_content).unwrap();
        assert_eq!(parsed.len(), 2);
        assert!(parsed.get("Knuth1984").is_some());
        assert!(parsed.get("Lamport1994").is_some());
    }

    #[test]
    fn test_append_entry_to_target_custom_file() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let temp_dir = tempfile::tempdir().unwrap();
        let custom_file = temp_dir.path().join("sub/custom.bib");
        let custom_str = custom_file.to_string_lossy();

        let mut entry = BibEntry::new("CustomKey2026", "article");
        entry
            .fields
            .insert("title".to_string(), "Custom Paper".to_string());

        assert!(!custom_file.exists());
        append_entry_to_target(&entry, Some(&custom_str)).unwrap();
        assert!(custom_file.exists());

        let content = std::fs::read_to_string(&custom_file).unwrap();
        assert!(content.contains("@article{CustomKey2026"));
        assert!(content.contains("title"));
        assert!(content.contains("Custom Paper"));
    }

    #[tokio::test]
    async fn test_auto_enrich_and_no_enrich_flag_behavior() {
        let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
        let mut entry1 = BibEntry::new("TestEnriched", "article");
        entry1
            .fields
            .insert("doi".to_string(), "10.1234/test".to_string());
        entry1
            .fields
            .insert("url".to_string(), "https://example.com".to_string());
        entry1
            .fields
            .insert("pages".to_string(), "1--2".to_string());
        entry1.fields.insert("volume".to_string(), "1".to_string());
        let config = Config {
            auto_enrich: true,
            mark_enriched: true,
            ..Default::default()
        };

        // When no_enrich is false, auto_enrich is attempted without poisoning on empty changes
        let mut e_clone = entry1.clone();
        if config.auto_enrich {
            let res =
                crate::enricher::Enricher::auto_enrich_single_entry(&mut e_clone, &config, false)
                    .await;
            assert!(res.is_ok());
            assert!(!res.unwrap());
        }
        assert!(!e_clone.fields.contains_key(crate::enricher::ENRICHED_FIELD));

        // When no_enrich is true, entry is NOT stamped
        let no_enrich = true;
        let mut e_no_enrich = entry1.clone();
        if !no_enrich && config.auto_enrich {
            let _ = crate::enricher::Enricher::auto_enrich_single_entry(
                &mut e_no_enrich,
                &config,
                false,
            )
            .await;
        }
        assert!(
            !e_no_enrich
                .fields
                .contains_key(crate::enricher::ENRICHED_FIELD)
        );
    }

    #[tokio::test]
    async fn test_add_keys_from_main_bib_pulls_entries_and_macros() {
        let temp_dir = tempfile::tempdir().unwrap();
        let main_bib = temp_dir.path().join("main.bib");
        let shortcuts_bib = temp_dir.path().join("shortcuts.bib");
        let target_bib = temp_dir.path().join("target.bib");

        std::fs::write(
            &shortcuts_bib,
            "@string{IPL = \"Inform. Process. Lett.\"}\n@string{SICOMP = \"SIAM J. Comput.\"}\n",
        )
        .unwrap();

        std::fs::write(
            &main_bib,
            r"
@article{apt-79,
  author = {Aspvall, Bengt and Plass, Michael F. and Tarjan, Robert Endre},
  title = {A Linear-Time Algorithm for Testing the Truth of Certain Quantified Boolean Formulas},
  journal = IPL,
  year = 1979
}
@article{ss-77,
  author = {Solovay, Robert and Strassen, Volker},
  title = {A Fast Monte-Carlo Test for Primality},
  journal = SICOMP,
  year = 1977
}
",
        )
        .unwrap();

        let config_toml = format!(
            "main_bib = \"{}\"\nshortcuts_bib = \"{}\"\n",
            main_bib.display(),
            shortcuts_bib.display()
        );
        std::fs::write(temp_dir.path().join("config.toml"), config_toml).unwrap();

        let _mutex = crate::config::TEST_ENV_MUTEX.lock().await;
        let _guard = crate::config::TestEnvGuard::set("DIDER_CONFIG_DIR", temp_dir.path());

        let keys = vec!["apt-79".to_string(), "ss-77".to_string()];
        let res = add_keys_from_main_bib(&keys, Some(target_bib.to_str().unwrap()), true).await;
        assert!(res.is_ok());

        let target_content = std::fs::read_to_string(&target_bib).unwrap();
        assert!(target_content.contains("@string{IPL = {Inform. Process. Lett.}}"));
        assert!(target_content.contains("@string{SICOMP = {SIAM J. Comput.}}"));
        assert!(target_content.contains("@article{apt-79"));
        assert!(target_content.contains("@article{ss-77"));
    }

    #[tokio::test]
    async fn test_add_keys_refuses_main_bib_through_symlink_and_dotdot() {
        let temp_dir = tempfile::tempdir().unwrap();
        let _mutex = crate::config::TEST_ENV_MUTEX.lock().await;
        let _guard = crate::config::TestEnvGuard::set("DIDER_CONFIG_DIR", temp_dir.path());
        let main_bib = temp_dir.path().join("main.bib");
        let main_content = "@article{k, author = {A}, title = {T}, year = 1979}\n";
        std::fs::write(&main_bib, main_content).unwrap();
        std::fs::write(
            temp_dir.path().join("config.toml"),
            format!("main_bib = \"{}\"\n", main_bib.display()),
        )
        .unwrap();
        std::fs::create_dir_all(temp_dir.path().join("sub")).unwrap();

        let targets: Vec<String> = {
            let mut v = vec![
                temp_dir
                    .path()
                    .join("sub")
                    .join("..")
                    .join("main.bib")
                    .to_string_lossy()
                    .to_string(),
            ];
            #[cfg(unix)]
            {
                let link = temp_dir.path().join("link.bib");
                std::os::unix::fs::symlink(&main_bib, &link).unwrap();
                v.push(link.to_string_lossy().to_string());
            }
            v
        };
        for target in &targets {
            let res = add_keys_from_main_bib(&["k".to_string()], Some(target), true).await;
            let err = format!("{:#}", res.expect_err("main_bib as target must be refused"));
            assert!(
                err.contains("cannot be the main bibliography"),
                "{target}: {err}"
            );
            assert_eq!(std::fs::read_to_string(&main_bib).unwrap(), main_content);
            assert!(!temp_dir.path().join("main.bib.bak").exists());
        }
    }

    #[test]
    fn test_append_entry_to_target_directory_fails_without_writing() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let temp_dir = tempfile::tempdir().unwrap();
        let target_dir = temp_dir.path().join("dir.bib");
        std::fs::create_dir(&target_dir).unwrap();
        let mut entry = BibEntry::new("k", "article");
        entry.fields.insert("title".to_string(), "T".to_string());
        let res = append_entry_to_target(&entry, Some(&target_dir.to_string_lossy()));
        assert!(res.is_err());
        assert!(target_dir.is_dir());
        assert!(!temp_dir.path().join("dir.bib.lock").exists());
    }

    #[tokio::test]
    async fn test_add_keys_into_missing_parent_directory_creates_it() {
        let temp_dir = tempfile::tempdir().unwrap();
        let _mutex = crate::config::TEST_ENV_MUTEX.lock().await;
        let _guard = crate::config::TestEnvGuard::set("DIDER_CONFIG_DIR", temp_dir.path());
        let main_bib = temp_dir.path().join("main.bib");
        std::fs::write(
            &main_bib,
            "@article{k, author = {A}, title = {T}, year = 1979}\n",
        )
        .unwrap();
        std::fs::write(
            temp_dir.path().join("config.toml"),
            format!("main_bib = \"{}\"\n", main_bib.display()),
        )
        .unwrap();
        let target = temp_dir.path().join("sub/dir/new.bib");
        add_keys_from_main_bib(&["k".to_string()], Some(target.to_str().unwrap()), true)
            .await
            .unwrap();
        assert!(
            std::fs::read_to_string(&target)
                .unwrap()
                .contains("@article{k,")
        );
    }

    #[tokio::test]
    async fn test_add_keys_missing_key_leaves_no_target_and_no_lock() {
        let temp_dir = tempfile::tempdir().unwrap();
        let main_bib = temp_dir.path().join("main.bib");
        let target_bib = temp_dir.path().join("new.bib");
        std::fs::write(
            &main_bib,
            "@article{apt-79, author = {A. Author}, title = {T}, year = 1979}\n",
        )
        .unwrap();
        std::fs::write(
            temp_dir.path().join("config.toml"),
            format!("main_bib = \"{}\"\n", main_bib.display()),
        )
        .unwrap();
        let _mutex = crate::config::TEST_ENV_MUTEX.lock().await;
        let _guard = crate::config::TestEnvGuard::set("DIDER_CONFIG_DIR", temp_dir.path());

        let keys = vec!["nokey".to_string()];
        let res = add_keys_from_main_bib(&keys, Some(target_bib.to_str().unwrap()), true).await;
        assert!(res.is_err(), "unknown key must be an error");
        assert!(
            !target_bib.exists(),
            "no entry added: target must not be created"
        );
        assert!(
            !temp_dir.path().join("new.bib.lock").exists(),
            "lock file must be released on error"
        );
    }

    #[tokio::test]
    async fn test_add_keys_places_crossref_parent_after_child() {
        let temp_dir = tempfile::tempdir().unwrap();
        let main_bib = temp_dir.path().join("main.bib");
        let target_bib = temp_dir.path().join("paper.bib");
        std::fs::write(
            &main_bib,
            "@inproceedings{child,\n  author = {A. Author},\n  title = {Child Paper},\n  crossref = {proc20}\n}\n\
             @proceedings{proc20,\n  editor = {E. Editor},\n  title = {Proc. 2020},\n  year = {2020}\n}\n",
        )
        .unwrap();
        std::fs::write(
            temp_dir.path().join("config.toml"),
            format!("main_bib = \"{}\"\n", main_bib.display()),
        )
        .unwrap();
        let _mutex = crate::config::TEST_ENV_MUTEX.lock().await;
        let _guard = crate::config::TestEnvGuard::set("DIDER_CONFIG_DIR", temp_dir.path());

        add_keys_from_main_bib(
            &["child".to_string()],
            Some(target_bib.to_str().unwrap()),
            true,
        )
        .await
        .unwrap();
        let content = std::fs::read_to_string(&target_bib).unwrap();
        let child_pos = content.find("@inproceedings{child,").unwrap();
        let parent_pos = content.find("@proceedings{proc20,").unwrap();
        assert!(
            child_pos < parent_pos,
            "crossref target must follow child:\n{content}"
        );
    }

    #[tokio::test]
    async fn test_add_keys_pulls_transitive_crossref_chain() {
        let temp_dir = tempfile::tempdir().unwrap();
        let main_bib = temp_dir.path().join("main.bib");
        let target_bib = temp_dir.path().join("paper.bib");
        std::fs::write(
            &main_bib,
            "@inproceedings{leaf,\n  author = {A. Author},\n  title = {Leaf},\n  crossref = {mid}\n}\n\
             @inproceedings{mid,\n  author = {B. Author},\n  title = {Mid},\n  crossref = {proc}\n}\n\
             @proceedings{proc,\n  editor = {E. Editor},\n  title = {Proc. 2020},\n  year = {2020}\n}\n",
        )
        .unwrap();
        std::fs::write(
            temp_dir.path().join("config.toml"),
            format!("main_bib = \"{}\"\n", main_bib.display()),
        )
        .unwrap();
        let _mutex = crate::config::TEST_ENV_MUTEX.lock().await;
        let _guard = crate::config::TestEnvGuard::set("DIDER_CONFIG_DIR", temp_dir.path());

        add_keys_from_main_bib(
            &["leaf".to_string()],
            Some(target_bib.to_str().unwrap()),
            true,
        )
        .await
        .unwrap();
        let content = std::fs::read_to_string(&target_bib).unwrap();
        let leaf_pos = content.find("@inproceedings{leaf,").unwrap();
        let mid_pos = content.find("@inproceedings{mid,").unwrap();
        let proc_pos = content.find("@proceedings{proc,").unwrap();
        assert!(leaf_pos < mid_pos && mid_pos < proc_pos, "{content}");
    }
}
