use regex::Regex;
use std::path::Path;
use std::sync::LazyLock;

pub(crate) use super::refs_section::fallback_tail_section;
pub use super::refs_section::{
    extract_full_digital_text, extract_full_digital_text_layout, find_references_section,
    find_references_section_layout,
};
pub(crate) use super::refs_segment::{SegmentationStyle, detect_segmentation_style};
pub use super::refs_segment::{
    clean_and_unwrap_reference, has_high_math_density, has_plausible_citation_tokens,
    is_plausible_reference, segment_reference_items, unspace_letter_spaced_text,
};

pub(crate) static BRACKETED_ITEM_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^\s*(?:\[\s*(?:(?:\d{1,3}|[A-Za-z0-9+]{1,8})\s*\]|\d{1,3}\s*[1lI|]\s+\p{Lu})|\{\s*\d{1,3}\s*[\]\}]|\(\s*\d{1,3}\s*[\]\)]|[\[|I1]\s*[A-Za-z0-9+]{1,8}\s*[\]|Il1]\s+\p{Lu})\s*").unwrap()
});

pub(crate) static NUMBERED_ITEM_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^\s*(?:[.]\s*)?(?P<num>(?:\d(?:\s+\d)*|\d{1,3})|(?:[Il]{1,2}\s*\d{0,2})|(?:IO)|(?:1I)|(?:[\[(]?[A-Za-z]?\d{1,3}[\])]?))\s*(?:[.,:)\]])\s*(?:[.]\s*)?(?P<rest>(?:\p{Lu}|(?:de|van|von|der|den)\s+(?:(?:de|van|von|der|den)\s+)*\p{Lu}).*)").unwrap()
});

static DOCUMENT_TAIL_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^\s*(?:(?:\(?\s*)?received\s*(?:[\d/a-z]+|\d+\s+[a-z]+)|accepted\s*(?:[\d/a-z]+|\d+\s+[a-z]+)|revised\s*(?:form|[\d/a-z]+|\d+\s+[a-z]+|\b)|communicated\s+by|editor\s*:|©|\(c\)\s*\d{4}|this\s+content\s+downloaded\s+from|all\s+use\s+subject\s+to\s+jstor|jstor\.org/stable|license\s+or\s+copyright\s+restrictions|figure\s+\d+|fig\.\s*\d+|author(?:['’]?s|\(s\))?\s+address|address(?:\s+of\s+the\s+authors?)?:?|printed\s+in\s+[a-z]+).*").unwrap()
});

static INSTITUTION_FOOTER_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^[A-Z0-9\s,.-]+(?:COLLEGE|UNIVERSITY|LABORATORY|INSTITUTE|DEPARTMENT)[A-Z0-9\s,.-]*$",
    )
    .unwrap()
});

pub(crate) fn is_document_tail(line: &str) -> bool {
    DOCUMENT_TAIL_RE.is_match(line) || INSTITUTION_FOOTER_RE.is_match(line)
}

static RUNNING_HEADER_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^\s*(?:\d{1,4}\s+[A-Z0-9\s,.-]+|[A-Z0-9\s,.-]+\s+\d{1,4})\s*$").unwrap()
});

pub(crate) fn is_year_line(t: &str) -> bool {
    if let Ok(val) = t.parse::<u32>() {
        (1800..=2099).contains(&val)
    } else {
        false
    }
}

pub(crate) fn is_running_header(line: &str) -> bool {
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

pub(crate) static YEAR_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\b(18\d{2}|19\d{2}|20[0-2]\d|2030)[a-zA-Z]?\b").unwrap());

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
    let section = if let Some(sec) = find_references_section(text) {
        sec
    } else {
        let tail = fallback_tail_section(text);
        let lines: Vec<&str> = tail.lines().collect();
        if detect_segmentation_style(&lines) == SegmentationStyle::HangingIndent {
            return Vec::new();
        }
        tail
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

pub use super::refs_ocr::*;

#[cfg(test)]
#[path = "refs_extractor_tests.rs"]
mod tests;
