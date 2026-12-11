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

/// Upper bound on symlink hops when following a dangling link chain.
const MAX_SYMLINK_HOPS: usize = 40;

/// Resolves `path` to the file a write should target: the canonical file
/// when it exists, otherwise its lexical path in the canonical parent
/// directory. A dangling final symlink is followed to its missing
/// referent (relative links resolve against the link's directory), so a
/// write through the link creates the referent and keeps the link,
/// matching `undo`'s resolution.
pub fn resolved_write_target(path: &Path) -> anyhow::Result<PathBuf> {
    let mut current = path.to_path_buf();
    let mut hops = 0;
    loop {
        if current.exists() {
            return Ok(current.canonicalize()?);
        }
        match std::fs::symlink_metadata(&current) {
            Ok(meta) if meta.file_type().is_symlink() => {
                if hops >= MAX_SYMLINK_HOPS {
                    anyhow::bail!("too many levels of symbolic links: {}", path.display());
                }
                hops += 1;
                let link = std::fs::read_link(&current)?;
                let parent = current
                    .parent()
                    .filter(|p| !p.as_os_str().is_empty())
                    .unwrap_or_else(|| Path::new("."))
                    .to_path_buf();
                current = parent.join(link);
            }
            _ => break,
        }
    }
    // `Path::parent` yields `Some("")` for a bare filename; treat it as `.`.
    let parent = current
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
        .canonicalize()?;
    let name = current
        .file_name()
        .ok_or_else(|| anyhow::anyhow!("missing filename in path: {}", current.display()))?;
    Ok(parent.join(name))
}

/// Prepares a user-given output path for writing: creates any missing
/// parent directories, then resolves the path like
/// [`resolved_write_target`].
pub fn prepare_output_target(path: &Path) -> anyhow::Result<PathBuf> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    resolved_write_target(path)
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
        // Only unlink the lock path when it still names the file we locked.
        // If our lock file was removed underneath us and a new holder
        // recreated it, removing the path now would unlink theirs.
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            let still_ours = matches!(
                (std::fs::metadata(&self.lock_path), self.file.metadata()),
                (Ok(path_meta), Ok(file_meta)) if path_meta.ino() == file_meta.ino()
            );
            if !still_ours {
                return;
            }
        }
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
    // A resolution failure for a symlinked path (e.g. a link loop) must not
    // fall back to the link itself: persisting then would replace the link
    // with a regular file. Other failures (missing parent directories)
    // keep the lexical fallback, which `stage_replacement` completes by
    // creating the parent.
    let target = match resolved_write_target(path) {
        Ok(target) => target,
        Err(e)
            if std::fs::symlink_metadata(path)
                .map(|meta| meta.file_type().is_symlink())
                .unwrap_or(false) =>
        {
            return Err(e);
        }
        Err(_) => path.to_path_buf(),
    };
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
/// An existing non-regular file (directory, FIFO, device) is an error.
pub fn backup_before_rewrite(path: &Path, new_bytes: &[u8]) -> anyhow::Result<Option<PathBuf>> {
    if !path.exists() {
        return Ok(None);
    }
    let target = resolved_write_target(path).unwrap_or_else(|_| path.to_path_buf());
    // Only regular files can be backed up: reading a FIFO would block
    // forever, and a directory or device has no contents to save.
    if !std::fs::metadata(&target)?.is_file() {
        anyhow::bail!("{} is not a regular file", target.display());
    }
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
#[path = "fs_utils_tests.rs"]
mod tests;
