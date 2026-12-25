use super::*;
use rusqlite::Connection;
use std::fmt::Write as _;
use std::fs;
use std::path::Path;

#[test]
fn test_xml_entity_references_survive_stream_ingestion() {
    // `query_local_dblp` returns nothing while nocfg is active.
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let xml = r#"<dblp><article key="test/entities">
<author>Ren&eacute; M&#252;ller</author>
<title>Graphs &amp; Algorithms &lt; Trees</title>
<year>2024</year></article></dblp>"#;
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("entities.db");
    let mut connection = open_or_create_db(&path).unwrap();
    assert_eq!(
        index_xml_stream(std::io::Cursor::new(xml), &mut connection).unwrap(),
        1
    );
    let candidates = query_local_dblp(&path, "Graphs Algorithms Trees", None, 5).unwrap();
    assert_eq!(candidates.len(), 1);
    assert_eq!(candidates[0].authors, vec!["René Müller"]);
    assert_eq!(
        candidates[0].title.as_deref(),
        Some("Graphs & Algorithms < Trees")
    );
}
use crate::models::BibEntry;
use flate2::Compression;
use flate2::write::GzEncoder;
use std::io::Write;

#[test]
fn test_decode_xml_entities() {
    assert_eq!(decode_xml_entities("Kn&uuml;th"), "Knüth");
    assert_eq!(decode_xml_entities("G&ouml;del"), "Gödel");
    assert_eq!(decode_xml_entities("Poincar&eacute;"), "Poincaré");
    assert_eq!(decode_xml_entities("Fast &amp; Furious"), "Fast & Furious");
    assert_eq!(decode_xml_entities("&#65;&#66;&#67;"), "ABC");
    assert_eq!(decode_xml_entities("&#x41;&#x42;&#x43;"), "ABC");
    assert_eq!(decode_xml_entities("No entities here"), "No entities here");
}

#[test]
fn test_open_or_create_db_schema() {
    let temp_dir = tempfile::tempdir().unwrap();
    let db_path = temp_dir.path().join("dblp.db");
    let conn = open_or_create_db(&db_path).unwrap();

    let mut stmt = conn
        .prepare("SELECT name FROM sqlite_master WHERE type='table' ORDER BY name;")
        .unwrap();
    let tables: Vec<String> = stmt
        .query_map([], |row| row.get(0))
        .unwrap()
        .map(|r| r.unwrap())
        .collect();
    assert!(tables.contains(&"dblp_entries".to_string()));
    assert!(tables.contains(&"dblp_fts".to_string()));

    // Verify idempotency
    assert!(open_or_create_db(&db_path).is_ok());
}

#[test]
fn test_xml_snippet_ingestion_and_fts_search() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let xml_data = r#"<dblp>
<article key="journals/cacm/Knuth74">
<author>Donald E. Knuth</author>
<title>Structured Programming with <i>go to</i> Statements.</title>
<pages>261-301</pages>
<year>1974</year>
<volume>17</volume>
<journal>Commun. ACM</journal>
<ee>https://doi.org/10.1145/375608.375620</ee>
<url>db/journals/cacm/cacm17.html#Knuth74</url>
</article>
<inproceedings key="conf/stoc/HopcroftK71">
<author>John E. Hopcroft</author>
<author>Richard M. Karp</author>
<title>An <i>n</i><sup>5/2</sup> Algorithm for Maximum Matchings in Bipartite Graphs.</title>
<booktitle>STOC</booktitle>
<year>1971</year>
<pages>122-125</pages>
<ee>https://doi.org/10.1145/800157.805047</ee>
</inproceedings>
</dblp>"#;

    let temp_dir = tempfile::tempdir().unwrap();
    let db_path = temp_dir.path().join("test_dblp.db");
    let mut conn = open_or_create_db(&db_path).unwrap();

    let count = index_xml_stream(std::io::Cursor::new(xml_data), &mut conn).unwrap();
    assert_eq!(count, 2);

    let cands = query_local_dblp(&db_path, "Structured Programming", Some("Knuth"), 5).unwrap();
    assert_eq!(cands.len(), 1);
    let c = &cands[0];
    assert_eq!(
        c.title.as_deref(),
        Some("Structured Programming with go to Statements")
    );
    assert_eq!(c.authors, vec!["Donald E. Knuth".to_string()]);
    assert_eq!(c.year.as_deref(), Some("1974"));
    assert_eq!(c.journal.as_deref(), Some("Commun. ACM"));
    assert_eq!(c.doi.as_deref(), Some("10.1145/375608.375620"));

    let cands2 = query_local_dblp(&db_path, "Maximum Matchings Bipartite Graphs", None, 5).unwrap();
    assert_eq!(cands2.len(), 1);
    assert_eq!(cands2[0].booktitle.as_deref(), Some("STOC"));
    assert_eq!(cands2[0].authors.len(), 2);
}

#[test]
fn test_index_from_gzipped_file() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let xml_data = r#"<dblp>
<article key="journals/nature/AlphaFold20">
<author>John Jumper</author>
<author>Demis Hassabis</author>
<title>Highly accurate protein structure prediction with AlphaFold.</title>
<year>2021</year>
<journal>Nature</journal>
<doi>10.1038/s41586-021-03819-2</doi>
</article>
</dblp>"#;

    let temp_dir = tempfile::tempdir().unwrap();
    let gz_path = temp_dir.path().join("dblp_sample.xml.gz");
    let db_path = temp_dir.path().join("sample.db");

    let file = fs::File::create(&gz_path).unwrap();
    let mut encoder = GzEncoder::new(file, Compression::default());
    encoder.write_all(xml_data.as_bytes()).unwrap();
    encoder.finish().unwrap();

    let count = index_from_file(&gz_path, &db_path).unwrap();
    assert_eq!(count, 1);

    let cands =
        query_local_dblp(&db_path, "AlphaFold protein structure", Some("Jumper"), 5).unwrap();
    assert_eq!(cands.len(), 1);
    assert_eq!(cands[0].doi.as_deref(), Some("10.1038/s41586-021-03819-2"));
}

#[test]
fn test_dblp_status_and_remove() {
    let temp_dir = tempfile::tempdir().unwrap();
    let db_path = temp_dir.path().join("status_test.db");

    let status_before = dblp_status_at(&db_path).unwrap();
    assert!(!status_before.exists);
    assert_eq!(status_before.record_count, 0);

    let mut conn = open_or_create_db(&db_path).unwrap();
    let row = DblpRow {
        key: "test/1".to_string(),
        title: "Test Title".to_string(),
        authors: "Alice".to_string(),
        year: "2024".to_string(),
        venue: "TestConf".to_string(),
        entry_type: "inproceedings".to_string(),
        doi: String::new(),
        url: String::new(),
        publisher: String::new(),
        isbn: String::new(),
    };
    commit_batch(&mut conn, &[row]).unwrap();

    let status_after = dblp_status_at(&db_path).unwrap();
    assert!(status_after.exists);
    assert_eq!(status_after.record_count, 1);
    assert!(status_after.file_size_bytes > 0);

    dblp_remove_at(&db_path).unwrap();
    assert!(!db_path.exists());
}

#[tokio::test]
async fn test_dblp_resolver_offline_fallback() {
    let temp_dir = tempfile::tempdir().unwrap();
    let db_path = temp_dir.path().join("offline.db");
    let mut conn = open_or_create_db(&db_path).unwrap();

    let row = DblpRow {
        key: "journals/corr/abs-1706-03762".to_string(),
        title: "Attention Is All You Need".to_string(),
        authors: "Ashish Vaswani and Noam Shazeer".to_string(),
        year: "2017".to_string(),
        venue: "CoRR".to_string(),
        entry_type: "article".to_string(),
        doi: "10.48550/arXiv.1706.03762".to_string(),
        url: "https://dblp.org/rec/journals/corr/abs-1706-03762".to_string(),
        publisher: String::new(),
        isbn: String::new(),
    };
    commit_batch(&mut conn, &[row]).unwrap();

    let _lock = crate::config::TEST_ENV_MUTEX.lock().await;
    let env = crate::config::TestEnvGuard::set("DIDER_DBLP_DB", &db_path);

    let mut entry = BibEntry::new("vaswani2017", "article");
    entry
        .fields
        .insert("title".to_string(), "Attention is all you need".to_string());
    entry
        .fields
        .insert("author".to_string(), "Vaswani".to_string());

    let client = reqwest::Client::new();
    let cands = crate::resolvers::DblpResolver::resolve(&client, &entry).await;
    assert_eq!(cands.len(), 1);
    assert_eq!(cands[0].title.as_deref(), Some("Attention Is All You Need"));
    assert_eq!(cands[0].source, "dblp");

    // Remove DB and verify fallback behavior when local DB absent
    drop(env);
    let _env =
        crate::config::TestEnvGuard::set("DIDER_DBLP_DB", temp_dir.path().join("nonexistent.db"));
    assert!(!dblp_db_path().exists());
}

#[tokio::test]
async fn test_nocfg_disables_local_dblp_queries_and_status() {
    let temp_dir = tempfile::tempdir().unwrap();
    let db_path = temp_dir.path().join("nocfg.db");
    let mut conn = open_or_create_db(&db_path).unwrap();

    let row = DblpRow {
        key: "journals/corr/abs-1706-03762".to_string(),
        title: "Attention Is All You Need".to_string(),
        authors: "Ashish Vaswani and Noam Shazeer".to_string(),
        year: "2017".to_string(),
        venue: "CoRR".to_string(),
        entry_type: "article".to_string(),
        doi: "10.48550/arXiv.1706.03762".to_string(),
        url: "https://dblp.org/rec/journals/corr/abs-1706-03762".to_string(),
        publisher: String::new(),
        isbn: String::new(),
    };
    commit_batch(&mut conn, &[row]).unwrap();

    let _lock = crate::config::TEST_ENV_MUTEX.lock().await;
    let _env = crate::config::TestEnvGuard::set("DIDER_DBLP_DB", &db_path);
    let _nocfg = crate::config::TestNocfgGuard::set(true);

    let local_hits =
        query_local_dblp(&db_path, "Attention Is All You Need", Some("Vaswani"), 10).unwrap();
    assert!(local_hits.is_empty());
    assert!(!dblp_status().unwrap().exists);

    let mut entry = BibEntry::new("vaswani2017", "article");
    entry
        .fields
        .insert("title".to_string(), "Attention is all you need".to_string());
    entry
        .fields
        .insert("author".to_string(), "Vaswani".to_string());
    assert!(
        crate::resolvers::DblpResolver::resolve_local(&entry, "Attention is all you need")
            .await
            .is_empty()
    );
}

#[test]
fn test_dblp_db_path_env_trim_tilde_spaces_and_empty() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    {
        let _env = crate::config::TestEnvGuard::set("DIDER_DBLP_DB", "  /tmp/my dblp ünï.db  ");
        assert_eq!(
            dblp_db_path(),
            std::path::PathBuf::from("/tmp/my dblp ünï.db")
        );
    }
    {
        let _env = crate::config::TestEnvGuard::set("DIDER_DBLP_DB", "~/papers/dblp.db");
        assert_eq!(
            dblp_db_path(),
            dirs::home_dir().unwrap().join("papers/dblp.db")
        );
    }
    // Empty/whitespace-only means unset (the default data-dir location,
    // certainly never a path made of spaces).
    for value in ["", "   "] {
        let _env = crate::config::TestEnvGuard::set("DIDER_DBLP_DB", value);
        let resolved = dblp_db_path();
        assert!(!resolved.as_os_str().is_empty(), "{value:?}");
        assert_eq!(resolved.file_name().unwrap(), "dblp.db", "{value:?}");
        assert_ne!(resolved, std::path::PathBuf::from(value));
    }
}

#[tokio::test]
async fn test_nocfg_dblp_remove_and_install_refused_file_preserved() {
    let temp_dir = tempfile::tempdir().unwrap();
    let db_path = temp_dir.path().join("keep.db");
    let _conn = open_or_create_db(&db_path).unwrap();

    let _lock = crate::config::TEST_ENV_MUTEX.lock().await;
    let _env = crate::config::TestEnvGuard::set("DIDER_DBLP_DB", &db_path);
    let _nocfg = crate::config::TestNocfgGuard::set(true);

    let err = crate::dblp_local::handle_cli_action(crate::commands::config::DblpAction::Remove)
        .await
        .unwrap_err()
        .to_string();
    assert!(err.contains("--nocfg"), "{err}");
    assert!(
        db_path.exists(),
        "nocfg remove must not delete the database"
    );

    // Install refuses before any network access is attempted.
    let err = crate::dblp_local::handle_cli_action(crate::commands::config::DblpAction::Install {
        dump: None,
    })
    .await
    .unwrap_err()
    .to_string();
    assert!(err.contains("--nocfg"), "{err}");
    assert!(db_path.exists());
}

#[tokio::test]
async fn test_download_dblp_dump_atomic_success() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let temp_dir = tempfile::tempdir().unwrap();
    let dest = temp_dir.path().join("dblp.xml.gz");

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    tokio::spawn(async move {
        if let Ok((mut socket, _)) = listener.accept().await {
            let mut buf = [0u8; 1024];
            let _ = socket.read(&mut buf).await;
            let body = b"fake-dblp-gzip-content";
            let resp = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", body.len());
            let _ = socket.write_all(resp.as_bytes()).await;
            let _ = socket.write_all(body).await;
        }
    });

    let url = format!("http://{addr}/dblp.xml.gz");
    let res = download_dblp_dump(&url, &dest).await;
    assert!(res.is_ok());
    assert!(dest.exists());
    let contents = std::fs::read(&dest).unwrap();
    assert_eq!(contents, b"fake-dblp-gzip-content");
}

#[tokio::test]
async fn test_download_dblp_dump_atomic_failure_cleanup() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let temp_dir = tempfile::tempdir().unwrap();
    let dest = temp_dir.path().join("dblp.xml.gz");

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    tokio::spawn(async move {
        if let Ok((mut socket, _)) = listener.accept().await {
            let mut buf = [0u8; 1024];
            let _ = socket.read(&mut buf).await;
            // Send headers promising 1000 bytes, but send only 10 bytes then close connection abruptly
            let resp = "HTTP/1.1 200 OK\r\nContent-Length: 1000\r\n\r\n0123456789";
            let _ = socket.write_all(resp.as_bytes()).await;
            // Close socket abruptly
            drop(socket);
        }
    });

    let url = format!("http://{addr}/dblp.xml.gz");
    let res = download_dblp_dump(&url, &dest).await;
    assert!(res.is_err());
    // Invariant: destination file must NOT exist if download failed/aborted
    assert!(!dest.exists());
}

#[test]
fn test_query_local_dblp_cached_connection() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let xml_data = r#"<dblp>
<article key="journals/cacm/Knuth74">
<author>Donald E. Knuth</author>
<title>Structured Programming with go to Statements.</title>
<year>1974</year>
<journal>Commun. ACM</journal>
<doi>10.1145/375608.375620</doi>
</article>
</dblp>"#;

    let temp_dir = tempfile::tempdir().unwrap();
    let db_path = temp_dir.path().join("cache_test.db");
    let mut conn = open_or_create_db(&db_path).unwrap();
    index_xml_stream(std::io::Cursor::new(xml_data), &mut conn).unwrap();

    // First query: opens and caches the connection
    let cands1 = query_local_dblp(&db_path, "Structured Programming", Some("Knuth"), 5).unwrap();
    assert_eq!(cands1.len(), 1);
    assert_eq!(
        cands1[0].title.as_deref(),
        Some("Structured Programming with go to Statements")
    );

    // Second query: reuses the cached connection
    let cands2 = query_local_dblp(&db_path, "Structured Programming", Some("Knuth"), 5).unwrap();
    assert_eq!(cands2.len(), 1);
    assert_eq!(cands1[0].doi, cands2[0].doi);

    // Non-existent path returns empty vec without error
    let fake_path = temp_dir.path().join("nonexistent.db");
    let cands_fake = query_local_dblp(&fake_path, "Structured Programming", None, 5).unwrap();
    assert!(cands_fake.is_empty());

    // Removal invalidates cache and deletes file cleanly
    dblp_remove_at(&db_path).unwrap();
    assert!(!db_path.exists());
}

fn write_gz(path: &Path, xml: &str) {
    let file = fs::File::create(path).unwrap();
    let mut encoder = GzEncoder::new(file, Compression::default());
    encoder.write_all(xml.as_bytes()).unwrap();
    encoder.finish().unwrap();
}

const ONE_RECORD: &str = r#"<dblp><article key="journals/x/T81">
<author>&Eacute;va Tardos</author><title>Matroid Intersection.</title>
<year>1981</year><journal>X</journal></article></dblp>"#;

fn fts_rows(db: &Path) -> i64 {
    let conn = Connection::open(db).unwrap();
    conn.query_row("SELECT COUNT(*) FROM dblp_fts;", [], |r| r.get(0))
        .unwrap()
}

fn dir_names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// Regression: dblp.dtd declares the whole ISO 8859-1 entity set, but only
/// a few lowercase names were decoded (`&Eacute;va` stayed literal).
#[test]
fn test_decode_xml_entities_covers_dblp_dtd_latin1_set() {
    assert_eq!(decode_xml_entities("&Eacute;va Tardos"), "Éva Tardos");
    assert_eq!(decode_xml_entities("Bj&oslash;rner &AElig;"), "Bjørner Æ");
    assert_eq!(decode_xml_entities("&THORN;&eth;&yuml;"), "Þðÿ");
    assert_eq!(decode_xml_entities("&nbsp;&times;"), "\u{a0}×");
    assert_eq!(decode_xml_entities("&apos;&quot;"), "'\"");
    assert_eq!(decode_xml_entities("&unknown; x"), "&unknown; x");
}

/// Regression: reinstalling indexed into the live database, appending a
/// second FTS row per record (duplicate candidates on every query).
#[test]
fn test_reinstall_replaces_database_without_duplicate_fts_rows() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let temp_dir = tempfile::tempdir().unwrap();
    let dump = temp_dir.path().join("dump.xml.gz");
    let db = temp_dir.path().join("dblp.db");
    write_gz(&dump, ONE_RECORD);

    assert_eq!(index_from_file(&dump, &db).unwrap(), 1);
    assert_eq!(index_from_file(&dump, &db).unwrap(), 1);
    assert_eq!(fts_rows(&db), 1);
    let cands = query_local_dblp(&db, "Matroid Intersection", None, 5).unwrap();
    assert_eq!(cands.len(), 1);
    assert_eq!(cands[0].authors, vec!["Éva Tardos"]);
    assert_eq!(dir_names(temp_dir.path()), vec!["dblp.db", "dump.xml.gz"]);
}

/// Regression: a corrupt dump left a partially indexed database in place.
#[test]
fn test_truncated_dump_fails_and_keeps_existing_database() {
    let temp_dir = tempfile::tempdir().unwrap();
    let good = temp_dir.path().join("good.xml.gz");
    let bad = temp_dir.path().join("bad.xml.gz");
    let db = temp_dir.path().join("dblp.db");
    write_gz(&good, ONE_RECORD);
    assert_eq!(index_from_file(&good, &db).unwrap(), 1);
    let before = fs::read(&db).unwrap();

    let mut long = String::from("<dblp>");
    for i in 0..2000 {
        let _ = write!(
            long,
            "<article key=\"k/{i}\"><title>Title {i}</title><year>2000</year></article>"
        );
    }
    long.push_str("</dblp>");
    write_gz(&bad, &long);
    let bytes = fs::read(&bad).unwrap();
    fs::write(&bad, &bytes[..bytes.len() / 2]).unwrap();

    assert!(index_from_file(&bad, &db).is_err());
    assert_eq!(fs::read(&db).unwrap(), before);
    assert_eq!(
        dir_names(temp_dir.path()),
        vec!["bad.xml.gz", "dblp.db", "good.xml.gz"]
    );
}

#[test]
fn test_dump_without_records_is_rejected() {
    let temp_dir = tempfile::tempdir().unwrap();
    let dump = temp_dir.path().join("empty.xml");
    let db = temp_dir.path().join("dblp.db");
    fs::write(&dump, "<html><body>Service unavailable</body></html>").unwrap();
    assert!(index_from_file(&dump, &db).is_err());
    assert!(!db.exists());
}

/// Regression: `remove` deleted whatever DIDER_DBLP_DB named.
#[test]
fn test_dblp_remove_refuses_foreign_files() {
    let temp_dir = tempfile::tempdir().unwrap();
    let bib = temp_dir.path().join("main.bib");
    fs::write(&bib, "@misc{a, title={A}}\n").unwrap();
    assert!(dblp_remove_at(&bib).is_err());
    assert!(bib.exists());

    let other_db = temp_dir.path().join("other.db");
    Connection::open(&other_db)
        .unwrap()
        .execute_batch("CREATE TABLE notes (x TEXT);")
        .unwrap();
    assert!(dblp_remove_at(&other_db).is_err());
    assert!(other_db.exists());
    assert!(dblp_status_at(&other_db).is_err());

    assert!(dblp_remove_at(temp_dir.path()).is_err());
}

/// Regression: sidecars were derived with `with_extension("db-wal")`, so a
/// database not named `*.db` kept its journal and `x` removed `x.db-wal`.
#[test]
fn test_dblp_remove_deletes_own_sidecars_only() {
    let temp_dir = tempfile::tempdir().unwrap();
    let db = temp_dir.path().join("dblp.sqlite");
    open_or_create_db(&db).unwrap();
    fs::write(temp_dir.path().join("dblp.sqlite-journal"), "").unwrap();
    fs::write(temp_dir.path().join("dblp.db-wal"), "bystander").unwrap();

    assert!(dblp_remove_at(&db).unwrap());
    assert_eq!(dir_names(temp_dir.path()), vec!["dblp.db-wal"]);
    assert!(!dblp_remove_at(&db).unwrap(), "second remove is a no-op");
}

/// Regression: install saved the download as `dblp.xml.gz` beside the
/// database (overwriting and then deleting any file of that name).
#[tokio::test]
async fn test_download_and_index_leaves_no_dump_behind() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let temp_dir = tempfile::tempdir().unwrap();
    let users_dump = temp_dir.path().join("dblp.xml.gz");
    fs::write(&users_dump, b"user's own file").unwrap();
    let gz_path = temp_dir.path().join("served.gz");
    write_gz(&gz_path, ONE_RECORD);
    let body = fs::read(&gz_path).unwrap();
    fs::remove_file(&gz_path).unwrap();

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        if let Ok((mut socket, _)) = listener.accept().await {
            let mut buf = [0u8; 1024];
            let _ = socket.read(&mut buf).await;
            let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", body.len());
            let _ = socket.write_all(head.as_bytes()).await;
            let _ = socket.write_all(&body).await;
        }
    });

    let db = temp_dir.path().join("dblp.db");
    let url = format!("http://{addr}/dblp.xml.gz");
    assert_eq!(download_and_index(&url, &db).await.unwrap(), 1);
    assert_eq!(fs::read(&users_dump).unwrap(), b"user's own file");
    assert_eq!(dir_names(temp_dir.path()), vec!["dblp.db", "dblp.xml.gz"]);
}

/// Serves `routes` (path -> body) on a local port, answering 404 otherwise.
async fn serve_routes(routes: Vec<(&'static str, Vec<u8>)>) -> std::net::SocketAddr {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let mut buf = [0u8; 2048];
            let n = socket.read(&mut buf).await.unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]).to_string();
            let path = req.split_whitespace().nth(1).unwrap_or("").to_string();
            let body = routes
                .iter()
                .find(|(p, _)| *p == path)
                .map(|(_, b)| b.clone());
            let (status, body) = match body {
                Some(b) => ("200 OK", b),
                None => ("404 Not Found", Vec::new()),
            };
            let head = format!(
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = socket.write_all(head.as_bytes()).await;
            let _ = socket.write_all(&body).await;
        }
    });
    addr
}

fn served_gz(dir: &Path) -> Vec<u8> {
    let gz_path = dir.join("served.gz");
    write_gz(&gz_path, ONE_RECORD);
    let body = fs::read(&gz_path).unwrap();
    fs::remove_file(&gz_path).unwrap();
    body
}

#[tokio::test]
async fn test_download_and_index_verifies_published_md5() {
    let temp_dir = tempfile::tempdir().unwrap();
    let body = served_gz(temp_dir.path());
    let mut h = crate::resolvers::md5::Md5::new();
    h.update(&body);
    let good = format!("{}  dblp.xml.gz\n", h.finalize_hex()).into_bytes();
    let addr = serve_routes(vec![("/dblp.xml.gz", body), ("/dblp.xml.gz.md5", good)]).await;

    let db = temp_dir.path().join("dblp.db");
    let url = format!("http://{addr}/dblp.xml.gz");
    assert_eq!(download_and_index(&url, &db).await.unwrap(), 1);
}

#[tokio::test]
async fn test_download_and_index_rejects_md5_mismatch_and_keeps_database() {
    let temp_dir = tempfile::tempdir().unwrap();
    let body = served_gz(temp_dir.path());
    let bad = b"0123456789abcdef0123456789abcdef  dblp.xml.gz\n".to_vec();
    let addr = serve_routes(vec![("/dblp.xml.gz", body), ("/dblp.xml.gz.md5", bad)]).await;

    let db = temp_dir.path().join("dblp.db");
    fs::write(&db, b"existing database bytes").unwrap();
    let url = format!("http://{addr}/dblp.xml.gz");
    let err = download_and_index(&url, &db).await.unwrap_err().to_string();
    assert!(err.contains("checksum mismatch"), "{err}");
    assert_eq!(fs::read(&db).unwrap(), b"existing database bytes");
    assert_eq!(
        dir_names(temp_dir.path()),
        vec!["dblp.db"],
        "no dump left behind"
    );
}

#[test]
fn test_xml_repeated_ee_isbn_url_publisher_do_not_concatenate() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let xml = r#"<dblp>
<article key="journals/cj/Knuth84">
<author>Donald E. Knuth</author>
<title>Literate Programming.</title>
<journal>Comput. J.</journal>
<year>1984</year>
<ee>https://doi.org/10.1093/comjnl/27.2.97</ee>
<ee>https://www.wikidata.org/entity/Q56050793</ee>
<isbn>978-0-201-89683-1</isbn>
<isbn>978-0-201-89684-8</isbn>
<publisher>Oxford University Press</publisher>
<publisher>Second Publisher</publisher>
<url>db/journals/cj/cj27.html#Knuth84</url>
<url>db/journals/cj/other.html</url>
</article>
<article key="journals/cj/Reversed85">
<author>Alice Example</author>
<title>Wikidata First Entry.</title>
<journal>Comput. J.</journal>
<year>1985</year>
<ee>https://www.wikidata.org/entity/Q12345</ee>
<ee>https://doi.org/10.1000/wikidata-first</ee>
</article>
</dblp>"#;

    let temp_dir = tempfile::tempdir().unwrap();
    let db_path = temp_dir.path().join("multi.db");
    let mut conn = open_or_create_db(&db_path).unwrap();
    assert_eq!(
        index_xml_stream(std::io::Cursor::new(xml), &mut conn).unwrap(),
        2
    );

    let knuth = query_local_dblp(&db_path, "Literate Programming", Some("Knuth"), 5).unwrap();
    assert_eq!(knuth.len(), 1);
    assert_eq!(knuth[0].doi.as_deref(), Some("10.1093/comjnl/27.2.97"));
    assert_eq!(
        knuth[0].url.as_deref(),
        Some("https://dblp.org/db/journals/cj/cj27.html#Knuth84")
    );
    assert_eq!(knuth[0].isbn.as_deref(), Some("978-0-201-89683-1"));
    assert_eq!(
        knuth[0].publisher.as_deref(),
        Some("Oxford University Press")
    );

    let rev = query_local_dblp(&db_path, "Wikidata First Entry", None, 5).unwrap();
    assert_eq!(rev.len(), 1);
    assert_eq!(rev[0].doi.as_deref(), Some("10.1000/wikidata-first"));
    assert_eq!(
        rev[0].url.as_deref(),
        Some("https://www.wikidata.org/entity/Q12345")
    );
}

#[test]
fn test_query_sanitizes_prepoisoned_doi_and_url_preserving_wayback() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let temp_dir = tempfile::tempdir().unwrap();
    let db_path = temp_dir.path().join("poisoned.db");
    let conn = open_or_create_db(&db_path).unwrap();
    conn.execute(
        "INSERT INTO dblp_entries (key, title, authors, year, venue, entry_type, doi, url, publisher, isbn)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, '', '')",
        rusqlite::params![
            "journals/cj/Knuth84",
            "Literate Programming",
            "Donald E. Knuth",
            "1984",
            "Comput. J.",
            "article",
            "10.1093/comjnl/27.2.97https://www.wikidata.org/entity/Q56050793",
            "https://doi.org/10.1093/comjnl/27.2.97https://www.wikidata.org/entity/Q56050793"
        ],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO dblp_fts (key, title, authors) VALUES (?1, ?2, ?3)",
        rusqlite::params![
            "journals/cj/Knuth84",
            "Literate Programming",
            "Donald E. Knuth"
        ],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO dblp_entries (key, title, authors, year, venue, entry_type, doi, url, publisher, isbn)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, '', ?7, '', '')",
        rusqlite::params![
            "misc/wayback/2020",
            "Archived Preprint Paper",
            "Bob Archive",
            "2020",
            "Archive",
            "article",
            "https://web.archive.org/web/2020/https://example.org/p"
        ],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO dblp_fts (key, title, authors) VALUES (?1, ?2, ?3)",
        rusqlite::params![
            "misc/wayback/2020",
            "Archived Preprint Paper",
            "Bob Archive"
        ],
    )
    .unwrap();
    drop(conn);

    let knuth = query_local_dblp(&db_path, "Literate Programming", Some("Knuth"), 5).unwrap();
    assert_eq!(knuth.len(), 1);
    assert_eq!(knuth[0].doi.as_deref(), Some("10.1093/comjnl/27.2.97"));
    assert_eq!(
        knuth[0].url.as_deref(),
        Some("https://doi.org/10.1093/comjnl/27.2.97")
    );

    let wb = query_local_dblp(&db_path, "Archived Preprint Paper", None, 5).unwrap();
    assert_eq!(wb.len(), 1);
    assert_eq!(
        wb[0].url.as_deref(),
        Some("https://web.archive.org/web/2020/https://example.org/p")
    );
}
