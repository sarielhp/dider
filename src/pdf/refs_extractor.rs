use regex::Regex;
use std::path::Path;
use std::sync::LazyLock;

static REFS_HEADER_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?im)^\s*(?:(?:\d+|[IVXLCDM]+)\.?\s*)?(?P<hdr>references(?:\s+and\s+notes)?|bibliograph(?:y|ie)|schrifttum|literatur(?:verzeichnis)?|works cited|literature(?:\s+cited)?|l\s*i\s*t\s*e\s*r\s*a\s*t\s*u\s*r\s*e(?:\s+c\s*i\s*t\s*e\s*d)?|r\s*e\s*f\s*e\s*r\s*e\s*n\s*c\s*e\s*s|r\s*e\s*[fephbr&]{2,5}\s*e\s*n\s*[ceg]\s*e\s*s|b\s*i\s*b\s*l\s*i\s*o\s*g\s*r\s*a\s*p\s*h\s*y)\s*[:.]?\s*$|(?m)(?:^|.*?[a-z0-9\-—]\s+)(?:(?:\d+|[IVXLCDM]+)\.?\s*)?(?P<hdr2>References(?:\s+and\s+[Nn]otes)?|REFERENCES(?:\s+AND\s+NOTES)?|Bibliography|BIBLIOGRAPHY|Works\s+Cited|WORKS\s+CITED)\s*[:.]?(?:\s*$|\s+(?:\[\s*(?:\d{1,3}|[A-Za-z0-9+]{1,8})\s*\]|\d{1,3}\s*[.,\]\)]|[A-Z][a-z]+,\s+[A-Z]))").unwrap()
});

static TERM_ANCHOR_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?im)^\s*(?:(?:author\s+|subject\s+)?index(?:\s+.*)?|appendix(?:\s+.*)?|appendices.*|(?:[A-Z]|\d+)\.\s+(?:proofs?|supplementary|additional).*|supplementary materials?.*|supplemental materials?.*|this\s+content\s+downloaded\s+from.*|all\s+use\s+subject\s+to\s+jstor.*)$").unwrap()
});

static BRACKETED_ITEM_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^\s*(?:\[\s*(?:(?:\d{1,3}|[A-Za-z0-9+]{1,8})\s*\]|\d{1,3}\s*[1lI|]\s+[A-Z])|\{\s*\d{1,3}\s*[\]\}]|\(\s*\d{1,3}\s*[\]\)]|[\[|I1]\s*[A-Za-z0-9+]{1,8}\s*[\]|Il1]\s+[A-Z])\s*").unwrap()
});

static HANGING_INDENT_NON_AUTHOR_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(?:cambridge\s+univ|univ(?:ersity)?\s+press|press|academic\s+press|addison-wesley|springer|wiley|pergamon|north-holland|freeman|mcgraw-hill|dover|amer\.\s*math|ams|math\.\s*soc|american\s+mathematical\s+society|oxford|harvard|mit\s+press|elsevier|birkhauser|birkhäuser|computer\s+science\s+dept|commun\.\s*acm|cacm|j\.\s*acm|ieee|siam|proc\.|proceedings|journal|trans\.|transactions|lecture\s+notes|in\s+proc|in\s*:|vol\.|volume|part|no\.|pp\.|pages|translated(?:\s+by|\s+h\.)?|reprinted(?:\s+by|\s+in)?|edited(?:\s+by)?|ph\.d\.|master|tech(?:nical)?\s+rep)\b").unwrap()
});

static NUMBERED_ITEM_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^\s*(?:[.]\s*)?(?P<num>(?:\d(?:\s+\d)*|\d{1,3})|(?:[Il]{1,2}\s*\d{0,2})|(?:IO)|(?:1I)|(?:[\[(]?[A-Za-z]?\d{1,3}[\])]?))\s*(?:[.,:)\]])\s*(?:[.]\s*)?(?P<rest>(?:[A-Z]|de\s+[A-Z]|van\s+[A-Z]|von\s+[A-Z]).*)").unwrap()
});

static DOCUMENT_TAIL_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^\s*(?:(?:\(?\s*)?received\s*(?:[\d/a-z]+|\d+\s+[a-z]+)|accepted\s*(?:[\d/a-z]+|\d+\s+[a-z]+)|revised\s*(?:form|[\d/a-z]+|\d+\s+[a-z]+|\b)|communicated\s+by|editor\s*:|©|\(c\)\s*\d{4}|this\s+content\s+downloaded\s+from|all\s+use\s+subject\s+to\s+jstor|jstor\.org/stable|license\s+or\s+copyright\s+restrictions|figure\s+\d+|fig\.\s*\d+|author(?:['’]?s|\(s\))?\s+address|address(?:\s+of\s+the\s+authors?)?:?|printed\s+in\s+[a-z]+).*").unwrap()
});

static INLINE_DOCUMENT_TAIL_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\s+(?:received\s+\d+\s+[a-z]+|printed\s+in\s+[a-z]+|downloaded\s+\d+/\d+/\d+.*|(?:license\s+or\s+copyright\s+restrictions|redistribution)\s*(?:may\s+apply|subject\s+to).*)$").unwrap()
});

static INSTITUTION_FOOTER_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^[A-Z0-9\s,.-]+(?:COLLEGE|UNIVERSITY|LABORATORY|INSTITUTE|DEPARTMENT)[A-Z0-9\s,.-]*$",
    )
    .unwrap()
});

static COMMA_LETTER_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"([a-zA-Z]),([a-zA-Z0-9])").unwrap());

static COMMA_DIGIT_LETTER_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"([0-9]),([a-zA-Z])").unwrap());

fn is_document_tail(line: &str) -> bool {
    DOCUMENT_TAIL_RE.is_match(line) || INSTITUTION_FOOTER_RE.is_match(line)
}

static RUNNING_HEADER_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^\s*(?:\d{1,4}\s+[A-Z0-9\s,.-]+|[A-Z0-9\s,.-]+\s+\d{1,4})\s*$").unwrap()
});

fn is_year_line(t: &str) -> bool {
    if let Ok(val) = t.parse::<u32>() {
        (1800..=2099).contains(&val)
    } else {
        false
    }
}

fn is_running_header(line: &str) -> bool {
    let t = line.trim();
    if t.is_empty() {
        return false;
    }
    if BRACKETED_ITEM_RE.is_match(t) || NUMBERED_ITEM_RE.is_match(t) {
        return false;
    }
    if t.chars().all(|c| c.is_ascii_digit()) && t.len() <= 5 {
        if is_year_line(t) {
            return false;
        }
        return true;
    }
    let lower = t.to_lowercase();
    if (lower.ends_with("references")
        || lower.ends_with("bibliography")
        || lower.starts_with("references")
        || lower.starts_with("bibliography"))
        && !t.contains(',')
        && !YEAR_RE.is_match(t)
        && t.split_whitespace().count() <= 3
    {
        return true;
    }
    if t.chars().filter(|c| c.is_ascii_uppercase()).count() >= 3
        && !t.chars().any(|c| c.is_ascii_lowercase())
        && !YEAR_RE.is_match(t)
    {
        if RUNNING_HEADER_RE.is_match(t) {
            return true;
        }
        let words: Vec<&str> = t.split_whitespace().collect();
        if !words.is_empty() && words.len() <= 12 {
            let has_num = words.iter().any(|w| w.chars().all(|c| c.is_ascii_digit()));
            if has_num {
                return true;
            }
            if !t.contains(',')
                && !t.contains(';')
                && !t.contains(':')
                && !t.contains('"')
                && !t.contains('\'')
                && !t.contains('(')
                && !t.contains('[')
                && !t.contains('.')
            {
                return true;
            }
            if !t.contains(',') && !t.contains(';') && (t.contains(" AND ") || t.contains(" & ")) {
                let has_initial = words.iter().any(|w| w.ends_with('.') && w.len() <= 3);
                if has_initial {
                    return true;
                }
            }
        }
    }
    false
}

static OCR_LABEL_PREFIX_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\s*([Il])\s*(\d{1,2}\.\s+)").unwrap());

static HYPHEN_BREAK_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"([a-zA-Z])-\r?\n\s*([a-zA-Z])").unwrap());

static WHITESPACE_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+").unwrap());

static YEAR_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\b(18\d{2}|19\d{2}|20[0-2]\d|2030)\b").unwrap());

static CITATION_KEYWORD_OR_AUTHOR_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(?:press|university|springer|ieee|acm|proc|conference|journal|vol(?:ume)?|no\.|pp\.|pages|trans(?:actions)?|letters|review|society|wiley|elsevier|oxford|cambridge|north-holland|academic|to appear|in press|forthcoming|in preparation|unpublished|manuscript|technical report|tech\.?\s*rep|to be published|to be\.?\s*published|submitted(?:\s+for\s+publication)?)\b").unwrap()
});

pub use crate::pdf_extractor::is_scanned_pdf;

async fn extract_digital_candidates(txt: &str, no_ai: bool) -> Option<Vec<String>> {
    static LIGATURE_CORRUPTION_RE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"[A-Z]{3,}AND[A-Z]").unwrap());
    if txt.trim().chars().count() < 100 || LIGATURE_CORRUPTION_RE.is_match(txt) {
        return None;
    }

    if let Some(sec) = find_references_section(txt) {
        if !is_fragmented_multicolumn(&sec) {
            let items = extract_items_from_section_with_ai(&sec, no_ai).await;
            if !items.is_empty() && !is_ambiguous_reference_set(&items) {
                return Some(items);
            }
        }
        return None;
    }

    let tail = fallback_tail_section(txt);
    if !is_fragmented_multicolumn(&tail) {
        let items = extract_items_from_section_with_ai(&tail, no_ai).await;
        if items.len() >= 3 && !is_ambiguous_reference_set(&items) {
            return Some(items);
        }
    }
    None
}

pub async fn extract_references(
    pdf_path: &Path,
    no_ai: bool,
    force_ocr: bool,
) -> anyhow::Result<Vec<String>> {
    anyhow::ensure!(
        pdf_path.exists(),
        "PDF file does not exist: {}",
        pdf_path.display()
    );

    if !force_ocr {
        let mut best_items: Vec<String> = Vec::new();

        if let Some(txt) = extract_full_digital_text(pdf_path).await
            && let Some(items) = extract_digital_candidates(&txt, no_ai).await
        {
            best_items = items;
        }

        if let Some(layout_txt) = extract_full_digital_text_layout(pdf_path).await
            && let Some(sec) = find_references_section_layout(&layout_txt)
        {
            let items = extract_items_from_section_with_ai(&sec, no_ai).await;
            if !items.is_empty()
                && !is_ambiguous_reference_set(&items)
                && (items.len() > best_items.len() || best_items.is_empty())
            {
                return Ok(items);
            }
        }

        if !best_items.is_empty() {
            return Ok(best_items);
        }
    }

    let ocr_text = extract_tail_ocr_fallback(pdf_path, no_ai).await?;
    Ok(extract_items_from_text_with_ai(&ocr_text, no_ai).await)
}

fn is_fragmented_multicolumn(sec: &str) -> bool {
    if CORRUPTED_FIGURE_OR_SECTION_RE.is_match(sec) {
        return true;
    }
    let non_empty: Vec<&str> = sec
        .lines()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty())
        .collect();
    if non_empty.len() >= 30 {
        let avg_len =
            non_empty.iter().map(|l| l.len()).sum::<usize>() as f64 / non_empty.len() as f64;
        if avg_len < 25.0 {
            return true;
        }
    }
    false
}

pub fn extract_items_from_text(text: &str) -> Vec<String> {
    let has_header = find_references_section(text).is_some();
    let section = match find_references_section(text) {
        Some(sec) => sec,
        None => {
            let tail = fallback_tail_section(text);
            let lines: Vec<&str> = tail.lines().collect();
            if detect_segmentation_style(&lines) == SegmentationStyle::HangingIndent {
                return Vec::new();
            }
            tail
        }
    };
    let items = segment_reference_items(&section);
    if !has_header && (items.len() < 3 || is_ambiguous_reference_set(&items)) {
        return Vec::new();
    }
    items
}

pub async fn extract_items_from_section_with_ai(sec: &str, no_ai: bool) -> Vec<String> {
    let items = segment_reference_items(sec);
    if !items.is_empty() && !is_ambiguous_reference_set(&items) {
        return items;
    }
    if !no_ai
        && crate::config::Config::ai_enabled()
        && crate::config::Config::gemini_api_key_resolved().is_some()
        && let Some(ai_items) = crate::ai::GeminiRefsExtractor::validate_and_segment(sec).await
    {
        return ai_items;
    }
    items
}

pub async fn extract_items_from_text_with_ai(text: &str, no_ai: bool) -> Vec<String> {
    if let Some(sec) = find_references_section(text) {
        let items = extract_items_from_section_with_ai(&sec, no_ai).await;
        if !items.is_empty() && !is_ambiguous_reference_set(&items) {
            return items;
        }
    }

    let tail = fallback_tail_section(text);
    let lines: Vec<&str> = tail.lines().collect();
    if detect_segmentation_style(&lines) == SegmentationStyle::HangingIndent {
        return Vec::new();
    }
    let items = extract_items_from_section_with_ai(&tail, no_ai).await;
    if items.len() < 3 || is_ambiguous_reference_set(&items) {
        return Vec::new();
    }
    items
}

static CORRUPTED_FIGURE_OR_SECTION_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?im)^\s*(?:Figure\s+\d+|Table\s+\d+|Fig\.\s*\d+|[1-9]\.\s+(?:Introduction|Conclusion|Conclusions|Results|Discussion|Related\s+Work|Method|Methods|Background|Overview|Preliminaries|Summary|Acknowledgment|Acknowledgements))\b").unwrap()
});

fn is_ambiguous_reference_set(items: &[String]) -> bool {
    if items.is_empty() {
        return true;
    }
    if items
        .iter()
        .any(|s| CORRUPTED_FIGURE_OR_SECTION_RE.is_match(s))
    {
        return true;
    }
    let with_year = items.iter().filter(|s| YEAR_RE.is_match(s)).count();
    if items.len() >= 5 && with_year < (items.len() * 3 / 4) {
        return true;
    }
    if items.len() <= 2 {
        let has_strong_citation = items.iter().any(|s| {
            YEAR_RE.is_match(s) && (s.contains('.') || s.contains(',')) && s.chars().count() >= 30
        });
        if !has_strong_citation {
            return true;
        }
    }
    let total_len: usize = items.iter().map(|s| s.chars().count()).sum();
    let avg_len = total_len / items.len();
    if avg_len > 350 {
        return true;
    }
    let multi_year_count = items
        .iter()
        .filter(|s| YEAR_RE.find_iter(s).count() >= 3)
        .count();
    if multi_year_count >= 1 && items.len() <= 4 {
        return true;
    }
    false
}

#[derive(Debug, Clone, Copy)]
struct HeaderMatch {
    start: usize,
    end: usize,
    content_start: usize,
}

pub fn find_references_section(text: &str) -> Option<String> {
    let matches: Vec<HeaderMatch> = REFS_HEADER_RE
        .captures_iter(text)
        .filter_map(|caps| {
            let full = caps.get(0)?;
            let start = full.start();
            let end = full.end();
            let content_start = if let Some(hdr) = caps.name("hdr").or_else(|| caps.name("hdr2")) {
                let hdr_end = hdr.end();
                let after_hdr = &text[hdr_end..];
                let skip = after_hdr
                    .find(|c: char| !c.is_whitespace() && c != ':')
                    .unwrap_or(after_hdr.len());
                hdr_end + skip
            } else {
                end
            };
            Some(HeaderMatch {
                start,
                end,
                content_start,
            })
        })
        .collect();

    if matches.is_empty() {
        return None;
    }

    let chosen = select_best_header_match(&matches, text.len());
    let rest = &text[chosen.content_start..];

    if let Some(term_mat) = TERM_ANCHOR_RE.find(rest) {
        let section = rest[..term_mat.start()].trim();
        if !section.is_empty() {
            return Some(section.to_string());
        }
    }

    let section = rest.trim();
    if section.is_empty() {
        None
    } else {
        Some(section.to_string())
    }
}

fn select_best_header_match(matches: &[HeaderMatch], total_len: usize) -> HeaderMatch {
    let tail_threshold = (total_len as f64 * 0.30) as usize;
    let late_matches: Vec<_> = matches
        .iter()
        .filter(|m| m.start >= tail_threshold)
        .copied()
        .collect();

    let target_matches = if late_matches.is_empty() {
        matches
    } else {
        &late_matches
    };

    find_first_header_in_tail_cluster(target_matches)
}

fn find_first_header_in_tail_cluster(matches: &[HeaderMatch]) -> HeaderMatch {
    const MAX_CLUSTER_GAP: usize = 12_000;
    if matches.is_empty() {
        panic!("matches cannot be empty");
    }
    let mut cluster_start_idx = matches.len() - 1;
    while cluster_start_idx > 0 {
        let prev_end = matches[cluster_start_idx - 1].end;
        let curr_start = matches[cluster_start_idx].start;
        if curr_start.saturating_sub(prev_end) <= MAX_CLUSTER_GAP {
            cluster_start_idx -= 1;
        } else {
            break;
        }
    }
    matches[cluster_start_idx]
}

fn fallback_tail_section(text: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let total = lines.len();
    let tail_start = total.saturating_sub(150);
    lines[tail_start..].join("\n")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SegmentationStyle {
    Bracketed,
    Numbered,
    HangingIndent,
}

fn repair_corrupted_ocr_brackets(line: &str) -> String {
    let t = line.trim();
    if is_year_line(t) || t.chars().all(|c| c.is_ascii_digit()) {
        return line.to_string();
    }
    static CORRUPTED_BRACKET_RE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^\s*(?:1(?P<n1>\d{1,2})1|\[\s*(?P<n2>\d{1,2})1|1(?P<n3>\d{1,2})\]|\((?P<n4>\d{1,2})\]|\[\s*(?P<n5>\d{1,2})\)|\[\s*(?P<n6>IS|ll|ZO|lQ|S|Q|lo)\s*[\]\)]|\((?P<n7>lo)\s*\])(?P<rest>\s*[A-Za-z'‘`\x22\x7f].*)").unwrap()
    });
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
        let rest = caps.name("rest").map(|m| m.as_str()).unwrap_or("");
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
        let rest = caps.name("rest").map(|m| m.as_str()).unwrap_or("");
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

fn detect_segmentation_style(lines: &[&str]) -> SegmentationStyle {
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
    Regex::new(r"^(?:[A-Z][a-zA-Z'\-]+\s*,\s*(?:[A-Z]\.?\s*)+|[A-Z][a-zA-Z'\-]+(?:\s+[A-Z]\.)+\s*(?:,|and|&|\()|(?:[A-Z]\.\s*)+[A-Z][a-zA-Z'\-]+|[A-Z][a-zA-Z'\-]+\s*\((?:18\d{2}|19\d{2}|20\d{2})\)|[A-Z][a-zA-Z'\-]+\s+et\s+al\.\s*\((?:18\d{2}|19\d{2}|20\d{2})\)|(?:---+|—+|___+)\s*)").unwrap()
});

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

    if is_flush
        && YEAR_RE.is_match(trimmed)
        && trimmed.starts_with(|c: char| c.is_ascii_uppercase())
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
    if !text.contains(" o f ") && !text.contains("A l e k") {
        return text.to_string();
    }
    let res = text.replace(" o f ", "  of  ");
    static BOUNDARY_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"([a-z]) ([A-Z])").unwrap());
    let spaced = BOUNDARY_RE.replace_all(&res, "$1  $2");
    static SPERRSATZ_RE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?:[A-Za-z] ){2,}[A-Za-z]").unwrap());
    let unspaced =
        SPERRSATZ_RE.replace_all(&spaced, |caps: &regex::Captures| caps[0].replace(' ', ""));
    static TILDE_YEAR_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"~([0-9]{3})").unwrap());
    let fixed_year = TILDE_YEAR_RE.replace_all(&unspaced, "(1$1");
    static INITIAL_SPACE_DOT_RE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\b([A-Za-z])\s+\.").unwrap());
    let dotted = INITIAL_SPACE_DOT_RE.replace_all(&fixed_year, "$1.");
    WHITESPACE_RE.replace_all(&dotted, " ").trim().to_string()
}

pub fn clean_and_unwrap_reference(raw: &str) -> String {
    let unspaced = unspace_letter_spaced_text(raw);
    let normalized = OCR_LABEL_PREFIX_RE.replace(&unspaced, "1$2");
    let unglued = crate::matcher::Matcher::repair_glued_and(&normalized);
    let repaired = crate::pdf_refs_parser::repair_common_ocr_tokens(&unglued);
    let dehyphenated = HYPHEN_BREAK_RE.replace_all(&repaired, "$1$2");
    let mut unwrapped = String::with_capacity(dehyphenated.len());
    for line in dehyphenated.lines() {
        let tr = line.trim();
        if !tr.is_empty() {
            if is_document_tail(tr) {
                break;
            }
            if (tr.chars().all(|c| c.is_ascii_digit()) && !is_year_line(tr))
                || is_running_header(tr)
            {
                continue;
            }
            if !tr.chars().any(|c| c.is_ascii_lowercase())
                && !tr.contains(',')
                && !tr.contains('.')
                && tr.split_whitespace().count() == 1
                && !is_year_line(tr)
            {
                continue;
            }
            if !unwrapped.is_empty() {
                unwrapped.push(' ');
            }
            unwrapped.push_str(tr);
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

pub async fn extract_full_digital_text(pdf_path: &Path) -> Option<String> {
    let pdf = pdf_path.to_path_buf();
    tokio::task::spawn_blocking(move || {
        let output = std::process::Command::new("pdftotext")
            .args([&pdf.to_string_lossy(), "-"])
            .output()
            .ok()?;

        if !output.status.success() {
            return None;
        }
        Some(String::from_utf8_lossy(&output.stdout).to_string())
    })
    .await
    .ok()
    .flatten()
}

pub async fn extract_full_digital_text_layout(pdf_path: &Path) -> Option<String> {
    let pdf = pdf_path.to_path_buf();
    tokio::task::spawn_blocking(move || {
        let output = std::process::Command::new("pdftotext")
            .args(["-layout", &pdf.to_string_lossy(), "-"])
            .output()
            .ok()?;

        if !output.status.success() {
            return None;
        }
        Some(String::from_utf8_lossy(&output.stdout).to_string())
    })
    .await
    .ok()
    .flatten()
}

fn detect_column_gutter(lines: &[&str]) -> Option<usize> {
    let long_lines: Vec<&str> = lines.iter().filter(|l| l.len() > 50).copied().collect();
    if long_lines.len() < 5 {
        return None;
    }
    let mut best_col = None;
    let mut max_score = 0;
    for col in 40..80 {
        let space_count = long_lines
            .iter()
            .filter(|l| l.len() <= col || l.as_bytes().get(col).copied() == Some(b' '))
            .count();
        let ratio = space_count as f64 / long_lines.len() as f64;
        if ratio > 0.80 {
            let both_sides = long_lines
                .iter()
                .filter(|l| {
                    l[..col.min(l.len())].trim().len() > 3
                        && l.len() > col
                        && l[col..].trim().len() > 3
                })
                .count();
            if both_sides >= 8 && space_count > max_score {
                max_score = space_count;
                best_col = Some(col);
            }
        }
    }
    best_col
}

fn split_layout_page_columns(pg: &str, gutter: usize) -> String {
    let mut left = Vec::new();
    let mut right = Vec::new();
    for l in pg.lines() {
        if l.len() > gutter {
            left.push(l[..gutter].trim_end());
            right.push(l[gutter..].trim_end());
        } else {
            left.push(l.trim_end());
        }
    }
    let mut out = left.join("\n");
    out.push('\n');
    out.push_str(&right.join("\n"));
    out
}

static REFS_LAYOUT_HEADER_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?im)^\s*(?:(?:\d+|[IVXLCDM]+)\.?\s*)?(?:references|bibliography)\b").unwrap()
});

pub fn find_references_section_layout(text: &str) -> Option<String> {
    let pages: Vec<&str> = text.split('\x0c').collect();
    let ref_page_idx = pages
        .iter()
        .position(|p| REFS_HEADER_RE.is_match(p) || REFS_LAYOUT_HEADER_RE.is_match(p))?;

    let mut cleaned_pages = Vec::new();
    for (idx, pg) in pages[ref_page_idx..].iter().enumerate() {
        let lines: Vec<&str> = pg.lines().collect();
        if idx == 0
            && let Some(hdr_line) = lines.iter().find(|l| REFS_HEADER_RE.is_match(l))
        {
            let indent = hdr_line.chars().take_while(|c| c.is_whitespace()).count();
            if indent >= 35 {
                let min_col = indent.saturating_sub(8);
                let col_lines: Vec<String> = lines
                    .iter()
                    .map(|l| {
                        if l.len() > min_col {
                            l[min_col..].trim_end().to_string()
                        } else {
                            String::new()
                        }
                    })
                    .collect();
                cleaned_pages.push(col_lines.join("\n"));
                continue;
            }
        }
        if let Some(gutter) = detect_column_gutter(&lines) {
            cleaned_pages.push(split_layout_page_columns(pg, gutter));
            continue;
        }
        cleaned_pages.push(pg.to_string());
    }
    let combined = cleaned_pages.join("\n\x0c\n");
    find_references_section(&combined)
}

pub use super::refs_ocr::*;

#[cfg(test)]
#[path = "refs_extractor_tests.rs"]
mod tests;
