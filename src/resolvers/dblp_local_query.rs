use super::DBLP_CONN_CACHE;
use crate::resolvers::Candidate;
use rusqlite::{Connection, OpenFlags, params};
use std::path::Path;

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

fn sanitize_db_doi(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    crate::pdf_extractor::extract_doi(trimmed)
}

fn starts_with_http_scheme(bytes: &[u8]) -> bool {
    bytes
        .get(..8)
        .is_some_and(|p| p.eq_ignore_ascii_case(b"https://"))
        || bytes
            .get(..7)
            .is_some_and(|p| p.eq_ignore_ascii_case(b"http://"))
}

fn sanitize_db_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let bytes = trimmed.as_bytes();
    let start = if bytes
        .get(..8)
        .is_some_and(|p| p.eq_ignore_ascii_case(b"https://"))
    {
        8
    } else if bytes
        .get(..7)
        .is_some_and(|p| p.eq_ignore_ascii_case(b"http://"))
    {
        7
    } else {
        return Some(trimmed.to_string());
    };
    let mut i = start;
    while i < bytes.len() {
        if starts_with_http_scheme(&bytes[i..])
            && !matches!(bytes[i - 1], b'/' | b'?' | b'=' | b'&')
        {
            return Some(trimmed[..i].trim_end().to_string());
        }
        i += 1;
    }
    Some(trimmed.to_string())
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
        doi: sanitize_db_doi(&doi),
        url: sanitize_db_url(&url),
        pages: None,
        volume: None,
        publisher: to_opt(publisher),
        journal,
        booktitle,
        entry_type: to_opt(entry_type),
        isbn: to_opt(isbn),
    }
}
