//! `dider undo`: swaps a file with its `<file>.bak` backup.
//!
//! The backup lives beside the resolved (symlink-followed) target, exactly
//! where `fs_utils::backup_before_rewrite` writes it. Undo exchanges the two
//! files, so the replaced version lands in the backup and a second undo
//! switches back.

use clap::Args;
use std::path::{Path, PathBuf};

#[derive(Args, Debug, Clone)]
pub struct UndoArgs {
    #[arg(help = "File to restore from its .bak backup")]
    pub file: String,
}

/// Upper bound on symlink hops when resolving a dangling link chain.
const MAX_LINK_HOPS: usize = 40;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UndoKind {
    /// File and backup were exchanged.
    Swapped,
    /// The file was missing; the backup was moved into its place.
    RestoredMissing,
    /// File and backup already hold the same bytes; nothing changed.
    Identical,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UndoReport {
    pub kind: UndoKind,
    pub target: PathBuf,
    pub backup: PathBuf,
}

pub fn run(file: &str) -> anyhow::Result<()> {
    let report = restore(Path::new(file))?;
    let target = crate::fs_utils::format_display_path(&report.target);
    let backup = crate::fs_utils::format_display_path(&report.backup);
    match report.kind {
        UndoKind::Swapped => {
            println!("Restored {target} from {backup}.");
            println!(
                "The replaced version is now in {backup}; run 'dider undo {file}' again to switch back."
            );
        }
        UndoKind::RestoredMissing => {
            println!("Restored missing {target} from {backup}.");
            println!("No backup remains, so a second undo has nothing to restore.");
        }
        UndoKind::Identical => {
            println!("{backup} is identical to {target}; nothing to undo.");
        }
    }
    Ok(())
}

/// Restores `path` from its backup, swapping the two files when both exist.
pub fn restore(path: &Path) -> anyhow::Result<UndoReport> {
    let target = undo_target(path)?;
    let backup = crate::fs_utils::backup_path(&target);
    let _lock = crate::fs_utils::lock_file_exclusive(&target)?;

    match std::fs::symlink_metadata(&backup) {
        Ok(meta) if meta.is_file() => {}
        Ok(_) => anyhow::bail!("backup {} is not a regular file", backup.display()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => anyhow::bail!(
            "no backup to restore for {}: {} does not exist",
            path.display(),
            crate::fs_utils::format_display_path(&backup)
        ),
        Err(e) => return Err(e.into()),
    }

    let kind = match std::fs::symlink_metadata(&target) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            std::fs::rename(&backup, &target)?;
            crate::fs_utils::sync_dir(parent_dir(&target))?;
            UndoKind::RestoredMissing
        }
        Err(e) => return Err(e.into()),
        Ok(meta) if !meta.is_file() => {
            anyhow::bail!("{} is not a regular file", target.display())
        }
        Ok(_) if std::fs::read(&target)? == std::fs::read(&backup)? => UndoKind::Identical,
        Ok(_) => {
            swap_files(&target, &backup)?;
            UndoKind::Swapped
        }
    };
    Ok(UndoReport {
        kind,
        target,
        backup,
    })
}

/// Resolves `path` to the file dider actually writes. A dangling symlink
/// is followed to its missing referent, so restoring a deleted file never
/// replaces the link.
fn undo_target(path: &Path) -> anyhow::Result<PathBuf> {
    let mut current = path.to_path_buf();
    // `0..=`: the final iteration resolves the referent a chain of exactly
    // MAX_LINK_HOPS links lands on.
    for _ in 0..=MAX_LINK_HOPS {
        if current.exists() {
            return Ok(current.canonicalize()?);
        }
        match std::fs::symlink_metadata(&current) {
            Ok(meta) if meta.file_type().is_symlink() => {
                let link = std::fs::read_link(&current)?;
                current = parent_dir(&current).join(link);
            }
            _ => return crate::fs_utils::resolved_write_target(&current),
        }
    }
    anyhow::bail!("too many levels of symbolic links: {}", path.display())
}

fn parent_dir(path: &Path) -> &Path {
    path.parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
}

/// Exchanges two files in the same directory. Uses a single atomic
/// `renameat2(RENAME_EXCHANGE)` on Linux and falls back to a staged swap
/// when the filesystem or platform does not support it.
fn swap_files(a: &Path, b: &Path) -> anyhow::Result<()> {
    #[cfg(target_os = "linux")]
    {
        use rustix::fs::{CWD, RenameFlags, renameat_with};
        use rustix::io::Errno;
        match renameat_with(CWD, a, CWD, b, RenameFlags::EXCHANGE) {
            Ok(()) => return crate::fs_utils::sync_dir(parent_dir(a)),
            Err(Errno::INVAL | Errno::NOSYS | Errno::NOTSUP) => {}
            Err(e) => return Err(std::io::Error::from(e).into()),
        }
    }
    swap_by_staging(a, b)
}

/// Crash-safe exchange without kernel support: the current content of `a`
/// is first made durable in a visible staging file beside it, so at every
/// step each version exists on disk under at least one name.
fn swap_by_staging(a: &Path, b: &Path) -> anyhow::Result<()> {
    use std::io::Write;
    let dir = parent_dir(a);
    let name = a.file_name().unwrap_or_default().to_string_lossy();
    let mut staging = tempfile::Builder::new()
        .prefix(&format!(".{name}.undo-"))
        .tempfile_in(dir)?;
    staging.write_all(&std::fs::read(a)?)?;
    staging
        .as_file()
        .set_permissions(std::fs::metadata(a)?.permissions())?;
    staging.as_file().sync_all()?;
    let (_file, staged) = staging.keep()?;
    crate::fs_utils::sync_dir(dir)?;

    if let Err(e) = std::fs::rename(b, a) {
        let _ = std::fs::remove_file(&staged);
        return Err(e.into());
    }
    std::fs::rename(&staged, b).map_err(|e| {
        anyhow::anyhow!(
            "restored {} but could not move its replaced version from {} to {}: {e}",
            a.display(),
            staged.display(),
            b.display()
        )
    })?;
    crate::fs_utils::sync_dir(dir)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn write(path: &Path, text: &str) {
        fs::write(path, text).unwrap();
    }

    fn read(path: &Path) -> String {
        fs::read_to_string(path).unwrap()
    }

    #[test]
    fn test_undo_swaps_and_second_undo_switches_back() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let dir = tempfile::tempdir().unwrap();
        let bib = dir.path().join("refs.bib");
        let bak = dir.path().join("refs.bib.bak");
        write(&bib, "@string{x = \"new\"}\n");
        write(&bak, "@string{x = \"old\"}\n");

        let report = restore(&bib).unwrap();
        assert_eq!(report.kind, UndoKind::Swapped);
        assert_eq!(report.target, bib.canonicalize().unwrap());
        assert_eq!(report.backup, bak.canonicalize().unwrap());
        assert_eq!(read(&bib), "@string{x = \"old\"}\n");
        assert_eq!(read(&bak), "@string{x = \"new\"}\n");

        assert_eq!(restore(&bib).unwrap().kind, UndoKind::Swapped);
        assert_eq!(read(&bib), "@string{x = \"new\"}\n");
        assert_eq!(read(&bak), "@string{x = \"old\"}\n");
        assert!(!dir.path().join("refs.bib.lock").exists());
    }

    #[test]
    fn test_undo_without_backup_fails_and_leaves_file() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let dir = tempfile::tempdir().unwrap();
        let tex = dir.path().join("paper.tex");
        write(&tex, "\\cite{a}\n");
        let err = restore(&tex).unwrap_err().to_string();
        assert!(err.contains("no backup to restore"), "{err}");
        assert!(err.contains("paper.tex.bak"), "{err}");
        assert_eq!(read(&tex), "\\cite{a}\n");

        let missing = dir.path().join("none.bib");
        assert!(restore(&missing).is_err());
        assert!(!missing.exists());
    }

    #[test]
    fn test_undo_identical_backup_changes_nothing() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let dir = tempfile::tempdir().unwrap();
        let bib = dir.path().join("refs.bib");
        let bak = dir.path().join("refs.bib.bak");
        write(&bib, "same\n");
        write(&bak, "same\n");
        assert_eq!(restore(&bib).unwrap().kind, UndoKind::Identical);
        assert_eq!(read(&bib), "same\n");
        assert_eq!(read(&bak), "same\n");
    }

    #[test]
    fn test_undo_restores_missing_file_from_backup() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let dir = tempfile::tempdir().unwrap();
        let bib = dir.path().join("refs.bib");
        let bak = dir.path().join("refs.bib.bak");
        write(&bak, "original\n");
        let report = restore(&bib).unwrap();
        assert_eq!(report.kind, UndoKind::RestoredMissing);
        assert_eq!(read(&bib), "original\n");
        assert!(!bak.exists());
        assert!(restore(&bib).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn test_undo_follows_symlink_and_keeps_link() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let dir = tempfile::tempdir().unwrap();
        let real_dir = dir.path().join("real");
        fs::create_dir(&real_dir).unwrap();
        let real = real_dir.join("main.bib");
        let link = dir.path().join("link.bib");
        write(&real, "current\n");
        write(&real_dir.join("main.bib.bak"), "previous\n");
        std::os::unix::fs::symlink(&real, &link).unwrap();

        let report = restore(&link).unwrap();
        assert_eq!(report.kind, UndoKind::Swapped);
        assert_eq!(report.target, real.canonicalize().unwrap());
        assert!(
            fs::symlink_metadata(&link)
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert_eq!(read(&link), "previous\n");
        assert_eq!(read(&real_dir.join("main.bib.bak")), "current\n");
        assert!(!dir.path().join("link.bib.bak").exists());
    }

    #[cfg(unix)]
    #[test]
    fn test_undo_through_dangling_symlink_restores_referent() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let dir = tempfile::tempdir().unwrap();
        let real_dir = dir.path().join("real");
        fs::create_dir(&real_dir).unwrap();
        let link = dir.path().join("link.bib");
        std::os::unix::fs::symlink("real/main.bib", &link).unwrap();
        write(&real_dir.join("main.bib.bak"), "previous\n");

        let report = restore(&link).unwrap();
        assert_eq!(report.kind, UndoKind::RestoredMissing);
        assert!(
            fs::symlink_metadata(&link)
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert_eq!(read(&real_dir.join("main.bib")), "previous\n");
    }

    #[cfg(unix)]
    #[test]
    fn test_staged_swap_exchanges_content_and_modes() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a.bib");
        let b = dir.path().join("a.bib.bak");
        write(&a, "new\n");
        write(&b, "old\n");
        fs::set_permissions(&a, fs::Permissions::from_mode(0o640)).unwrap();
        fs::set_permissions(&b, fs::Permissions::from_mode(0o600)).unwrap();

        swap_by_staging(&a, &b).unwrap();
        assert_eq!(read(&a), "old\n");
        assert_eq!(read(&b), "new\n");
        let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&a), 0o600);
        assert_eq!(mode(&b), 0o640);
        let leftovers: Vec<_> = fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(leftovers.len(), 2, "{leftovers:?}");
    }

    fn append(path: &Path, text: &str) {
        let mut content = read(path);
        content.push_str(text);
        write(path, &content);
    }

    fn format_in_place(path: &Path) {
        crate::commands::format::run_format_file(&path.to_string_lossy(), true, Some(false), None)
            .unwrap();
    }

    /// Each in-place rewrite refreshes the backup, so undo reverts exactly
    /// the most recent write, also after an earlier undo.
    #[test]
    fn test_undo_reverts_the_most_recent_write() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let dir = tempfile::tempdir().unwrap();
        let bib = dir.path().join("r.bib");
        write(&bib, "@string{j = \"J\"}\n@misc{aa,title={A},journal=j}\n");

        format_in_place(&bib);
        append(&bib, "@misc{bb,title={B}}\n");
        let before_second = read(&bib);
        format_in_place(&bib);
        let v2 = read(&bib);
        assert_ne!(v2, before_second);

        assert_eq!(restore(&bib).unwrap().kind, UndoKind::Swapped);
        assert_eq!(
            read(&bib),
            before_second,
            "undo must revert only the last write"
        );
        assert!(read(&bib).contains("@string{j"));

        // Undo again (back to v2), then a new write: undo reverts that write,
        // not the stale state the earlier undo left in the backup.
        restore(&bib).unwrap();
        assert_eq!(read(&bib), v2);
        append(&bib, "@misc{cc,title={C}}\n");
        let before_third = read(&bib);
        format_in_place(&bib);
        restore(&bib).unwrap();
        assert_eq!(read(&bib), before_third);
    }

    /// A rewrite that changes nothing keeps the backup of the last real write.
    #[test]
    fn test_noop_rewrite_keeps_undo_state() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let dir = tempfile::tempdir().unwrap();
        let bib = dir.path().join("r.bib");
        let original = "@misc{aa,title={A}}\n";
        write(&bib, original);
        format_in_place(&bib);
        let formatted = read(&bib);
        format_in_place(&bib);
        assert_eq!(read(&bib), formatted);
        assert_eq!(read(&dir.path().join("r.bib.bak")), original);
        restore(&bib).unwrap();
        assert_eq!(read(&bib), original);
    }

    #[cfg(unix)]
    #[test]
    fn test_undo_through_forty_link_dangling_chain_restores_referent() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let dir = tempfile::tempdir().unwrap();
        let real_dir = dir.path().join("real");
        fs::create_dir(&real_dir).unwrap();
        write(&real_dir.join("main.bib.bak"), "previous\n");
        // link0 -> link1 -> ... -> link39 -> real/main.bib (missing): 40 hops.
        for i in (0..40).rev() {
            let target = if i == 39 {
                "real/main.bib".to_string()
            } else {
                format!("link{}.bib", i + 1)
            };
            std::os::unix::fs::symlink(&target, dir.path().join(format!("link{i}.bib"))).unwrap();
        }

        let report = restore(&dir.path().join("link0.bib")).unwrap();
        assert_eq!(report.kind, UndoKind::RestoredMissing);
        assert!(
            fs::symlink_metadata(dir.path().join("link0.bib"))
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert_eq!(read(&real_dir.join("main.bib")), "previous\n");
        assert!(!real_dir.join("main.bib.bak").exists());
    }

    #[cfg(unix)]
    #[test]
    fn test_undo_symlink_loop_fails_and_preserves_links() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a.bib");
        let b = dir.path().join("b.bib");
        std::os::unix::fs::symlink("b.bib", &a).unwrap();
        std::os::unix::fs::symlink("a.bib", &b).unwrap();
        write(&dir.path().join("a.bib.bak"), "previous\n");

        let err = restore(&a).unwrap_err().to_string();
        assert!(err.contains("too many"), "{err}");
        for p in [&a, &b] {
            assert!(
                fs::symlink_metadata(p).unwrap().file_type().is_symlink(),
                "{} must stay a symlink",
                p.display()
            );
        }
        assert_eq!(read(&dir.path().join("a.bib.bak")), "previous\n");
        assert!(!dir.path().join("a.bib.lock").exists());
    }

    #[test]
    fn test_undo_refuses_directory_backup_and_leaves_files_untouched() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let dir = tempfile::tempdir().unwrap();
        let bib = dir.path().join("refs.bib");
        let bak = dir.path().join("refs.bib.bak");
        write(&bib, "new\n");
        fs::create_dir(&bak).unwrap();
        write(&bak.join("inside.txt"), "old\n");

        let err = restore(&bib).unwrap_err().to_string();
        assert!(err.contains("not a regular file"), "{err}");
        assert_eq!(read(&bib), "new\n");
        assert_eq!(read(&bak.join("inside.txt")), "old\n");
        assert!(!dir.path().join("refs.bib.lock").exists());
    }

    #[test]
    fn test_undo_refuses_directory_target_and_leaves_files_untouched() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let dir = tempfile::tempdir().unwrap();
        let bib = dir.path().join("refs.bib");
        fs::create_dir(&bib).unwrap();
        let bak = dir.path().join("refs.bib.bak");
        write(&bak, "old\n");

        let err = restore(&bib).unwrap_err().to_string();
        assert!(err.contains("not a regular file"), "{err}");
        assert!(bib.is_dir());
        assert_eq!(read(&bak), "old\n");
        assert!(!dir.path().join("refs.bib.lock").exists());
    }

    #[cfg(unix)]
    #[test]
    #[ignore = "design question: undo refuses a symlinked .bak via symlink_metadata instead of following it like the target link; following would swap with a file outside the directory (planted-link risk), refusing may be intended"]
    fn test_undo_follows_symlinked_backup_design_question() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let dir = tempfile::tempdir().unwrap();
        let bib = dir.path().join("refs.bib");
        let archive = dir.path().join("archive.bib");
        write(&bib, "new\n");
        write(&archive, "old\n");
        std::os::unix::fs::symlink("archive.bib", dir.path().join("refs.bib.bak")).unwrap();

        let report = restore(&bib).unwrap();
        assert_eq!(report.kind, UndoKind::Swapped);
        assert_eq!(read(&bib), "old\n");
        assert_eq!(read(&archive), "new\n");
        assert!(
            fs::symlink_metadata(dir.path().join("refs.bib.bak"))
                .unwrap()
                .file_type()
                .is_symlink()
        );
    }

    #[cfg(unix)]
    #[test]
    fn test_undo_swaps_contents_and_modes_including_readonly_target() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let bib = dir.path().join("refs.bib");
        let bak = dir.path().join("refs.bib.bak");
        write(&bib, "new\n");
        write(&bak, "old\n");
        fs::set_permissions(&bib, fs::Permissions::from_mode(0o444)).unwrap();
        fs::set_permissions(&bak, fs::Permissions::from_mode(0o600)).unwrap();

        assert_eq!(restore(&bib).unwrap().kind, UndoKind::Swapped);
        assert_eq!(read(&bib), "old\n");
        assert_eq!(read(&bak), "new\n");
        let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&bib), 0o600, "the restored content keeps its mode");
        assert_eq!(mode(&bak), 0o444, "the replaced content keeps its mode");
    }

    #[test]
    fn test_undo_preserves_exact_bytes() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let cases: &[(&[u8], &[u8])] = &[
            (b"", b"old"),
            (b"new", b""),
            (b"no trailing newline", b"old no trailing newline"),
            (b"a\r\nb\r\n", b"c\r\nd"),
            ("héllo 🌍\n".as_bytes(), b"@misc{x,title={{N}}}}\n"),
            (b"\x00\xff\xfe binary", b"\x01\x02"),
        ];
        let dir = tempfile::tempdir().unwrap();
        for (idx, (current, backup)) in cases.iter().enumerate() {
            let sub = dir.path().join(format!("case{idx}"));
            fs::create_dir(&sub).unwrap();
            let bib = sub.join("refs.bib");
            let bak = sub.join("refs.bib.bak");
            fs::write(&bib, *current).unwrap();
            fs::write(&bak, *backup).unwrap();

            assert_eq!(restore(&bib).unwrap().kind, UndoKind::Swapped, "case {idx}");
            assert_eq!(&fs::read(&bib).unwrap(), *backup, "case {idx} after undo");
            assert_eq!(&fs::read(&bak).unwrap(), *current, "case {idx} backup");
            assert_eq!(restore(&bib).unwrap().kind, UndoKind::Swapped, "case {idx}");
            assert_eq!(
                &fs::read(&bib).unwrap(),
                *current,
                "case {idx} switched back"
            );
        }

        let empty = dir.path().join("empty");
        fs::create_dir(&empty).unwrap();
        write(&empty.join("refs.bib"), "");
        write(&empty.join("refs.bib.bak"), "");
        assert_eq!(
            restore(&empty.join("refs.bib")).unwrap().kind,
            UndoKind::Identical
        );
    }

    #[test]
    fn test_undo_with_stale_lock_file_succeeds_and_removes_it() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let dir = tempfile::tempdir().unwrap();
        let bib = dir.path().join("refs.bib");
        write(&bib, "new\n");
        write(&dir.path().join("refs.bib.bak"), "old\n");
        // A lock file left behind by a crashed process must not block undo.
        write(&dir.path().join("refs.bib.lock"), "");

        assert_eq!(restore(&bib).unwrap().kind, UndoKind::Swapped);
        assert_eq!(read(&bib), "old\n");
        assert!(!dir.path().join("refs.bib.lock").exists());
    }

    #[test]
    fn test_undo_fails_when_lock_path_is_directory() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let dir = tempfile::tempdir().unwrap();
        let bib = dir.path().join("refs.bib");
        write(&bib, "new\n");
        write(&dir.path().join("refs.bib.bak"), "old\n");
        fs::create_dir(dir.path().join("refs.bib.lock")).unwrap();

        assert!(restore(&bib).is_err());
        assert_eq!(read(&bib), "new\n");
        assert_eq!(read(&dir.path().join("refs.bib.bak")), "old\n");
        assert!(dir.path().join("refs.bib.lock").is_dir());
    }

    #[test]
    fn test_undo_supports_unicode_and_long_filenames() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let dir = tempfile::tempdir().unwrap();
        let names = [
            "références 📚.bib".to_string(),
            format!("{}.bib", "x".repeat(200)),
        ];
        for (idx, name) in names.iter().enumerate() {
            let sub = dir.path().join(format!("case{idx}"));
            fs::create_dir(&sub).unwrap();
            let bib = sub.join(name);
            write(&bib, "new\n");
            write(&sub.join(format!("{name}.bak")), "old\n");

            assert_eq!(restore(&bib).unwrap().kind, UndoKind::Swapped, "{name}");
            assert_eq!(read(&bib), "old\n");
        }
    }

    #[cfg(unix)]
    #[test]
    fn test_undo_supports_non_utf8_filename() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        use std::os::unix::ffi::OsStrExt;
        let dir = tempfile::tempdir().unwrap();
        let target = dir
            .path()
            .join(std::ffi::OsStr::from_bytes(b"refs-\xff.bib"));
        let mut bak_name = b"refs-\xff.bib".to_vec();
        bak_name.extend_from_slice(b".bak");
        let bak = dir.path().join(std::ffi::OsStr::from_bytes(&bak_name));
        fs::write(&target, b"new").unwrap();
        fs::write(&bak, b"old").unwrap();

        assert_eq!(restore(&target).unwrap().kind, UndoKind::Swapped);
        assert_eq!(fs::read(&target).unwrap(), b"old");
        assert_eq!(fs::read(&bak).unwrap(), b"new");
    }

    fn format_to_output_file(input: &Path, output: &Path) {
        crate::commands::format::run_format_file_dest(
            &input.to_string_lossy(),
            crate::commands::format::FormatDestination::OutputFile {
                path: output.to_string_lossy().into_owned(),
                no_backup: false,
            },
            Some(false),
            None,
        )
        .unwrap();
    }

    #[test]
    fn test_undo_reverts_format_file_output_write() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let dir = tempfile::tempdir().unwrap();
        let input = dir.path().join("in.bib");
        let output = dir.path().join("out.bib");
        write(&input, "@misc{aa,title={A}}\n");
        write(&output, "previous output\n");

        format_to_output_file(&input, &output);
        let formatted = read(&output);
        assert_ne!(formatted, "previous output\n");
        assert_eq!(read(&dir.path().join("out.bib.bak")), "previous output\n");

        assert_eq!(restore(&output).unwrap().kind, UndoKind::Swapped);
        assert_eq!(read(&output), "previous output\n");
        assert_eq!(read(&dir.path().join("out.bib.bak")), formatted);
    }

    #[cfg(unix)]
    #[test]
    fn test_format_file_output_through_dangling_symlink_writes_referent() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let dir = tempfile::tempdir().unwrap();
        let real_dir = dir.path().join("real");
        fs::create_dir(&real_dir).unwrap();
        let input = dir.path().join("in.bib");
        write(&input, "@misc{aa,title={A}}\n");
        let link = dir.path().join("link.bib");
        std::os::unix::fs::symlink("real/out.bib", &link).unwrap();

        format_to_output_file(&input, &link);
        assert!(
            fs::symlink_metadata(&link)
                .unwrap()
                .file_type()
                .is_symlink(),
            "the output link must be kept"
        );
        assert!(read(&real_dir.join("out.bib")).contains("@misc{aa"));
        assert!(!real_dir.join("out.bib.bak").exists());
    }
}
