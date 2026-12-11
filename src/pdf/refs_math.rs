use crate::pdf_refs_parser::{
    VENUE_ANCHORS, YEAR_ANY_RE, YEAR_PAREN_RE, clean_field, clean_field_opt, clean_venue_field,
    is_abbreviation_or_initial, is_interior_quoted_title, is_publisher_or_city_anchor,
    is_quoted_text_venue, split_authors_from_rest, split_sentence_chunks,
};
use regex::Regex;
use std::sync::LazyLock;

static COMMA_PAGES_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?:,\s*|\s+)(?:(?:pp\.?|pages|p\.)\s*)?(?P<pages>\d{1,5}(?:\s*[-–—]\s*\d{1,5})?)\s*$",
    )
    .unwrap()
});

static VOLUME_BEFORE_YEAR_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?:,\s*|\s+)(?:vol\.?\s*)?(?P<vol>\d+(?:\s*,\s*\d+|\s*\(\d+\))?|[A-Za-z0-9$]+)\s*$",
    )
    .unwrap()
});

static YEAR_COMMA_TAIL_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?:,\s*|\s+)(?P<year>(?:18|19|20)\d{2})[a-zA-Z]?\s*\.?$").unwrap()
});

static YEAR_COMMA_ANYWHERE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?:,\s*|\s+)(?P<year>(?:18|19|20)\d{2})[a-zA-Z]?(?:,\s*|\s*\.?$)").unwrap()
});

static QUOTED_TITLE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"["“'‘~](?P<title>[^"”'’~]{5,})["”'’]"#).unwrap());

static EDITION_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^\s*\d+(?:st|nd|rd|th|[a-z])?\s+ed(?:\.|\b|ition)").unwrap());

static FORTHCOMING_TAIL_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:,\s*|\s+)(?:\((?:to appear|in press|forthcoming)\)|to appear|in press|forthcoming)\s*\.?$").unwrap()
});

pub type MathCitationParts = (
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
);

type MathYearExtraction<'a> = (&'a str, Option<String>, Option<String>, Option<String>);
type MathPrefixComponents<'a> = (
    Option<String>,
    Option<String>,
    Option<String>,
    std::borrow::Cow<'a, str>,
);

pub fn split_quoted_title_or_venue(trimmed: &str) -> Option<(Option<String>, Option<String>)> {
    let caps = QUOTED_TITLE_RE.captures(trimmed)?;
    // INVARIANT: full match 0 is guaranteed by captures
    let full = caps.get(0)?;
    let title_match = caps.name("title").or_else(|| caps.name("title2"))?;
    let quoted = title_match.as_str();
    let pre_text = &trimmed[..full.start()];
    let post_text = &trimmed[full.end()..];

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
        let title = clean_field_opt(pre_no_in);
        let mut venue_str = quoted.to_string();
        let post = clean_venue_field(post_text);
        if let Some(p) = post {
            venue_str.push_str(", ");
            venue_str.push_str(&p);
        }
        return Some((title, clean_venue_field(&venue_str)));
    }

    let title = clean_field(quoted);
    let post = clean_venue_field(post_text);
    Some((Some(title), post))
}

fn split_at_dot_before_anchor(text: &str) -> Option<(&str, &str)> {
    let dot_indices: Vec<usize> = text
        .char_indices()
        .filter(|&(_, c)| c == '.')
        .map(|(idx, _)| idx)
        .collect();

    for &dot_idx in dot_indices.iter().rev() {
        let after_dot = text[dot_idx + 1..].trim();
        let before_dot = text[..dot_idx].trim();
        if before_dot.is_empty() || after_dot.is_empty() {
            continue;
        }
        if is_abbreviation_or_initial(before_dot) {
            continue;
        }
        let after_lower = after_dot.to_lowercase();
        if is_publisher_or_city_anchor(&after_lower)
            || VENUE_ANCHORS.iter().any(|a| after_lower.contains(a))
        {
            return Some((before_dot, after_dot));
        }
    }
    None
}

fn split_at_last_sentence_dot(text: &str) -> Option<(&str, &str)> {
    for (dot_idx, _) in text.char_indices().filter(|&(_, c)| c == '.').rev() {
        let after_dot = text[dot_idx + 1..].trim();
        let before_dot = text[..dot_idx].trim();
        if before_dot.len() < 10 || after_dot.is_empty() {
            continue;
        }
        if is_abbreviation_or_initial(before_dot) {
            continue;
        }
        if after_dot.starts_with(|c: char| c.is_uppercase()) {
            return Some((before_dot, after_dot));
        }
    }
    None
}

fn post_process_split_math(title_raw: &str, venue_raw: &str) -> (Option<String>, Option<String>) {
    if let Some((clean_title, pub_city)) = split_at_dot_before_anchor(title_raw) {
        let venue = if venue_raw.trim().is_empty() {
            pub_city.to_string()
        } else {
            format!("{pub_city}, {venue_raw}")
        };
        return (clean_field_opt(clean_title), clean_venue_field(&venue));
    }
    // The venue candidate carries no words at all (just a year or page
    // range), so the real venue must be the final sentence of the title
    // chunk: "Geometric approximation algorithms. Mathematical Surveys, 2011".
    let venue_has_no_words = !venue_raw.chars().any(|c| c.is_alphabetic());
    if venue_has_no_words
        && let Some((clean_title, pub_city)) = split_at_last_sentence_dot(title_raw)
    {
        let venue = format!("{pub_city}, {venue_raw}");
        return (clean_field_opt(clean_title), clean_venue_field(&venue));
    }
    (clean_field_opt(title_raw), clean_venue_field(venue_raw))
}

pub fn split_comma_chunks_math(chunks: &[&str]) -> (Option<String>, Option<String>) {
    for i in (1..chunks.len()).rev() {
        let candidate_venue = chunks[i..].join(", ");
        let candidate_lower = candidate_venue.to_lowercase();
        if VENUE_ANCHORS.iter().any(|a| candidate_lower.starts_with(a)) {
            let title = chunks[..i].join(", ");
            return post_process_split_math(&title, &candidate_venue);
        }
    }

    for i in (1..chunks.len()).rev() {
        let candidate_venue = chunks[i..].join(", ");
        let candidate_lower = candidate_venue.to_lowercase();
        if VENUE_ANCHORS.iter().any(|a| candidate_lower.contains(a)) {
            let title = chunks[..i].join(", ");
            return post_process_split_math(&title, &candidate_venue);
        }
    }

    for i in 1..chunks.len() {
        let chunk_clean = chunks[i].trim().trim_start_matches('.').trim();
        let chunk_lower = chunk_clean.to_lowercase();
        let is_anchor = is_publisher_or_city_anchor(&chunk_lower) || EDITION_RE.is_match(chunks[i]);
        if is_anchor {
            let title = chunks[..i].join(", ");
            let mut venue_parts = Vec::with_capacity(chunks.len() - i);
            venue_parts.push(chunk_clean);
            for c in &chunks[i + 1..] {
                venue_parts.push(c.trim());
            }
            let venue = venue_parts.join(", ");
            return post_process_split_math(&title, &venue);
        }
    }

    let title = chunks[..chunks.len() - 1].join(", ");
    let venue = chunks[chunks.len() - 1].to_string();
    post_process_split_math(&title, &venue)
}

pub fn split_title_and_venue_math(text: &str) -> (Option<String>, Option<String>) {
    let trimmed = text.trim().trim_end_matches('.').trim();
    if let Some(caps) = QUOTED_TITLE_RE.captures(trimmed) {
        // INVARIANT: full match 0 is guaranteed by captures
        if let Some(full) = caps.get(0) {
            let pre_text = &trimmed[..full.start()];
            let post_text = &trimmed[full.end()..];
            if is_interior_quoted_title(pre_text, post_text)
                && let Some(title_match) = caps.name("title").or_else(|| caps.name("title2"))
            {
                let quoted = title_match.as_str();
                let unquoted = format!("{}{}{}", pre_text, quoted, post_text);
                return split_title_and_venue_math(&unquoted);
            }
        }
    }
    if let Some(res) = split_quoted_title_or_venue(trimmed) {
        return res;
    }

    if let Some(paren_pos) = trimmed.find('(') {
        let inside = &trimmed[paren_pos + 1..];
        let inside_lower = inside.to_lowercase();
        if is_publisher_or_city_anchor(&inside_lower)
            || VENUE_ANCHORS.iter().any(|a| inside_lower.contains(a))
            || YEAR_ANY_RE.is_match(inside)
        {
            let title = trimmed[..paren_pos].trim();
            let venue = trimmed[paren_pos..].trim();
            if !title.is_empty() {
                return (clean_field_opt(title), clean_venue_field(venue));
            }
        }
    }

    let chunks: Vec<&str> = trimmed.split(',').map(|s| s.trim()).collect();
    if chunks.len() >= 2 {
        return split_comma_chunks_math(&chunks);
    }

    let dot_chunks = split_sentence_chunks(trimmed);
    if dot_chunks.len() >= 2 {
        for i in 1..dot_chunks.len() {
            let candidate_venue = dot_chunks[i..].join(". ");
            let candidate_lower = candidate_venue.to_lowercase();
            if VENUE_ANCHORS.iter().any(|a| candidate_lower.contains(a))
                || is_publisher_or_city_anchor(&candidate_lower)
            {
                let title = dot_chunks[..i].join(". ");
                return (clean_field_opt(&title), clean_venue_field(&candidate_venue));
            }
        }
        // No anchor matched (e.g. "Mathematical Surveys", "Discrete
        // Mathematics" after the year was stripped): the final sentence
        // chunk is the venue.
        let last = dot_chunks[dot_chunks.len() - 1];
        if last.chars().next().is_some_and(|c| c.is_uppercase()) {
            let title = dot_chunks[..dot_chunks.len() - 1].join(". ");
            return (clean_field_opt(&title), clean_venue_field(last));
        }
    }

    (clean_field_opt(trimmed), None)
}

fn extract_parenthesized_math_year(
    prefix: &str,
    has_terminal_pages: bool,
) -> Option<MathYearExtraction<'_>> {
    let caps = YEAR_PAREN_RE.captures(prefix)?;
    // INVARIANT: match 0 is guaranteed by captures
    let mat = caps.get(0)?;
    let after_year = prefix[mat.end()..].trim();
    if after_year.chars().any(|c| c.is_alphabetic()) {
        return None;
    }

    let year = caps.name("year").map(|m| m.as_str().to_string());
    let before_year = prefix[..mat.start()].trim();
    let (pages, before_pages) = if has_terminal_pages {
        (None, before_year)
    } else {
        if let Some(c) = COMMA_PAGES_RE.captures(before_year) {
            let p = c.name("pages").map(|m| m.as_str().to_string());
            let start = c.get(0)?.start();
            (p, before_year[..start].trim())
        } else {
            (None, before_year)
        }
    };

    let (volume, rem_prefix) = if let Some(vol_caps) = VOLUME_BEFORE_YEAR_RE.captures(before_pages)
    {
        let vol_str = vol_caps.name("vol")?.as_str();
        if vol_str.chars().any(|c| c.is_ascii_digit()) || vol_str == "$" {
            let start = vol_caps.get(0)?.start();
            (Some(vol_str.to_string()), before_pages[..start].trim())
        } else {
            (None, before_pages)
        }
    } else {
        (None, before_pages)
    };

    Some((rem_prefix, year, volume, pages))
}

fn extract_math_prefix_components<'a>(
    prefix: &'a str,
    has_terminal_pages: bool,
) -> Option<MathPrefixComponents<'a>> {
    let (mut year, volume, pages, prefix, reconstructed_prefix) =
        if let Some((rem, y, v, p)) = extract_parenthesized_math_year(prefix, has_terminal_pages) {
            (y, v, p, rem, None)
        } else if let Some(caps) = YEAR_COMMA_TAIL_RE.captures(prefix) {
            let y = caps.name("year").map(|m| m.as_str().to_string());
            let start = caps.get(0)?.start();
            let rem = prefix[..start].trim();
            (y, None, None, rem, None)
        } else if let Some(caps) = YEAR_COMMA_ANYWHERE_RE.captures(prefix) {
            let y = caps.name("year").map(|m| m.as_str().to_string());
            let m = caps.get(0)?;
            let mut rec = prefix[..m.start()].trim_end().to_string();
            let post = prefix[m.end()..].trim_start();
            if !rec.is_empty() && !post.is_empty() && !rec.ends_with(',') {
                rec.push_str(", ");
            }
            rec.push_str(post);
            (y, None, None, prefix, Some(rec))
        } else {
            (None, None, None, prefix, None)
        };

    if year.is_none()
        && let Some(caps) = YEAR_ANY_RE.captures(prefix)
    {
        year = caps.name("year").map(|m| m.as_str().to_string());
    }

    let eff: std::borrow::Cow<'a, str> = if year.is_none() {
        {
            let mat = FORTHCOMING_TAIL_RE.find(prefix)?;
            std::borrow::Cow::Borrowed(prefix[..mat.start()].trim().trim_end_matches(',').trim())
        }
    } else if let Some(rec) = reconstructed_prefix {
        std::borrow::Cow::Owned(rec)
    } else {
        std::borrow::Cow::Borrowed(prefix)
    };

    Some((year, volume, pages, eff))
}

pub fn try_parse_math_citation(text: &str, has_terminal_pages: bool) -> Option<MathCitationParts> {
    static IN_COLON_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i),\s+in:\s+").unwrap());
    let prefix = text.trim();
    if let Some(mat) = YEAR_PAREN_RE.find(prefix) {
        let after_year = prefix[mat.end()..].trim();
        if after_year.chars().any(|c| c.is_alphabetic()) {
            return None;
        }
    }

    let (year, volume, pages, eff_prefix) =
        extract_math_prefix_components(prefix, has_terminal_pages)?;

    if let Some(mat) = IN_COLON_RE.find(&eff_prefix) {
        let before_in = &eff_prefix[..mat.start()];
        let in_venue = eff_prefix[mat.end()..].trim();
        let (authors, rest) = split_authors_from_rest(before_in);
        let title = clean_field_opt(&rest);
        let venue = clean_venue_field(in_venue);
        return Some((authors, title, venue, volume, year, pages));
    }

    let (authors, rest) = split_authors_from_rest(&eff_prefix);
    let (title, venue) = split_title_and_venue_math(&rest);

    if authors.is_none()
        || title
            .as_ref()
            .is_none_or(|t| t.starts_with("and ") || t.starts_with("& "))
    {
        return None;
    }

    Some((authors, title, venue, volume, year, pages))
}
