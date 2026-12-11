use anyhow::Context;
use std::path::Path;

pub fn run(keys: &[String], file_opt: Option<&str>, note: Option<&str>) -> anyhow::Result<()> {
    if keys.is_empty() {
        anyhow::bail!("Usage: dider bibfile verify <key>... [-f <target.bib>] [--note <note>]");
    }

    let target_path_str = match file_opt {
        Some(f) => f.to_string(),
        None => crate::config::Config::get("main_bib").unwrap_or_default(),
    };
    if target_path_str.is_empty() {
        if crate::config::is_nocfg() {
            anyhow::bail!(
                "--nocfg ignores main_bib; specify the bibliography with -f <target.bib>."
            );
        }
        eprintln!(
            "{}",
            crate::ui::hint("Run 'dider config set main <path>' or specify -f <target.bib>.")
        );
        anyhow::bail!("target file not specified and 'main_bib' not configured.");
    }

    let raw_path = Path::new(&target_path_str);
    if !raw_path.exists() {
        anyhow::bail!("file not found: {}", target_path_str);
    }
    if let Some(n) = note
        && !braces_balanced(n)
    {
        anyhow::bail!(
            "--note has unbalanced braces and would corrupt the bibliography; escape them as \\{{ and \\}} or fix the note"
        );
    }
    let target_path = crate::fs_utils::resolved_write_target(raw_path)?;
    let _lock = crate::fs_utils::lock_file_exclusive(&target_path)?;

    let mut db = crate::parser::load_bib_file(&target_path)
        .with_context(|| format!("failed to read target bib file '{}'", target_path.display()))
        .map_err(|e| anyhow::anyhow!("Failed to parse target bib: {:#}", e))?;

    let date_stamp = crate::enricher::current_date_stamp();
    let (verified, not_found) = stamp_manual(&mut db, keys, note, &date_stamp);

    if !verified.is_empty() {
        // Only the stamped fields may change: junk-field pruning belongs to
        // `fix --strip-junk-fields`, never to an attestation.
        let formatted = crate::formatter::format_bibliography_with_options(&db, false);
        let original = std::fs::read(&target_path)?;
        if original != formatted.as_bytes() {
            crate::fs_utils::backup_before_rewrite(&target_path, formatted.as_bytes())?;
            crate::fs_utils::replace_atomically(&target_path, formatted.as_bytes())?;
        }
        println!(
            "Verified {} entry/entries in {}:",
            verified.len(),
            target_path_str
        );
        for key in &verified {
            println!("  - [{}] stamped as MANUAL ({})", key, date_stamp);
        }
    }

    if !not_found.is_empty() {
        // Successful stamps above are already written; a missing key is
        // still an error so scripts can detect typos (matches `add key`).
        anyhow::bail!(
            "{} key(s) not found in {}: {}",
            not_found.len(),
            target_path_str,
            not_found.join(", ")
        );
    }

    Ok(())
}

/// Whether `note`'s braces balance (backslash-escaped braces do not count).
/// The note is emitted inside `dider_note = {...}`, so an unbalanced brace
/// would close the value early and corrupt the entry.
fn braces_balanced(note: &str) -> bool {
    let mut depth = 0i32;
    let mut chars = note.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                chars.next();
            }
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth < 0 {
                    return false;
                }
            }
            _ => {}
        }
    }
    depth == 0
}

/// Stamps each distinct key as manually verified. Returns the stamped keys
/// and the missing ones, both in first-mention order without repeats.
fn stamp_manual(
    db: &mut crate::models::BibDatabase,
    keys: &[String],
    note: Option<&str>,
    date_stamp: &str,
) -> (Vec<String>, Vec<String>) {
    let mut verified = Vec::new();
    let mut not_found = Vec::new();
    for key in keys {
        if verified.contains(key) || not_found.contains(key) {
            continue;
        }
        let Some(entry) = db.get_mut(key) else {
            not_found.push(key.clone());
            continue;
        };
        let fields = &mut entry.fields;
        fields.insert("dider_audit".to_string(), "MANUAL".to_string());
        fields.insert("dider_en".to_string(), date_stamp.to_string());
        if let Some(n) = note {
            fields.insert("dider_note".to_string(), n.to_string());
        }
        verified.push(key.clone());
    }
    (verified, not_found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_verify_marks_entry_manual() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let temp_dir = tempfile::tempdir().unwrap();
        let target_bib = temp_dir.path().join("target.bib");

        std::fs::write(
            &target_bib,
            "@misc{note-24, author = {Author}, title = {Sister In Law Note}, year = 2024}\n",
        )
        .unwrap();

        let keys = vec!["note-24".to_string()];
        let res = run(
            &keys,
            Some(target_bib.to_str().unwrap()),
            Some("Personal note from family"),
        );
        assert!(res.is_ok());

        let content = std::fs::read_to_string(&target_bib).unwrap();
        assert!(content.contains("dider_audit  = {MANUAL}"));
        assert!(content.contains("dider_note   = {Personal note from family}"));
    }

    #[test]
    fn test_verify_unknown_key_is_error_but_known_keys_are_stamped() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let temp_dir = tempfile::tempdir().unwrap();
        let target_bib = temp_dir.path().join("target.bib");
        std::fs::write(
            &target_bib,
            "@misc{known, author = {Author}, title = {Known}, year = 2024}\n",
        )
        .unwrap();

        let keys = vec!["known".to_string(), "nokey".to_string()];
        let res = run(&keys, Some(target_bib.to_str().unwrap()), None);
        let err = format!("{:#}", res.expect_err("missing key must be an error"));
        assert!(err.contains("nokey"), "{err}");

        let content = std::fs::read_to_string(&target_bib).unwrap();
        assert!(content.contains("dider_audit  = {MANUAL}"));
    }

    /// Regression: verify used `format_bibliography`, which prunes junk
    /// fields (biburl, timestamp, ...) from every entry in the file.
    #[test]
    fn test_verify_preserves_unrelated_content_and_backs_up() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let temp_dir = tempfile::tempdir().unwrap();
        let target_bib = temp_dir.path().join("target.bib");
        let original = "@comment{keep me}\n\
            @preamble{\"\\providecommand{\\SortNoop}[1]{}\"}\n\
            @string{jacm = \"Journal of the ACM\"}\n\n\
            % former-key: oldkey\n\
            @article{other, author = {A}, title = {T}, journal = jacm, year = 2020,\n\
              biburl = {https://dblp.org/rec/x}, timestamp = {Mon, 01 Jan 2020}}\n\n\
            @misc{note-24, author = {B}, title = {Note}, year = 2024}\n";
        std::fs::write(&target_bib, original).unwrap();

        let keys = vec!["note-24".to_string()];
        run(&keys, Some(target_bib.to_str().unwrap()), None).unwrap();

        let content = std::fs::read_to_string(&target_bib).unwrap();
        for needle in [
            "keep me",
            "\\SortNoop",
            "@string{jacm",
            "journal      = jacm",
            "% former-key: oldkey",
            "biburl",
            "timestamp",
            "dider_audit  = {MANUAL}",
        ] {
            assert!(
                content.contains(needle),
                "missing {needle:?} in:\n{content}"
            );
        }
        let backup = temp_dir.path().join("target.bib.bak");
        assert_eq!(std::fs::read_to_string(backup).unwrap(), original);
    }

    #[test]
    fn test_verify_is_idempotent_and_dedupes_keys() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let temp_dir = tempfile::tempdir().unwrap();
        let target_bib = temp_dir.path().join("target.bib");
        std::fs::write(
            &target_bib,
            "@misc{k, author = {A}, title = {T}, year = 2024, dider_note = {old}}\n",
        )
        .unwrap();
        let path = target_bib.to_str().unwrap();
        let keys = vec!["k".to_string(), "k".to_string()];
        run(&keys, Some(path), None).unwrap();
        let first = std::fs::read_to_string(&target_bib).unwrap();
        // Without --note an existing note is kept; the stamp appears once.
        assert!(first.contains("dider_note   = {old}"), "{first}");
        assert_eq!(first.matches("dider_audit").count(), 1);

        run(&keys, Some(path), None).unwrap();
        assert_eq!(std::fs::read_to_string(&target_bib).unwrap(), first);

        let mut db = crate::parser::load_bib_file(&target_bib).unwrap();
        let (verified, missing) = stamp_manual(&mut db, &keys, Some("n"), "2026-01-01");
        assert_eq!(verified, vec!["k".to_string()]);
        assert!(missing.is_empty());
    }

    #[test]
    fn test_verify_rejects_unbalanced_brace_note_without_writing() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        for note in ["see } brace", "see { brace", "a } @article{x,", "{ok}}"] {
            let temp_dir = tempfile::tempdir().unwrap();
            let target_bib = temp_dir.path().join("target.bib");
            let original = "@misc{k, author = {A}, title = {T}, year = 2024}\n";
            std::fs::write(&target_bib, original).unwrap();
            let res = run(
                &["k".to_string()],
                Some(target_bib.to_str().unwrap()),
                Some(note),
            );
            let err = format!("{:#}", res.expect_err("unbalanced note must be rejected"));
            assert!(err.contains("unbalanced braces"), "{note}: {err}");
            assert_eq!(
                std::fs::read_to_string(&target_bib).unwrap(),
                original,
                "note {note:?} must not be written"
            );
            assert!(!temp_dir.path().join("target.bib.bak").exists());
        }
    }

    #[test]
    fn test_verify_accepts_balanced_and_escaped_brace_notes() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        for (note, needle) in [
            ("see {Appendix} A", "dider_note   = {see {Appendix} A}"),
            (
                r"cost 50\% \{draft\}",
                r"dider_note   = {cost 50\% \{draft\}}",
            ),
        ] {
            let temp_dir = tempfile::tempdir().unwrap();
            let target_bib = temp_dir.path().join("target.bib");
            std::fs::write(
                &target_bib,
                "@misc{k, author = {A}, title = {T}, year = 2024}\n",
            )
            .unwrap();
            run(
                &["k".to_string()],
                Some(target_bib.to_str().unwrap()),
                Some(note),
            )
            .unwrap();
            let content = std::fs::read_to_string(&target_bib).unwrap();
            assert!(content.contains(needle), "{note}: {content}");
            let db = crate::parser::load_bib_file(&target_bib).unwrap();
            assert_eq!(db.get("k").unwrap().fields.get("dider_note").unwrap(), note);
        }
    }

    #[test]
    fn test_verify_without_keys_is_error() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let err = run(&[], Some("x.bib"), None).unwrap_err().to_string();
        assert!(err.contains("Usage: dider bibfile verify"), "{err}");
    }

    #[test]
    fn test_verify_missing_file_is_error() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let err = run(&["k".to_string()], Some("/nonexistent/nope.bib"), None)
            .unwrap_err()
            .to_string();
        assert!(
            err.contains("file not found: /nonexistent/nope.bib"),
            "{err}"
        );
    }

    #[test]
    fn test_verify_unknown_key_in_empty_file_writes_nothing() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let temp_dir = tempfile::tempdir().unwrap();
        let target_bib = temp_dir.path().join("empty.bib");
        std::fs::write(&target_bib, "").unwrap();
        let res = run(&["k".to_string()], Some(target_bib.to_str().unwrap()), None);
        assert!(res.is_err());
        assert_eq!(std::fs::read_to_string(&target_bib).unwrap(), "");
        assert!(!temp_dir.path().join("empty.bib.bak").exists());
    }

    #[test]
    #[ignore = "design question: citation-key lookup is exact-case in BibDatabase::get_mut (used by every command), while BibTeX cite keys are case-insensitive; deciding whether verify/add/extract should match keys case-insensitively is a cross-command design choice"]
    fn test_verify_key_lookup_is_case_insensitive() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let temp_dir = tempfile::tempdir().unwrap();
        let target_bib = temp_dir.path().join("target.bib");
        std::fs::write(
            &target_bib,
            "@misc{Knuth84, author = {A}, title = {T}, year = 1984}\n",
        )
        .unwrap();
        run(
            &["knuth84".to_string()],
            Some(target_bib.to_string_lossy().as_ref()),
            None,
        )
        .unwrap();
        assert!(
            std::fs::read_to_string(&target_bib)
                .unwrap()
                .contains("dider_audit")
        );
    }
}
