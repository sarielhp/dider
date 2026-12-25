#[cfg(test)]
use crate::config::Config;
use crate::formatter;
use crate::key_generator::KeyGenerator;
use crate::models::BibDatabase;

#[cfg(test)]
use anyhow::Context;
use std::path::Path;

/// One bibliography re-keyed in memory: what `bibfile format keys -i` writes.
pub(crate) struct Rekeyed {
    /// Entry keys before re-keying, in entry order.
    pub original_keys: Vec<String>,
    /// The re-keyed database; its entries are in the same order.
    pub db: BibDatabase,
    /// The formatted text, with `% former-key:` comments for renamed entries.
    pub formatted: String,
    /// `old -> new` lines, one per renamed key.
    #[cfg(test)]
    pub fix_log: Vec<String>,
}

/// Parses `content` (read from `path`) and re-keys it with `style`, without
/// touching the disk. Both `bibfile format keys` and `latex fix-keys` use it.
pub(crate) fn rekey_bib_text(content: &str, path: &Path, style: &str) -> anyhow::Result<Rekeyed> {
    let hint = path.to_string_lossy();
    let bib = crate::parser::parse_bib_with_hint(content, Some(&hint))
        .map_err(|e| anyhow::anyhow!("Failed to parse bib file: {:#}", e))?;
    let original_keys = bib.entries.iter().map(|e| e.key.clone()).collect();
    let (db, _fix_log) = KeyGenerator::rewrite_database(bib, style);
    let formatted = formatter::format_bibliography(&db);
    Ok(Rekeyed {
        original_keys,
        db,
        formatted,
        #[cfg(test)]
        fix_log: _fix_log,
    })
}

#[cfg(test)]
pub fn run(file_path: &str, in_place: bool, key_style: Option<String>) -> anyhow::Result<()> {
    if file_path.is_empty() {
        anyhow::bail!("Usage: dider clean format --rekey <file.bib> [-i] [--key-style <style>]");
    }

    let path = Path::new(file_path);
    if !path.exists() {
        anyhow::bail!("file not found: {}", file_path);
    }

    let resolved_path = crate::fs_utils::resolved_write_target(path)?;
    let _lock = if in_place {
        Some(crate::fs_utils::lock_file_exclusive(&resolved_path)?)
    } else {
        None
    };

    let content = std::fs::read_to_string(&resolved_path)
        .with_context(|| format!("failed to read bib file '{}'", resolved_path.display()))?;
    let style = key_style.unwrap_or_else(Config::key_style_resolved);
    let Rekeyed {
        formatted, fix_log, ..
    } = rekey_bib_text(&content, &resolved_path, &style)?;

    if in_place {
        crate::fs_utils::backup_before_rewrite(&resolved_path, formatted.as_bytes())?;
        crate::fs_utils::replace_atomically(&resolved_path, formatted.as_bytes())?;
        println!("Formatted {} in place.", file_path);
        let lines = crate::commands::format::rename_lines(&fix_log);
        for l in &lines {
            println!("{l}");
        }
    } else {
        print!("{}", formatted);
        let lines = crate::commands::format::rename_lines(&fix_log);
        for l in &lines {
            eprintln!("{l}");
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_format_keys_empty_and_missing_file_are_errors() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let err = run("", false, None).unwrap_err().to_string();
        assert!(err.contains("Usage: dider clean format --rekey"), "{err}");
        let err = run("/nonexistent/nope.bib", false, None)
            .unwrap_err()
            .to_string();
        assert!(
            err.contains("file not found: /nonexistent/nope.bib"),
            "{err}"
        );
    }

    #[test]
    fn test_format_keys_does_not_create_fix_bibliography() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let temp_dir = tempfile::tempdir().unwrap();
        let sub_dir = temp_dir.path().join("nested_bib");
        std::fs::create_dir_all(&sub_dir).unwrap();

        let bib_path = sub_dir.join("entries.bib");
        let initial_content = "@article{legacy_key,\n  title = {Another Paper},\n  author = {Bob Jones},\n  year = {2021}\n}\n";
        std::fs::write(&bib_path, initial_content).unwrap();

        let result = run(bib_path.to_str().unwrap(), true, Some("specs".to_string()));
        assert!(result.is_ok());

        assert!(
            !sub_dir.join(".fix_bibliography").exists(),
            ".fix_bibliography should no longer be created"
        );
        assert!(
            !sub_dir.join(".fix_bibliography.pending").exists(),
            ".fix_bibliography.pending should no longer be created"
        );
    }

    #[test]
    fn test_format_keys_writes_former_key_comment_in_bib() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let temp_dir = tempfile::tempdir().unwrap();
        let bib_path = temp_dir.path().join("entries.bib");
        let initial_content = "@article{knuth1984,\n  title = {Literate Programming},\n  author = {Donald E. Knuth},\n  year = {1984}\n}\n";
        std::fs::write(&bib_path, initial_content).unwrap();

        let result = run(bib_path.to_str().unwrap(), true, Some("specs".to_string()));
        assert!(result.is_ok());

        let formatted = std::fs::read_to_string(&bib_path).unwrap();
        assert!(
            formatted.contains("% former-key: knuth1984"),
            "Expected former-key comment in formatted bib, found:\n{}",
            formatted
        );
        assert!(formatted.contains("@article{k-lp-84,"));
        // The rewrite is undoable: the backup holds the state before it.
        let bak = temp_dir.path().join("entries.bib.bak");
        assert_eq!(std::fs::read_to_string(&bak).unwrap(), initial_content);
    }

    #[test]
    fn test_format_keys_without_in_place_preserves_file() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let temp_dir = tempfile::tempdir().unwrap();
        let bib_path = temp_dir.path().join("entries.bib");
        let initial_content = "@article{knuth1984,\n  title = {Literate Programming},\n  author = {Donald E. Knuth},\n  year = {1984}\n}\n";
        std::fs::write(&bib_path, initial_content).unwrap();
        run(bib_path.to_str().unwrap(), false, Some("specs".to_string())).unwrap();
        assert_eq!(std::fs::read_to_string(&bib_path).unwrap(), initial_content);
        assert!(!temp_dir.path().join("entries.bib.bak").exists());
    }

    #[test]
    fn test_format_keys_empty_file_in_place_stays_empty_without_backup() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let temp_dir = tempfile::tempdir().unwrap();
        let bib_path = temp_dir.path().join("empty.bib");
        std::fs::write(&bib_path, "").unwrap();
        run(bib_path.to_str().unwrap(), true, Some("specs".to_string())).unwrap();
        assert_eq!(std::fs::read_to_string(&bib_path).unwrap(), "");
        assert!(!temp_dir.path().join("empty.bib.bak").exists());
    }
}
