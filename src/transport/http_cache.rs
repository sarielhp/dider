use rusqlite::Connection;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, LazyLock, Mutex};

pub const DEFAULT_CACHE_FILENAME: &str = "query_cache.db";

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
}

fn init_db(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "PRAGMA journal_mode = WAL;
         PRAGMA busy_timeout = 5000;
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
         );",
    )?;
    Ok(())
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
        let conn = Connection::open(&path)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if let Ok(meta) = std::fs::metadata(&path) {
                let mut perms = meta.permissions();
                perms.set_mode(0o600);
                let _ = std::fs::set_permissions(&path, perms);
            }
        }
        init_db(&conn)?;
        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
            db_path: Some(path),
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
        })
    }

    pub fn path(&self) -> Option<&PathBuf> {
        self.db_path.as_ref()
    }

    pub fn get(&self, url: &str) -> Option<CachedResponse> {
        let conn = self.conn.lock().ok()?;
        let mut stmt = conn
            .prepare_cached(
                "SELECT url, service, status, body, cached_at FROM http_cache WHERE url = ?1",
            )
            .ok()?;
        stmt.query_row([url], |row| {
            Ok(CachedResponse {
                url: row.get(0)?,
                service: row.get(1)?,
                status: row.get::<_, u32>(2)? as u16,
                body: row.get(3)?,
                cached_at: row.get(4)?,
            })
        })
        .ok()
    }

    pub fn set(&self, url: &str, service: &str, status: u16, body: &[u8]) -> anyhow::Result<bool> {
        if status != 200 {
            return Ok(false);
        }
        let conn = self
            .conn
            .lock()
            .map_err(|e| anyhow::anyhow!("cache lock poisoned: {e}"))?;
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        conn.execute(
            "INSERT OR REPLACE INTO http_cache (url, service, status, body, cached_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            rusqlite::params![url, service, status as u32, body, now],
        )?;
        Ok(true)
    }

    pub fn get_ocr(&self, pdf_hash: &str) -> Option<String> {
        let conn = self.conn.lock().ok()?;
        let mut stmt = conn
            .prepare_cached("SELECT text FROM ocr_cache WHERE pdf_hash = ?1")
            .ok()?;
        stmt.query_row([pdf_hash], |row| row.get(0)).ok()
    }

    pub fn set_ocr(&self, pdf_hash: &str, page_count: usize, text: &str) -> anyhow::Result<()> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| anyhow::anyhow!("cache lock poisoned: {e}"))?;
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        conn.execute(
            "INSERT OR REPLACE INTO ocr_cache (pdf_hash, page_count, text, cached_at)
             VALUES (?1, ?2, ?3, ?4)",
            rusqlite::params![pdf_hash, page_count as i64, text, now],
        )?;
        Ok(())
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
mod tests {
    use super::*;

    #[test]
    fn test_http_cache_insert_and_lookup_hit() {
        let cache = HttpCache::in_memory().expect("in-memory cache");
        let url = "https://api.crossref.org/works/10.1000/1";
        let body = br#"{"message":{"title":["Example Paper"]}}"#;

        assert!(cache.get(url).is_none());

        let res = cache.set(url, "crossref", 200, body);
        assert!(res.is_ok());
        assert!(res.unwrap());

        let cached = cache.get(url).expect("cached entry exists");
        assert_eq!(cached.url, url);
        assert_eq!(cached.service, "crossref");
        assert_eq!(cached.status, 200);
        assert_eq!(cached.body, body);
        assert!(cached.cached_at > 0);

        let json_val: serde_json::Value = cached.json().expect("valid json");
        assert_eq!(json_val["message"]["title"][0], "Example Paper");
        assert!(cached.text().unwrap().contains("Example Paper"));
    }

    #[test]
    fn test_http_cache_miss() {
        let cache = HttpCache::in_memory().expect("in-memory cache");
        assert!(cache.get("https://nonexistent.org/works/404").is_none());
    }

    #[test]
    fn test_http_cache_only_caches_200_ok() {
        let cache = HttpCache::in_memory().expect("in-memory cache");
        let res404 = cache.set("https://api.org/404", "crossref", 404, b"Not Found");
        assert!(!res404.unwrap());
        assert!(cache.get("https://api.org/404").is_none());

        let res500 = cache.set("https://api.org/500", "crossref", 500, b"Server Error");
        assert!(!res500.unwrap());
        assert!(cache.get("https://api.org/500").is_none());
    }

    #[test]
    fn test_http_cache_multi_service_filtering_and_stats() {
        let cache = HttpCache::in_memory().expect("in-memory cache");
        cache
            .set("https://crossref/1", "crossref", 200, b"c1")
            .unwrap();
        cache
            .set("https://crossref/2", "crossref", 200, b"c2")
            .unwrap();
        cache.set("https://dblp/1", "dblp", 200, b"d1").unwrap();
        cache.set("https://dblp/2", "dblp", 200, b"d2").unwrap();
        cache.set("https://dblp/3", "dblp", 200, b"d3").unwrap();
        cache.set("gemini:prompt1", "gemini", 200, b"g1").unwrap();

        let stats = cache.stats().expect("stats");
        assert_eq!(stats.total_entries, 6);
        assert_eq!(stats.service_counts.get("crossref"), Some(&2));
        assert_eq!(stats.service_counts.get("dblp"), Some(&3));
        assert_eq!(stats.service_counts.get("gemini"), Some(&1));
    }

    #[test]
    fn test_http_cache_clear_and_invalidation() {
        let cache = HttpCache::in_memory().expect("in-memory cache");
        cache.set("https://dblp/1", "dblp", 200, b"d1").unwrap();
        cache.set("https://dblp/2", "dblp", 200, b"d2").unwrap();

        assert_eq!(cache.stats().unwrap().total_entries, 2);
        let cleared = cache.clear().expect("clear success");
        assert_eq!(cleared, 2);
        assert_eq!(cache.stats().unwrap().total_entries, 0);
        assert!(cache.get("https://dblp/1").is_none());
    }

    #[test]
    fn test_http_cache_wal_mode_and_file_persistence() {
        let temp_dir = tempfile::tempdir().expect("tempdir");
        let db_path = temp_dir.path().join("sub").join("test_cache.db");

        let cache = HttpCache::open_at(db_path.clone()).expect("open_at");
        cache
            .set("https://arxiv/123", "arxiv", 200, b"arxiv content")
            .unwrap();
        let stats = cache.stats().unwrap();
        assert_eq!(stats.total_entries, 1);
        assert!(stats.file_size_bytes > 0);

        // Reopen from disk in separate connection
        let reopened = HttpCache::open_at(db_path).expect("reopen");
        let cached = reopened
            .get("https://arxiv/123")
            .expect("found in reopened");
        assert_eq!(cached.body, b"arxiv content");
    }

    #[test]
    fn test_resolve_cache_path_env_override() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let _env_guard =
            crate::config::TestEnvGuard::set("DIDER_CACHE_PATH", "/tmp/custom_cache.db");
        let resolved = resolve_cache_path();
        assert_eq!(resolved, PathBuf::from("/tmp/custom_cache.db"));
    }

    #[test]
    fn test_resolve_cache_path_env_trim_tilde_spaces_unicode_and_empty() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        // Surrounding whitespace is trimmed; inner spaces/unicode kept.
        {
            let _env = crate::config::TestEnvGuard::set(
                "DIDER_CACHE_PATH",
                "  /tmp/my cache ünï/query_cache.db  ",
            );
            assert_eq!(
                resolve_cache_path(),
                PathBuf::from("/tmp/my cache ünï/query_cache.db")
            );
        }
        // A leading ~/ expands even when the shell did not.
        {
            let _env = crate::config::TestEnvGuard::set("DIDER_CACHE_PATH", "~/papers/cache.db");
            assert_eq!(
                resolve_cache_path(),
                dirs::home_dir().unwrap().join("papers/cache.db")
            );
        }
        // Empty/whitespace-only means unset: tests fall back to memory.
        for value in ["", "   "] {
            let _env = crate::config::TestEnvGuard::set("DIDER_CACHE_PATH", value);
            assert_eq!(resolve_cache_path(), PathBuf::from(":memory:"), "{value:?}");
        }
    }

    #[test]
    fn test_ocr_cache_in_memory_and_file_persistence() {
        let mem_cache = HttpCache::in_memory().expect("in-memory cache");
        assert_eq!(mem_cache.get_ocr("hash123"), None);

        mem_cache
            .set_ocr("hash123", 5, "extracted text 123")
            .expect("set_ocr");
        assert_eq!(
            mem_cache.get_ocr("hash123"),
            Some("extracted text 123".to_string())
        );

        mem_cache
            .set_ocr("hash123", 5, "updated text 123")
            .expect("set_ocr update");
        assert_eq!(
            mem_cache.get_ocr("hash123"),
            Some("updated text 123".to_string())
        );

        let temp_dir = tempfile::tempdir().expect("tempdir");
        let db_path = temp_dir.path().join("ocr_cache.db");
        let file_cache = HttpCache::open_at(db_path.clone()).expect("open_at");
        file_cache
            .set_ocr("pdf_sha256_abc", 10, "scanned paper references")
            .expect("set_ocr file");

        let reopened = HttpCache::open_at(db_path).expect("reopen file cache");
        assert_eq!(
            reopened.get_ocr("pdf_sha256_abc"),
            Some("scanned paper references".to_string())
        );
        assert_eq!(reopened.get_ocr("nonexistent_hash"), None);

        reopened.clear().expect("clear");
        assert_eq!(reopened.get_ocr("pdf_sha256_abc"), None);
    }

    /// Regression: `clear` reported only HTTP rows and ignored a failed
    /// OCR delete; `stats` did not show OCR rows at all.
    #[test]
    fn test_http_cache_clear_counts_and_reports_ocr_rows() {
        let cache = HttpCache::in_memory().expect("in-memory cache");
        cache.set("https://dblp/1", "dblp", 200, b"d1").unwrap();
        cache.set_ocr("hash", 1, "text").unwrap();
        let stats = cache.stats().unwrap();
        assert_eq!((stats.total_entries, stats.ocr_entries), (1, 1));
        assert_eq!(cache.clear().unwrap(), 2);
        let stats = cache.stats().unwrap();
        assert_eq!((stats.total_entries, stats.ocr_entries), (0, 0));
    }

    #[test]
    fn test_open_existing_default_never_creates_the_cache() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let temp_dir = tempfile::tempdir().expect("tempdir");
        let db_path = temp_dir.path().join("sub").join("cache.db");
        let _env = crate::config::TestEnvGuard::set("DIDER_CACHE_PATH", &db_path);
        assert!(HttpCache::open_existing_default().unwrap().is_none());
        assert!(!db_path.exists() && !db_path.parent().unwrap().exists());

        HttpCache::open_at(db_path.clone()).unwrap();
        let cache = HttpCache::open_existing_default().unwrap().expect("exists");
        assert_eq!(cache.path(), Some(&db_path));
    }

    #[test]
    fn test_open_existing_default_reports_unreadable_cache() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let temp_dir = tempfile::tempdir().expect("tempdir");
        let db_path = temp_dir.path().join("cache.db");
        std::fs::write(&db_path, b"this is not a sqlite database at all......").unwrap();
        let _env = crate::config::TestEnvGuard::set("DIDER_CACHE_PATH", &db_path);
        assert!(HttpCache::open_existing_default().is_err());
    }

    /// Regression: opening a cache chmod-ed its existing parent to 0700.
    #[test]
    #[cfg(unix)]
    fn test_http_cache_keeps_mode_of_existing_parent_directory() {
        use std::os::unix::fs::PermissionsExt;
        let temp_dir = tempfile::tempdir().expect("tempdir");
        let shared = temp_dir.path().join("papers");
        std::fs::create_dir(&shared).unwrap();
        std::fs::set_permissions(&shared, std::fs::Permissions::from_mode(0o755)).unwrap();
        HttpCache::open_at(shared.join("cache.db")).expect("open_at");
        let mode = std::fs::metadata(&shared).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o755);
    }

    #[test]
    #[cfg(unix)]
    fn test_http_cache_directory_and_file_permissions() {
        use std::os::unix::fs::PermissionsExt;

        let temp_dir = tempfile::tempdir().expect("tempdir");
        let cache_dir = temp_dir.path().join("secure_cache_dir");
        let db_path = cache_dir.join("query_cache.db");

        let _cache = HttpCache::open_at(db_path.clone()).expect("open_at");

        let dir_meta = std::fs::metadata(&cache_dir).expect("dir metadata");
        let dir_mode = dir_meta.permissions().mode() & 0o777;
        assert_eq!(
            dir_mode, 0o700,
            "Cache directory should have 0700 permissions"
        );

        let file_meta = std::fs::metadata(&db_path).expect("file metadata");
        let file_mode = file_meta.permissions().mode() & 0o777;
        assert_eq!(
            file_mode, 0o600,
            "Cache database file should have 0600 permissions"
        );
    }
}
