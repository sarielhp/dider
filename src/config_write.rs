//! Configuration writes: locked global/local `set`, saving, and comment-preserving TOML edits.

use super::values::{
    canonical_config_key, expand_tilde, parse_bool, validate_gemini_model, validate_search_provider,
};
use super::{Config, LocalConfig, is_nocfg};
use colored::Colorize;
use std::fs;
use std::path::{Path, PathBuf};

impl Config {
    pub fn save_local_config(project_dir: &Path, local: &LocalConfig) -> anyhow::Result<PathBuf> {
        let dir = project_dir.join(".config").join("dider");
        fs::create_dir_all(&dir)?;
        let file = dir.join("config.json");
        let content = serde_json::to_string_pretty(local)?;
        crate::fs_utils::replace_atomically(&file, content.as_bytes())?;
        Ok(file)
    }

    /// Writes one key into the project-local configuration. Every documented
    /// key is accepted under any of its spellings; unknown keys, invalid
    /// booleans, and invalid enum/model values are rejected before anything
    /// is touched. Paths get `~/` expanded; relative paths stay relative to
    /// the project directory. An empty string removes the local override.
    ///
    /// The read-modify-write runs under the same file lock as a global
    /// `set`, and starts from whichever local file discovery finds in the
    /// project (`.dider/config.toml` included): its keys are migrated into
    /// the canonical `.config/dider/config.json` instead of being shadowed
    /// by a one-key file. A malformed existing file is an error naming it,
    /// never a silent reset to defaults.
    pub fn set_local(key: &str, value: &str, project_dir: &Path) -> anyhow::Result<PathBuf> {
        anyhow::ensure!(
            !is_nocfg(),
            "cannot modify configuration while --nocfg is active"
        );
        let canonical = canonical_config_key(key)
            .ok_or_else(|| anyhow::anyhow!("Unknown configuration key: '{key}'."))?;
        validate_local_value(canonical, value)?;
        let file = project_dir
            .join(".config")
            .join("dider")
            .join("config.json");
        let _lock = crate::fs_utils::lock_file_exclusive(&file)?;
        let mut local = match Self::find_local_config_in(project_dir) {
            Some(existing) => Self::load_local_config(&existing)?,
            None => LocalConfig::default(),
        };
        apply_local_value(&mut local, canonical, value)?;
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
        // Every spelling of a known key reads the same field; pseudo-keys
        // (`global_main_bib`, `local_path`, ...) are not canonical keys and
        // pass through unchanged.
        let canonical = canonical_config_key(key).unwrap_or(key);
        match canonical {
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
        let canonical = canonical_config_key(key).unwrap_or(key);
        let file = Self::config_file();
        let _lock = crate::fs_utils::lock_file_exclusive(&file)?;
        // The global layer only: loading the effective (local-overlaid)
        // config here would copy project-local overrides into the global
        // file on every unrelated `config set`.
        let mut config = Self::load_global_strictly()?;
        let (file_key, literal) = apply_global_value(&mut config, canonical, key, value)?;
        if save_global_toml_preserving_comments(&file, &config, &file_key, &literal)? {
            return Ok(());
        }
        config.save()
    }
}

/// Applies one global `set` to `config`, returning the key and TOML literal
/// a comment-preserving text edit should write for it. Booleans and enums
/// are type-checked; paths get `~/` expanded.
fn apply_global_value(
    config: &mut Config,
    canonical: &str,
    key: &str,
    value: &str,
) -> anyhow::Result<(String, String)> {
    let literal = match canonical {
        "main_bib" => {
            config.main_bib = expand_tilde(value);
            toml_string_literal(&config.main_bib)
        }
        "shortcuts_bib" => {
            config.shortcuts_bib = expand_tilde(value);
            toml_string_literal(&config.shortcuts_bib)
        }
        "gemini_api_key" => {
            config.gemini_api_key = value.to_string();
            toml_string_literal(value)
        }
        "enable_ai" => apply_bool(&mut config.enable_ai, value, canonical)?,
        "enable_web_search" => apply_bool(&mut config.enable_web_search, value, canonical)?,
        "search_provider" => {
            config.search_provider = validate_search_provider(value)?;
            toml_string_literal(&config.search_provider)
        }
        "gemini_model" => {
            validate_gemini_model(value)?;
            config.gemini_model = value.to_string();
            toml_string_literal(value)
        }
        "rewrite_keys" => apply_bool(&mut config.rewrite_keys, value, canonical)?,
        "key_style" => {
            config.key_style = value.to_string();
            toml_string_literal(value)
        }
        "key_pattern" => {
            config.key_pattern = value.to_string();
            toml_string_literal(value)
        }
        "auto_enrich" => apply_bool(&mut config.auto_enrich, value, canonical)?,
        "mark_enriched" => apply_bool(&mut config.mark_enriched, value, canonical)?,
        "enable_cache" => apply_bool(&mut config.enable_cache, value, canonical)?,
        _ => {
            config.extra.insert(
                key.to_string(),
                serde_json::Value::String(value.to_string()),
            );
            return Ok((key.to_string(), toml_string_literal(value)));
        }
    };
    Ok((canonical.to_string(), literal))
}

fn apply_bool(field: &mut bool, value: &str, key: &str) -> anyhow::Result<String> {
    let parsed = parse_bool(value, key)?;
    *field = parsed;
    Ok(bool_literal(parsed))
}

fn bool_literal(value: bool) -> String {
    if value {
        "true".to_string()
    } else {
        "false".to_string()
    }
}

/// Validates one `set_local` value by key type, before any file is touched.
fn validate_local_value(canonical: &str, value: &str) -> anyhow::Result<()> {
    match canonical {
        "rewrite_keys" | "auto_enrich" | "mark_enriched" | "enable_cache" | "enable_ai"
        | "enable_web_search" => parse_bool(value, canonical).map(|_| ()),
        "gemini_model" => validate_gemini_model(value),
        "search_provider" => validate_search_provider(value).map(|_| ()),
        _ => Ok(()),
    }
}

/// Applies one already-validated `set_local` value. Empty strings remove
/// the override (`None`), so the global value shows through again.
fn apply_local_value(local: &mut LocalConfig, canonical: &str, value: &str) -> anyhow::Result<()> {
    let path = (!value.is_empty()).then(|| expand_tilde(value));
    let text = (!value.is_empty()).then(|| value.to_string());
    match canonical {
        "main_bib" => local.main_bib = path,
        "shortcuts_bib" => local.shortcuts_bib = path,
        "rewrite_keys" => local.rewrite_keys = Some(parse_bool(value, canonical)?),
        "key_style" => local.key_style = text,
        "key_pattern" => local.key_pattern = text,
        "auto_enrich" => local.auto_enrich = Some(parse_bool(value, canonical)?),
        "mark_enriched" => local.mark_enriched = Some(parse_bool(value, canonical)?),
        "enable_cache" => local.enable_cache = Some(parse_bool(value, canonical)?),
        "gemini_api_key" => local.gemini_api_key = text,
        "gemini_model" => {
            validate_gemini_model(value)?;
            local.gemini_model = Some(value.to_string());
        }
        "enable_ai" => local.enable_ai = Some(parse_bool(value, canonical)?),
        "enable_web_search" => local.enable_web_search = Some(parse_bool(value, canonical)?),
        "search_provider" => local.search_provider = Some(validate_search_provider(value)?),
        other => anyhow::bail!("'{other}' cannot be set per project."),
    }
    Ok(())
}

fn toml_string_literal(value: &str) -> String {
    toml::Value::String(value.to_string()).to_string()
}

fn toml_key_literal(key: &str) -> String {
    let bare = !key.is_empty()
        && key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    if bare {
        key.to_string()
    } else {
        toml_string_literal(key)
    }
}

/// Writes one global key into an existing TOML file by editing only its
/// line, so comments and unrelated lines survive a `config set`. Returns
/// `false` (caller falls back to a full rewrite) for JSON files, missing
/// files, and anything the line edit cannot prove -- by re-parsing the
/// edited text and comparing it with the intended config -- to be exact.
fn save_global_toml_preserving_comments(
    file: &Path,
    config: &Config,
    key: &str,
    literal: &str,
) -> anyhow::Result<bool> {
    if !file.exists() || file.extension().is_some_and(|ext| ext == "json") {
        return Ok(false);
    }
    let Ok(content) = fs::read_to_string(file) else {
        return Ok(false);
    };
    let Some(edited) = update_toml_config_key(&content, key, literal) else {
        return Ok(false);
    };
    let Ok(parsed) = toml::from_str::<Config>(&edited) else {
        return Ok(false);
    };
    if parsed != *config {
        return Ok(false);
    }
    crate::fs_utils::replace_atomically(file, edited.as_bytes())?;
    let json_file = Config::config_dir().join("config.json");
    if json_file.exists() {
        let json_content = serde_json::to_string_pretty(config)?;
        crate::fs_utils::replace_atomically(&json_file, json_content.as_bytes())?;
    }
    Ok(true)
}

/// Replaces (or inserts) one top-level `key = literal` line in flat TOML
/// text, preserving every other line and a trailing comment on the edited
/// line. Unsupported shapes (multiline strings, JSON content, keys below
/// a table header) yield `None`; the caller verifies by re-parsing.
fn update_toml_config_key(content: &str, key: &str, literal: &str) -> Option<String> {
    if content.contains("\"\"\"")
        || content.contains("'''")
        || content.trim_start().starts_with('{')
    {
        return None;
    }
    let lines: Vec<&str> = content.split_inclusive('\n').collect();
    let mut insert_at: Option<usize> = None;
    for (index, line) in lines.iter().enumerate() {
        if toml_is_table_header(line.trim_start()) {
            insert_at = Some(index);
            break;
        }
        if let Some(eq) = toml_assignment_eq(line, key) {
            let mut edited: Vec<String> = lines.iter().map(|l| l.to_string()).collect();
            edited[index] = toml_replaced_line(line, eq, literal);
            return Some(edited.concat());
        }
    }
    let mut edited: Vec<String> = lines.iter().map(|l| l.to_string()).collect();
    match insert_at {
        Some(index) => edited.insert(index, format!("{} = {literal}\n", toml_key_literal(key))),
        None => {
            if edited.last().is_some_and(|l| !l.ends_with('\n')) {
                edited.push("\n".to_string());
            }
            edited.push(format!("{} = {literal}\n", toml_key_literal(key)));
        }
    }
    Some(edited.concat())
}

fn toml_is_table_header(trimmed_start: &str) -> bool {
    trimmed_start.starts_with('[') && trimmed_start.contains(']')
}

fn toml_replaced_line(line: &str, eq: usize, literal: &str) -> String {
    let body = line.trim_end_matches(['\r', '\n']);
    let comment = toml_trailing_comment(&body[eq + 1..])
        .map(|c| format!(" {c}"))
        .unwrap_or_default();
    let newline = if line.ends_with("\r\n") {
        "\r\n"
    } else if line.ends_with('\n') {
        "\n"
    } else {
        ""
    };
    format!("{} {literal}{comment}{newline}", &body[..=eq])
}

/// The `#` comment trailing the value in `value_part`, if any. A `#`
/// inside a quoted string does not start a comment.
fn toml_trailing_comment(value_part: &str) -> Option<String> {
    let mut in_single = false;
    let mut in_double = false;
    let mut escaped = false;
    let mut previous = ' ';
    for (index, ch) in value_part.char_indices() {
        match ch {
            '\\' if in_double && !escaped => escaped = true,
            '"' if !in_single && !escaped => {
                in_double = !in_double;
                escaped = false;
            }
            '\'' if !in_double && !escaped => in_single = !in_single,
            '#' if !in_single && !in_double && (previous == ' ' || previous == '\t') => {
                return Some(value_part[index..].trim_end().to_string());
            }
            _ => escaped = false,
        }
        previous = ch;
    }
    None
}

/// If `line` assigns `target` at top level, the byte index of its `=`.
fn toml_assignment_eq(line: &str, target: &str) -> Option<usize> {
    let body = line.trim_end_matches(['\r', '\n']);
    let indent = body.len() - body.trim_start().len();
    let rest = &body[indent..];
    let (found, after_key) = if rest.starts_with('"') || rest.starts_with('\'') {
        let quote = rest.chars().next()?;
        let end = rest[1..].find(quote)? + 1;
        (&rest[1..end], end + 1)
    } else {
        let end = rest
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '-'))
            .unwrap_or(rest.len());
        (&rest[..end], end)
    };
    if found != target {
        return None;
    }
    let after_spaces = rest[after_key..].trim_start();
    if !after_spaces.starts_with('=') {
        return None;
    }
    Some(body.len() - after_spaces.len())
}
