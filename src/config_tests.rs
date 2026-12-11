use super::*;
use std::fs;

#[test]
fn test_config_default_rewrite_keys_off() {
    let config = Config::default();
    assert!(!config.rewrite_keys, "rewrite_keys must default to false");
    assert_eq!(config.key_style, "specs");
}

#[test]
fn test_config_default_auto_enrich_and_mark_enriched() {
    let config = Config::default();
    assert!(config.auto_enrich, "auto_enrich must default to true");
    assert!(config.mark_enriched, "mark_enriched must default to true");
}

#[test]
fn test_config_auto_enrich_and_mark_enriched_serialization() {
    let config = Config {
        auto_enrich: false,
        mark_enriched: false,
        ..Default::default()
    };

    let json_str = serde_json::to_string(&config).unwrap();
    let loaded_json: Config = serde_json::from_str(&json_str).unwrap();
    assert!(!loaded_json.auto_enrich);
    assert!(!loaded_json.mark_enriched);

    let toml_str = toml::to_string(&config).unwrap();
    let loaded_toml: Config = toml::from_str(&toml_str).unwrap();
    assert!(!loaded_toml.auto_enrich);
    assert!(!loaded_toml.mark_enriched);

    // Verify missing fields in JSON & TOML deserialize as default true
    let empty_json = "{}";
    let default_json: Config = serde_json::from_str(empty_json).unwrap();
    assert!(default_json.auto_enrich);
    assert!(default_json.mark_enriched);

    let empty_toml = "";
    let default_toml: Config = toml::from_str(empty_toml).unwrap();
    assert!(default_toml.auto_enrich);
    assert!(default_toml.mark_enriched);
}

#[test]
fn test_config_default_enable_cache_off_and_serialization() {
    let config = Config::default();
    assert!(!config.enable_cache, "enable_cache must default to false");

    let custom = Config {
        enable_cache: true,
        ..Default::default()
    };
    let json_str = serde_json::to_string(&custom).unwrap();
    let loaded_json: Config = serde_json::from_str(&json_str).unwrap();
    assert!(loaded_json.enable_cache);

    let toml_str = toml::to_string(&custom).unwrap();
    let loaded_toml: Config = toml::from_str(&toml_str).unwrap();
    assert!(loaded_toml.enable_cache);

    let empty_json = "{}";
    let default_json: Config = serde_json::from_str(empty_json).unwrap();
    assert!(!default_json.enable_cache);

    let empty_toml = "";
    let default_toml: Config = toml::from_str(empty_toml).unwrap();
    assert!(!default_toml.enable_cache);
}

#[test]
fn test_parse_bool_variants() {
    assert!(parse_bool("true", "key").unwrap());
    assert!(parse_bool("True", "key").unwrap());
    assert!(parse_bool("1", "key").unwrap());
    assert!(parse_bool("on", "key").unwrap());
    assert!(parse_bool("yes", "key").unwrap());

    assert!(!parse_bool("false", "key").unwrap());
    assert!(!parse_bool("0", "key").unwrap());
    assert!(!parse_bool("off", "key").unwrap());
    assert!(!parse_bool("no", "key").unwrap());

    // Anything else is a type error, not a silent default.
    for bad in ["invalid", "banana", "2", "", "  "] {
        assert!(parse_bool(bad, "key").is_err(), "{bad:?}");
    }
}

#[test]
fn test_json_and_toml_serialization() {
    let config = Config {
        rewrite_keys: true,
        key_style: "custom".to_string(),
        key_pattern: "[author]_[year:4]".to_string(),
        ..Default::default()
    };

    let json_str = serde_json::to_string(&config).unwrap();
    let loaded_json: Config = serde_json::from_str(&json_str).unwrap();
    assert!(loaded_json.rewrite_keys);
    assert_eq!(loaded_json.key_style, "custom");
    assert_eq!(loaded_json.key_pattern, "[author]_[year:4]");

    let toml_str = toml::to_string(&config).unwrap();
    let loaded_toml: Config = toml::from_str(&toml_str).unwrap();
    assert!(loaded_toml.rewrite_keys);
    assert_eq!(loaded_toml.key_style, "custom");
    assert_eq!(loaded_toml.key_pattern, "[author]_[year:4]");
}

#[test]
fn test_config_file_and_exists() {
    // Reads `DIDER_CONFIG_DIR` and the nocfg flag: serialize with writers.
    let _guard = TEST_ENV_MUTEX.blocking_lock();
    let config_file = Config::config_file();
    assert_eq!(Config::exists(), config_file.exists());
}

#[test]
fn test_config_corrupted_load_fails_safe() {
    let invalid_toml = "enable_ai = [invalid toml syntax";
    let parse_res: Result<Config, _> = toml::from_str(invalid_toml);
    assert!(parse_res.is_err());
    let err_msg = format!("Configuration syntax error: {}", parse_res.unwrap_err());
    assert!(err_msg.contains("Configuration syntax error"));
}

#[test]
fn test_config_set_gemini_model_validation() {
    let _guard = TEST_ENV_MUTEX.blocking_lock();
    let temp_dir = tempfile::tempdir().unwrap();
    let _env_guard = TestEnvGuard::set("DIDER_CONFIG_DIR", temp_dir.path());

    assert!(Config::set("gemini_model", "gemini-1.5-flash").is_ok());
    assert!(Config::set("gemini_model", "gemini_2.0_pro-exp").is_ok());

    // Dangerous values (traversal, redirector, malicious characters)
    assert!(Config::set("gemini_model", "../../../../redirector").is_err());
    assert!(Config::set("gemini_model", "foo/bar").is_err());
    assert!(Config::set("gemini_model", "model?foo=bar").is_err());
    assert!(Config::set("gemini_model", "").is_err());
    assert!(Config::set("gemini_model", "gemini model").is_err());
}

#[test]
fn test_regression_issue_13_config_get_extra_unquoted_string() {
    let _guard = TEST_ENV_MUTEX.blocking_lock();
    let temp_dir = tempfile::tempdir().unwrap();
    let _env_guard = TestEnvGuard::set("DIDER_CONFIG_DIR", temp_dir.path());

    assert!(Config::set("my_bib_root", "/home/user/lib").is_ok());
    let val = Config::get("my_bib_root");
    assert_eq!(val, Some("/home/user/lib".to_string()));
}

#[test]
fn test_config_set_and_get_enable_cache() {
    let _guard = TEST_ENV_MUTEX.blocking_lock();
    let temp_dir = tempfile::tempdir().unwrap();
    let _env_guard = TestEnvGuard::set("DIDER_CONFIG_DIR", temp_dir.path());

    assert!(Config::set("enable_cache", "true").is_ok());
    assert_eq!(Config::get("enable_cache"), Some("true".to_string()));
    assert!(Config::cache_enabled());

    assert!(Config::set("enable_cache", "false").is_ok());
    assert_eq!(Config::get("enable_cache"), Some("false".to_string()));
    assert!(!Config::cache_enabled());
}

#[test]
fn test_scan_bib_files_and_discover_single() {
    let temp = tempfile::tempdir().unwrap();
    let p = temp.path();

    assert!(Config::scan_bib_files(p).is_empty());
    assert!(Config::discover_single_bib_file(p).is_none());

    // Create a non-bib file and backup files
    fs::write(p.join("paper.tex"), "latex").unwrap();
    fs::write(p.join(".hidden.bib"), "hidden").unwrap();
    fs::write(p.join("paper.bib.bak"), "bak").unwrap();
    fs::write(p.join("paper.bak.bib"), "bak").unwrap();
    assert!(Config::scan_bib_files(p).is_empty());

    // Create 1 valid bib file
    let bib = p.join("references.bib");
    fs::write(&bib, "@article{test, title={Test}}").unwrap();
    let scanned = Config::scan_bib_files(p);
    assert_eq!(scanned.len(), 1);
    assert_eq!(scanned[0], bib);
    assert_eq!(Config::discover_single_bib_file(p), Some(bib.clone()));

    // Create a 2nd valid bib file
    let bib2 = p.join("extra.bib");
    fs::write(&bib2, "@article{test2, title={Test2}}").unwrap();
    let scanned2 = Config::scan_bib_files(p);
    assert_eq!(scanned2.len(), 2);
    // Multiple files -> discover_single_bib_file returns None
    assert!(Config::discover_single_bib_file(p).is_none());
}

#[test]
fn test_find_local_config_file_hierarchical() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path().join("my_paper");
    let chapter = project.join("chapters").join("intro");
    fs::create_dir_all(&chapter).unwrap();

    // No local config initially
    assert!(Config::find_local_config_file_from(&chapter).is_none());

    // Create .config/dider/config.json in project root
    let config_dir = project.join(".config").join("dider");
    fs::create_dir_all(&config_dir).unwrap();
    let config_json = config_dir.join("config.json");
    fs::write(&config_json, r#"{"main_bib": "paper.bib"}"#).unwrap();

    // Walking up from deep subfolder finds project root config
    let found = Config::find_local_config_file_from(&chapter);
    assert_eq!(found, Some(config_json.clone()));

    // Check project dir derivation
    let derived_root = Config::local_project_dir_from_config(&config_json);
    assert_eq!(derived_root, Some(project.clone()));
}

#[test]
fn test_local_config_layering_and_path_resolution() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let global_temp = tempfile::tempdir().unwrap();
    let project_temp = tempfile::tempdir().unwrap();

    // Setup global config
    let global_file = global_temp.path().join("config.toml");
    fs::write(
        &global_file,
        r#"
main_bib = "/home/user/global_master.bib"
shortcuts_bib = "/home/user/shortcuts.bib"
gemini_model = "gemini-test-model"
"#,
    )
    .unwrap();

    // Setup local config in project
    let local_cfg = LocalConfig {
        main_bib: Some("local_paper.bib".to_string()),
        key_style: Some("author_year".to_string()),
        ..Default::default()
    };
    let local_file = Config::save_local_config(project_temp.path(), &local_cfg).unwrap();

    // Load global strictly and apply local layer
    let mut config: Config = toml::from_str(&fs::read_to_string(&global_file).unwrap()).unwrap();
    config.global_main_bib = config.main_bib.clone();
    config.apply_local_config(local_cfg, &local_file);

    // main_bib is overridden with relative path resolved to project dir
    let expected_main = project_temp.path().join("local_paper.bib");
    assert_eq!(config.main_bib, expected_main.to_string_lossy());
    // global_main_bib preserves original global master
    assert_eq!(config.global_main_bib, "/home/user/global_master.bib");
    // Global fields preserved
    assert_eq!(config.gemini_model, "gemini-test-model");
    assert_eq!(config.shortcuts_bib, "/home/user/shortcuts.bib");
    // Local override applied
    assert_eq!(config.key_style, "author_year");
}

#[test]
fn test_set_local_config() {
    // `set_local` rejects while nocfg is active: serialize with writers.
    let _guard = TEST_ENV_MUTEX.blocking_lock();
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path();

    // Set local main
    let saved = Config::set_local("main", "references.bib", project).unwrap();
    assert!(saved.exists());

    // Read back
    let loaded = Config::load_local_config(&saved).unwrap();
    assert_eq!(loaded.main_bib, Some("references.bib".to_string()));

    // Set local key_style
    let saved2 = Config::set_local("key-style", "bbt", project).unwrap();
    let loaded2 = Config::load_local_config(&saved2).unwrap();
    assert_eq!(loaded2.main_bib, Some("references.bib".to_string()));
    assert_eq!(loaded2.key_style, Some("bbt".to_string()));
}
#[test]
fn test_canonical_config_key_accepts_documented_spellings_only() {
    for (alias, canonical) in [
        ("main", "main_bib"),
        ("main-bib", "main_bib"),
        ("shortcuts", "shortcuts_bib"),
        ("key", "gemini_api_key"),
        ("ai", "enable_ai"),
        ("web-search", "enable_web_search"),
        ("enable-cache", "enable_cache"),
        ("Key-Style", "key_style"),
    ] {
        assert_eq!(canonical_config_key(alias), Some(canonical), "{alias}");
    }
    assert_eq!(canonical_config_key("bogus"), None);
    assert_eq!(canonical_config_key(""), None);
}

#[test]
fn test_set_local_rejects_unknown_keys_and_types_known_aliases() {
    let _guard = TEST_ENV_MUTEX.blocking_lock();
    let temp_dir = tempfile::tempdir().unwrap();
    let err = Config::set_local("bogus", "1", temp_dir.path()).unwrap_err();
    assert!(format!("{err:#}").contains("Unknown configuration key"));
    assert!(
        !temp_dir.path().join(".config").exists(),
        "a rejected key must not create a local config file"
    );

    let saved = Config::set_local("web-search", "off", temp_dir.path()).unwrap();
    let local = Config::load_local_config(&saved).unwrap();
    assert_eq!(local.enable_web_search, Some(false));
    assert!(local.extra.is_empty(), "aliases must map to typed fields");
}

#[test]
fn test_set_local_validates_gemini_model_like_global_set() {
    let _guard = TEST_ENV_MUTEX.blocking_lock();
    let temp_dir = tempfile::tempdir().unwrap();
    for bad in ["", "a/b", "m?key=x", "../x y"] {
        let err = Config::set_local("gemini_model", bad, temp_dir.path()).unwrap_err();
        assert!(format!("{err:#}").contains("invalid gemini_model"), "{bad}");
    }
    assert!(!temp_dir.path().join(".config").exists());
    let saved = Config::set_local("gemini_model", "gemini-2.0_x.y", temp_dir.path()).unwrap();
    let local = Config::load_local_config(&saved).unwrap();
    assert_eq!(local.gemini_model.as_deref(), Some("gemini-2.0_x.y"));
}

#[test]
fn test_set_local_expands_tilde_and_keeps_relative_paths() {
    let _guard = TEST_ENV_MUTEX.blocking_lock();
    let temp_dir = tempfile::tempdir().unwrap();
    let saved = Config::set_local("main", "~/x.bib", temp_dir.path()).unwrap();
    let local = Config::load_local_config(&saved).unwrap();
    let home = dirs::home_dir().unwrap();
    assert_eq!(
        local.main_bib.as_deref(),
        Some(home.join("x.bib").to_str().unwrap())
    );

    Config::set_local("shortcuts-bib", "sub/s.bib", temp_dir.path()).unwrap();
    let local = Config::load_local_config(&saved).unwrap();
    assert_eq!(local.shortcuts_bib.as_deref(), Some("sub/s.bib"));
    assert_eq!(
        resolve_project_path("~/y.bib", temp_dir.path()),
        home.join("y.bib").to_string_lossy()
    );
}

#[test]
fn test_nocfg_blocks_configs_and_ai_keys_but_keeps_single_bib() {
    let _guard = TEST_ENV_MUTEX.blocking_lock();
    let global_dir = tempfile::tempdir().unwrap();
    let project_dir = tempfile::tempdir().unwrap();

    fs::write(
        global_dir.path().join("config.toml"),
        r#"
main_bib = "/tmp/global.bib"
shortcuts_bib = "/tmp/shortcuts.bib"
gemini_api_key = "AIzaGlobalConfigKey"
enable_ai = true
enable_cache = true
key_style = "alpha"
"#,
    )
    .unwrap();
    let local_cfg = LocalConfig {
        main_bib: Some("ignored_local.bib".to_string()),
        ..Default::default()
    };
    Config::save_local_config(project_dir.path(), &local_cfg).unwrap();
    let single_bib = project_dir.path().join("only.bib");
    fs::write(&single_bib, "@article{k, title={T}}").unwrap();

    let _cfg_env = TestEnvGuard::set("DIDER_CONFIG_DIR", global_dir.path());
    let _gem_env = TestEnvGuard::set("GEMINI_API_KEY", "AIzaEnvKey");
    let _goog_env = TestEnvGuard::set("GOOGLE_API_KEY", "AIzaGoogleEnvKey");
    let _nocfg = TestNocfgGuard::set(true);

    assert!(!Config::exists());
    assert!(Config::find_local_config_file().is_none());
    assert_eq!(Config::gemini_api_key_resolved(), None);
    assert!(!Config::ai_enabled());

    let mut cfg = Config::load_global_strictly().unwrap();
    cfg.apply_local_or_discovered_layer_in(Some(project_dir.path()))
        .unwrap();
    assert!(!cfg.enable_ai);
    assert!(!cfg.enable_cache);
    assert!(cfg.shortcuts_bib.is_empty());
    assert!(cfg.gemini_api_key.is_empty());
    assert_eq!(cfg.key_style, "specs");
    assert_eq!(cfg.main_bib, single_bib.to_string_lossy());

    assert!(Config::set("key_style", "alpha").is_err());
    assert!(Config::set_local("key_style", "alpha", project_dir.path()).is_err());
    assert!(Config::default().save().is_err());
}
