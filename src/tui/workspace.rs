//! Local directory scanner for context-aware TUI defaults.

use crate::config::Config;
use crate::report_cache::{self, LoadedReport};
use crate::tui::model::FileFilter;
use regex::Regex;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

static BIB_DECL_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\\(?:bibliography|addbibresource)(?:\[[^\]]*\])?\{([^}]+)\}").unwrap()
});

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
    pub declared_bibs: Vec<String>,
    pub command_reports: HashMap<String, LoadedReport>,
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
        for decl in &declared_bibs {
            if dir.join(decl).is_file() && !bib_files.iter().any(|b| b == decl) {
                bib_files.push(decl.clone());
            }
        }
        sort_bib_files(&mut bib_files, &declared_bibs);
        pdf_files.sort();
        bak_targets.sort();

        let raw_main = Config::load().main_bib.trim().to_string();
        let main_bib = (!raw_main.is_empty()).then_some(raw_main);
        let command_reports = load_workspace_reports(dir, bib_files.first(), tex_files.first());

        Self {
            cwd_label,
            tex_files,
            bib_files,
            pdf_files,
            bak_targets,
            main_bib,
            primary_tex_has_declared_bib,
            declared_bibs,
            command_reports,
        }
    }

    /// Most relevant cached report for the header badge (fresh over stale, then newer).
    pub fn latest_report(&self) -> Option<&LoadedReport> {
        self.command_reports.values().max_by(|a, b| {
            a.is_fresh()
                .cmp(&b.is_fresh())
                .then_with(|| a.report.timestamp.cmp(&b.report.timestamp))
                .then_with(|| a.report.kind.cmp(&b.report.kind))
        })
    }

    /// Cached report matching `path`, falling back to [`Self::latest_report`].
    pub fn report_for_command(&self, path: &[String]) -> Option<&LoadedReport> {
        self.exact_report_for_command(path)
            .or_else(|| self.latest_report())
    }

    /// Exact cached report for `path` without falling back.
    pub fn exact_report_for_command(&self, path: &[String]) -> Option<&LoadedReport> {
        self.command_reports.get(&path.join("_"))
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

    /// Muted placeholder explaining which `.bib` file(s) the primary `.tex`
    /// declares (so blank `-b` fields still show what will be checked).
    pub fn declared_bib_hint(&self) -> Option<String> {
        (!self.declared_bibs.is_empty())
            .then(|| format!("auto from .tex: {}", self.declared_bibs.join(", ")))
    }

    /// Muted placeholder naming the configured `main_bib` fallback.
    pub fn main_bib_hint(&self) -> Option<String> {
        let main = self.main_bib.as_deref()?.trim();
        if main.is_empty() {
            return None;
        }
        let name = Path::new(main)
            .file_name()
            .and_then(|n| n.to_str())
            .filter(|n| !n.is_empty())
            .unwrap_or(main);
        Some(format!("auto main_bib: {name}"))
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

const BIB_REPORT_KINDS: &[&str] = &[
    "clean_audit",
    "clean_lint",
    "clean_fix",
    "clean_format",
    "clean_enrich",
    "clean_versions",
];
const TEX_REPORT_KINDS: &[&str] = &[
    "latex_rekey",
    "latex_preflight",
    "latex_check",
    "latex_extract",
];
const DIR_REPORT_KINDS: &[&str] = &[
    "bib_add",
    "bib_pull",
    "bib_import",
    "bib_export",
    "bib_find",
    "bib_stats",
    "bib_merge",
    "pdf_cite",
    "pdf_refs",
    "pdf_fetch",
    "undo",
];

fn load_workspace_reports(
    dir: &Path,
    primary_bib: Option<&String>,
    primary_tex: Option<&String>,
) -> HashMap<String, LoadedReport> {
    let mut reports = HashMap::new();
    if let Some(bib) = primary_bib {
        let target = dir.join(bib);
        for &kind in BIB_REPORT_KINDS {
            if let Some(loaded) = report_cache::load_report(kind, &target) {
                reports.insert(kind.to_string(), loaded);
            }
        }
    }
    if let Some(tex) = primary_tex {
        let target = dir.join(tex);
        for &kind in TEX_REPORT_KINDS {
            if let Some(loaded) = report_cache::load_report(kind, &target) {
                reports.insert(kind.to_string(), loaded);
            }
        }
    }
    for &kind in DIR_REPORT_KINDS {
        if let Some(loaded) = report_cache::load_report(kind, dir) {
            reports.insert(kind.to_string(), loaded);
        }
    }
    reports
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

fn push_unique(list: &mut Vec<String>, item: String) {
    if !list.contains(&item) {
        list.push(item);
    }
}

fn normalize_bib_token(raw: &str) -> Option<String> {
    let trimmed = raw.trim().trim_start_matches("./");
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.to_ascii_lowercase().ends_with(".bib") {
        Some(trimmed.to_string())
    } else {
        Some(format!("{trimmed}.bib"))
    }
}

fn strip_comment_lines(content: &str) -> String {
    content
        .lines()
        .filter(|line| !line.trim_start().starts_with('%'))
        .collect::<Vec<_>>()
        .join("\n")
}

fn parse_declared_bibs_with_inputs(dir: &Path, tex_name: &str) -> Vec<String> {
    let root_path = dir.join(tex_name);
    let canonical_dir = dir.canonicalize().unwrap_or_else(|_| dir.to_path_buf());
    let mut bibs = Vec::new();
    let mut resolved_set: HashSet<PathBuf> = HashSet::new();

    if let Ok(resolved) = crate::latex_parser::LatexParser::extract_bib_files(&root_path) {
        for path in resolved {
            let rel = path
                .strip_prefix(&canonical_dir)
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_else(|_| path.to_string_lossy().to_string());
            resolved_set.insert(path);
            push_unique(&mut bibs, rel);
        }
    }

    let docs = crate::latex_parser::LatexParser::extract_document_files(&root_path)
        .unwrap_or_else(|_| vec![root_path]);
    for doc in docs {
        collect_unresolved_bib_tokens(&doc, &canonical_dir, &resolved_set, &mut bibs);
    }
    bibs
}

fn collect_unresolved_bib_tokens(
    doc: &Path,
    canonical_dir: &Path,
    resolved_set: &HashSet<PathBuf>,
    bibs: &mut Vec<String>,
) {
    let Ok(content) = std::fs::read_to_string(doc) else {
        return;
    };
    let doc_dir = doc.parent().unwrap_or(canonical_dir);
    let stripped = strip_comment_lines(&content);
    for caps in BIB_DECL_RE.captures_iter(&stripped) {
        for part in caps[1].split(',') {
            let Some(normalized) = normalize_bib_token(part) else {
                continue;
            };
            let from_doc = doc_dir.join(&normalized).canonicalize().ok();
            let from_root = canonical_dir.join(&normalized).canonicalize().ok();
            if from_doc.is_some_and(|p| resolved_set.contains(&p))
                || from_root.is_some_and(|p| resolved_set.contains(&p))
            {
                continue;
            }
            push_unique(bibs, normalized);
        }
    }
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
