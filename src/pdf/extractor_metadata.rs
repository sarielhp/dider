use regex::Regex;
use std::sync::LazyLock;

static DOI_EXTRACT_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\b10\.\d{4,9}/[-._;()/:A-Za-z0-9]+").unwrap());

static JSTOR_STABLE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)jstor\.org/stable/([0-9]+)").unwrap());

static JSTOR_AUTHOR_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?im)^\s*author(?:\(s\))?\s*:\s*(.+)$").unwrap());

pub fn extract_doi(text: &str) -> Option<String> {
    for mat in DOI_EXTRACT_RE.find_iter(text) {
        let raw = mat.as_str();
        let cleaned = clean_extracted_doi(raw);
        if !cleaned.is_empty() {
            return Some(cleaned);
        }
    }
    if let Some(caps) = JSTOR_STABLE_RE.captures(text) {
        return Some(format!("10.2307/{}", &caps[1]));
    }
    None
}

fn clean_extracted_doi(doi: &str) -> String {
    let mut s = doi.trim();
    // A DOI value never contains "http" after its prefix: a following
    // URL glued onto the DOI truncates here ("...2017.7.https://..."
    // becomes "...2017.7"), and the trailing "." strip below removes
    // the sentence dot that preceded it (a DOI never ends ".").
    if let Some(pos) = s
        .as_bytes()
        .windows(4)
        .position(|w| w.eq_ignore_ascii_case(b"http"))
    {
        s = &s[..pos];
    }
    while let Some(last) = s.chars().last() {
        let unbalanced_paren = last == ')' && s.matches('(').count() < s.matches(')').count();
        if matches!(last, '.' | ',' | ';' | ':' | '/') || unbalanced_paren {
            s = &s[..s.len() - last.len_utf8()];
        } else {
            break;
        }
    }
    s.trim_end().to_string()
}

static ARXIV_PREFIX_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\barxiv:\s*([0-9]{4}\.[0-9]{4,5}(?:v[0-9]+)?|[a-z-]+(?:\.[a-z]{2})?/[0-9]{7}(?:v[0-9]+)?)")
        .unwrap()
});

static ARXIV_URL_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)arxiv\.org/(?:abs|pdf)/([0-9]{4}\.[0-9]{4,5}(?:v[0-9]+)?|[a-z-]+(?:\.[a-z]{2})?/[0-9]{7}(?:v[0-9]+)?)")
        .unwrap()
});

pub fn extract_arxiv_id(text: &str) -> Option<String> {
    if let Some(caps) = ARXIV_PREFIX_RE.captures(text) {
        return Some(caps[1].trim().to_string());
    }
    if let Some(caps) = ARXIV_URL_RE.captures(text) {
        return Some(caps[1].trim().to_string());
    }
    None
}

static ABSTRACT_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\babstract\b").unwrap());

fn try_extract_jstor_metadata(text: &str) -> Option<(Option<String>, Option<String>)> {
    if !text.contains("jstor.org") && !text.contains("JSTOR") {
        return None;
    }
    let caps = JSTOR_AUTHOR_RE.captures(text)?;
    let author_match = caps.get(1)?;
    let author_line_start = caps.get(0)?.start();

    let pre_author = &text[..author_line_start];
    let title_lines: Vec<&str> = pre_author
        .lines()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty() && !is_noise_header_line(l))
        .collect();

    let title = if title_lines.is_empty() {
        None
    } else {
        Some(title_lines.join(" "))
    };

    let raw_author = author_match.as_str().trim();
    let author = if raw_author.is_empty() {
        None
    } else {
        Some(clean_author_header_line(raw_author))
    };

    Some((title, author))
}

pub fn extract_title_and_author(text: &str) -> (Option<String>, Option<String>) {
    if let Some(meta) = try_extract_jstor_metadata(text) {
        return meta;
    }

    let pre_text = if let Some(mat) = ABSTRACT_RE.find(text) {
        &text[..mat.start()]
    } else {
        text
    };

    let lines: Vec<&str> = pre_text
        .lines()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty())
        .collect();
    if lines.is_empty() {
        return (None, None);
    }

    let candidate_lines: Vec<&str> = lines
        .iter()
        .enumerate()
        .filter(|(idx, l)| {
            if is_noise_header_line(l) {
                return false;
            }
            if l.split_whitespace().count() == 1 && idx + 1 < lines.len() {
                let next_lower = lines[idx + 1].to_lowercase();
                if is_noise_header_line(&next_lower)
                    || is_journal_or_date_banner(&next_lower)
                    || next_lower.starts_with("vol.")
                    || next_lower.starts_with("math.")
                {
                    return false;
                }
            }
            true
        })
        .map(|(_, l)| *l)
        .collect();

    if candidate_lines.is_empty() {
        return (None, None);
    }

    let (raw_title, raw_author) = parse_candidate_title_and_author(&candidate_lines);
    let title = raw_title.split_whitespace().collect::<Vec<_>>().join(" ");
    let author = raw_author.map(clean_author_header_line);

    (Some(title), author)
}

fn parse_candidate_title_and_author<'a>(lines: &[&'a str]) -> (String, Option<&'a str>) {
    if lines.len() > 1 && is_author_header_candidate(lines[0], lines[1]) {
        let author = lines[0];
        let mut title_lines = vec![
            lines[1]
                .trim_end_matches(['*', '†', '‡', '1', '2', ' '])
                .trim(),
        ];
        let mut idx = 2;
        while idx < lines.len()
            && is_title_continuation(title_lines.last().unwrap_or(&""), lines[idx])
        {
            title_lines.push(
                lines[idx]
                    .trim_end_matches(['*', '†', '‡', '1', '2', ' '])
                    .trim(),
            );
            idx += 1;
        }
        (title_lines.join(" "), Some(author))
    } else {
        let mut title_lines = vec![
            lines[0]
                .trim_end_matches(['*', '†', '‡', '1', '2', ' '])
                .trim(),
        ];
        let mut idx = 1;
        while idx < lines.len()
            && is_title_continuation(title_lines.last().unwrap_or(&""), lines[idx])
        {
            title_lines.push(
                lines[idx]
                    .trim_end_matches(['*', '†', '‡', '1', '2', ' '])
                    .trim(),
            );
            idx += 1;
        }
        let author = lines.get(idx).copied();
        (title_lines.join(" "), author)
    }
}

fn is_author_header_candidate(first: &str, second: &str) -> bool {
    let s_lower = second.trim().to_lowercase();
    let is_strong_title = s_lower.starts_with("on the ")
        || s_lower.starts_with("on a ")
        || s_lower.starts_with("the ")
        || s_lower.starts_with("a ")
        || s_lower.starts_with("an ");
    if !is_strong_title {
        return false;
    }
    let words: Vec<&str> = first.split_whitespace().collect();
    words.len() >= 2
        && words.len() <= 4
        && words
            .iter()
            .all(|w| w.chars().all(|c| c.is_alphabetic() || c == '.'))
}

fn is_title_continuation(first: &str, second: &str) -> bool {
    let s_trim = second.trim();
    if s_trim.starts_with("By ") || s_trim.starts_with("by ") {
        return false;
    }
    let f_trim = first.trim();
    let ends_with_connector = [
        "with", "of", "in", "for", "and", "on", "to", "a", "the", "by", "from", "over", "or", "-",
        ",",
    ]
    .iter()
    .any(|w| {
        f_trim.to_lowercase().ends_with(&format!(" {w}"))
            || f_trim.ends_with('-')
            || f_trim.ends_with(',')
    });

    let s_lower = s_trim.to_lowercase();
    let starts_with_connector = s_lower.starts_with("and ")
        || s_lower.starts_with("& ")
        || s_lower.starts_with("or ")
        || ((s_lower.starts_with("in ")
            || s_lower.starts_with("for ")
            || s_lower.starts_with("on "))
            && f_trim.len() < 50);

    if ends_with_connector || starts_with_connector {
        return true;
    }

    let is_both_all_caps = f_trim
        .chars()
        .filter(|c| c.is_alphabetic())
        .all(|c| c.is_uppercase())
        && s_trim
            .chars()
            .filter(|c| c.is_alphabetic())
            .all(|c| c.is_uppercase())
        && f_trim.chars().filter(|c| c.is_alphabetic()).count() >= 5
        && s_trim.chars().filter(|c| c.is_alphabetic()).count() >= 5;

    is_both_all_caps && has_domain_title_word(&s_lower)
}

fn has_domain_title_word(s_lower: &str) -> bool {
    let words: Vec<&str> = s_lower.split_whitespace().collect();
    words.iter().any(|w| {
        matches!(
            *w,
            "graphs"
                | "graph"
                | "networks"
                | "network"
                | "algorithms"
                | "algorithm"
                | "problems"
                | "problem"
                | "geometry"
                | "convex"
                | "overlap"
                | "interval"
                | "sets"
                | "trees"
                | "structures"
                | "structure"
                | "data"
                | "linear"
                | "plane"
                | "polygons"
                | "number"
                | "bounds"
                | "complexity"
                | "theory"
                | "method"
                | "methods"
        )
    })
}

fn clean_author_header_line(line: &str) -> String {
    let mut cleaned = line
        .replace(" I ", " ")
        .replace(" 1 ", " ")
        .replace(" 2 ", " ");
    if let Some(pos) = cleaned.find("UDC ") {
        cleaned.truncate(pos);
    }
    if let Some(rest) = cleaned.strip_prefix("By ") {
        cleaned = rest.to_string();
    } else if let Some(rest) = cleaned.strip_prefix("by ") {
        cleaned = rest.to_string();
    }
    let collapsed = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    collapsed
        .trim_end_matches(['*', '†', '‡', '1', '2', '3', ' '])
        .trim()
        .to_string()
}

fn is_noise_header_line(line: &str) -> bool {
    let lower = line.to_lowercase();
    let norm = lower.split_whitespace().collect::<Vec<_>>().join(" ");
    lower.starts_with("arxiv:")
        || lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("doi:")
        || lower.starts_with("doi.org")
        || lower.starts_with("dx.doi.org")
        || lower.starts_with("proceedings of")
        || lower.starts_with("published in")
        || lower.starts_with("copyright")
        || lower.starts_with("this content downloaded")
        || lower.starts_with("all use subject to")
        || lower.starts_with("use, and is not authorised")
        || lower.starts_with("downloaded ")
        || lower.starts_with("redistribution subject to")
        || lower.contains("for your personal use")
        || lower.contains("the definitive version is")
        || lower.contains("doi.org")
        || lower.contains("siam.org")
        || is_issn_code(&lower)
        || lower
            .chars()
            .all(|c| c.is_ascii_digit() || c.is_ascii_whitespace())
        || lower.contains("springer")
        || lower.contains("elsevier")
        || lower.contains("north-holland")
        || lower.contains("academic press")
        || lower.contains("pergamon")
        || lower.contains("birkhauser")
        || lower.contains("kluwer")
        || lower.contains("ieee")
        || lower.contains("acm")
        || lower.contains("wiley")
        || lower.contains("siam")
        || lower.contains("society for industrial")
        || norm == "mathematics of computation"
        || norm == "mathematics"
        || norm == "computation"
        || norm == "mathematische"
        || norm == "annalen"
        || norm == "zeitschrift"
        || norm == "mathematische annalen"
        || is_journal_or_date_banner(&lower)
        || is_short_banner_fragment(&lower)
}

fn is_issn_code(lower: &str) -> bool {
    let b = lower.as_bytes();
    b.len() >= 9
        && b[0..4].iter().all(|c| c.is_ascii_digit())
        && b[4] == b'-'
        && b[5..9].iter().all(|c| c.is_ascii_digit())
}

fn is_journal_or_date_banner(lower: &str) -> bool {
    if lower == "information processing letters"
        || lower.starts_with("journal of ")
        || lower.starts_with("transactions on ")
        || lower.starts_with("received ")
        || lower.starts_with("revised ")
        || lower.starts_with("accepted ")
        || lower.starts_with("udc ")
    {
        return true;
    }
    let has_paren_year = (lower.contains("(19") || lower.contains("(20"))
        && (lower.contains("journal")
            || lower.contains("processing")
            || lower.contains("theory")
            || lower.contains("sciences")
            || lower.contains("pp.")
            || lower.contains('-')
            || lower.contains(','));
    if has_paren_year {
        return true;
    }
    is_month_year_banner(lower)
}

fn is_month_year_banner(lower: &str) -> bool {
    let months = [
        "january",
        "february",
        "march",
        "april",
        "may",
        "june",
        "july",
        "august",
        "september",
        "october",
        "november",
        "december",
        "spring",
        "summer",
        "fall",
        "winter",
        "autumn",
    ];
    for m in months {
        if let Some(pos) = lower.find(m) {
            let after = lower[pos + m.len()..].trim_start();
            if after.starts_with(|c: char| c.is_ascii_digit()) && lower.len() < 40 {
                return true;
            }
        }
    }
    false
}

fn is_short_banner_fragment(lower: &str) -> bool {
    lower == "geometry"
        || lower == "discrete & computational"
        || lower == "discrem & computational"
        || lower == "mathematische"
        || lower == "annalen"
        || lower == "zeitschrift"
        || lower == "mathematik"
        || lower == "mathematische annalen"
        || lower == "zeitschrift für mathematik"
        || lower == "zeitschrift fur mathematik"
        || lower == "annales"
        || lower == "archiv"
        || lower == "monatshefte"
        || lower.starts_with("vol.")
        || lower.starts_with("volume ")
        || lower.starts_with("no.")
        || lower.starts_with("number ")
}
