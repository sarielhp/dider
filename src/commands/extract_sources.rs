//! Source bibliography loading for the `extract` commands, plus the guard
//! that recognises a protected (configured main) bibliography under any
//! spelling. Child module of `commands::extract`.

use super::sync::merge_all_headers;
use crate::config::Config;
use crate::models::BibDatabase;
use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};

/// Returns `true` when `target_path` is one of the configured, protected
/// bibliographies: the (possibly local) `main_bib`, the global `main_bib`, or
/// `shortcuts_bib`.
pub fn is_target_main_bib(target_path: &Path) -> anyhow::Result<bool> {
    is_protected_bib(target_path, &Config::load())
}

pub(crate) fn is_protected_bib(target_path: &Path, config: &Config) -> anyhow::Result<bool> {
    let current_dir = std::env::current_dir()?;
    let target_abs = absolute_or_canonical(target_path, &current_dir);
    let protected = [
        &config.main_bib,
        &config.global_main_bib,
        &config.shortcuts_bib,
    ];
    Ok(protected
        .into_iter()
        .filter(|p| !p.is_empty())
        .map(|p| absolute_or_canonical(Path::new(p), &current_dir))
        .any(|p| p == target_abs))
}

fn absolute_or_canonical(path: &Path, current_dir: &Path) -> PathBuf {
    if let Ok(canonical) = path.canonicalize() {
        return canonical;
    }
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        current_dir.join(path)
    };
    // A missing file in an existing (possibly symlinked) directory still
    // resolves through its parent, so `linkdir/main.bib` compares equal to
    // the real `main.bib` it names.
    if let (Some(parent), Some(name)) = (absolute.parent(), absolute.file_name())
        && let Ok(canonical_parent) = parent.canonicalize()
    {
        return canonical_parent.join(name);
    }
    normalize_path_lexically(&absolute)
}

/// Resolves `.` and `..` components without touching the filesystem, so
/// spellings like `sub/../main.bib` compare equal to `main.bib` even when
/// the file (or `sub`) does not exist.
fn normalize_path_lexically(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                let last_is_normal =
                    matches!(out.components().next_back(), Some(Component::Normal(_)));
                if last_is_normal {
                    out.pop();
                } else if !path.is_absolute() {
                    out.push(component.as_os_str());
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

pub fn load_sources(sources: &[String]) -> anyhow::Result<BibDatabase> {
    if sources.is_empty() {
        let (_path, db) = load_main_bib()?;
        return Ok(db);
    }

    let mut combined = BibDatabase::new();
    let mut seen_keys = HashSet::new();

    for src in sources {
        let path = Path::new(src);
        if !path.exists() {
            anyhow::bail!("Source bibliography file not found: {}", src);
        }
        let db = crate::parser::load_bib_file(path)
            .map_err(|e| anyhow::anyhow!("Failed to parse source bib {src}: {e:#}"))?;

        merge_all_headers(&db, &mut combined);

        for entry in db.entries {
            if !seen_keys.contains(&entry.key) {
                seen_keys.insert(entry.key.clone());
                combined.entries.push(entry);
            }
        }
    }

    Ok(combined)
}

/// The configured bibliography `latex extract` reads by default: the global
/// `main_bib` (`global_main_bib`), else the effective `main_bib`; empty when
/// neither is set.
pub(crate) fn configured_source_bib() -> String {
    let global_main = Config::get("global_main_bib").unwrap_or_default();
    if global_main.is_empty() {
        Config::get("main_bib").unwrap_or_default()
    } else {
        global_main
    }
}

pub(crate) fn load_main_bib() -> anyhow::Result<(PathBuf, BibDatabase)> {
    let main_bib_path = configured_source_bib();
    if main_bib_path.is_empty() {
        if crate::config::is_nocfg() {
            anyhow::bail!(
                "--nocfg ignores main_bib; remove --nocfg or extract with 'dider bibfile extract -s <file>'."
            );
        }
        if Config::exists() || Config::find_local_config_file().is_some() {
            eprintln!("{}", crate::ui::error("main_bib not configured."));
            eprintln!(
                "{}",
                crate::ui::hint("Run \"dider config set main <path>\".")
            );
        } else {
            eprintln!(
                "{}",
                crate::ui::hint("Configuration file does not exist. Run \"dider config init\".")
            );
        }
        anyhow::bail!("main_bib not configured");
    }

    let path = PathBuf::from(&main_bib_path);
    if !path.exists() {
        anyhow::bail!("Main bibliography file not found: {}", main_bib_path);
    }

    let db = crate::parser::load_bib_file(&path)
        .map_err(|e| anyhow::anyhow!("Failed to parse main bib file: {e:#}"))?;
    Ok((path, db))
}

pub(crate) fn load_or_init_target_bib(
    target_path: &Path,
    source_db: &BibDatabase,
) -> anyhow::Result<BibDatabase> {
    if target_path.exists() {
        crate::parser::load_bib_file(target_path)
            .map_err(|e| anyhow::anyhow!("Failed to parse target bib file: {e:#}"))
    } else {
        if let Some(parent) = target_path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)?;
        }
        // Macros are added later, restricted to those the extracted entries
        // actually reference (see `sync_macros_and_preambles`).
        let mut db = BibDatabase::new();
        db.preambles = source_db.preambles.clone();
        Ok(db)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Restores the process working directory on drop (under `TEST_ENV_MUTEX`).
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

    #[test]
    fn test_load_main_bib_under_nocfg_says_so_clearly() {
        let _lock = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let global = tempfile::tempdir().unwrap();
        let work = tempfile::tempdir().unwrap();
        let _env = crate::config::TestEnvGuard::set("DIDER_CONFIG_DIR", global.path());
        let _cwd = CwdGuard::enter(work.path());
        let _nocfg = crate::config::TestNocfgGuard::set(true);
        let err = load_main_bib().unwrap_err().to_string();
        assert!(err.contains("--nocfg ignores main_bib"), "{err}");
        assert!(err.contains("remove --nocfg"), "{err}");
    }

    #[test]
    fn test_load_main_bib_without_config_points_at_init() {
        let _lock = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let _nocfg = crate::config::TestNocfgGuard::set(false);
        let global = tempfile::tempdir().unwrap();
        let work = tempfile::tempdir().unwrap();
        let _env = crate::config::TestEnvGuard::set("DIDER_CONFIG_DIR", global.path());
        let _cwd = CwdGuard::enter(work.path());
        let err = load_main_bib().unwrap_err().to_string();
        assert!(err.contains("main_bib not configured"), "{err}");
    }
}
