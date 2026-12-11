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
        && words[1].chars().next().is_some_and(|c| c.is_uppercase());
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
        let n_chars = clean_w.chars().count();
        let is_dotless_initial = (n_chars == 1 && clean_w.chars().all(|c| c.is_uppercase()))
            || (n_chars == 2
                && clean_w.chars().all(|c| c.is_uppercase())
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
            || (w.contains('.') && n_chars <= 3 && clean_w.chars().any(|c| c.is_uppercase()))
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
        let is_init = (clean.chars().count() == 1
            && clean.chars().next().is_some_and(|c| c.is_uppercase()))
            || (w.contains('.')
                && clean.len() <= 6
                && clean
                    .chars()
                    .all(|c| c == '.' || c == '-' || c.is_uppercase()));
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

fn is_conjunction_surname_candidate(surname: &str) -> bool {
    let words: Vec<&str> = surname.split_whitespace().collect();
    if words.is_empty() || words.len() > 3 {
        return false;
    }
    let lower_first = words[0].to_lowercase();
    if matches!(
        lower_first.as_str(),
        "the" | "on" | "a" | "an" | "in" | "vol" | "no" | "and"
    ) {
        return false;
    }
    words.iter().all(|w| {
        let lower = w.to_lowercase();
        matches!(
            lower.as_str(),
            "de" | "van" | "von" | "der" | "den" | "ten" | "ter"
        ) || w.chars().next().is_some_and(|c| c.is_uppercase())
    }) && !surname.chars().any(|c| c.is_ascii_digit())
}

pub fn split_authors_by_conjunction(text: &str) -> Option<(String, String)> {
    for mat in CONJUNCTION_RE.find_iter(text) {
        let after_and = &text[mat.end()..];
        if let Some(comma_offset) = after_and.find(',') {
            let candidate_author_tail = after_and[..comma_offset].trim();
            // "Smith, J. & Jones, K. Title": the tail before the comma is a
            // bare surname; the initials (glued to the title) follow it.
            let after_comma = after_and[comma_offset + 1..].trim_start();
            let is_surname_initials = is_conjunction_surname_candidate(candidate_author_tail)
                && split_leading_initials(after_comma).is_some();
            let is_author = is_likely_author_name(candidate_author_tail)
                || is_surname_initials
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

fn starts_with_particle_surname(prefix: &str) -> bool {
    let mut words = prefix.split_whitespace();
    let Some(first) = words.next() else {
        return false;
    };
    if !matches!(
        first.to_lowercase().as_str(),
        "de" | "van" | "von" | "der" | "den" | "ten" | "ter"
    ) {
        return false;
    }
    words
        .next()
        .is_some_and(|w| w.chars().next().is_some_and(|c| c.is_uppercase()))
}

pub fn is_valid_author_prefix(prefix: &str) -> bool {
    if prefix.len() < 3 || prefix.len() > 100 {
        return false;
    }
    let starts_ok = prefix.chars().next().is_some_and(|c| c.is_uppercase())
        || starts_with_particle_surname(prefix);
    if !starts_ok {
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
    let Some(first_suffix_char) = suffix.chars().next() else {
        return false;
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

fn split_et_al_chunk(chunk: &str) -> Option<(String, String)> {
    let lower = chunk.to_lowercase();
    if !lower.starts_with("et al") && !lower.starts_with("et ai") && !lower.starts_with("etal") {
        return None;
    }
    if let Some(dot) = chunk.find('.') {
        let head = chunk[..=dot].trim().to_string();
        let rest = chunk[dot + 1..].trim().to_string();
        return Some((head, rest));
    }
    let words: Vec<&str> = chunk.split_whitespace().collect();
    let head_len = if lower.starts_with("etal") { 1 } else { 2 };
    let head_len = head_len.min(words.len());
    Some((words[..head_len].join(" "), words[head_len..].join(" ")))
}

fn is_dotless_initial_token(w: &str) -> bool {
    let dotted = w.ends_with('.');
    let clean = w.trim_end_matches('.');
    let chars: Vec<char> = clean.chars().collect();
    match chars.len() {
        1 => chars[0].is_uppercase() && (dotted || (chars[0] != 'A' && chars[0] != 'I')),
        2..=3 => chars.iter().all(|c| c.is_uppercase()),
        _ => false,
    }
}

fn is_surname_word_for_dotless(w: &str) -> bool {
    let lower = w.to_lowercase();
    if matches!(
        lower.as_str(),
        "de" | "van" | "von" | "der" | "den" | "ten" | "ter"
    ) {
        return true;
    }
    if matches!(
        lower.as_str(),
        "the" | "on" | "a" | "an" | "in" | "vol" | "no"
    ) {
        return false;
    }
    w.chars().count() >= 2
        && w.chars().next().is_some_and(|c| c.is_uppercase())
        && w.chars()
            .all(|c| c.is_alphabetic() || c == '-' || c == '\'')
}

fn split_surname_dotless_initials(text: &str) -> Option<(String, String)> {
    let words: Vec<&str> = text.split_whitespace().collect();
    if words.len() < 4 {
        return None;
    }
    let mut initials_start: Option<usize> = None;
    let mut rest_start: Option<usize> = None;
    for (idx, w) in words.iter().enumerate() {
        if w.contains(',') {
            return None;
        }
        if is_dotless_initial_token(w) {
            if initials_start.is_none() {
                if idx == 0 || idx > 3 {
                    return None;
                }
                initials_start = Some(idx);
            }
            if idx - initials_start? >= 3 {
                return None;
            }
            continue;
        }
        if initials_start.is_some() {
            rest_start = Some(idx);
            break;
        }
        if idx >= 3 || !is_surname_word_for_dotless(w) {
            return None;
        }
    }
    let istart = initials_start?;
    let rstart = rest_start?;
    if rstart - istart > 3 || words.len() - rstart < 2 {
        return None;
    }
    let first_rest = words[rstart];
    if !first_rest
        .chars()
        .next()
        .is_some_and(|c| c.is_uppercase() || c == '"' || c == '\'')
    {
        return None;
    }
    Some((words[..rstart].join(" "), words[rstart..].join(" ")))
}

pub fn split_authors_from_rest(text: &str) -> (Option<String>, String) {
    if let Some((authors, rest)) = split_authors_by_conjunction(text) {
        return (clean_author_field(&authors), rest);
    }
    if let Some((authors, rest)) = split_authors_by_colon(text) {
        return (clean_author_field(&authors), rest);
    }
    if let Some((authors, rest)) = split_surname_dotless_initials(text) {
        return (Some(authors), rest);
    }

    let chunks: Vec<&str> = text.split(',').map(|s| s.trim()).collect();
    if chunks.len() < 2 {
        return (None, text.to_string());
    }

    let mut author_chunks = Vec::new();
    let mut i = 0;
    while i < chunks.len() {
        let lower_chunk = chunks[i].to_lowercase();
        let is_et_al = lower_chunk.starts_with("et al")
            || lower_chunk.starts_with("et ai")
            || lower_chunk.starts_with("etal");
        if is_et_al && let Some((head, glue_rest)) = split_et_al_chunk(chunks[i]) {
            author_chunks.push(head);
            if !glue_rest.is_empty() {
                let mut rest_parts = vec![glue_rest];
                rest_parts.extend(chunks[i + 1..].iter().map(|s| s.to_string()));
                return (Some(author_chunks.join(", ")), rest_parts.join(", "));
            }
            i += 1;
            continue;
        }
        // Surname chunk followed by an initials chunk glued to the title
        // ("van der Berg" + "J. Title ..."). This must run before pushing
        // the surname alone, which the particle rule in
        // is_likely_author_name would otherwise do. Initial-first chunks
        // ("J. Smith") are excluded: they are complete authors already.
        if i + 1 < chunks.len()
            && split_leading_initials(chunks[i]).is_none()
            && let Some((inits, glue_rest)) = split_leading_initials(chunks[i + 1])
            && !glue_rest.is_empty()
            && !is_initials_token(chunks[i + 1])
            && glue_rest
                .chars()
                .next()
                .is_some_and(|c| c.is_uppercase() || c == '"' || c == '\'')
        {
            let s_words: Vec<&str> = chunks[i].split_whitespace().collect();
            let first_lower = s_words.first().map_or_else(String::new, |w| {
                w.trim_start_matches(|c: char| c.is_whitespace() || c == '&')
                    .trim_start_matches("and ")
                    .to_lowercase()
            });
            if !s_words.is_empty()
                && s_words.len() <= 3
                && !matches!(
                    first_lower.as_str(),
                    "the" | "on" | "a" | "an" | "in" | "vol" | "no"
                )
            {
                author_chunks.push(chunks[i].to_string());
                author_chunks.push(inits);
                let mut rest_parts = vec![glue_rest];
                rest_parts.extend(chunks[i + 2..].iter().map(|s| s.to_string()));
                return (Some(author_chunks.join(", ")), rest_parts.join(", "));
            }
        }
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
