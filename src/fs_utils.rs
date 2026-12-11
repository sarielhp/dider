use sha2::{Digest, Sha256};
use std::io::Write;
use std::path::{Component, Path, PathBuf};

pub fn sha256_digest(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    format!("{:x}", hasher.finalize())
}

pub fn sha256_file(path: &Path) -> anyhow::Result<String> {
    let bytes = std::fs::read(path)?;
    Ok(sha256_digest(&bytes))
}

pub fn resolved_write_target(path: &Path) -> anyhow::Result<PathBuf> {
    if path.exists() {
        return Ok(path.canonicalize()?);
    }
    // `Path::parent` yields `Some("")` for a bare filename; treat it as `.`.
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
        .canonicalize()?;
    let name = path
        .file_name()
        .ok_or_else(|| anyhow::anyhow!("missing filename in path: {}", path.display()))?;
    Ok(parent.join(name))
}

pub fn purify_citation_key(key: &str) -> String {
    let purified: String = key
        .chars()
        .map(|c| match c {
            ' ' | '.' | '/' | '\\' | '~' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            c if c.is_control()
                || matches!(
                    c,
                    '\u{200B}'..='\u{200F}'
                        | '\u{202A}'..='\u{202E}'
                        | '\u{2066}'..='\u{2069}'
                        | '\u{FEFF}'
                ) =>
            {
                '_'
            }
            c => c,
        })
        .collect();

    if purified.is_empty() || purified.chars().all(|c| c == '_') {
        "unnamed_entry".to_string()
    } else {
        purified
    }
}

pub fn construct_contained_target(
    canonical_dir: &Path,
    purified_key: &str,
    extension: &str,
) -> anyhow::Result<PathBuf> {
    let filename = format!("{purified_key}.{extension}");
    let mut components = Path::new(&filename).components();
    match (components.next(), components.next()) {
        (Some(Component::Normal(_)), None) => (),
        _ => anyhow::bail!("invalid filename components for purified key: {purified_key:?}"),
    }

    let target_file = canonical_dir.join(&filename);
    if let Ok(meta) = std::fs::symlink_metadata(&target_file)
        && meta.file_type().is_symlink()
    {
        anyhow::bail!(
            "Security violation: destination {:?} already exists as a symlink",
            target_file
        );
    }

    Ok(target_file)
}

pub fn verify_target_containment(
    target_dir: &Path,
    purified_key: &str,
    extension: &str,
) -> anyhow::Result<(PathBuf, PathBuf)> {
    if !target_dir.exists() {
        std::fs::create_dir_all(target_dir)?;
    }
    let canonical_dir = target_dir.canonicalize()?;
    let target_file = construct_contained_target(&canonical_dir, purified_key, extension)?;
    Ok((canonical_dir, target_file))
}

pub fn probe_and_verify_containment(
    target_dir: &Path,
    purified_key: &str,
    extension: &str,
) -> anyhow::Result<PathBuf> {
    let (_, target_file) = verify_target_containment(target_dir, purified_key, extension)?;
    Ok(target_file)
}

pub fn persist_temp_file_contained(
    temp: tempfile::NamedTempFile,
    final_path: &Path,
    overwrite: bool,
) -> anyhow::Result<()> {
    if let Ok(meta) = std::fs::symlink_metadata(final_path)
        && meta.file_type().is_symlink()
    {
        if overwrite {
            std::fs::remove_file(final_path)?;
        } else {
            anyhow::bail!("Destination {:?} is a symlink", final_path);
        }
    }
    if overwrite {
        temp.persist(final_path).map_err(|e| {
            anyhow::anyhow!(
                "Failed to persist file {}: {}",
                final_path.display(),
                e.error
            )
        })?;
    } else {
        temp.persist_noclobber(final_path).map_err(|e| {
            anyhow::anyhow!(
                "Failed to persist file {}: {}",
                final_path.display(),
                e.error
            )
        })?;
    }
    Ok(())
}

#[derive(Debug)]
pub struct FileLockGuard {
    pub file: std::fs::File,
    pub lock_path: PathBuf,
}

impl Drop for FileLockGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.lock_path);
    }
}

impl std::ops::Deref for FileLockGuard {
    type Target = std::fs::File;
    fn deref(&self) -> &Self::Target {
        &self.file
    }
}

impl std::ops::DerefMut for FileLockGuard {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.file
    }
}

pub fn lock_file_exclusive(path: &Path) -> anyhow::Result<FileLockGuard> {
    use fs2::FileExt;
    let target = resolved_write_target(path).unwrap_or_else(|_| path.to_path_buf());
    let lock_path = if let Some(filename) = target.file_name() {
        let mut s = filename.to_os_string();
        s.push(".lock");
        target.with_file_name(s)
    } else {
        target
    };
    if let Some(parent) = lock_path.parent()
        && !parent.as_os_str().is_empty()
        && !parent.exists()
    {
        std::fs::create_dir_all(parent)?;
    }

    loop {
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&lock_path)?;
        file.lock_exclusive()?;

        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            if let Ok(path_meta) = std::fs::metadata(&lock_path) {
                if let Ok(file_meta) = file.metadata()
                    && path_meta.ino() != file_meta.ino()
                {
                    continue;
                }
            } else {
                continue;
            }
        }

        return Ok(FileLockGuard { file, lock_path });
    }
}

pub fn sync_dir(dir: &Path) -> anyhow::Result<()> {
    let d = if dir.as_os_str().is_empty() {
        Path::new(".")
    } else {
        dir
    };
    #[cfg(unix)]
    {
        let file = std::fs::File::open(d)?;
        file.sync_all()?;
    }
    #[cfg(not(unix))]
    {
        let _ = d;
    }
    Ok(())
}

pub fn remove_durably(path: &Path) -> anyhow::Result<()> {
    if path.exists() {
        std::fs::remove_file(path)?;
        let parent = path.parent().unwrap_or_else(|| Path::new("."));
        sync_dir(parent)?;
    }
    Ok(())
}

/// Copies the permission bits of an existing `target` onto `file` so that an
/// atomic replace (temp file + rename) does not silently reset the mode to
/// the temp file default (0600). A missing target leaves `file` untouched.
fn preserve_permissions(target: &Path, file: &std::fs::File) -> anyhow::Result<()> {
    match std::fs::metadata(target) {
        Ok(meta) => {
            file.set_permissions(meta.permissions())?;
            Ok(())
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.into()),
    }
}

pub fn replace_atomically(path: &Path, bytes: &[u8]) -> anyhow::Result<()> {
    let target = resolved_write_target(path).unwrap_or_else(|_| path.to_path_buf());
    let temp = stage_replacement(&target, bytes)?;
    persist_staged(temp, &target)
}

/// Writes `bytes` to a synced temporary file beside `path`, keeping the
/// target's permissions, without touching `path`; `persist_staged` swaps it
/// in. Dropping the returned file discards it.
pub fn stage_replacement(path: &Path, bytes: &[u8]) -> anyhow::Result<tempfile::NamedTempFile> {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    if !parent.as_os_str().is_empty() && !parent.exists() {
        std::fs::create_dir_all(parent)?;
    }
    let mut temp = tempfile::NamedTempFile::new_in(parent)?;
    temp.write_all(bytes)?;
    temp.as_file().sync_all()?;
    preserve_permissions(path, temp.as_file())?;
    Ok(temp)
}

/// Atomically renames a file staged by `stage_replacement` over `path`.
pub fn persist_staged(temp: tempfile::NamedTempFile, path: &Path) -> anyhow::Result<()> {
    temp.persist(path).map_err(|e| {
        anyhow::anyhow!(
            "Failed to atomically persist to {}: {}",
            path.display(),
            e.error
        )
    })?;
    sync_dir(path.parent().unwrap_or_else(|| Path::new(".")))?;
    Ok(())
}

/// The backup location for an already resolved `target`: `<file name>.bak`
/// in the same directory. Shared by every writer and `dider undo`.
pub fn backup_path(target: &Path) -> PathBuf {
    match target.file_name() {
        Some(filename) => {
            let mut s = filename.to_os_string();
            s.push(".bak");
            target.with_file_name(s)
        }
        None => PathBuf::from(format!("{}.bak", target.display())),
    }
}

/// Records `bytes` as the undo state of `target` in `<target>.bak`,
/// replacing any previous backup atomically. `target` must already be
/// resolved; the backup takes the target's permission bits when it exists.
pub fn write_backup(target: &Path, bytes: &[u8]) -> anyhow::Result<PathBuf> {
    let bak_path = backup_path(target);
    let parent = bak_path.parent().unwrap_or_else(|| Path::new("."));
    if !parent.as_os_str().is_empty() && !parent.exists() {
        std::fs::create_dir_all(parent)?;
    }
    let mut temp = tempfile::NamedTempFile::new_in(parent)?;
    temp.write_all(bytes)?;
    temp.as_file().sync_all()?;
    preserve_permissions(target, temp.as_file())?;
    // `persist` renames over the backup path itself, so a symlink planted
    // there is replaced rather than followed.
    temp.persist(&bak_path).map_err(|e| {
        anyhow::anyhow!(
            "Failed to write backup file {}: {}",
            bak_path.display(),
            e.error
        )
    })?;
    sync_dir(parent)?;
    Ok(bak_path)
}

/// Saves the current contents of `path` to `<file>.bak` before an in-place
/// rewrite to `new_bytes`, so `dider undo` reverts exactly that write. The
/// backup is refreshed on every rewrite; a missing file or a rewrite that
/// changes nothing leaves the existing backup untouched and returns `None`.
pub fn backup_before_rewrite(path: &Path, new_bytes: &[u8]) -> anyhow::Result<Option<PathBuf>> {
    if !path.exists() {
        return Ok(None);
    }
    let target = resolved_write_target(path).unwrap_or_else(|_| path.to_path_buf());
    let current = std::fs::read(&target)?;
    if current == new_bytes {
        return Ok(None);
    }
    write_backup(&target, &current).map(Some)
}

/// Replaces `path` with `bytes`, first saving its previous contents to the
/// undo backup when `backup` is set. Returns the backup path if one was written.
pub fn rewrite_with_backup(
    path: &Path,
    bytes: &[u8],
    backup: bool,
) -> anyhow::Result<Option<PathBuf>> {
    let bak = if backup {
        backup_before_rewrite(path, bytes)?
    } else {
        None
    };
    replace_atomically(path, bytes)?;
    Ok(bak)
}

pub fn relative_path_between(path: &Path, base: &Path) -> Option<PathBuf> {
    let mut path_comps = path.components().peekable();
    let mut base_comps = base.components().peekable();

    while let (Some(p), Some(b)) = (path_comps.peek(), base_comps.peek()) {
        if p == b {
            path_comps.next();
            base_comps.next();
        } else {
            break;
        }
    }

    let mut rel = PathBuf::new();
    for b in base_comps {
        match b {
            Component::Normal(_) => rel.push(".."),
            _ => return None,
        }
    }
    for p in path_comps {
        rel.push(p);
    }
    Some(rel)
}

pub fn find_project_dir(start_dir: &Path) -> Option<PathBuf> {
    let home = dirs::home_dir();
    let mut curr = if start_dir.is_file() {
        start_dir.parent().unwrap_or(start_dir)
    } else {
        start_dir
    };
    loop {
        if let Some(ref h) = home
            && curr == h.as_path()
        {
            break;
        }
        if curr.join(".config").join("dider").is_dir()
            || curr.join(".dider").is_dir()
            || curr.join(".git").exists()
        {
            return Some(curr.to_path_buf());
        }
        let Some(p) = curr.parent() else {
            break;
        };
        curr = p;
    }
    None
}

fn try_format_trivial(path: &Path) -> Option<String> {
    let raw = path.to_string_lossy();
    if raw.is_empty() {
        return Some(String::new());
    }
    if raw == "-" || raw.starts_with("~/") || raw == "~" {
        return Some(raw.to_string());
    }
    if path.is_relative() {
        let clean = path.strip_prefix(".").unwrap_or(path);
        let s = clean.to_string_lossy();
        return Some(if s.is_empty() {
            ".".to_string()
        } else {
            s.to_string()
        });
    }
    None
}

fn try_format_cwd(path: &Path, cwd: &Path) -> Option<String> {
    if let Ok(rel) = path.strip_prefix(cwd) {
        let s = rel.to_string_lossy();
        return Some(if s.is_empty() {
            ".".to_string()
        } else {
            s.to_string()
        });
    }
    if let (Ok(cp), Ok(cc)) = (path.canonicalize(), cwd.canonicalize())
        && let Ok(rel) = cp.strip_prefix(&cc)
    {
        let s = rel.to_string_lossy();
        return Some(if s.is_empty() {
            ".".to_string()
        } else {
            s.to_string()
        });
    }
    None
}

fn try_format_project(path: &Path, proj: &Path, cwd: Option<&Path>) -> Option<String> {
    let in_proj = path.strip_prefix(proj).is_ok()
        || path
            .canonicalize()
            .ok()
            .and_then(|cp| proj.canonicalize().ok().map(|cpr| cp.starts_with(cpr)))
            .unwrap_or(false);

    if !in_proj {
        return None;
    }

    if let Some(cwd) = cwd
        && let Some(rel) = relative_path_between(path, cwd)
    {
        let s = rel.to_string_lossy();
        return Some(if s.is_empty() {
            ".".to_string()
        } else {
            s.to_string()
        });
    }

    let rel = path.strip_prefix(proj).ok()?;
    let s = rel.to_string_lossy();
    Some(if s.is_empty() {
        ".".to_string()
    } else {
        s.to_string()
    })
}

fn try_format_home(path: &Path, home: &Path) -> Option<String> {
    if let Ok(rel) = path.strip_prefix(home) {
        let s = rel.to_string_lossy();
        return Some(if s.is_empty() {
            "~".to_string()
        } else {
            format!("~/{}", s)
        });
    }
    if let (Ok(cp), Ok(ch)) = (path.canonicalize(), home.canonicalize())
        && let Ok(rel) = cp.strip_prefix(&ch)
    {
        let s = rel.to_string_lossy();
        return Some(if s.is_empty() {
            "~".to_string()
        } else {
            format!("~/{}", s)
        });
    }
    None
}

pub fn format_display_path_impl(
    path: &Path,
    cwd: Option<&Path>,
    project_dir: Option<&Path>,
    home: Option<&Path>,
) -> String {
    if let Some(formatted) = try_format_trivial(path) {
        return formatted;
    }
    if let Some(cwd) = cwd
        && let Some(formatted) = try_format_cwd(path, cwd)
    {
        return formatted;
    }
    if let Some(proj) = project_dir
        && let Some(formatted) = try_format_project(path, proj, cwd)
    {
        return formatted;
    }
    if let Some(home) = home
        && let Some(formatted) = try_format_home(path, home)
    {
        return formatted;
    }
    path.to_string_lossy().to_string()
}

pub fn format_display_path(path: impl AsRef<Path>) -> String {
    let p = path.as_ref();
    let cwd = std::env::current_dir().ok();
    let home = dirs::home_dir();
    let proj = cwd.as_deref().and_then(find_project_dir);
    format_display_path_impl(p, cwd.as_deref(), proj.as_deref(), home.as_deref())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_purify_citation_key() {
        assert_eq!(purify_citation_key("../../etc/passwd"), "______etc_passwd");
        assert_eq!(purify_citation_key("foo:bar*baz?"), "foo_bar_baz_");
        assert_eq!(purify_citation_key("Knuth 1984.pdf"), "Knuth_1984_pdf");
        assert_eq!(purify_citation_key(""), "unnamed_entry");
        assert_eq!(purify_citation_key("..."), "unnamed_entry");
        assert_eq!(purify_citation_key("safe_key_123"), "safe_key_123");
    }

    #[test]
    fn test_probe_and_containment_verification() {
        let temp_dir = tempfile::tempdir().unwrap();
        let safe_path = probe_and_verify_containment(temp_dir.path(), "my_key", "pdf");
        assert!(safe_path.is_ok());
        let path = safe_path.unwrap();
        assert_eq!(path.file_name().unwrap(), "my_key.pdf");
        assert!(path.starts_with(temp_dir.path().canonicalize().unwrap()));
        // Note: Target file should NOT be touched/created ahead of time (TOCTOU remediation)
        assert!(!path.exists());
    }

    #[test]
    fn test_lock_file_exclusive() {
        use fs2::FileExt;
        let temp_dir = tempfile::tempdir().unwrap();
        let target = temp_dir.path().join("test.bib");
        let lock1 = lock_file_exclusive(&target).unwrap();

        // Attempting to lock the same companion lock file in non-blocking mode should fail
        let lock_path = temp_dir.path().join("test.bib.lock");
        let file2 = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&lock_path)
            .unwrap();
        assert!(file2.try_lock_exclusive().is_err());

        // Dropping lock1 releases the advisory lock and unlinks the lock file
        drop(lock1);
        assert!(file2.try_lock_exclusive().is_ok());
        assert!(!lock_path.exists());
    }

    #[test]
    fn test_persist_temp_file_contained() {
        use std::io::Write;
        let temp_dir = tempfile::tempdir().unwrap();
        let canonical_dir = temp_dir.path().canonicalize().unwrap();
        let final_path = canonical_dir.join("downloaded.pdf");

        let mut temp = tempfile::NamedTempFile::new_in(&canonical_dir).unwrap();
        temp.write_all(b"%PDF-1.4 test").unwrap();
        temp.as_file().sync_all().unwrap();

        persist_temp_file_contained(temp, &final_path, false).unwrap();
        assert!(final_path.exists());
        assert_eq!(std::fs::read(&final_path).unwrap(), b"%PDF-1.4 test");

        // Attempting to persist again without overwrite should fail
        let mut temp2 = tempfile::NamedTempFile::new_in(&canonical_dir).unwrap();
        temp2.write_all(b"new content").unwrap();
        assert!(persist_temp_file_contained(temp2, &final_path, false).is_err());

        // Attempting to persist with overwrite should succeed
        let mut temp3 = tempfile::NamedTempFile::new_in(&canonical_dir).unwrap();
        temp3.write_all(b"overwritten").unwrap();
        persist_temp_file_contained(temp3, &final_path, true).unwrap();
        assert_eq!(std::fs::read(&final_path).unwrap(), b"overwritten");
    }

    #[test]
    fn test_replace_atomically() {
        let temp_dir = tempfile::tempdir().unwrap();
        let target = temp_dir.path().join("test.bib");
        replace_atomically(&target, b"test content").unwrap();
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "test content");
        replace_atomically(&target, b"updated content").unwrap();
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "updated content");
    }

    #[test]
    fn test_remove_durably_and_sync_dir() {
        let temp_dir = tempfile::tempdir().unwrap();
        let file = temp_dir.path().join("durable_test.txt");
        std::fs::write(&file, b"test").unwrap();
        assert!(file.exists());
        remove_durably(&file).unwrap();
        assert!(!file.exists());
        // Removing non-existent file is idempotent
        assert!(remove_durably(&file).is_ok());
        // Syncing empty and non-empty directory succeeds
        assert!(sync_dir(temp_dir.path()).is_ok());
        assert!(sync_dir(Path::new("")).is_ok());
    }

    #[test]
    fn test_sha256_digest_and_file() {
        let digest = sha256_digest(b"hello world");
        assert_eq!(
            digest,
            "b94d27b9934d3e08a52e52d7da7dabfac484efe37a5380ee9088f7ace2efcde9"
        );

        let temp_dir = tempfile::tempdir().unwrap();
        let file = temp_dir.path().join("hash_test.txt");
        std::fs::write(&file, b"hello world").unwrap();
        assert_eq!(sha256_file(&file).unwrap(), digest);
    }

    #[test]
    fn test_resolved_write_target_symlinks() {
        let temp_dir = tempfile::tempdir().unwrap();
        let real_file = temp_dir.path().join("real.bib");
        std::fs::write(&real_file, b"test").unwrap();

        let symlink_file = temp_dir.path().join("symlink.bib");
        #[cfg(unix)]
        std::os::unix::fs::symlink(&real_file, &symlink_file).unwrap();

        #[cfg(unix)]
        {
            let resolved = resolved_write_target(&symlink_file).unwrap();
            assert_eq!(resolved, real_file.canonicalize().unwrap());
        }

        let non_existent = temp_dir.path().join("new.bib");
        let resolved_new = resolved_write_target(&non_existent).unwrap();
        assert_eq!(
            resolved_new,
            temp_dir.path().canonicalize().unwrap().join("new.bib")
        );
    }

    #[test]
    #[cfg(unix)]
    fn test_atomic_replacement_preserves_symlink() {
        let temp_dir = tempfile::tempdir().unwrap();
        let real_file = temp_dir.path().join("real.bib");
        std::fs::write(&real_file, b"initial content").unwrap();

        let symlink_file = temp_dir.path().join("symlink.bib");
        std::os::unix::fs::symlink(&real_file, &symlink_file).unwrap();

        replace_atomically(&symlink_file, b"updated through symlink").unwrap();

        let meta = std::fs::symlink_metadata(&symlink_file).unwrap();
        assert!(meta.file_type().is_symlink());

        assert_eq!(
            std::fs::read_to_string(&real_file).unwrap(),
            "updated through symlink"
        );
    }

    #[test]
    #[cfg(unix)]
    fn test_aliased_lock_serializes_on_referent() {
        use fs2::FileExt;
        let temp_dir = tempfile::tempdir().unwrap();
        let real_file = temp_dir.path().join("real.bib");
        std::fs::write(&real_file, b"content").unwrap();

        let symlink_file = temp_dir.path().join("symlink.bib");
        std::os::unix::fs::symlink(&real_file, &symlink_file).unwrap();

        let lock1 = lock_file_exclusive(&symlink_file).unwrap();

        let lock_path = real_file
            .canonicalize()
            .unwrap()
            .with_file_name("real.bib.lock");
        let file2 = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&lock_path)
            .unwrap();
        assert!(file2.try_lock_exclusive().is_err());

        drop(lock1);
        assert!(file2.try_lock_exclusive().is_ok());
        assert!(!lock_path.exists());
    }

    #[test]
    fn test_construct_contained_target() {
        let temp_dir = tempfile::tempdir().unwrap();
        let canonical_dir = temp_dir.path().canonicalize().unwrap();

        let path = construct_contained_target(&canonical_dir, "clean_key", "pdf").unwrap();
        assert_eq!(path, canonical_dir.join("clean_key.pdf"));

        // Path traversal attempt should fail
        let traversal = construct_contained_target(&canonical_dir, "../sneaky", "pdf");
        assert!(traversal.is_err());
    }

    #[test]
    fn test_purify_citation_key_strips_unicode_format_chars() {
        // ZWSP, RLO, and BOM
        let key_with_zwsp = "author\u{200B}2024";
        assert_eq!(purify_citation_key(key_with_zwsp), "author_2024");

        let key_with_rlo = "mal\u{202E}fdp.exe";
        assert_eq!(purify_citation_key(key_with_rlo), "mal_fdp_exe");

        let key_with_bom = "\u{FEFF}entry";
        assert_eq!(purify_citation_key(key_with_bom), "_entry");
    }

    #[test]
    fn test_backup_before_rewrite_tracks_the_last_write() {
        let temp_dir = tempfile::tempdir().unwrap();
        let target = temp_dir.path().join("refs.bib");
        std::fs::write(&target, b"v0").unwrap();

        // First rewrite saves v0.
        let bak_path = backup_before_rewrite(&target, b"v1").unwrap().unwrap();
        assert_eq!(bak_path.file_name().unwrap(), "refs.bib.bak");
        replace_atomically(&target, b"v1").unwrap();
        assert_eq!(std::fs::read(&bak_path).unwrap(), b"v0");

        // Second rewrite refreshes the backup to the state just before it.
        assert!(backup_before_rewrite(&target, b"v2").unwrap().is_some());
        replace_atomically(&target, b"v2").unwrap();
        assert_eq!(std::fs::read(&bak_path).unwrap(), b"v1");

        // A rewrite that changes nothing keeps the useful backup.
        assert!(backup_before_rewrite(&target, b"v2").unwrap().is_none());
        assert_eq!(std::fs::read(&bak_path).unwrap(), b"v1");

        // A missing target returns None and writes nothing.
        let nonexistent = temp_dir.path().join("ghost.bib");
        assert!(backup_before_rewrite(&nonexistent, b"x").unwrap().is_none());
        assert!(!temp_dir.path().join("ghost.bib.bak").exists());
    }

    #[cfg(unix)]
    #[test]
    fn test_write_backup_replaces_symlinked_backup_instead_of_following() {
        let temp_dir = tempfile::tempdir().unwrap();
        let target = temp_dir.path().join("refs.bib");
        let victim = temp_dir.path().join("victim.txt");
        std::fs::write(&target, b"data").unwrap();
        std::fs::write(&victim, b"keep").unwrap();
        std::os::unix::fs::symlink(&victim, temp_dir.path().join("refs.bib.bak")).unwrap();

        let bak = write_backup(&target, b"data").unwrap();
        let meta = std::fs::symlink_metadata(&bak).unwrap();
        assert!(!meta.file_type().is_symlink());
        assert_eq!(std::fs::read(&bak).unwrap(), b"data");
        assert_eq!(std::fs::read(&victim).unwrap(), b"keep");
    }

    #[test]
    fn test_relative_path_between() {
        let base = Path::new("/home/user/project/sections");
        let path = Path::new("/home/user/project/refs.bib");
        assert_eq!(
            relative_path_between(path, base),
            Some(PathBuf::from("../refs.bib"))
        );

        let base = Path::new("/home/user/project");
        let path = Path::new("/home/user/project/sub/refs.bib");
        assert_eq!(
            relative_path_between(path, base),
            Some(PathBuf::from("sub/refs.bib"))
        );

        let path = Path::new("/home/user/project/refs.bib");
        assert_eq!(
            relative_path_between(path, base),
            Some(PathBuf::from("refs.bib"))
        );
    }

    #[test]
    fn test_format_display_path_impl() {
        let home = Path::new("/home/user");
        let proj = Path::new("/home/user/papers/amelia");
        let cwd = Path::new("/home/user/papers/amelia");

        // Relative paths preserved
        assert_eq!(
            format_display_path_impl(Path::new(""), None, None, None),
            ""
        );
        assert_eq!(
            format_display_path_impl(Path::new("-"), None, None, None),
            "-"
        );
        assert_eq!(
            format_display_path_impl(Path::new("refs.bib"), Some(cwd), Some(proj), Some(home)),
            "refs.bib"
        );
        assert_eq!(
            format_display_path_impl(Path::new("./refs.bib"), Some(cwd), Some(proj), Some(home)),
            "refs.bib"
        );
        assert_eq!(
            format_display_path_impl(Path::new("~/global.bib"), Some(cwd), Some(proj), Some(home)),
            "~/global.bib"
        );

        // Path in cwd -> local filename
        let local_bib = Path::new("/home/user/papers/amelia/min_k_poly.bib");
        assert_eq!(
            format_display_path_impl(local_bib, Some(cwd), Some(proj), Some(home)),
            "min_k_poly.bib"
        );

        // Path in project from subdir of project -> relative path
        let sub_cwd = Path::new("/home/user/papers/amelia/sections");
        assert_eq!(
            format_display_path_impl(local_bib, Some(sub_cwd), Some(proj), Some(home)),
            "../min_k_poly.bib"
        );

        // Global path under home -> ~/ prefix
        let global_bib = Path::new("/home/user/papers/main.bib");
        assert_eq!(
            format_display_path_impl(global_bib, Some(cwd), Some(proj), Some(home)),
            "~/papers/main.bib"
        );
        let config_bib = Path::new("/home/user/.config/dider/main.bib");
        assert_eq!(
            format_display_path_impl(config_bib, Some(cwd), Some(proj), Some(home)),
            "~/.config/dider/main.bib"
        );

        // Path outside home
        let tmp_bib = Path::new("/tmp/outside.bib");
        assert_eq!(
            format_display_path_impl(tmp_bib, Some(cwd), Some(proj), Some(home)),
            "/tmp/outside.bib"
        );
    }

    #[cfg(unix)]
    #[test]
    fn test_replace_atomically_and_backup_preserve_mode() {
        use std::os::unix::fs::PermissionsExt;
        let temp_dir = tempfile::tempdir().unwrap();
        let file = temp_dir.path().join("perm.bib");
        std::fs::write(&file, b"@misc{a, year = 1}\n").unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o664)).unwrap();

        replace_atomically(&file, b"@misc{b, year = 2}\n").unwrap();
        let mode = std::fs::metadata(&file).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o664, "in-place rewrite must keep the file mode");

        let bak = backup_before_rewrite(&file, b"other")
            .unwrap()
            .expect("backup created");
        let bak_mode = std::fs::metadata(&bak).unwrap().permissions().mode() & 0o777;
        assert_eq!(bak_mode, 0o664, "backup must keep the file mode");
    }
}
