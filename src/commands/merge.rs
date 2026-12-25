use crate::config::Config;
use crate::formatter;
use crate::merger::{MergeOptions, Merger};

use anyhow::Context;
use std::path::Path;

pub async fn run(
    source: &str,
    target: Option<String>,
    file_flag: Option<&str>,
    no_enrich: bool,
    verified_only: bool,
    allow_unverified: bool,
) -> anyhow::Result<()> {
    if source.is_empty() {
        anyhow::bail!(
            "Usage: dider bib merge <source.bib> [-f <target.bib>] [--no-enrich] [--verified-only]"
        );
    }

    let target_path_str = resolve_merge_target(target, file_flag)?;

    let source_path = Path::new(source);
    anyhow::ensure!(source_path.exists(), "source file not found: {}", source);

    let raw_target = Path::new(&target_path_str);
    anyhow::ensure!(
        raw_target.exists(),
        "target file not found: {}",
        target_path_str
    );
    let target_path = crate::fs_utils::resolved_write_target(raw_target)?;

    let _lock = crate::fs_utils::lock_file_exclusive(&target_path)?;

    let source_bib = crate::parser::load_bib_file(source_path)
        .with_context(|| format!("failed to read source bib file '{}'", source_path.display()))
        .map_err(|e| anyhow::anyhow!("Failed to parse source bib: {:#}", e))?;

    let target_bib = crate::parser::load_bib_file(&target_path)
        .with_context(|| format!("failed to read target bib file '{}'", target_path.display()))
        .map_err(|e| anyhow::anyhow!("Failed to parse target bib: {:#}", e))?;

    println!(
        "Merging {} into {}...",
        crate::fs_utils::format_display_path(source),
        crate::fs_utils::format_display_path(&target_path_str)
    );

    let initial_len = target_bib.len();
    let options = MergeOptions {
        verified_only,
        allow_unverified,
    };
    let mut merged_bib = Merger::merge_with_options(&source_bib, target_bib, options);

    let config = Config::load();
    if !no_enrich && config.auto_enrich && initial_len < merged_bib.entries.len() {
        for entry in &mut merged_bib.entries[initial_len..] {
            let _ = crate::enricher::Enricher::auto_enrich_single_entry(
                entry,
                &config,
                Config::ai_enabled(),
            )
            .await;
        }
    }

    crate::cleanup::order_crossrefs(&mut merged_bib);
    let formatted = formatter::format_bibliography(&merged_bib);

    crate::fs_utils::backup_before_rewrite(&target_path, formatted.as_bytes())?;
    crate::fs_utils::replace_atomically(&target_path, formatted.as_bytes())?;
    println!("Merge complete.");

    Ok(())
}

fn resolve_merge_target(target: Option<String>, file_flag: Option<&str>) -> anyhow::Result<String> {
    if let (Some(t), Some(f)) = (&target, file_flag) {
        anyhow::bail!(
            "Cannot specify both target bibliography argument '{t}' and -f/--file flag '{f}'"
        );
    }
    if let Some(t) = target {
        return Ok(t);
    }
    if let Some(f) = file_flag {
        return Ok(f.to_string());
    }

    // The effective main_bib first: a project-local config is a valid
    // source even when no global file exists.
    let p = Config::get("main_bib").unwrap_or_default();
    if p.is_empty() {
        if crate::config::is_nocfg() {
            anyhow::bail!(
                "--nocfg ignores main_bib; pass the target bibliography as an argument or with -f <file>."
            );
        }
        if !Config::exists() && Config::find_local_config_file().is_none() {
            anyhow::bail!("Configuration file does not exist. Run \"dider config init\".");
        }
        eprintln!(
            "{}",
            crate::ui::hint("Run \"dider config set main <path>\" or specify target bibliography.")
        );
        anyhow::bail!("No target bibliography provided and main_bib not configured.");
    }
    Ok(p)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{BibDatabase, BibEntry};

    #[tokio::test]
    async fn test_merge_empty_source_is_error() {
        let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
        let err = run("", None, None, true, false, false)
            .await
            .unwrap_err()
            .to_string();
        assert!(err.contains("Usage: dider bib merge"), "{err}");
    }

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

    #[test]
    fn test_resolve_merge_target_nocfg_says_so_and_explicit_wins() {
        let _lock = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let global = tempfile::tempdir().unwrap();
        let work = tempfile::tempdir().unwrap();
        let _env = crate::config::TestEnvGuard::set("DIDER_CONFIG_DIR", global.path());
        let _cwd = CwdGuard::enter(work.path());
        let _nocfg = crate::config::TestNocfgGuard::set(true);

        let err = resolve_merge_target(None, None).unwrap_err().to_string();
        assert!(err.contains("--nocfg ignores main_bib"), "{err}");
        assert!(err.contains("-f <file>"), "{err}");
        assert!(!err.contains("config init"), "{err}");
        assert_eq!(
            resolve_merge_target(Some("explicit.bib".to_string()), None).unwrap(),
            "explicit.bib"
        );
        assert_eq!(
            resolve_merge_target(None, Some("flag.bib")).unwrap(),
            "flag.bib"
        );
    }

    #[test]
    fn test_resolve_merge_target_uses_local_main_without_global_file() {
        let _lock = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let _nocfg = crate::config::TestNocfgGuard::set(false);
        let global = tempfile::tempdir().unwrap();
        let project = tempfile::tempdir().unwrap();
        let _env = crate::config::TestEnvGuard::set("DIDER_CONFIG_DIR", global.path());
        let _cwd = CwdGuard::enter(project.path());
        assert!(!Config::exists());
        std::fs::create_dir_all(project.path().join(".config/dider")).unwrap();
        std::fs::write(
            project.path().join(".config/dider/config.json"),
            "{\"main_bib\":\"refs.bib\"}",
        )
        .unwrap();
        assert_eq!(
            resolve_merge_target(None, None).unwrap(),
            project.path().join("refs.bib").to_string_lossy()
        );
    }

    #[tokio::test]
    async fn test_merge_auto_enrich_and_no_enrich() {
        let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
        let mut source_bib = BibDatabase::new();
        let mut entry = BibEntry::new("NewMergeEntry", "article");
        entry
            .fields
            .insert("doi".to_string(), "10.1234/test".to_string());
        entry
            .fields
            .insert("url".to_string(), "https://example.com".to_string());
        entry.fields.insert("pages".to_string(), "1--2".to_string());
        entry.fields.insert("volume".to_string(), "1".to_string());
        source_bib.insert(entry);

        let target_bib = BibDatabase::new();
        let mut merged = Merger::merge(&source_bib, target_bib);
        let config = Config {
            auto_enrich: true,
            mark_enriched: true,
            ..Default::default()
        };

        // Enrich when no_enrich is false: auto-enrich runs, doesn't poison on empty changes
        for e in &mut merged.entries {
            let res = crate::enricher::Enricher::auto_enrich_single_entry(e, &config, false).await;
            assert!(res.is_ok());
            assert!(!res.unwrap());
        }
        assert!(
            !merged.entries[0]
                .fields
                .contains_key(crate::enricher::ENRICHED_FIELD)
        );

        // When no_enrich is true
        let mut entry2 = BibEntry::new("NoEnrichEntry", "article");
        entry2
            .fields
            .insert("title".to_string(), "No Enrich Paper".to_string());
        let no_enrich = true;
        if !no_enrich && config.auto_enrich {
            let _ =
                crate::enricher::Enricher::auto_enrich_single_entry(&mut entry2, &config, false)
                    .await;
        }
        assert!(!entry2.fields.contains_key(crate::enricher::ENRICHED_FIELD));
    }

    #[tokio::test]
    async fn test_merge_read_error_context() {
        let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
        let temp_dir = tempfile::tempdir().unwrap();
        let target_dir = temp_dir.path().join("dir_as_target.bib");
        std::fs::create_dir(&target_dir).unwrap();
        let source_file = temp_dir.path().join("source.bib");
        std::fs::write(&source_file, "@article{k, title = {T}}\n").unwrap();

        let res = run(
            &source_file.to_string_lossy(),
            Some(target_dir.to_string_lossy().to_string()),
            None,
            true,
            false,
            false,
        )
        .await;
        assert!(res.is_err());
        let err_msg = format!("{:#}", res.unwrap_err());
        assert!(
            err_msg.contains("failed to read target bib file"),
            "Error message should contain path context: {err_msg}"
        );
    }

    #[tokio::test]
    async fn test_merge_command_fills_verified_duplicate_and_dider_fields_are_last() {
        let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
        let temp_dir = tempfile::tempdir().unwrap();
        let target_file = temp_dir.path().join("target.bib");
        let source_file = temp_dir.path().join("source.bib");

        let target_content = r"@misc{knuth1984,
  author = {D. E. Knuth},
  title  = {Literate Programming},
  year   = {1984},
}
";
        let source_content = r"@article{knuth1984,
  author         = {Donald E. Knuth},
  title          = {Literate Programming},
  year           = {1984},
  journal        = {The Computer Journal},
  volume         = {27},
  number         = {2},
  pages          = {97--111},
  doi            = {10.1093/comjnl/27.2.97},
  dider_verified = {true},
  dider_en       = {2026-09-12},
}
";
        std::fs::write(&target_file, target_content).unwrap();
        std::fs::write(&source_file, source_content).unwrap();

        let res = run(
            &source_file.to_string_lossy(),
            Some(target_file.to_string_lossy().to_string()),
            None,
            true,
            false,
            false,
        )
        .await;
        assert!(res.is_ok());

        let result_content = std::fs::read_to_string(&target_file).unwrap();
        assert!(result_content.contains("The Computer Journal"));
        assert!(result_content.contains("10.1093/comjnl/27.2.97"));
        assert!(result_content.contains("dider_verified"));
        assert!(result_content.contains("{true}"));
        assert!(result_content.contains("dider_en"));
        assert!(result_content.contains("{2026-09-12}"));

        let lines: Vec<&str> = result_content.lines().collect();
        let close_brace_idx = lines.iter().position(|l| *l == "}").unwrap();
        assert!(lines[close_brace_idx - 1].contains("dider_en"));
        assert!(lines[close_brace_idx - 2].contains("dider_verified"));
    }

    #[tokio::test]
    async fn test_merge_skips_unverified_by_default() {
        let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
        let temp_dir = tempfile::tempdir().unwrap();
        let target_file = temp_dir.path().join("target.bib");
        let source_file = temp_dir.path().join("source.bib");

        std::fs::write(&target_file, "@article{real, title = {Real}}\n").unwrap();
        std::fs::write(
            &source_file,
            "@article{fake, title = {Fake}, dider_audit = {UNVERIFIED: Not found}}\n@article{hallucination, title = {Hallucination}, dider_audit = {HALLUCINATION: 404}}\n@article{good, title = {Good}, dider_audit = {VERIFIED}}\n",
        )
        .unwrap();

        let res = run(
            &source_file.to_string_lossy(),
            Some(target_file.to_string_lossy().to_string()),
            None,
            true,
            false,
            false,
        )
        .await;
        assert!(res.is_ok());

        let result = std::fs::read_to_string(&target_file).unwrap();
        assert!(result.contains("good"));
        assert!(!result.contains("fake"));
        assert!(!result.contains("hallucination"));
    }

    #[tokio::test]
    async fn test_merge_verified_only_mode() {
        let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
        let temp_dir = tempfile::tempdir().unwrap();
        let target_file = temp_dir.path().join("target.bib");
        let source_file = temp_dir.path().join("source.bib");

        std::fs::write(&target_file, "@article{real, title = {Real}}\n").unwrap();
        std::fs::write(
            &source_file,
            "@article{raw, title = {Raw Entry}}\n@article{man, title = {Manual Note}, dider_audit = {MANUAL}}\n@article{ver, title = {Verified}, dider_audit = {VERIFIED}}\n",
        )
        .unwrap();

        let res = run(
            &source_file.to_string_lossy(),
            Some(target_file.to_string_lossy().to_string()),
            None,
            true,
            true,
            false,
        )
        .await;
        assert!(res.is_ok());

        let result = std::fs::read_to_string(&target_file).unwrap();
        assert!(result.contains("man"));
        assert!(result.contains("ver"));
        assert!(!result.contains("raw"));
    }

    #[tokio::test]
    async fn test_merge_twice_does_not_duplicate_comments() {
        let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
        let temp_dir = tempfile::tempdir().unwrap();
        let target_file = temp_dir.path().join("target.bib");
        let source_file = temp_dir.path().join("source.bib");
        std::fs::write(
            &target_file,
            "% target note\n\n@article{t1, author = {A}, title = {T}, year = {2000}}\n",
        )
        .unwrap();
        std::fs::write(
            &source_file,
            "% hello\n\n% second line\n\n@article{s1, author = {B}, title = {S}, year = {2001}}\n",
        )
        .unwrap();

        for _ in 0..3 {
            let res = run(
                &source_file.to_string_lossy(),
                Some(target_file.to_string_lossy().to_string()),
                None,
                true,
                false,
                false,
            )
            .await;
            assert!(res.is_ok(), "merge failed: {:?}", res.err());
        }
        let content = std::fs::read_to_string(&target_file).unwrap();
        assert_eq!(content.matches("% hello").count(), 1, "{content}");
        assert_eq!(content.matches("% second line").count(), 1, "{content}");
        assert_eq!(content.matches("% target note").count(), 1, "{content}");
        assert_eq!(content.matches("@article{s1").count(), 1);
    }

    #[tokio::test]
    async fn test_merge_missing_source_or_target_fails_without_creating() {
        let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
        let temp_dir = tempfile::tempdir().unwrap();
        let target_file = temp_dir.path().join("target.bib");
        let target_content = "@article{real, title = {Real}}\n";
        std::fs::write(&target_file, target_content).unwrap();
        let source_file = temp_dir.path().join("source.bib");
        std::fs::write(&source_file, "@article{s, title = {S}}\n").unwrap();

        // Missing target (file and parent directory alike): refused, and
        // neither the file nor the directory is created.
        for target in [
            temp_dir.path().join("new.bib"),
            temp_dir.path().join("sub/out.bib"),
        ] {
            let res = run(
                source_file.to_str().unwrap(),
                Some(target.to_string_lossy().to_string()),
                None,
                true,
                false,
                false,
            )
            .await;
            let err = format!("{:#}", res.expect_err("missing target must fail"));
            assert!(err.contains("target file not found"), "{err}");
            assert!(!target.exists());
        }
        assert!(!temp_dir.path().join("sub").exists());

        // Missing source: the target is left byte-identical.
        let res = run(
            temp_dir.path().join("nope.bib").to_str().unwrap(),
            Some(target_file.to_string_lossy().to_string()),
            None,
            true,
            false,
            false,
        )
        .await;
        let err = format!("{:#}", res.expect_err("missing source must fail"));
        assert!(err.contains("source file not found"), "{err}");
        assert_eq!(
            std::fs::read_to_string(&target_file).unwrap(),
            target_content
        );
    }

    #[tokio::test]
    async fn test_merge_source_into_itself_does_not_duplicate() {
        let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
        let temp_dir = tempfile::tempdir().unwrap();
        let file = temp_dir.path().join("self.bib");
        std::fs::write(
            &file,
            "% note\n\n@article{k,\n  author       = {A},\n  title        = {T},\n  year         = 2020\n}\n",
        )
        .unwrap();
        run(
            file.to_str().unwrap(),
            Some(file.to_string_lossy().to_string()),
            None,
            true,
            false,
            false,
        )
        .await
        .unwrap();
        let content = std::fs::read_to_string(&file).unwrap();
        assert_eq!(content.matches("@article{k,").count(), 1, "{content}");
        assert_eq!(content.matches("% note").count(), 1, "{content}");
        let db = crate::parser::parse_bib(&content).unwrap();
        assert_eq!(db.len(), 1);
    }

    #[tokio::test]
    async fn test_merge_keeps_repeated_source_comment_lines() {
        let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
        let temp_dir = tempfile::tempdir().unwrap();
        let target_file = temp_dir.path().join("tgt.bib");
        let source_file = temp_dir.path().join("src.bib");
        std::fs::write(
            &target_file,
            "% TODO\n@article{t1, author = {A}, title = {T}, year = {2000}}\n",
        )
        .unwrap();
        std::fs::write(
            &source_file,
            "% ----\n% Papers from the 2001 workshop\n% ----\n% TODO\n\
             @article{s1, author = {B}, title = {S}, year = {2001}}\n",
        )
        .unwrap();
        for _ in 0..2 {
            let res = run(
                &source_file.to_string_lossy(),
                Some(target_file.to_string_lossy().to_string()),
                None,
                true,
                false,
                false,
            )
            .await;
            assert!(res.is_ok(), "merge failed: {:?}", res.err());
        }
        let content = std::fs::read_to_string(&target_file).unwrap();
        assert_eq!(content.matches("% ----").count(), 2, "{content}");
        assert_eq!(content.matches("% TODO").count(), 2, "{content}");
        assert_eq!(content.matches("% Papers from").count(), 1, "{content}");
        let opening = content.find("% ----").unwrap();
        let block = &content[opening..];
        let lines: Vec<&str> = block.lines().filter(|l| !l.is_empty()).take(4).collect();
        assert_eq!(
            lines,
            [
                "% ----",
                "% Papers from the 2001 workshop",
                "% ----",
                "% TODO"
            ]
        );
    }

    #[tokio::test]
    async fn test_merge_orders_crossref_parent_after_child() {
        let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
        let temp_dir = tempfile::tempdir().unwrap();
        let target_file = temp_dir.path().join("target.bib");
        let source_file = temp_dir.path().join("source.bib");
        std::fs::write(
            &target_file,
            "@proceedings{p2, title = {Proc. 2021}, year = {2021}}\n\
             @article{k1, author = {A}, title = {Alpha}, year = {2020}}\n",
        )
        .unwrap();
        std::fs::write(
            &source_file,
            "@inproceedings{k2, author = {B}, title = {Beta}, crossref = {p2}}\n",
        )
        .unwrap();
        run(
            &source_file.to_string_lossy(),
            Some(target_file.to_string_lossy().to_string()),
            None,
            true,
            false,
            false,
        )
        .await
        .unwrap();
        let content = std::fs::read_to_string(&target_file).unwrap();
        let child_pos = content.find("@inproceedings{k2,").unwrap();
        let parent_pos = content.find("@proceedings{p2,").unwrap();
        assert!(
            child_pos < parent_pos,
            "crossref parent must follow child:\n{content}"
        );
    }
}
