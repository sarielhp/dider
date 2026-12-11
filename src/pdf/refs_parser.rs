use regex::Regex;
pub use std::collections::HashSet;
use std::sync::LazyLock;

pub use super::refs_authors::*;
pub use super::refs_entry::*;
pub use super::refs_math::*;
pub use super::refs_ocr_tables::*;
pub(crate) use super::refs_venue::*;

#[derive(Debug, Clone, PartialEq, Default)]
pub struct ParsedReference {
    pub raw: String,
    pub key: Option<String>,
    pub label: Option<String>,
    pub authors: Option<String>,
    pub year: Option<String>,
    pub title: Option<String>,
    pub venue: Option<String>,
    pub volume: Option<String>,
    pub pages: Option<String>,
    pub doi: Option<String>,
    pub arxiv_id: Option<String>,
    pub is_informal: bool,
}

static LEADING_LABEL_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^\s*(?:[\[{(]\s*(?P<lbl>[A-Za-z0-9+]+)\s*[\]})]|[\[{(]\s*(?P<ocr_num>\d{1,3})\s*(?:[\]})]|[1lI|])|(?P<num>(?:[Il]\s*)?\d{1,3}|IO|1I)[.,:)\]\s])\s*(?:\.\s*)?").unwrap()
});

static QUOTED_TITLE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"["“'‘~](?P<title>[^"”'’~]{5,})["”'’]"#).unwrap());

pub static INFORMAL_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(?:to appear|in press|forthcoming|technical report|tech\.?\s*rep\.?|personal communication|under review|in preparation|working paper|unpublished)\b").unwrap()
});

static FORTHCOMING_PAREN_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\((?:to appear|in press|forthcoming)\)").unwrap());

static ARXIV_BROAD_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\barxiv[.:/]\s*([0-9]{4}\.[0-9]{4,5}(?:v[0-9]+)?)").unwrap());

pub(crate) const VENUE_ANCHORS: &[&str] = &[
    "in:",
    "information processing",
    "inform processing",
    "lnform processing",
    "manage sct",
    "manage sci",
    "ibm j res",
    "proc.",
    "proceedings",
    "in proc",
    "symp.",
    "symposium",
    "syrup.",
    "conf.",
    "conference",
    "workshop",
    "ieee",
    "acm",
    "siam",
    "springer",
    "j.",
    "journal",
    "trans.",
    "transactions",
    "annals",
    "review",
    "rev.",
    "letters",
    "manuscript",
    "tech. rep.",
    "tech rep",
    "technical report",
    "bulletin",
    "quarterly",
    "biol.",
    "cybernat.",
    "comput.",
    "syst.",
    "commun.",
    "communications",
    "nature",
    "science",
    "arxiv",
    "math. comp",
    "math. ann",
    "math. oper",
    "comm. acm",
    "doctoral dissertation",
    "ph.d. thesis",
    "ph.d.",
    "dissertation",
    "thesis",
];

const PUBLISHER_OR_CITY_ANCHORS: &[&str] = &[
    "press",
    "springer",
    "wiley",
    "elsevier",
    "chelsea",
    "dover",
    "academic",
    "birkhauser",
    "birkhäuser",
    "addison-wesley",
    "mcgraw-hill",
    "north-holland",
    "garland",
    "mit",
    "new york",
    "london",
    "berlin",
    "heidelberg",
    "oxford",
    "cambridge",
    "princeton",
    "chicago",
    "boston",
    "paris",
];

pub fn is_publisher_or_city_anchor(text: &str) -> bool {
    let lower = text.to_lowercase();
    for &anchor in PUBLISHER_OR_CITY_ANCHORS {
        if anchor == "mit" {
            if lower
                .split(|c: char| !c.is_alphanumeric())
                .any(|w| w == "mit")
            {
                return true;
            }
        } else if lower.contains(anchor) {
            return true;
        }
    }
    false
}

fn normalize_empty_fields(parsed: &mut ParsedReference) {
    let fields: [&mut Option<String>; 9] = [
        &mut parsed.label,
        &mut parsed.authors,
        &mut parsed.year,
        &mut parsed.title,
        &mut parsed.venue,
        &mut parsed.volume,
        &mut parsed.pages,
        &mut parsed.doi,
        &mut parsed.arxiv_id,
    ];
    for field in fields {
        if field.as_deref().is_some_and(|v| v.trim().is_empty()) {
            *field = None;
        }
    }
}

pub fn parse_reference(raw: &str) -> ParsedReference {
    let mut parsed = parse_reference_raw(raw);
    finalize_venue(&mut parsed);
    normalize_empty_fields(&mut parsed);
    parsed
}

fn parse_reference_raw(raw: &str) -> ParsedReference {
    let unglued = crate::matcher::Matcher::repair_glued_and(raw);
    let repaired = repair_common_ocr_tokens(&unglued);
    let raw_clean = repaired.trim().to_string();
    let (label, text) = strip_leading_label(&raw_clean);

    let doi = crate::pdf_extractor::extract_doi(&text);
    let arxiv_id = extract_arxiv_id(&text);
    let is_informal = INFORMAL_RE.is_match(&text);

    let (pages, text_no_pages) = extract_terminal_pages(&text);

    let chunks = split_sentence_chunks(&text_no_pages);
    if chunks.len() >= 3
        && is_valid_author_prefix(chunks[0])
        && !chunks[0].contains(':')
        && !chunks[0].contains(';')
        && !chunks[0].contains('&')
        && !chunks[0].ends_with(',')
        && !chunks[1].to_lowercase().starts_with("and ")
        && !chunks[1].starts_with("& ")
    {
        let year = extract_year(&text);
        let (authors, title, venue) = extract_author_title_venue(&text, year.as_deref());
        return ParsedReference {
            raw: raw_clean,
            key: None,
            label,
            authors,
            year,
            title,
            venue,
            volume: None,
            pages,
            doi,
            arxiv_id,
            is_informal,
        };
    }

    if let Some((authors, title, venue, volume, year, math_pages)) =
        try_parse_math_citation(&text_no_pages, pages.is_some())
    {
        return ParsedReference {
            raw: raw_clean,
            key: None,
            label,
            authors,
            year,
            title,
            venue,
            volume,
            pages: pages.or(math_pages),
            doi,
            arxiv_id,
            is_informal,
        };
    }

    let year = extract_year(&text);
    let (authors, title, venue) = extract_author_title_venue(&text, year.as_deref());

    ParsedReference {
        raw: raw_clean,
        key: None,
        label,
        authors,
        year,
        title,
        venue,
        volume: None,
        pages,
        doi,
        arxiv_id,
        is_informal,
    }
}

pub(crate) fn extract_arxiv_id(text: &str) -> Option<String> {
    if let Some(id) = crate::pdf_extractor::extract_arxiv_id(text) {
        return Some(id);
    }
    if let Some(caps) = ARXIV_BROAD_RE.captures(text) {
        return Some(caps[1].trim().to_string());
    }
    None
}

fn normalize_ocr_digits(s: &str) -> Option<String> {
    match s.to_ascii_uppercase().as_str() {
        "IO" | "1O" => Some("10".to_string()),
        "1I" | "II" => Some("11".to_string()),
        "ZO" => Some("20".to_string()),
        "LQ" | "1Q" => Some("19".to_string()),
        _ => None,
    }
}

fn normalize_label_token(s: &str) -> String {
    if let Some(norm) = normalize_ocr_digits(s) {
        return norm;
    }
    match s {
        "l" | "I" => "1".to_string(),
        "S" => "5".to_string(),
        other => other.to_string(),
    }
}

fn normalize_num_token(s: &str) -> String {
    if let Some(norm) = normalize_ocr_digits(s) {
        return norm;
    }
    if s == "1131" {
        return "13".to_string();
    }
    let digits: String = s.chars().filter(|c| c.is_ascii_digit()).collect();
    if s.starts_with('I') || s.starts_with('l') {
        format!("1{}", digits)
    } else {
        digits
    }
}

pub fn strip_leading_label(raw: &str) -> (Option<String>, String) {
    // Bare OCR label: lowercase "l." (or "l,") for item 1. Uppercase "L."
    // is an author initial and must be left alone.
    let trimmed_start = raw.trim_start();
    if let Some(rest) = trimmed_start
        .strip_prefix("l.")
        .or_else(|| trimmed_start.strip_prefix("l,"))
        && trimmed_start.len() > 2
        && rest.starts_with(|c: char| c.is_whitespace())
    {
        return (Some("1".to_string()), rest.trim().to_string());
    }
    let Some(caps) = LEADING_LABEL_RE.captures(raw) else {
        return (None, raw.to_string());
    };

    let lbl = if let Some(l) = caps.name("lbl") {
        Some(normalize_label_token(l.as_str()))
    } else if let Some(n) = caps.name("ocr_num") {
        Some(normalize_ocr_digits(n.as_str()).unwrap_or_else(|| n.as_str().to_string()))
    } else {
        caps.name("num").map(|n| normalize_num_token(n.as_str()))
    };
    let rest = LEADING_LABEL_RE.replace(raw, "").trim().to_string();
    (lbl, rest)
}

pub(crate) fn is_quoted_text_venue(quoted: &str, pre_text: &str) -> bool {
    let pre_clean = pre_text
        .trim_end_matches([' ', ',', ':', ';', '"', '“', '”', '\'', '‘', '’'])
        .trim();
    let lower_pre = pre_clean.to_lowercase();
    if lower_pre.ends_with(" in") || lower_pre == "in" || lower_pre.ends_with(",in") {
        return true;
    }
    let lower_q = quoted.trim().to_lowercase();
    lower_q.starts_with("proceedings")
        || lower_q.starts_with("proc.")
        || lower_q.starts_with("proc ")
        || lower_q.starts_with("conf.")
        || lower_q.starts_with("conf ")
        || lower_q.starts_with("symp.")
        || lower_q.starts_with("symp ")
        || lower_q.starts_with("symposium")
}

fn split_authors_and_title_from_pre(pre: &str) -> (Option<String>, Option<String>) {
    let chunks = split_sentence_chunks(pre);
    if chunks.len() >= 2 {
        let authors = clean_author_field(chunks[0]);
        let title = clean_field(&chunks[1..].join(". "));
        (authors, Some(title))
    } else {
        let (authors, rest) = split_authors_from_rest(pre);
        let title = clean_field(&rest);
        (authors, if title.is_empty() { None } else { Some(title) })
    }
}

pub(crate) fn is_interior_quoted_title(pre_text: &str, post_text: &str) -> bool {
    static PRE_TITLE_INTERIOR_RE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"(?i)\b(?:of|the|with|for|in|on|about|a|an|concept|problems?|analysis|methods?)\s*$",
        )
        .unwrap()
    });
    if PRE_TITLE_INTERIOR_RE.is_match(pre_text.trim_end()) {
        return true;
    }
    let post_trimmed = post_text.trim_start();
    post_trimmed.starts_with(|c: char| c.is_ascii_lowercase())
}

fn extract_author_title_venue(
    text: &str,
    _year: Option<&str>,
) -> (Option<String>, Option<String>, Option<String>) {
    if let Some(caps) = QUOTED_TITLE_RE.captures(text)
        && let Some(full) = caps.get(0)
        && let Some(title_match) = caps.name("title").or_else(|| caps.name("title2"))
    {
        let quoted = title_match.as_str();
        let pre_text = &text[..full.start()];
        let post_text = &text[full.end()..];

        if is_interior_quoted_title(pre_text, post_text) {
            let unquoted = format!("{}{}{}", pre_text, quoted, post_text);
            return extract_author_title_venue(&unquoted, _year);
        }

        if is_quoted_text_venue(quoted, pre_text) {
            let pre_clean = pre_text
                .trim_end_matches([' ', ',', ':', ';', '"', '“', '”', '\'', '‘', '’'])
                .trim();
            let pre_no_in = if pre_clean.to_lowercase().ends_with("in")
                && pre_clean.len() >= 2
                && pre_clean.is_char_boundary(pre_clean.len() - 2)
            {
                pre_clean[..pre_clean.len() - 2]
                    .trim_end_matches([' ', ',', ':', ';'])
                    .trim()
            } else {
                pre_clean
            };
            let (authors, title) = split_authors_and_title_from_pre(pre_no_in);
            let mut venue_str = quoted.to_string();
            let post = clean_venue_field(post_text);
            if let Some(p) = post {
                venue_str.push_str(", ");
                venue_str.push_str(&p);
            }
            return (authors, title, clean_venue_field(&venue_str));
        }

        let title = clean_field(quoted);
        let authors = clean_author_field(pre_text);
        let venue = clean_venue_field(post_text);
        return (authors, Some(title), venue);
    }

    if let Some(mat) = YEAR_PAREN_RE
        .find(text)
        .or_else(|| FORTHCOMING_PAREN_RE.find(text))
    {
        let authors_raw = &text[..mat.start()];
        let after_year = &text[mat.end()..];
        let authors = clean_author_field(authors_raw);

        let (title, venue) = split_title_venue(after_year);
        if title.is_some() {
            return (authors, title, venue);
        }
    }

    let chunks = split_sentence_chunks(text);
    if chunks.len() >= 3 {
        let authors = clean_author_field(chunks[0]);
        let title = clean_field(chunks[1]);
        let venue = clean_venue_field(&chunks[2..].join(". "));
        (authors, Some(title), venue)
    } else if chunks.len() == 2 {
        let authors = clean_author_field(chunks[0]);
        let title = clean_field(chunks[1]);
        (authors, Some(title), None)
    } else {
        let (authors, rest) = split_authors_from_rest(text);
        if authors.is_some() {
            let (title, venue) = split_title_and_venue_math(&rest);
            (authors, title, venue)
        } else {
            (None, Some(clean_field(text)), None)
        }
    }
}

pub(crate) fn split_sentence_chunks(text: &str) -> Vec<&str> {
    let mut chunks = Vec::new();
    let mut last_idx = 0;
    let chars: Vec<(usize, char)> = text.char_indices().collect();

    for i in 0..chars.len() {
        let c = chars[i].1;
        if (c == '?' || c == '!')
            && i + 1 < chars.len()
            && chars[i + 1].1.is_whitespace()
            && last_idx < chars[i].0
        {
            chunks.push(text[last_idx..chars[i].0 + c.len_utf8()].trim());
            last_idx = chars[i].0 + c.len_utf8();
            continue;
        }
        if c == '.' && i + 1 < chars.len() && chars[i + 1].1.is_whitespace() {
            let prefix = &text[last_idx..chars[i].0];
            if is_abbreviation_or_initial(prefix) {
                // "et al. Title": the period after "al" ends the author
                // list when a capitalized title follows, but not before
                // a parenthesized year ("et al. (2017) ...").
                let last_word = prefix
                    .split_whitespace()
                    .next_back()
                    .unwrap_or("")
                    .trim_matches(|ch: char| ch == '(' || ch == '[' || ch == '"' || ch == '\'')
                    .to_lowercase();
                let next_upper = chars[i + 1..]
                    .iter()
                    .find(|&&(_, ch)| !ch.is_whitespace())
                    .is_some_and(|&(_, ch)| ch.is_uppercase());
                if !(last_word == "al" && next_upper) {
                    continue;
                }
            }
            chunks.push(prefix.trim());
            last_idx = chars[i].0 + 1;
        }
    }

    if last_idx < text.len() {
        let remaining = text[last_idx..].trim();
        if !remaining.is_empty() {
            chunks.push(remaining);
        }
    }

    chunks
}

pub(crate) fn is_abbreviation_or_initial(prefix: &str) -> bool {
    let raw_last = prefix.split_whitespace().last().unwrap_or("");
    let last_word = raw_last.trim_matches(|c: char| c == '(' || c == '[' || c == '"' || c == '\'');
    let lower = last_word.to_lowercase();
    if matches!(
        lower.as_str(),
        "al" | "et"
            | "e.g"
            | "i.e"
            | "vol"
            | "no"
            | "eds"
            | "ed"
            | "jr"
            | "sr"
            | "univ"
            | "dept"
            | "rep"
            | "trans"
            | "proc"
            | "j"
            | "sci"
            | "sct"
    ) {
        return true;
    }
    let dot_parts: Vec<&str> = last_word.split('.').filter(|s| !s.is_empty()).collect();
    if !dot_parts.is_empty()
        && dot_parts.iter().all(|p| {
            p.split('-').all(|sub| {
                !sub.is_empty() && sub.len() <= 2 && sub.chars().all(|c| c.is_alphanumeric())
            })
        })
    {
        return true;
    }
    false
}

#[cfg(test)]
#[path = "refs_parser_core_tests.rs"]
mod core_tests;

#[cfg(test)]
#[path = "refs_parser_authors_tests.rs"]
mod authors_tests;

#[cfg(test)]
#[path = "refs_parser_venues_tests.rs"]
mod venues_tests;

#[cfg(test)]
#[path = "refs_parser_corpus_tests.rs"]
mod corpus_tests;

#[cfg(test)]
#[path = "refs_parser_adversarial_tests.rs"]
mod adversarial_tests;
