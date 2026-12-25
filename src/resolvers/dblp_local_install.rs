use super::{DblpStatus, dblp_db_path, dblp_remove, dblp_status, index_from_file};
use anyhow::Context;
use colored::*;
use std::fs;
use std::path::{Path, PathBuf};

const DBLP_DUMP_URL: &str = "https://dblp.org/xml/dblp.xml.gz";

/// Downloads `url` to `dest` atomically and returns the MD5 hex digest of
/// the bytes received.
pub async fn download_dblp_dump(url: &str, dest: &Path) -> anyhow::Result<String> {
    anyhow::ensure!(
        crate::transport::current_policy().can_request_online(),
        "downloading the DBLP dump requires network access (remove --offline or pass --dump <file>)"
    );
    let parent = dest.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)?;

    let client = reqwest::Client::builder()
        .user_agent(crate::transport::DEFAULT_USER_AGENT)
        .connect_timeout(std::time::Duration::from_secs(15))
        .timeout(std::time::Duration::from_secs(1800))
        .build()?;

    println!("Downloading DBLP dump from {} ...", url);
    let mut resp = client.get(url).send().await?.error_for_status()?;
    let expected_len = resp.content_length();

    let mut temp = tempfile::NamedTempFile::new_in(parent)?;
    let mut downloaded: u64 = 0;
    let mut digest = crate::resolvers::md5::Md5::new();
    let mut last_log = std::time::Instant::now();

    while let Some(chunk) = resp.chunk().await? {
        use std::io::Write;
        temp.write_all(&chunk)?;
        digest.update(&chunk);
        downloaded += chunk.len() as u64;
        if last_log.elapsed().as_secs() >= 5 {
            println!(
                "  Downloaded {:.1} MB...",
                downloaded as f64 / (1024.0 * 1024.0)
            );
            last_log = std::time::Instant::now();
        }
    }
    if let Some(expected) = expected_len
        && downloaded != expected
    {
        anyhow::bail!("DBLP download truncated: received {downloaded} of {expected} bytes");
    }
    temp.as_file().sync_all()?;
    temp.persist(dest)
        .context("failed to atomically commit downloaded DBLP dump")?;
    println!(
        "✓ Download complete ({:.1} MB).",
        downloaded as f64 / (1024.0 * 1024.0)
    );
    Ok(digest.finalize_hex())
}

/// Fetches dblp's published checksum (`<url>.md5`). `None` means no usable
/// checksum could be obtained; the caller then relies on the length and
/// gzip CRC checks alone.
async fn fetch_published_md5(url: &str) -> Option<String> {
    let client = reqwest::Client::builder()
        .user_agent(crate::transport::DEFAULT_USER_AGENT)
        .connect_timeout(std::time::Duration::from_secs(15))
        .timeout(std::time::Duration::from_secs(60))
        .build()
        .ok()?;
    let resp = client.get(format!("{url}.md5")).send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    crate::resolvers::md5::parse_md5_line(&resp.text().await.ok()?)
}

pub async fn install_dblp(dump: Option<&Path>, db_path: Option<&Path>) -> anyhow::Result<usize> {
    let target_db = db_path.map_or_else(dblp_db_path, |p| p.to_path_buf());
    if let Some(dump_path) = dump {
        println!(
            "Indexing DBLP dump from {} into {} ...",
            dump_path.display(),
            target_db.display()
        );
        let count = index_from_file(dump_path, &target_db)?;
        println!(
            "{} Indexed {} entries into {}.",
            "✓".green(),
            count,
            target_db.display()
        );
        return Ok(count);
    }

    let count = download_and_index(DBLP_DUMP_URL, &target_db).await?;
    println!(
        "{} Indexed {} entries into {}.",
        "✓".green(),
        count,
        target_db.display()
    );
    Ok(count)
}

/// Downloads into a private temporary file (deleted on drop, on success and
/// on failure alike) rather than a fixed `dblp.xml.gz` next to the database,
/// which could clobber and then delete a user's own dump.
pub(crate) async fn download_and_index(url: &str, target_db: &Path) -> anyhow::Result<usize> {
    let parent = match target_db.parent() {
        Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
        _ => PathBuf::from("."),
    };
    fs::create_dir_all(&parent)?;
    let dump_file = tempfile::Builder::new()
        .prefix(".dblp-dump-")
        .suffix(".xml.gz")
        .tempfile_in(&parent)?;
    let actual_md5 = download_dblp_dump(url, dump_file.path()).await?;
    match fetch_published_md5(url).await {
        Some(expected) if expected == actual_md5 => println!("✓ MD5 checksum verified."),
        Some(expected) => anyhow::bail!(
            "DBLP dump checksum mismatch: published MD5 {expected}, downloaded {actual_md5}; the existing database was left unchanged"
        ),
        None => {
            eprintln!("Warning: no published MD5 for {url}; relying on length and gzip CRC checks.")
        }
    }
    println!("Indexing DBLP dump into {} ...", target_db.display());
    index_from_file(dump_file.path(), target_db)
}

pub async fn handle_cli_action(action: crate::commands::config::DblpAction) -> anyhow::Result<()> {
    match action {
        crate::commands::config::DblpAction::Install { dump } => {
            anyhow::ensure!(
                !crate::config::is_nocfg(),
                "cannot modify local DBLP database while --nocfg is active"
            );
            install_dblp(dump.as_deref(), None).await?;
        }
        crate::commands::config::DblpAction::Status => {
            let status = dblp_status()?;
            print_status(&status);
        }
        crate::commands::config::DblpAction::Remove => {
            anyhow::ensure!(
                !crate::config::is_nocfg(),
                "cannot modify local DBLP database while --nocfg is active"
            );
            let path = dblp_db_path();
            if dblp_remove()? {
                println!(
                    "{} Removed local DBLP database at {}.",
                    "✓".green(),
                    path.display()
                );
            } else {
                println!("No local DBLP database at {}.", path.display());
            }
        }
    }
    Ok(())
}

fn print_status(status: &DblpStatus) {
    println!("{}", "Local DBLP Database:".bold());
    println!("  Path: {}", status.path.display());
    if status.exists {
        println!("  Status: {}", "Installed".green().bold());
        println!("  Records: {}", format_number(status.record_count));
        println!("  File size: {}", format_bytes(status.file_size_bytes));
        if let Some(t) = status.last_modified {
            let dt = jiff::Timestamp::try_from(t).unwrap_or(jiff::Timestamp::UNIX_EPOCH);
            println!("  Last modified: {}", dt.strftime("%Y-%m-%d %H:%M:%S UTC"));
        }
    } else {
        println!("  Status: {}", "Not installed".yellow());
        println!("  Run \"dider config dblp install\" to download and index the DBLP dataset.");
    }
}

fn format_number(n: usize) -> String {
    let s = n.to_string();
    let chars: Vec<char> = s.chars().collect();
    chars
        .iter()
        .enumerate()
        .fold(String::new(), |mut acc, (i, c)| {
            if i > 0 && (chars.len() - i).is_multiple_of(3) {
                acc.push(',');
            }
            acc.push(*c);
            acc
        })
}

fn format_bytes(bytes: u64) -> String {
    let kb = 1024.0;
    let b = bytes as f64;
    if b < kb {
        format!("{bytes} B")
    } else if b < kb * kb {
        format!("{:.1} KB", b / kb)
    } else if b < kb * kb * kb {
        format!("{:.1} MB", b / (kb * kb))
    } else {
        format!("{:.2} GB", b / (kb * kb * kb))
    }
}
