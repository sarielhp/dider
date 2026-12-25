use crate::config::Config;
use regex::Regex;
use std::collections::HashMap;
use std::path::Path;
use std::sync::LazyLock;

static STRING_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?i)@string\s*[\{\(]\s*([^=\s]+)\s*=\s*(?:\{((?:[^{}]|\{[^{}]*\})*)\}|"([^"]*)"|([a-zA-Z0-9_]+))\s*[\}\)]"#,
    )
    .expect("valid STRING_RE regex")
});

static PREAMBLE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?i)@preamble\s*[\{\(]\s*(?:\{((?:[^{}]|\{[^{}]*\})*)\}|"([^"]*)")\s*[\}\)]"#)
        .expect("valid PREAMBLE_RE regex")
});

#[derive(Default, Clone)]
pub struct ShortcutRegistry {
    pub file_path: String,
    pub registry: HashMap<String, String>,
    pub canonical_keys: HashMap<String, String>,
    pub reverse_registry: HashMap<String, String>,
    pub preambles: Vec<String>,
}

impl ShortcutRegistry {
    pub fn load(path: Option<String>) -> Self {
        let file_path = path.unwrap_or_else(|| Config::get("shortcuts_bib").unwrap_or_default());
        let mut registry = ShortcutRegistry {
            file_path: file_path.clone(),
            registry: HashMap::new(),
            canonical_keys: HashMap::new(),
            reverse_registry: HashMap::new(),
            preambles: Vec::new(),
        };
        registry.load_file();
        registry
    }

    fn load_file(&mut self) {
        if self.file_path.is_empty() {
            return;
        }
        let path = Path::new(&self.file_path);
        if !path.exists() {
            eprintln!(
                "Warning: configured shortcuts_bib '{}' not found.",
                self.file_path
            );
            return;
        }

        if let Ok(content) = std::fs::read_to_string(path) {
            self.parse_content(&content);
        }
    }

    pub fn has_key(&self, key: &str) -> bool {
        self.canonical_keys.contains_key(&key.to_ascii_lowercase())
    }

    pub fn get_canonical_key(&self, key: &str) -> Option<String> {
        self.canonical_keys.get(&key.to_ascii_lowercase()).cloned()
    }

    pub fn normalize_venue_field(&self, val: &str) -> Option<String> {
        let trimmed = val.trim();
        let inner = if trimmed.len() >= 2
            && ((trimmed.starts_with('{') && trimmed.ends_with('}'))
                || (trimmed.starts_with('"') && trimmed.ends_with('"')))
        {
            trimmed[1..trimmed.len() - 1].trim()
        } else {
            trimmed
        };
        if inner.is_empty() {
            return None;
        }
        if let Some(canonical) = self.get_canonical_key(inner) {
            return Some(canonical);
        }
        if let Some(canonical) = self.find_key_for(inner) {
            return Some(canonical);
        }
        None
    }

    /// Loads every `@string` and `@preamble` in `content`. The raw BibTeX
    /// pass handles `#` concatenations and arbitrarily nested braces; the
    /// regex scan is only a fallback for files the raw parser rejects.
    pub fn parse_content(&mut self, content: &str) {
        match crate::parser::NomAdapter::extract_raw_metadata(content, &HashMap::new()) {
            Some(meta) => {
                for (key, val) in meta.macros {
                    self.insert_macro(key, val);
                }
                for preamble in meta.preambles {
                    self.insert_preamble(&preamble);
                }
            }
            None => self.parse_content_with_regex(content),
        }
    }

    fn parse_content_with_regex(&mut self, content: &str) {
        for cap in STRING_RE.captures_iter(content) {
            let key = cap[1].trim().to_string();
            let val = cap
                .get(2)
                .or_else(|| cap.get(3))
                .or_else(|| cap.get(4))
                .map(|m| m.as_str().trim().to_string())
                .unwrap_or_default();
            self.insert_macro(key, val);
        }

        for cap in PREAMBLE_RE.captures_iter(content) {
            if let Some(val) = cap.get(1).or_else(|| cap.get(2)) {
                self.insert_preamble(val.as_str());
            }
        }
    }

    fn insert_macro(&mut self, key: String, val: String) {
        self.canonical_keys
            .insert(key.to_ascii_lowercase(), key.clone());
        self.reverse_registry
            .insert(Self::normalize_venue(&val), key.clone());
        self.registry.insert(key, val);
    }

    fn insert_preamble(&mut self, text: &str) {
        let trimmed = text.trim();
        if !trimmed.is_empty() && !self.preambles.iter().any(|p| p == trimmed) {
            self.preambles.push(trimmed.to_string());
        }
    }

    pub fn find_key_for(&self, venue_name: &str) -> Option<String> {
        self.reverse_registry
            .get(&Self::normalize_venue(venue_name))
            .cloned()
    }

    fn normalize_venue(name: &str) -> String {
        name.to_lowercase()
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_shortcut_registry_quoted_parentheses_nested_braces() {
        let mut registry = ShortcutRegistry::default();
        let content = r#"
@string{DCG = "Discrete & Computational Geometry"}
@string(LNCS = {Lecture Notes in Computer Science})
@string{SIGGRAPH = {ACM {SIGGRAPH}}}
@string{bare = bare_venue}
"#;
        registry.parse_content(content);

        assert_eq!(
            registry.registry.get("DCG").map(String::as_str),
            Some("Discrete & Computational Geometry")
        );
        assert_eq!(
            registry.registry.get("LNCS").map(String::as_str),
            Some("Lecture Notes in Computer Science")
        );
        assert_eq!(
            registry.registry.get("SIGGRAPH").map(String::as_str),
            Some("ACM {SIGGRAPH}")
        );
        assert_eq!(
            registry.registry.get("bare").map(String::as_str),
            Some("bare_venue")
        );

        assert_eq!(
            registry
                .find_key_for("Discrete & Computational Geometry")
                .as_deref(),
            Some("DCG")
        );
        assert_eq!(
            registry
                .find_key_for("Lecture Notes in Computer Science")
                .as_deref(),
            Some("LNCS")
        );
        assert_eq!(
            registry.find_key_for("ACM SIGGRAPH").as_deref(),
            Some("SIGGRAPH")
        );
    }

    #[test]
    fn test_shortcut_registry_concatenations_and_deep_nesting() {
        let mut registry = ShortcutRegistry::default();
        let content = r#"
@string{SOCG = "Proc. Sympos. Comput. Geom."}
@string{SOCG_1991 = SOCG # ", 1991"}
@string{DEEP = {A {B {C}} Journal}}
@string{IPL = "Inform. Process. Lett."}
"#;
        registry.parse_content(content);
        assert_eq!(
            registry.registry.get("SOCG_1991").map(String::as_str),
            Some("SOCG # \", 1991\"")
        );
        assert_eq!(
            registry.registry.get("DEEP").map(String::as_str),
            Some("A {B {C}} Journal")
        );
        assert!(registry.has_key("socg_1991"));
        assert!(registry.has_key("ipl"));
        assert_eq!(
            registry.find_key_for("A B C Journal").as_deref(),
            Some("DEEP")
        );

        // Input the raw parser rejects still goes through the regex fallback.
        let mut fallback = ShortcutRegistry::default();
        fallback.parse_content("@string{OK = \"Fine\"}\n@string{BROKEN = \"unterminated}\n");
        assert!(fallback.has_key("OK"));
    }

    #[test]
    fn test_padded_braced_shortcut_matches_unpadded_venue() {
        let mut registry = ShortcutRegistry::default();
        registry.parse_content(
            "@string{SOCG = {Proc. Annu. Sympos. Comput. Geom. }}\n@string{X = { Foo }}\n",
        );
        // Written text keeps its padding...
        assert_eq!(
            registry.registry.get("SOCG").map(String::as_str),
            Some("Proc. Annu. Sympos. Comput. Geom. ")
        );
        assert_eq!(
            registry.registry.get("X").map(String::as_str),
            Some(" Foo ")
        );
        // ...but venue matching ignores padding and delimiters.
        assert_eq!(
            registry
                .find_key_for("Proc. Annu. Sympos. Comput. Geom.")
                .as_deref(),
            Some("SOCG")
        );
        assert_eq!(registry.find_key_for("Foo").as_deref(), Some("X"));
        assert_eq!(
            registry
                .normalize_venue_field("{Proc. Annu. Sympos. Comput. Geom. }")
                .as_deref(),
            Some("SOCG")
        );
        assert_eq!(
            registry.normalize_venue_field(" Foo ").as_deref(),
            Some("X")
        );
    }

    #[test]
    fn test_normalize_venue_field() {
        let mut registry = ShortcutRegistry::default();
        let content = r#"
@string{ALGORITHMICA = "Algorithmica"}
@string{DCG = "Discrete & Computational Geometry"}
"#;
        registry.parse_content(content);

        assert_eq!(
            registry.normalize_venue_field("ALGORITHMICA").as_deref(),
            Some("ALGORITHMICA")
        );
        assert_eq!(
            registry.normalize_venue_field("{ALGORITHMICA}").as_deref(),
            Some("ALGORITHMICA")
        );
        assert_eq!(
            registry.normalize_venue_field("algorithmica").as_deref(),
            Some("ALGORITHMICA")
        );
        assert_eq!(
            registry.normalize_venue_field("{algorithmica}").as_deref(),
            Some("ALGORITHMICA")
        );
        assert_eq!(
            registry
                .normalize_venue_field("{Discrete & Computational Geometry}")
                .as_deref(),
            Some("DCG")
        );
        assert_eq!(registry.normalize_venue_field("Unknown Journal"), None);
    }

    #[test]
    fn test_shortcut_registry_parses_preambles() {
        let mut registry = ShortcutRegistry::default();
        let content = r#"
@preamble{" \providecommand{\CNFX}[1]{ {\em{\textrm{(#1)}}}} "}
@preamble{ " \providecommand{\Erdos}{Erd{\H o}s} " }
@string{IPL = "Inform. Process. Lett."}
"#;
        registry.parse_content(content);
        assert_eq!(registry.preambles.len(), 2);
        assert!(registry.preambles[0].contains("CNFX"));
        assert!(registry.preambles[1].contains("Erdos"));
    }

    #[test]
    fn test_shortcut_registry_case_insensitive_o1_lookup() {
        let mut registry = ShortcutRegistry::default();
        let content = r#"
@string{IEEE_J_CAD = "{IEEE} Transactions on Computer-Aided Design"}
@string{SICOMP = "SIAM Journal on Computing"}
"#;
        registry.parse_content(content);

        assert!(registry.has_key("IEEE_J_CAD"));
        assert!(registry.has_key("ieee_j_cad"));
        assert!(registry.has_key("Ieee_J_Cad"));
        assert!(!registry.has_key("nonexistent_key"));

        assert_eq!(
            registry.get_canonical_key("ieee_j_cad").as_deref(),
            Some("IEEE_J_CAD")
        );
        assert_eq!(
            registry.get_canonical_key("sicomp").as_deref(),
            Some("SICOMP")
        );
        assert_eq!(registry.get_canonical_key("unknown"), None);
    }

    #[test]
    fn test_normalize_venue_field_single_quote_does_not_panic() {
        let registry = ShortcutRegistry::default();
        assert_eq!(registry.normalize_venue_field("\""), None);
        assert_eq!(registry.normalize_venue_field("\"\""), None);
        assert_eq!(registry.normalize_venue_field("{}"), None);
    }
}
