use crate::pdf_refs_parser::{
    clean_author_field, is_publisher_or_city_anchor, split_sentence_chunks,
};
use regex::Regex;
use std::sync::LazyLock;

static CONJUNCTION_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\s+(?:and|&)\s+").unwrap());

static COLON_AUTHOR_BLACKLIST_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(?:https?|doi|vol|no|pp|pages|in|journal|proc|conf|note|proof|theorem|lemma|case|example|remark|translated|reprinted|column|guide|survey|overview|theory|complexity|algorithm|optimization|programming|methods|problem|problems|models|networks|decomposition|experiments|notes|structure|structures|perspective|search|searching|trees|intractability)\b").unwrap()
});

static SEMICOLON_GUARD_SUFFIX_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^\s*(?:vols?\.?|volume|part|bd\.?|band|tome|fasc\.?|reprinted(?:\s+by|\s+in|\s+from)?|reprint|reissued|nachdruck|translated(?:\s+by|\s+[A-Z]\.?)?|übersetzt|traduit|\d{4}\b|pp\.?\s*\d|\d+(?:st|nd|rd|th)?\s+ed(?:ition|\.|\b))\b").unwrap()
});

static SEMICOLON_GUARD_PREFIX_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\b(?:vols?\.?|volume|part|bd\.?|band|tome)\s*(?:[IVXLCDM]+|\d+)(?:,\s*\d{4})?\s*$",
    )
    .unwrap()
});

pub fn is_likely_author_name(s: &str) -> bool {
    let clean = s
        .trim_start_matches(|c: char| c.is_whitespace() || c == '&')
        .trim_start_matches("and ")
        .trim_start_matches("AND ")
        .trim();
    if clean.contains('"')
        || clean.contains('“')
        || clean.contains('”')
        || clean.contains(':')
        || clean.contains('(')
        || clean.contains(')')
    {
        return false;
    }
    let words: Vec<&str> = clean.split_whitespace().collect();
    if words.is_empty() || words.len() > 4 {
        return false;
    }
    let lower_first = words[0].to_lowercase();
    let is_initial_a = words[0] == "A"
        && words.len() >= 2
        && words[1]
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_uppercase());
    if !is_initial_a
        && matches!(
            lower_first.as_str(),
            "the" | "on" | "a" | "an" | "in" | "vol" | "no"
        )
    {
        return false;
    }
    words.iter().any(|w| {
        let clean_w = w.trim_matches('.');
        let is_dotless_initial = (clean_w.len() == 1
            && clean_w.chars().all(|c| c.is_ascii_uppercase()))
            || (clean_w.len() == 2
                && clean_w.chars().all(|c| c.is_ascii_uppercase())
                && !matches!(
                    clean_w.to_lowercase().as_str(),
                    "in" | "on"
                        | "of"
                        | "at"
                        | "to"
                        | "by"
                        | "or"
                        | "is"
                        | "it"
                        | "as"
                        | "an"
                        | "no"
                ));
        is_dotless_initial
            || (w.contains('.')
                && clean_w.len() <= 3
                && clean_w.chars().any(|c| c.is_ascii_uppercase()))
            || matches!(
                clean_w.to_ascii_lowercase().as_str(),
                "de" | "van" | "von" | "der" | "den"
            )
    })
}

pub fn is_initials_token(s: &str) -> bool {
    let trimmed = s.trim();
    if trimmed.is_empty() || trimmed.len() > 8 {
        return false;
    }
    let words: Vec<&str> = trimmed.split_whitespace().collect();
    if words.is_empty() || words.len() > 4 {
        return false;
    }
    words.iter().all(|w| {
        let clean = w.trim_matches('.');
        clean.len() <= 5 && clean.chars().all(|c| c.is_alphabetic() || c == '.')
    })
}

pub fn is_surname_initials(surname: &str, initials: &str) -> bool {
    let clean_surname = surname
        .trim_start_matches(|c: char| c.is_whitespace() || c == '&')
        .trim_start_matches("and ")
        .trim_start_matches("AND ")
        .trim();
    let s_words: Vec<&str> = clean_surname.split_whitespace().collect();
    if s_words.is_empty() || s_words.len() > 3 {
        return false;
    }
    let lower_first = s_words[0].to_lowercase();
    if matches!(
        lower_first.as_str(),
        "the" | "on" | "a" | "an" | "in" | "vol" | "no"
    ) {
        return false;
    }
    is_initials_token(initials)
}

pub fn split_leading_initials(s: &str) -> Option<(String, String)> {
    let words: Vec<&str> = s.split_whitespace().collect();
    if words.is_empty() {
        return None;
    }
    let mut initial_words = Vec::new();
    let mut idx = 0;
    while idx < words.len() && idx < 3 {
        let w = words[idx];
        let clean = w.trim_matches('.');
        let is_init = (clean.len() == 1
            && clean.chars().next().is_some_and(|c| c.is_ascii_uppercase()))
            || (w.contains('.')
                && clean.len() <= 6
                && clean
                    .chars()
                    .all(|c| c == '.' || c == '-' || c.is_ascii_uppercase()));
        if !is_init {
            break;
        }
        if (clean == "A" || clean == "An") && !w.contains('.') {
            break;
        }
        if idx + 1 < words.len() {
            let next_w = words[idx + 1];
            let is_next_lower = next_w
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_lowercase());
            let starts_with_vowel = matches!(
                next_w.chars().next().map(|c| c.to_ascii_lowercase()),
                Some('a' | 'e' | 'i' | 'o' | 'u')
            );
            if (clean == "A" || clean == "An")
                && (is_next_lower || !starts_with_vowel && initial_words.len() >= 2)
            {
                break;
            }
        }
        initial_words.push(w);
        idx += 1;
        if w.ends_with('.')
            && idx < words.len()
            && !words[idx].contains('.')
            && words[idx].len() > 1
        {
            break;
        }
    }
    if initial_words.is_empty() {
        return None;
    }
    let initials_str = initial_words.join(" ");
    let rest_str = words[idx..].join(" ");
    Some((initials_str, rest_str))
}

fn is_all_caps_conjunction_author(before: &str, tail: &str) -> bool {
    let clean_tail = tail.trim_matches(|c: char| !c.is_alphabetic());
    if clean_tail.len() < 2 || clean_tail.len() > 15 {
        return false;
    }
    if !clean_tail.chars().all(|c| c.is_ascii_uppercase()) {
        return false;
    }
    let lower = clean_tail.to_lowercase();
    if matches!(
        lower.as_str(),
        "the" | "a" | "an" | "on" | "in" | "vol" | "no" | "for" | "with" | "part"
    ) {
        return false;
    }
    before.split_whitespace().any(|w| {
        let cw = w.trim_matches(|c: char| !c.is_alphabetic());
        cw.len() >= 3 && cw.chars().all(|c| c.is_ascii_uppercase())
    })
}

pub fn split_authors_by_conjunction(text: &str) -> Option<(String, String)> {
    for mat in CONJUNCTION_RE.find_iter(text) {
        let after_and = &text[mat.end()..];
        if let Some(comma_offset) = after_and.find(',') {
            let candidate_author_tail = after_and[..comma_offset].trim();
            let is_author = is_likely_author_name(candidate_author_tail)
                || is_all_caps_conjunction_author(&text[..mat.start()], candidate_author_tail);
            if is_author {
                let split_idx = mat.end() + comma_offset;
                let mut authors = text[..split_idx].trim().to_string();
                let mut rest = text[split_idx + 1..].trim();
                let lower_rest = rest.to_lowercase();
                if lower_rest.starts_with("jr.")
                    || lower_rest.starts_with("jr,")
                    || lower_rest.starts_with("sr.")
                    || lower_rest.starts_with("sr,")
                {
                    let comma_pos = rest.find(',').unwrap_or(rest.len());
                    authors.push_str(", ");
                    authors.push_str(rest[..comma_pos].trim());
                    rest = if comma_pos < rest.len() {
                        rest[comma_pos + 1..].trim()
                    } else {
                        ""
                    };
                }
                if let Some((inits, rest_of_chunk)) = split_leading_initials(rest) {
                    let full_authors = format!("{}, {}", authors, inits);
                    let clean_rest = rest_of_chunk.trim_start_matches([',', ' ']).trim();
                    if !full_authors.is_empty() && !clean_rest.is_empty() {
                        return Some((full_authors, clean_rest.to_string()));
                    }
                }
                if !authors.is_empty() && !rest.is_empty() {
                    return Some((authors, rest.to_string()));
                }
            }
        }
        if let Some(dot_offset) = after_and.find(". ") {
            let candidate_author_tail = after_and[..dot_offset].trim();
            if is_all_caps_conjunction_author(&text[..mat.start()], candidate_author_tail) {
                let split_idx = mat.end() + dot_offset;
                let authors = text[..split_idx].trim();
                let rest = text[split_idx + 1..].trim();
                if !authors.is_empty() && !rest.is_empty() {
                    return Some((authors.to_string(), rest.to_string()));
                }
            }
        }
    }
    None
}

pub fn split_authors_by_colon(text: &str) -> Option<(String, String)> {
    split_authors_by_delimiter(text)
}

pub fn split_authors_by_delimiter(text: &str) -> Option<(String, String)> {
    let mut candidates = Vec::new();
    for delim in [": ", "; "] {
        let mut search_from = 0;
        while let Some(rel_idx) = text[search_from..].find(delim) {
            let idx = search_from + rel_idx;
            candidates.push((idx, delim));
            search_from = idx + delim.len();
        }
    }
    if candidates.is_empty() {
        return None;
    }
    candidates.sort_by_key(|&(idx, _)| idx);

    for &(idx, delim) in &candidates {
        let prefix = text[..idx].trim();
        let suffix = text[idx + delim.len()..].trim();
        if delim == "; "
            && (SEMICOLON_GUARD_SUFFIX_RE.is_match(suffix)
                || SEMICOLON_GUARD_PREFIX_RE.is_match(prefix))
        {
            continue;
        }
        if is_valid_author_prefix(prefix) && is_valid_title_suffix(suffix) {
            if let Some(next_semi) = suffix.find("; ") {
                let intermediate = suffix[..next_semi].trim();
                if is_likely_author_name(intermediate) || is_initials_token(intermediate) {
                    continue;
                }
            }
            let authors = clean_author_field(prefix)?;
            return Some((authors, suffix.to_string()));
        }
    }
    None
}

pub fn is_valid_author_prefix(prefix: &str) -> bool {
    if prefix.len() < 3 || prefix.len() > 100 {
        return false;
    }
    if !prefix.starts_with(|c: char| c.is_ascii_uppercase()) {
        return false;
    }
    if COLON_AUTHOR_BLACKLIST_RE.is_match(prefix) {
        return false;
    }
    let lower = prefix.to_lowercase();
    if lower.starts_with("the ") || lower.starts_with("on ") {
        return false;
    }
    if is_publisher_or_city_anchor(prefix) {
        return false;
    }
    let dot_chunks = split_sentence_chunks(prefix);
    if dot_chunks.len() >= 2 {
        return false;
    }
    true
}

pub fn is_valid_title_suffix(suffix: &str) -> bool {
    if suffix.len() < 10 {
        return false;
    }
    let first_suffix_char = match suffix.chars().next() {
        Some(c) => c,
        None => return false,
    };
    first_suffix_char.is_alphabetic() || matches!(first_suffix_char, '"' | '\'' | '“' | '‘' | '~')
}

fn try_parse_author_chunk_with_initials(
    chunks: &[&str],
    i: usize,
    author_chunks: &mut Vec<String>,
) -> Option<(usize, Option<(String, String)>)> {
    let clean_surname = chunks[i]
        .trim_start_matches(|c: char| c.is_whitespace() || c == '&')
        .trim_start_matches("and ")
        .trim_start_matches("AND ")
        .trim();
    let s_words: Vec<&str> = clean_surname.split_whitespace().collect();
    if s_words.is_empty() || s_words.len() > 3 {
        return None;
    }
    let lower_first = s_words[0].to_lowercase();
    if matches!(
        lower_first.as_str(),
        "the" | "on" | "a" | "an" | "in" | "vol" | "no"
    ) {
        return None;
    }
    if let Some((inits, rest_of_chunk)) = split_leading_initials(chunks[i + 1]) {
        author_chunks.push(chunks[i].to_string());
        author_chunks.push(inits);
        let next_i = i + 2;
        let mut remaining_chunks = Vec::new();
        if !rest_of_chunk.is_empty() {
            remaining_chunks.push(rest_of_chunk);
        }
        remaining_chunks.extend(chunks[next_i..].iter().map(|s| s.to_string()));
        let authors = author_chunks.join(", ");
        let rest = remaining_chunks.join(", ");
        return Some((next_i, Some((authors, rest))));
    }
    None
}

pub fn split_authors_from_rest(text: &str) -> (Option<String>, String) {
    if let Some((authors, rest)) = split_authors_by_conjunction(text) {
        return (clean_author_field(&authors), rest);
    }
    if let Some((authors, rest)) = split_authors_by_colon(text) {
        return (clean_author_field(&authors), rest);
    }

    let chunks: Vec<&str> = text.split(',').map(|s| s.trim()).collect();
    if chunks.len() < 2 {
        return (None, text.to_string());
    }

    let mut author_chunks = Vec::new();
    let mut i = 0;
    while i < chunks.len() {
        let lower_chunk = chunks[i].to_lowercase();
        let is_et_al = lower_chunk.starts_with("et al") || lower_chunk.starts_with("et ai");
        if is_likely_author_name(chunks[i]) || is_et_al {
            author_chunks.push(chunks[i].to_string());
            i += 1;
            continue;
        }
        if i + 1 < chunks.len() && is_surname_initials(chunks[i], chunks[i + 1]) {
            author_chunks.push(chunks[i].to_string());
            author_chunks.push(chunks[i + 1].to_string());
            i += 2;
            continue;
        }
        if i + 1 < chunks.len()
            && let Some((_, Some((authors, rest)))) =
                try_parse_author_chunk_with_initials(&chunks, i, &mut author_chunks)
        {
            return (Some(authors), rest);
        }
        break;
    }
    if !author_chunks.is_empty() && i < chunks.len() {
        let authors = author_chunks.join(", ");
        let rest = chunks[i..].join(", ");
        return (Some(authors), rest);
    }

    (None, text.to_string())
}
