//! Local directory scanner for context-aware TUI defaults.

use crate::config::Config;
use crate::tui::model::FileFilter;
use regex::Regex;
use std::path::Path;
use std::sync::LazyLock;

static BIB_DECL_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\\(?:bibliography|addbibresource)(?:\[[^\]]*\])?\{([^}]+)\}").unwrap()
});
static INPUT_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\\(?:input|include)\{([^}]+)\}").unwrap());

/// Snapshot of bibliography-related files discovered in the working directory.
#[derive(Debug, Clone, Default)]
pub struct LocalWorkspace {
    pub cwd_label: String,
    pub tex_files: Vec<String>,
    pub bib_files: Vec<String>,
    pub pdf_files: Vec<String>,
    pub bak_targets: Vec<String>,
    pub main_bib: Option<String>,
    pub primary_tex_has_declared_bib: bool,
}

impl LocalWorkspace {
    /// Scans `dir` (non-recursively) for `.tex`, `.bib`, `.pdf`, and `.bak` files.
    pub fn scan(dir: &Path) -> Self {
        let cwd_label = dir
            .file_name()
            .and_then(|n| n.to_str())
            .map_or_else(|| dir.display().to_string(), ToString::to_string);

        let mut tex_files = Vec::new();
        let mut bib_files = Vec::new();
        let mut pdf_files = Vec::new();
        let mut bak_targets = Vec::new();

        if let Ok(entries) = std::fs::read_dir(dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if !path.is_file() {
                    continue;
                }
                let Some(name) = entry.file_name().to_str().map(ToString::to_string) else {
                    continue;
                };
                classify_file(
                    &name,
                    &mut tex_files,
                    &mut bib_files,
                    &mut pdf_files,
                    &mut bak_targets,
                );
            }
        }

        sort_tex_files(dir, &mut tex_files);
        let declared_bibs = tex_files
            .first()
            .map(|t| parse_declared_bibs_with_inputs(dir, t))
            .unwrap_or_default();
        let primary_tex_has_declared_bib = !declared_bibs.is_empty();
        sort_bib_files(&mut bib_files, &declared_bibs);
        pdf_files.sort();
        bak_targets.sort();

        let raw_main = Config::load().main_bib.trim().to_string();
        let main_bib = (!raw_main.is_empty()).then_some(raw_main);

        Self {
            cwd_label,
            tex_files,
            bib_files,
            pdf_files,
            bak_targets,
            main_bib,
            primary_tex_has_declared_bib,
        }
    }

    /// Short status badge summarizing detected local files.
    pub fn summary_badge(&self) -> String {
        let mut parts = Vec::new();
        if !self.tex_files.is_empty() {
            parts.push(format!("{} .tex", self.tex_files.len()));
        }
        if !self.bib_files.is_empty() {
            parts.push(format!("{} .bib", self.bib_files.len()));
        }
        if !self.pdf_files.is_empty() {
            parts.push(format!("{} .pdf", self.pdf_files.len()));
        }
        if !self.bak_targets.is_empty() {
            parts.push(format!("{} .bak", self.bak_targets.len()));
        }
        if parts.is_empty() {
            format!("{}: no local paper files", self.cwd_label)
        } else {
            format!("{}: {}", self.cwd_label, parts.join(" · "))
        }
    }

    /// Candidate local files matching a form field's filter.
    pub fn files_for_filter(&self, filter: FileFilter) -> Vec<String> {
        match filter {
            FileFilter::Tex => self.tex_files.clone(),
            FileFilter::Bib => self.bib_files.clone(),
            FileFilter::Pdf => self.pdf_files.clone(),
            FileFilter::BakTarget => self.bak_targets.clone(),
            FileFilter::Any => {
                let mut all = Vec::new();
                all.extend(self.bib_files.iter().cloned());
                all.extend(self.tex_files.iter().cloned());
                all.extend(self.pdf_files.iter().cloned());
                all.sort();
                all.dedup();
                all
            }
        }
    }

    /// Best default file for `filter`, if one exists locally.
    pub fn default_file(&self, filter: FileFilter) -> Option<String> {
        match filter {
            FileFilter::Tex => self.tex_files.first().cloned(),
            FileFilter::Bib => self.bib_files.first().cloned(),
            FileFilter::Pdf => self.pdf_files.first().cloned(),
            FileFilter::BakTarget => self.bak_targets.first().cloned(),
            FileFilter::Any => None,
        }
    }
}

fn classify_file(
    name: &str,
    tex_files: &mut Vec<String>,
    bib_files: &mut Vec<String>,
    pdf_files: &mut Vec<String>,
    bak_targets: &mut Vec<String>,
) {
    let lower = name.to_ascii_lowercase();
    if let Some(target) = name.strip_suffix(".bak") {
        if !target.is_empty() {
            bak_targets.push(target.to_string());
        }
    } else if lower.ends_with(".tex") {
        tex_files.push(name.to_string());
    } else if lower.ends_with(".bib") {
        bib_files.push(name.to_string());
    } else if lower.ends_with(".pdf") {
        pdf_files.push(name.to_string());
    }
}

fn has_documentclass(path: &Path) -> bool {
    let Ok(content) = std::fs::read_to_string(path) else {
        return false;
    };
    content.lines().any(|line| {
        let trimmed = line.trim_start();
        !trimmed.starts_with('%') && trimmed.contains("\\documentclass")
    })
}

fn sort_tex_files(dir: &Path, tex_files: &mut [String]) {
    tex_files.sort_by_cached_key(|name| {
        let is_root = has_documentclass(&dir.join(name));
        (!is_root, name.clone())
    });
}

fn parse_declared_bibs_with_inputs(dir: &Path, tex_name: &str) -> Vec<String> {
    let root_path = dir.join(tex_name);
    let mut bibs = parse_declared_bibs(&root_path);
    let Ok(content) = std::fs::read_to_string(&root_path) else {
        return bibs;
    };
    for line in content.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with('%') {
            continue;
        }
        for caps in INPUT_RE.captures_iter(trimmed) {
            let raw = caps[1].trim();
            if raw.is_empty() {
                continue;
            }
            let target = if raw.to_ascii_lowercase().ends_with(".tex") {
                dir.join(raw)
            } else {
                dir.join(format!("{raw}.tex"))
            };
            if target != root_path && target.is_file() {
                bibs.extend(parse_declared_bibs(&target));
            }
        }
    }
    bibs
}

fn parse_declared_bibs(tex_path: &Path) -> Vec<String> {
    let Ok(content) = std::fs::read_to_string(tex_path) else {
        return Vec::new();
    };
    let mut bibs = Vec::new();
    for line in content.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with('%') {
            continue;
        }
        for caps in BIB_DECL_RE.captures_iter(trimmed) {
            for part in caps[1].split(',') {
                let raw = part.trim();
                if raw.is_empty() {
                    continue;
                }
                let normalized = if raw.to_ascii_lowercase().ends_with(".bib") {
                    raw.to_string()
                } else {
                    format!("{raw}.bib")
                };
                bibs.push(normalized);
            }
        }
    }
    bibs
}

fn sort_bib_files(bib_files: &mut [String], declared: &[String]) {
    bib_files.sort_by_cached_key(|name| {
        let is_declared = declared
            .iter()
            .any(|d| d == name || Path::new(d).file_name().and_then(|n| n.to_str()) == Some(name));
        let is_refs_dump = name.to_ascii_lowercase().ends_with("_refs.bib");
        (!is_declared, is_refs_dump, name.clone())
    });
}
