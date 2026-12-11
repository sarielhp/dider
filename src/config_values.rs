//! Value validation and parsing for configuration settings.

/// The model name is interpolated into the API URL, so global and
/// project-local settings both accept only `[A-Za-z0-9._-]+`.
pub(crate) fn validate_gemini_model(value: &str) -> anyhow::Result<()> {
    anyhow::ensure!(
        !value.is_empty()
            && value
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_' || c == '-'),
        "invalid gemini_model: only alphanumeric characters, '.', '_', and '-' are allowed"
    );
    Ok(())
}
/// The documented providers (`config set`) are duckduckgo, serper, and
/// brave; anything else is a typo that would otherwise be stored inertly.
pub(crate) fn validate_search_provider(value: &str) -> anyhow::Result<String> {
    let normalized = value.trim().to_ascii_lowercase();
    anyhow::ensure!(
        matches!(normalized.as_str(), "duckduckgo" | "serper" | "brave"),
        "invalid search_provider '{value}': expected duckduckgo, serper, or brave"
    );
    Ok(normalized)
}

/// Parses a boolean setting value. Anything outside the accepted
/// spellings is a type error: silently substituting a default (or false)
/// turned typos such as `banana` or `2` into the opposite setting.
pub(crate) fn parse_bool(value: &str, key: &str) -> anyhow::Result<bool> {
    match value.trim().to_lowercase().as_str() {
        "true" | "1" | "on" | "yes" => Ok(true),
        "false" | "0" | "off" | "no" => Ok(false),
        _ => anyhow::bail!(
            "invalid boolean value '{value}' for {key}: expected true/false, on/off, 1/0, or yes/no"
        ),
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

/// Expands a leading `~` or `~/` to the home directory; other paths are
/// unchanged.
pub fn expand_tilde(path: &str) -> String {
    if path == "~"
        && let Some(home) = dirs::home_dir()
    {
        return home.to_string_lossy().to_string();
    }
    if let Some(stripped) = path.strip_prefix("~/")
        && let Some(mut home) = dirs::home_dir()
    {
        home.push(stripped);
        return home.to_string_lossy().to_string();
    }
    path.to_string()
}

pub(crate) fn resolve_project_path(path_str: &str, project_dir: &std::path::Path) -> String {
    if path_str.is_empty() {
        return String::new();
    }
    let expanded = expand_tilde(path_str);
    let p = std::path::Path::new(&expanded);
    if p.is_relative() {
        project_dir.join(p).to_string_lossy().to_string()
    } else {
        expanded
    }
}
