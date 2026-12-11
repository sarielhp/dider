//! RIS reader and writer.
//!
//! The reader accepts what publishers actually emit: a byte-order mark,
//! CRLF line ends, `TAG - value` with one or two spaces, wrapped values
//! continued on untagged lines, `T1`/`A1`/`Y1` synonyms, dates written
//! `2019/05/12/`, DOIs given as links, and a final record without `ER`.

use super::field::*;
use super::names::parse_ris_name;
use super::{Kind, Work, parse_date, split_pages};
use std::fmt::Write as _;

/// Splits a line `TY  - JOUR` into its tag and value.
pub fn parse_tag_line(line: &str) -> Option<(&str, &str)> {
    let line = line.trim_end_matches(['\r', '\n']);
    let bytes = line.as_bytes();
    if bytes.len() < 4
        || !bytes[0].is_ascii_uppercase()
        || !(bytes[1].is_ascii_uppercase() || bytes[1].is_ascii_digit())
    {
        return None;
    }
    let rest = line[2..].trim_start_matches(' ');
    let spaces = line.len() - 2 - rest.len();
    let value = rest.strip_prefix('-')?;
    if !(1..=2).contains(&spaces) {
        return None;
    }
    Some((&line[..2], value.trim()))
}

/// Reads every record of an RIS file.
pub fn parse(content: &str) -> Vec<Work> {
    let content = content.trim_start_matches('\u{feff}');
    let mut records: Vec<Vec<(String, String)>> = Vec::new();
    let mut current: Option<Vec<(String, String)>> = None;
    for line in content.lines() {
        match parse_tag_line(line) {
            Some(("TY", value)) => {
                records.extend(current.take());
                current = Some(vec![("TY".to_string(), value.to_string())]);
            }
            Some(("ER", _)) => records.extend(current.take()),
            Some((tag, value)) => {
                if let Some(record) = current.as_mut() {
                    record.push((tag.to_string(), value.to_string()));
                }
            }
            None => continue_value(current.as_mut(), line),
        }
    }
    records.extend(current);
    records.iter().map(|r| record_to_work(r)).collect()
}

/// Appends an untagged line to the previous value (wrapped abstracts).
fn continue_value(record: Option<&mut Vec<(String, String)>>, line: &str) {
    let text = line.trim();
    if text.is_empty() {
        return;
    }
    if let Some((_, value)) = record.and_then(|r| r.last_mut()) {
        value.push(' ');
        value.push_str(text);
    }
}

fn kind_of(ty: &str) -> Kind {
    match ty.trim().to_ascii_uppercase().as_str() {
        "JOUR" | "JFULL" | "EJOUR" | "MGZN" | "NEWS" | "ABST" | "INPR" => Kind::Article,
        // ACM, IEEE and most databases tag single papers CONF too.
        "CPAPER" | "CONF" => Kind::InProceedings,
        "BOOK" | "EBOOK" | "EDBOOK" => Kind::Book,
        "CHAP" | "ECHAP" => Kind::InCollection,
        "THES" => Kind::PhdThesis,
        "RPRT" => Kind::TechReport,
        "UNPB" | "MANSCPT" => Kind::Unpublished,
        _ => Kind::Misc,
    }
}

fn ris_type(kind: Kind) -> &'static str {
    match kind {
        Kind::Article => "JOUR",
        Kind::InProceedings => "CPAPER",
        Kind::Proceedings => "CONF",
        Kind::Book => "BOOK",
        Kind::InCollection => "CHAP",
        Kind::PhdThesis | Kind::MastersThesis => "THES",
        Kind::TechReport => "RPRT",
        Kind::Unpublished => "UNPB",
        Kind::Misc => "GEN",
    }
}

/// Container tags in priority order: the full title first, abbreviations last.
const CONTAINER_TAGS: &[&str] = &["T2", "JF", "BT", "JO", "JA", "J1", "J2"];

fn record_to_work(record: &[(String, String)]) -> Work {
    let values = |tags: &[&str]| -> Vec<&str> {
        record
            .iter()
            .filter(|(t, v)| tags.contains(&t.as_str()) && !v.is_empty())
            .map(|(_, v)| v.as_str())
            .collect()
    };
    let first = |tags: &[&str]| -> Option<&str> {
        tags.iter().find_map(|tag| values(&[tag]).first().copied())
    };
    let mut work = Work {
        kind: kind_of(first(&["TY"]).unwrap_or_default()),
        id: first(&["ID"]).unwrap_or_default().to_string(),
        ..Work::default()
    };
    work.authors = values(&["AU", "A1"])
        .into_iter()
        .map(parse_ris_name)
        .filter(|p| !p.family.is_empty())
        .collect();
    work.editors = values(&["ED", "A2"])
        .into_iter()
        .map(parse_ris_name)
        .filter(|p| !p.family.is_empty())
        .collect();
    let is_conf = first(&["TY"]).is_some_and(|t| t.trim().eq_ignore_ascii_case("CONF"));
    if is_conf && work.authors.is_empty() && first(CONTAINER_TAGS).is_none() {
        // A CONF record with no paper authors and no container is a volume.
        work.kind = Kind::Proceedings;
    }
    let degree = first(&["M3"]).unwrap_or_default().to_ascii_lowercase();
    if work.kind == Kind::PhdThesis && degree.contains("master") {
        work.kind = Kind::MastersThesis;
    }
    let simple = [
        (TITLE, &["TI", "T1", "CT"][..]),
        (SERIES, &["T3"][..]),
        (VOLUME, &["VL"][..]),
        (NUMBER, &["IS", "CP"][..]),
        (PUBLISHER, &["PB"][..]),
        (ADDRESS, &["CY", "PP"][..]),
        (ABSTRACT, &["AB", "N2"][..]),
        (EDITION, &["ET"][..]),
        (NOTE, &["N1"][..]),
    ];
    for (name, tags) in simple {
        work.set(name, first(tags).unwrap_or_default(), false);
    }
    if matches!(work.kind, Kind::Book | Kind::Proceedings) {
        // A whole book has no container: its BT is the title, T2 a series.
        work.set(TITLE, first(&["BT"]).unwrap_or_default(), false);
        work.set(SERIES, first(&["T2"]).unwrap_or_default(), false);
    } else {
        // Zotero writes the journal to T2 and its abbreviation to JO;
        // ScienceDirect writes the journal to JO and an issue title to T2.
        let full_jo = first(&["JO"]).filter(|jo| !jo.contains('.'));
        let journal = (work.kind == Kind::Article)
            .then(|| first(&["JF"]).or(full_jo))
            .flatten();
        let container = journal.or_else(|| first(CONTAINER_TAGS));
        work.set(CONTAINER, container.unwrap_or_default(), false);
    }
    set_pages(&mut work, first(&["SP"]), first(&["EP"]));
    set_dates(&mut work, first(&["PY", "Y1"]), first(&["DA", "Y2"]));
    set_identifiers(
        &mut work,
        &values(&["DO"]),
        &values(&["UR", "L2"]),
        &values(&["SN"]),
    );
    work.set(KEYWORDS, &keywords(&values(&["KW"])), false);
    work
}

fn keywords(values: &[&str]) -> String {
    values
        .iter()
        .flat_map(|v| v.split(';'))
        .map(str::trim)
        .filter(|k| !k.is_empty())
        .collect::<Vec<_>>()
        .join(", ")
}

fn set_pages(work: &mut Work, start: Option<&str>, end: Option<&str>) {
    let Some(start) = start else {
        return;
    };
    let (first, last) = split_pages(start);
    let last = end.map(str::to_string).or(last);
    match last {
        Some(last) if last != first => work.set(PAGES, &format!("{first}--{last}"), false),
        _ => work.set(PAGES, &first, false),
    }
}

fn set_dates(work: &mut Work, py: Option<&str>, da: Option<&str>) {
    let (py_year, py_month, py_day) = py.map(parse_date).unwrap_or_default();
    let (da_year, da_month, da_day) = da.map(parse_date).unwrap_or_default();
    if let Some(year) = py_year.or(da_year) {
        work.set(YEAR, &year, false);
    }
    let (month, day) = match py_month {
        Some(m) => (Some(m), py_day),
        None => (da_month, da_day),
    };
    if let Some(m) = month {
        work.set(MONTH, &m.to_string(), false);
        if let Some(d) = day {
            work.set(DAY, &d.to_string(), false);
        }
    }
}

fn set_identifiers(work: &mut Work, dois: &[&str], urls: &[&str], serials: &[&str]) {
    let clean = |s: &str| crate::matcher::Matcher::clean_doi(s);
    let doi = dois
        .iter()
        .map(|d| clean(d))
        .chain(
            urls.iter()
                .filter(|u| u.to_ascii_lowercase().contains("doi.org/"))
                .map(|u| clean(u)),
        )
        .find(|d| d.starts_with("10."));
    if let Some(doi) = doi {
        work.set(DOI, &doi, false);
    }
    if let Some(url) = urls.first() {
        work.set(URL, url, false);
    }
    for serial in serials.iter().flat_map(|s| s.split([';', ','])) {
        let serial = serial.trim();
        let digits = serial
            .chars()
            .filter(|c| c.is_ascii_digit() || *c == 'X' || *c == 'x')
            .count();
        match digits {
            8 => work.set(ISSN, serial, false),
            10 | 13 => work.set(ISBN, serial, false),
            _ => {}
        }
    }
}

/// Writes records as RIS, one `TY`..`ER` block per work.
pub fn write(works: &[Work]) -> String {
    let mut out = String::new();
    for work in works {
        write_record(&mut out, work);
    }
    out
}

fn push(out: &mut String, tag: &str, value: &str) {
    // A raw line break in a value would end the RIS line early (and a
    // value containing "\nTY  - ..." would start a phantom record), so
    // flatten each run of CR/LF to a single space.
    let mut flat = String::with_capacity(value.len());
    let mut in_break = false;
    for c in value.chars() {
        if c == '\r' || c == '\n' {
            if !in_break {
                flat.push(' ');
            }
            in_break = true;
        } else {
            flat.push(c);
            in_break = false;
        }
    }
    let value = flat.trim();
    if !value.is_empty() {
        let _ = write!(out, "{tag}  - {value}\r\n");
    }
}

fn write_record(out: &mut String, work: &Work) {
    let get = |name: &str| work.get(name).unwrap_or_default();
    push(out, "TY", ris_type(work.kind));
    push(out, "ID", &work.id);
    for author in &work.authors {
        push(out, "AU", &author.ris_name());
    }
    for editor in &work.editors {
        push(out, "ED", &editor.ris_name());
    }
    push(out, "TI", get(TITLE));
    if matches!(work.kind, Kind::Book | Kind::Proceedings) {
        push(
            out,
            "T3",
            work.get(SERIES).or(work.get(CONTAINER)).unwrap_or_default(),
        );
    } else {
        push(out, "T2", get(CONTAINER));
        push(out, "T3", get(SERIES));
    }
    if matches!(work.kind, Kind::PhdThesis | Kind::MastersThesis) {
        let degree = if work.kind == Kind::PhdThesis {
            "PhD thesis"
        } else {
            "Master's thesis"
        };
        push(out, "M3", degree);
    }
    push(out, "PY", get(YEAR));
    if let Some(date) = ris_date(work) {
        push(out, "DA", &date);
    }
    push(out, "VL", get(VOLUME));
    push(out, "IS", get(NUMBER));
    let (first, last) = split_pages(get(PAGES));
    push(out, "SP", &first);
    push(out, "EP", last.as_deref().unwrap_or_default());
    push(out, "PB", get(PUBLISHER));
    push(out, "CY", get(ADDRESS));
    push(out, "ET", get(EDITION));
    push(out, "SN", get(ISBN));
    push(out, "SN", get(ISSN));
    push(out, "DO", get(DOI));
    push(out, "UR", get(URL));
    for keyword in get(KEYWORDS).split(',') {
        push(out, "KW", keyword);
    }
    push(out, "AB", get(ABSTRACT));
    push(out, "N1", get(NOTE));
    out.push_str("ER  - \r\n\r\n");
}

fn ris_date(work: &Work) -> Option<String> {
    let year = work.get(YEAR)?;
    let month = work.get(MONTH)?.parse::<u8>().ok()?;
    let day = work
        .get(DAY)
        .and_then(|d| d.parse::<u8>().ok())
        .map(|d| format!("{d:02}"))
        .unwrap_or_default();
    Some(format!("{year}/{month:02}/{day}/"))
}

#[cfg(test)]
#[path = "ris_tests.rs"]
mod tests;
