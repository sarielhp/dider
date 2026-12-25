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

/// Whether `a` and `b` refer to the same file path (relative spellings, `..`
/// segments through missing directories, and symlinks included).
pub(crate) fn same_path(a: &Path, b: &Path) -> bool {
    let Ok(current_dir) = std::env::current_dir() else {
        return a == b;
    };
    absolute_or_canonical(a, &current_dir) == absolute_or_canonical(b, &current_dir)
}

/// Resolves `path` against `current_dir` for comparison purposes: existing
/// prefixes (symlinks included) are canonicalized, a dangling final symlink
/// is followed lexically, and any missing tail — including `..` spellings
/// through directories that do not exist yet, which the eventual write
/// would create and then traverse — is normalized against the resolved
/// ancestor. So `linkdir/nosuch/../main.bib` and `nosuch/../main.bib`
/// compare equal to the real `main.bib` they would overwrite.
pub(crate) fn absolute_or_canonical(path: &Path, current_dir: &Path) -> PathBuf {
    let mut candidate = if path.is_absolute() {
        path.to_path_buf()
    } else {
        current_dir.join(path)
    };
    for _ in 0..40 {
        if let Some(target) = final_symlink_target(&candidate, current_dir) {
            candidate = target;
            continue;
        }
        if let Ok(canonical) = candidate.canonicalize() {
            return canonical;
        }
        let Some(resolved) = resolve_through_existing_ancestor(&candidate) else {
            return normalize_path_lexically(&candidate);
        };
        if resolved == candidate {
            return resolved;
        }
        candidate = resolved;
    }
    normalize_path_lexically(&candidate)
}

/// The referent of `path` when its final component is a symlink (possibly
/// dangling, so `canonicalize` cannot resolve it), made absolute.
fn final_symlink_target(path: &Path, current_dir: &Path) -> Option<PathBuf> {
    let metadata = std::fs::symlink_metadata(path).ok()?;
    if !metadata.file_type().is_symlink() {
        return None;
    }
    let target = std::fs::read_link(path).ok()?;
    if target.is_absolute() {
        Some(target)
    } else {
        Some(path.parent().unwrap_or(current_dir).join(target))
    }
}

/// Resolves `candidate` through its longest existing ancestor directory
/// (canonicalized, symlinks followed), then appends the missing tail with
/// `.`/`..` normalized lexically against that ancestor.
fn resolve_through_existing_ancestor(candidate: &Path) -> Option<PathBuf> {
    let mut prefix = candidate.parent();
    while let Some(dir) = prefix {
        if let Ok(canonical_dir) = dir.canonicalize() {
            let suffix = candidate.strip_prefix(dir).ok()?;
            return Some(append_normalized_suffix(canonical_dir, suffix));
        }
        prefix = dir.parent();
    }
    None
}

fn append_normalized_suffix(mut resolved: PathBuf, suffix: &Path) -> PathBuf {
    for component in suffix.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                resolved.pop();
            }
            other => resolved.push(other.as_os_str()),
        }
    }
    resolved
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
                "--nocfg ignores main_bib; remove --nocfg or extract with 'dider latex extract --source <file>'."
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

    #[test]
    fn test_absolute_or_canonical_dotdot_through_missing_dir() {
        let dir = tempfile::tempdir().unwrap();
        let main = dir.path().join("main.bib");
        std::fs::write(&main, "@misc{a, title={A}}\n").unwrap();
        let cwd = dir.path().to_path_buf();
        let expected = main.canonicalize().unwrap();
        // Through a directory that does not exist (yet): canonicalize
        // alone fails, but a write would create it and traverse `..`.
        assert_eq!(
            absolute_or_canonical(&dir.path().join("nosuch/../main.bib"), &cwd),
            expected
        );
        assert_eq!(
            absolute_or_canonical(Path::new("nosuch/../main.bib"), &cwd),
            expected
        );
        // A genuinely new file resolves against its (missing) parent too.
        assert_eq!(
            absolute_or_canonical(&dir.path().join("new/out.bib"), &cwd),
            dir.path().canonicalize().unwrap().join("new/out.bib")
        );
    }

    #[cfg(unix)]
    #[test]
    fn test_absolute_or_canonical_symlink_dir_missing_component_dotdot() {
        let dir = tempfile::tempdir().unwrap();
        let main = dir.path().join("main.bib");
        std::fs::write(&main, "@misc{a, title={A}}\n").unwrap();
        std::os::unix::fs::symlink(dir.path(), dir.path().join("linkdir")).unwrap();
        let cwd = dir.path().to_path_buf();
        assert_eq!(
            absolute_or_canonical(&dir.path().join("linkdir/nosuch/../main.bib"), &cwd),
            main.canonicalize().unwrap()
        );
        // A dangling symlink whose referent is spelled through a missing
        // directory resolves to the same file.
        std::os::unix::fs::symlink("nosuch/../main.bib", dir.path().join("dangle.bib")).unwrap();
        assert_eq!(
            absolute_or_canonical(&dir.path().join("dangle.bib"), &cwd),
            main.canonicalize().unwrap()
        );
    }
}
