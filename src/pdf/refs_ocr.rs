use regex::Regex;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

static MULTI_LABEL_LINE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?:\[\s*(?:\d{1,3}|[A-Za-z0-9+]{1,8})\s*\].*?\s{2,}\[\s*(?:\d{1,3}|[A-Za-z0-9+]{1,8})\s*\]|^\s*(?:\d{1,3}|[A-Za-z0-9+]{1,8})[.,\]]\s+.*?\s{2,}(?:\d{1,3}|[A-Za-z0-9+]{1,8})[.,\]]\s+[A-Z])").unwrap()
});

fn has_interlaced_column_labels(text: &str) -> bool {
    let mut count = 0;
    for line in text.lines() {
        if MULTI_LABEL_LINE_RE.is_match(line) {
            count += 1;
            if count >= 2 {
                return true;
            }
        }
    }
    false
}

async fn ocr_tail_page_with_multicolumn(png: &Path) -> Option<String> {
    let initial_text = crate::pdf_extractor::run_tesseract(png).await.ok()?;
    if has_interlaced_column_labels(&initial_text) {
        if let Some((left_png, right_png)) = split_page_into_columns(png).await {
            let left_ocr = crate::pdf_extractor::run_tesseract(&left_png).await.ok();
            let right_ocr = crate::pdf_extractor::run_tesseract(&right_png).await.ok();
            let _ = std::fs::remove_file(&left_png);
            let _ = std::fs::remove_file(&right_png);
            if let (Some(l), Some(r)) = (left_ocr, right_ocr) {
                return Some(format!("{}\n{}", l, r));
            }
        }
        return Some(deinterlace_text_lines(&initial_text));
    }
    Some(initial_text)
}

async fn split_page_into_columns(png: &Path) -> Option<(PathBuf, PathBuf)> {
    if !png.exists() {
        return None;
    }
    let parent = png.parent()?.to_path_buf();
    let stem = png.file_stem()?.to_str()?.to_string();
    let out_pattern = parent.join(format!("{}_col_%d.png", stem));
    let png_path = png.to_path_buf();

    let success = tokio::task::spawn_blocking(move || {
        std::process::Command::new("convert")
            .args([
                &png_path.to_string_lossy(),
                "-crop",
                "2x1@",
                "+repage",
                &out_pattern.to_string_lossy(),
            ])
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    })
    .await
    .unwrap_or(false);

    if !success {
        return None;
    }
    let left = parent.join(format!("{}_col_0.png", stem));
    let right = parent.join(format!("{}_col_1.png", stem));
    if left.exists() && right.exists() {
        Some((left, right))
    } else {
        None
    }
}

pub fn deinterlace_text_lines(text: &str) -> String {
    static SECOND_LABEL_RE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^(?P<left>.*?)\s{2,}(?P<right>(?:\[\s*(?:\d{1,3}|[A-Za-z0-9+]{1,8})\s*\]|(?:\d{1,3})[.,\]]\s+[A-Z]).*)$").unwrap()
    });

    let mut left_lines = Vec::new();
    let mut right_lines = Vec::new();

    for line in text.lines() {
        if let Some(caps) = SECOND_LABEL_RE.captures(line) {
            // INVARIANT: Regex pattern requires group "left" and group "right" to match
            left_lines.push(caps.name("left").unwrap().as_str().to_string());
            right_lines.push(caps.name("right").unwrap().as_str().to_string());
        } else {
            left_lines.push(line.to_string());
        }
    }

    if right_lines.is_empty() {
        text.to_string()
    } else {
        format!("{}\n{}", left_lines.join("\n"), right_lines.join("\n"))
    }
}

pub async fn extract_tail_ocr_fallback(pdf_path: &Path, _no_ai: bool) -> anyhow::Result<String> {
    let pdf_hash = crate::fs_utils::sha256_file(pdf_path).ok();
    if let Some(hash) = &pdf_hash {
        let cache_key = format!("{}:tail_refs", hash);
        if crate::transport::current_policy().should_read_cache()
            && let Some(cached_text) = crate::http_cache::global_cache().get_ocr(&cache_key)
        {
            return Ok(cached_text);
        }
    }

    let temp_dir = tempfile::tempdir()?;
    let pngs = render_tail_pages_to_png(pdf_path, temp_dir.path()).await?;
    let page_count = pngs.len();

    let mut join_set = tokio::task::JoinSet::new();
    for (idx, png) in pngs.into_iter().enumerate() {
        join_set.spawn(async move {
            let ocr = ocr_tail_page_with_multicolumn(&png).await;
            (idx, ocr)
        });
    }

    let mut page_results = vec![None; page_count];
    while let Some(res) = join_set.join_next().await {
        if let Ok((idx, text)) = res {
            page_results[idx] = text;
        }
    }

    let ocr_pages = page_results.iter().filter(|p| p.is_some()).count();
    let mut combined_text = String::new();
    for text in page_results.into_iter().flatten() {
        combined_text.push_str(&text);
        combined_text.push('\n');
    }

    if let Some(hash) = &pdf_hash
        && should_cache_tail_ocr(page_count, ocr_pages)
    {
        let cache_key = format!("{}:tail_refs", hash);
        if crate::transport::current_policy().should_write_cache() {
            let _ =
                crate::http_cache::global_cache().set_ocr(&cache_key, page_count, &combined_text);
        }
    }

    Ok(combined_text)
}

/// Only a complete OCR pass is cached: a page whose tesseract run failed
/// (e.g. tesseract missing) must not pin an incomplete or empty result.
fn should_cache_tail_ocr(page_count: usize, ocr_pages: usize) -> bool {
    page_count > 0 && ocr_pages == page_count
}

fn get_pdf_page_count(pdf: &Path) -> Option<usize> {
    let out = std::process::Command::new("pdfinfo")
        .arg(crate::pdf_extractor::cli_path_arg(pdf))
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("Pages:")
            && let Ok(n) = rest.trim().parse::<usize>()
        {
            return Some(n);
        }
    }
    None
}

pub async fn render_tail_pages_to_png(
    pdf_path: &Path,
    temp_dir: &Path,
) -> anyhow::Result<Vec<PathBuf>> {
    let pdf = pdf_path.to_path_buf();
    let temp = temp_dir.to_path_buf();
    tokio::task::spawn_blocking(move || {
        let prefix = temp.join("tail_page");
        let mut cmd = std::process::Command::new("pdftoppm");
        cmd.args(["-png", "-r", "300"]);
        if let Some(total) = get_pdf_page_count(&pdf) {
            let count = 14.min(total);
            let first = total.saturating_sub(count.saturating_sub(1)).max(1);
            cmd.args(["-f", &first.to_string(), "-l", &total.to_string()]);
        }
        cmd.arg(crate::pdf_extractor::cli_path_arg(&pdf))
            .arg(&prefix);
        let status = cmd.status().map_err(|e| {
            crate::pdf::extractor::tool_spawn_error("pdftoppm", "poppler-utils", &e)
        })?;
        anyhow::ensure!(status.success(), "pdftoppm rendering failed");

        let mut pngs = Vec::new();
        for entry in std::fs::read_dir(&temp)? {
            let entry = entry?;
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) == Some("png") {
                pngs.push(path);
            }
        }
        pngs.sort_by_key(|p| extract_page_number_from_path(p));
        Ok(pngs)
    })
    .await?
}

fn extract_page_number_from_path(path: &Path) -> usize {
    path.file_stem()
        .and_then(|s| s.to_str())
        .and_then(|s| s.rsplit_once('-'))
        .and_then(|(_, n)| n.parse::<usize>().ok())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_split_page_into_columns_nonexistent_file() {
        let nonexistent = Path::new("/tmp/nonexistent_dider_test_image.png");
        let res = split_page_into_columns(nonexistent).await;
        assert!(res.is_none());
    }

    #[test]
    fn test_should_cache_tail_ocr_only_complete_passes() {
        assert!(should_cache_tail_ocr(3, 3));
        assert!(
            !should_cache_tail_ocr(3, 2),
            "partial OCR must not be cached"
        );
        assert!(
            !should_cache_tail_ocr(3, 0),
            "failed OCR must not be cached"
        );
        assert!(
            !should_cache_tail_ocr(0, 0),
            "no rendered pages: nothing to cache"
        );
    }

    #[tokio::test]
    async fn test_tail_ocr_failure_is_not_cached() {
        if which_tesseract() {
            return; // needs a failing tesseract to exercise the guard
        }
        let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
        let temp = tempfile::tempdir().unwrap();
        let tex = temp.path().join("p.tex");
        std::fs::write(
            &tex,
            "\\documentclass{article}\\begin{document}x\\end{document}",
        )
        .unwrap();
        let ok = std::process::Command::new("pdflatex")
            .current_dir(temp.path())
            .args(["-interaction=batchmode", "p.tex"])
            .output()
            .is_ok_and(|o| o.status.success());
        let pdf = temp.path().join("p.pdf");
        if !ok || !pdf.exists() {
            return;
        }
        crate::transport::set_global_no_cache(false);
        let text = extract_tail_ocr_fallback(&pdf, true).await.unwrap();
        assert!(text.is_empty());
        let hash = crate::fs_utils::sha256_file(&pdf).unwrap();
        let cached = crate::http_cache::global_cache().get_ocr(&format!("{hash}:tail_refs"));
        crate::transport::set_global_no_cache(!crate::config::Config::load().enable_cache);
        assert!(cached.is_none(), "failed OCR pass was cached: {cached:?}");
    }

    fn which_tesseract() -> bool {
        std::process::Command::new("tesseract")
            .arg("--version")
            .output()
            .is_ok_and(|o| o.status.success())
    }

    #[tokio::test]
    async fn test_joinset_page_ordering_preservation() {
        let mut join_set = tokio::task::JoinSet::new();
        let pages = ["Page 0 text", "Page 1 text", "Page 2 text"];
        for (idx, text) in pages.iter().enumerate() {
            let text = text.to_string();
            let delay = if idx == 0 { 20 } else { 5 };
            join_set.spawn(async move {
                tokio::time::sleep(tokio::time::Duration::from_millis(delay)).await;
                (idx, Some(text))
            });
        }

        let mut page_results = vec![None; 3];
        while let Some(res) = join_set.join_next().await {
            if let Ok((idx, text)) = res {
                page_results[idx] = text;
            }
        }

        let mut combined_text = String::new();
        for text in page_results.into_iter().flatten() {
            combined_text.push_str(&text);
            combined_text.push('\n');
        }

        assert_eq!(combined_text, "Page 0 text\nPage 1 text\nPage 2 text\n");
    }

    #[tokio::test]
    async fn test_joinset_cancellation_aborts_tasks() {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicBool, Ordering};

        let completed = Arc::new(AtomicBool::new(false));
        let completed_clone = Arc::clone(&completed);

        {
            let mut join_set = tokio::task::JoinSet::new();
            join_set.spawn(async move {
                tokio::time::sleep(tokio::time::Duration::from_millis(200)).await;
                completed_clone.store(true, Ordering::SeqCst);
            });
            // Drop join_set immediately to trigger abort of spawned task
        }

        tokio::time::sleep(tokio::time::Duration::from_millis(250)).await;
        assert!(
            !completed.load(Ordering::SeqCst),
            "JoinSet must abort tasks on drop without leaking background tasks"
        );
    }
}
