use crate::config::Config;
use clap::Subcommand;
use colored::*;

#[derive(Subcommand, Debug, Clone)]
pub enum ConfigAction {
    #[command(
        about = "Initialize default configuration",
        long_about = "Creates the default ~/.config/dider/config.toml configuration file if it does not already exist.\n\nIf the current directory has no project configuration and contains exactly one .bib file, also creates .config/dider/config.json there with that file as the project-local main_bib (never in the home directory).\n\nAlso probes the host system for optional external binaries (bibtool, bibtex, biber, pandoc, latexmk) and reports their availability."
    )]
    Init,

    #[command(
        about = "Display current configuration settings",
        long_about = "Prints all settings from ~/.config/dider/config.toml, including configured main_bib, shortcuts_bib, AI enablement, search providers, key formatting styles, and whether a valid Gemini API key is currently detected."
    )]
    Show,

    #[command(
        about = "Set a configuration setting",
        long_about = "Sets a configuration key to the specified value.\n\nSupported keys:\n  - main: Default bibliography file path (~ is expanded; an empty value clears it)\n  - shortcuts: Shortcuts bibliography file path\n  - key: Google Gemini API key\n  - ai: Enable AI features (on|off)\n  - web-search: Enable web search (on|off)\n  - search-provider: Search provider (duckduckgo|serper|brave)\n  - rewrite-keys: Rewrite keys on format (on|off)\n  - key-style: Citation key style (specs|bbt|alpha|author_year|emacs|custom)\n  - key-pattern: Custom key template pattern\n  - auto-enrich: Auto-enrich on write (on|off)\n  - mark-enriched: Stamp dider_en (on|off)\n  - enable-cache: Persistent caching (on|off)"
    )]
    Set {
        #[arg(help = "Configuration key to update")]
        key: String,
        #[arg(help = "Value to assign")]
        value: String,
        #[arg(
            short = 'l',
            long = "local",
            help = "Save to local project configuration",
            long_help = "Save to local project .config/dider/config.json"
        )]
        local: bool,
    },

    #[command(
        about = "Instructions for getting a Gemini key",
        long_about = "Prints step-by-step instructions for obtaining a free Google AI Studio API key (15 requests/minute at zero cost) and configuring it in dider."
    )]
    GuideGemini,

    #[command(
        about = "Local DBLP dataset management",
        long_about = "Manage local offline DBLP mirror with embedded SQLite FTS5 index.\n\nProvides instant offline candidate resolution (<1ms) without external network requests or rate limits."
    )]
    Dblp {
        #[command(subcommand)]
        action: DblpAction,
    },

    #[command(
        about = "Network query cache management",
        long_about = "Manage local persistent SQLite network query cache.\n\nEliminates repeated API latency and quota consumption across runs."
    )]
    Cache {
        #[command(subcommand)]
        action: CacheAction,
    },
}

#[derive(Subcommand, Debug, Clone, PartialEq, Eq)]
pub enum CacheAction {
    #[command(
        about = "Display cache statistics",
        long_about = "Prints persistent SQLite network query cache path, cached HTTP responses (per service) and OCR transcriptions, and file size on disk.\n\nA cache that does not exist yet is reported, not created."
    )]
    Stats,

    #[command(
        about = "Clear network query cache",
        long_about = "Deletes all cached HTTP query responses and OCR transcriptions from the persistent SQLite database. The database file itself is kept."
    )]
    Clean,
}

#[derive(Subcommand, Debug, Clone, PartialEq, Eq)]
pub enum DblpAction {
    #[command(
        about = "Download & index DBLP dataset",
        long_about = "Downloads and indexes dblp.xml.gz into the local SQLite FTS5 database.\n\nSupports specifying an existing dump via --dump."
    )]
    Install {
        #[arg(long, help = "Path to local dblp.xml or dblp.xml.gz")]
        dump: Option<std::path::PathBuf>,
    },

    #[command(
        about = "Check local DBLP database status",
        long_about = "Checks if the local dblp.db exists, reporting record count, file size, and last modified time."
    )]
    Status,

    #[command(
        about = "Remove local DBLP database",
        long_about = "Removes the local SQLite DBLP database file and associated files."
    )]
    Remove,
}

pub async fn run(action: ConfigAction) -> anyhow::Result<()> {
    dispatch_action(action).await
}

async fn dispatch_action(action: ConfigAction) -> anyhow::Result<()> {
    match action {
        ConfigAction::Init => handle_init(),
        ConfigAction::Show => handle_show(),
        ConfigAction::Set { key, value, local } => handle_set(&key, &value, local),
        ConfigAction::GuideGemini => {
            handle_guide_gemini();
            Ok(())
        }
        ConfigAction::Dblp { action } => handle_dblp(action).await,
        ConfigAction::Cache { action } => handle_cache(action),
    }
}

fn handle_cache(action: CacheAction) -> anyhow::Result<()> {
    // Inspect the on-disk cache directly: neither command may create a
    // missing cache, and an unreadable one must fail instead of silently
    // reporting the empty in-memory fallback of `global_cache()`.
    let Some(cache) = crate::http_cache::HttpCache::open_existing_default()? else {
        let path = crate::http_cache::resolve_cache_path();
        println!(
            "No network query cache at {} (nothing cached yet).",
            path.display()
        );
        return Ok(());
    };
    match action {
        CacheAction::Stats => {
            crate::http_cache::print_cache_stats(&cache.stats()?);
        }
        CacheAction::Clean => {
            let deleted = cache.clear()?;
            println!(
                "{} Cleared network query cache ({} entries removed).",
                "✓".green(),
                deleted
            );
        }
    }
    Ok(())
}

async fn handle_dblp(action: DblpAction) -> anyhow::Result<()> {
    crate::dblp_local::handle_cli_action(action).await
}

fn handle_init() -> anyhow::Result<()> {
    crate::commands::init::run()
}

fn handle_show() -> anyhow::Result<()> {
    show_config()
}

fn handle_set(key: &str, value: &str, local: bool) -> anyhow::Result<()> {
    let Some(canonical) = crate::config::canonical_config_key(key) else {
        anyhow::bail!(
            "Unknown configuration key: '{}'.\nValid keys: main, shortcuts, key, ai, web-search, search-provider, rewrite-keys, key-style, key-pattern, auto-enrich, mark-enriched, enable-cache",
            key
        );
    };
    if local {
        return set_local_config(key, value);
    }
    match canonical {
        "main_bib" | "shortcuts_bib" => set_config(canonical, &expand_path(value)),
        "enable_ai" | "enable_web_search" | "rewrite_keys" | "auto_enrich" | "mark_enriched"
        | "enable_cache" => set_boolean_config(canonical, value),
        _ => set_config(canonical, value),
    }
}

/// Writes a project-local key into the project whose configuration is
/// discovered from the current directory (walking up), or the current
/// directory when no project configuration exists yet. This keeps
/// `config set --local` from a subdirectory from creating a shadowing file.
fn set_local_config(key: &str, value: &str) -> anyhow::Result<()> {
    let project_dir = Config::find_local_config_file()
        .and_then(|f| Config::local_project_dir_from_config(&f))
        .map_or_else(std::env::current_dir, Ok)?;
    let saved = Config::set_local(key, value, &project_dir)?;
    let display_val = if is_secret_key(key) {
        mask_api_key(value)
    } else {
        value.to_string()
    };
    println!(
        "{} Saved local {} = '{}' in {}",
        "✓".green(),
        key,
        display_val,
        saved.display()
    );
    Ok(())
}

fn handle_guide_gemini() {
    show_gemini_guide()
}

/// Resolves a path given to `config set` for the global file: `~/` is
/// expanded and a relative path is made absolute against the directory the
/// user ran the command in. The result never depends on whether the target
/// file exists yet (the old canonicalize-if-present behaviour stored an
/// existing relative path absolute but a not-yet-created one relative,
/// where it later resolved against whatever directory a future run used).
fn expand_path(path: &str) -> String {
    if path.is_empty() {
        return path.to_string();
    }
    let expanded = crate::config::expand_tilde(path);
    let candidate = std::path::Path::new(&expanded);
    if candidate.is_absolute() {
        return expanded;
    }
    match std::env::current_dir() {
        Ok(cwd) => cwd.join(candidate).to_string_lossy().to_string(),
        Err(_) => expanded,
    }
}

fn show_config() -> anyhow::Result<()> {
    if crate::config::is_nocfg() {
        println!("--nocfg is active: ignoring configuration files, AI keys, and local DBLP.");
        return Ok(());
    }
    if !Config::exists() && Config::find_local_config_file().is_none() {
        println!("Configuration file does not exist. Run \"dider config init\".");
        return Ok(());
    }
    if !Config::exists() {
        println!("(no global configuration file; showing project-local settings)");
    }
    // Strictly: a malformed file is an error naming it, not a defaults
    // report with exit status 0.
    let config = Config::load_strictly()?;
    let resolved_key = Config::gemini_api_key_resolved();
    let config_file = Config::config_file();
    println!(
        "{}",
        format!(
            "Global Configuration (loaded from {}):",
            crate::fs_utils::format_display_path(&config_file)
        )
        .bold()
    );
    if let Some(ref local_path) = config.local_config_path {
        println!(
            "{}",
            format!(
                "Local Configuration (loaded from {}):",
                crate::fs_utils::format_display_path(local_path)
            )
            .cyan()
            .bold()
        );
    }
    println!();

    if config.local_config_path.is_some() {
        println!(
            "  main_bib: {} [local]",
            crate::fs_utils::format_display_path(&config.main_bib)
        );
        if !config.global_main_bib.is_empty() {
            println!(
                "    (global main_bib: {})",
                crate::fs_utils::format_display_path(&config.global_main_bib)
            );
        }
    } else {
        println!(
            "  main_bib: {}",
            crate::fs_utils::format_display_path(&config.main_bib)
        );
    }
    println!(
        "  shortcuts_bib: {}",
        crate::fs_utils::format_display_path(&config.shortcuts_bib)
    );

    let display_key = if config.gemini_api_key.is_empty() {
        String::new()
    } else {
        "[REDACTED]".yellow().to_string()
    };
    println!("  gemini_api_key: {}", display_key);
    println!("  enable_ai: {}", config.enable_ai);
    println!("  enable_web_search: {}", config.enable_web_search);
    println!("  search_provider: {}", config.search_provider);
    println!("  gemini_model: {}", config.gemini_model);
    println!("  rewrite_keys: {}", config.rewrite_keys);
    println!("  key_style: {}", config.key_style);
    if !config.key_pattern.is_empty() {
        println!("  key_pattern: {}", config.key_pattern);
    }
    println!("  auto_enrich: {}", config.auto_enrich);
    println!("  mark_enriched: {}", config.mark_enriched);
    println!("  enable_cache: {}", config.enable_cache);

    for (k, v) in &config.extra {
        let val_str = if is_secret_key(k) {
            "[REDACTED]".yellow().to_string()
        } else {
            v.to_string()
        };
        println!("  {}: {}", k, val_str);
    }

    print_resolved_key_status(resolved_key, &config);
    Ok(())
}

pub fn is_secret_key(k: &str) -> bool {
    let lower = k.to_lowercase();
    if lower == "key_style"
        || lower == "key-style"
        || lower == "key_pattern"
        || lower == "key-pattern"
        || lower == "rewrite_keys"
        || lower == "rewrite-keys"
    {
        return false;
    }
    lower.contains("key")
        || lower.contains("token")
        || lower.contains("secret")
        || lower.contains("password")
}

pub fn mask_api_key(key: &str) -> String {
    let chars: Vec<char> = key.chars().collect();
    if chars.len() > 8 {
        let first: String = chars[..4].iter().collect();
        let last: String = chars[chars.len() - 4..].iter().collect();
        format!("{first}...{last}")
    } else {
        "***".to_string()
    }
}

fn print_resolved_key_status(resolved_key: Option<String>, config: &Config) {
    println!("\n{}", "Resolved Gemini Key Source:".bold());
    if let Some(key) = resolved_key {
        let masked = mask_api_key(&key);
        // An env var that is set but empty/whitespace does not supply the
        // key (`gemini_api_key_resolved` skips it), so it is not the source.
        let env_supplies_key = ["GEMINI_API_KEY", "GOOGLE_API_KEY"]
            .iter()
            .any(|name| std::env::var(name).is_ok_and(|v| !v.trim().is_empty()));
        let src = if env_supplies_key {
            "environment".to_string()
        } else if !config.gemini_api_key.trim().is_empty() {
            "config.toml".to_string()
        } else {
            let sys_file = Config::system_gemini_key_file();
            if sys_file.exists() {
                sys_file.display().to_string()
            } else {
                "system file".to_string()
            }
        };
        println!(
            "  Active key: {} [from {}] (AI features {})",
            masked.green(),
            src.cyan(),
            "READY".green()
        );
    } else {
        println!(
            "  {}. Run {} for free setup.",
            "No key detected".red(),
            "dider config guide-gemini".cyan()
        );
    }
}

fn set_config(key: &str, value: &str) -> anyhow::Result<()> {
    Config::set(key, value)?;
    println!("Successfully updated {}.", key);
    Ok(())
}

fn set_boolean_config(key: &str, value: &str) -> anyhow::Result<()> {
    // A mistyped boolean is an error, not "false": `ai banana` must not
    // silently disable (or enable) a feature.
    let bool_val = match value.trim().to_lowercase().as_str() {
        "on" | "true" | "1" | "yes" => true,
        "off" | "false" | "0" | "no" => false,
        _ => anyhow::bail!(
            "invalid boolean value '{value}' for {key}: expected on/off, true/false, 1/0, or yes/no"
        ),
    };
    Config::set(key, if bool_val { "true" } else { "false" })?;
    let status = if bool_val {
        "enabled".green()
    } else {
        "disabled".yellow()
    };
    println!("Successfully {} {}.", status, key);
    Ok(())
}

fn show_gemini_guide() {
    println!(
        r"{}

dider uses Google Gemini Flash (e.g. gemini-3.8-flash) for:
  - Resolving unpublished/working titles to archival published papers
  - Semantic disambiguation of minor title discrepancies and typos
  - Synthesizing @string journal and conference abbreviations

{}
  1. Open: {}
  2. Sign in with any Google account.
  3. Click {}.
  4. Copy your key (starts with AIza... or AQ.A...).
  {} Google AI Studio provides 15 requests/minute for FREE at zero cost.

{}
  Run either of the following commands:
    {}
  Or set it as an environment variable in your ~/.bashrc or ~/.zshrc:
    {}
",
        "=== How to Get a Free Google Gemini API Key ==="
            .cyan()
            .bold(),
        "Step 1: Get your free key".bold(),
        "https://aistudio.google.com/app/apikey".underline(),
        "\"Create API Key\"".green().bold(),
        "Note:".yellow(),
        "Step 2: Save your key in dider".bold(),
        "dider config set key <YOUR_COPIED_KEY>".cyan(),
        "export GEMINI_API_KEY=\"<YOUR_COPIED_KEY>\"".cyan()
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_handle_set_unknown_key_is_error() {
        let err = handle_set("bogus-key", "value", false)
            .unwrap_err()
            .to_string();
        assert!(
            err.contains("Unknown configuration key: 'bogus-key'."),
            "{err}"
        );
        assert!(err.contains("Valid keys: main, shortcuts, key"), "{err}");
    }

    #[test]
    fn test_mask_api_key_multibyte() {
        let key = "🔑🔒🚀🌟secret_key_1234🎯";
        let masked = mask_api_key(key);
        assert_eq!(masked, "🔑🔒🚀🌟...234🎯");

        assert_eq!(mask_api_key("short"), "***");
        assert_eq!(mask_api_key("12345678"), "***");
        assert_eq!(mask_api_key("123456789"), "1234...6789");
    }

    #[test]
    fn test_set_boolean_config_auto_enrich_and_mark_enriched() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let temp_dir = tempfile::tempdir().unwrap();
        let _env_guard = crate::config::TestEnvGuard::set("DIDER_CONFIG_DIR", temp_dir.path());

        assert!(set_boolean_config("auto_enrich", "off").is_ok());
        let cfg = Config::load();
        assert!(!cfg.auto_enrich);

        assert!(set_boolean_config("auto_enrich", "on").is_ok());
        let cfg = Config::load();
        assert!(cfg.auto_enrich);

        assert!(set_boolean_config("mark_enriched", "0").is_ok());
        let cfg = Config::load();
        assert!(!cfg.mark_enriched);

        assert!(set_boolean_config("mark_enriched", "true").is_ok());
        let cfg = Config::load();
        assert!(cfg.mark_enriched);
    }

    #[test]
    fn test_is_secret_key_and_masking() {
        assert!(is_secret_key("gemini_api_key"));
        assert!(is_secret_key("API_KEY"));
        assert!(is_secret_key("auth_token"));
        assert!(is_secret_key("client_secret"));
        assert!(is_secret_key("db_password"));

        assert!(!is_secret_key("main_bib"));
        assert!(!is_secret_key("shortcuts_bib"));
        assert!(!is_secret_key("enable_ai"));
        assert!(!is_secret_key("key_style"));
    }

    #[test]
    fn test_handle_set_local_masks_secret_in_output() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let temp_dir = tempfile::tempdir().unwrap();
        let _env_guard = crate::config::TestEnvGuard::set("DIDER_CONFIG_DIR", temp_dir.path());
        let orig_dir = std::env::current_dir().unwrap();
        std::env::set_current_dir(temp_dir.path()).unwrap();

        let result = handle_set("gemini_api_key", "AIzaSyABCDEF123456XYZ", true);
        let _ = std::env::set_current_dir(orig_dir);
        assert!(result.is_ok());

        let local_path = temp_dir
            .path()
            .join(".config")
            .join("dider")
            .join("config.json");
        assert!(local_path.exists());
        let local_cfg = Config::load_local_config(&local_path).unwrap();
        assert_eq!(
            local_cfg.gemini_api_key.as_deref(),
            Some("AIzaSyABCDEF123456XYZ")
        );
        assert!(
            local_cfg.extra.is_empty(),
            "known keys must not land in extra"
        );
    }

    #[test]
    fn test_show_config_redacts_extra_secret_keys() {
        let mut cfg = Config::default();
        cfg.extra.insert(
            "gemini_api_key".to_string(),
            serde_json::Value::String("AIzaSySecret123".to_string()),
        );
        cfg.extra.insert(
            "custom_token".to_string(),
            serde_json::Value::String("token_secret_456".to_string()),
        );
        cfg.extra.insert(
            "project_name".to_string(),
            serde_json::Value::String("my_cool_project".to_string()),
        );

        for (k, v) in &cfg.extra {
            let val_str = if is_secret_key(k) {
                "[REDACTED]".to_string()
            } else {
                v.to_string()
            };
            if k == "gemini_api_key" || k == "custom_token" {
                assert_eq!(val_str, "[REDACTED]");
            } else if k == "project_name" {
                assert!(val_str.contains("my_cool_project"));
            }
        }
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
    fn test_handle_set_invalid_bool_is_error_not_a_flip() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let _nocfg = crate::config::TestNocfgGuard::set(false);
        let global = tempfile::tempdir().unwrap();
        let work = tempfile::tempdir().unwrap();
        let _env = crate::config::TestEnvGuard::set("DIDER_CONFIG_DIR", global.path());
        let _cwd = CwdGuard::enter(work.path());

        assert!(handle_set("ai", "on", false).is_ok());
        for (key, value) in [
            ("ai", "banana"),
            ("ai", "2"),
            ("ai", ""),
            ("rewrite-keys", "truthy"),
        ] {
            let err = handle_set(key, value, false).unwrap_err().to_string();
            assert!(err.contains("invalid boolean"), "{key}={value:?}: {err}");
        }
        let err = handle_set("ai", "banana", true).unwrap_err().to_string();
        assert!(err.contains("invalid boolean"), "{err}");
        assert!(!work.path().join(".config").exists());
        assert_eq!(Config::get("enable_ai").as_deref(), Some("true"));
    }

    #[test]
    fn test_handle_set_relative_paths_resolve_against_cwd() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let _nocfg = crate::config::TestNocfgGuard::set(false);
        let global = tempfile::tempdir().unwrap();
        let work = tempfile::tempdir().unwrap();
        let sub = work.path().join("sub");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(work.path().join("file.bib"), "@misc{k, title={T}}\n").unwrap();
        let _env = crate::config::TestEnvGuard::set("DIDER_CONFIG_DIR", global.path());
        let _cwd = CwdGuard::enter(&sub);
        let cwd = std::env::current_dir().unwrap();

        // Existing relative file and not-yet-existing one resolve alike:
        // both absolute against the cwd, neither canonicalized away.
        assert!(handle_set("main", "../file.bib", false).is_ok());
        assert_eq!(
            Config::get("main_bib"),
            Some(cwd.join("../file.bib").to_string_lossy().to_string())
        );
        assert!(handle_set("main", "new/bib.bib", false).is_ok());
        assert_eq!(
            Config::get("main_bib"),
            Some(cwd.join("new/bib.bib").to_string_lossy().to_string())
        );
        // Spaces and unicode survive.
        assert!(handle_set("main", "my bibs/ünï.bib", false).is_ok());
        assert_eq!(
            Config::get("main_bib"),
            Some(cwd.join("my bibs/ünï.bib").to_string_lossy().to_string())
        );
        // Tilde expands even when the target does not exist.
        assert!(handle_set("main", "~/papers/x.bib", false).is_ok());
        assert_eq!(
            Config::get("main_bib"),
            Some(
                dirs::home_dir()
                    .unwrap()
                    .join("papers/x.bib")
                    .to_string_lossy()
                    .to_string()
            )
        );
        // Empty clears (documented for main).
        assert!(handle_set("main", "", false).is_ok());
        assert_eq!(Config::get("main_bib").as_deref(), Some(""));
    }

    #[test]
    #[cfg(unix)]
    fn test_handle_set_relative_through_symlink_dir_not_canonicalized() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let _nocfg = crate::config::TestNocfgGuard::set(false);
        let global = tempfile::tempdir().unwrap();
        let work = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(work.path().join("real")).unwrap();
        std::os::unix::fs::symlink(work.path().join("real"), work.path().join("link")).unwrap();
        let _env = crate::config::TestEnvGuard::set("DIDER_CONFIG_DIR", global.path());
        let _cwd = CwdGuard::enter(work.path());
        let cwd = std::env::current_dir().unwrap();

        assert!(handle_set("main", "link/x.bib", false).is_ok());
        assert_eq!(
            Config::get("main_bib"),
            Some(cwd.join("link/x.bib").to_string_lossy().to_string())
        );
    }

    #[test]
    fn test_show_config_malformed_file_is_error() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let _nocfg = crate::config::TestNocfgGuard::set(false);
        let global = tempfile::tempdir().unwrap();
        let work = tempfile::tempdir().unwrap();
        let _env = crate::config::TestEnvGuard::set("DIDER_CONFIG_DIR", global.path());
        let _cwd = CwdGuard::enter(work.path());
        std::fs::write(
            global.path().join("config.toml"),
            "main_bib = \"/x.bib\"\nenable_ai = true\nkey_style = [oops\n",
        )
        .unwrap();
        let err = show_config().unwrap_err().to_string();
        assert!(err.contains("config.toml"), "{err}");
        assert!(err.contains("line 3"), "{err}");

        std::fs::write(global.path().join("config.toml"), "key_style = \"specs\"\n").unwrap();
        assert!(show_config().is_ok());
    }

    #[test]
    #[ignore = "design question: --nocfg help lists config, AI keys, and local DBLP, but not the query cache; should `config cache clean/stats` ignore DIDER_CACHE_PATH and refuse under --nocfg (like dblp remove), or is explicit cache management exempt? Currently it operates on the env-named cache."]
    fn design_question_cache_clean_under_nocfg_is_refused() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let _nocfg = crate::config::TestNocfgGuard::set(true);
        let temp = tempfile::tempdir().unwrap();
        let db_path = temp.path().join("cache.db");
        {
            let cache = crate::http_cache::HttpCache::open_at(db_path.clone()).unwrap();
            cache
                .set("https://example.com/x", "test", 200, b"body")
                .unwrap();
        }
        let _env = crate::config::TestEnvGuard::set("DIDER_CACHE_PATH", &db_path);
        let err = handle_cache(CacheAction::Clean).unwrap_err().to_string();
        assert!(err.contains("--nocfg"), "{err}");
        let cache = crate::http_cache::HttpCache::open_existing_default()
            .unwrap()
            .unwrap();
        assert_eq!(cache.stats().unwrap().total_entries, 1);
    }
}
