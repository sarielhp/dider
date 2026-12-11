//! Citation-key discovery from LaTeX auxiliary artifacts.
//!
//! After latexmk compiles a manuscript, the cited keys are recoverable from the
//! generated `.aux` (classic BibTeX) and `.bcf` (biblatex) files. This module
//! locates those files robustly — honoring a host `latexmkrc` that may redirect
//! output into a build directory — and extracts the keys from them.

use regex::Regex;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

static AUX_CITE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\\citation\{([^}]+)\}").unwrap());
static AUX_ABX_CITE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\\abx@aux@cite\{[^}]*\}\{([^}]+)\}").unwrap());
static BCF_CITEKEY_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)<bcf:citekey[^>]*>([^<]+)</bcf:citekey>").unwrap());

/// Maximum directory depth searched below the manuscript directory when
/// locating generated key files (covers a single output sub-directory plus
/// slack for nested build layouts).
const MAX_KEY_FILE_SEARCH_DEPTH: usize = 3;

/// Collects every citation key referenced by the `.aux`/`.bcf` files LaTeX
/// produced for `tex_path`.
pub fn extract_aux_and_bcf_keys(tex_path: &Path) -> HashSet<String> {
    let mut keys = HashSet::new();
    for path in discover_key_source_files(tex_path) {
        let Ok(content) = std::fs::read_to_string(&path) else {
            continue;
        };
        match path.extension().and_then(|ext| ext.to_str()) {
            Some("bcf") => extract_keys_from_bcf(&content, &mut keys),
            Some("aux") => extract_keys_from_aux(&content, &mut keys),
            _ => {}
        }
    }
    keys
}

/// Locates the `.aux`/`.bcf` files LaTeX produced for `tex_path`.
///
/// latexmk's recorder output (`.fls`) is authoritative: it names the exact
/// files generated, even when a host `latexmkrc` redirects them into an output
/// directory. Direct siblings and a shallow recursive scan act as fallbacks
/// for hosts that do not emit a recorder file.
fn discover_key_source_files(tex_path: &Path) -> Vec<PathBuf> {
    // `Path::parent` of a bare file name is `Some("")`, which `read_dir`
    // rejects; treat it as the current directory.
    let base_dir = tex_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let stem = tex_path
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .to_string();
    let mut found: Vec<PathBuf> = Vec::new();

    for fls in collect_named_files(base_dir, &stem, "fls") {
        collect_from_recorder(&fls, &mut found);
    }

    // Legacy heuristic: any sibling `.aux` (covers `\include`d sub-documents).
    if let Ok(entries) = std::fs::read_dir(base_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_file() && path.extension().is_some_and(|ext| ext == "aux") {
                push_unique(&mut found, path);
            }
        }
    }

    // The job's own key files, whether beside the source or in an output dir.
    for ext in ["aux", "bcf"] {
        for path in collect_named_files(base_dir, &stem, ext) {
            push_unique(&mut found, path);
        }
    }

    found
}

/// Recursively collects files whose stem equals `stem` and whose extension
/// equals `ext`, descending at most [`MAX_KEY_FILE_SEARCH_DEPTH`] levels.
fn collect_named_files(root: &Path, stem: &str, ext: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    collect_named_files_into(root, stem, ext, MAX_KEY_FILE_SEARCH_DEPTH, &mut out);
    out
}

fn collect_named_files_into(
    dir: &Path,
    stem: &str,
    ext: &str,
    depth_left: usize,
    out: &mut Vec<PathBuf>,
) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if depth_left > 0 {
                collect_named_files_into(&path, stem, ext, depth_left - 1, out);
            }
        } else if path.extension().and_then(|e| e.to_str()) == Some(ext)
            && path.file_stem().and_then(|s| s.to_str()) == Some(stem)
        {
            out.push(path);
        }
    }
}

/// Parses a latexmk recorder file and records every `.aux`/`.bcf` it lists as
/// an output, resolving relative entries against the recorded working directory.
fn collect_from_recorder(fls_path: &Path, found: &mut Vec<PathBuf>) {
    let Ok(content) = std::fs::read_to_string(fls_path) else {
        return;
    };
    let root = content
        .lines()
        .find_map(|line| line.strip_prefix("PWD "))
        .map_or_else(
            || fls_path.parent().unwrap_or(Path::new(".")).to_path_buf(),
            |dir| PathBuf::from(dir.trim()),
        );

    for line in content.lines() {
        let Some(rest) = line.strip_prefix("OUTPUT ") else {
            continue;
        };
        let recorded = Path::new(rest.trim());
        let resolved = if recorded.is_absolute() {
            recorded.to_path_buf()
        } else {
            root.join(recorded)
        };
        if resolved
            .extension()
            .is_some_and(|ext| ext == "aux" || ext == "bcf")
        {
            push_unique(found, resolved);
        }
    }
}

fn push_unique(paths: &mut Vec<PathBuf>, candidate: PathBuf) {
    if !paths.contains(&candidate) {
        paths.push(candidate);
    }
}

fn extract_keys_from_aux(content: &str, keys: &mut HashSet<String>) {
    for cap in AUX_CITE_RE.captures_iter(content) {
        for k in cap[1].split(',') {
            let trimmed = k.trim();
            if !trimmed.is_empty() && trimmed != "*" {
                keys.insert(trimmed.to_string());
            }
        }
    }
    for cap in AUX_ABX_CITE_RE.captures_iter(content) {
        for k in cap[1].split(',') {
            let trimmed = k.trim();
            if !trimmed.is_empty() && trimmed != "*" {
                keys.insert(trimmed.to_string());
            }
        }
    }
}

fn extract_keys_from_bcf(content: &str, keys: &mut HashSet<String>) {
    for cap in BCF_CITEKEY_RE.captures_iter(content) {
        let trimmed = cap[1].trim();
        if !trimmed.is_empty() && trimmed != "*" {
            keys.insert(trimmed.to_string());
        }
    }
}
