//! Content-hashed persistent cache for audit and preflight reports.
//!
//! Reports live under `$XDG_CACHE_HOME/dider/reports/` (overridable with
//! `DIDER_REPORT_CACHE_DIR`). Each saved report records SHA-256 fingerprints
//! of every input file it covers so `dider tui` can distinguish fresh
//! `PASSED`/`FAIL` verdicts from `STALE` ones after any edit.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

const CURRENT_VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReportStatus {
    Passed,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileFingerprint {
    pub path: String,
    pub sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CachedReport {
    pub version: u32,
    pub kind: String,
    pub target: String,
    pub display_name: String,
    pub status: ReportStatus,
    pub headline: String,
    pub timestamp: String,
    pub command: String,
    pub files: Vec<FileFingerprint>,
    pub summary_lines: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedReport {
    pub report: CachedReport,
    pub stale_files: Vec<String>,
}

impl LoadedReport {
    pub fn is_fresh(&self) -> bool {
        self.stale_files.is_empty()
    }
}

impl CachedReport {
    pub fn new(
        kind: &str,
        target: &Path,
        status: ReportStatus,
        headline: String,
        command: String,
        files: Vec<FileFingerprint>,
        summary_lines: Vec<String>,
    ) -> Self {
        let canonical = canonical_or_self(target);
        let display_name = canonical
            .file_name()
            .and_then(|n| n.to_str())
            .map(ToString::to_string)
            .unwrap_or_else(|| target.display().to_string());
        Self {
            version: CURRENT_VERSION,
            kind: kind.to_string(),
            target: canonical.to_string_lossy().into_owned(),
            display_name,
            status,
            headline,
            timestamp: jiff::Timestamp::now()
                .strftime("%Y-%m-%d %H:%M UTC")
                .to_string(),
            command,
            files,
            summary_lines,
        }
    }
}

pub fn resolve_report_cache_dir() -> Option<PathBuf> {
    if let Ok(env_path) = std::env::var("DIDER_REPORT_CACHE_DIR") {
        let trimmed = env_path.trim();
        if !trimmed.is_empty() {
            return Some(PathBuf::from(crate::config::expand_tilde(trimmed)));
        }
    }
    if cfg!(test) {
        return None;
    }
    if let Some(dir) = dirs::cache_dir() {
        return Some(dir.join("dider").join("reports"));
    }
    dirs::home_dir().map(|home| home.join(".cache").join("dider").join("reports"))
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(digest.len() * 2);
    for b in digest {
        out.push(hex_digit(b >> 4));
        out.push(hex_digit(b & 0x0f));
    }
    out
}

fn hex_digit(n: u8) -> char {
    match n {
        0..=9 => (b'0' + n) as char,
        _ => (b'a' + (n - 10)) as char,
    }
}

pub fn fingerprint_file(path: &Path) -> Option<FileFingerprint> {
    let canonical = canonical_or_self(path);
    let bytes = std::fs::read(&canonical).ok()?;
    Some(FileFingerprint {
        path: canonical.to_string_lossy().into_owned(),
        sha256: sha256_hex(&bytes),
    })
}

fn canonical_or_self(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| path.to_path_buf())
}

fn cache_file_path(dir: &Path, kind: &str, canonical_target: &str) -> PathBuf {
    let hash = sha256_hex(canonical_target.as_bytes());
    dir.join(format!("{kind}-{}.json", &hash[..16]))
}

fn ensure_private_dir(dir: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700));
    }
    Ok(())
}

/// Persists a report atomically. Best-effort: cache failures never fail a command.
pub fn save_report(report: &CachedReport) {
    let Some(dir) = resolve_report_cache_dir() else {
        return;
    };
    if ensure_private_dir(&dir).is_err() {
        return;
    }
    let Ok(json) = serde_json::to_vec_pretty(report) else {
        return;
    };
    let path = cache_file_path(&dir, &report.kind, &report.target);
    let _ = crate::fs_utils::replace_atomically(&path, &json);
}

/// Loads a cached report for `(kind, target)` and checks every hashed input file.
pub fn load_report(kind: &str, target: &Path) -> Option<LoadedReport> {
    let dir = resolve_report_cache_dir()?;
    let canonical = canonical_or_self(target);
    let path = cache_file_path(&dir, kind, &canonical.to_string_lossy());
    let content = std::fs::read_to_string(path).ok()?;
    let report: CachedReport = serde_json::from_str(&content).ok()?;
    if report.version != CURRENT_VERSION {
        return None;
    }
    let stale_files = find_stale_files(&report.files);
    Some(LoadedReport {
        report,
        stale_files,
    })
}

/// Saves a `latex_check` report covering all document files and resolved bibliographies.
pub fn save_latex_check_report(
    tex_path: &Path,
    bib_paths: &[PathBuf],
    total: usize,
    missing: &[String],
    hint_lines: Vec<String>,
) {
    let mut files: Vec<FileFingerprint> =
        crate::latex_parser::LatexParser::extract_document_files(tex_path)
            .unwrap_or_else(|_| vec![tex_path.to_path_buf()])
            .into_iter()
            .chain(bib_paths.iter().cloned())
            .filter_map(|p| fingerprint_file(&p))
            .collect();
    let mut seen = std::collections::HashSet::new();
    files.retain(|fp| seen.insert(fp.path.clone()));
    let (status, headline) = if missing.is_empty() {
        (
            ReportStatus::Passed,
            format!("PASSED · {total} citation(s) found"),
        )
    } else {
        (
            ReportStatus::Failed,
            format!("FAIL · {} missing citation(s)", missing.len()),
        )
    };
    let mut lines = vec![format!(
        "Checked {total} citation(s) in {}",
        tex_path.display()
    )];
    if !missing.is_empty() {
        lines.push(format!("[ERROR] missing: {}", missing.join(", ")));
        lines.extend(hint_lines);
    }
    save_report(&CachedReport::new(
        "latex_check",
        tex_path,
        status,
        headline,
        format!("dider latex check {}", tex_path.display()),
        files,
        lines,
    ));
}

fn find_stale_files(files: &[FileFingerprint]) -> Vec<String> {
    let mut stale = Vec::new();
    for fp in files {
        let path = Path::new(&fp.path);
        let matches = std::fs::read(path)
            .ok()
            .is_some_and(|bytes| sha256_hex(&bytes) == fp.sha256);
        if !matches {
            let label = path
                .file_name()
                .and_then(|n| n.to_str())
                .map(ToString::to_string)
                .unwrap_or_else(|| fp.path.clone());
            stale.push(label);
        }
    }
    stale
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_report_cache_roundtrip_fresh_and_stale() {
        let _lock = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let dir = tempfile::tempdir().unwrap();
        let cache_dir = dir.path().join("reports");
        let _env = crate::config::TestEnvGuard::set("DIDER_REPORT_CACHE_DIR", &cache_dir);

        let bib = dir.path().join("refs.bib");
        std::fs::write(&bib, "@misc{a, title={A}}\n").unwrap();
        let fp = fingerprint_file(&bib).unwrap();
        let report = CachedReport::new(
            "audit",
            &bib,
            ReportStatus::Passed,
            "PASSED · 1/1 verified".to_string(),
            "dider clean audit refs.bib".to_string(),
            vec![fp],
            vec!["Total: 1".to_string()],
        );
        save_report(&report);

        let loaded = load_report("audit", &bib).unwrap();
        assert!(loaded.is_fresh());
        assert_eq!(loaded.report.status, ReportStatus::Passed);
        assert_eq!(loaded.report.summary_lines, vec!["Total: 1"]);

        // Modifying the file makes the cached report stale.
        std::fs::write(&bib, "@misc{a, title={Changed}}\n").unwrap();
        let stale = load_report("audit", &bib).unwrap();
        assert!(!stale.is_fresh());
        assert_eq!(stale.stale_files, vec!["refs.bib"]);

        // Removing the file also marks it stale.
        std::fs::remove_file(&bib).unwrap();
        let missing = load_report("audit", &bib).unwrap();
        assert!(!missing.is_fresh());
        assert_eq!(missing.stale_files, vec!["refs.bib"]);
    }

    #[test]
    fn test_report_cache_multi_file_preflight_fingerprint() {
        let _lock = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let dir = tempfile::tempdir().unwrap();
        let cache_dir = dir.path().join("reports");
        let _env = crate::config::TestEnvGuard::set("DIDER_REPORT_CACHE_DIR", &cache_dir);

        let tex = dir.path().join("paper.tex");
        let intro = dir.path().join("intro.tex");
        let bib = dir.path().join("refs.bib");
        std::fs::write(&tex, "\\input{intro}\n").unwrap();
        std::fs::write(&intro, "\\cite{a}\n").unwrap();
        std::fs::write(&bib, "@misc{a, title={A}}\n").unwrap();

        let files = vec![
            fingerprint_file(&tex).unwrap(),
            fingerprint_file(&intro).unwrap(),
            fingerprint_file(&bib).unwrap(),
        ];
        let report = CachedReport::new(
            "preflight",
            &tex,
            ReportStatus::Failed,
            "FAIL · 1 missing citation".to_string(),
            "dider latex preflight paper.tex".to_string(),
            files,
            vec!["Result: FAIL".to_string()],
        );
        save_report(&report);

        assert!(load_report("preflight", &tex).unwrap().is_fresh());
        std::fs::write(&intro, "\\cite{a,b}\n").unwrap();
        let stale = load_report("preflight", &tex).unwrap();
        assert!(!stale.is_fresh());
        assert_eq!(stale.stale_files, vec!["intro.tex"]);
    }
}
