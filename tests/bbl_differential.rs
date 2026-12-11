//! BibTeX `.bbl` differential test: formatting a `.bib` must not change
//! what BibTeX produces from it.
//!
//! For every tracked corpus `.bib` file (`git ls-files '*.bib'`, unioned
//! with the known list below so the check also works without git), and
//! for each style in `plain` and `alpha`:
//!
//! 1. Directory A gets the original file as `x.bib`; directory B gets
//!    the dider-formatted version as `x.bib`, produced through exactly
//!    the library path `dider bibfile format file` uses (see
//!    `src/commands/format.rs`): `load_bib_file`, the config-driven
//!    key-rewrite decision, then `format_bibliography`.
//! 2. Both directories get a hand-written `x.aux` (`\citation{*}`),
//!    and `bibtex x` is run there. Exit status, `x.bbl`, and the
//!    warning/error lines of `x.blg` are captured.
//! 3. The two `x.bbl` files must be byte-identical, and the formatted
//!    side must produce no more BibTeX warnings/errors than the
//!    original. Failures are collected across the corpus and reported
//!    with the file name and a unified-ish diff of the first differing
//!    `.bbl` lines.
//!
//! This needs a real `bibtex` binary, so it is tier3 (ignored by
//! default) and returns early with a note when `bibtex` is not on
//! `PATH`. No LaTeX and no network access are involved.
//!
//! One documented, expected difference: `out/test_2_enriched.bib`
//! contains 25 field values missing their outer braces (e.g.
//! `title = {{MTM}}-{{CM5000}}-...`). That is invalid BibTeX syntax:
//! BibTeX stops reading each such entry at the value and skips the
//! remainder, so the original side's `.bbl` holds truncated entries
//! and its `.blg` holds 25 errors. Dider's parser pre-pass
//! (`source_cleanup::clean_entries`, the same one
//! `parse_bib_with_hint` applies before parsing) deliberately
//! re-wraps such values in braces -- see the module doc in
//! `src/bibtex/source_cleanup.rs` -- so the formatted side is valid
//! BibTeX input and its `.bbl` legitimately contains the full text of
//! those entries. For that one file, and only when the original side
//! errors while the formatted side runs cleanly with no more
//! warnings, a differing `.bbl` is therefore expected and is reported
//! as a note instead of a failure.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The corpus known at the time of writing: fallback when
/// `git ls-files` is unavailable, and always checked if present.
const EXPECTED_CORPUS: &[&str] = &[
    "data/test_1.bib",
    "data/test_2.bib",
    "data/test_3.bib",
    "data/test_4.bib",
    "data/test_5.bib",
    "examples/bib/in/001.bib",
    "out/test_1_enriched.bib",
    "out/test_2_enriched.bib",
    "out/test_3_enriched.bib",
    "out/test_4_enriched.bib",
    "out/test_5_enriched.bib",
    "test_fixtures/benchmark_sample.bib",
];

/// Styles exercised for every corpus file.
const STYLES: &[&str] = &["plain", "alpha"];

/// The one corpus file whose original form BibTeX cannot fully read
/// (see the module doc): its values missing outer braces are repaired
/// by the formatter, so its `.bbl` is expected to grow.
const REPAIRED_INVALID_BIB: &str = "out/test_2_enriched.bib";

/// True when an executable named `bibtex` is on `PATH`.
fn bibtex_on_path() -> bool {
    let Some(path_var) = std::env::var_os("PATH") else {
        return false;
    };
    std::env::split_paths(&path_var).any(|dir| {
        let candidate = dir.join("bibtex");
        if !candidate.is_file() {
            return false;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::metadata(&candidate)
                .map(|m| m.permissions().mode() & 0o111 != 0)
                .unwrap_or(false)
        }
        #[cfg(not(unix))]
        {
            true
        }
    })
}

fn git_tracked_bib_files(root: &Path) -> Option<Vec<PathBuf>> {
    let out = Command::new("git")
        .args(["ls-files", "-z", "--", "*.bib"])
        .current_dir(root)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let files: Vec<PathBuf> = text
        .split('\0')
        .filter(|p| !p.trim().is_empty())
        .map(|p| root.join(p.trim()))
        .collect();
    (!files.is_empty()).then_some(files)
}

fn corpus_files(root: &Path) -> Vec<PathBuf> {
    let discovered = git_tracked_bib_files(root)
        .unwrap_or_else(|| EXPECTED_CORPUS.iter().map(|p| root.join(p)).collect());
    let mut set: BTreeSet<PathBuf> = discovered.into_iter().collect();
    for expected in EXPECTED_CORPUS {
        set.insert(root.join(expected));
    }
    set.into_iter().collect()
}

/// Formats one corpus file exactly as `dider bibfile format file`
/// does, minus the destination handling: parse with `load_bib_file`,
/// apply the config-driven key rewrite (`Config::rewrite_keys_enabled`,
/// off by default and under the `--nocfg` test setup), then
/// `format_bibliography`. Mirrors `run_format_file_dest` in
/// `src/commands/format.rs`.
fn formatted_bib(path: &Path) -> Result<String, String> {
    let bib = dider::load_bib_file(path).map_err(|e| format!("load_bib_file failed: {e:#}"))?;
    let output_bib = if dider::config::Config::rewrite_keys_enabled() {
        let style = dider::config::Config::key_style_resolved();
        dider::KeyGenerator::rewrite_database(bib, &style).0
    } else {
        bib
    };
    Ok(dider::formatter::format_bibliography(&output_bib))
}

/// Outcome of one `bibtex x` run in a scratch directory.
struct BibtexRun {
    success: bool,
    status_code: Option<i32>,
    bbl: Vec<u8>,
    /// `Warning--...` lines from `x.blg`, in file order.
    warnings: Vec<String>,
    /// Error count from the `.blg` summary line
    /// (`(There were N error messages)`), 0 when absent.
    error_count: usize,
}

impl BibtexRun {
    fn problems(&self) -> usize {
        self.warnings.len() + self.error_count
    }

    fn describe(&self) -> String {
        format!(
            "exit={} (success={}), {} warning(s), {} error(s)",
            self.status_code
                .map_or_else(|| "signal".to_string(), |c| c.to_string()),
            self.success,
            self.warnings.len(),
            self.error_count
        )
    }
}

/// Extracts the BibTeX warning lines and the error count from a
/// `.blg` log. Warnings are the `Warning--...` lines BibTeX emits;
/// errors are counted from the summary line, since individual error
/// lines (`I was expecting a ',' or a '}'`, `Repeated entry`, ...)
/// carry no common marker. The `warning$ -- N` line of the
/// function-call statistics is not a warning and is ignored.
fn parse_blg(blg: &str) -> (Vec<String>, usize) {
    let mut warnings = Vec::new();
    let mut error_count = 0usize;
    for line in blg.lines() {
        if line.starts_with("Warning--") {
            warnings.push(line.to_string());
        }
        if line.contains("error message") {
            error_count += line
                .split_whitespace()
                .filter_map(|tok| {
                    tok.trim_matches(|c| c == '(' || c == ')')
                        .parse::<usize>()
                        .ok()
                })
                .sum::<usize>();
        }
    }
    (warnings, error_count)
}

/// Writes the hand-made `x.aux` and runs `bibtex x` in `dir`,
/// capturing status, `x.bbl`, and the `.blg` warning/error lines.
fn run_bibtex(dir: &Path, style: &str) -> Result<BibtexRun, String> {
    let aux = format!("\\relax\n\\citation{{*}}\n\\bibstyle{{{style}}}\n\\bibdata{{x}}\n");
    std::fs::write(dir.join("x.aux"), aux)
        .map_err(|e| format!("cannot write x.aux in {}: {e}", dir.display()))?;
    let output = Command::new("bibtex")
        .arg("x")
        .current_dir(dir)
        .output()
        .map_err(|e| format!("cannot run bibtex in {}: {e}", dir.display()))?;
    let bbl = std::fs::read(dir.join("x.bbl")).unwrap_or_default();
    let blg = std::fs::read_to_string(dir.join("x.blg")).unwrap_or_default();
    let (warnings, error_count) = parse_blg(&blg);
    Ok(BibtexRun {
        success: output.status.success(),
        status_code: output.status.code(),
        bbl,
        warnings,
        error_count,
    })
}

/// Unified-ish diff: header, then the first differing line with a
/// little context, lines prefixed `-` (original) / `+` (formatted).
fn unifiedish_diff(original: &[u8], formatted: &[u8]) -> String {
    let a_text = String::from_utf8_lossy(original);
    let b_text = String::from_utf8_lossy(formatted);
    let a_lines: Vec<&str> = a_text.split_inclusive('\n').collect();
    let b_lines: Vec<&str> = b_text.split_inclusive('\n').collect();
    let mut out =
        String::from("--- x.bbl (original .bib, side A)\n+++ x.bbl (formatted .bib, side B)\n");
    let first = a_lines
        .iter()
        .zip(b_lines.iter())
        .position(|(x, y)| x != y)
        .unwrap_or_else(|| a_lines.len().min(b_lines.len()));
    if first >= a_lines.len() && first >= b_lines.len() {
        out.push_str(&format!(
            "@@ outputs agree on all {} line(s) but differ in bytes ({} vs {} bytes) @@\n",
            first,
            original.len(),
            formatted.len()
        ));
        return out;
    }
    out.push_str(&format!("@@ first differing line {} @@\n", first + 1));
    let context_start = first.saturating_sub(3);
    for line in &a_lines[context_start..first] {
        out.push_str(&format!(" {line}"));
        if !line.ends_with('\n') {
            out.push('\n');
        }
    }
    // Show the next few lines of each side as separate blocks: after
    // an insertion the lines shift, so pairing them line-by-line
    // would misalign the two sides.
    let show = 6usize;
    for line in a_lines.iter().skip(first).take(show) {
        out.push_str(&format!("-{line}"));
        if !line.ends_with('\n') {
            out.push('\n');
        }
    }
    for line in b_lines.iter().skip(first).take(show) {
        out.push_str(&format!("+{line}"));
        if !line.ends_with('\n') {
            out.push('\n');
        }
    }
    out
}

/// True only for the documented repair case (module doc):
/// `REPAIRED_INVALID_BIB`, where the original side errors and the
/// formatted side is clean, so BibTeX reads entries in B that it had
/// to skip in A and the `.bbl` legitimately differs.
fn is_documented_repair(label: &str, original: &BibtexRun, formatted: &BibtexRun) -> bool {
    label == REPAIRED_INVALID_BIB
        && !original.success
        && original.error_count > 0
        && formatted.success
        && formatted.error_count == 0
}

fn check_style(label: &str, path: &Path, formatted: &str, style: &str, failures: &mut Vec<String>) {
    let side_a = match tempfile::tempdir() {
        Ok(dir) => dir,
        Err(e) => {
            failures.push(format!("{label} [{style}]: cannot create temp dir A: {e}"));
            return;
        }
    };
    let side_b = match tempfile::tempdir() {
        Ok(dir) => dir,
        Err(e) => {
            failures.push(format!("{label} [{style}]: cannot create temp dir B: {e}"));
            return;
        }
    };
    if let Err(e) = std::fs::copy(path, side_a.path().join("x.bib")) {
        failures.push(format!("{label} [{style}]: cannot copy original to A: {e}"));
        return;
    }
    if let Err(e) = std::fs::write(side_b.path().join("x.bib"), formatted) {
        failures.push(format!(
            "{label} [{style}]: cannot write formatted bib to B: {e}"
        ));
        return;
    }
    let run_a = match run_bibtex(side_a.path(), style) {
        Ok(run) => run,
        Err(e) => {
            failures.push(format!("{label} [{style}]: bibtex run A failed: {e}"));
            return;
        }
    };
    let run_b = match run_bibtex(side_b.path(), style) {
        Ok(run) => run,
        Err(e) => {
            failures.push(format!("{label} [{style}]: bibtex run B failed: {e}"));
            return;
        }
    };
    if run_b.problems() > run_a.problems() || (run_a.success && !run_b.success) {
        let mut detail = format!(
            "{label} [{style}]: formatted .bib produces more bibtex warnings/errors \
             than the original (A: {}; B: {})",
            run_a.describe(),
            run_b.describe()
        );
        for warning in run_b.warnings.iter().take(10) {
            detail.push_str(&format!("\n  B warning: {warning}"));
        }
        failures.push(detail);
    }
    if run_a.bbl != run_b.bbl {
        let diff = unifiedish_diff(&run_a.bbl, &run_b.bbl);
        if is_documented_repair(label, &run_a, &run_b) {
            eprintln!(
                "note: {label} [{style}]: x.bbl differs as expected for the documented \
                 repair of values missing outer braces (A: {}; B: {})\n{diff}",
                run_a.describe(),
                run_b.describe()
            );
        } else {
            failures.push(format!(
                "{label} [{style}]: x.bbl differs between original (A: {}) and \
                 formatted (B: {}) .bib\n{diff}",
                run_a.describe(),
                run_b.describe()
            ));
        }
    }
}

/// Restores the global nocfg flag on drop (including on panic). This
/// binary has a single test, so no mutex is needed to serialize it.
struct NocfgGuard(bool);

impl NocfgGuard {
    fn set(value: bool) -> Self {
        let previous = dider::config::is_nocfg();
        dider::config::set_nocfg(value);
        Self(previous)
    }
}

impl Drop for NocfgGuard {
    fn drop(&mut self) {
        dider::config::set_nocfg(self.0);
    }
}

#[test]
#[ignore = "tier3: needs bibtex"]
fn bbl_differential_plain_and_alpha() {
    if !bibtex_on_path() {
        eprintln!("note: bibtex not found on PATH; skipping bbl differential test");
        return;
    }
    // The formatter loads an external shortcuts registry from config;
    // disable config so the check is hermetic and independent of the
    // developer's `shortcuts_bib` (the `--nocfg` test setup), exactly
    // as in `tests/format_invariants.rs`.
    let _nocfg = NocfgGuard::set(true);
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let files = corpus_files(root);
    let mut failures: Vec<String> = Vec::new();
    if files.is_empty() {
        failures.push("corpus discovery returned no .bib files".to_string());
    }
    for expected in EXPECTED_CORPUS {
        if !root.join(expected).exists() {
            failures.push(format!("{expected}: expected corpus file is missing"));
        }
    }
    for path in &files {
        let label = path
            .strip_prefix(root)
            .unwrap_or(path)
            .to_string_lossy()
            .into_owned();
        match formatted_bib(path) {
            Ok(formatted) => {
                for style in STYLES {
                    check_style(&label, path, &formatted, style, &mut failures);
                }
            }
            Err(e) => failures.push(format!("{label}: {e}")),
        }
    }
    assert!(
        failures.is_empty(),
        "{} bbl differential failure(s):\n\n{}",
        failures.len(),
        failures.join("\n\n")
    );
}
