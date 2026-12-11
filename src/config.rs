use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

#[path = "config_env.rs"]
mod env;

#[path = "config_layer.rs"]
mod layer;

#[path = "config_values.rs"]
mod values;

#[path = "config_write.rs"]
mod write;

pub use values::{canonical_config_key, expand_tilde};

#[cfg(test)]
pub(crate) use values::{parse_bool, resolve_project_path};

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

#[cfg(test)]
#[path = "config_bug_hunt_tests.rs"]
mod bug_hunt_tests;

#[cfg(test)]
#[path = "config_bug_hunt2_tests.rs"]
mod bug_hunt2_tests;
