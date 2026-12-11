//! Adversarial configuration tests: layer precedence, env overrides,
//! `--nocfg`, malformed/unreadable/symlinked files, set/get round trips,
//! and concurrent writers. Tests that touch env vars, the working
//! directory, or the nocfg flag hold `TEST_ENV_MUTEX` and use the guards.

use super::*;
use std::fs;
use std::path::{Path, PathBuf};

/// Changes the process working directory for the guard's lifetime.
struct CwdGuard(PathBuf);

impl CwdGuard {
    fn enter(dir: &Path) -> Self {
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

fn write(path: &Path, content: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}

fn effective_from(global_text: &str, project: &Path) -> anyhow::Result<Config> {
    let mut config: Config = toml::from_str(global_text).unwrap();
    config.global_main_bib = config.main_bib.clone();
    config.apply_local_or_discovered_layer_in(Some(project))?;
    Ok(config)
}

#[test]
fn test_env_config_dir_trim_tilde_spaces_and_unicode() {
    let _lock = TEST_ENV_MUTEX.blocking_lock();
    let _nocfg = TestNocfgGuard::set(false);
    let temp = tempfile::tempdir().unwrap();
    // Internal spaces and unicode in a directory name are preserved.
    let fancy = temp.path().join("sp ace-ünïcödé");
    fs::create_dir_all(&fancy).unwrap();
    {
        let _env = TestEnvGuard::set("DIDER_CONFIG_DIR", &fancy);
        assert_eq!(Config::config_dir(), fancy);
    }
    {
        // Surrounding whitespace is not part of the name (as for the cache).
        let padded = format!("  {}  ", fancy.display());
        let _env = TestEnvGuard::set("DIDER_CONFIG_DIR", padded.as_str());
        assert_eq!(Config::config_dir(), fancy);
    }
    {
        let _env = TestEnvGuard::set("DIDER_CONFIG_DIR", "~/dider-cfgprobe");
        assert_eq!(
            Config::config_dir(),
            dirs::home_dir().unwrap().join("dider-cfgprobe")
        );
    }
    // Empty and whitespace-only values mean "unset" (the test fallback).
    let fallback = std::env::temp_dir().join("dider-tests-without-config");
    for value in ["", "   "] {
        let _env = TestEnvGuard::set("DIDER_CONFIG_DIR", value);
        assert_eq!(Config::config_dir(), fallback, "{value:?}");
    }
}

#[test]
fn test_env_gemini_key_precedence_both_directions() {
    let _lock = TEST_ENV_MUTEX.blocking_lock();
    let _nocfg = TestNocfgGuard::set(false);
    let global = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    let project = tempfile::tempdir().unwrap();
    let _cwd = CwdGuard::enter(project.path());
    let _cfg = TestEnvGuard::set("DIDER_CONFIG_DIR", global.path());
    let _home = TestEnvGuard::set("HOME", home.path());
    let _gemini = TestEnvGuard::set("GEMINI_API_KEY", "");
    let _google = TestEnvGuard::set("GOOGLE_API_KEY", "");
    let global_file = global.path().join("config.toml");
    let set_global = |text: &str| fs::write(&global_file, text).unwrap();

    // Config file beats a system key file under the (fake) home.
    let system_key = home
        .path()
        .join(".config")
        .join("auth")
        .join("gemini_api_key");
    write(&system_key, "system-key-1234\n");
    set_global("gemini_api_key = \"config-key-9999\"\n");
    assert_eq!(
        Config::gemini_api_key_resolved().as_deref(),
        Some("config-key-9999")
    );
    // Empty config key falls through to the system file.
    set_global("gemini_api_key = \"\"\n");
    assert_eq!(
        Config::gemini_api_key_resolved().as_deref(),
        Some("system-key-1234")
    );
    // GOOGLE_API_KEY beats config and system; whitespace is trimmed.
    let _google = TestEnvGuard::set("GOOGLE_API_KEY", "  google-env-key  ");
    assert_eq!(
        Config::gemini_api_key_resolved().as_deref(),
        Some("google-env-key")
    );
    // GEMINI_API_KEY beats GOOGLE_API_KEY.
    let _gemini = TestEnvGuard::set("GEMINI_API_KEY", "gemini-env-key");
    assert_eq!(
        Config::gemini_api_key_resolved().as_deref(),
        Some("gemini-env-key")
    );
    // A whitespace-only GEMINI_API_KEY is ignored, not an empty key.
    let _gemini_ws = TestEnvGuard::set("GEMINI_API_KEY", "   ");
    assert_eq!(
        Config::gemini_api_key_resolved().as_deref(),
        Some("google-env-key")
    );
}

#[test]
fn test_nocfg_ignores_every_layer_but_keeps_single_bib_discovery() {
    let _lock = TEST_ENV_MUTEX.blocking_lock();
    let global = tempfile::tempdir().unwrap();
    let project = tempfile::tempdir().unwrap();
    write(
        &global.path().join("config.toml"),
        "main_bib = \"/global.bib\"\nshortcuts_bib = \"/global-s.bib\"\n\
         gemini_api_key = \"config-key\"\nenable_ai = true\nenable_cache = true\n\
         enable_web_search = false\nkey_style = \"alpha\"\nauto_enrich = false\n",
    );
    write(
        &project.path().join(".config/dider/config.json"),
        "{\"main_bib\":\"local.bib\",\"key_style\":\"bbt\"}",
    );
    write(&project.path().join("only.bib"), "@misc{k, title={T}}\n");
    let _cfg = TestEnvGuard::set("DIDER_CONFIG_DIR", global.path());
    let _gemini = TestEnvGuard::set("GEMINI_API_KEY", "env-gemini-key");
    let _google = TestEnvGuard::set("GOOGLE_API_KEY", "env-google-key");
    let _cwd = CwdGuard::enter(project.path());
    let _nocfg = TestNocfgGuard::set(true);

    assert!(!Config::exists());
    assert!(Config::find_local_config_file().is_none());
    assert_eq!(Config::gemini_api_key_resolved(), None);
    assert!(!Config::ai_enabled());

    let config = Config::load_strictly().unwrap();
    // Defaults, not any configured layer -- except the single-.bib
    // discovery in the current directory, which --nocfg keeps.
    assert_eq!(
        config.main_bib,
        project.path().join("only.bib").to_string_lossy()
    );
    assert!(config.shortcuts_bib.is_empty());
    assert!(config.gemini_api_key.is_empty());
    assert!(!config.enable_ai);
    assert!(!config.enable_cache);
    assert_eq!(config.key_style, "specs");
    assert!(config.auto_enrich);
    assert!(config.local_config_path.is_none());

    let err = format!("{:#}", Config::set("key_style", "alpha").unwrap_err());
    assert!(err.contains("--nocfg"), "{err}");
    let err = format!(
        "{:#}",
        Config::set_local("key_style", "alpha", project.path()).unwrap_err()
    );
    assert!(err.contains("--nocfg"), "{err}");
    let err = format!("{:#}", Config::default().save().unwrap_err());
    assert!(err.contains("--nocfg"), "{err}");
    // --nocfg also wins over an enabled cache in the ignored config.
    let policy = crate::transport::RequestPolicy::default();
    assert!(policy.no_cache);
    assert!(!policy.allow_ai);
}

#[test]
fn test_without_nocfg_env_and_layers_apply() {
    let _lock = TEST_ENV_MUTEX.blocking_lock();
    let _nocfg = TestNocfgGuard::set(false);
    let global = tempfile::tempdir().unwrap();
    let project = tempfile::tempdir().unwrap();
    write(
        &global.path().join("config.toml"),
        "main_bib = \"/global.bib\"\ngemini_api_key = \"config-key\"\nenable_cache = true\n",
    );
    write(
        &project.path().join(".config/dider/config.json"),
        "{\"main_bib\":\"local.bib\"}",
    );
    let _cfg = TestEnvGuard::set("DIDER_CONFIG_DIR", global.path());
    let _gemini = TestEnvGuard::set("GEMINI_API_KEY", "");
    let _google = TestEnvGuard::set("GOOGLE_API_KEY", "");
    let _cwd = CwdGuard::enter(project.path());

    let config = Config::load_strictly().unwrap();
    assert_eq!(
        config.main_bib,
        project.path().join("local.bib").to_string_lossy()
    );
    assert_eq!(config.global_main_bib, "/global.bib");
    assert!(config.enable_cache);
    assert!(!crate::transport::RequestPolicy::default().no_cache);
    assert_eq!(
        Config::gemini_api_key_resolved().as_deref(),
        Some("config-key")
    );
}

#[test]
fn test_precedence_local_over_global_and_global_main_preserved() {
    let _lock = TEST_ENV_MUTEX.blocking_lock();
    let _nocfg = TestNocfgGuard::set(false);
    let project = tempfile::tempdir().unwrap();
    fs::create_dir_all(project.path().join("chapters/intro")).unwrap();
    write(
        &project.path().join(".config/dider/config.json"),
        "{\"main_bib\":\"rel.bib\",\"shortcuts_bib\":\"sub/s.bib\",\
         \"key_style\":\"bbt\",\"enable_ai\":true}",
    );
    // Walking up from a subdirectory finds the project layer.
    let config = effective_from(
        "main_bib = \"/global.bib\"\nshortcuts_bib = \"/global-s.bib\"\n\
         key_style = \"specs\"\nenable_ai = false\n",
        &project.path().join("chapters/intro"),
    )
    .unwrap();
    assert_eq!(
        config.main_bib,
        project.path().join("rel.bib").to_string_lossy()
    );
    assert_eq!(
        config.shortcuts_bib,
        project.path().join("sub/s.bib").to_string_lossy()
    );
    assert_eq!(config.key_style, "bbt");
    assert!(config.enable_ai);
    assert_eq!(config.global_main_bib, "/global.bib");
    assert!(config.local_config_path.is_some());
}

#[test]
fn test_precedence_global_main_used_when_local_lacks_main() {
    let _lock = TEST_ENV_MUTEX.blocking_lock();
    let _nocfg = TestNocfgGuard::set(false);
    let project = tempfile::tempdir().unwrap();
    write(
        &project.path().join(".config/dider/config.json"),
        "{\"key_style\":\"bbt\"}",
    );
    let config = effective_from("main_bib = \"/global.bib\"\n", project.path()).unwrap();
    assert_eq!(config.main_bib, "/global.bib");
    assert_eq!(config.key_style, "bbt");
}

#[test]
fn test_precedence_single_bib_only_when_main_unset() {
    let _lock = TEST_ENV_MUTEX.blocking_lock();
    let _nocfg = TestNocfgGuard::set(false);
    let project = tempfile::tempdir().unwrap();
    write(&project.path().join("one.bib"), "@misc{k, title={T}}\n");
    // A configured global main beats the lone .bib in the directory.
    let config = effective_from("main_bib = \"/global.bib\"\n", project.path()).unwrap();
    assert_eq!(config.main_bib, "/global.bib");
    // With no configured main at all, the single .bib is discovered.
    let config = effective_from("", project.path()).unwrap();
    assert_eq!(
        config.main_bib,
        project.path().join("one.bib").to_string_lossy()
    );
    // Two .bib files: no discovery.
    write(&project.path().join("two.bib"), "@misc{j, title={T}}\n");
    let config = effective_from("", project.path()).unwrap();
    assert!(config.main_bib.is_empty());
}

#[test]
fn test_configured_source_bib_global_over_local_then_fallback() {
    let _lock = TEST_ENV_MUTEX.blocking_lock();
    let _nocfg = TestNocfgGuard::set(false);
    let global = tempfile::tempdir().unwrap();
    let project = tempfile::tempdir().unwrap();
    let _cfg = TestEnvGuard::set("DIDER_CONFIG_DIR", global.path());
    let _cwd = CwdGuard::enter(project.path());
    write(
        &project.path().join(".config/dider/config.json"),
        "{\"main_bib\":\"local.bib\"}",
    );
    write(
        &global.path().join("config.toml"),
        "main_bib = \"/global.bib\"\n",
    );
    // Effective main (most commands): the local one.
    assert_eq!(
        Config::get("main_bib").as_deref(),
        Some(project.path().join("local.bib").to_str().unwrap())
    );
    assert_eq!(
        Config::get("global_main_bib").as_deref(),
        Some("/global.bib")
    );
    // `latex extract`/`check` fallback: the global one wins.
    assert_eq!(
        crate::commands::extract::configured_source_bib(),
        "/global.bib"
    );
    // Without a global main, the project one is the fallback.
    write(
        &global.path().join("config.toml"),
        "key_style = \"specs\"\n",
    );
    assert_eq!(
        crate::commands::extract::configured_source_bib(),
        project.path().join("local.bib").to_string_lossy()
    );
}

#[test]
fn test_discovery_candidate_order_and_git_boundary() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let root = tempfile::tempdir().unwrap();
    let project = root.path().join("proj");
    let inner = project.join("a/b");
    fs::create_dir_all(&inner).unwrap();
    // Both files in .config/dider: JSON is discovered first locally.
    write(&project.join(".config/dider/config.json"), "{}");
    write(&project.join(".config/dider/config.toml"), "");
    assert_eq!(
        Config::find_local_config_file_from(&inner),
        Some(project.join(".config/dider/config.json"))
    );
    // TOML alone is found.
    fs::remove_file(project.join(".config/dider/config.json")).unwrap();
    assert_eq!(
        Config::find_local_config_file_from(&inner),
        Some(project.join(".config/dider/config.toml"))
    );
    // .dider/ alone is found, JSON before TOML there too.
    fs::remove_file(project.join(".config/dider/config.toml")).unwrap();
    write(&project.join(".dider/config.toml"), "");
    write(&project.join(".dider/config.json"), "{}");
    assert_eq!(
        Config::find_local_config_file_from(&inner),
        Some(project.join(".dider/config.json"))
    );

    // The walk stops at a .git boundary: a config above the repo root
    // must not leak into the project.
    let outer = tempfile::tempdir().unwrap();
    let repo = outer.path().join("repo");
    let deep = repo.join("src/deep");
    fs::create_dir_all(&deep).unwrap();
    fs::create_dir_all(repo.join(".git")).unwrap();
    write(&outer.path().join(".config/dider/config.json"), "{}");
    assert_eq!(Config::find_local_config_file_from(&deep), None);
    write(&repo.join(".dider/config.json"), "{}");
    assert_eq!(
        Config::find_local_config_file_from(&deep),
        Some(repo.join(".dider/config.json"))
    );
}

#[test]
fn test_local_toml_in_dider_dir_resolves_from_project_root() {
    let _lock = TEST_ENV_MUTEX.blocking_lock();
    let _nocfg = TestNocfgGuard::set(false);
    let project = tempfile::tempdir().unwrap();
    write(
        &project.path().join(".dider/config.toml"),
        "main_bib = \"refs.bib\"\nshortcuts_bib = \"../shared/s.bib\"\n",
    );
    let config = effective_from("", project.path()).unwrap();
    assert_eq!(
        config.main_bib,
        project.path().join("refs.bib").to_string_lossy()
    );
    assert_eq!(
        config.shortcuts_bib,
        project.path().join("../shared/s.bib").to_string_lossy()
    );
    assert_eq!(
        config.local_config_path,
        Some(project.path().join(".dider/config.toml"))
    );
}
#[test]
fn test_global_set_get_round_trip_every_key() {
    let _lock = TEST_ENV_MUTEX.blocking_lock();
    let _nocfg = TestNocfgGuard::set(false);
    let global = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let _cfg = TestEnvGuard::set("DIDER_CONFIG_DIR", global.path());
    let _cwd = CwdGuard::enter(work.path());

    for (key, value, expected) in [
        ("main_bib", "/abs/main.bib", "/abs/main.bib"),
        ("shortcuts_bib", "/abs/s.bib", "/abs/s.bib"),
        ("gemini_api_key", "AIza-test-key", "AIza-test-key"),
        ("enable_ai", "false", "false"),
        ("enable_web_search", "no", "false"),
        ("search_provider", "Serper", "serper"),
        ("gemini_model", "gemini-2.0_x.y", "gemini-2.0_x.y"),
        ("rewrite_keys", "yes", "true"),
        ("key_style", "bbt", "bbt"),
        ("key_pattern", "%-5.1n-%2d", "%-5.1n-%2d"),
        ("auto_enrich", "0", "false"),
        ("mark_enriched", "off", "false"),
        ("enable_cache", "on", "true"),
    ] {
        Config::set(key, value).unwrap();
        assert_eq!(Config::get(key).as_deref(), Some(expected), "{key}");
    }
    // Persisted, not just in memory.
    let loaded = Config::load_global_strictly().unwrap();
    assert_eq!(loaded.main_bib, "/abs/main.bib");
    assert_eq!(loaded.search_provider, "serper");
    assert!(loaded.rewrite_keys && loaded.enable_cache);
    assert!(!loaded.auto_enrich && !loaded.mark_enriched && !loaded.enable_ai);

    // Empty clears the documented string keys.
    Config::set("main_bib", "").unwrap();
    assert_eq!(Config::get("main_bib").as_deref(), Some(""));
    Config::set("gemini_api_key", "").unwrap();
    assert_eq!(Config::get("gemini_api_key").as_deref(), Some(""));
    Config::set("key_pattern", "").unwrap();
    assert_eq!(Config::get("key_pattern").as_deref(), Some(""));
}

#[test]
fn test_global_set_aliases_share_the_canonical_field() {
    let _lock = TEST_ENV_MUTEX.blocking_lock();
    let _nocfg = TestNocfgGuard::set(false);
    let global = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let _cfg = TestEnvGuard::set("DIDER_CONFIG_DIR", global.path());
    let _cwd = CwdGuard::enter(work.path());

    Config::set("main", "/alias/main.bib").unwrap();
    assert_eq!(Config::get("main_bib").as_deref(), Some("/alias/main.bib"));
    assert_eq!(Config::get("main").as_deref(), Some("/alias/main.bib"));
    Config::set("ai", "off").unwrap();
    assert_eq!(Config::get("enable_ai").as_deref(), Some("false"));
    Config::set("key", "alias-secret-key").unwrap();
    assert_eq!(
        Config::get("gemini_api_key").as_deref(),
        Some("alias-secret-key")
    );
    Config::set("shortcuts", "/alias/s.bib").unwrap();
    assert_eq!(
        Config::get("shortcuts_bib").as_deref(),
        Some("/alias/s.bib")
    );
    Config::set("web-search", "off").unwrap();
    assert_eq!(Config::get("enable_web_search").as_deref(), Some("false"));
    Config::set("cache", "on").unwrap();
    assert_eq!(Config::get("enable_cache").as_deref(), Some("true"));
    // None of the aliases landed in the extras map.
    assert!(Config::load_global_strictly().unwrap().extra.is_empty());
}

#[test]
fn test_global_set_invalid_values_leave_file_unchanged() {
    let _lock = TEST_ENV_MUTEX.blocking_lock();
    let _nocfg = TestNocfgGuard::set(false);
    let global = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let _cfg = TestEnvGuard::set("DIDER_CONFIG_DIR", global.path());
    let _cwd = CwdGuard::enter(work.path());
    let file = global.path().join("config.toml");
    write(&file, "enable_ai = true\nkey_style = \"specs\"\n");
    let before = fs::read(&file).unwrap();

    for (key, value, needle) in [
        ("enable_ai", "banana", "invalid boolean"),
        ("enable_ai", "2", "invalid boolean"),
        ("enable_ai", "", "invalid boolean"),
        ("rewrite_keys", "-1", "invalid boolean"),
        ("auto_enrich", "truthy", "invalid boolean"),
        ("search_provider", "bogus", "invalid search_provider"),
        ("search_provider", "", "invalid search_provider"),
        ("gemini_model", "a/b", "invalid gemini_model"),
        ("gemini_model", "", "invalid gemini_model"),
    ] {
        let err = format!("{:#}", Config::set(key, value).unwrap_err());
        assert!(err.contains(needle), "{key}={value:?}: {err}");
        assert_eq!(fs::read(&file).unwrap(), before, "{key}={value:?} wrote");
    }
    assert_eq!(Config::get("enable_ai").as_deref(), Some("true"));
}

#[test]
fn test_global_set_does_not_pollute_global_from_local() {
    let _lock = TEST_ENV_MUTEX.blocking_lock();
    let _nocfg = TestNocfgGuard::set(false);
    let global = tempfile::tempdir().unwrap();
    let project = tempfile::tempdir().unwrap();
    let _cfg = TestEnvGuard::set("DIDER_CONFIG_DIR", global.path());
    let _cwd = CwdGuard::enter(project.path());
    write(
        &global.path().join("config.toml"),
        "main_bib = \"/global.bib\"\nkey_style = \"specs\"\nsearch_provider = \"duckduckgo\"\n",
    );
    write(
        &project.path().join(".config/dider/config.json"),
        "{\"main_bib\":\"local.bib\",\"key_style\":\"bbt\",\"local_only_extra\":\"zzz\"}",
    );

    Config::set("search_provider", "brave").unwrap();

    let saved = Config::load_global_strictly().unwrap();
    assert_eq!(saved.main_bib, "/global.bib");
    assert_eq!(saved.key_style, "specs");
    assert_eq!(saved.search_provider, "brave");
    assert!(!saved.extra.contains_key("local_only_extra"));
    // Reading still layers local over global.
    let effective = Config::load_strictly().unwrap();
    assert_eq!(effective.key_style, "bbt");
    assert_eq!(
        effective.main_bib,
        project.path().join("local.bib").to_string_lossy()
    );
}

#[test]
fn test_global_set_preserves_comments_unrelated_keys_and_escapes() {
    let _lock = TEST_ENV_MUTEX.blocking_lock();
    let _nocfg = TestNocfgGuard::set(false);
    let global = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let _cfg = TestEnvGuard::set("DIDER_CONFIG_DIR", global.path());
    let _cwd = CwdGuard::enter(work.path());
    let file = global.path().join("config.toml");
    write(
        &file,
        "# top comment\nmain_bib = \"/global.bib\" # trailing comment\n\
         custom_number = 42\ncustom_root = \"/keep/me\"\n\n\
         # key comment\nkey_style = \"specs\"\n",
    );

    Config::set("key_style", "alpha").unwrap();
    let text = fs::read_to_string(&file).unwrap();
    assert!(text.contains("# top comment"), "{text}");
    assert!(text.contains("# trailing comment"), "{text}");
    assert!(text.contains("# key comment"), "{text}");
    assert!(text.contains("custom_number = 42"), "{text}");
    assert!(text.contains("custom_root = \"/keep/me\""), "{text}");
    assert!(text.contains("key_style = \"alpha\""), "{text}");

    // A value with spaces, unicode, and a `#` round-trips through the
    // text edit without the `#` becoming a comment.
    Config::set("main_bib", "/tmp/my bibs/ünïcödé/maîson #1.bib").unwrap();
    assert_eq!(
        Config::get("main_bib").as_deref(),
        Some("/tmp/my bibs/ünïcödé/maîson #1.bib")
    );
    // Quotes and backslashes in a string value are escaped.
    Config::set("key_pattern", "a\"b\\c[d]").unwrap();
    assert_eq!(Config::get("key_pattern").as_deref(), Some("a\"b\\c[d]"));
    // Inserting an absent key preserves the comments too.
    Config::set("rewrite_keys", "on").unwrap();
    let text = fs::read_to_string(&file).unwrap();
    assert!(text.contains("# top comment"), "{text}");
    assert!(text.contains("rewrite_keys = true"), "{text}");
    let loaded = Config::load_global_strictly().unwrap();
    assert_eq!(
        loaded.extra.get("custom_number"),
        Some(&serde_json::json!(42))
    );
    assert_eq!(
        loaded.extra.get("custom_root"),
        Some(&serde_json::json!("/keep/me"))
    );
}
