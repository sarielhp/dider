use anyhow::Context;
use rusqlite::{Connection, OpenFlags, params};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use std::time::SystemTime;

pub(crate) static DBLP_CONN_CACHE: LazyLock<Mutex<HashMap<PathBuf, Connection>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DblpStatus {
    pub exists: bool,
    pub path: PathBuf,
    pub record_count: usize,
    pub file_size_bytes: u64,
    pub last_modified: Option<SystemTime>,
}

pub(crate) struct DblpRow {
    pub(crate) key: String,
    pub(crate) title: String,
    pub(crate) authors: String,
    pub(crate) year: String,
    pub(crate) venue: String,
    pub(crate) entry_type: String,
    pub(crate) doi: String,
    pub(crate) url: String,
    pub(crate) publisher: String,
    pub(crate) isbn: String,
}

pub fn dblp_db_path() -> PathBuf {
    if let Ok(env_path) = std::env::var("DIDER_DBLP_DB") {
        // Like DIDER_CACHE_PATH: trim surrounding whitespace (a
        // whitespace-only value means unset) and expand a leading `~/`.
        let trimmed = env_path.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(crate::config::expand_tilde(trimmed));
        }
    }
    let base = dirs::data_dir()
        .or_else(|| dirs::home_dir().map(|h| h.join(".local").join("share")))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("dider").join("dblp.db")
}

pub fn dblp_status() -> anyhow::Result<DblpStatus> {
    if crate::config::is_nocfg() {
        return Ok(DblpStatus {
            exists: false,
            path: dblp_db_path(),
            record_count: 0,
            file_size_bytes: 0,
            last_modified: None,
        });
    }
    dblp_status_at(&dblp_db_path())
}

pub fn dblp_status_at(path: &Path) -> anyhow::Result<DblpStatus> {
    if !path.exists() {
        return Ok(DblpStatus {
            exists: false,
            path: path.to_path_buf(),
            record_count: 0,
            file_size_bytes: 0,
            last_modified: None,
        });
    }

    let meta = fs::metadata(path)?;
    let file_size_bytes = meta.len();
    let last_modified = meta.modified().ok();

    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    // A corrupt file or a foreign database is an error, not "Installed"
    // with zero records.
    let record_count: usize = conn
        .query_row("SELECT COUNT(*) FROM dblp_entries;", [], |r| r.get(0))
        .with_context(|| format!("{} is not a readable dider DBLP database", path.display()))?;

    Ok(DblpStatus {
        exists: true,
        path: path.to_path_buf(),
        record_count,
        file_size_bytes,
        last_modified,
    })
}

pub fn dblp_remove() -> anyhow::Result<bool> {
    dblp_remove_at(&dblp_db_path())
}

/// SQLite companion files are named by appending to the full file name
/// (`dblp.db-journal`), whatever the database's extension.
fn sqlite_sidecar(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(suffix);
    PathBuf::from(name)
}

fn is_dblp_database(path: &Path) -> bool {
    let Ok(conn) = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY) else {
        return false;
    };
    conn.query_row(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'dblp_entries';",
        [],
        |r| r.get::<_, i64>(0),
    )
    .is_ok_and(|n| n == 1)
}

/// Deletes the database and its SQLite sidecars. Returns `false` when
/// nothing was installed. Refuses to delete a file that is not a dider
/// DBLP database, so a mistyped `DIDER_DBLP_DB` cannot destroy user data.
pub fn dblp_remove_at(path: &Path) -> anyhow::Result<bool> {
    if let Ok(mut cache) = DBLP_CONN_CACHE.lock() {
        cache.remove(path);
    }
    if !path.exists() {
        return Ok(false);
    }
    if !path.is_file() || !is_dblp_database(path) {
        anyhow::bail!(
            "refusing to remove {}: not a dider DBLP database",
            path.display()
        );
    }
    fs::remove_file(path).with_context(|| format!("failed to remove {}", path.display()))?;
    for suffix in ["-journal", "-wal", "-shm"] {
        let sidecar = sqlite_sidecar(path, suffix);
        if sidecar.exists() {
            fs::remove_file(&sidecar)
                .with_context(|| format!("failed to remove {}", sidecar.display()))?;
        }
    }
    Ok(true)
}

pub fn open_or_create_db(path: &Path) -> anyhow::Result<Connection> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let conn = Connection::open(path)?;
    conn.execute_batch(
        "PRAGMA synchronous = OFF;
         PRAGMA journal_mode = MEMORY;
         PRAGMA cache_size = -64000;
         CREATE TABLE IF NOT EXISTS dblp_entries (
             key TEXT PRIMARY KEY,
             title TEXT,
             authors TEXT,
             year TEXT,
             venue TEXT,
             entry_type TEXT,
             doi TEXT,
             url TEXT,
             publisher TEXT,
             isbn TEXT
         );
         CREATE VIRTUAL TABLE IF NOT EXISTS dblp_fts USING fts5(
             title,
             authors,
             key
         );",
    )?;
    Ok(conn)
}

pub(crate) fn commit_batch(conn: &mut Connection, batch: &[DblpRow]) -> anyhow::Result<()> {
    if batch.is_empty() {
        return Ok(());
    }
    let tx = conn.transaction()?;
    {
        let mut stmt_entry = tx.prepare_cached(
            "INSERT OR REPLACE INTO dblp_entries
             (key, title, authors, year, venue, entry_type, doi, url, publisher, isbn)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10);",
        )?;
        let mut stmt_fts =
            tx.prepare_cached("INSERT INTO dblp_fts (title, authors, key) VALUES (?1, ?2, ?3);")?;

        for row in batch {
            stmt_entry.execute(params![
                row.key,
                row.title,
                row.authors,
                row.year,
                row.venue,
                row.entry_type,
                row.doi,
                row.url,
                row.publisher,
                row.isbn,
            ])?;
            stmt_fts.execute(params![row.title, row.authors, row.key])?;
        }
    }
    tx.commit()?;
    Ok(())
}
