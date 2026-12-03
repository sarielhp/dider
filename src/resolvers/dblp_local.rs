use crate::resolvers::Candidate;
use anyhow::Context;
use colored::*;
use quick_xml::events::Event;
use quick_xml::reader::Reader;
use rusqlite::{Connection, OpenFlags, params};
use std::collections::HashMap;
use std::fs;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use std::time::SystemTime;

static DBLP_CONN_CACHE: LazyLock<Mutex<HashMap<PathBuf, Connection>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DblpStatus {
    pub exists: bool,
    pub path: PathBuf,
    pub record_count: usize,
    pub file_size_bytes: u64,
    pub last_modified: Option<SystemTime>,
}

#[derive(Debug, Default)]
struct DblpRawEntry {
    key: String,
    entry_type: String,
    title: String,
    authors: Vec<String>,
    year: Option<String>,
    journal: Option<String>,
    booktitle: Option<String>,
    venue: Option<String>,
    publisher: Option<String>,
    isbn: Option<String>,
    doi: Option<String>,
    ee: Option<String>,
    url: Option<String>,
}

struct DblpRow {
    key: String,
    title: String,
    authors: String,
    year: String,
    venue: String,
    entry_type: String,
    doi: String,
    url: String,
    publisher: String,
    isbn: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FieldKind {
    Author,
    Title,
    Year,
    Journal,
    Booktitle,
    Venue,
    Publisher,
    Isbn,
    Doi,
    Ee,
    Url,
}

pub fn dblp_db_path() -> PathBuf {
    if let Ok(env_path) = std::env::var("DIDER_DBLP_DB") {
        let p = PathBuf::from(env_path);
        if !p.as_os_str().is_empty() {
            return p;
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

fn commit_batch(conn: &mut Connection, batch: &[DblpRow]) -> anyhow::Result<()> {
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

fn is_entry_tag(name: &[u8]) -> bool {
    matches!(
        name,
        b"article"
            | b"inproceedings"
            | b"proceedings"
            | b"book"
            | b"incollection"
            | b"phdthesis"
            | b"mastersthesis"
            | b"data"
            | b"www"
    )
}

fn match_field_kind(name: &[u8]) -> Option<FieldKind> {
    match name {
        b"author" => Some(FieldKind::Author),
        b"title" => Some(FieldKind::Title),
        b"year" => Some(FieldKind::Year),
        b"journal" => Some(FieldKind::Journal),
        b"booktitle" => Some(FieldKind::Booktitle),
        b"venue" => Some(FieldKind::Venue),
        b"publisher" => Some(FieldKind::Publisher),
        b"isbn" => Some(FieldKind::Isbn),
        b"doi" => Some(FieldKind::Doi),
        b"ee" => Some(FieldKind::Ee),
        b"url" => Some(FieldKind::Url),
        _ => None,
    }
}

fn consume_xml_entity(chars: &mut std::iter::Peekable<std::str::Chars>) -> String {
    let mut entity = String::new();
    while let Some(&next_c) = chars.peek() {
        if next_c == ';' {
            chars.next();
            break;
        }
        if next_c.is_alphanumeric() || next_c == '#' {
            if let Some(ch) = chars.next() {
                entity.push(ch);
            }
        } else {
            break;
        }
    }
    entity
}

pub fn decode_xml_entities(input: &str) -> String {
    if !input.contains('&') {
        return input.to_string();
    }
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();

    while let Some(c) = chars.next() {
        if c == '&' {
            let entity = consume_xml_entity(&mut chars);
            append_resolved_entity(&mut out, &entity);
        } else {
            out.push(c);
        }
    }
    out
}

const XML_ENTITIES: [(&str, char); 5] = [
    ("amp", '&'),
    ("lt", '<'),
    ("gt", '>'),
    ("quot", '"'),
    ("apos", '\''),
];

/// The ISO 8859-1 entity names that `dblp.dtd` declares, in code-point
/// order from U+00A0. dblp.xml uses them for accented names (`&Eacute;va`).
const LATIN1_ENTITIES: [&str; 96] = [
    "nbsp", "iexcl", "cent", "pound", "curren", "yen", "brvbar", "sect", "uml", "copy", "ordf",
    "laquo", "not", "shy", "reg", "macr", "deg", "plusmn", "sup2", "sup3", "acute", "micro",
    "para", "middot", "cedil", "sup1", "ordm", "raquo", "frac14", "frac12", "frac34", "iquest",
    "Agrave", "Aacute", "Acirc", "Atilde", "Auml", "Aring", "AElig", "Ccedil", "Egrave", "Eacute",
    "Ecirc", "Euml", "Igrave", "Iacute", "Icirc", "Iuml", "ETH", "Ntilde", "Ograve", "Oacute",
    "Ocirc", "Otilde", "Ouml", "times", "Oslash", "Ugrave", "Uacute", "Ucirc", "Uuml", "Yacute",
    "THORN", "szlig", "agrave", "aacute", "acirc", "atilde", "auml", "aring", "aelig", "ccedil",
    "egrave", "eacute", "ecirc", "euml", "igrave", "iacute", "icirc", "iuml", "eth", "ntilde",
    "ograve", "oacute", "ocirc", "otilde", "ouml", "divide", "oslash", "ugrave", "uacute", "ucirc",
    "uuml", "yacute", "thorn", "yuml",
];

fn resolve_named_entity(entity: &str) -> Option<char> {
    if let Some((_, ch)) = XML_ENTITIES.iter().find(|(k, _)| *k == entity) {
        return Some(*ch);
    }
    let index = LATIN1_ENTITIES.iter().position(|k| *k == entity)?;
    char::from_u32(0xA0 + index as u32)
}

fn append_resolved_entity(out: &mut String, entity: &str) {
    if let Some(ch) = resolve_numeric_entity(entity).or_else(|| resolve_named_entity(entity)) {
        out.push(ch);
    } else {
        out.push('&');
        out.push_str(entity);
        out.push(';');
    }
}

fn resolve_numeric_entity(entity: &str) -> Option<char> {
    if let Some(hex) = entity
        .strip_prefix("#x")
        .or_else(|| entity.strip_prefix("#X"))
    {
        u32::from_str_radix(hex, 16).ok().and_then(char::from_u32)
    } else if let Some(dec) = entity.strip_prefix('#') {
        dec.parse::<u32>().ok().and_then(char::from_u32)
    } else {
        None
    }
}

fn finalize_raw_entry(raw: DblpRawEntry) -> DblpRow {
    let clean_title = raw.title.trim_end_matches('.').trim().to_string();
    let authors = raw.authors.join(" and ");
    let venue = raw
        .journal
        .or(raw.booktitle)
        .or(raw.venue)
        .unwrap_or_default();
    let doi = raw
        .doi
        .or_else(|| {
            raw.ee
                .as_deref()
                .and_then(crate::pdf_extractor::extract_doi)
        })
        .unwrap_or_default();
    let url = resolve_entry_url(raw.url, raw.ee);

    DblpRow {
        key: raw.key,
        title: clean_title,
        authors,
        year: raw.year.unwrap_or_default(),
        venue,
        entry_type: raw.entry_type,
        doi,
        url,
        publisher: raw.publisher.unwrap_or_default(),
        isbn: raw.isbn.unwrap_or_default(),
    }
}

fn resolve_entry_url(url: Option<String>, ee: Option<String>) -> String {
    if let Some(u) = url {
        if u.starts_with("http://") || u.starts_with("https://") {
            u
        } else {
            format!("https://dblp.org/{}", u.trim_start_matches('/'))
        }
    } else {
        ee.unwrap_or_default()
    }
}

fn handle_field_text(
    entry: &mut DblpRawEntry,
    kind: FieldKind,
    author_buf: &mut String,
    text: &str,
) {
    let target = match kind {
        FieldKind::Author => return author_buf.push_str(text),
        FieldKind::Title => &mut entry.title,
        FieldKind::Year => entry.year.get_or_insert_with(String::new),
        FieldKind::Journal => entry.journal.get_or_insert_with(String::new),
        FieldKind::Booktitle => entry.booktitle.get_or_insert_with(String::new),
        FieldKind::Venue => entry.venue.get_or_insert_with(String::new),
        FieldKind::Publisher => entry.publisher.get_or_insert_with(String::new),
        FieldKind::Isbn => entry.isbn.get_or_insert_with(String::new),
        FieldKind::Doi => entry.doi.get_or_insert_with(String::new),
        FieldKind::Ee => entry.ee.get_or_insert_with(String::new),
        FieldKind::Url => entry.url.get_or_insert_with(String::new),
    };
    target.push_str(text);
}

struct ParseState {
    current_entry: Option<DblpRawEntry>,
    current_field: Option<FieldKind>,
    field_depth: usize,
    author_buf: String,
    batch: Vec<DblpRow>,
    total_indexed: usize,
}

impl ParseState {
    fn new() -> Self {
        Self {
            current_entry: None,
            current_field: None,
            field_depth: 0,
            author_buf: String::new(),
            batch: Vec::with_capacity(50_000),
            total_indexed: 0,
        }
    }
}

pub fn index_xml_stream<R: BufRead>(reader: R, conn: &mut Connection) -> anyhow::Result<usize> {
    let mut xml_reader = Reader::from_reader(reader);
    xml_reader.config_mut().trim_text(false);
    let mut buf = Vec::with_capacity(4096);
    let mut state = ParseState::new();

    loop {
        match xml_reader.read_event_into(&mut buf)? {
            Event::Start(e) => handle_xml_start(&e, &mut state),
            Event::End(e) => {
                if handle_xml_end(&e, &mut state, conn)? {
                    // end of an entry processed
                }
            }
            Event::Text(t) => handle_xml_text(t.as_ref().as_bytes(), &mut state),
            Event::CData(t) => handle_xml_text(t.as_ref().as_bytes(), &mut state),
            Event::GeneralRef(reference) => {
                let encoded = format!("&{};", reference.as_ref());
                handle_xml_text(encoded.as_bytes(), &mut state);
            }
            Event::Eof => break,
            _ => {}
        }
        buf.clear();
    }

    if !state.batch.is_empty() {
        commit_batch(conn, &state.batch)?;
        state.total_indexed += state.batch.len();
    }

    Ok(state.total_indexed)
}

fn handle_xml_start(e: &quick_xml::events::BytesStart, state: &mut ParseState) {
    if state.current_entry.is_none() {
        if is_entry_tag(e.name().as_ref().as_bytes()) {
            let mut key = String::new();
            for attr in e.attributes().flatten() {
                if attr.key.as_ref() == "key" {
                    key = attr.value.to_string();
                    break;
                }
            }
            let entry_type = e.name().as_ref().to_string();
            state.current_entry = Some(DblpRawEntry {
                key,
                entry_type,
                ..Default::default()
            });
        }
    } else if let Some(kind) = match_field_kind(e.name().as_ref().as_bytes()) {
        state.current_field = Some(kind);
        state.field_depth = 1;
        if kind == FieldKind::Author {
            state.author_buf.clear();
        }
    } else if state.current_field.is_some() {
        state.field_depth += 1;
    }
}

fn handle_xml_end(
    e: &quick_xml::events::BytesEnd,
    state: &mut ParseState,
    conn: &mut Connection,
) -> anyhow::Result<bool> {
    if state.current_field.is_some() {
        if state.field_depth > 1 {
            state.field_depth -= 1;
        } else {
            if state.current_field == Some(FieldKind::Author)
                && !state.author_buf.trim().is_empty()
                && let Some(ref mut entry) = state.current_entry
            {
                entry.authors.push(state.author_buf.trim().to_string());
                state.author_buf.clear();
            }
            state.current_field = None;
            state.field_depth = 0;
        }
        return Ok(false);
    }

    if is_entry_tag(e.name().as_ref().as_bytes())
        && let Some(raw) = state.current_entry.take()
    {
        let row = finalize_raw_entry(raw);
        state.batch.push(row);
        if state.batch.len() >= 50_000 {
            commit_batch(conn, &state.batch)?;
            state.total_indexed += state.batch.len();
            state.batch.clear();
        }
        return Ok(true);
    }
    Ok(false)
}

fn handle_xml_text(bytes: &[u8], state: &mut ParseState) {
    if let (Some(kind), Some(entry)) = (state.current_field, state.current_entry.as_mut()) {
        let raw = String::from_utf8_lossy(bytes);
        let decoded = decode_xml_entities(&raw);
        handle_field_text(entry, kind, &mut state.author_buf, &decoded);
    }
}

pub fn index_from_file(dump_path: &Path, db_path: &Path) -> anyhow::Result<usize> {
    if !dump_path.exists() {
        anyhow::bail!("DBLP dump file does not exist: {}", dump_path.display());
    }
    let file = fs::File::open(dump_path)?;
    let parent = match db_path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };
    fs::create_dir_all(parent)?;
    // Index into a fresh staging file and rename it over the target only on
    // success: a failed or truncated dump never leaves a half-built database
    // behind, and a reinstall never appends duplicate FTS rows to the old one.
    let staging = tempfile::Builder::new()
        .prefix(".dblp-index-")
        .suffix(".db")
        .tempfile_in(parent)?;
    let count = {
        let mut conn = open_or_create_db(staging.path())?;
        let count = index_dump_file(dump_path, file, &mut conn)?;
        conn.close().map_err(|(_, e)| e)?;
        count
    };
    if count == 0 {
        anyhow::bail!(
            "no DBLP records found in {}; {} left unchanged",
            dump_path.display(),
            db_path.display()
        );
    }
    if let Ok(mut cache) = DBLP_CONN_CACHE.lock() {
        cache.remove(db_path);
    }
    staging
        .persist(db_path)
        .with_context(|| format!("failed to install {}", db_path.display()))?;
    Ok(count)
}

fn index_dump_file(
    dump_path: &Path,
    file: fs::File,
    conn: &mut Connection,
) -> anyhow::Result<usize> {
    let is_gz = is_gzipped_file(dump_path, &file)?;
    let reader = BufReader::with_capacity(256 * 1024, file);
    let indexed = if is_gz {
        // GzDecoder checks the trailer CRC32 and length, so a corrupt or
        // truncated download fails here instead of indexing partial data.
        let gz = flate2::read::GzDecoder::new(reader);
        index_xml_stream(BufReader::with_capacity(256 * 1024, gz), conn)
    } else {
        index_xml_stream(reader, conn)
    };
    indexed.with_context(|| format!("failed to index DBLP dump {}", dump_path.display()))
}

fn is_gzipped_file(path: &Path, mut file: &fs::File) -> anyhow::Result<bool> {
    if path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("gz"))
    {
        return Ok(true);
    }
    let mut header = [0u8; 2];
    let n = file.read(&mut header)?;
    file.seek(SeekFrom::Start(0))?;
    Ok(n == 2 && header[0] == 0x1f && header[1] == 0x8b)
}

pub fn tokenize_fts_query(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .map(|s| s.trim())
        .filter(|s| s.len() >= 2)
        .map(|s| format!("\"{}\"", s.replace('"', "")))
        .collect()
}

pub fn query_local_dblp(
    db_path: &Path,
    title: &str,
    author: Option<&str>,
    limit: usize,
) -> anyhow::Result<Vec<Candidate>> {
    if crate::config::is_nocfg() {
        return Ok(Vec::new());
    }
    let mut cache = DBLP_CONN_CACHE
        .lock()
        .map_err(|e| anyhow::anyhow!("DBLP connection cache poisoned: {e}"))?;

    let conn = match cache.entry(db_path.to_path_buf()) {
        std::collections::hash_map::Entry::Occupied(entry) => entry.into_mut(),
        std::collections::hash_map::Entry::Vacant(vacant) => {
            if !db_path.exists() {
                return Ok(Vec::new());
            }
            let conn = Connection::open_with_flags(
                db_path,
                OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
            )?;
            vacant.insert(conn)
        }
    };

    query_local_dblp_with_conn(conn, title, author, limit)
}

fn query_local_dblp_with_conn(
    conn: &Connection,
    title: &str,
    author: Option<&str>,
    limit: usize,
) -> anyhow::Result<Vec<Candidate>> {
    let title_tokens = tokenize_fts_query(title);
    if title_tokens.is_empty() {
        return Ok(Vec::new());
    }

    let author_tokens = author.map(tokenize_fts_query).unwrap_or_default();
    if !author_tokens.is_empty() {
        let strict_query = format!(
            "title: ({}) AND authors: ({})",
            title_tokens.join(" "),
            author_tokens.join(" ")
        );
        let results = execute_fts_search(conn, &strict_query, limit)?;
        if !results.is_empty() {
            return Ok(results);
        }
    }

    let title_and_query = format!("title: ({})", title_tokens.join(" "));
    let results = execute_fts_search(conn, &title_and_query, limit)?;
    if !results.is_empty() {
        return Ok(results);
    }

    let title_or_query = format!("title: ({})", title_tokens.join(" OR "));
    execute_fts_search(conn, &title_or_query, limit)
}

fn execute_fts_search(
    conn: &Connection,
    fts_query: &str,
    limit: usize,
) -> anyhow::Result<Vec<Candidate>> {
    let mut stmt = conn.prepare(
        "SELECT e.key, e.title, e.authors, e.year, e.venue, e.entry_type, e.doi, e.url, e.publisher, e.isbn
         FROM dblp_fts f
         JOIN dblp_entries e ON e.key = f.key
         WHERE dblp_fts MATCH ?1
         ORDER BY bm25(dblp_fts)
         LIMIT ?2;",
    )?;

    let rows = stmt.query_map(params![fts_query, limit as i64], |row| {
        Ok(map_db_row_to_candidate(row))
    })?;
    rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
}

fn to_opt(s: String) -> Option<String> {
    if s.is_empty() { None } else { Some(s) }
}

fn map_db_row_to_candidate(row: &rusqlite::Row) -> Candidate {
    let title: String = row.get(1).unwrap_or_default();
    let authors_str: String = row.get(2).unwrap_or_default();
    let year: String = row.get(3).unwrap_or_default();
    let venue: String = row.get(4).unwrap_or_default();
    let entry_type: String = row.get(5).unwrap_or_default();
    let doi: String = row.get(6).unwrap_or_default();
    let url: String = row.get(7).unwrap_or_default();
    let publisher: String = row.get(8).unwrap_or_default();
    let isbn: String = row.get(9).unwrap_or_default();

    let authors: Vec<String> = authors_str
        .split(" and ")
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();

    let is_journal = entry_type.eq_ignore_ascii_case("article")
        || entry_type.eq_ignore_ascii_case("Journal Articles");

    let (journal, booktitle) = if venue.is_empty() {
        (None, None)
    } else if is_journal {
        (Some(venue), None)
    } else {
        (None, Some(venue))
    };

    Candidate {
        source: "dblp".to_string(),
        title: Some(title),
        authors,
        year: to_opt(year),
        doi: to_opt(doi),
        url: to_opt(url),
        pages: None,
        volume: None,
        publisher: to_opt(publisher),
        journal,
        booktitle,
        entry_type: to_opt(entry_type),
        isbn: to_opt(isbn),
    }
}

const DBLP_DUMP_URL: &str = "https://dblp.org/xml/dblp.xml.gz";

/// Downloads `url` to `dest` atomically and returns the MD5 hex digest of
/// the bytes received.
pub async fn download_dblp_dump(url: &str, dest: &Path) -> anyhow::Result<String> {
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
    let target_db = db_path
        .map(|p| p.to_path_buf())
        .unwrap_or_else(dblp_db_path);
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
async fn download_and_index(url: &str, target_db: &Path) -> anyhow::Result<usize> {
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

#[cfg(test)]
#[path = "dblp_local_tests.rs"]
mod tests;
