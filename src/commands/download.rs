use crate::downloader::Downloader;

use std::path::Path;

pub async fn run(
    file_path: &str,
    target_dir: &str,
    threads: usize,
    timeout: u64,
    overwrite: bool,
) -> anyhow::Result<()> {
    anyhow::ensure!(
        crate::transport::current_policy().can_request_online(),
        "pdf fetch requires network access (remove --offline)"
    );
    anyhow::ensure!(
        !file_path.is_empty() && !target_dir.is_empty(),
        "usage: dider pdf fetch <file.bib> <target_dir> [options]"
    );
    anyhow::ensure!(threads > 0, "--threads must be greater than zero");

    let path = Path::new(file_path);
    anyhow::ensure!(path.exists(), "file '{file_path}' does not exist");
    let target = Path::new(target_dir);
    anyhow::ensure!(
        !target.exists() || target.is_dir(),
        "target '{target_dir}' exists and is not a directory"
    );

    println!("Loading {}...", file_path);
    let bib = crate::parser::load_bib_file(path)
        .map_err(|e| anyhow::anyhow!("Failed to parse bib file: {:#}", e))?;

    let count = bib.len();
    println!(
        "Found {} entries. Starting download into {}...",
        count, target_dir
    );

    Downloader::download(bib, target_dir, threads, timeout, overwrite).await?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_download_validation_errors_are_returned_not_exits() {
        let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
        let temp_dir = tempfile::tempdir().unwrap();
        let dir = temp_dir.path().to_string_lossy().to_string();
        let missing = temp_dir.path().join("missing.bib");

        let err = run(&missing.to_string_lossy(), &dir, 1, 10, false)
            .await
            .unwrap_err();
        assert!(err.to_string().contains("does not exist"), "{err}");

        let bib = temp_dir.path().join("refs.bib");
        std::fs::write(&bib, "@article{a, title={A}}\n").unwrap();
        let bib_str = bib.to_string_lossy().to_string();
        let err = run(&bib_str, &dir, 0, 10, false).await.unwrap_err();
        assert!(err.to_string().contains("--threads"), "{err}");

        let err = run(&bib_str, &bib_str, 1, 10, false).await.unwrap_err();
        assert!(err.to_string().contains("not a directory"), "{err}");
    }

    #[tokio::test]
    async fn test_download_read_error_context() {
        let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
        let temp_dir = tempfile::tempdir().unwrap();
        let dir_as_file = temp_dir.path().join("dir_file.bib");
        std::fs::create_dir(&dir_as_file).unwrap();

        let res = run(
            &dir_as_file.to_string_lossy(),
            &temp_dir.path().to_string_lossy(),
            1,
            10,
            false,
        )
        .await;
        assert!(res.is_err());
        let err_msg = format!("{:#}", res.unwrap_err());
        assert!(
            err_msg.contains("failed to read bib file"),
            "Expected context in: {err_msg}"
        );
    }

    #[tokio::test]
    async fn test_download_rejects_offline_policy() {
        let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
        let _policy = crate::transport::TestGlobalPolicyGuard::set_offline(true);
        let temp_dir = tempfile::tempdir().unwrap();
        let bib = temp_dir.path().join("refs.bib");
        std::fs::write(&bib, "@article{a, title={A}}\n").unwrap();
        let err = run(
            &bib.to_string_lossy(),
            &temp_dir.path().to_string_lossy(),
            1,
            10,
            false,
        )
        .await
        .unwrap_err();
        assert!(err.to_string().contains("--offline"), "{err}");
    }
}
