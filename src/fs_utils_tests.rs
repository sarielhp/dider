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
