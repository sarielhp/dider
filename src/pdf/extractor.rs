pub use super::extractor_metadata::*;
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
    if no_ai {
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
    } else {
        let cache_key_ai = format!("{}:page1:ai", hash);
        if let Some(cached_text) = crate::http_cache::global_cache().get_ocr(&cache_key_ai) {
            let meta: Option<crate::ai::ExtractedMetadata> =
                serde_json::from_str(&cached_text).ok();
            let text = meta
                .as_ref()
                .map_or_else(|| cached_text.clone(), format_metadata_as_text);
            return Some(PdfExtractionResult {
                text,
                is_digital: false,
                ai_metadata: meta,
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

pub fn compute_relative_pdf_path(target_bib: &Path, pdf_path: &Path) -> String {
    let target_dir = target_bib.parent().unwrap_or(Path::new(""));
    let target_dir = if target_dir.as_os_str().is_empty() {
        Path::new(".")
    } else {
        target_dir
    };

    if let (Ok(canon_base), Ok(canon_pdf)) = (target_dir.canonicalize(), pdf_path.canonicalize()) {
        return pathdiff_relative(&canon_pdf, &canon_base)
            .to_string_lossy()
            .replace('\\', "/");
    }

    pathdiff_relative(pdf_path, target_dir)
        .to_string_lossy()
        .replace('\\', "/")
}

fn pathdiff_relative(path: &Path, base: &Path) -> PathBuf {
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
        PathBuf::from(".")
    } else {
        comps.iter().map(|c| c.as_os_str()).collect()
    }
}

#[cfg(test)]
#[path = "extractor_tests.rs"]
mod tests;
