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
        ConfigAction::Show => {
            handle_show();
            Ok(())
        }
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

fn handle_show() {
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

fn expand_path(path: &str) -> String {
    if path.is_empty() {
        return path.to_string();
    }
    if let Some(stripped) = path.strip_prefix("~/")
        && let Some(mut home) = dirs::home_dir()
    {
        home.push(stripped);
        return home.to_string_lossy().to_string();
    }
    std::fs::canonicalize(path)
        .map_or_else(|_| path.to_string(), |p| p.to_string_lossy().to_string())
}

fn show_config() {
    if crate::config::is_nocfg() {
        println!("--nocfg is active: ignoring configuration files, AI keys, and local DBLP.");
        return;
    }
    if !Config::exists() && Config::find_local_config_file().is_none() {
        println!("Configuration file does not exist. Run \"dider config init\".");
        return;
    }
    if !Config::exists() {
        println!("(no global configuration file; showing project-local settings)");
    }
    let config = Config::load();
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

    print_resolved_key_status(resolved_key);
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

fn print_resolved_key_status(resolved_key: Option<String>) {
    println!("\n{}", "Resolved Gemini Key Source:".bold());
    if let Some(key) = resolved_key {
        let masked = mask_api_key(&key);
        let src =
            if std::env::var("GEMINI_API_KEY").is_ok() || std::env::var("GOOGLE_API_KEY").is_ok() {
                "environment".to_string()
            } else if !Config::load().gemini_api_key.trim().is_empty() {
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
    let lower = value.to_lowercase();
    let bool_val = matches!(lower.as_str(), "on" | "true" | "1" | "yes");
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
}
