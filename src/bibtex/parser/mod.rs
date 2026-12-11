//! BibTeX parsing: the public load/parse API and engine selection.
//! The exact raw scanner (`raw`), former-key/comment handling
//! (`former_keys`) and the engine adapters (`engines`) are private
//! submodules re-exported here at their historical paths.

mod engines;

mod former_keys;

mod raw;

use anyhow::Context;

use crate::models::BibDatabase;

pub trait BibParser {
    fn parse(content: &str) -> anyhow::Result<BibDatabase>;
}

pub use engines::{BiblatexAdapter, NomAdapter};
pub use former_keys::{
    FormerKeysMap, extract_former_keys_map, is_former_key_comment, parse_former_keys_from_line,
};

#[allow(unused_imports)]
pub(crate) use engines::{
    RawMetadata, contains_ascii_case_insensitive, has_macros_or_metadata, has_unquoted_tag_values,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Engine {
    Biblatex,
    #[default]
    Nom,
    Auto,
}

static CONFIGURED_ENGINE: std::sync::OnceLock<Engine> = std::sync::OnceLock::new();

pub fn set_engine(engine: Engine) {
    let _ = CONFIGURED_ENGINE.set(engine);
}

pub fn active_engine() -> Engine {
    if let Some(&engine) = CONFIGURED_ENGINE.get() {
        return engine;
    }
    match std::env::var("DIDER_PARSER") {
        Ok(val) if !val.trim().is_empty() => match Engine::from_str(&val) {
            Ok(e) => e,
            Err(e) => {
                eprintln!("Warning: {} Defaulting to nom engine.", e);
                Engine::default()
            }
        },
        _ => Engine::default(),
    }
}

impl std::str::FromStr for Engine {
    type Err = anyhow::Error;

    fn from_str(engine: &str) -> anyhow::Result<Self> {
        match engine.to_lowercase().trim() {
            "biblatex" => Ok(Engine::Biblatex),
            "nom" | "nom-bibtex" | "nom_bibtex" => Ok(Engine::Nom),
            "auto" | "dual" => Ok(Engine::Auto),
            _ => Err(anyhow::anyhow!(
                "Unknown parser engine '{}'. Use 'biblatex', 'nom', or 'auto'.",
                engine
            )),
        }
    }
}

impl Engine {
    #[allow(clippy::should_implement_trait)]
    pub fn from_str(engine: &str) -> anyhow::Result<Self> {
        <Self as std::str::FromStr>::from_str(engine)
    }

    pub fn parse(&self, content: &str) -> anyhow::Result<BibDatabase> {
        match self {
            Engine::Biblatex => BiblatexAdapter::parse(content),
            Engine::Nom => NomAdapter::parse(content),
            Engine::Auto => match BiblatexAdapter::parse(content) {
                Ok(db) => Ok(db),
                Err(_) => NomAdapter::parse(content),
            },
        }
    }
}

pub fn parse_bib(content: &str) -> anyhow::Result<BibDatabase> {
    parse_bib_with_hint(content, None)
}

/// Parses BibTeX source. The source is first passed through
/// [`crate::source_cleanup::clean_entries`], so comments inside entries,
/// repeated fields and values missing their outer braces never make a
/// file unreadable; a one-line note on stderr says when that changed
/// anything.
pub fn parse_bib_with_hint(content: &str, file_hint: Option<&str>) -> anyhow::Result<BibDatabase> {
    let (cleaned, report) = crate::source_cleanup::clean_entries(content);
    if let Some(note) = report.note() {
        eprintln!(
            "Note: {}{note}; run 'dider bibfile fix' for details",
            file_hint.map(|f| format!("{f}: ")).unwrap_or_default()
        );
    }
    match active_engine().parse(&cleaned) {
        Ok(db) => Ok(db),
        Err(e) => {
            if let Some(diag) = crate::diagnostics::diagnose_bib_syntax(content, file_hint) {
                Err(anyhow::anyhow!("{diag}"))
            } else {
                Err(e)
            }
        }
    }
}

/// Reads and parses a BibTeX file from disk, automatically propagating the path
/// as a diagnostic hint for syntax error reporting.
pub fn load_bib_file(path: impl AsRef<std::path::Path>) -> anyhow::Result<BibDatabase> {
    let path = path.as_ref();
    let content = std::fs::read_to_string(path)
        .with_context(|| format!("failed to read bib file '{}'", path.display()))?;
    let path_str = path.to_string_lossy();
    parse_bib_with_hint(&content, Some(&path_str))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_engine_default_and_selection() {
        assert_eq!(Engine::default(), Engine::Nom);
        assert_eq!(Engine::from_str("biblatex").unwrap(), Engine::Biblatex);
        assert_eq!(Engine::from_str("nom").unwrap(), Engine::Nom);
        assert_eq!(Engine::from_str("auto").unwrap(), Engine::Auto);
        assert!(Engine::from_str("invalid").is_err());
    }

    #[test]
    fn test_load_bib_file() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let dir = tempfile::tempdir().unwrap();
        let valid_path = dir.path().join("valid.bib");
        std::fs::write(
            &valid_path,
            "@article{test2024,\n  author = {Alice},\n  title = {Paper},\n  year = {2024}\n}\n",
        )
        .unwrap();

        let db = load_bib_file(&valid_path).unwrap();
        assert_eq!(db.len(), 1);
        assert!(db.get("test2024").is_some());

        let legacy_path = dir.path().join("legacy.bib");
        std::fs::write(&legacy_path, "@article(test2024,\n  year = {2024}\n)\n").unwrap();
        let err = load_bib_file(&legacy_path).unwrap_err();
        assert!(err.to_string().contains("legacy delimiter"));

        let nonexistent = dir.path().join("does_not_exist.bib");
        assert!(load_bib_file(&nonexistent).is_err());
    }
}
