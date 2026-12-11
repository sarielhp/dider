use rusqlite::Connection;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex};

pub const DEFAULT_CACHE_FILENAME: &str = "query_cache.db";

/// Builds the cache key for one HTTP GET request.
///
/// The key must identify everything about the request that can change the
/// response, so it covers the service, the `Accept` header (any), and the
/// full URL. Components are length-prefixed: a separator occurring inside
/// the service, header, or URL can never shift a boundary and forge a
/// collision with a different request. `None` and `Some("")` Accept values
/// stay distinct (`-1` vs `0`).
///
/// Rows stored by older versions under the bare URL are simply never read
/// again; `config cache clean` removes them.
pub fn request_key(url: &str, service: &str, accept: Option<&str>) -> String {
    let accept_len = accept.map_or_else(|| "-1".to_string(), |a| a.len().to_string());
    format!(
        "httpcache-v1:GET|{}:{}|{}:{}|{}",
        service.len(),
        service,
        accept_len,
        accept.unwrap_or(""),
        url
    )
}

pub fn resolve_cache_path() -> PathBuf {
    if let Ok(env_path) = std::env::var("DIDER_CACHE_PATH") {
        let trimmed = env_path.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(crate::config::expand_tilde(trimmed));
        }
    }
    // Unit tests must never write into the user's real cache directory.
    if cfg!(test) {
        return PathBuf::from(":memory:");
    }
    if let Some(dir) = dirs::cache_dir() {
        return dir.join("dider").join(DEFAULT_CACHE_FILENAME);
    }
    if let Some(home) = dirs::home_dir() {
        return home
            .join(".cache")
            .join("dider")
            .join(DEFAULT_CACHE_FILENAME);
    }
    PathBuf::from(".cache")
        .join("dider")
        .join(DEFAULT_CACHE_FILENAME)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CachedResponse {
    pub url: String,
    pub service: String,
    pub status: u16,
    pub body: Vec<u8>,
    pub cached_at: u64,
}

impl CachedResponse {
    pub fn text(&self) -> Result<String, std::string::FromUtf8Error> {
        String::from_utf8(self.body.clone())
    }

    pub fn text_lossy(&self) -> std::borrow::Cow<'_, str> {
        String::from_utf8_lossy(&self.body)
    }

    pub fn json<T: serde::de::DeserializeOwned>(&self) -> serde_json::Result<T> {
        serde_json::from_slice(&self.body)
    }
}

#[derive(Debug, Clone, Default)]
pub struct CacheStats {
    pub path: Option<PathBuf>,
    pub total_entries: usize,
    /// Cached OCR transcriptions (separate table, also removed by `clear`).
    pub ocr_entries: usize,
    pub service_counts: HashMap<String, usize>,
    pub file_size_bytes: u64,
}

#[derive(Clone)]
pub struct HttpCache {
    conn: Arc<Mutex<Connection>>,
    db_path: Option<PathBuf>,
    /// Set once any read/write against the database fails at runtime, so
    /// the user hears about a dead cache (disk full, another process
    /// replaced the file, ...) exactly once instead of being silently
    /// served misses forever.
    failure_warned: Arc<AtomicBool>,
}

/// Checks that an existing cache table still has the shape this build
/// writes. A future version may add columns only with a default (or
/// nullable): any other extra column would make every INSERT fail, which
/// callers would experience as a silently dead cache. Failing the open
/// makes `global_cache` fall back to memory (with a warning) and makes
/// explicit inspection commands report the problem instead.
fn validate_cache_table(conn: &Connection, table: &str, required: &[&str]) -> anyhow::Result<()> {
    // `table` is always one of the two literals below, never user input.
    let mut stmt = conn.prepare(&format!("PRAGMA table_info({table})"))?;
    let columns: Vec<(String, i64, rusqlite::types::Value)> = stmt
        .query_map([], |row| Ok((row.get(1)?, row.get(3)?, row.get(4)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    drop(stmt);
    for name in required {
        anyhow::ensure!(
            columns.iter().any(|(column, _, _)| column == name),
            "cache table {table} is missing column {name}; \
             refusing to use an incompatible cache database"
        );
    }
    for (name, notnull, default) in &columns {
        let known = required.contains(&name.as_str());
        anyhow::ensure!(
            known || *notnull == 0 || !matches!(default, rusqlite::types::Value::Null),
            "cache table {table} has incompatible column {name} \
             (NOT NULL without a default); refusing to use an incompatible cache database"
        );
    }
    Ok(())
}

const SCHEMA_BATCH: &str = "PRAGMA journal_mode = WAL;
         CREATE TABLE IF NOT EXISTS http_cache (
             url TEXT PRIMARY KEY,
             service TEXT NOT NULL,
             status INTEGER NOT NULL,
             body BLOB NOT NULL,
             cached_at INTEGER NOT NULL
         );
         CREATE INDEX IF NOT EXISTS idx_http_cache_service ON http_cache(service);
         CREATE TABLE IF NOT EXISTS ocr_cache (
             pdf_hash TEXT PRIMARY KEY,
             page_count INTEGER NOT NULL,
             text TEXT NOT NULL,
             cached_at INTEGER NOT NULL
         );";

fn init_db(conn: &Connection) -> anyhow::Result<()> {
    conn.busy_timeout(std::time::Duration::from_millis(5000))?;
    // Changing the journal mode does not wait out the busy timeout, so
    // several processes opening a fresh cache at once can meet a locked
    // database here. The batch is idempotent; retry it briefly.
    let mut attempts = 0;
    loop {
        match conn.execute_batch(SCHEMA_BATCH) {
            Ok(()) => break,
            Err(e) if e.to_string().contains("locked") && attempts < 50 => {
                attempts += 1;
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            Err(e) => return Err(e.into()),
        }
    }
    validate_cache_table(
        conn,
        "http_cache",
        &["url", "service", "status", "body", "cached_at"],
    )?;
    validate_cache_table(
        conn,
        "ocr_cache",
        &["pdf_hash", "page_count", "text", "cached_at"],
    )?;
    Ok(())
}

/// Sets mode 0600 on an existing regular file (best effort). Directories
/// and symlinks to nowhere are left alone.
#[cfg(unix)]
fn restrict_file_permissions(path: &std::path::Path) {
    use std::os::unix::fs::PermissionsExt;
    if let Ok(meta) = std::fs::metadata(path)
        && meta.is_file()
    {
        let mut perms = meta.permissions();
        perms.set_mode(0o600);
        let _ = std::fs::set_permissions(path, perms);
    }
}

impl HttpCache {
    pub fn open_default() -> anyhow::Result<Self> {
        let path = resolve_cache_path();
        if path.to_string_lossy() == ":memory:" {
            Self::in_memory()
        } else {
            Self::open_at(path)
        }
    }

    pub fn open_at(path: PathBuf) -> anyhow::Result<Self> {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
            && !parent.exists()
        {
            // Only a directory created here is made private; an existing
            // one (e.g. DIDER_CACHE_PATH=~/papers/cache.db) keeps its mode.
            std::fs::create_dir_all(parent)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = std::fs::set_permissions(parent, std::fs::Permissions::from_mode(0o700));
            }
        }
        // Tighten permissions BEFORE opening: SQLite decides read-only
        // access from the mode at open time and keeps that file
        // descriptor, so chmod-ing an already-open read-only database
        // would come too late. The post-open pass below covers a file
        // this open just created.
        #[cfg(unix)]
        restrict_file_permissions(&path);
        let conn = Connection::open(&path)?;
        #[cfg(unix)]
        restrict_file_permissions(&path);
        init_db(&conn)?;
        #[cfg(unix)]
        {
            // The WAL sidecars created by init_db hold the same private
            // query/OCR bodies as the database file itself.
            use std::os::unix::fs::PermissionsExt;
            let path_str = path.to_string_lossy();
            for suffix in ["-wal", "-shm"] {
                let sidecar = PathBuf::from(format!("{path_str}{suffix}"));
                if sidecar.exists() {
                    let _ =
                        std::fs::set_permissions(&sidecar, std::fs::Permissions::from_mode(0o600));
                }
            }
        }
        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
            db_path: Some(path),
            failure_warned: Arc::new(AtomicBool::new(false)),
        })
    }

    /// Opens the configured cache for inspection without creating it:
    /// `Ok(None)` when the database file does not exist yet. Unlike
    /// `global_cache`, an unreadable cache is an error, not an empty
    /// in-memory stand-in.
    pub fn open_existing_default() -> anyhow::Result<Option<Self>> {
        let path = resolve_cache_path();
        if path.to_string_lossy() == ":memory:" {
            return Self::in_memory().map(Some);
        }
        if !path.exists() {
            return Ok(None);
        }
        Self::open_at(path.clone())
            .map(Some)
            .map_err(|e| anyhow::anyhow!("failed to open cache {}: {e:#}", path.display()))
    }

    pub fn in_memory() -> anyhow::Result<Self> {
        let conn = Connection::open_in_memory()?;
        init_db(&conn)?;
        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
            db_path: None,
            failure_warned: Arc::new(AtomicBool::new(false)),
        })
    }

    pub fn path(&self) -> Option<&PathBuf> {
        self.db_path.as_ref()
    }

    fn warn_once(&self, error: &dyn std::fmt::Display) {
        if !self.failure_warned.swap(true, Ordering::SeqCst) {
            eprintln!(
                "Warning: persistent cache operation failed ({error}); continuing without the cache"
            );
        }
    }

    pub fn get(&self, url: &str) -> Option<CachedResponse> {
        let conn = match self.conn.lock() {
            Ok(conn) => conn,
            Err(e) => {
                self.warn_once(&e);
                return None;
            }
        };
        let mut stmt = match conn.prepare_cached(
            "SELECT url, service, status, body, cached_at FROM http_cache WHERE url = ?1",
        ) {
            Ok(stmt) => stmt,
            Err(e) => {
                self.warn_once(&e);
                return None;
            }
        };
        match stmt.query_row([url], |row| {
            Ok(CachedResponse {
                url: row.get(0)?,
                service: row.get(1)?,
                status: row.get::<_, u32>(2)? as u16,
                body: row.get(3)?,
                cached_at: row.get(4)?,
            })
        }) {
            Ok(cached) => Some(cached),
            Err(rusqlite::Error::QueryReturnedNoRows) => None,
            Err(e) => {
                self.warn_once(&e);
                None
            }
        }
    }

    pub fn set(&self, url: &str, service: &str, status: u16, body: &[u8]) -> anyhow::Result<bool> {
        if status != 200 {
            return Ok(false);
        }
        let conn = match self.conn.lock() {
            Ok(conn) => conn,
            Err(e) => {
                self.warn_once(&e);
                return Err(anyhow::anyhow!("cache lock poisoned: {e}"));
            }
        };
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        match conn.execute(
            "INSERT OR REPLACE INTO http_cache (url, service, status, body, cached_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            rusqlite::params![url, service, status as u32, body, now],
        ) {
            Ok(_) => Ok(true),
            Err(e) => {
                self.warn_once(&e);
                Err(e.into())
            }
        }
    }

    pub fn get_ocr(&self, pdf_hash: &str) -> Option<String> {
        let conn = match self.conn.lock() {
            Ok(conn) => conn,
            Err(e) => {
                self.warn_once(&e);
                return None;
            }
        };
        let mut stmt = match conn.prepare_cached("SELECT text FROM ocr_cache WHERE pdf_hash = ?1") {
            Ok(stmt) => stmt,
            Err(e) => {
                self.warn_once(&e);
                return None;
            }
        };
        match stmt.query_row([pdf_hash], |row| row.get(0)) {
            Ok(text) => Some(text),
            Err(rusqlite::Error::QueryReturnedNoRows) => None,
            Err(e) => {
                self.warn_once(&e);
                None
            }
        }
    }

    pub fn set_ocr(&self, pdf_hash: &str, page_count: usize, text: &str) -> anyhow::Result<()> {
        let conn = match self.conn.lock() {
            Ok(conn) => conn,
            Err(e) => {
                self.warn_once(&e);
                return Err(anyhow::anyhow!("cache lock poisoned: {e}"));
            }
        };
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        match conn.execute(
            "INSERT OR REPLACE INTO ocr_cache (pdf_hash, page_count, text, cached_at)
             VALUES (?1, ?2, ?3, ?4)",
            rusqlite::params![pdf_hash, page_count as i64, text, now],
        ) {
            Ok(_) => Ok(()),
            Err(e) => {
                self.warn_once(&e);
                Err(e.into())
            }
        }
    }

    /// Deletes every cached HTTP response and OCR transcription in one
    /// transaction and returns the number of rows removed from both tables.
    pub fn clear(&self) -> anyhow::Result<usize> {
        let mut conn = self
            .conn
            .lock()
            .map_err(|e| anyhow::anyhow!("cache lock poisoned: {e}"))?;
        let tx = conn.transaction()?;
        let http = tx.execute("DELETE FROM http_cache;", [])?;
        let ocr = tx.execute("DELETE FROM ocr_cache;", [])?;
        tx.commit()?;
        // Reclaiming space is best effort: the rows are already gone, and
        // VACUUM fails harmlessly while another process reads the cache.
        let _ = conn.execute("VACUUM;", []);
        Ok(http + ocr)
    }

    pub fn stats(&self) -> anyhow::Result<CacheStats> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| anyhow::anyhow!("cache lock poisoned: {e}"))?;
        let total: usize = conn.query_row("SELECT COUNT(*) FROM http_cache;", [], |r| r.get(0))?;
        let ocr_entries: usize =
            conn.query_row("SELECT COUNT(*) FROM ocr_cache;", [], |r| r.get(0))?;
        let mut stmt =
            conn.prepare("SELECT service, COUNT(*) FROM http_cache GROUP BY service;")?;
        let rows = stmt.query_map([], |r| {
            let s: String = r.get(0)?;
            let c: usize = r.get(1)?;
            Ok((s, c))
        })?;
        let mut service_counts = HashMap::new();
        for row in rows {
            let (service, count) = row?;
            service_counts.insert(service, count);
        }
        let file_size_bytes = self.compute_disk_size();
        Ok(CacheStats {
            path: self.db_path.clone(),
            total_entries: total,
            ocr_entries,
            service_counts,
            file_size_bytes,
        })
    }

    pub fn compute_disk_size(&self) -> u64 {
        let Some(path) = &self.db_path else {
            return 0;
        };
        let mut total = std::fs::metadata(path).map_or(0, |m| m.len());
        let path_str = path.to_string_lossy();
        let wal_path = PathBuf::from(format!("{path_str}-wal"));
        let shm_path = PathBuf::from(format!("{path_str}-shm"));
        if let Ok(m) = std::fs::metadata(&wal_path) {
            total += m.len();
        }
        if let Ok(m) = std::fs::metadata(&shm_path) {
            total += m.len();
        }
        total
    }
}

static GLOBAL_CACHE: LazyLock<HttpCache> = LazyLock::new(|| {
    HttpCache::open_default().unwrap_or_else(|e| {
        eprintln!(
            "Warning: failed to open persistent SQLite cache, falling back to in-memory: {e}"
        );
        HttpCache::in_memory().expect("in-memory cache fallback")
    })
});

pub fn global_cache() -> &'static HttpCache {
    &GLOBAL_CACHE
}

pub fn format_bytes(bytes: u64) -> String {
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

pub fn print_cache_stats(stats: &CacheStats) {
    use colored::Colorize;
    println!("{}", "Persistent Network Query Cache:".bold());
    match &stats.path {
        Some(p) => println!("  Path: {}", p.display()),
        None => println!("  Path: :memory:"),
    }
    println!("  Total entries: {}", stats.total_entries);
    println!("  OCR entries: {}", stats.ocr_entries);
    println!("  Disk size: {}", format_bytes(stats.file_size_bytes));
    if !stats.service_counts.is_empty() {
        println!("  Services breakdown:");
        let mut services: Vec<_> = stats.service_counts.iter().collect();
        services.sort_by_key(|(s, _)| *s);
        for (service, count) in services {
            println!("    - {}: {} entries", service, count);
        }
    }
}

#[cfg(test)]
#[path = "http_cache_tests.rs"]
mod tests;
