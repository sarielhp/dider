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

/// Resolves `path` to the file dider actually writes. Unlike
/// `fs_utils::resolved_write_target`, a dangling symlink is followed to its
/// missing referent, so restoring a deleted file never replaces the link.
fn undo_target(path: &Path) -> anyhow::Result<PathBuf> {
    let mut current = path.to_path_buf();
    for _ in 0..MAX_LINK_HOPS {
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

    async fn format_in_place(path: &Path) {
        crate::commands::format::run_format_file(&path.to_string_lossy(), true, Some(false), None)
            .await
            .unwrap();
    }

    /// Each in-place rewrite refreshes the backup, so undo reverts exactly
    /// the most recent write, also after an earlier undo.
    #[tokio::test]
    async fn test_undo_reverts_the_most_recent_write() {
        let dir = tempfile::tempdir().unwrap();
        let bib = dir.path().join("r.bib");
        write(&bib, "@string{j = \"J\"}\n@misc{aa,title={A},journal=j}\n");

        format_in_place(&bib).await;
        append(&bib, "@misc{bb,title={B}}\n");
        let before_second = read(&bib);
        format_in_place(&bib).await;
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
        format_in_place(&bib).await;
        restore(&bib).unwrap();
        assert_eq!(read(&bib), before_third);
    }

    /// A rewrite that changes nothing keeps the backup of the last real write.
    #[tokio::test]
    async fn test_noop_rewrite_keeps_undo_state() {
        let dir = tempfile::tempdir().unwrap();
        let bib = dir.path().join("r.bib");
        let original = "@misc{aa,title={A}}\n";
        write(&bib, original);
        format_in_place(&bib).await;
        let formatted = read(&bib);
        format_in_place(&bib).await;
        assert_eq!(read(&bib), formatted);
        assert_eq!(read(&dir.path().join("r.bib.bak")), original);
        restore(&bib).unwrap();
        assert_eq!(read(&bib), original);
    }
}
