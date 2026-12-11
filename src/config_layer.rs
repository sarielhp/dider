//! Configuration layer discovery and loading (global and project-local).

use super::values::{expand_tilde, resolve_project_path, validate_gemini_model};
use super::{Config, LocalConfig, is_nocfg};
use std::fs;
use std::path::{Path, PathBuf};

/// Parses one configuration file, naming it in every error. A `.json` file
/// must be JSON; any other file is TOML (with a JSON-content fallback for
/// files written by older tools), and a failure reports the TOML error --
/// at the offending line -- not the fallback parser's error.
fn parse_config_content<T: serde::de::DeserializeOwned>(
    path: &Path,
    content: &str,
) -> anyhow::Result<T> {
    let syntax = |e: &dyn std::fmt::Display| {
        anyhow::anyhow!("Configuration syntax error in {}: {}", path.display(), e)
    };
    if path.extension().is_some_and(|ext| ext == "json") {
        return serde_json::from_str(content).map_err(|e| syntax(&e));
    }
    match toml::from_str(content) {
        Ok(value) => Ok(value),
        Err(toml_err) => serde_json::from_str(content).map_err(|_| syntax(&toml_err)),
    }
}

impl Config {
    pub fn config_dir() -> PathBuf {
        if let Ok(dir) = std::env::var("DIDER_CONFIG_DIR") {
            // Like DIDER_CACHE_PATH: surrounding whitespace is not part of
            // the directory name, and a whitespace-only value means unset.
            let trimmed = dir.trim();
            if !trimmed.is_empty() {
                return PathBuf::from(expand_tilde(trimmed));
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

    pub fn load_global_strictly() -> anyhow::Result<Self> {
        if is_nocfg() {
            return Ok(Self {
                enable_ai: false,
                ..Self::default()
            });
        }
        let file = Self::config_file();
        if !file.exists() {
            return Ok(Self::default());
        }
        let content = fs::read_to_string(&file).map_err(|e| {
            anyhow::anyhow!("failed to read configuration file {}: {e}", file.display())
        })?;
        let mut config: Self = parse_config_content(&file, &content)?;
        validate_gemini_model(&config.gemini_model).map_err(|e| {
            anyhow::anyhow!("Configuration syntax error in {}: {e}", file.display())
        })?;
        config.main_bib = expand_tilde(&config.main_bib);
        config.shortcuts_bib = expand_tilde(&config.shortcuts_bib);
        Ok(config)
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
        {
            // A discovered local file that does not parse is an error
            // naming the file, never a silent fall-through to the global
            // settings or to single-.bib discovery.
            let local_config = Self::load_local_config(&local_path)?;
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

    pub(crate) fn apply_local_config(&mut self, local: LocalConfig, local_path: &Path) {
        self.local_config_path = Some(local_path.to_path_buf());
        let project_dir =
            Self::local_project_dir_from_config(local_path).unwrap_or_else(|| PathBuf::from("."));

        // An empty string in a local file means "no local override" (the
        // state `config set <key> "" --local` writes): it must neither
        // become the project directory nor hide the global value.
        if let Some(mb) = local.main_bib.filter(|v| !v.is_empty()) {
            self.main_bib = resolve_project_path(&mb, &project_dir);
        }
        if let Some(sb) = local.shortcuts_bib.filter(|v| !v.is_empty()) {
            self.shortcuts_bib = resolve_project_path(&sb, &project_dir);
        }
        if let Some(rk) = local.rewrite_keys {
            self.rewrite_keys = rk;
        }
        if let Some(ks) = local.key_style.filter(|v| !v.is_empty()) {
            self.key_style = ks;
        }
        if let Some(kp) = local.key_pattern.filter(|v| !v.is_empty()) {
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
        if let Some(k) = local.gemini_api_key.filter(|v| !v.is_empty()) {
            self.gemini_api_key = k;
        }
        if let Some(m) = local.gemini_model.filter(|v| !v.is_empty()) {
            self.gemini_model = m;
        }
        if let Some(ai) = local.enable_ai {
            self.enable_ai = ai;
        }
        if let Some(ws) = local.enable_web_search {
            self.enable_web_search = ws;
        }
        if let Some(sp) = local.search_provider.filter(|v| !v.is_empty()) {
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

    /// The project-local candidate files of one directory, in discovery
    /// order: `.config/dider/` (JSON, then TOML), then `.dider/` likewise.
    fn local_config_candidates(project_dir: &Path) -> [PathBuf; 4] {
        [
            project_dir
                .join(".config")
                .join("dider")
                .join("config.json"),
            project_dir
                .join(".config")
                .join("dider")
                .join("config.toml"),
            project_dir.join(".dider").join("config.json"),
            project_dir.join(".dider").join("config.toml"),
        ]
    }

    /// The discovered local config file directly in `project_dir` (no
    /// walking), in the same order as [`Self::find_local_config_file_from`].
    pub fn find_local_config_in(project_dir: &Path) -> Option<PathBuf> {
        Self::local_config_candidates(project_dir)
            .into_iter()
            .find(|candidate| candidate.is_file())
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
            if let Some(found) = Self::find_local_config_in(curr) {
                return Some(found);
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
        let content = fs::read_to_string(path).map_err(|e| {
            anyhow::anyhow!(
                "failed to read local configuration file {}: {e}",
                path.display()
            )
        })?;
        let local: LocalConfig = parse_config_content(path, &content)?;
        if let Some(model) = &local.gemini_model {
            validate_gemini_model(model).map_err(|e| {
                anyhow::anyhow!("Configuration syntax error in {}: {e}", path.display())
            })?;
        }
        Ok(local)
    }
}
