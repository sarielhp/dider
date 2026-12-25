use crate::config::Config;
use std::path::{Path, PathBuf};
use std::process::Command;

pub fn run() -> anyhow::Result<()> {
    anyhow::ensure!(
        !crate::config::is_nocfg(),
        "cannot initialize configuration while --nocfg is active"
    );
    println!("Initializing dider environment...\n");
    check_system_binaries();
    init_config()?;
    init_local_config()?;
    println!(
        "\nOptional AI setup (Gemini): get a free key at https://aistudio.google.com/app/apikey"
    );
    println!("  and run 'dider config set key <KEY>' (or export GEMINI_API_KEY).");
    println!("\nInitialization complete!");
    Ok(())
}

fn check_system_binaries() {
    println!("Checking System Binaries...");
    let binaries = ["bibtool", "bibtex", "biber", "pandoc", "latexmk"];
    for bin in binaries {
        let status = Command::new("which")
            .arg(bin)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();

        if let Ok(s) = status
            && s.success()
        {
            println!("  [OK] {}", bin);
        } else {
            println!(
                "  [MISSING] {} - Consider installing via your OS package manager.",
                bin
            );
        }
    }
    println!();
}

fn init_config() -> anyhow::Result<()> {
    println!("Checking Global Configuration...");
    let config_file = Config::config_file();
    if config_file.exists() {
        println!("  [OK] Global config exists at {}", config_file.display());
        return Ok(());
    }
    Config::default().save().map_err(|e| {
        anyhow::anyhow!(
            "failed to create global config {}: {e:#}",
            config_file.display()
        )
    })?;
    println!(
        "  [CREATED] Default global config created at {}",
        config_file.display()
    );
    Ok(())
}

/// True when `dir/.config/dider` is the global configuration directory
/// (typically `dir == $HOME`). A project file there would be read as the
/// global `config.json` and clobbered by the next global save.
fn is_global_config_location(dir: &Path) -> bool {
    let local_dir = dir.join(".config").join("dider");
    let global_dir = Config::config_dir();
    if local_dir == global_dir {
        return true;
    }
    let canonical = |p: &Path| std::fs::canonicalize(p).ok();
    let home_is_dir = dirs::home_dir().is_some_and(|h| canonical(&h) == canonical(dir));
    home_is_dir
        || (canonical(&local_dir).is_some() && canonical(&local_dir) == canonical(&global_dir))
}

fn init_local_config() -> anyhow::Result<()> {
    println!("\nChecking Local Project Configuration...");
    let Ok(cwd) = std::env::current_dir() else {
        return Ok(());
    };
    init_local_config_in_dir(&cwd)?;
    Ok(())
}

fn init_local_config_in_dir(dir: &Path) -> anyhow::Result<Option<PathBuf>> {
    if is_global_config_location(dir) {
        println!("  [LOCAL] Skipped: this directory holds the global configuration.");
        return Ok(None);
    }
    if let Some(local_path) = Config::find_local_config_file_from(dir) {
        println!(
            "  [OK] Local config exists at {}",
            crate::fs_utils::format_display_path(&local_path)
        );
        return Ok(Some(local_path));
    }

    let bib_files = Config::scan_bib_files(dir);
    if bib_files.len() == 1 {
        let bib_path = &bib_files[0];
        let bib_name = bib_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("references.bib");
        let local_config = crate::config::LocalConfig {
            main_bib: Some(bib_name.to_string()),
            ..Default::default()
        };
        let saved_path = Config::save_local_config(dir, &local_config)?;
        println!("  [LOCAL] Discovered single bibliography: {}", bib_name);
        println!(
            "  [CREATED] Local config created at {}",
            crate::fs_utils::format_display_path(&saved_path)
        );
        Ok(Some(saved_path))
    } else if bib_files.len() > 1 {
        let names: Vec<_> = bib_files
            .iter()
            .filter_map(|p| p.file_name()?.to_str())
            .collect();
        println!(
            "  [LOCAL] Multiple bibliography files found: {}",
            names.join(", ")
        );
        println!("  [HINT] Set one locally with: dider config set main <file> --local");
        Ok(None)
    } else {
        println!("  [LOCAL] No .bib files found in current directory.");
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn test_init_local_config_auto_discovery_and_scaffold() {
        // `init_local_config_in_dir` compares against `Config::config_dir()`,
        // which reads `DIDER_CONFIG_DIR`.
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();

        // 1. Empty directory: does not scaffold
        let res_empty = init_local_config_in_dir(dir).unwrap();
        assert!(res_empty.is_none());

        // 2. Directory with single .bib: auto-discovers and scaffolds .config/dider/config.json
        let bib_path = dir.join("paper.bib");
        fs::write(&bib_path, "@article{test, title={Test}}").unwrap();
        let res_single = init_local_config_in_dir(dir).unwrap();
        assert!(res_single.is_some());
        let local_file = res_single.unwrap();
        assert!(local_file.exists());

        // Verify content
        let loaded = Config::load_local_config(&local_file).unwrap();
        assert_eq!(loaded.main_bib, Some("paper.bib".to_string()));

        // 3. Repeated init detects existing local config
        let res_repeat = init_local_config_in_dir(dir).unwrap();
        assert_eq!(res_repeat, Some(local_file));
    }

    /// Regression: `config init` run in `$HOME` with one .bib wrote a
    /// "project" config into the global config directory.
    #[test]
    fn test_init_local_config_skips_global_config_directory() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        let global_dir = dir.join(".config").join("dider");
        let _env = crate::config::TestEnvGuard::set("DIDER_CONFIG_DIR", &global_dir);
        fs::write(dir.join("only.bib"), "@misc{a, title={A}}").unwrap();

        init_config().unwrap();
        assert!(global_dir.join("config.toml").exists());
        assert_eq!(init_local_config_in_dir(dir).unwrap(), None);
        assert!(!global_dir.join("config.json").exists());
    }

    /// Regression: a failed global save was printed but `init` exited 0.
    #[test]
    fn test_init_config_save_failure_is_an_error() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let temp = tempfile::tempdir().unwrap();
        let blocker = temp.path().join("not-a-dir");
        fs::write(&blocker, "x").unwrap();
        let _env = crate::config::TestEnvGuard::set("DIDER_CONFIG_DIR", blocker.join("dider"));
        assert!(init_config().is_err());
    }

    #[test]
    fn test_init_local_config_multiple_bib_files_prompts_user() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();

        fs::write(dir.join("a.bib"), "@article{a, title={A}}").unwrap();
        fs::write(dir.join("b.bib"), "@article{b, title={B}}").unwrap();

        let res = init_local_config_in_dir(dir).unwrap();
        assert!(res.is_none());
        assert!(
            !dir.join(".config")
                .join("dider")
                .join("config.json")
                .exists()
        );
    }
}
