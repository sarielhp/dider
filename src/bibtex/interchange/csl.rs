//! CSL-JSON reader and writer.
//!
//! The reader accepts an array of items or a single item, numbers or
//! strings for numeric variables, `container-title` as a string or an array
//! (Crossref), and dates as `date-parts`, `raw` or `literal`. Rich-text
//! markup is reduced to plain text, except `<span class="nocase">`, which
//! becomes BibTeX case protection; the writer emits it the same way.

use super::field::*;
use super::names::{Person, parse_given_first};
use super::{Kind, Work, parse_date};
use serde_json::{Map, Value, json};
use std::sync::LazyLock;

static NOCASE_RE: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(r#"(?s)<span\s+class=["']nocase["']\s*>(.*?)</span>"#).expect("valid regex")
});
static TAG_RE: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(r"</?[A-Za-z][^<>]*>").expect("valid regex"));
static NUMERIC_ENTITY_RE: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(r"&#(x[0-9A-Fa-f]+|\d+);").expect("valid regex"));

/// Reads CSL-JSON: an array of items or one item.
pub fn parse(content: &str) -> anyhow::Result<Vec<Work>> {
    let value: Value = serde_json::from_str(content.trim_start_matches('\u{feff}'))
        .map_err(|e| anyhow::anyhow!("invalid CSL-JSON: {e}"))?;
    let items = match value {
        Value::Array(items) => items,
        Value::Object(_) => vec![value],
        _ => anyhow::bail!("invalid CSL-JSON: expected an array of items or one item"),
    };
    items
        .iter()
        .enumerate()
        .map(|(i, item)| {
            item.as_object()
                .map(item_to_work)
                .ok_or_else(|| anyhow::anyhow!("invalid CSL-JSON: item {} is not an object", i + 1))
        })
        .collect()
}

/// The kind of a CSL type; Crossref's own work types (`journal-article`,
/// `proceedings-article`, ...) are accepted too.
fn kind_of(csl_type: &str, genre: &str) -> Kind {
    match csl_type.to_ascii_lowercase().as_str() {
        "article-journal" | "article-magazine" | "article-newspaper" | "review" | "review-book"
        | "journal-article" => Kind::Article,
        "paper-conference" | "proceedings-article" => Kind::InProceedings,
        "proceedings" => Kind::Proceedings,
        "book" | "classic" | "monograph" | "edited-book" | "reference-book" => Kind::Book,
        "chapter" | "entry" | "entry-dictionary" | "entry-encyclopedia" | "book-chapter"
        | "book-section" | "book-part" | "reference-entry" => Kind::InCollection,
        "thesis" | "dissertation" if genre.to_ascii_lowercase().contains("master") => {
            Kind::MastersThesis
        }
        "thesis" | "dissertation" => Kind::PhdThesis,
        "report" => Kind::TechReport,
        "manuscript" => Kind::Unpublished,
        _ => Kind::Misc,
    }
}

fn csl_type(kind: Kind) -> &'static str {
    match kind {
        Kind::Article => "article-journal",
        Kind::InProceedings => "paper-conference",
        Kind::Proceedings | Kind::Book => "book",
        Kind::InCollection => "chapter",
        Kind::PhdThesis | Kind::MastersThesis => "thesis",
        Kind::TechReport => "report",
        Kind::Unpublished => "manuscript",
        Kind::Misc => "document",
    }
}

/// Text of a string, number, or first element of an array of strings.
fn text(item: &Map<String, Value>, key: &str) -> Option<String> {
    match item.get(key)? {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Array(values) => values.iter().find_map(|v| v.as_str().map(str::to_string)),
        _ => None,
    }
}

/// Plain text of a rich-text value; nocase spans become braces.
fn rich_text(value: &str) -> String {
    let protected = NOCASE_RE.replace_all(value, "{$1}");
    let plain = TAG_RE.replace_all(&protected, "");
    let decoded = NUMERIC_ENTITY_RE.replace_all(&plain, |caps: &regex::Captures<'_>| {
        let digits = &caps[1];
        let code = if let Some(hex) = digits.strip_prefix('x') {
            u32::from_str_radix(hex, 16).ok()
        } else {
            digits.parse::<u32>().ok()
        };
        code.and_then(char::from_u32)
            .map(|c| c.to_string())
            .unwrap_or_else(|| caps[0].to_string())
    });
    decoded
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&nbsp;", " ")
        .replace("&ndash;", "\u{2013}")
        .replace("&mdash;", "\u{2014}")
        .replace("&hellip;", "\u{2026}")
        .replace("&amp;", "&")
}

fn item_to_work(item: &Map<String, Value>) -> Work {
    let get = |key: &str| text(item, key).unwrap_or_default();
    let mut work = Work {
        kind: kind_of(&get("type"), &get("genre")),
        id: get("id"),
        authors: people(item.get("author")),
        editors: people(item.get("editor")),
        ..Work::default()
    };
    let rich = [
        (TITLE, "title"),
        (CONTAINER, "container-title"),
        (SERIES, "collection-title"),
        (ABSTRACT, "abstract"),
        (NOTE, "note"),
    ];
    for (name, key) in rich {
        work.set(name, &rich_text(&get(key)), false);
    }
    let plain = [
        (VOLUME, "volume"),
        (NUMBER, "issue"),
        (NUMBER, "number"),
        (PAGES, "page"),
        (PAGES, "page-first"),
        (PUBLISHER, "publisher"),
        (ADDRESS, "publisher-place"),
        (ADDRESS, "event-place"),
        (EDITION, "edition"),
        (ISBN, "ISBN"),
        (ISSN, "ISSN"),
        (KEYWORDS, "keyword"),
        (URL, "URL"),
    ];
    for (name, key) in plain {
        work.set(name, &get(key), false);
    }
    if work.kind == Kind::Book && work.get(SERIES).is_none() {
        work.set(SERIES, &rich_text(&get("container-title")), false);
    }
    let doi = crate::matcher::Matcher::clean_doi(&get("DOI"));
    work.set(DOI, &doi, false);
    set_issued(&mut work, item.get("issued"));
    work
}

fn people(value: Option<&Value>) -> Vec<Person> {
    let Some(Value::Array(names)) = value else {
        return Vec::new();
    };
    names
        .iter()
        .filter_map(Value::as_object)
        .map(person)
        .filter(|p| !p.family.is_empty())
        .collect()
}

fn person(name: &Map<String, Value>) -> Person {
    let get = |key: &str| text(name, key).unwrap_or_default().trim().to_string();
    if !get("literal").is_empty() {
        return Person::literal(&get("literal"));
    }
    let family = [
        get("non-dropping-particle"),
        get("dropping-particle"),
        get("family"),
    ]
    .iter()
    .filter(|p| !p.is_empty())
    .cloned()
    .collect::<Vec<_>>()
    .join(" ");
    if family.is_empty() {
        // Some exporters put a whole name in `given`.
        return parse_given_first(&get("given"));
    }
    Person {
        family,
        given: get("given"),
        suffix: get("suffix"),
        literal: false,
    }
}

fn set_issued(work: &mut Work, issued: Option<&Value>) {
    let Some(issued) = issued else {
        return;
    };
    let parts: Vec<String> = issued
        .get("date-parts")
        .and_then(|p| p.get(0))
        .and_then(Value::as_array)
        .map(|parts| {
            parts
                .iter()
                .filter_map(|p| match p {
                    Value::Number(n) => Some(n.to_string()),
                    Value::String(s) => Some(s.trim().to_string()),
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default();
    let date = if parts.is_empty() {
        let raw = text(issued.as_object().unwrap_or(&Map::new()), "raw");
        raw.or_else(|| issued.get("literal")?.as_str().map(str::to_string))
            .unwrap_or_default()
    } else {
        parts.join("/")
    };
    let (year, month, day) = parse_date(&date);
    if let Some(year) = year {
        work.set(YEAR, &year, false);
    }
    if let Some(m) = month {
        work.set(MONTH, &m.to_string(), false);
        if let Some(d) = day {
            work.set(DAY, &d.to_string(), false);
        }
    }
}

/// Writes records as a pretty-printed CSL-JSON array.
pub fn write(works: &[Work]) -> anyhow::Result<String> {
    let items: Vec<Value> = works.iter().map(work_to_item).collect();
    let mut text = serde_json::to_string_pretty(&Value::Array(items))?;
    text.push('\n');
    Ok(text)
}

fn work_to_item(work: &Work) -> Value {
    let mut item = Map::new();
    item.insert("id".into(), json!(work.id));
    item.insert("type".into(), json!(csl_type(work.kind)));
    if !work.authors.is_empty() {
        item.insert("author".into(), names_json(&work.authors));
    }
    if !work.editors.is_empty() {
        item.insert("editor".into(), names_json(&work.editors));
    }
    let fields = [
        (TITLE, "title"),
        (CONTAINER, "container-title"),
        (SERIES, "collection-title"),
        (VOLUME, "volume"),
        (PAGES, "page"),
        (PUBLISHER, "publisher"),
        (ADDRESS, "publisher-place"),
        (EDITION, "edition"),
        (ISBN, "ISBN"),
        (ISSN, "ISSN"),
        (KEYWORDS, "keyword"),
        (ABSTRACT, "abstract"),
        (NOTE, "note"),
        (DOI, "DOI"),
        (URL, "URL"),
    ];
    for (name, key) in fields {
        if let Some(v) = work.get(name) {
            item.insert(key.into(), json!(v));
        }
    }
    if let Some(n) = work.get(NUMBER) {
        let key = if work.kind == Kind::TechReport {
            "number"
        } else {
            "issue"
        };
        item.insert(key.into(), json!(n));
    }
    let genre = match work.kind {
        Kind::PhdThesis => Some("PhD thesis"),
        Kind::MastersThesis => Some("Master's thesis"),
        _ => None,
    };
    if let Some(genre) = genre {
        item.insert("genre".into(), json!(genre));
    }
    if let Some(issued) = issued_json(work) {
        item.insert("issued".into(), issued);
    }
    Value::Object(item)
}

fn names_json(people: &[Person]) -> Value {
    Value::Array(people.iter().map(name_json).collect())
}

fn name_json(p: &Person) -> Value {
    let mut name = Map::new();
    if p.literal {
        name.insert("literal".into(), json!(p.family));
        return Value::Object(name);
    }
    // Leading lowercase words of the surname are its particle (`van der`).
    let words: Vec<&str> = p.family.split_whitespace().collect();
    let particles = words
        .iter()
        .take(words.len().saturating_sub(1))
        .take_while(|w| w.chars().next().is_some_and(char::is_lowercase))
        .count();
    if particles > 0 {
        name.insert(
            "non-dropping-particle".into(),
            json!(words[..particles].join(" ")),
        );
    }
    name.insert("family".into(), json!(words[particles..].join(" ")));
    if !p.given.is_empty() {
        name.insert("given".into(), json!(p.given));
    }
    if !p.suffix.is_empty() {
        name.insert("suffix".into(), json!(p.suffix));
    }
    Value::Object(name)
}

fn issued_json(work: &Work) -> Option<Value> {
    let year_text = work.get(YEAR)?;
    let Ok(year) = year_text.parse::<i64>() else {
        return Some(json!({ "literal": year_text }));
    };
    let mut parts = vec![json!(year)];
    if let Some(month) = work.get(MONTH).and_then(|m| m.parse::<i64>().ok()) {
        parts.push(json!(month));
        if let Some(day) = work.get(DAY).and_then(|d| d.parse::<i64>().ok()) {
            parts.push(json!(day));
        }
    }
    Some(json!({ "date-parts": [parts] }))
}

#[cfg(test)]
#[path = "csl_tests.rs"]
mod tests;
