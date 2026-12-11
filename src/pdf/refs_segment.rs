use regex::Regex;
use std::sync::LazyLock;

use super::refs_extractor::{
    BRACKETED_ITEM_RE, NUMBERED_ITEM_RE, YEAR_RE, is_document_tail, is_running_header, is_year_line,
};

static HANGING_INDENT_NON_AUTHOR_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(?:cambridge\s+univ|univ(?:ersity)?\s+press|press|academic\s+press|addison-wesley|springer|wiley|pergamon|north-holland|freeman|mcgraw-hill|dover|amer\.\s*math|ams|math\.\s*soc|american\s+mathematical\s+society|oxford|harvard|mit\s+press|elsevier|birkhauser|birkhäuser|computer\s+science\s+dept|commun\.\s*acm|cacm|j\.\s*acm|ieee|siam|proc\.|proceedings|journal|trans\.|transactions|lecture\s+notes|in\s+proc|in\s*:|vol\.|volume|part|no\.|pp\.|pages|translated(?:\s+by|\s+h\.)?|reprinted(?:\s+by|\s+in)?|edited(?:\s+by)?|ph\.d\.|master|tech(?:nical)?\s+rep)\b").unwrap()
});

static INLINE_DOCUMENT_TAIL_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\s+(?:received\s+\d+\s+[a-z]+|printed\s+in\s+[a-z]+|downloaded\s+\d+/\d+/\d+.*|(?:license\s+or\s+copyright\s+restrictions|redistribution)\s*(?:may\s+apply|subject\s+to).*)$").unwrap()
});

static COMMA_LETTER_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"([a-zA-Z]),([a-zA-Z0-9])").unwrap());

static COMMA_DIGIT_LETTER_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"([0-9]),([a-zA-Z])").unwrap());

static OCR_LABEL_PREFIX_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\s*([Il])\s*(\d{1,2}\.\s+)").unwrap());

static HYPHEN_BREAK_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"([a-zA-Z])-\r?\n\s*([a-zA-Z])").unwrap());

static WHITESPACE_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+").unwrap());

static CITATION_KEYWORD_OR_AUTHOR_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(?:press|university|springer|ieee|acm|siam|proc|conference|journal|vol(?:ume)?|no\.|pp\.|pages|trans(?:actions)?|letters|review|society|wiley|elsevier|oxford|cambridge|north-holland|academic|to appear|in press|forthcoming|in preparation|unpublished|manuscript|technical report|tech\.?\s*rep|to be published|to be\.?\s*published|submitted(?:\s+for\s+publication)?)\b").unwrap()
});

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SegmentationStyle {
    Bracketed,
    Numbered,
    HangingIndent,
}

fn repair_corrupted_ocr_brackets(line: &str) -> String {
    static CORRUPTED_BRACKET_RE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^\s*(?:1(?P<n1>\d{1,2})1|\[\s*(?P<n2>\d{1,2})1|1(?P<n3>\d{1,2})\]|\((?P<n4>\d{1,2})\]|\[\s*(?P<n5>\d{1,2})\)|\[\s*(?P<n6>IS|ll|ZO|lQ|S|Q|lo)\s*[\]\)]|\((?P<n7>lo)\s*\])(?P<rest>\s*[A-Za-z'‘`\x22\x7f].*)").unwrap()
    });
    let t = line.trim();
    if is_year_line(t) || t.chars().all(|c| c.is_ascii_digit()) {
        return line.to_string();
    }
    if let Some(caps) = CORRUPTED_BRACKET_RE.captures(line) {
        let num_str = caps
            .name("n1")
            .or_else(|| caps.name("n2"))
            .or_else(|| caps.name("n3"))
            .or_else(|| caps.name("n4"))
            .or_else(|| caps.name("n5"))
            .or_else(|| caps.name("n6"))
            .or_else(|| caps.name("n7"))
            .unwrap()
            .as_str();
        let normalized_num = match num_str {
            "IS" => "15",
            "ll" => "11",
            "ZO" => "20",
            "lQ" => "19",
            "S" => "8",
            "Q" => "9",
            "lo" => "10",
            _ => num_str,
        };
        let rest = caps.name("rest").map_or("", |m| m.as_str());
        let clean_rest =
            rest.trim_start_matches(|c: char| c.is_whitespace() || c == ' ' || c == '\t');
        return format!("[{}] {}", normalized_num, clean_rest);
    }
    line.to_string()
}

pub fn segment_reference_items(section: &str) -> Vec<String> {
    let repaired_section: Vec<String> =
        section.lines().map(repair_corrupted_ocr_brackets).collect();
    let rep_str = repaired_section.join("\n");
    let lines: Vec<&str> = rep_str.lines().collect();
    if lines.is_empty() {
        return Vec::new();
    }

    let style = detect_segmentation_style(&lines);
    let raw_blocks = match style {
        SegmentationStyle::Bracketed => segment_by_regex(&lines, &BRACKETED_ITEM_RE),
        SegmentationStyle::Numbered => segment_by_numbered(&lines),
        SegmentationStyle::HangingIndent => segment_by_hanging_indent(&lines),
    };

    raw_blocks
        .into_iter()
        .map(|b| clean_and_unwrap_reference(&b))
        .filter(|s| is_plausible_reference(s))
        .collect()
}

static NUMBERED_DOTLESS_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\s*(\d{1,3})\s{1,}(?P<rest>[A-Z].*)").unwrap());

fn normalize_ocr_digits(full: &str) -> Option<usize> {
    let mut s = String::with_capacity(full.len());
    for c in full.chars() {
        match c {
            '0'..='9' => s.push(c),
            'I' | 'l' | '|' => s.push('1'),
            'O' | 'o' => s.push('0'),
            'S' | 's' => s.push('5'),
            _ => {}
        }
    }
    s.parse::<usize>().ok()
}

fn is_numbered_start(line: &str, last_num: Option<usize>) -> Option<usize> {
    let trimmed = line.trim();
    if is_document_tail(trimmed)
        || is_running_header(trimmed)
        || trimmed.chars().all(|c| c.is_ascii_digit())
    {
        return None;
    }

    if let Some(caps) = NUMBERED_ITEM_RE.captures(line) {
        let rest = caps.name("rest").map_or("", |m| m.as_str());
        if HANGING_INDENT_NON_AUTHOR_RE.is_match(rest) {
            return None;
        }
        let full = caps.name("num").map(|m| m.as_str())?;
        let n = normalize_ocr_digits(full).unwrap_or_else(|| last_num.unwrap_or(0) + 1);
        if let Some(prev) = last_num
            && (n > prev + 2 || n < prev)
            && prev >= 2
        {
            return None;
        }
        return Some(n);
    }

    if let Some(caps) = NUMBERED_DOTLESS_RE.captures(line) {
        let rest = caps.name("rest").map(|m| m.as_str())?;
        if HANGING_INDENT_NON_AUTHOR_RE.is_match(rest) {
            return None;
        }
        if let Some(m) = caps.get(1)
            && let Ok(n) = m.as_str().parse::<usize>()
        {
            if let Some(prev) = last_num {
                if n == prev + 1 || n == prev + 2 {
                    return Some(n);
                }
            } else if n == 1 || n == 2 {
                return Some(n);
            }
        }
    }

    None
}

fn segment_by_numbered(lines: &[&str]) -> Vec<String> {
    let mut items = Vec::new();
    let mut current = String::new();
    let mut last_num = None;

    for line in lines {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }

        if is_document_tail(trimmed) {
            break;
        }
        if is_running_header(trimmed)
            || (trimmed.chars().all(|c| c.is_ascii_digit()) && !is_year_line(trimmed))
        {
            continue;
        }

        if let Some(n) = is_numbered_start(line, last_num) {
            if !current.trim().is_empty() {
                items.push(std::mem::take(&mut current));
            }
            current.push_str(trimmed);
            last_num = Some(n);
        } else if !current.is_empty() {
            current.push('\n');
            current.push_str(trimmed);
        }
    }

    if !current.trim().is_empty() {
        items.push(current);
    }
    items
}

pub(crate) fn detect_segmentation_style(lines: &[&str]) -> SegmentationStyle {
    let mut bracket_count = 0;
    let mut numbered_count = 0;
    let mut last_num = None;

    for line in lines {
        if BRACKETED_ITEM_RE.is_match(line) {
            bracket_count += 1;
        } else if let Some(n) = is_numbered_start(line, last_num) {
            numbered_count += 1;
            last_num = Some(n);
        }
    }

    if bracket_count >= 2 && bracket_count >= numbered_count {
        SegmentationStyle::Bracketed
    } else if numbered_count >= 2 {
        SegmentationStyle::Numbered
    } else {
        SegmentationStyle::HangingIndent
    }
}

fn segment_by_regex(lines: &[&str], start_re: &Regex) -> Vec<String> {
    let mut items = Vec::new();
    let mut current = String::new();

    for line in lines {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }

        if is_document_tail(trimmed) {
            break;
        }
        if is_running_header(trimmed) {
            continue;
        }

        if start_re.is_match(line) {
            if !current.trim().is_empty() {
                items.push(std::mem::take(&mut current));
            }
            current.push_str(trimmed);
        } else if !current.is_empty() {
            current.push('\n');
            current.push_str(trimmed);
        }
    }

    if !current.trim().is_empty() {
        items.push(current);
    }
    items
}

static HANGING_INDENT_AUTHOR_START_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?:\p{Lu}[\p{L}'\-]+\s*,\s*(?:\p{Lu}\.?\s*)+|\p{Lu}[\p{L}'\-]+(?:\s+\p{Lu}\.)+\s*(?:,|and|&|\()|(?:\p{Lu}\.\s*)+\p{Lu}[\p{L}'\-]+|\p{Lu}[\p{L}'\-]+\s*\((?:18\d{2}|19\d{2}|20\d{2})[a-zA-Z]?\)|\p{Lu}[\p{L}'\-]+\s+et\s+al\.\s*\((?:18\d{2}|19\d{2}|20\d{2})[a-zA-Z]?\)|(?:---+|—+|___+)\s*)").unwrap()
});

fn strip_particle_prefix(trimmed: &str) -> Option<String> {
    let words: Vec<&str> = trimmed.split_whitespace().collect();
    let mut idx = 0;
    while idx < words.len()
        && idx < 3
        && matches!(
            words[idx].to_lowercase().as_str(),
            "de" | "van" | "von" | "der" | "den" | "ten" | "ter"
        )
    {
        idx += 1;
    }
    if idx == 0 || idx >= words.len() {
        return None;
    }
    Some(words[idx..].join(" "))
}

fn is_hanging_indent_reference_start(line: &str, current: &str) -> bool {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return false;
    }
    if current.is_empty() {
        return true;
    }
    if HANGING_INDENT_NON_AUTHOR_RE.is_match(trimmed) {
        return false;
    }

    let leading_spaces = line.chars().take_while(|c| *c == ' ' || *c == '\t').count();
    let is_flush = leading_spaces == 0;

    if HANGING_INDENT_AUTHOR_START_RE.is_match(trimmed) {
        return true;
    }

    // Lowercase-particle surnames ("van der Berg, J. ...") do not match
    // the capitalized author pattern; test the remainder after stripping
    // the particle prefix.
    if let Some(rest) = strip_particle_prefix(trimmed)
        && HANGING_INDENT_AUTHOR_START_RE.is_match(&rest)
    {
        return true;
    }

    if is_flush
        && YEAR_RE.is_match(trimmed)
        && trimmed.chars().next().is_some_and(|c| c.is_uppercase())
    {
        let first_word = trimmed.split_whitespace().next().unwrap_or("");
        let clean_first = first_word.trim_matches(|c: char| !c.is_alphabetic());
        if !matches!(
            clean_first.to_lowercase().as_str(),
            "the" | "a" | "an" | "on" | "in" | "new" | "linear" | "some"
        ) {
            return true;
        }
    }

    false
}

fn segment_by_hanging_indent(lines: &[&str]) -> Vec<String> {
    let mut items = Vec::new();
    let mut current = String::new();

    for line in lines {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }

        if is_document_tail(trimmed) {
            break;
        }
        if trimmed.eq_ignore_ascii_case("cited") || is_running_header(trimmed) {
            continue;
        }

        let is_new = is_hanging_indent_reference_start(line, &current);

        if is_new && !current.is_empty() && !is_label_only(&current) {
            items.push(std::mem::take(&mut current));
            current.push_str(trimmed);
        } else if current.is_empty() {
            current.push_str(trimmed);
        } else {
            current.push('\n');
            current.push_str(trimmed);
        }
    }

    if !current.trim().is_empty() {
        items.push(current);
    }
    items
}

fn is_label_only(s: &str) -> bool {
    let t = s.trim();
    if t.is_empty() || t.len() > 8 {
        return false;
    }
    t.chars()
        .all(|c| c.is_ascii_digit() || c == '.' || c == '[' || c == ']' || c == '(' || c == ')')
}

pub fn unspace_letter_spaced_text(text: &str) -> String {
    static BOUNDARY_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"([a-z]) ([A-Z])").unwrap());
    static SPERRSATZ_RE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?:[A-Za-z] ){2,}[A-Za-z]").unwrap());
    static TILDE_YEAR_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"~([0-9]{3})").unwrap());
    static INITIAL_SPACE_DOT_RE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\b([A-Za-z])\s+\.").unwrap());
    if !text.contains(" o f ") && !text.contains("A l e k") {
        return text.to_string();
    }
    let res = text.replace(" o f ", "  of  ");
    let spaced = BOUNDARY_RE.replace_all(&res, "$1  $2");
    let unspaced =
        SPERRSATZ_RE.replace_all(&spaced, |caps: &regex::Captures| caps[0].replace(' ', ""));
    let fixed_year = TILDE_YEAR_RE.replace_all(&unspaced, "(1$1");
    let dotted = INITIAL_SPACE_DOT_RE.replace_all(&fixed_year, "$1.");
    WHITESPACE_RE.replace_all(&dotted, " ").trim().to_string()
}

fn is_identifier_token(token: &str) -> bool {
    let t = token.trim_start_matches(['(', '[', '"', '\'', '<']);
    let lower = t.to_lowercase();
    if lower.contains("://") || lower.starts_with("doi:") || lower.contains("arxiv:") {
        return true;
    }
    let Some((domain, _)) = t.split_once('/') else {
        return false;
    };
    if let Some(rest) = domain.strip_prefix("10.")
        && !rest.is_empty()
        && rest.chars().all(|c| c.is_ascii_digit())
    {
        return true;
    }
    // Schemeless URL/host token: "example.org/path", "doi.org/10....".
    domain.contains('.')
        && domain
            .rsplit('.')
            .next()
            .is_some_and(|tld| tld.len() >= 2 && tld.chars().all(|c| c.is_alphabetic()))
        && domain
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-'))
}

fn starts_with_page_footer(token: &str) -> bool {
    let Some((page, rest)) = token.split_once(':') else {
        return false;
    };
    !page.is_empty()
        && page.len() <= 4
        && page.chars().all(|c| c.is_ascii_digit())
        && rest.chars().next().is_some_and(|c| c.is_ascii_digit())
}

fn is_page_footer_line(line: &str) -> bool {
    let t = line.trim();
    let Some((a, b)) = t.split_once(':') else {
        return false;
    };
    !b.contains(':')
        && !a.is_empty()
        && !b.is_empty()
        && a.len() <= 4
        && b.len() <= 4
        && a.chars().all(|c| c.is_ascii_digit())
        && b.chars().all(|c| c.is_ascii_digit())
}

fn is_non_continuation_start(line: &str) -> bool {
    let t = line.trim();
    let lower = t.to_lowercase();
    if t.starts_with('[')
        || lower.starts_with("http")
        || lower.starts_with("doi:")
        || lower.starts_with("doi.org")
        || lower.starts_with("arxiv")
    {
        return true;
    }
    let first_token = lower.split_whitespace().next().unwrap_or("");
    if starts_with_page_footer(first_token)
        || BRACKETED_ITEM_RE.is_match(t)
        || NUMBERED_ITEM_RE.is_match(t)
        || NUMBERED_DOTLESS_RE.is_match(t)
    {
        return true;
    }
    t.chars().next().is_some_and(|c| c.is_uppercase())
}

/// A line break after a DOI/URL (or arXiv id:...) is rejoined only when
/// the next line plausibly continues the identifier: it starts with a
/// digit, a lowercase letter, or one of `/ - _ ~ % ? = & #`, and the
/// joined (first) token contains no whitespace. A following URL/DOI/
/// arXiv marker, an uppercase word (name or sentence), a bracket, a
/// reference label, or a page footer never continues an identifier.
fn is_identifier_continuation_line(line: &str) -> bool {
    let t = line.trim();
    if t.is_empty() || is_non_continuation_start(t) {
        return false;
    }
    let Some(first) = t.chars().next() else {
        return false;
    };
    first.is_ascii_digit()
        || first.is_lowercase()
        || matches!(first, '/' | '-' | '_' | '~' | '%' | '?' | '=' | '&' | '#')
}

fn dehyphenate_broken_lines(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    for caps in HYPHEN_BREAK_RE.captures_iter(text) {
        let Some(m) = caps.get(0) else { continue };
        let (Some(g1), Some(g2)) = (caps.get(1), caps.get(2)) else {
            continue;
        };
        out.push_str(&text[last..m.start()]);
        let token_before = text[..g1.end()]
            .rsplit(|c: char| c.is_whitespace())
            .next()
            .unwrap_or("");
        // Inside a DOI/URL the same continuation rule applies: a break
        // before a non-continuation (e.g. the next author's name) is a
        // sentence end, not a hyphenated identifier fragment.
        if is_identifier_token(token_before) {
            let next_line = text[g2.start()..].lines().next().unwrap_or("");
            if !is_identifier_continuation_line(next_line) {
                out.push_str(m.as_str());
                last = m.end();
                continue;
            }
        }
        out.push_str(g1.as_str());
        // Keep the hyphen when it is part of the word itself: a compound
        // already containing a hyphen ("state-of-\nthe-art"), a URL, or a
        // DOI ("doi:10.1000/xyz-\nabc"). Otherwise it is a soft typeset
        // hyphenation ("algo-\nrithm") and is dropped.
        let keep_hyphen = token_before.contains("://")
            || token_before.contains('/')
            || token_before.to_lowercase().contains("doi")
            || token_before.contains('-');
        if keep_hyphen {
            out.push('-');
        }
        out.push_str(g2.as_str());
        last = m.end();
    }
    out.push_str(&text[last..]);
    out
}

fn ends_with_identifier_fragment(s: &str) -> bool {
    let Some(token) = s.split_whitespace().next_back() else {
        return false;
    };
    is_identifier_token(token)
}

fn is_unwrap_noise_line(tr: &str) -> bool {
    (tr.chars().all(|c| c.is_ascii_digit()) && !is_year_line(tr))
        || is_running_header(tr)
        || (!tr.chars().any(|c| c.is_ascii_lowercase())
            && !tr.contains(',')
            && !tr.contains('.')
            && tr.split_whitespace().count() == 1
            && !is_year_line(tr))
}

fn append_unwrapped_line(
    unwrapped: &mut String,
    line: &str,
    continuation: bool,
    identifier_tail: bool,
) {
    if continuation {
        // Glue only the first token; any remainder is ordinary text.
        let boundary = line.find(|c: char| c.is_whitespace()).unwrap_or(line.len());
        let (first, rest) = line.split_at(boundary);
        unwrapped.push_str(first);
        let rest = rest.trim_start();
        if !rest.is_empty() {
            unwrapped.push(' ');
            unwrapped.push_str(rest);
        }
        return;
    }
    if identifier_tail {
        // A trailing "." before a non-continuation is sentence
        // punctuation, not part of the DOI/URL (a DOI never ends ".").
        while unwrapped.ends_with('.') {
            unwrapped.pop();
        }
    }
    if !unwrapped.is_empty() {
        unwrapped.push(' ');
    }
    unwrapped.push_str(line);
}

pub fn clean_and_unwrap_reference(raw: &str) -> String {
    let unspaced = unspace_letter_spaced_text(raw);
    let normalized = OCR_LABEL_PREFIX_RE.replace(&unspaced, "1$2");
    let unglued = crate::matcher::Matcher::repair_glued_and(&normalized);
    let repaired = crate::pdf_refs_parser::repair_common_ocr_tokens(&unglued);
    let dehyphenated = dehyphenate_broken_lines(&repaired);
    let mut unwrapped = String::with_capacity(dehyphenated.len());
    for line in dehyphenated.lines() {
        let tr = line.trim();
        if tr.is_empty() {
            continue;
        }
        if is_document_tail(tr) {
            break;
        }
        if is_page_footer_line(tr) {
            continue;
        }
        let identifier_tail = ends_with_identifier_fragment(&unwrapped);
        let continuation = identifier_tail && is_identifier_continuation_line(tr);
        if is_unwrap_noise_line(tr) && !continuation {
            continue;
        }
        append_unwrapped_line(&mut unwrapped, tr, continuation, identifier_tail);
    }
    if ends_with_identifier_fragment(&unwrapped) {
        while unwrapped.ends_with('.') {
            unwrapped.pop();
        }
    }
    let spaced1 = COMMA_LETTER_RE.replace_all(&unwrapped, "$1, $2");
    let spaced2 = COMMA_DIGIT_LETTER_RE.replace_all(&spaced1, "$1, $2");
    let detailed = INLINE_DOCUMENT_TAIL_RE.replace(&spaced2, "");
    WHITESPACE_RE.replace_all(&detailed, " ").trim().to_string()
}

static MATH_SYMBOL_TOKENS: &[&str] = &[
    "\\sum",
    "\\int",
    "\\prod",
    "\\frac",
    "\\partial",
    "\\sqrt",
    "\\infty",
    "\\approx",
    "\\neq",
    "\\le",
    "\\ge",
    "\\quad",
    "P(",
    "Pr(",
    "Var(",
    "E[",
];

pub fn has_high_math_density(text: &str) -> bool {
    let mut explicit_math_hits = 0;
    for token in MATH_SYMBOL_TOKENS {
        explicit_math_hits += text.matches(token).count();
    }
    let equals_count = text.matches('=').count();
    let semicolon_count = text.matches(';').count();

    if (text.contains("\\sum") || text.contains("\\int"))
        && (equals_count >= 1 || semicolon_count >= 1)
    {
        return true;
    }
    if text.contains("P(") && (equals_count >= 1 || semicolon_count >= 1 || text.contains("\\sum"))
    {
        return true;
    }
    if explicit_math_hits >= 2 {
        return true;
    }
    if equals_count >= 2 && semicolon_count >= 1 {
        return true;
    }
    if equals_count >= 3 {
        return true;
    }

    let math_symbol_count = text
        .chars()
        .filter(|&c| "=+\\^_{};*<>~|".contains(c))
        .count();
    let alpha_count = text.chars().filter(|c| c.is_alphabetic()).count();
    if alpha_count > 0
        && (math_symbol_count as f64 / alpha_count as f64) > 0.12
        && math_symbol_count >= 4
    {
        return true;
    }

    false
}

pub fn has_plausible_citation_tokens(text: &str) -> bool {
    YEAR_RE.is_match(text) || CITATION_KEYWORD_OR_AUTHOR_RE.is_match(text)
}

pub fn is_plausible_reference(text: &str) -> bool {
    let chars = text.chars().count();
    if chars < 15 {
        return false;
    }
    let lower = text.to_lowercase();
    if lower.starts_with("page ") || lower.starts_with("fig.") || lower.starts_with("table ") {
        return false;
    }
    if has_high_math_density(text) {
        return false;
    }
    if !has_plausible_citation_tokens(text) {
        return false;
    }
    true
}
