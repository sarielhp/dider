//! LaTeX embedded bibliography (`\begin{thebibliography}`) extractor and parser.

use crate::pdf_refs_parser::ParsedReference;
use regex::Regex;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

static THEBIBLIOGRAPHY_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?is)\\begin\{thebibliography\}\s*(?:\{[^}]*\})?(.*?)\\end\{thebiblio(?:graphy|graph)\}",
    )
    .unwrap()
});

static BIBITEM_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\\bibitem\s*(?:\[(?P<label>[^\]]*)\])?\s*\{(?P<key>[^}]+)\}").unwrap()
});

static STYLED_CMD_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?s)\\text(?:it|sl)\{([^}]+)\}|\\emph\{([^}]+)\}|\{\\(?:it|sl|em)\s+([^}]+)\}")
        .unwrap()
});

static QUOTED_CMD_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?s)``([^'"]{5,})''|["“]([^"”]{5,})["”]"#).unwrap());

static YEAR_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b(19\d{2}|20\d{2})\b").unwrap());

static VOL_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\\textbf\{([0-9A-Za-z]+)\}|\{\\bf\s+([0-9A-Za-z]+)\}|\bvol\.?\s*([0-9A-Za-z]+)",
    )
    .unwrap()
});

/// A bare volume followed by its year: `59 (2022)`.
static BARE_VOL_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\b(\d{1,4})\s*\(\s*(?:19|20)\d{2}\s*\)").unwrap());

static ISSUE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:no\.?~?\s*|issue\s*|number\s*|#\s*)(\d+(?:\s*[-–—]\s*\d+)?)").unwrap()
});

static PAGES_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:(?:pp\.?|pages|p\.)\s*)?(\d{1,5}\s*(?:--|-|–|—)\s*\d{1,5})").unwrap()
});

static VOL_STRIP_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\\textbf\{[^}]+\}|\{\\bf\s+[^}]+\}|\bvol\.?\s*[0-9A-Za-z]+").unwrap()
});

static ISSUE_STRIP_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:no\.?~?\s*|issue\s*|number\s*|#\s*)(\d+(?:\s*[-–—]\s*\d+)?)").unwrap()
});

static PAGES_STRIP_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:(?:pp\.?|pages|p\.)\s*)?\d{1,5}\s*(?:--|-|–|—)\s*\d{1,5}").unwrap()
});

static ARXIV_STRIP_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)arXiv:?\s*(?:[0-9]{4}\.[0-9]{4,5}(?:v\d+)?|[a-z-]+(?:\.[a-z]{2})?/[0-9]{7}(?:v\d+)?)",
    )
    .unwrap()
});

static DOI_STRIP_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:https?://[^\s]+|doi:\s*[^\s,]+|10\.\d{4,9}/[^\s,]+)").unwrap()
});

#[derive(Debug, Clone, PartialEq)]
pub struct ExtractedBibitem {
    pub key: String,
    pub label: Option<String>,
    pub raw: String,
}

pub fn has_thebibliography(tex_path: &Path) -> anyhow::Result<bool> {
    Ok(extract_thebibliography_content(tex_path)?.is_some())
}

pub fn extract_thebibliography_content(tex_path: &Path) -> anyhow::Result<Option<String>> {
    if !tex_path.exists() {
        anyhow::bail!("LaTeX document not found: {}", tex_path.display());
    }
    let canonical = tex_path.canonicalize()?;
    let root_dir = canonical.parent().unwrap_or(Path::new(".")).to_path_buf();
    let mut visited = std::collections::HashSet::new();
    Ok(find_content_recursive(
        &canonical,
        &root_dir,
        0,
        &mut visited,
    ))
}

fn find_content_recursive(
    path: &Path,
    root_dir: &Path,
    depth: usize,
    visited: &mut std::collections::HashSet<PathBuf>,
) -> Option<String> {
    if depth > crate::latex_parser::LatexParser::MAX_INCLUDE_DEPTH {
        return None;
    }
    if !path.exists() {
        return None;
    }
    let Ok(canonical) = path.canonicalize() else {
        return None;
    };
    if !canonical.starts_with(root_dir) || !visited.insert(canonical.clone()) {
        return None;
    }

    let Ok(raw) = std::fs::read_to_string(&canonical) else {
        return None;
    };

    // Comments are stripped first so a commented-out `\begin{thebibliography}`
    // (or a commented `\input`) is never mistaken for a live one.
    let content = crate::latex_parser::strip_latex_comments(&raw);
    drop(raw);

    if let Some(caps) = THEBIBLIOGRAPHY_RE.captures(&content) {
        return caps.get(1).map(|m| m.as_str().to_string());
    }

    let including_dir = canonical.parent().unwrap_or(root_dir);
    for cap in crate::latex_parser::INCLUDE_RE.captures_iter(&content) {
        let Some(inc_path) =
            crate::latex_parser::resolve_tex_resource(root_dir, including_dir, &cap[1], "tex")
        else {
            continue;
        };
        if let Some(found) = find_content_recursive(&inc_path, root_dir, depth + 1, visited) {
            return Some(found);
        }
    }

    None
}

pub fn extract_bibitem_entries_from_content(content: &str) -> Vec<ExtractedBibitem> {
    let mut matches = Vec::new();
    for cap in BIBITEM_RE.captures_iter(content) {
        if let (Some(m), Some(key_match)) = (cap.get(0), cap.name("key")) {
            let key = key_match.as_str().trim().to_string();
            let label = cap.name("label").map(|l| l.as_str().trim().to_string());
            matches.push((m.start(), m.end(), key, label));
        }
    }

    let mut entries = Vec::with_capacity(matches.len());
    for i in 0..matches.len() {
        let (_, end, ref key, ref label) = matches[i];
        let next_start = if i + 1 < matches.len() {
            matches[i + 1].0
        } else {
            content.len()
        };
        let slice = &content[end..next_start];
        let cleaned = clean_bibitem_raw_text(slice);
        if !key.is_empty() {
            entries.push(ExtractedBibitem {
                key: key.clone(),
                label: label.clone(),
                raw: cleaned,
            });
        }
    }
    entries
}

fn clean_bibitem_raw_text(slice: &str) -> String {
    let mut out = String::with_capacity(slice.len());
    for line in slice.lines() {
        let stripped = crate::latex_parser::strip_latex_comment(line);
        let trimmed = stripped.trim();
        if !trimmed.is_empty() {
            if !out.is_empty() {
                out.push(' ');
            }
            out.push_str(trimmed);
        }
    }
    out
}

pub fn parse_latex_bibitem(item: &ExtractedBibitem) -> ParsedReference {
    let unglued = crate::matcher::Matcher::repair_glued_and(&item.raw);
    let repaired = crate::pdf_refs_parser::repair_common_ocr_tokens(&unglued);
    let raw_clean = repaired.trim().to_string();

    let doi = crate::pdf_extractor::extract_doi(&raw_clean)
        .or_else(|| crate::matcher::Matcher::extract_doi_from_url(&raw_clean));
    let arxiv_id = crate::pdf_refs_parser::extract_arxiv_id(&raw_clean);
    let is_informal = crate::pdf_refs_parser::INFORMAL_RE.is_match(&raw_clean)
        || raw_clean.to_lowercase().contains("work in progress")
        || raw_clean.to_lowercase().contains("working paper");

    if let Some((authors, title, venue, after_title)) = split_styled_bibitem(&raw_clean) {
        let (tail_venue, volume, pages, year) = parse_latex_after_title(&after_title, &raw_clean);
        let venue = venue.map_or(tail_venue, |v| Some(v.finish(&after_title)));
        return ParsedReference {
            raw: raw_clean,
            key: Some(item.key.clone()),
            label: item.label.clone(),
            authors,
            year,
            title: Some(title),
            venue,
            volume,
            pages,
            doi,
            arxiv_id,
            is_informal,
        };
    }

    let mut parsed = crate::pdf_refs_parser::parse_reference(&raw_clean);
    parsed.key = Some(item.key.clone());
    if item.label.is_some() {
        parsed.label = item.label.clone();
    }
    parsed
}

/// A styled venue (`Authors, Title, {\it Journal} 59 (2022), 1--2`) and
/// whether it was introduced by `in` (a book or proceedings title).
struct StyledVenue {
    name: String,
    after_in: bool,
}

impl StyledVenue {
    /// Appends a series qualifier that follows the styled journal name,
    /// e.g. `Ser.~A` in `{\it J. Combin. Theory} Ser.~A 52 (1989)`.
    fn finish(self, after: &str) -> String {
        if self.after_in {
            return self.name;
        }
        match extract_latex_venue(after) {
            Some(extra) if !extra.starts_with(|c: char| c.is_ascii_digit()) => {
                format!("{} {extra}", self.name)
            }
            _ => self.name,
        }
    }
}

type StyledSplit = (Option<String>, String, Option<StyledVenue>, String);

/// Splits a bibitem around its styled segment. In the AMS layout the styled
/// segment is the title; when a plain title precedes it instead, the styled
/// segment is the venue.
fn split_styled_bibitem(raw: &str) -> Option<StyledSplit> {
    let (before, styled, after) = extract_styled_title_and_authors(raw)?;
    let Some((authors, title, after_in)) = split_authors_and_title(&before) else {
        return Some((
            clean_bibitem_authors(&before),
            clean_bibitem_title(&styled),
            None,
            after,
        ));
    };
    // Keep a trailing abbreviation period (`Soc.`), unlike a title.
    let name = styled.trim().trim_end_matches(',').trim().to_string();
    let venue = (!ARXIV_STRIP_RE.is_match(&name)).then_some(StyledVenue { name, after_in });
    Some((Some(authors), title, venue, after))
}

/// Recognizes `Authors, Title[, in]` before a styled venue: author segments
/// carry initials, and the title is every later segment without them.
fn split_authors_and_title(before: &str) -> Option<(String, String, bool)> {
    let mut segments = split_top_level_commas(before);
    let after_in = segments
        .last()
        .is_some_and(|s| s.eq_ignore_ascii_case("in"));
    if after_in {
        segments.pop();
    }
    if let Some(last) = segments.last_mut()
        && let Some(stripped) = last.strip_suffix(" in")
    {
        *last = stripped.trim_end().to_string();
    }
    let last_name = segments.iter().rposition(|s| is_name_segment(s))?;
    let title = segments[last_name + 1..].join(", ");
    let title = clean_bibitem_title(&title);
    if title.len() < 4 {
        return None;
    }
    let authors = bibtex_author_list(&segments[..=last_name].join(", "));
    Some((authors, title, after_in))
}

static NAME_INITIAL_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?:^|[\s~.\-])\p{Lu}\p{Ll}?\.(?:$|[\s~\-]|\p{Lu})|\bet\s+al\b").unwrap()
});

fn is_name_segment(segment: &str) -> bool {
    NAME_INITIAL_RE.is_match(segment)
}

/// Splits on commas outside braces and math mode.
fn split_top_level_commas(text: &str) -> Vec<String> {
    let mut segments = Vec::new();
    let mut current = String::new();
    let (mut depth, mut in_math) = (0usize, false);
    for c in text.chars() {
        match c {
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            '$' => in_math = !in_math,
            ',' if depth == 0 && !in_math => {
                segments.push(std::mem::take(&mut current).trim().to_string());
                continue;
            }
            _ => {}
        }
        current.push(c);
    }
    segments.push(current.trim().to_string());
    segments.retain(|s| !s.is_empty());
    segments
}

/// Returns the raw text before, inside, and after the first styled segment.
fn extract_styled_title_and_authors(raw: &str) -> Option<(String, String, String)> {
    let (m_start, m_end, title_text) = if let Some(caps) = STYLED_CMD_RE.captures(raw) {
        let m = caps.get(0)?;
        let title = caps
            .get(1)
            .or_else(|| caps.get(2))
            .or_else(|| caps.get(3))?
            .as_str();
        (m.start(), m.end(), title.to_string())
    } else {
        let caps = QUOTED_CMD_RE.captures(raw)?;
        let m = caps.get(0)?;
        let title = caps.get(1).or_else(|| caps.get(2))?.as_str();
        (m.start(), m.end(), title.to_string())
    };

    let before = raw[..m_start].trim();
    let after = raw[m_end..].trim();

    let after_clean = after
        .trim_start_matches(|c: char| {
            c == ',' || c == '.' || c == ':' || c == ';' || c.is_whitespace()
        })
        .to_string();

    Some((before.to_string(), title_text, after_clean))
}

fn clean_bibitem_authors(before: &str) -> Option<String> {
    let trimmed = before
        .trim()
        .trim_end_matches(|c: char| {
            c == ',' || c == '.' || c == ':' || c == ';' || c.is_whitespace()
        })
        .trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(bibtex_author_list(trimmed))
    }
}

static INITIALS_ONLY_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(?:\p{Lu}\p{Ll}?\.[\s~\-]*)+$").unwrap());

/// Rewrites `A. One, B. Two, and C. Three` as BibTeX's `A. One and B. Two
/// and C. Three`, keeping inverted `Last, F.` names together.
fn bibtex_author_list(text: &str) -> String {
    let mut names: Vec<String> = Vec::new();
    for segment in split_top_level_commas(text) {
        let segment = segment.strip_prefix("and ").unwrap_or(&segment).trim();
        if INITIALS_ONLY_RE.is_match(segment)
            && let Some(last) = names.last_mut()
        {
            last.push_str(", ");
            last.push_str(segment);
            continue;
        }
        names.extend(segment.split(" and ").map(|n| n.trim().to_string()));
    }
    names.retain(|n| !n.is_empty());
    names.join(" and ")
}

fn clean_bibitem_title(title: &str) -> String {
    title
        .trim()
        .trim_matches(|c: char| c == '"' || c == '“' || c == '”' || c == '.' || c == ',')
        .trim()
        .to_string()
}

fn parse_latex_after_title(
    after_title: &str,
    full_raw: &str,
) -> (
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
) {
    let year = extract_latex_year(after_title).or_else(|| extract_latex_year(full_raw));

    let volume = VOL_RE
        .captures(after_title)
        .and_then(|caps| {
            caps.get(1)
                .or_else(|| caps.get(2))
                .or_else(|| caps.get(3))
                .map(|m| m.as_str().to_string())
        })
        .or_else(|| {
            BARE_VOL_RE
                .captures(after_title)
                .map(|caps| caps[1].to_string())
        });

    let after_no_issue = ISSUE_RE.replace_all(after_title, " ");
    let pages = extract_latex_pages(&after_no_issue);

    let venue = extract_latex_venue(after_title);

    (venue, volume, pages, year)
}

fn extract_latex_pages(after_no_issue: &str) -> Option<String> {
    PAGES_RE
        .captures(after_no_issue)
        .and_then(|caps| caps.get(1))
        .map(|m| {
            let raw_p = m.as_str();
            let replaced = raw_p.replace(['\u{2013}', '\u{2014}'], "--");
            if let Some((left, right)) = replaced.split_once("--") {
                format!("{}--{}", left.trim(), right.trim())
            } else if let Some((left, right)) = replaced.split_once('-') {
                format!(
                    "{}--{}",
                    left.trim(),
                    right.trim().trim_start_matches('-').trim()
                )
            } else {
                raw_p.to_string()
            }
        })
}

fn extract_latex_year(text: &str) -> Option<String> {
    YEAR_RE
        .captures(text)
        .and_then(|caps| caps.get(1))
        .map(|m| m.as_str().to_string())
}

fn extract_latex_venue(after_title: &str) -> Option<String> {
    static EMPTY_PAREN_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\(\s*\)").unwrap());
    let mut v = after_title.to_string();
    v = VOL_STRIP_RE.replace_all(&v, " ").into_owned();
    v = BARE_VOL_RE.replace_all(&v, " ").into_owned();
    v = ISSUE_STRIP_RE.replace_all(&v, " ").into_owned();
    v = YEAR_RE.replace_all(&v, " ").into_owned();
    v = PAGES_STRIP_RE.replace_all(&v, " ").into_owned();
    v = ARXIV_STRIP_RE.replace_all(&v, " ").into_owned();
    v = DOI_STRIP_RE.replace_all(&v, " ").into_owned();
    v = EMPTY_PAREN_RE.replace_all(&v, " ").into_owned();

    let mut cleaned = String::new();
    let mut last_char = ' ';
    let is_punct = |c: char| matches!(c, ',' | '.' | ';' | ':');
    for c in v.chars() {
        if c.is_whitespace() {
            if !last_char.is_whitespace() {
                cleaned.push(' ');
                last_char = ' ';
            }
        } else if is_punct(c) {
            // Punctuation attaches to the preceding word: `Sci. , 6` -> `Sci.,`.
            if last_char == ' ' {
                cleaned.pop();
                last_char = cleaned.chars().last().unwrap_or(' ');
            }
            if !is_punct(last_char) && !cleaned.is_empty() {
                cleaned.push(c);
                last_char = c;
            }
        } else {
            cleaned.push(c);
            last_char = c;
        }
    }

    let trimmed = cleaned
        .trim()
        .trim_matches(|c: char| c == ',' || c == '.' || c == ';' || c == ':' || c.is_whitespace())
        .trim();

    if trimmed.is_empty() || trimmed.len() < 2 {
        None
    } else {
        Some(trimmed.to_string())
    }
}

pub fn extract_and_parse_thebibliography(tex_path: &Path) -> anyhow::Result<Vec<ParsedReference>> {
    let Some(content) = extract_thebibliography_content(tex_path)? else {
        return Ok(Vec::new());
    };
    let items = extract_bibitem_entries_from_content(&content);
    Ok(items.iter().map(parse_latex_bibitem).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_has_thebibliography_ignores_commented_block() {
        let dir = tempfile::tempdir().unwrap();
        let commented = dir.path().join("commented.tex");
        std::fs::write(
            &commented,
            concat!(
                "\\documentclass{article}\n\\begin{document}\n\\cite{a}\n",
                "% \\begin{thebibliography}{9}\n% \\bibitem{zzz} Old.\n",
                "% \\end{thebibliography}\n\\bibliography{refs}\n\\end{document}\n"
            ),
        )
        .unwrap();
        assert!(!has_thebibliography(&commented).unwrap());
        assert_eq!(extract_thebibliography_content(&commented).unwrap(), None);

        // A live environment after an escaped percent is still detected.
        let live = dir.path().join("live.tex");
        std::fs::write(
            &live,
            "100\\% \\begin{thebibliography}{9}\n\\bibitem{k} Ref. % trailing comment\n\\end{thebibliography}\n",
        )
        .unwrap();
        assert!(has_thebibliography(&live).unwrap());
        let items = extract_and_parse_thebibliography(&live).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].key.as_deref(), Some("k"));

        // Commented `\input` of a file holding the environment is ignored too.
        let inc = dir.path().join("inc.tex");
        std::fs::write(
            &inc,
            "\\begin{thebibliography}{9}\n\\bibitem{k} Ref.\n\\end{thebibliography}\n",
        )
        .unwrap();
        let outer = dir.path().join("outer.tex");
        std::fs::write(&outer, "% \\input{inc}\n\\cite{a}\n").unwrap();
        assert!(!has_thebibliography(&outer).unwrap());
    }

    #[test]
    fn test_extract_bibitem_entries_sample() {
        let content = r"
            \bibitem{Doe26} J. Doe, \textit{Working draft on geometric data structures}, 2026.
            % ignore this comment
            \bibitem[BBHS]{BBHS25}
            M.-F. Balcan et al., \textit{Reliable and robust learning}, arXiv:2504.08377, 2025.
        ";
        let entries = extract_bibitem_entries_from_content(content);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].key, "Doe26");
        assert_eq!(entries[0].label, None);
        assert!(entries[0].raw.contains("Working draft"));

        assert_eq!(entries[1].key, "BBHS25");
        assert_eq!(entries[1].label, Some("BBHS".to_string()));
        assert!(entries[1].raw.contains("arXiv:2504.08377"));
    }

    #[test]
    fn test_parse_latex_bibitem_math_paper() {
        let item = ExtractedBibitem {
            key: "BP90".to_string(),
            label: None,
            raw: "I. B\\'ar\\'any and M. Perles, \\textit{The Carath\\'eodory number for the $k$-core}, Combinatorica \\textbf{10} (1990), no.~2, 185--194.".to_string(),
        };
        let parsed = parse_latex_bibitem(&item);
        assert_eq!(parsed.key, Some("BP90".to_string()));
        assert_eq!(
            parsed.authors,
            Some("I. B\\'ar\\'any and M. Perles".to_string())
        );
        assert_eq!(
            parsed.title,
            Some("The Carath\\'eodory number for the $k$-core".to_string())
        );
        assert_eq!(parsed.year, Some("1990".to_string()));
        assert_eq!(parsed.volume, Some("10".to_string()));
        assert_eq!(parsed.pages, Some("185--194".to_string()));
        assert_eq!(parsed.venue, Some("Combinatorica".to_string()));
    }

    #[test]
    fn test_parse_latex_bibitem_arxiv() {
        let item = ExtractedBibitem {
            key: "BBHS25".to_string(),
            label: None,
            raw: "M.-F. Balcan, A. Blum, S. Hanneke, and P. Sharma, \\textit{Reliable and robust learning}, arXiv:2504.08377, 2025.".to_string(),
        };
        let parsed = parse_latex_bibitem(&item);
        assert_eq!(parsed.key, Some("BBHS25".to_string()));
        assert_eq!(parsed.arxiv_id, Some("2504.08377".to_string()));
        assert_eq!(parsed.year, Some("2025".to_string()));
        assert_eq!(
            parsed.title,
            Some("Reliable and robust learning".to_string())
        );
    }

    #[test]
    fn test_parse_latex_bibitem_informal() {
        let item = ExtractedBibitem {
            key: "Doe26".to_string(),
            label: None,
            raw: "J. Doe, \\textit{Working draft}, work in progress, preprint, February 2026."
                .to_string(),
        };
        let parsed = parse_latex_bibitem(&item);
        assert!(parsed.is_informal);
        assert_eq!(parsed.key, Some("Doe26".to_string()));
        assert_eq!(parsed.year, Some("2026".to_string()));
    }

    #[test]
    fn test_parse_latex_after_title_unicode_dashes() {
        let (_, vol, pages_en, yr) =
            parse_latex_after_title("Journal of Fun, vol. 5, pp. 10\u{2013}25, 2024", "");
        assert_eq!(pages_en, Some("10--25".to_string()));
        assert_eq!(vol, Some("5".to_string()));
        assert_eq!(yr, Some("2024".to_string()));

        let (_, _, pages_em, _) =
            parse_latex_after_title("Proc. Example Conf., pages 100\u{2014}125, 2023", "");
        assert_eq!(pages_em, Some("100--125".to_string()));

        let (_, _, pages_hyphen, _) =
            parse_latex_after_title("Annals of Tests, pp. 45-67, 2022", "");
        assert_eq!(pages_hyphen, Some("45--67".to_string()));
    }

    fn parse_raw(raw: &str) -> ParsedReference {
        parse_latex_bibitem(&ExtractedBibitem {
            key: "k".to_string(),
            label: None,
            raw: raw.to_string(),
        })
    }

    #[test]
    fn test_parse_latex_bibitem_styled_journal() {
        let parsed = parse_raw(
            "I. B\\'ar\\'any and G. Kalai, Helly-type problems, {\\it Bull. Amer. Math. Soc.} 59 (2022), 471--502.",
        );
        assert_eq!(
            parsed.authors.as_deref(),
            Some("I. B\\'ar\\'any and G. Kalai")
        );
        assert_eq!(parsed.title.as_deref(), Some("Helly-type problems"));
        assert_eq!(parsed.venue.as_deref(), Some("Bull. Amer. Math. Soc."));
        assert_eq!(parsed.volume.as_deref(), Some("59"));
        assert_eq!(parsed.year.as_deref(), Some("2022"));
        assert_eq!(parsed.pages.as_deref(), Some("471--502"));
    }

    #[test]
    fn test_parse_latex_bibitem_styled_book_and_arxiv() {
        let book = parse_raw(
            "P. K. Agarwal and K. Varadarajan, Geometric Approximation via Coresets, in {\\it Combinatorial and Computational Geometry}, J. E. Goodman (editor), Cambridge University Press, 2005.",
        );
        assert_eq!(
            book.title.as_deref(),
            Some("Geometric Approximation via Coresets")
        );
        assert_eq!(
            book.venue.as_deref(),
            Some("Combinatorial and Computational Geometry")
        );

        let arxiv = parse_raw(
            "M.-F.~Balcan, A.~Blum, and P.~Sharma, Reliable and Robust Learning, in \\emph{arXiv:2504.08377}, 2025.",
        );
        assert_eq!(
            arxiv.authors.as_deref(),
            Some("M.-F.~Balcan and A.~Blum and P.~Sharma")
        );
        assert_eq!(arxiv.title.as_deref(), Some("Reliable and Robust Learning"));
        assert_eq!(arxiv.venue, None);
        assert_eq!(arxiv.arxiv_id.as_deref(), Some("2504.08377"));
    }

    #[test]
    fn test_bibtex_author_list_keeps_inverted_names() {
        assert_eq!(bibtex_author_list("Birch, B. J."), "Birch, B. J.");
        assert_eq!(
            bibtex_author_list("Birch, B. J., and Tuza, Z."),
            "Birch, B. J. and Tuza, Z."
        );
        assert_eq!(
            bibtex_author_list("A. One, B. Two and C. Three"),
            "A. One and B. Two and C. Three"
        );
    }

    #[test]
    fn test_arxiv_strip_re_matches_old_style_subcategory() {
        let out = ARXIV_STRIP_RE.replace_all("preprint arXiv:math.GT/0309136v2, 2003", "");
        assert!(!out.contains("math.GT"), "got {out:?}");
    }
}

#[cfg(test)]
#[path = "latex_extract_bug_hunt_tests.rs"]
mod bug_hunt_tests;
