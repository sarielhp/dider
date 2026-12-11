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
    let _env_guard = crate::config::TestEnvGuard::set("DIDER_CACHE_PATH", "/tmp/custom_cache.db");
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

#[test]
fn test_request_key_distinguishes_every_request_component() {
    let url = "https://api.example.org/works?query.title=Graph+Theory&rows=6";
    let base = request_key(url, "crossref", None);
    // The one true equivalence: identical request, identical key.
    assert_eq!(base, request_key(url, "crossref", None));
    // Different URL path, query value, host, or scheme.
    assert_ne!(
        base,
        request_key("https://api.example.org/works/10.1/x", "crossref", None)
    );
    assert_ne!(
        base,
        request_key(
            "https://api.example.org/works?query.title=Graph+Theory&rows=7",
            "crossref",
            None
        )
    );
    assert_ne!(
        base,
        request_key(
            "https://other.example.org/works?query.title=Graph+Theory&rows=6",
            "crossref",
            None
        )
    );
    assert_ne!(
        base,
        request_key(
            "http://api.example.org/works?query.title=Graph+Theory&rows=6",
            "crossref",
            None
        )
    );
    // Different API provider for the very same URL.
    assert_ne!(base, request_key(url, "dblp", None));
    assert_ne!(base, request_key(url, "openalex", None));
    assert_ne!(base, request_key(url, "", None));
    // Accept headers that change the response body.
    assert_ne!(
        base,
        request_key(url, "crossref", Some("application/x-bibtex"))
    );
    assert_ne!(base, request_key(url, "crossref", Some("application/json")));
    assert_ne!(base, request_key(url, "crossref", Some("")));
    assert_ne!(base, request_key(url, "crossref", Some("text/html")));
    assert_ne!(
        request_key(url, "crossref", Some("application/json")),
        request_key(url, "crossref", Some("application/x-bibtex"))
    );
}

#[test]
fn test_request_key_treats_equivalent_looking_urls_as_distinct_requests() {
    // No normalization is promised: look-alike URLs get different keys.
    // That direction is safe (a miss, never a wrong hit), and every
    // caller builds its URLs deterministically.
    assert_ne!(
        request_key("https://x.org/w?a=1&b=2", "svc", None),
        request_key("https://x.org/w?b=2&a=1", "svc", None),
        "parameter order is not normalized"
    );
    assert_ne!(
        request_key("https://x.org/w/", "svc", None),
        request_key("https://x.org/w", "svc", None),
        "trailing slash is not normalized"
    );
    assert_ne!(
        request_key("https://X.org/w", "svc", None),
        request_key("https://x.org/w", "svc", None),
        "host case is not normalized"
    );
    assert_ne!(
        request_key("https://x.org/w?q=a%20b", "svc", None),
        request_key("https://x.org/w?q=a+b", "svc", None),
        "percent-encoding spellings are not normalized"
    );
    assert_ne!(
        request_key("https://x.org/w#fragment", "svc", None),
        request_key("https://x.org/w", "svc", None),
        "a fragment is part of the key text"
    );
}

#[test]
fn test_request_key_cannot_be_forged_across_component_boundaries() {
    // Adversarial components (separators, digits, colons, newlines,
    // empties) must never collapse two different requests onto one key.
    let requests: [(&str, &str, Option<&str>); 10] = [
        ("https://x/w", "ab", Some("c")),
        ("https://x/w", "a", Some("bc")),
        ("chttps://x/w", "ab", Some("")),
        ("https://x/w", "a|b", Some("")),
        ("https://x/w", "a", Some("b|")),
        ("https://x/w|0:|https://x/w", "", None),
        ("", "", None),
        ("", "", Some("")),
        ("https://x/w", "svc\nhttps://x/other", None),
        ("https://x/other", "svc", None),
    ];
    let keys: std::collections::HashSet<String> = requests
        .iter()
        .map(|(url, service, accept)| request_key(url, service, *accept))
        .collect();
    assert_eq!(keys.len(), requests.len());
}

#[test]
fn test_request_key_handles_unicode_components() {
    assert_ne!(
        request_key("https://x.org/ünïcode-🌟", "svc", None),
        request_key("https://x.org/unicode", "svc", None)
    );
    assert_ne!(
        request_key("https://x.org/w", "ünïcode", None),
        request_key("https://x.org/w", "unicode", None)
    );
    // Lengths are byte lengths: multibyte components cannot shift a
    // boundary either.
    assert_ne!(
        request_key("https://x/w", "é", None),
        request_key("https://x/w", "e", None)
    );
    assert_ne!(
        request_key("https://x/w", "svc", Some("application/json; ünïcode")),
        request_key("https://x/w", "svc", Some("application/json"))
    );
}

#[test]
fn test_cache_keys_isolate_service_and_accept_at_the_repository_level() {
    let cache = HttpCache::in_memory().unwrap();
    let url = "https://doi.org/10.1000/shared";
    let bib_key = request_key(url, "doi", Some("application/x-bibtex"));
    let json_key = request_key(url, "doi", Some("application/json"));
    let crossref_key = request_key(url, "crossref", Some("application/x-bibtex"));
    cache.set(&bib_key, "doi", 200, b"bibtex-body").unwrap();
    // Same URL, different Accept or provider: a miss, never the wrong body.
    assert!(cache.get(&json_key).is_none());
    assert!(cache.get(&crossref_key).is_none());
    assert!(
        cache.get(url).is_none(),
        "legacy bare-URL rows are not read through derived keys"
    );
    let hit = cache.get(&bib_key).expect("exact request hits");
    assert_eq!(hit.body, b"bibtex-body");
    assert_eq!(hit.service, "doi");
    assert_eq!(hit.status, 200);
}

#[test]
fn test_cache_set_rejects_every_non_200_status() {
    // Failures, rate limits, redirects: none of them may be stored as if
    // they were a real answer. A 404 "not found" is likewise not cached.
    let cache = HttpCache::in_memory().unwrap();
    for status in [
        100u16, 201, 204, 301, 400, 401, 403, 404, 408, 429, 500, 502, 503, 504,
    ] {
        let key = format!("https://api.org/status/{status}");
        assert!(
            !cache.set(&key, "svc", status, b"body").unwrap(),
            "HTTP {status} must not be cached"
        );
        assert!(
            cache.get(&key).is_none(),
            "HTTP {status} must not be readable"
        );
    }
    assert_eq!(cache.stats().unwrap().total_entries, 0);
}

#[test]
fn test_cache_round_trips_empty_and_binary_bodies() {
    let cache = HttpCache::in_memory().unwrap();
    assert!(cache.set("https://x/empty", "svc", 200, b"").unwrap());
    let empty = cache
        .get("https://x/empty")
        .expect("an empty 200 body is a hit, distinct from a miss");
    assert!(empty.body.is_empty());
    let binary: Vec<u8> = (0..=255u8).collect();
    cache.set("https://x/bin", "svc", 200, &binary).unwrap();
    let bin = cache.get("https://x/bin").unwrap();
    assert_eq!(bin.body, binary);
    assert!(bin.text().is_err(), "invalid UTF-8 stays invalid");
    assert!(bin.text_lossy().contains('�'));
}

#[test]
fn test_cache_keys_survive_unicode_nul_and_blank_variants() {
    let cache = HttpCache::in_memory().unwrap();
    let keys = ["", " ", "https://x.org/ünïcode-🌟", "a\0b", "a", "ab"];
    for (i, key) in keys.iter().enumerate() {
        let body = format!("body-{i}");
        assert!(cache.set(key, "svc-ünï", 200, body.as_bytes()).unwrap());
    }
    for (i, key) in keys.iter().enumerate() {
        let hit = cache
            .get(key)
            .unwrap_or_else(|| panic!("key {key:?} must round-trip"));
        assert_eq!(hit.body, format!("body-{i}").as_bytes());
    }
    assert_eq!(cache.stats().unwrap().total_entries, keys.len());
    assert_eq!(cache.get_ocr("hâsh-🌟"), None);
    cache.set_ocr("hâsh-🌟", 3, "").unwrap();
    assert_eq!(cache.get_ocr("hâsh-🌟"), Some(String::new()));
}

#[test]
fn test_cache_set_replaces_body_and_service_on_same_key() {
    let cache = HttpCache::in_memory().unwrap();
    cache.set("https://x/k", "svc-a", 200, b"one").unwrap();
    cache.set("https://x/k", "svc-b", 200, b"two").unwrap();
    let hit = cache.get("https://x/k").unwrap();
    assert_eq!(hit.service, "svc-b");
    assert_eq!(hit.body, b"two");
    assert_eq!(cache.stats().unwrap().total_entries, 1);
}

fn set_cached_at(cache: &HttpCache, key: &str, at: i64) {
    let conn = cache.conn.lock().unwrap();
    conn.execute(
        "UPDATE http_cache SET cached_at = ?1 WHERE url = ?2",
        rusqlite::params![at, key],
    )
    .unwrap();
}

#[test]
fn test_cache_ignores_clock_skew_without_expiry() {
    // Nothing consults cached_at: epoch, ancient, and far-future
    // timestamps all keep serving the entry (no TTL exists to trip).
    let cache = HttpCache::in_memory().unwrap();
    cache.set("https://x/k", "svc", 200, b"body").unwrap();
    for at in [0i64, 1, 4_102_444_800, 253_402_300_799] {
        set_cached_at(&cache, "https://x/k", at);
        assert!(
            cache.get("https://x/k").is_some(),
            "cached_at={at} must not hide the entry"
        );
    }
}

#[test]
fn test_cache_treats_negative_cached_at_as_corrupt_miss() {
    let cache = HttpCache::in_memory().unwrap();
    cache.set("https://x/k", "svc", 200, b"body").unwrap();
    set_cached_at(&cache, "https://x/k", -1);
    assert!(
        cache.get("https://x/k").is_none(),
        "a row whose timestamp cannot decode is a miss, not a panic"
    );
}

#[test]
#[ignore = "design question: entries never expire (cached_at is recorded but never consulted); should the persistent cache use a TTL, and if so which, per service? --refresh-cache is currently the only remedy."]
fn design_question_entries_expire_after_a_ttl() {
    let cache = HttpCache::in_memory().unwrap();
    cache
        .set("https://api.org/old", "crossref", 200, b"stale")
        .unwrap();
    set_cached_at(&cache, "https://api.org/old", 1);
    assert!(
        cache.get("https://api.org/old").is_none(),
        "ancient entries should expire"
    );
}

#[test]
#[ignore = "design question: HttpCache::set accepts bodies of any size, while every network caller caps at MAX_FETCH_RESPONSE_BYTES (10 MiB); should set() reject oversized bodies so a buggy caller cannot bloat the cache?"]
fn design_question_set_rejects_oversized_bodies() {
    let cache = HttpCache::in_memory().unwrap();
    let big = vec![b'x'; crate::fetcher::MAX_FETCH_RESPONSE_BYTES + 1];
    assert!(!cache.set("https://api.org/big", "svc", 200, &big).unwrap());
}

#[test]
#[ignore = "design question: set() caches exactly HTTP 200 while cached_get stores any 2xx body under status 200; should other 2xx (201/204) be cacheable successes with their real status recorded?"]
fn design_question_non_200_2xx_is_cacheable() {
    let cache = HttpCache::in_memory().unwrap();
    assert!(
        cache
            .set("https://api.org/created", "svc", 201, b"made")
            .unwrap()
    );
}

fn make_db_with_ddl(dir: &std::path::Path, name: &str, ddl: &str) -> PathBuf {
    let path = dir.join(name);
    let conn = rusqlite::Connection::open(&path).unwrap();
    conn.execute_batch(ddl).unwrap();
    drop(conn);
    path
}

const HTTP_TABLE: &str = "CREATE TABLE http_cache (url TEXT PRIMARY KEY, \
    service TEXT NOT NULL, status INTEGER NOT NULL, body BLOB NOT NULL, \
    cached_at INTEGER NOT NULL);";
const OCR_TABLE: &str = "CREATE TABLE ocr_cache (pdf_hash TEXT PRIMARY KEY, \
    page_count INTEGER NOT NULL, text TEXT NOT NULL, cached_at INTEGER NOT NULL);";

#[test]
fn test_future_schema_with_required_new_column_is_rejected_at_open() {
    // A newer dider that adds a NOT NULL column without a default would
    // otherwise leave this build with a cache whose every INSERT fails
    // silently. Opening must fail loudly instead (global fallback /
    // stats command error), and the foreign file is left alone.
    let dir = tempfile::tempdir().unwrap();
    let path = make_db_with_ddl(
        dir.path(),
        "future.db",
        &format!("{HTTP_TABLE} ALTER TABLE http_cache ADD COLUMN note TEXT NOT NULL; {OCR_TABLE}"),
    );
    let err = match HttpCache::open_at(path.clone()) {
        Ok(_) => panic!("incompatible future schema must be rejected"),
        Err(e) => e.to_string(),
    };
    assert!(err.contains("incompatible"), "got: {err}");
    assert!(path.exists());
    // Same for the OCR table.
    let path = make_db_with_ddl(
        dir.path(),
        "future-ocr.db",
        &format!("{HTTP_TABLE} {OCR_TABLE} ALTER TABLE ocr_cache ADD COLUMN engine TEXT NOT NULL;"),
    );
    assert!(HttpCache::open_at(path).is_err());
}

#[test]
fn test_future_schema_with_defaulted_or_nullable_column_still_works() {
    let dir = tempfile::tempdir().unwrap();
    for (name, extra) in [
        ("nullable.db", "note TEXT"),
        ("defaulted.db", "note TEXT NOT NULL DEFAULT ''"),
    ] {
        let path = make_db_with_ddl(
            dir.path(),
            name,
            &format!("{HTTP_TABLE} ALTER TABLE http_cache ADD COLUMN {extra}; {OCR_TABLE}"),
        );
        let cache = HttpCache::open_at(path).unwrap_or_else(|e| panic!("{name}: {e}"));
        cache.set("https://x/1", "svc", 200, b"body").unwrap();
        assert_eq!(cache.get("https://x/1").unwrap().body, b"body");
    }
}

#[test]
fn test_schema_missing_a_required_column_is_rejected_at_open() {
    let dir = tempfile::tempdir().unwrap();
    let path = make_db_with_ddl(
        dir.path(),
        "old.db",
        "CREATE TABLE http_cache (url TEXT PRIMARY KEY, service TEXT NOT NULL, \
         status INTEGER NOT NULL, body BLOB NOT NULL);",
    );
    let err = match HttpCache::open_at(path) {
        Ok(_) => panic!("a table missing cached_at must be rejected"),
        Err(e) => e.to_string(),
    };
    assert!(err.contains("missing column cached_at"), "got: {err}");
}

#[test]
fn test_garbage_cache_file_fails_open_without_being_modified() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cache.db");
    let garbage = b"this is not a sqlite database at all......";
    std::fs::write(&path, garbage).unwrap();
    assert!(HttpCache::open_at(path.clone()).is_err());
    assert_eq!(
        std::fs::read(&path).unwrap(),
        garbage,
        "a corrupt cache is reported, never deleted or rewritten"
    );
}

#[test]
fn test_truncated_cache_file_never_panics() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cache.db");
    {
        let cache = HttpCache::open_at(path.clone()).unwrap();
        cache.set("https://x/1", "svc", 200, b"body").unwrap();
    }
    let full = std::fs::read(&path).unwrap();
    assert!(full.len() > 512, "fixture database unexpectedly small");
    std::fs::write(&path, &full[..100]).unwrap();
    for suffix in ["-wal", "-shm"] {
        let sidecar = PathBuf::from(format!("{}{suffix}", path.to_string_lossy()));
        let _ = std::fs::remove_file(sidecar);
    }
    // Rejected at open, or opened but honestly a miss: either way the
    // command keeps working and nothing panics.
    if let Ok(cache) = HttpCache::open_at(path) {
        assert!(cache.get("https://x/1").is_none());
    }
}

#[test]
fn test_empty_cache_file_is_a_fresh_database() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cache.db");
    std::fs::write(&path, b"").unwrap();
    let cache = HttpCache::open_at(path).unwrap();
    cache.set("https://x/1", "svc", 200, b"body").unwrap();
    assert_eq!(cache.get("https://x/1").unwrap().body, b"body");
}

#[test]
#[cfg(unix)]
fn test_cache_path_that_is_a_directory_fails_open_untouched() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cache.db");
    std::fs::create_dir(&path).unwrap();
    let mode_before = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
    assert!(HttpCache::open_at(path.clone()).is_err());
    assert!(path.is_dir(), "the directory is left alone");
    let mode_after = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode_after, mode_before, "a directory is never chmod-ed");
}

#[test]
fn test_cache_parent_that_is_a_regular_file_fails_open() {
    let dir = tempfile::tempdir().unwrap();
    let blocker = dir.path().join("not-a-dir");
    std::fs::write(&blocker, b"x").unwrap();
    assert!(HttpCache::open_at(blocker.join("cache.db")).is_err());
}

#[test]
#[cfg(unix)]
fn test_dangling_symlink_cache_paths_fail_open_and_survive() {
    let dir = tempfile::tempdir().unwrap();
    // The database path itself is a dangling symlink.
    let link = dir.path().join("cache.db");
    std::os::unix::fs::symlink(dir.path().join("missing").join("cache.db"), &link).unwrap();
    assert!(HttpCache::open_at(link.clone()).is_err());
    assert!(
        link.symlink_metadata().is_ok(),
        "the symlink is left in place"
    );
    // A parent component is a symlink to a regular file.
    let blocker = dir.path().join("blocker");
    std::fs::write(&blocker, b"x").unwrap();
    let dirlink = dir.path().join("dirlink");
    std::os::unix::fs::symlink(&blocker, &dirlink).unwrap();
    assert!(HttpCache::open_at(dirlink.join("cache.db")).is_err());
}

#[test]
#[cfg(unix)]
fn test_readonly_existing_cache_file_is_repaired_by_open() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cache.db");
    {
        let cache = HttpCache::open_at(path.clone()).unwrap();
        cache.set("https://x/1", "svc", 200, b"body").unwrap();
    }
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o400)).unwrap();
    let cache = HttpCache::open_at(path.clone()).unwrap();
    assert_eq!(cache.get("https://x/1").unwrap().body, b"body");
    cache.set("https://x/2", "svc", 200, b"more").unwrap();
    let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600);
}

#[test]
#[cfg(unix)]
fn test_cache_in_readonly_directory_fails_open() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let sub = dir.path().join("ro");
    std::fs::create_dir(&sub).unwrap();
    std::fs::set_permissions(&sub, std::fs::Permissions::from_mode(0o500)).unwrap();
    let opened = HttpCache::open_at(sub.join("cache.db"));
    std::fs::set_permissions(&sub, std::fs::Permissions::from_mode(0o700)).unwrap();
    assert!(
        opened.is_err(),
        "an unwritable cache location must fail cleanly"
    );
}

#[test]
fn test_write_failure_after_open_is_an_error_not_a_panic() {
    // Mid-run breakage simulation (the shape a full disk or another
    // process replacing the cache file takes): after a successful open
    // a second connection drops the table. Writes must fail as errors
    // reported once, reads become honest misses, nothing panics, and
    // reopening the repaired file recovers fully.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cache.db");
    let cache = HttpCache::open_at(path.clone()).unwrap();
    cache.set("https://x/1", "svc", 200, b"first").unwrap();
    {
        let other = rusqlite::Connection::open(&path).unwrap();
        other.execute("DROP TABLE http_cache;", []).unwrap();
    }
    let second = cache.set("https://x/2", "svc", 200, b"second");
    let first = cache.get("https://x/1");
    assert!(second.is_err(), "a write to a broken cache must error");
    assert!(first.is_none(), "reads degrade to misses, never a panic");
    assert!(
        cache
            .failure_warned
            .load(std::sync::atomic::Ordering::SeqCst),
        "the failure is reported once, not swallowed silently"
    );
    // Reopening recreates the schema: the cache is optional, so the
    // command keeps working throughout.
    let repaired = HttpCache::open_at(path).unwrap();
    repaired.set("https://x/2", "svc", 200, b"second").unwrap();
    assert_eq!(repaired.get("https://x/2").unwrap().body, b"second");
}

#[test]
#[cfg(unix)]
fn test_http_cache_wal_sidecars_are_private() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cache.db");
    let cache = HttpCache::open_at(path.clone()).unwrap();
    cache
        .set("https://x/1", "svc", 200, b"private-body")
        .unwrap();
    assert!(cache.get("https://x/1").is_some());
    let mut checked = 0;
    for suffix in ["-wal", "-shm"] {
        let sidecar = PathBuf::from(format!("{}{suffix}", path.to_string_lossy()));
        if !sidecar.exists() {
            continue;
        }
        checked += 1;
        let mode = std::fs::metadata(&sidecar).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "{} must be private", sidecar.display());
    }
    assert!(checked >= 1, "a sidecar must exist while the cache is open");
}

#[test]
#[cfg(unix)]
fn test_http_cache_tightens_permissions_of_a_preexisting_file() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cache.db");
    std::fs::write(&path, b"").unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
    let _cache = HttpCache::open_at(path.clone()).unwrap();
    let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600);
}

#[test]
fn test_cache_shared_across_threads_keeps_every_entry_intact() {
    let cache = HttpCache::in_memory().unwrap();
    let mut handles = Vec::new();
    for t in 0..8 {
        let cache = cache.clone();
        handles.push(std::thread::spawn(move || {
            for i in 0..50 {
                let body = format!("thread-{t}-body-{i}");
                cache
                    .set(
                        &format!("https://x/thread-{t}/{i}"),
                        "svc",
                        200,
                        body.as_bytes(),
                    )
                    .unwrap();
            }
            cache
                .set(
                    "https://x/shared",
                    "svc",
                    200,
                    format!("shared-{t}").as_bytes(),
                )
                .unwrap();
        }));
    }
    for handle in handles {
        handle.join().unwrap();
    }
    for t in 0..8 {
        for i in 0..50 {
            let hit = cache.get(&format!("https://x/thread-{t}/{i}")).unwrap();
            assert_eq!(hit.body, format!("thread-{t}-body-{i}").as_bytes());
        }
    }
    let winner = String::from_utf8(cache.get("https://x/shared").unwrap().body).unwrap();
    assert!(
        (0..8).any(|t| winner == format!("shared-{t}")),
        "the shared key holds one complete writer's body, got {winner:?}"
    );
}

#[test]
fn test_two_connections_on_one_file_interleave_writes() {
    // The multi-process shape: separate connections, WAL, busy timeout.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cache.db");
    let a = HttpCache::open_at(path.clone()).unwrap();
    let b = HttpCache::open_at(path.clone()).unwrap();
    for i in 0..25 {
        a.set("https://x/k", "svc", 200, format!("A-{i}").as_bytes())
            .unwrap();
        b.set("https://x/k", "svc", 200, format!("B-{i}").as_bytes())
            .unwrap();
    }
    let winner = String::from_utf8(a.get("https://x/k").unwrap().body).unwrap();
    assert!(
        winner == "A-24" || winner == "B-24",
        "the last writer wins wholesale, got {winner:?}"
    );
    b.set("https://x/from-b", "svc", 200, b"b").unwrap();
    assert_eq!(a.get("https://x/from-b").unwrap().body, b"b");
}

#[test]
fn test_concurrent_first_open_of_one_file() {
    // Four threads race to create and initialize the same fresh cache.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sub").join("cache.db");
    let mut handles = Vec::new();
    for t in 0..4 {
        let p = path.clone();
        handles.push(std::thread::spawn(move || {
            let cache = HttpCache::open_at(p).unwrap();
            cache
                .set(&format!("https://x/{t}"), "svc", 200, b"v")
                .unwrap();
        }));
    }
    for handle in handles {
        handle.join().unwrap();
    }
    let reopened = HttpCache::open_at(path).unwrap();
    assert_eq!(reopened.stats().unwrap().total_entries, 4);
}

#[test]
fn test_cache_round_trips_a_large_body() {
    let cache = HttpCache::in_memory().unwrap();
    let big: Vec<u8> = (0..8 * 1024 * 1024).map(|i| (i % 251) as u8).collect();
    cache.set("https://x/big", "svc", 200, &big).unwrap();
    assert_eq!(cache.get("https://x/big").unwrap().body, big);
}

#[test]
fn test_cache_many_entries_round_trip_and_clear() {
    // Volume sanity: lookups stay correct (and roughly linear) at a few
    // thousand entries, and clear accounts for all of them.
    let cache = HttpCache::in_memory().unwrap();
    let n = 2000usize;
    for i in 0..n {
        let service = if i % 2 == 0 { "even" } else { "odd" };
        cache
            .set(
                &format!("https://x/{i}"),
                service,
                200,
                format!("b{i}").as_bytes(),
            )
            .unwrap();
    }
    assert_eq!(cache.stats().unwrap().total_entries, n);
    let mut checked = 0;
    for i in (0..n).step_by(199) {
        assert_eq!(
            cache.get(&format!("https://x/{i}")).unwrap().body,
            format!("b{i}").as_bytes()
        );
        checked += 1;
    }
    assert!(checked > 5);
    assert_eq!(cache.clear().unwrap(), n);
    assert_eq!(cache.stats().unwrap().total_entries, 0);
    assert!(cache.get("https://x/0").is_none());
}

#[test]
fn test_resolve_cache_path_tilde_alone_relative_and_memory_literal() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    {
        let _env = crate::config::TestEnvGuard::set("DIDER_CACHE_PATH", "~");
        assert_eq!(resolve_cache_path(), dirs::home_dir().unwrap());
    }
    {
        let _env = crate::config::TestEnvGuard::set("DIDER_CACHE_PATH", "relative/cache.db");
        assert_eq!(
            resolve_cache_path(),
            PathBuf::from("relative/cache.db"),
            "a relative override stays relative to the working directory"
        );
    }
    {
        let _env = crate::config::TestEnvGuard::set("DIDER_CACHE_PATH", ":memory:");
        assert_eq!(
            resolve_cache_path(),
            PathBuf::from(":memory:"),
            "the literal memory sentinel is honored verbatim"
        );
    }
}

#[test]
#[cfg(unix)]
fn test_resolve_cache_path_ignores_non_utf8_env_value() {
    use std::os::unix::ffi::OsStringExt;
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let bad = std::ffi::OsString::from_vec(vec![0xff, 0xfe]);
    // SAFETY: TEST_ENV_MUTEX is held, so no other test mutates or reads
    // this variable concurrently (the TestEnvGuard pattern).
    unsafe { std::env::set_var("DIDER_CACHE_PATH", &bad) };
    let resolved = resolve_cache_path();
    // SAFETY: same as above.
    unsafe { std::env::remove_var("DIDER_CACHE_PATH") };
    assert_eq!(
        resolved,
        PathBuf::from(":memory:"),
        "a non-UTF-8 value is treated as unset, never a panic"
    );
}
