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
fn test_prepare_output_target_creates_missing_parent() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let temp_dir = tempfile::tempdir().unwrap();
    let target = temp_dir.path().join("new/sub/out.bib");

    let prepared = prepare_output_target(&target).unwrap();

    assert!(temp_dir.path().join("new/sub").is_dir());
    assert_eq!(
        prepared,
        temp_dir
            .path()
            .canonicalize()
            .unwrap()
            .join("new/sub/out.bib")
    );
    assert!(
        !prepared.exists(),
        "preparing must not create the file itself"
    );
}

#[test]
fn test_prepare_output_target_bare_filename() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let name = "prepare_output_target_bare_test.bib";
    let _ = std::fs::remove_file(name);

    let prepared = prepare_output_target(Path::new(name)).unwrap();

    let expected = std::env::current_dir()
        .unwrap()
        .canonicalize()
        .unwrap()
        .join(name);
    assert_eq!(prepared, expected);
    assert!(
        !Path::new(name).exists(),
        "preparing must not create the file"
    );
}

#[test]
#[cfg(unix)]
fn test_prepare_output_target_resolves_existing_symlink() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let temp_dir = tempfile::tempdir().unwrap();
    let real_file = temp_dir.path().join("real.bib");
    std::fs::write(&real_file, b"test").unwrap();
    let symlink_file = temp_dir.path().join("symlink.bib");
    std::os::unix::fs::symlink(&real_file, &symlink_file).unwrap();

    let prepared = prepare_output_target(&symlink_file).unwrap();

    assert_eq!(prepared, real_file.canonicalize().unwrap());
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

fn sorted_entry_names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[cfg(unix)]
#[test]
fn test_resolved_write_target_follows_dangling_symlinks() {
    let temp_dir = tempfile::tempdir().unwrap();
    let real_dir = temp_dir.path().join("real");
    std::fs::create_dir(&real_dir).unwrap();
    let referent = real_dir.canonicalize().unwrap().join("main.bib");

    // Relative dangling link, a chain through it, and an absolute dangling link.
    std::os::unix::fs::symlink("real/main.bib", temp_dir.path().join("link.bib")).unwrap();
    std::os::unix::fs::symlink(
        temp_dir.path().join("link.bib"),
        temp_dir.path().join("chain.bib"),
    )
    .unwrap();
    std::os::unix::fs::symlink(&referent, temp_dir.path().join("abs.bib")).unwrap();

    for name in ["link.bib", "chain.bib", "abs.bib"] {
        assert_eq!(
            resolved_write_target(&temp_dir.path().join(name)).unwrap(),
            referent,
            "{name} must resolve to the missing referent, not to the link itself"
        );
    }
}

#[cfg(unix)]
#[test]
fn test_rewrite_with_backup_through_dangling_symlink_creates_referent() {
    let temp_dir = tempfile::tempdir().unwrap();
    let real_dir = temp_dir.path().join("real");
    std::fs::create_dir(&real_dir).unwrap();
    let link = temp_dir.path().join("link.bib");
    std::os::unix::fs::symlink("real/main.bib", &link).unwrap();

    assert!(rewrite_with_backup(&link, b"v1\n", true).unwrap().is_none());
    assert!(
        std::fs::symlink_metadata(&link)
            .unwrap()
            .file_type()
            .is_symlink(),
        "writing through a dangling link must keep the link"
    );
    assert_eq!(std::fs::read(real_dir.join("main.bib")).unwrap(), b"v1\n");
    assert!(!temp_dir.path().join("link.bib.bak").exists());
    assert!(!real_dir.join("main.bib.bak").exists());

    // A second write through the link backs up beside the referent.
    rewrite_with_backup(&link, b"v2\n", true).unwrap();
    assert_eq!(
        std::fs::read(real_dir.join("main.bib.bak")).unwrap(),
        b"v1\n"
    );
    assert!(!temp_dir.path().join("link.bib.bak").exists());
}

#[cfg(unix)]
#[test]
fn test_replace_atomically_symlink_loop_fails_and_preserves_link() {
    let temp_dir = tempfile::tempdir().unwrap();
    let link = temp_dir.path().join("loop.bib");
    std::os::unix::fs::symlink("loop.bib", &link).unwrap();

    let err = resolved_write_target(&link).unwrap_err().to_string();
    assert!(err.contains("too many"), "{err}");
    assert!(replace_atomically(&link, b"x").is_err());

    assert!(
        std::fs::symlink_metadata(&link)
            .unwrap()
            .file_type()
            .is_symlink(),
        "a failed write must not replace the loop link with a regular file"
    );
    assert_eq!(sorted_entry_names(temp_dir.path()), ["loop.bib"]);
}

#[cfg(unix)]
#[test]
fn test_backup_before_rewrite_rejects_fifo_instead_of_blocking() {
    use std::os::unix::fs::FileTypeExt;
    let temp_dir = tempfile::tempdir().unwrap();
    let fifo = temp_dir.path().join("pipe.bib");
    assert!(
        std::process::Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .unwrap()
            .success()
    );

    let err = backup_before_rewrite(&fifo, b"x").unwrap_err().to_string();
    assert!(err.contains("not a regular file"), "{err}");
    assert!(
        std::fs::metadata(&fifo).unwrap().file_type().is_fifo(),
        "the FIFO must be left in place"
    );
    assert!(!temp_dir.path().join("pipe.bib.bak").exists());

    // A symlink to a FIFO is rejected the same way (the read must not happen).
    let link = temp_dir.path().join("pipe-link.bib");
    std::os::unix::fs::symlink(&fifo, &link).unwrap();
    let err = backup_before_rewrite(&link, b"x").unwrap_err().to_string();
    assert!(err.contains("not a regular file"), "{err}");
}

#[test]
fn test_backup_before_rewrite_rejects_directory() {
    let temp_dir = tempfile::tempdir().unwrap();
    let target = temp_dir.path().join("refs.bib");
    std::fs::create_dir(&target).unwrap();
    std::fs::write(temp_dir.path().join("refs.bib.bak"), b"old").unwrap();

    let err = backup_before_rewrite(&target, b"x")
        .unwrap_err()
        .to_string();
    assert!(err.contains("not a regular file"), "{err}");
    assert!(target.is_dir());
    assert_eq!(
        std::fs::read(temp_dir.path().join("refs.bib.bak")).unwrap(),
        b"old"
    );
}

#[cfg(unix)]
#[test]
fn test_lock_guard_drop_does_not_remove_recreated_lock_file() {
    use fs2::FileExt;
    let temp_dir = tempfile::tempdir().unwrap();
    let target = temp_dir.path().join("test.bib");
    std::fs::write(&target, b"data").unwrap();
    let lock_path = temp_dir.path().join("test.bib.lock");

    let guard1 = lock_file_exclusive(&target).unwrap();
    // The lock file is unlinked underneath guard1 and recreated by guard2.
    std::fs::remove_file(&lock_path).unwrap();
    let guard2 = lock_file_exclusive(&target).unwrap();

    drop(guard1);
    assert!(
        lock_path.exists(),
        "dropping the stale guard must not unlink the recreated lock file"
    );
    let probe = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(&lock_path)
        .unwrap();
    assert!(
        probe.try_lock_exclusive().is_err(),
        "guard2 must still hold"
    );

    drop(guard2);
    assert!(!lock_path.exists());
}

#[cfg(unix)]
#[test]
fn test_lock_waiter_reacquires_after_holder_drops() {
    use fs2::FileExt;
    use std::sync::mpsc;
    use std::time::Duration;
    let temp_dir = tempfile::tempdir().unwrap();
    let target = temp_dir.path().join("test.bib");
    std::fs::write(&target, b"data").unwrap();
    let lock_path = temp_dir.path().join("test.bib.lock");

    let guard1 = lock_file_exclusive(&target).unwrap();
    let (ready_tx, ready_rx) = mpsc::channel::<()>();
    let (release_tx, release_rx) = mpsc::channel::<()>();
    let waiter_target = target.clone();
    let waiter = std::thread::spawn(move || {
        let _guard = lock_file_exclusive(&waiter_target).unwrap();
        let _ = ready_tx.send(());
        let _ = release_rx.recv();
    });
    std::thread::sleep(Duration::from_millis(200));
    assert!(
        ready_rx.try_recv().is_err(),
        "waiter must block on the lock"
    );

    drop(guard1);
    ready_rx
        .recv_timeout(Duration::from_secs(10))
        .expect("waiter must acquire the lock after the holder drops");
    assert!(
        lock_path.exists(),
        "reacquired lock must be linked at its path"
    );
    let probe = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(&lock_path)
        .unwrap();
    assert!(
        probe.try_lock_exclusive().is_err(),
        "waiter must hold the lock"
    );

    let _ = release_tx.send(());
    waiter.join().unwrap();
    assert!(!lock_path.exists());
}

#[test]
fn test_rewrite_with_backup_preserves_exact_bytes() {
    let large_old = b"abcd".repeat(50_000);
    let cases: &[(&[u8], &[u8])] = &[
        (b"", b"v1"),
        (b"v1", b""),
        (b"no trailing newline", b"changed without newline"),
        (b"a\r\nb\r\n", b"a\nb\n"),
        ("héllo 🌍\n".as_bytes(), b"@misc{x,title={{N}}}}\n"),
        (b"\x00\xff\xfe binary", b"\x01\x02"),
        (large_old.as_slice(), b"small"),
    ];
    let temp_dir = tempfile::tempdir().unwrap();
    for (idx, (old, new)) in cases.iter().enumerate() {
        let dir = temp_dir.path().join(format!("case{idx}"));
        std::fs::create_dir(&dir).unwrap();
        let target = dir.join("refs.bib");
        std::fs::write(&target, *old).unwrap();

        let bak = rewrite_with_backup(&target, new, true)
            .unwrap()
            .expect("a changed rewrite must write a backup");
        assert_eq!(&std::fs::read(&target).unwrap(), *new, "case {idx} target");
        assert_eq!(&std::fs::read(&bak).unwrap(), *old, "case {idx} backup");
    }
}

#[test]
fn test_rewrite_with_backup_false_leaves_existing_backup_untouched() {
    let temp_dir = tempfile::tempdir().unwrap();
    let target = temp_dir.path().join("refs.bib");
    std::fs::write(&target, b"v0").unwrap();

    let bak = rewrite_with_backup(&target, b"v1", true).unwrap().unwrap();
    assert_eq!(std::fs::read(&bak).unwrap(), b"v0");

    assert!(
        rewrite_with_backup(&target, b"v2", false)
            .unwrap()
            .is_none()
    );
    assert_eq!(std::fs::read(&target).unwrap(), b"v2");
    assert_eq!(
        std::fs::read(&bak).unwrap(),
        b"v0",
        "--no-backup must leave the earlier backup in place"
    );

    // An identical backed-up rewrite also leaves the backup untouched.
    assert!(rewrite_with_backup(&target, b"v2", true).unwrap().is_none());
    assert_eq!(std::fs::read(&bak).unwrap(), b"v0");
}

#[test]
fn test_write_backup_fails_when_bak_is_directory_and_leaves_no_temp_files() {
    let temp_dir = tempfile::tempdir().unwrap();
    let target = temp_dir.path().join("refs.bib");
    std::fs::write(&target, b"v").unwrap();
    std::fs::create_dir(temp_dir.path().join("refs.bib.bak")).unwrap();
    let before = sorted_entry_names(temp_dir.path());

    let err = write_backup(&target, b"v").unwrap_err().to_string();
    assert!(err.contains("Failed to write backup"), "{err}");
    assert!(temp_dir.path().join("refs.bib.bak").is_dir());
    assert_eq!(std::fs::read(&target).unwrap(), b"v");
    assert_eq!(sorted_entry_names(temp_dir.path()), before);
}

#[test]
fn test_replace_atomically_onto_directory_fails_and_leaves_no_temp_files() {
    let temp_dir = tempfile::tempdir().unwrap();
    let target = temp_dir.path().join("refs.bib");
    std::fs::create_dir(&target).unwrap();

    let err = replace_atomically(&target, b"v").unwrap_err().to_string();
    assert!(err.contains("persist"), "{err}");
    assert!(target.is_dir());
    assert_eq!(sorted_entry_names(temp_dir.path()), ["refs.bib"]);
}

#[test]
fn test_replace_atomically_creates_missing_parent_directories() {
    let temp_dir = tempfile::tempdir().unwrap();
    let target = temp_dir.path().join("new/sub/refs.bib");
    replace_atomically(&target, b"v").unwrap();
    assert_eq!(std::fs::read(&target).unwrap(), b"v");
}

#[cfg(unix)]
#[test]
#[ignore = "design question: should replace_atomically with identical bytes be a noop preserving inode/mtime, or always swap in a fresh inode?"]
fn test_replace_atomically_identical_bytes_preserves_inode_design_question() {
    use std::os::unix::fs::MetadataExt;
    let temp_dir = tempfile::tempdir().unwrap();
    let target = temp_dir.path().join("refs.bib");
    std::fs::write(&target, b"same").unwrap();
    let ino_before = std::fs::metadata(&target).unwrap().ino();

    replace_atomically(&target, b"same").unwrap();
    assert_eq!(std::fs::metadata(&target).unwrap().ino(), ino_before);
}

#[cfg(unix)]
#[test]
#[ignore = "design question: plain missing paths get parent directories created by stage_replacement, but a dangling symlink to a missing directory errors during resolution; should both create the referent directory?"]
fn test_rewrite_through_dangling_symlink_to_missing_directory_design_question() {
    let temp_dir = tempfile::tempdir().unwrap();
    let link = temp_dir.path().join("link.bib");
    std::os::unix::fs::symlink("missing/main.bib", &link).unwrap();

    assert!(rewrite_with_backup(&link, b"v1\n", true).unwrap().is_none());
    assert!(
        std::fs::symlink_metadata(&link)
            .unwrap()
            .file_type()
            .is_symlink()
    );
    assert_eq!(
        std::fs::read(temp_dir.path().join("missing/main.bib")).unwrap(),
        b"v1\n"
    );
}

#[test]
#[ignore = "design question: when a file is deleted by hand and later recreated by a backed-up rewrite, the deleted incarnation's stale .bak is left in place (backup_before_rewrite documents missing files leave the backup untouched); should creation clear it so undo cannot resurrect the deleted file?"]
fn test_rewrite_creating_file_clears_stale_backup_design_question() {
    let temp_dir = tempfile::tempdir().unwrap();
    let target = temp_dir.path().join("refs.bib");
    std::fs::write(&target, b"v1").unwrap();
    let bak = temp_dir.path().join("refs.bib.bak");
    std::fs::write(&bak, b"v0-stale").unwrap();
    std::fs::remove_file(&target).unwrap();

    assert!(rewrite_with_backup(&target, b"v2", true).unwrap().is_none());
    assert_eq!(std::fs::read(&target).unwrap(), b"v2");
    assert!(
        !bak.exists(),
        "the state before a creation write was 'missing', not the stale backup"
    );
}
