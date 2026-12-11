use super::{DBLP_CONN_CACHE, DblpRow, commit_batch, open_or_create_db};
use anyhow::Context;
use quick_xml::events::Event;
use quick_xml::reader::Reader;
use rusqlite::Connection;
use std::fs;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::Path;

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
