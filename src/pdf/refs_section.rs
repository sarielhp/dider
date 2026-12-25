use regex::Regex;
use std::path::Path;
use std::sync::LazyLock;

static REFS_HEADER_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?im)^\s*(?:(?:\d+|[IVXLCDM]+)\.?\s*)?(?P<hdr>references(?:\s+and\s+notes)?|bibliograph(?:y|ie)|schrifttum|literatur(?:verzeichnis)?|works cited|literature(?:\s+cited)?|l\s*i\s*t\s*e\s*r\s*a\s*t\s*u\s*r\s*e(?:\s+c\s*i\s*t\s*e\s*d)?|r\s*e\s*f\s*e\s*r\s*e\s*n\s*c\s*e\s*s|r\s*e\s*[fephbr&]{2,5}\s*e\s*n\s*[ceg]\s*e\s*s|b\s*i\s*b\s*l\s*i\s*o\s*g\s*r\s*a\s*p\s*h\s*y)\s*[:.]?\s*$|(?m)(?:^|.*?[a-z0-9\-—]\s+)(?:(?:\d+|[IVXLCDM]+)\.?\s*)?(?P<hdr2>References(?:\s+and\s+[Nn]otes)?|REFERENCES(?:\s+AND\s+NOTES)?|Bibliography|BIBLIOGRAPHY|Works\s+Cited|WORKS\s+CITED)\s*[:.]?(?:\s*$|\s+(?:\[\s*(?:\d{1,3}|[A-Za-z0-9+]{1,8})\s*\]|\d{1,3}\s*[.,\]\)]|[A-Z][a-z]+,\s+[A-Z]))").unwrap()
});

static TERM_ANCHOR_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?im)^\s*(?:(?:author\s+|subject\s+)?index(?:\s+.*)?|appendix(?:\s+.*)?|appendices.*|(?:[A-Z]|\d+)\.\s+(?:proofs?|supplementary|additional).*|supplementary materials?.*|supplemental materials?.*|this\s+content\s+downloaded\s+from.*|all\s+use\s+subject\s+to\s+jstor.*)$").unwrap()
});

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

pub(crate) fn fallback_tail_section(text: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let total = lines.len();
    let tail_start = total.saturating_sub(150);
    lines[tail_start..].join("\n")
}

pub async fn extract_full_digital_text(pdf_path: &Path) -> Option<String> {
    let pdf = crate::pdf_extractor::cli_path_arg(pdf_path);
    tokio::task::spawn_blocking(move || {
        let output = std::process::Command::new("pdftotext")
            .arg(&pdf)
            .arg("-")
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
    let pdf = crate::pdf_extractor::cli_path_arg(pdf_path);
    tokio::task::spawn_blocking(move || {
        let output = std::process::Command::new("pdftotext")
            .arg("-layout")
            .arg(&pdf)
            .arg("-")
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
