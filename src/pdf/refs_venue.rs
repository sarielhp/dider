//! Venue, pages and year splitting for the reference parser: the
//! regexes and helpers that split a raw venue string into bare venue
//! plus volume/pages, extract a trailing page range or a year, and
//! clean the individual fields recovered from a reference.

use super::refs_ocr_tables::repair_common_ocr_tokens;
use super::refs_parser::{ParsedReference, VENUE_ANCHORS, split_sentence_chunks};
use regex::Regex;
use std::sync::LazyLock;

pub(crate) static YEAR_PAREN_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\((?:(?:Jan(?:uary|\.)?|Feb(?:ruary|\.)?|Mar(?:ch|\.)?|Apr(?:il|\.)?|May|Jun(?:e|\.)?|Jul(?:y|\.)?|Aug(?:ust|\.)?|Sep(?:tember|\.)?|Oct(?:ober|\.)?|Nov(?:ember|\.)?|Dec(?:ember|\.)?|Spring|Summer|Fall|Autumn|Winter)\s+)?(?P<year>(?:18|19|20)\d{2})[a-zA-Z]?\)").unwrap()
});

static YEAR_TRAILING_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?:,|\.)\s*(?P<year>(?:18|19|20)\d{2})[a-zA-Z]?(?:\.|\s|$)").unwrap()
});

pub(crate) static YEAR_ANY_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\b(?P<year>(?:18|19|20)\d{2})[a-zA-Z]?\b").unwrap());

static TERMINAL_PAGES_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:,\s*|\s+)(?:(?:pp\.?|pages|p\.)\s*)?(?P<pages>\d{1,5}(?:\s*[-–—]\s*\d{1,5})?)\s*\.?$").unwrap()
});

static TERMINAL_BOOK_PAGES_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:,\s*|\s+)(?P<pages>\d{1,5})\s*(?:pp\.?|p\.)\s*\.?$").unwrap()
});

static VENUE_PAGES_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:,\s*)?\b(?:pp\.?|pages?|p\.)\s*(?P<a>\d{1,5})\s*[-–—]+\s*(?P<b>\d{1,5})")
        .unwrap()
});

static VENUE_SINGLE_PAGE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:,\s*)?\b(?:pp\.?|pages?|p\.)\s*(?P<a>\d{1,5})\b").unwrap()
});

static VENUE_COMMA_VOL_PAGES_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?:,\s*)(?P<vol>\d{1,4})\s*(?:\(\s*[0-9A-Za-z/–-]{1,8}\s*\))?\s*,\s*(?P<a>\d{1,5})\s*[-–—]+\s*(?P<b>\d{1,5})",
    )
    .unwrap()
});

static VENUE_TRAILING_RANGE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?:,\s*|\s+)(?P<a>\d{1,5})\s*[-–—]+\s*(?P<b>\d{1,5})(?:\s*,\s*(?:18|19|20)\d{2}[a-zA-Z]?)?\s*\.?$",
    )
    .unwrap()
});

static VENUE_FORTHCOMING_TAIL_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:^|,\s*|\s+)(?:to appear|in press|forthcoming)\s*\.?$").unwrap()
});

static VENUE_VOL_PAGES_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?:,\s*)?\b(?P<vol>\d{1,4})\s*(?:\(\s*[0-9A-Za-z/–-]{1,8}\s*\))?\s*:\s*(?P<a>\d{1,5})\s*[-–—]+\s*(?P<b>\d{1,5})",
    )
    .unwrap()
});

static VENUE_TRAILING_YEAR_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?:,\s*|\s+)(?:18|19|20)\d{2}[a-zA-Z]?\s*\.?$").unwrap());

static VENUE_LEADING_IN_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^in[:\s]+").unwrap());

/// Structured pieces recovered from a raw venue string.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct VenueParts {
    pub venue: Option<String>,
    pub volume: Option<String>,
    pub pages: Option<String>,
}

/// Splits `In Proc. Foo, 27(2):97–111, 1984` style venue strings into the bare
/// venue plus volume and pages, dropping a trailing year and a leading `In`.
fn is_year_like_number(s: &str) -> bool {
    s.len() == 4 && s.chars().all(|c| c.is_ascii_digit()) && matches!(&s[..2], "18" | "19" | "20")
}

pub(crate) fn split_venue_metadata(venue: &str) -> VenueParts {
    let mut parts = VenueParts::default();
    let mut s = VENUE_FORTHCOMING_TAIL_RE
        .replace(venue.trim(), "")
        .to_string();
    s = VENUE_LEADING_IN_RE.replace(s.trim(), "").to_string();

    if let Some(caps) = VENUE_PAGES_RE.captures(&s)
        && let Some(m) = caps.get(0)
    {
        parts.pages = Some(format!("{}-{}", &caps["a"], &caps["b"]));
        s.replace_range(m.range(), " ");
    } else if let Some(caps) = VENUE_COMMA_VOL_PAGES_RE.captures(&s)
        && !is_year_like_number(&caps["vol"])
        && let Some(m) = caps.get(0)
    {
        parts.volume = Some(caps["vol"].to_string());
        parts.pages = Some(format!("{}-{}", &caps["a"], &caps["b"]));
        s.replace_range(m.range(), " ");
    } else if let Some(caps) = VENUE_VOL_PAGES_RE.captures(&s)
        && let Some(m) = caps.get(0)
    {
        parts.volume = Some(caps["vol"].to_string());
        parts.pages = Some(format!("{}-{}", &caps["a"], &caps["b"]));
        s.replace_range(m.range(), " ");
    } else if let Some(caps) = VENUE_TRAILING_RANGE_RE.captures(&s)
        && let Some(m) = caps.get(0)
    {
        parts.pages = Some(format!("{}-{}", &caps["a"], &caps["b"]));
        s.replace_range(m.range(), " ");
    } else if let Some(caps) = VENUE_SINGLE_PAGE_RE.captures(&s)
        && let Some(m) = caps.get(0)
    {
        parts.pages = Some(caps["a"].to_string());
        s.replace_range(m.range(), " ");
    }

    for _ in 0..3 {
        let replaced = VENUE_TRAILING_YEAR_RE.replace(s.trim(), "").to_string();
        if replaced == s.trim() {
            break;
        }
        s = replaced;
    }
    let s = VENUE_FORTHCOMING_TAIL_RE.replace(s.trim(), "").to_string();
    let mut collapsed = s.split_whitespace().collect::<Vec<_>>().join(" ");
    while collapsed.contains(", ,") || collapsed.contains(",,") {
        collapsed = collapsed.replace(", ,", ",").replace(",,", ",");
    }
    let trimmed = collapsed.trim_end_matches([',', ';', ':', ' ']);
    parts.venue = clean_venue_field(trimmed);
    parts
}

pub(crate) fn finalize_venue(parsed: &mut ParsedReference) {
    let Some(venue) = parsed.venue.take() else {
        return;
    };
    let parts = split_venue_metadata(&venue);
    parsed.venue = parts.venue;
    if parsed.volume.is_none() {
        parsed.volume = parts.volume;
    }
    if parsed.pages.is_none() {
        parsed.pages = parts.pages;
    }
}

pub(crate) fn extract_year(text: &str) -> Option<String> {
    if let Some(caps) = YEAR_PAREN_RE.captures(text) {
        return caps.name("year").map(|m| m.as_str().to_string());
    }
    if let Some(caps) = YEAR_TRAILING_RE.captures(text) {
        return caps.name("year").map(|m| m.as_str().to_string());
    }
    if let Some(caps) = YEAR_ANY_RE.captures(text) {
        return caps.name("year").map(|m| m.as_str().to_string());
    }
    None
}

pub(crate) fn split_title_venue(rest: &str) -> (Option<String>, Option<String>) {
    let cleaned =
        rest.trim_start_matches(|c: char| c == '.' || c == ',' || c == ':' || c.is_whitespace());
    let chunks = split_sentence_chunks(cleaned);
    if chunks.is_empty() {
        (None, None)
    } else if chunks.len() == 1 {
        (Some(clean_field(chunks[0])), None)
    } else {
        // Multi-sentence titles ("Can it be faster? A lower bound. J. ACM"):
        // the venue starts at the first chunk that begins with a venue
        // anchor; everything before it is title.
        let split_at = (2..chunks.len()).find(|&i| {
            let lower = chunks[i].to_lowercase();
            VENUE_ANCHORS.iter().any(|a| lower.starts_with(a))
        });
        match split_at {
            Some(i) => {
                let mut title_joined = String::new();
                for (j, chunk) in chunks[..i].iter().enumerate() {
                    if j > 0 && !title_joined.ends_with(['?', '!']) {
                        title_joined.push_str(". ");
                    } else if j > 0 {
                        title_joined.push(' ');
                    }
                    title_joined.push_str(chunk);
                }
                let title = clean_field(&title_joined);
                let venue = clean_venue_field(&chunks[i..].join(". "));
                (Some(title), venue)
            }
            None => {
                let title = clean_field(chunks[0]);
                let venue = clean_venue_field(&chunks[1..].join(". "));
                (Some(title), venue)
            }
        }
    }
}

pub(crate) fn clean_field(s: &str) -> String {
    let t = s.trim();
    let stripped = t.trim_matches(|c: char| {
        c == '"'
            || c == '“'
            || c == '”'
            || c == '\''
            || c == '‘'
            || c == '’'
            || c == '.'
            || c == ','
            || c == '#'
            || c == '~'
            || c == ';'
            || c == ':'
    });
    stripped.trim().to_string()
}

pub(crate) fn clean_author_field(s: &str) -> Option<String> {
    let unglued = crate::matcher::Matcher::repair_glued_and(s);
    let repaired = repair_common_ocr_tokens(&unglued);
    let cleaned = clean_field(&repaired);
    if cleaned.is_empty() || cleaned.len() < 2 {
        None
    } else {
        Some(cleaned)
    }
}

pub(crate) fn clean_venue_field(s: &str) -> Option<String> {
    let mut cleaned = clean_field(s);
    if let Some(pos) = cleaned.find("https://") {
        cleaned = cleaned[..pos].trim().to_string();
    }
    if let Some(pos) = cleaned.find("http://") {
        cleaned = cleaned[..pos].trim().to_string();
    }
    if let Some(pos) = cleaned.find("doi:") {
        cleaned = cleaned[..pos].trim().to_string();
    }
    let cleaned = clean_field(&cleaned);
    if cleaned.is_empty() || cleaned.len() < 3 {
        None
    } else {
        Some(repair_common_ocr_tokens(&cleaned))
    }
}

pub(crate) fn clean_field_opt(s: &str) -> Option<String> {
    let cleaned = clean_field(s);
    if cleaned.is_empty() {
        None
    } else {
        Some(repair_common_ocr_tokens(&cleaned))
    }
}

pub(crate) fn extract_terminal_pages(text: &str) -> (Option<String>, String) {
    if let Some(caps) = TERMINAL_BOOK_PAGES_RE.captures(text)
        && let Some(pages_match) = caps.name("pages")
        && let Some(full_match) = caps.get(0)
    {
        let pages_str = pages_match.as_str().trim();
        let prefix = text[..full_match.start()].trim_end();
        return (
            Some(pages_str.to_string()),
            prefix.trim_end_matches(',').trim().to_string(),
        );
    }
    if let Some(caps) = TERMINAL_PAGES_RE.captures(text)
        && let Some(pages_match) = caps.name("pages")
        && let Some(full_match) = caps.get(0)
    {
        let pages_str = pages_match.as_str().trim();
        let prefix = text[..full_match.start()].trim_end();

        let lower_full = full_match.as_str().to_lowercase();
        let is_explicit_pp =
            lower_full.contains("pp") || lower_full.contains("pages") || lower_full.contains("p.");
        let is_lone_year = is_year_like_number(pages_str);

        if !is_lone_year || is_explicit_pp {
            let cleaned_pages = pages_str.replace(['–', '—'], "-");
            return (
                Some(cleaned_pages),
                prefix.trim_end_matches(',').trim().to_string(),
            );
        }
    }
    (None, text.to_string())
}
