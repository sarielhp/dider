//! Environment-based resolution of configuration values (API keys and feature flags).

use super::{Config, is_nocfg};
use std::fs;
use std::path::PathBuf;

impl Config {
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
        if is_nocfg() || !crate::transport::current_policy().can_request_ai() {
            return false;
        }
        Self::load().enable_ai && Self::gemini_api_key_resolved().is_some()
    }

    pub fn web_search_enabled() -> bool {
        if !crate::transport::current_policy().can_request_web() {
            return false;
        }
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

    #[cfg(test)]
    pub fn cache_enabled() -> bool {
        Self::load().enable_cache
    }
}
