//! Second half of the adversarial configuration tests (see
//! `config_bug_hunt_tests.rs` for layer precedence and round trips):
//! local-set migration, malformed/unreadable/symlinked files, concurrent
//! writers, CLI flag policy, and design questions.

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
fn test_local_set_round_trip_every_key_and_empty_removes() {
    let _lock = TEST_ENV_MUTEX.blocking_lock();
    let _nocfg = TestNocfgGuard::set(false);
    let project = tempfile::tempdir().unwrap();
    let root = project.path();

    Config::set_local("main", "my bibs/ünï/maîson.bib", root).unwrap();
    Config::set_local("shortcuts-bib", "~/s.bib", root).unwrap();
    Config::set_local("key", "local-secret", root).unwrap();
    Config::set_local("ai", "off", root).unwrap();
    Config::set_local("web-search", "no", root).unwrap();
    Config::set_local("search-provider", "Brave", root).unwrap();
    Config::set_local("gemini_model", "gemini-2.0_x.y", root).unwrap();
    Config::set_local("rewrite-keys", "yes", root).unwrap();
    Config::set_local("key-style", "emacs", root).unwrap();
    Config::set_local("key-pattern", "%n-%d", root).unwrap();
    Config::set_local("auto-enrich", "0", root).unwrap();
    Config::set_local("mark-enriched", "off", root).unwrap();
    Config::set_local("enable-cache", "1", root).unwrap();

    let file = root.join(".config/dider/config.json");
    let local = Config::load_local_config(&file).unwrap();
    assert_eq!(local.main_bib.as_deref(), Some("my bibs/ünï/maîson.bib"));
    assert_eq!(
        local.shortcuts_bib.as_deref(),
        Some(dirs::home_dir().unwrap().join("s.bib").to_str().unwrap())
    );
    assert_eq!(local.gemini_api_key.as_deref(), Some("local-secret"));
    assert_eq!(local.enable_ai, Some(false));
    assert_eq!(local.enable_web_search, Some(false));
    assert_eq!(local.search_provider.as_deref(), Some("brave"));
    assert_eq!(local.gemini_model.as_deref(), Some("gemini-2.0_x.y"));
    assert_eq!(local.rewrite_keys, Some(true));
    assert_eq!(local.key_style.as_deref(), Some("emacs"));
    assert_eq!(local.key_pattern.as_deref(), Some("%n-%d"));
    assert_eq!(local.auto_enrich, Some(false));
    assert_eq!(local.mark_enriched, Some(false));
    assert_eq!(local.enable_cache, Some(true));
    assert!(local.extra.is_empty(), "known keys must not land in extra");

    // Relative paths resolve against the project dir when layered.
    let effective = effective_from("main_bib = \"/global.bib\"\n", root).unwrap();
    assert_eq!(
        effective.main_bib,
        root.join("my bibs/ünï/maîson.bib").to_string_lossy()
    );

    // Empty removes the override; the global value shows through again.
    Config::set_local("main", "", root).unwrap();
    Config::set_local("key", "", root).unwrap();
    let local = Config::load_local_config(&file).unwrap();
    assert_eq!(local.main_bib, None);
    assert_eq!(local.gemini_api_key, None);
    assert_eq!(local.key_style.as_deref(), Some("emacs"));
    let effective = effective_from("main_bib = \"/global.bib\"\n", root).unwrap();
    assert_eq!(effective.main_bib, "/global.bib");
}

#[test]
fn test_local_set_invalid_values_leave_file_unchanged() {
    let _lock = TEST_ENV_MUTEX.blocking_lock();
    let _nocfg = TestNocfgGuard::set(false);
    let project = tempfile::tempdir().unwrap();
    Config::set_local("key_style", "specs", project.path()).unwrap();
    let file = project.path().join(".config/dider/config.json");
    let before = fs::read(&file).unwrap();

    for (key, value, needle) in [
        ("ai", "banana", "invalid boolean"),
        ("rewrite_keys", "2", "invalid boolean"),
        ("enable_ai", "", "invalid boolean"),
        ("search_provider", "bogus", "invalid search_provider"),
        ("gemini_model", "a/../b", "invalid gemini_model"),
    ] {
        let err = format!(
            "{:#}",
            Config::set_local(key, value, project.path()).unwrap_err()
        );
        assert!(err.contains(needle), "{key}={value:?}: {err}");
        assert_eq!(fs::read(&file).unwrap(), before, "{key}={value:?} wrote");
    }
    // An invalid first write creates no local config at all.
    let fresh = tempfile::tempdir().unwrap();
    assert!(Config::set_local("ai", "banana", fresh.path()).is_err());
    assert!(!fresh.path().join(".config").exists());
}

#[test]
fn test_local_set_migrates_discovered_files_instead_of_shadowing() {
    let _lock = TEST_ENV_MUTEX.blocking_lock();
    let _nocfg = TestNocfgGuard::set(false);
    // `.dider/config.toml` is discovered; set --local must carry its keys.
    let project = tempfile::tempdir().unwrap();
    write(
        &project.path().join(".dider/config.toml"),
        "main_bib = \"old.bib\"\nkey_style = \"alpha\"\n\
         custom_thing = \"keepme\"\ncustom_num = 7\n",
    );
    let saved = Config::set_local("search-provider", "brave", project.path()).unwrap();
    assert_eq!(saved, project.path().join(".config/dider/config.json"));
    let local = Config::load_local_config(&saved).unwrap();
    assert_eq!(local.main_bib.as_deref(), Some("old.bib"));
    assert_eq!(local.key_style.as_deref(), Some("alpha"));
    assert_eq!(local.search_provider.as_deref(), Some("brave"));
    assert_eq!(
        local.extra.get("custom_thing"),
        Some(&serde_json::json!("keepme"))
    );
    assert_eq!(local.extra.get("custom_num"), Some(&serde_json::json!(7)));
    let effective = effective_from("", project.path()).unwrap();
    assert_eq!(
        effective.main_bib,
        project.path().join("old.bib").to_string_lossy()
    );

    // Same for a `.config/dider/config.toml`.
    let project2 = tempfile::tempdir().unwrap();
    write(
        &project2.path().join(".config/dider/config.toml"),
        "main_bib = \"t.bib\"\nkey_style = \"bbt\"\n",
    );
    let saved2 = Config::set_local("main", "new.bib", project2.path()).unwrap();
    let local2 = Config::load_local_config(&saved2).unwrap();
    assert_eq!(local2.main_bib.as_deref(), Some("new.bib"));
    assert_eq!(local2.key_style.as_deref(), Some("bbt"));
}

#[test]
fn test_local_set_malformed_existing_file_errors_and_preserves() {
    let _lock = TEST_ENV_MUTEX.blocking_lock();
    let _nocfg = TestNocfgGuard::set(false);
    // Canonical JSON, malformed on line 3.
    let project = tempfile::tempdir().unwrap();
    let file = project.path().join(".config/dider/config.json");
    let bad = "{\n  \"key_style\": \"specs\",\n  oops\n}";
    write(&file, bad);
    let err = format!(
        "{:#}",
        Config::set_local("key_style", "alpha", project.path()).unwrap_err()
    );
    assert!(err.contains("config.json"), "{err}");
    assert!(err.contains("line 3"), "{err}");
    assert_eq!(fs::read_to_string(&file).unwrap(), bad);

    // Discovered TOML, malformed on line 3: no canonical file is created.
    let project2 = tempfile::tempdir().unwrap();
    let toml_file = project2.path().join(".dider/config.toml");
    let bad_toml = "main_bib = \"x.bib\"\nkey_style = \"specs\"\nbroken = [oops\n";
    write(&toml_file, bad_toml);
    let err = format!(
        "{:#}",
        Config::set_local("key_style", "alpha", project2.path()).unwrap_err()
    );
    assert!(err.contains(".dider/config.toml"), "{err}");
    assert!(err.contains("line 3"), "{err}");
    assert_eq!(fs::read_to_string(&toml_file).unwrap(), bad_toml);
    assert!(!project2.path().join(".config/dider/config.json").exists());
}

#[test]
fn test_local_empty_strings_in_file_do_not_override_global() {
    let _lock = TEST_ENV_MUTEX.blocking_lock();
    let _nocfg = TestNocfgGuard::set(false);
    let project = tempfile::tempdir().unwrap();
    write(
        &project.path().join(".config/dider/config.json"),
        "{\"main_bib\":\"\",\"shortcuts_bib\":\"\",\"key_style\":\"\",\
         \"gemini_api_key\":\"\",\"search_provider\":\"\"}",
    );
    let config = effective_from(
        "main_bib = \"/global.bib\"\nshortcuts_bib = \"/global-s.bib\"\n\
         key_style = \"alpha\"\ngemini_api_key = \"global-key\"\n",
        project.path(),
    )
    .unwrap();
    assert_eq!(config.main_bib, "/global.bib");
    assert_eq!(config.shortcuts_bib, "/global-s.bib");
    assert_eq!(config.key_style, "alpha");
    assert_eq!(config.gemini_api_key, "global-key");
    assert_eq!(config.search_provider, "duckduckgo");
    assert_eq!(resolve_project_path("", project.path()), "");
}
#[test]
fn test_global_manual_tilde_paths_expand_on_load_and_set() {
    let _lock = TEST_ENV_MUTEX.blocking_lock();
    let _nocfg = TestNocfgGuard::set(false);
    let global = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let _cfg = TestEnvGuard::set("DIDER_CONFIG_DIR", global.path());
    let _cwd = CwdGuard::enter(work.path());
    write(
        &global.path().join("config.toml"),
        "main_bib = \"~/papers/manual.bib\"\nshortcuts_bib = \"~/s.bib\"\n",
    );
    let home = dirs::home_dir().unwrap();
    let loaded = Config::load_global_strictly().unwrap();
    assert_eq!(
        loaded.main_bib,
        home.join("papers/manual.bib").to_string_lossy()
    );
    assert_eq!(loaded.shortcuts_bib, home.join("s.bib").to_string_lossy());
    // A direct API set expands the tilde too, not just the CLI layer.
    Config::set("main_bib", "~/direct.bib").unwrap();
    assert_eq!(
        Config::get("main_bib").as_deref(),
        Some(home.join("direct.bib").to_str().unwrap())
    );
    assert_eq!(expand_tilde("~"), home.to_string_lossy());
    assert_eq!(expand_tilde("/abs/~not-home.bib"), "/abs/~not-home.bib");
}

#[test]
fn test_malformed_global_toml_names_file_and_line() {
    let _lock = TEST_ENV_MUTEX.blocking_lock();
    let _nocfg = TestNocfgGuard::set(false);
    let global = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let _cfg = TestEnvGuard::set("DIDER_CONFIG_DIR", global.path());
    let _cwd = CwdGuard::enter(work.path());
    let file = global.path().join("config.toml");
    let bad = "main_bib = \"/x.bib\"\nenable_ai = true\nkey_style = [oops\n";
    write(&file, bad);

    let err = format!("{:#}", Config::load_global_strictly().unwrap_err());
    assert!(err.contains("config.toml"), "{err}");
    assert!(err.contains("line 3"), "{err}");
    let err = format!("{:#}", Config::load_strictly().unwrap_err());
    assert!(
        err.contains("config.toml") && err.contains("line 3"),
        "{err}"
    );
    let err = format!("{:#}", Config::set("key_style", "alpha").unwrap_err());
    assert!(
        err.contains("config.toml") && err.contains("line 3"),
        "{err}"
    );
    assert_eq!(fs::read_to_string(&file).unwrap(), bad);
}

#[test]
fn test_malformed_global_json_names_file_and_line() {
    let _lock = TEST_ENV_MUTEX.blocking_lock();
    let _nocfg = TestNocfgGuard::set(false);
    let global = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let _cfg = TestEnvGuard::set("DIDER_CONFIG_DIR", global.path());
    let _cwd = CwdGuard::enter(work.path());
    let file = global.path().join("config.json");
    write(&file, "{\n  \"main_bib\": \"/x.bib\",\n  bad\n}");

    let err = format!("{:#}", Config::load_global_strictly().unwrap_err());
    assert!(err.contains("config.json"), "{err}");
    assert!(err.contains("line 3"), "{err}");
    let err = format!("{:#}", Config::set("key_style", "alpha").unwrap_err());
    assert!(
        err.contains("config.json") && err.contains("line 3"),
        "{err}"
    );
}

#[test]
fn test_malformed_local_file_fails_load_strictly_naming_it() {
    let _lock = TEST_ENV_MUTEX.blocking_lock();
    let _nocfg = TestNocfgGuard::set(false);
    let global = tempfile::tempdir().unwrap();
    let project = tempfile::tempdir().unwrap();
    let _cfg = TestEnvGuard::set("DIDER_CONFIG_DIR", global.path());
    let _cwd = CwdGuard::enter(project.path());
    write(
        &global.path().join("config.toml"),
        "main_bib = \"/global.bib\"\n",
    );
    write(
        &project.path().join(".config/dider/config.json"),
        "{\n  \"main_bib\": \"local.bib\",\n  oops\n}",
    );
    let err = format!("{:#}", Config::load_strictly().unwrap_err());
    assert!(err.contains(".config/dider/config.json"), "{err}");
    assert!(err.contains("line 3"), "{err}");
    // The layered loader propagates too (no silent global fall-through).
    let mut config = Config::load_global_strictly().unwrap();
    let err = format!(
        "{:#}",
        config
            .apply_local_or_discovered_layer_in(Some(project.path()))
            .unwrap_err()
    );
    assert!(err.contains("config.json"), "{err}");
}

#[test]
fn test_invalid_gemini_model_in_files_rejected_on_load() {
    let _lock = TEST_ENV_MUTEX.blocking_lock();
    let _nocfg = TestNocfgGuard::set(false);
    let project = tempfile::tempdir().unwrap();
    write(
        &project.path().join(".config/dider/config.json"),
        "{\"gemini_model\":\"a/b?x=1\"}",
    );
    let err = format!(
        "{:#}",
        effective_from("gemini_model = \"fine-model\"\n", project.path()).unwrap_err()
    );
    assert!(err.contains("invalid gemini_model"), "{err}");
    assert!(err.contains("config.json"), "{err}");
}

#[test]
fn test_global_invalid_gemini_model_rejected_on_load() {
    let _lock = TEST_ENV_MUTEX.blocking_lock();
    let _nocfg = TestNocfgGuard::set(false);
    let global = tempfile::tempdir().unwrap();
    let _cfg = TestEnvGuard::set("DIDER_CONFIG_DIR", global.path());
    let file = global.path().join("config.toml");
    write(&file, "gemini_model = \"../../evil?x=1\"\n");
    let err = format!("{:#}", Config::load_global_strictly().unwrap_err());
    assert!(err.contains("invalid gemini_model"), "{err}");
    assert!(err.contains("config.toml"), "{err}");
    write(&file, "gemini_model = \"fine-model_1.2\"\n");
    assert!(Config::load_global_strictly().is_ok());
}

#[test]
fn test_config_path_is_a_directory_errors_naming_it() {
    let _lock = TEST_ENV_MUTEX.blocking_lock();
    let _nocfg = TestNocfgGuard::set(false);
    let global = tempfile::tempdir().unwrap();
    let _cfg = TestEnvGuard::set("DIDER_CONFIG_DIR", global.path());
    fs::create_dir_all(global.path().join("config.toml")).unwrap();
    assert!(Config::exists());
    let err = format!("{:#}", Config::load_global_strictly().unwrap_err());
    assert!(err.contains("failed to read configuration file"), "{err}");
    assert!(err.contains("config.toml"), "{err}");
    let err = format!("{:#}", Config::set("key_style", "alpha").unwrap_err());
    assert!(err.contains("config.toml"), "{err}");
}

#[test]
#[cfg(unix)]
fn test_unreadable_config_errors_naming_it() {
    use std::os::unix::fs::PermissionsExt;
    let _lock = TEST_ENV_MUTEX.blocking_lock();
    let _nocfg = TestNocfgGuard::set(false);
    let global = tempfile::tempdir().unwrap();
    let _cfg = TestEnvGuard::set("DIDER_CONFIG_DIR", global.path());
    let file = global.path().join("config.toml");
    write(&file, "main_bib = \"/x.bib\"\n");
    fs::set_permissions(&file, fs::Permissions::from_mode(0o000)).unwrap();
    if fs::read_to_string(&file).is_ok() {
        // Running as root: permission bits do not block reads.
        fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).unwrap();
        return;
    }
    let err = format!("{:#}", Config::load_global_strictly().unwrap_err());
    assert!(err.contains("failed to read configuration file"), "{err}");
    assert!(err.contains("config.toml"), "{err}");
    fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).unwrap();
}

#[test]
#[cfg(unix)]
fn test_global_config_symlink_loads_and_set_writes_through() {
    let _lock = TEST_ENV_MUTEX.blocking_lock();
    let _nocfg = TestNocfgGuard::set(false);
    let global = tempfile::tempdir().unwrap();
    let real_dir = tempfile::tempdir().unwrap();
    let _cfg = TestEnvGuard::set("DIDER_CONFIG_DIR", global.path());
    let real = real_dir.path().join("real.toml");
    write(
        &real,
        "# hello\nmain_bib = \"/via/link.bib\"\nkey_style = \"specs\"\n",
    );
    std::os::unix::fs::symlink(&real, global.path().join("config.toml")).unwrap();

    assert_eq!(
        Config::load_global_strictly().unwrap().main_bib,
        "/via/link.bib"
    );
    Config::set("key_style", "bbt").unwrap();
    let meta = fs::symlink_metadata(global.path().join("config.toml")).unwrap();
    assert!(
        meta.file_type().is_symlink(),
        "the link itself must survive"
    );
    let text = fs::read_to_string(&real).unwrap();
    assert!(text.contains("# hello"), "{text}");
    assert!(text.contains("key_style = \"bbt\""), "{text}");
}

#[test]
#[cfg(unix)]
fn test_local_config_symlink_set_writes_through_and_preserves() {
    let _lock = TEST_ENV_MUTEX.blocking_lock();
    let _nocfg = TestNocfgGuard::set(false);
    let project = tempfile::tempdir().unwrap();
    let real = project.path().join("elsewhere.json");
    write(&real, "{\"main_bib\":\"keep.bib\",\"key_style\":\"specs\"}");
    let link = project.path().join(".config/dider/config.json");
    fs::create_dir_all(link.parent().unwrap()).unwrap();
    std::os::unix::fs::symlink(&real, &link).unwrap();

    Config::set_local("key_style", "alpha", project.path()).unwrap();
    assert!(
        fs::symlink_metadata(&link)
            .unwrap()
            .file_type()
            .is_symlink()
    );
    let local = Config::load_local_config(&real).unwrap();
    assert_eq!(local.main_bib.as_deref(), Some("keep.bib"));
    assert_eq!(local.key_style.as_deref(), Some("alpha"));
}

#[test]
fn test_concurrent_global_sets_preserve_every_key() {
    let _lock = TEST_ENV_MUTEX.blocking_lock();
    let _nocfg = TestNocfgGuard::set(false);
    let global = tempfile::tempdir().unwrap();
    let _cfg = TestEnvGuard::set("DIDER_CONFIG_DIR", global.path());
    let jobs: [(&str, &str); 8] = [
        ("main_bib", "/abs/main.bib"),
        ("shortcuts_bib", "/abs/s.bib"),
        ("search_provider", "brave"),
        ("gemini_model", "gemini-2.0_x.y"),
        ("rewrite_keys", "true"),
        ("key_pattern", "%n-%d"),
        ("enable_cache", "true"),
        ("auto_enrich", "false"),
    ];
    std::thread::scope(|scope| {
        for (key, value) in jobs {
            scope.spawn(move || {
                for _ in 0..12 {
                    Config::set(key, value).unwrap();
                }
            });
        }
    });
    let loaded = Config::load_global_strictly().unwrap();
    assert_eq!(loaded.main_bib, "/abs/main.bib");
    assert_eq!(loaded.shortcuts_bib, "/abs/s.bib");
    assert_eq!(loaded.search_provider, "brave");
    assert_eq!(loaded.gemini_model, "gemini-2.0_x.y");
    assert!(loaded.rewrite_keys);
    assert_eq!(loaded.key_pattern, "%n-%d");
    assert!(loaded.enable_cache);
    assert!(!loaded.auto_enrich);
}

#[test]
fn test_concurrent_local_sets_preserve_every_key() {
    let _lock = TEST_ENV_MUTEX.blocking_lock();
    let _nocfg = TestNocfgGuard::set(false);
    let project = tempfile::tempdir().unwrap();
    let root = project.path();
    let jobs: [(&str, &str); 8] = [
        ("main_bib", "refs.bib"),
        ("shortcuts_bib", "s.bib"),
        ("key_style", "bbt"),
        ("search_provider", "serper"),
        ("rewrite_keys", "true"),
        ("key_pattern", "%n-%d"),
        ("enable_cache", "true"),
        ("auto_enrich", "false"),
    ];
    std::thread::scope(|scope| {
        for (key, value) in jobs {
            scope.spawn(move || {
                for _ in 0..12 {
                    Config::set_local(key, value, root).unwrap();
                }
            });
        }
    });
    let file = root.join(".config/dider/config.json");
    let local = Config::load_local_config(&file).unwrap();
    assert_eq!(local.main_bib.as_deref(), Some("refs.bib"));
    assert_eq!(local.shortcuts_bib.as_deref(), Some("s.bib"));
    assert_eq!(local.key_style.as_deref(), Some("bbt"));
    assert_eq!(local.search_provider.as_deref(), Some("serper"));
    assert_eq!(local.rewrite_keys, Some(true));
    assert_eq!(local.key_pattern.as_deref(), Some("%n-%d"));
    assert_eq!(local.enable_cache, Some(true));
    assert_eq!(local.auto_enrich, Some(false));
    assert!(local.extra.is_empty());
}

#[tokio::test]
async fn test_cli_global_flags_policy_precedence() {
    let _lock = TEST_ENV_MUTEX.lock().await;
    let _policy = crate::transport::TestGlobalPolicyGuard::set_no_cache(true);
    let _nocfg = TestNocfgGuard::set(false);
    let global = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let _cfg = TestEnvGuard::set("DIDER_CONFIG_DIR", global.path());
    let _cwd = CwdGuard::enter(work.path());
    let args = |parts: &[&str]| -> Vec<String> { parts.iter().map(|s| s.to_string()).collect() };

    // --cache on beats both --nocfg and a cache-disabled config.
    crate::cli::run_cli_with_args(&args(&[
        "dider", "--nocfg", "--cache", "on", "config", "show",
    ]))
    .await
    .unwrap();
    assert!(is_nocfg());
    assert!(!crate::transport::current_policy().no_cache);
    assert!(crate::transport::current_policy().should_read_cache());
    assert!(!crate::transport::current_policy().allow_ai);

    // --cache off beats a cache-enabled config, and clears --nocfg.
    write(&global.path().join("config.toml"), "enable_cache = true\n");
    crate::cli::run_cli_with_args(&args(&["dider", "--cache", "off", "config", "show"]))
        .await
        .unwrap();
    assert!(!is_nocfg());
    assert!(crate::transport::current_policy().no_cache);
    assert!(!crate::transport::current_policy().should_write_cache());
}

#[test]
fn test_nocfg_main_bib_resolvers_say_so_and_explicit_wins() {
    let _lock = TEST_ENV_MUTEX.blocking_lock();
    let _base = TestNocfgGuard::set(false);
    let global = tempfile::tempdir().unwrap();
    let project = tempfile::tempdir().unwrap();
    let _cfg = TestEnvGuard::set("DIDER_CONFIG_DIR", global.path());
    let _cwd = CwdGuard::enter(project.path());

    {
        let _nocfg = TestNocfgGuard::set(true);
        let err = format!(
            "{:#}",
            crate::commands::find::resolve_bib_path(None).unwrap_err()
        );
        assert!(err.contains("--nocfg ignores main_bib"), "{err}");
        assert!(err.contains("-f"), "{err}");
        assert!(!err.contains("config init"), "{err}");

        // Outside the cwd, so single-.bib discovery cannot supply it.
        let explicit = global.path().join("explicit.bib");
        write(&explicit, "@misc{k, title = {T}}\n");
        assert_eq!(
            crate::commands::find::resolve_bib_path(Some(&explicit.to_string_lossy())).unwrap(),
            explicit
        );

        let err = format!(
            "{:#}",
            crate::commands::verify::run(&["k".to_string()], None, None).unwrap_err()
        );
        assert!(err.contains("--nocfg ignores main_bib"), "{err}");
        assert!(err.contains("-f <target.bib>"), "{err}");

        // An explicit -f works under --nocfg.
        crate::commands::verify::run(&["k".to_string()], Some(&explicit.to_string_lossy()), None)
            .unwrap();
        assert!(
            fs::read_to_string(&explicit)
                .unwrap()
                .contains("dider_audit")
        );
    }

    // Without --nocfg, a project-local main is used even though no
    // global configuration file exists.
    write(&project.path().join("refs.bib"), "@misc{k, title = {T}}\n");
    write(
        &project.path().join(".config/dider/config.json"),
        "{\"main_bib\":\"refs.bib\"}",
    );
    assert!(!Config::exists());
    assert_eq!(
        crate::commands::find::resolve_bib_path(None).unwrap(),
        project.path().join("refs.bib")
    );
}

#[test]
#[ignore = "design question: a hand-written relative main_bib in the global file -- should it resolve against the config directory, the cwd, or stay cwd-relative? Currently it stays relative to the cwd at each use."]
fn design_question_global_relative_main_resolves_against_config_dir() {
    let _lock = TEST_ENV_MUTEX.blocking_lock();
    let global = tempfile::tempdir().unwrap();
    let _cfg = TestEnvGuard::set("DIDER_CONFIG_DIR", global.path());
    write(
        &global.path().join("config.toml"),
        "main_bib = \"rel.bib\"\n",
    );
    assert_eq!(
        Config::load_global_strictly().unwrap().main_bib,
        global.path().join("rel.bib").to_string_lossy()
    );
}

#[test]
#[ignore = "design question: should `config set key-style <typo>` be rejected, given the generator falls back to specs for unknown styles and also accepts pattern strings and undocumented aliases? Currently any string is stored."]
fn design_question_key_style_typo_rejected_on_set() {
    let _lock = TEST_ENV_MUTEX.blocking_lock();
    let global = tempfile::tempdir().unwrap();
    let _cfg = TestEnvGuard::set("DIDER_CONFIG_DIR", global.path());
    assert!(Config::set("key_style", "spec").is_err());
}

#[test]
#[ignore = "design question: when a local config exists but sets no main_bib and no global main is configured, should single-.bib discovery in the starting directory fill main_bib? Currently the local layer's presence stops discovery."]
fn design_question_single_bib_discovery_when_local_lacks_main() {
    let _lock = TEST_ENV_MUTEX.blocking_lock();
    let _nocfg = TestNocfgGuard::set(false);
    let project = tempfile::tempdir().unwrap();
    write(
        &project.path().join(".config/dider/config.json"),
        "{\"key_style\":\"bbt\"}",
    );
    write(&project.path().join("one.bib"), "@misc{k, title={T}}\n");
    let config = effective_from("", project.path()).unwrap();
    assert_eq!(
        config.main_bib,
        project.path().join("one.bib").to_string_lossy()
    );
}

#[test]
#[ignore = "design question: a candidate local path that is a directory (e.g. .config/dider/config.json/) is silently skipped by discovery, unlike a global config.toml directory which is an error. Should it error naming the path?"]
fn design_question_local_directory_candidate_is_error() {
    let _lock = TEST_ENV_MUTEX.blocking_lock();
    let _nocfg = TestNocfgGuard::set(false);
    let project = tempfile::tempdir().unwrap();
    fs::create_dir_all(project.path().join(".config/dider/config.json")).unwrap();
    assert!(effective_from("main_bib = \"/g.bib\"\n", project.path()).is_err());
}

#[test]
#[ignore = "design question: a global config.toml caught in a symlink loop reads as 'no configuration file' (exists() follows the link). Should a lexically present but unresolvable config path be an error naming it?"]
#[cfg(unix)]
fn design_question_symlink_loop_global_config_is_error() {
    let _lock = TEST_ENV_MUTEX.blocking_lock();
    let global = tempfile::tempdir().unwrap();
    let _cfg = TestEnvGuard::set("DIDER_CONFIG_DIR", global.path());
    std::os::unix::fs::symlink("config.toml", global.path().join("config.toml")).unwrap();
    assert!(Config::load_global_strictly().is_err());
}

#[test]
#[ignore = "design question: both-files precedence is opposite per layer (global: TOML beats JSON; local: JSON beats TOML). Should one format win everywhere? Currently they differ."]
fn design_question_both_files_precedence_consistent() {
    let _lock = TEST_ENV_MUTEX.blocking_lock();
    let _nocfg = TestNocfgGuard::set(false);
    let project = tempfile::tempdir().unwrap();
    write(
        &project.path().join(".config/dider/config.json"),
        "{\"main_bib\":\"json.bib\"}",
    );
    write(
        &project.path().join(".config/dider/config.toml"),
        "main_bib = \"toml.bib\"\n",
    );
    let config = effective_from("", project.path()).unwrap();
    assert_eq!(
        config.main_bib,
        project.path().join("toml.bib").to_string_lossy()
    );
}
