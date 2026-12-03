use colored::Colorize;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

static NOCFG_MODE: AtomicBool = AtomicBool::new(false);

pub fn set_nocfg(nocfg: bool) {
    NOCFG_MODE.store(nocfg, Ordering::SeqCst);
}

pub fn is_nocfg() -> bool {
    NOCFG_MODE.load(Ordering::SeqCst)
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Config {
    #[serde(default)]
    pub main_bib: String,
    #[serde(default)]
    pub shortcuts_bib: String,
    #[serde(default)]
    pub gemini_api_key: String,
    #[serde(default = "default_true")]
    pub enable_ai: bool,
    #[serde(default = "default_true")]
    pub enable_web_search: bool,
    #[serde(default = "default_search_provider")]
    pub search_provider: String,
    #[serde(default = "default_gemini_model")]
    pub gemini_model: String,
    #[serde(default)]
    pub rewrite_keys: bool,
    #[serde(default = "default_key_style")]
    pub key_style: String,
    #[serde(default)]
    pub key_pattern: String,
    #[serde(default = "default_true")]
    pub auto_enrich: bool,
    #[serde(default = "default_true")]
    pub mark_enriched: bool,
    #[serde(default)]
    pub enable_cache: bool,

    #[serde(skip)]
    pub global_main_bib: String,
    #[serde(skip)]
    pub local_config_path: Option<PathBuf>,

    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
pub struct LocalConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub main_bib: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shortcuts_bib: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rewrite_keys: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key_style: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key_pattern: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_enrich: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mark_enriched: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enable_cache: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gemini_api_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gemini_model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enable_ai: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enable_web_search: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub search_provider: Option<String>,

    #[serde(flatten)]
    pub extra: HashMap<String, serde_json::Value>,
}

fn default_true() -> bool {
    true
}
fn default_search_provider() -> String {
    "duckduckgo".to_string()
}
fn default_gemini_model() -> String {
    "gemini-3.5-flash-lite".to_string()
}

/// The model name is interpolated into the API URL, so global and
/// project-local settings both accept only `[A-Za-z0-9._-]+`.
fn validate_gemini_model(value: &str) -> anyhow::Result<()> {
    anyhow::ensure!(
        !value.is_empty()
            && value
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_' || c == '-'),
        "invalid gemini_model: only alphanumeric characters, '.', '_', and '-' are allowed"
    );
    Ok(())
}
fn default_key_style() -> String {
    "specs".to_string()
}

impl Default for Config {
    fn default() -> Self {
        Self {
            main_bib: String::new(),
            shortcuts_bib: String::new(),
            gemini_api_key: String::new(),
            enable_ai: true,
            enable_web_search: true,
            search_provider: default_search_provider(),
            gemini_model: default_gemini_model(),
            rewrite_keys: false,
            key_style: default_key_style(),
            key_pattern: String::new(),
            auto_enrich: true,
            mark_enriched: true,
            enable_cache: false,
            global_main_bib: String::new(),
            local_config_path: None,
            extra: HashMap::new(),
        }
    }
}

impl Config {
    pub fn config_dir() -> PathBuf {
        if let Ok(dir) = std::env::var("DIDER_CONFIG_DIR") {
            let p = PathBuf::from(dir);
            if !p.as_os_str().is_empty() {
                return p;
            }
        }
        // Tests must never read the developer's real configuration (shortcuts,
        // API keys); an unset override points at a directory that does not exist.
        if cfg!(test) {
            return std::env::temp_dir().join("dider-tests-without-config");
        }
        let mut path = dirs::home_dir().unwrap_or_else(|| PathBuf::from("~"));
        path.push(".config");
        path.push("dider");
        path
    }

    pub fn config_file() -> PathBuf {
        let dir = Self::config_dir();
        let toml_file = dir.join("config.toml");
        if toml_file.exists() {
            return toml_file;
        }
        let json_file = dir.join("config.json");
        if json_file.exists() {
            return json_file;
        }
        toml_file
    }

    pub fn exists() -> bool {
        if is_nocfg() {
            return false;
        }
        Self::config_file().exists()
    }

    pub fn gemini_key_candidate_files() -> Vec<PathBuf> {
        let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("~"));
        let auth = home.join(".config").join("auth");
        vec![
            auth.join("gemini_api_key"),
            auth.join("gemini_ai_studio_key_free"),
            auth.join("gemini_ai_studio_key_paid"),
            auth.join("gemini_api_key_free"),
            auth.join("gemini_api_key_paid"),
            auth.join("gemini_key"),
            home.join(".config").join("gemini").join("api_key"),
        ]
    }

    pub fn system_gemini_key_file() -> PathBuf {
        for file in Self::gemini_key_candidate_files() {
            if file.exists() {
                return file;
            }
        }
        let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("~"));
        home.join(".config").join("auth").join("gemini_api_key")
    }

    pub fn load_global_strictly() -> anyhow::Result<Self> {
        if is_nocfg() {
            return Ok(Self {
                enable_ai: false,
                ..Self::default()
            });
        }
        let file = Self::config_file();
        if !file.exists() {
            let json_fallback = Self::config_dir().join("config.json");
            if json_fallback.exists() {
                let content = fs::read_to_string(&json_fallback)?;
                return Ok(serde_json::from_str(&content)?);
            }
            return Ok(Self::default());
        }

        let content = fs::read_to_string(&file)?;
        if file.extension().is_some_and(|ext| ext == "json") {
            Ok(serde_json::from_str(&content)?)
        } else {
            toml::from_str(&content)
                .or_else(|_| serde_json::from_str(&content))
                .map_err(|e| {
                    anyhow::anyhow!("Configuration syntax error in {}: {}", file.display(), e)
                })
        }
    }

    pub fn load_strictly() -> anyhow::Result<Self> {
        let mut config = Self::load_global_strictly()?;
        config.global_main_bib = config.main_bib.clone();
        config.apply_local_or_discovered_layer()?;
        Ok(config)
    }

    fn apply_local_or_discovered_layer(&mut self) -> anyhow::Result<()> {
        let cwd = std::env::current_dir().ok();
        self.apply_local_or_discovered_layer_in(cwd.as_deref())
    }

    pub(crate) fn apply_local_or_discovered_layer_in(
        &mut self,
        dir: Option<&Path>,
    ) -> anyhow::Result<()> {
        if !is_nocfg()
            && let Some(d) = dir
            && let Some(local_path) = Self::find_local_config_file_from(d)
            && let Ok(local_config) = Self::load_local_config(&local_path)
        {
            self.apply_local_config(local_config, &local_path);
            return Ok(());
        }
        if self.main_bib.is_empty()
            && let Some(d) = dir
            && let Some(single_bib) = Self::discover_single_bib_file(d)
        {
            self.main_bib = single_bib.to_string_lossy().to_string();
        }
        Ok(())
    }

    fn apply_local_config(&mut self, local: LocalConfig, local_path: &Path) {
        self.local_config_path = Some(local_path.to_path_buf());
        let project_dir =
            Self::local_project_dir_from_config(local_path).unwrap_or_else(|| PathBuf::from("."));

        if let Some(mb) = local.main_bib {
            self.main_bib = resolve_project_path(&mb, &project_dir);
        }
        if let Some(sb) = local.shortcuts_bib {
            self.shortcuts_bib = resolve_project_path(&sb, &project_dir);
        }
        if let Some(rk) = local.rewrite_keys {
            self.rewrite_keys = rk;
        }
        if let Some(ks) = local.key_style {
            self.key_style = ks;
        }
        if let Some(kp) = local.key_pattern {
            self.key_pattern = kp;
        }
        if let Some(ae) = local.auto_enrich {
            self.auto_enrich = ae;
        }
        if let Some(me) = local.mark_enriched {
            self.mark_enriched = me;
        }
        if let Some(ec) = local.enable_cache {
            self.enable_cache = ec;
        }
        if let Some(k) = local.gemini_api_key {
            self.gemini_api_key = k;
        }
        if let Some(m) = local.gemini_model {
            self.gemini_model = m;
        }
        if let Some(ai) = local.enable_ai {
            self.enable_ai = ai;
        }
        if let Some(ws) = local.enable_web_search {
            self.enable_web_search = ws;
        }
        if let Some(sp) = local.search_provider {
            self.search_provider = sp;
        }
        for (k, v) in local.extra {
            self.extra.insert(k, v);
        }
    }

    pub fn find_local_config_file() -> Option<PathBuf> {
        if is_nocfg() {
            return None;
        }
        let cwd = std::env::current_dir().ok()?;
        Self::find_local_config_file_from(&cwd)
    }

    pub fn find_local_config_file_from(start_dir: &Path) -> Option<PathBuf> {
        let home = dirs::home_dir();
        let mut curr = start_dir;
        loop {
            if let Some(ref h) = home
                && curr == h.as_path()
            {
                break;
            }
            let candidate_json = curr.join(".config").join("dider").join("config.json");
            if candidate_json.is_file() {
                return Some(candidate_json);
            }
            let candidate_toml = curr.join(".config").join("dider").join("config.toml");
            if candidate_toml.is_file() {
                return Some(candidate_toml);
            }
            let dider_json = curr.join(".dider").join("config.json");
            if dider_json.is_file() {
                return Some(dider_json);
            }
            let dider_toml = curr.join(".dider").join("config.toml");
            if dider_toml.is_file() {
                return Some(dider_toml);
            }
            if curr.join(".git").exists() {
                break;
            }
            let Some(p) = curr.parent() else {
                break;
            };
            curr = p;
        }
        None
    }

    pub fn local_project_dir_from_config(config_file: &Path) -> Option<PathBuf> {
        let dider_dir = config_file.parent()?;
        if let Some(parent) = dider_dir.parent() {
            if dider_dir.file_name().is_some_and(|n| n == "dider")
                && parent.file_name().is_some_and(|n| n == ".config")
            {
                return parent.parent().map(|p| p.to_path_buf());
            }
            return Some(parent.to_path_buf());
        }
        None
    }

    pub fn scan_bib_files(dir: &Path) -> Vec<PathBuf> {
        let Ok(entries) = fs::read_dir(dir) else {
            return Vec::new();
        };
        let mut bib_files = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_file() && path.extension().is_some_and(|ext| ext == "bib") {
                let file_name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
                if !file_name.starts_with('.')
                    && !file_name.ends_with(".bak")
                    && !file_name.ends_with(".bak.bib")
                {
                    bib_files.push(path);
                }
            }
        }
        bib_files.sort();
        bib_files
    }

    pub fn discover_single_bib_file(dir: &Path) -> Option<PathBuf> {
        let files = Self::scan_bib_files(dir);
        if files.len() == 1 {
            files.into_iter().next()
        } else {
            None
        }
    }

    pub fn load_local_config(path: &Path) -> anyhow::Result<LocalConfig> {
        let content = fs::read_to_string(path)?;
        if path.extension().is_some_and(|ext| ext == "json") {
            Ok(serde_json::from_str(&content)?)
        } else {
            toml::from_str(&content)
                .or_else(|_| serde_json::from_str(&content))
                .map_err(|e| {
                    anyhow::anyhow!("Local config syntax error in {}: {}", path.display(), e)
                })
        }
    }

    pub fn save_local_config(project_dir: &Path, local: &LocalConfig) -> anyhow::Result<PathBuf> {
        let dir = project_dir.join(".config").join("dider");
        fs::create_dir_all(&dir)?;
        let file = dir.join("config.json");
        let content = serde_json::to_string_pretty(local)?;
        crate::fs_utils::replace_atomically(&file, content.as_bytes())?;
        Ok(file)
    }

    /// Writes one key into the project-local configuration. Every documented
    /// key is accepted under any of its spellings; unknown keys are rejected
    /// instead of being stored as inert extras. Paths get `~/` expanded;
    /// relative paths stay relative to the project directory.
    pub fn set_local(key: &str, value: &str, project_dir: &Path) -> anyhow::Result<PathBuf> {
        anyhow::ensure!(
            !is_nocfg(),
            "cannot modify configuration while --nocfg is active"
        );
        let canonical = canonical_config_key(key)
            .ok_or_else(|| anyhow::anyhow!("Unknown configuration key: '{key}'."))?;
        let file = project_dir
            .join(".config")
            .join("dider")
            .join("config.json");
        let mut local = if file.exists() {
            Self::load_local_config(&file).unwrap_or_default()
        } else {
            LocalConfig::default()
        };

        match canonical {
            "main_bib" => local.main_bib = Some(expand_tilde(value)),
            "shortcuts_bib" => local.shortcuts_bib = Some(expand_tilde(value)),
            "rewrite_keys" => local.rewrite_keys = Some(parse_bool(value, false)),
            "key_style" => local.key_style = Some(value.to_string()),
            "key_pattern" => local.key_pattern = Some(value.to_string()),
            "auto_enrich" => local.auto_enrich = Some(parse_bool(value, true)),
            "mark_enriched" => local.mark_enriched = Some(parse_bool(value, true)),
            "enable_cache" => local.enable_cache = Some(parse_bool(value, false)),
            "gemini_api_key" => local.gemini_api_key = Some(value.to_string()),
            "gemini_model" => {
                validate_gemini_model(value)?;
                local.gemini_model = Some(value.to_string());
            }
            "enable_ai" => local.enable_ai = Some(parse_bool(value, true)),
            "enable_web_search" => local.enable_web_search = Some(parse_bool(value, true)),
            "search_provider" => local.search_provider = Some(value.to_string()),
            other => anyhow::bail!("'{other}' cannot be set per project."),
        }
        Self::save_local_config(project_dir, &local)
    }

    pub fn load() -> Self {
        Self::load_strictly().unwrap_or_else(|e| {
            eprintln!("{}: {}", "Config Error".red().bold(), e);
            Self::default()
        })
    }

    pub fn save(&self) -> anyhow::Result<()> {
        anyhow::ensure!(
            !is_nocfg(),
            "cannot modify configuration while --nocfg is active"
        );
        let dir = Self::config_dir();
        fs::create_dir_all(&dir)?;
        let file = Self::config_file();
        let is_json = file.extension().is_some_and(|ext| ext == "json");
        let content = if is_json {
            serde_json::to_string_pretty(self)?
        } else {
            toml::to_string_pretty(self)?
        };
        crate::fs_utils::replace_atomically(&file, content.as_bytes())?;

        let json_file = dir.join("config.json");
        if json_file.exists() || is_json {
            let json_content = serde_json::to_string_pretty(self)?;
            crate::fs_utils::replace_atomically(&json_file, json_content.as_bytes())?;
        }
        Ok(())
    }

    pub fn get(key: &str) -> Option<String> {
        let config = Self::load();
        match key {
            "main_bib" => Some(config.main_bib.clone()),
            "global_main_bib" | "global_main" | "global-main" => {
                Some(config.global_main_bib.clone())
            }
            "local_path" => config
                .local_config_path
                .map(|p| p.to_string_lossy().to_string()),
            "is_local" | "local_active" => Some(config.local_config_path.is_some().to_string()),
            "shortcuts_bib" => Some(config.shortcuts_bib.clone()),
            "gemini_api_key" => Some(config.gemini_api_key.clone()),
            "enable_ai" => Some(config.enable_ai.to_string()),
            "enable_web_search" => Some(config.enable_web_search.to_string()),
            "search_provider" => Some(config.search_provider.clone()),
            "gemini_model" => Some(config.gemini_model.clone()),
            "rewrite_keys" => Some(config.rewrite_keys.to_string()),
            "key_style" => Some(config.key_style.clone()),
            "key_pattern" => Some(config.key_pattern.clone()),
            "auto_enrich" | "auto-enrich" => Some(config.auto_enrich.to_string()),
            "mark_enriched" | "mark-enriched" => Some(config.mark_enriched.to_string()),
            "enable_cache" | "enable-cache" | "cache" => Some(config.enable_cache.to_string()),
            _ => config.extra.get(key).map(|v| match v {
                serde_json::Value::String(s) => s.clone(),
                other => other.to_string(),
            }),
        }
    }

    pub fn set(key: &str, value: &str) -> anyhow::Result<()> {
        anyhow::ensure!(
            !is_nocfg(),
            "cannot modify configuration while --nocfg is active"
        );
        let file = Self::config_file();
        let _lock = crate::fs_utils::lock_file_exclusive(&file)?;
        let mut config = Self::load_strictly()?;
        match key {
            "main_bib" => config.main_bib = value.to_string(),
            "shortcuts_bib" => config.shortcuts_bib = value.to_string(),
            "gemini_api_key" => config.gemini_api_key = value.to_string(),
            "enable_ai" => config.enable_ai = parse_bool(value, true),
            "enable_web_search" => config.enable_web_search = parse_bool(value, true),
            "search_provider" => config.search_provider = value.to_string(),
            "gemini_model" => {
                validate_gemini_model(value)?;
                config.gemini_model = value.to_string();
            }
            "rewrite_keys" => config.rewrite_keys = parse_bool(value, false),
            "key_style" => config.key_style = value.to_string(),
            "key_pattern" => config.key_pattern = value.to_string(),
            "auto_enrich" | "auto-enrich" => config.auto_enrich = parse_bool(value, true),
            "mark_enriched" | "mark-enriched" => config.mark_enriched = parse_bool(value, true),
            "enable_cache" | "enable-cache" | "cache" => {
                config.enable_cache = parse_bool(value, false)
            }
            _ => {
                config.extra.insert(
                    key.to_string(),
                    serde_json::Value::String(value.to_string()),
                );
            }
        }
        config.save()
    }

    pub fn gemini_api_key_resolved() -> Option<String> {
        if is_nocfg() {
            return None;
        }
        if let Ok(key) = std::env::var("GEMINI_API_KEY") {
            let key = key.trim();
            if !key.is_empty() {
                return Some(key.to_string());
            }
        }
        if let Ok(key) = std::env::var("GOOGLE_API_KEY") {
            let key = key.trim();
            if !key.is_empty() {
                return Some(key.to_string());
            }
        }

        let config = Self::load();
        let cfg_key = config.gemini_api_key.trim();
        if !cfg_key.is_empty() {
            return Some(cfg_key.to_string());
        }

        for sys_file in Self::gemini_key_candidate_files() {
            if sys_file.exists()
                && let Ok(key) = fs::read_to_string(&sys_file)
            {
                let key = key.trim();
                if !key.is_empty() {
                    return Some(key.to_string());
                }
            }
        }

        None
    }

    pub fn ai_enabled() -> bool {
        if is_nocfg() {
            return false;
        }
        Self::load().enable_ai && Self::gemini_api_key_resolved().is_some()
    }

    pub fn web_search_enabled() -> bool {
        Self::load().enable_web_search
    }

    pub fn rewrite_keys_enabled() -> bool {
        Self::load().rewrite_keys
    }

    pub fn key_style_resolved() -> String {
        let config = Self::load();
        let style = config.key_style.trim();
        if style.eq_ignore_ascii_case("custom") && !config.key_pattern.trim().is_empty() {
            return config.key_pattern;
        }
        if style.is_empty() {
            "specs".to_string()
        } else {
            style.to_string()
        }
    }

    #[allow(dead_code)]
    pub fn auto_enrich_enabled() -> bool {
        Self::load().auto_enrich
    }

    #[allow(dead_code)]
    pub fn mark_enriched_enabled() -> bool {
        Self::load().mark_enriched
    }

    #[allow(dead_code)]
    pub fn cache_enabled() -> bool {
        Self::load().enable_cache
    }

    #[allow(dead_code)]
    pub fn key_pattern_resolved() -> String {
        Self::load().key_pattern
    }
}

fn parse_bool(value: &str, default: bool) -> bool {
    match value.trim().to_lowercase().as_str() {
        "true" | "1" | "on" | "yes" => true,
        "false" | "0" | "off" | "no" => false,
        _ => default,
    }
}

/// Maps every accepted spelling of a configuration key (`main`, `main-bib`,
/// `main_bib`, ...) to its canonical snake_case name, or `None` if unknown.
pub fn canonical_config_key(key: &str) -> Option<&'static str> {
    Some(
        match key.trim().to_ascii_lowercase().replace('-', "_").as_str() {
            "main" | "main_bib" => "main_bib",
            "shortcuts" | "shortcuts_bib" => "shortcuts_bib",
            "key" | "gemini_api_key" | "gemini_key" => "gemini_api_key",
            "ai" | "enable_ai" => "enable_ai",
            "web_search" | "enable_web_search" => "enable_web_search",
            "search_provider" => "search_provider",
            "gemini_model" => "gemini_model",
            "rewrite_keys" => "rewrite_keys",
            "key_style" => "key_style",
            "key_pattern" => "key_pattern",
            "auto_enrich" => "auto_enrich",
            "mark_enriched" => "mark_enriched",
            "cache" | "enable_cache" => "enable_cache",
            _ => return None,
        },
    )
}

/// Expands a leading `~/` to the home directory; other paths are unchanged.
pub fn expand_tilde(path: &str) -> String {
    if let Some(stripped) = path.strip_prefix("~/")
        && let Some(mut home) = dirs::home_dir()
    {
        home.push(stripped);
        return home.to_string_lossy().to_string();
    }
    path.to_string()
}

fn resolve_project_path(path_str: &str, project_dir: &std::path::Path) -> String {
    let expanded = expand_tilde(path_str);
    let p = std::path::Path::new(&expanded);
    if p.is_relative() {
        project_dir.join(p).to_string_lossy().to_string()
    } else {
        expanded
    }
}

#[cfg(test)]
pub static TEST_ENV_MUTEX: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[cfg(test)]
pub struct TestEnvGuard {
    key: &'static str,
    original: Option<String>,
}

#[cfg(test)]
impl TestEnvGuard {
    pub fn set(key: &'static str, val: impl AsRef<std::path::Path>) -> Self {
        let original = std::env::var(key).ok();
        // SAFETY: TestEnvGuard is acquired under TEST_ENV_MUTEX lock to serialize environment mutations
        unsafe {
            std::env::set_var(key, val.as_ref());
        }
        Self { key, original }
    }
}

#[cfg(test)]
impl Drop for TestEnvGuard {
    fn drop(&mut self) {
        // SAFETY: TestEnvGuard was acquired under TEST_ENV_MUTEX lock; restores original environment state
        unsafe {
            if let Some(ref orig) = self.original {
                std::env::set_var(self.key, orig);
            } else {
                std::env::remove_var(self.key);
            }
        }
    }
}

#[cfg(test)]
pub struct TestNocfgGuard {
    previous: bool,
}

#[cfg(test)]
impl TestNocfgGuard {
    pub fn set(nocfg: bool) -> Self {
        let previous = is_nocfg();
        set_nocfg(nocfg);
        Self { previous }
    }
}

#[cfg(test)]
impl Drop for TestNocfgGuard {
    fn drop(&mut self) {
        set_nocfg(self.previous);
    }
}

#[cfg(test)]
#[path = "config_tests.rs"]
mod tests;
