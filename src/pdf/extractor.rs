use regex::Regex;
use std::path::{Component, Path, PathBuf};
use std::sync::LazyLock;

#[derive(Debug, Clone, Default)]
pub struct PdfExtractionResult {
    pub text: String,
    pub is_digital: bool,
    pub ai_metadata: Option<crate::ai::ExtractedMetadata>,
}

pub async fn extract_text(pdf_path: &Path, no_ai: bool) -> anyhow::Result<PdfExtractionResult> {
    anyhow::ensure!(
        pdf_path.exists(),
        "PDF file does not exist: {}",
        pdf_path.display()
    );
    anyhow::ensure!(
        has_pdf_header(pdf_path),
        "not a PDF file (missing %PDF- header): {}",
        pdf_path.display()
    );

    // Stage 1: Digital extraction via pdftotext (bypassed if scanned)
    if !is_scanned_pdf(pdf_path)
        && let Some(digital_text) = extract_digital_text(pdf_path).await
        && digital_text.trim().chars().count() >= 100
    {
        return Ok(PdfExtractionResult {
            text: digital_text,
            is_digital: true,
            ai_metadata: None,
        });
    }

    // Stage 2: Scanned OCR fallback
    extract_scanned_pdf(pdf_path, no_ai).await
}

/// True when the file's first 1024 bytes carry a `%PDF-` header.
pub fn has_pdf_header(pdf_path: &Path) -> bool {
    use std::io::Read;
    let mut head = Vec::with_capacity(1024);
    std::fs::File::open(pdf_path)
        .and_then(|f| f.take(1024).read_to_end(&mut head))
        .is_ok_and(|_| crate::resolvers::downloader::looks_like_pdf(&head))
}

/// Path argument safe to hand to poppler/ImageMagick tools: a relative path
/// starting with '-' would otherwise be parsed as an option.
pub fn cli_path_arg(path: &Path) -> PathBuf {
    if path.as_os_str().as_encoded_bytes().first() == Some(&b'-') {
        Path::new(".").join(path)
    } else {
        path.to_path_buf()
    }
}

pub async fn extract_digital_text(pdf_path: &Path) -> Option<String> {
    let pdf = cli_path_arg(pdf_path);
    tokio::task::spawn_blocking(move || {
        let output = std::process::Command::new("pdftotext")
            .args(["-layout", "-f", "1", "-l", "2"])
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

fn check_page1_ocr_cache(hash: &str, no_ai: bool) -> Option<PdfExtractionResult> {
    if !crate::transport::current_policy().should_read_cache() {
        return None;
    }
    if !no_ai {
        let cache_key_ai = format!("{}:page1:ai", hash);
        if let Some(cached_text) = crate::http_cache::global_cache().get_ocr(&cache_key_ai) {
            let meta: Option<crate::ai::ExtractedMetadata> =
                serde_json::from_str(&cached_text).ok();
            let text = meta
                .as_ref()
                .map(format_metadata_as_text)
                .unwrap_or_else(|| cached_text.clone());
            return Some(PdfExtractionResult {
                text,
                is_digital: false,
                ai_metadata: meta,
            });
        }
    } else {
        let cache_key_local = format!("{}:page1:local", hash);
        if let Some(cached_text) = crate::http_cache::global_cache().get_ocr(&cache_key_local) {
            return Some(PdfExtractionResult {
                text: cached_text,
                is_digital: false,
                ai_metadata: None,
            });
        }
        let cache_key_legacy = format!("{}:page1", hash);
        if let Some(cached_text) = crate::http_cache::global_cache().get_ocr(&cache_key_legacy) {
            return Some(PdfExtractionResult {
                text: cached_text,
                is_digital: false,
                ai_metadata: None,
            });
        }
    }
    None
}

pub async fn extract_scanned_pdf(
    pdf_path: &Path,
    no_ai: bool,
) -> anyhow::Result<PdfExtractionResult> {
    let pdf_hash = crate::fs_utils::sha256_file(pdf_path).ok();
    if let Some(hash) = &pdf_hash
        && let Some(cached) = check_page1_ocr_cache(hash, no_ai)
    {
        return Ok(cached);
    }

    let temp_dir = tempfile::tempdir()?;
    let png_path = render_page_to_png(pdf_path, temp_dir.path()).await?;

    if !no_ai
        && crate::transport::current_policy().can_request_ai()
        && crate::config::Config::gemini_api_key_resolved().is_some()
        && let Ok(png_bytes) = std::fs::read(&png_path)
    {
        let client = reqwest::Client::new();
        if let Some(meta) = crate::ai::GeminiResolver::extract_from_image(&client, &png_bytes).await
        {
            let synthetic_text = format_metadata_as_text(&meta);
            let _ = std::fs::remove_file(&png_path);
            if let Some(hash) = &pdf_hash {
                let cache_key_ai = format!("{}:page1:ai", hash);
                if crate::transport::current_policy().should_write_cache() {
                    let json_payload =
                        serde_json::to_string(&meta).unwrap_or_else(|_| synthetic_text.clone());
                    let _ =
                        crate::http_cache::global_cache().set_ocr(&cache_key_ai, 1, &json_payload);
                }
            }
            return Ok(PdfExtractionResult {
                text: synthetic_text,
                is_digital: false,
                ai_metadata: Some(meta),
            });
        }
    }

    let ocr_text = run_tesseract(&png_path).await?;
    let _ = std::fs::remove_file(&png_path);

    if let Some(hash) = &pdf_hash {
        let cache_key_local = format!("{}:page1:local", hash);
        if crate::transport::current_policy().should_write_cache() {
            let _ = crate::http_cache::global_cache().set_ocr(&cache_key_local, 1, &ocr_text);
        }
    }

    Ok(PdfExtractionResult {
        text: ocr_text,
        is_digital: false,
        ai_metadata: None,
    })
}

pub async fn extract_ocr_fallback(
    pdf_path: &Path,
    no_ai: bool,
) -> anyhow::Result<PdfExtractionResult> {
    extract_scanned_pdf(pdf_path, no_ai).await
}

/// Error for a failed spawn of an external tool; a missing binary gets an
/// actionable message instead of a bare "No such file or directory".
pub(crate) fn tool_spawn_error(tool: &str, package: &str, err: &std::io::Error) -> anyhow::Error {
    if err.kind() == std::io::ErrorKind::NotFound {
        anyhow::anyhow!(
            "required tool '{tool}' is not installed or not on PATH (install the '{package}' package); it is needed to OCR scanned or text-poor PDFs"
        )
    } else {
        anyhow::anyhow!("failed to run '{tool}': {err}")
    }
}

pub async fn render_page_to_png(pdf_path: &Path, temp_dir: &Path) -> anyhow::Result<PathBuf> {
    let pdf = cli_path_arg(pdf_path);
    let temp = temp_dir.to_path_buf();
    tokio::task::spawn_blocking(move || {
        let prefix = temp.join("page1");
        let status = std::process::Command::new("pdftoppm")
            .args(["-png", "-r", "300", "-f", "1", "-l", "1"])
            .arg(&pdf)
            .arg(&prefix)
            .status()
            .map_err(|e| tool_spawn_error("pdftoppm", "poppler-utils", &e))?;

        anyhow::ensure!(status.success(), "pdftoppm rendering failed");

        for entry in std::fs::read_dir(&temp)? {
            let entry = entry?;
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) == Some("png") {
                return Ok(path);
            }
        }
        anyhow::bail!("pdftoppm did not produce a PNG file in temporary directory")
    })
    .await?
}

static SCANNER_META_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)capture|scan|ocr|abbyy|tesseract|pagegenie|tif").unwrap());

pub async fn run_tesseract(png_path: &Path) -> anyhow::Result<String> {
    let png = png_path.to_path_buf();
    tokio::task::spawn_blocking(move || {
        let output = std::process::Command::new("tesseract")
            .args([
                &png.to_string_lossy(),
                "stdout",
                "-l",
                "eng",
                "--oem",
                "1",
                "--psm",
                "1",
            ])
            .output()
            .map_err(|e| tool_spawn_error("tesseract", "tesseract-ocr", &e))?;

        anyhow::ensure!(output.status.success(), "tesseract OCR command failed");
        Ok(String::from_utf8_lossy(&output.stdout).to_string())
    })
    .await?
}

pub fn check_scanner_metadata(pdf_path: &Path) -> bool {
    let output = std::process::Command::new("pdfinfo")
        .arg(cli_path_arg(pdf_path))
        .output()
        .ok();
    let text = match output {
        Some(o) if o.status.success() => String::from_utf8_lossy(&o.stdout).to_string(),
        _ => return false,
    };
    for line in text.lines() {
        if (line.starts_with("Creator:") || line.starts_with("Producer:"))
            && SCANNER_META_RE.is_match(line)
        {
            return true;
        }
    }
    false
}

pub fn check_raster_pixel_area(pdf_path: &Path) -> bool {
    let output = std::process::Command::new("pdfimages")
        .arg("-list")
        .arg(cli_path_arg(pdf_path))
        .output()
        .ok();
    let text = match output {
        Some(o) if o.status.success() => String::from_utf8_lossy(&o.stdout).to_string(),
        _ => return false,
    };
    for line in text.lines().skip(2) {
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() >= 5 && parts[2] == "image" {
            let w: u64 = parts[3].parse().unwrap_or(0);
            let h: u64 = parts[4].parse().unwrap_or(0);
            if w * h >= 2_000_000 {
                return true;
            }
        }
    }
    false
}

pub fn check_invisible_ocr_fonts(pdf_path: &Path) -> bool {
    let output = std::process::Command::new("pdffonts")
        .arg(cli_path_arg(pdf_path))
        .output()
        .ok();
    match output {
        Some(o) if o.status.success() => fonts_indicate_scan(&String::from_utf8_lossy(&o.stdout)),
        _ => false,
    }
}

/// Decides from `pdffonts` output whether the text layer looks like a scan:
/// either no fonts at all (pure image pages) or only an invisible OCR font
/// such as Tesseract's `GlyphLessFont`. Non-embedded standard fonts
/// (Times, Helvetica, ...) are normal in digital PDFs and do not count.
pub(crate) fn fonts_indicate_scan(pdffonts_output: &str) -> bool {
    const OCR_FONT_MARKERS: &[&str] = &["glyphless", "ocr-invisible", "invisible"];
    let names: Vec<String> = pdffonts_output
        .lines()
        .skip(2)
        .filter_map(|line| line.split_whitespace().next())
        .map(str::to_ascii_lowercase)
        .collect();
    names.is_empty()
        || names
            .iter()
            .all(|n| OCR_FONT_MARKERS.iter().any(|m| n.contains(m)))
}

pub fn is_scanned_pdf(pdf_path: &Path) -> bool {
    check_scanner_metadata(pdf_path)
        || check_raster_pixel_area(pdf_path)
        || check_invisible_ocr_fonts(pdf_path)
}

pub fn format_metadata_as_text(meta: &crate::ai::ExtractedMetadata) -> String {
    let mut parts = Vec::new();
    if let Some(title) = &meta.title {
        parts.push(format!("Title: {title}"));
    }
    if !meta.authors.is_empty() {
        parts.push(format!("Authors: {}", meta.authors.join(", ")));
    }
    if let Some(venue) = &meta.venue {
        parts.push(format!("Venue: {venue}"));
    }
    if let Some(year) = &meta.year {
        parts.push(format!("Year: {year}"));
    }
    if let Some(doi) = &meta.doi {
        parts.push(format!("DOI: {doi}"));
    }
    if let Some(arxiv) = &meta.arxiv_id {
        parts.push(format!("arXiv: {arxiv}"));
    }
    parts.join("\n")
}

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
    while s.ends_with('.') || s.ends_with(',') || s.ends_with(';') || s.ends_with(':') {
        s = &s[..s.len() - 1];
    }
    if s.ends_with(')') && s.matches('(').count() < s.matches(')').count() {
        s = &s[..s.len() - 1];
    }
    s.to_string()
}

static ARXIV_PREFIX_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\barxiv:\s*([0-9]{4}\.[0-9]{4,5}(?:v[0-9]+)?|[a-z-]+/[0-9]{7})").unwrap()
});

static ARXIV_URL_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)arxiv\.org/(?:abs|pdf)/([0-9]{4}\.[0-9]{4,5}(?:v[0-9]+)?|[a-z-]+/[0-9]{7})")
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

pub fn compute_relative_pdf_path(target_bib: &Path, pdf_path: &Path) -> String {
    let target_dir = target_bib.parent().unwrap_or(Path::new(""));
    let target_dir = if target_dir.as_os_str().is_empty() {
        Path::new(".")
    } else {
        target_dir
    };

    if let (Ok(canon_base), Ok(canon_pdf)) = (target_dir.canonicalize(), pdf_path.canonicalize())
        && let Some(rel) = pathdiff_relative(&canon_pdf, &canon_base)
    {
        return rel.to_string_lossy().replace('\\', "/");
    }

    if let Some(rel) = pathdiff_relative(pdf_path, target_dir) {
        return rel.to_string_lossy().replace('\\', "/");
    }

    pdf_path.to_string_lossy().replace('\\', "/")
}

fn pathdiff_relative(path: &Path, base: &Path) -> Option<PathBuf> {
    let ita: Vec<Component> = path
        .components()
        .filter(|c| *c != Component::CurDir)
        .collect();
    let itb: Vec<Component> = base
        .components()
        .filter(|c| *c != Component::CurDir)
        .collect();

    let mut i = 0;
    while i < ita.len() && i < itb.len() && ita[i] == itb[i] {
        i += 1;
    }

    let mut comps: Vec<Component> = vec![];
    for _ in i..itb.len() {
        comps.push(Component::ParentDir);
    }
    for comp in &ita[i..] {
        comps.push(*comp);
    }

    if comps.is_empty() {
        Some(PathBuf::from("."))
    } else {
        Some(comps.iter().map(|c| c.as_os_str()).collect())
    }
}

#[cfg(test)]
#[path = "extractor_tests.rs"]
mod tests;
