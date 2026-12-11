//! Corpus invariants for the BibTeX parser/formatter pair, over every
//! tracked `.bib` file in the repository.
//!
//! For each corpus file, with `parse` meaning the production pre-pass
//! ([`dider::bibtex::source_cleanup::clean_entries`], the same one
//! `parse_bib_with_hint` applies) followed by an explicit
//! [`dider::parser::Engine`] (so both engines can run in one process
//! without the global `DIDER_PARSER`/`set_engine` state):
//!
//! 1. Idempotence: `format(parse(text))` is byte-identical to
//!    `format(parse(format(parse(text))))`, for each engine.
//! 2. Parser parity: formatting the nom engine's parse and the biblatex
//!    engine's parse gives byte-identical output.
//! 3. Preservation: the formatted output keeps every `@string`
//!    definition (unused ones and differing redefinitions included --
//!    occurrences are counted), every `@preamble`, and every entry key,
//!    and the entry count is unchanged.
//!
//! Two documented normalizations narrow (3) only where dider states the
//! behaviour explicitly: exact-duplicate `@string` definitions (same
//! name and same canonical value) collapse to one, and an empty
//! `@preamble{""}` carries no text and is dropped. Differing
//! redefinitions are never collapsed.
//!
//! Failures are collected across the whole corpus and reported with the
//! file name and the first differing line. No network access.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;

use dider::bibtex::source_cleanup::clean_entries;
use dider::formatter::format_bibliography;
use dider::parser::Engine;

/// The corpus known at the time of writing. It is the fallback when
/// `git ls-files` is unavailable (for example in a packaged source
/// tree), and is unioned into the discovered set so these files are
/// always checked; the test also asserts each of them exists.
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

/// Parses with one explicit engine (after the production source
/// cleanup) and formats; returns the entry count and the output.
fn format_with(engine: Engine, text: &str) -> Result<(usize, String), String> {
    let (cleaned, _) = clean_entries(text);
    let db = engine
        .parse(&cleaned)
        .map_err(|e| format!("{engine:?} parse failed: {e}"))?;
    let count = db.len();
    Ok((count, format_bibliography(&db)))
}

fn first_difference(a: &str, b: &str) -> String {
    let a_lines: Vec<&str> = a.lines().collect();
    let b_lines: Vec<&str> = b.lines().collect();
    for (i, (x, y)) in a_lines.iter().zip(b_lines.iter()).enumerate() {
        if x != y {
            return format!(
                "first differing line {}:\n  first:  {x:?}\n  second: {y:?}",
                i + 1
            );
        }
    }
    format!(
        "outputs agree on {} common line(s) but differ in length \
         ({} vs {} bytes, {} vs {} lines; trailing newline counts)",
        a_lines.len().min(b_lines.len()),
        a.len(),
        b.len(),
        a_lines.len(),
        b_lines.len()
    )
}

fn check_equal(label: &str, what: &str, a: &str, b: &str, failures: &mut Vec<String>) {
    if a != b {
        failures.push(format!(
            "{label}: {what} mismatch\n{}",
            first_difference(a, b)
        ));
    }
}

// ----- Independent source scan (does not use the parser under test) -----

#[derive(Default)]
struct SourceScan {
    /// `(lowercased name, normalized value)` per `@string` definition.
    strings: Vec<(String, String)>,
    /// Core text per non-empty `@preamble`.
    preambles: Vec<String>,
    /// Entry keys in file order, duplicates kept.
    entry_keys: Vec<String>,
}

fn is_name_byte(b: u8) -> bool {
    !b.is_ascii_whitespace() && !b"{}()\",=#%@'".contains(&b)
}

/// True when an `@` at `at` sits after a `%` on its line, i.e. in a
/// comment. Mirrors the parser scanner's rule for free text.
fn commented_out(text: &str, at: usize) -> bool {
    let start = text[..at].rfind('\n').map_or(0, |i| i + 1);
    text[start..at].contains('%')
}

/// Index of the delimiter closing the item opened at `open`, honouring
/// nested braces (the same item-skipping rule the parser scanner uses).
fn item_end(bytes: &[u8], open: usize, close: u8) -> Option<usize> {
    let mut depth = 0usize;
    for (i, &b) in bytes.iter().enumerate().skip(open + 1) {
        match b {
            b'{' => depth += 1,
            b'}' => {
                if close == b'}' && depth == 0 {
                    return Some(i);
                }
                depth = depth.saturating_sub(1);
            }
            b')' if close == b')' && depth == 0 => return Some(i),
            _ => {}
        }
    }
    None
}

/// Index of the `}` matching the `{` at `open`.
fn matching_brace(bytes: &[u8], open: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (i, &b) in bytes.iter().enumerate().skip(open) {
        match b {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
    }
    None
}

#[derive(Clone, Copy, PartialEq)]
enum PieceKind {
    Braced,
    Quoted,
    Bare,
}

/// Splits a BibTeX value into its `#`-separated pieces: kind and inner
/// text (delimiters stripped). Tolerant: stops at the first piece it
/// cannot read.
fn parse_pieces(value: &str) -> Vec<(PieceKind, String)> {
    let bytes = value.as_bytes();
    let mut pieces = Vec::new();
    let mut pos = 0usize;
    loop {
        pos = skip_ws(bytes, pos);
        let Some(piece) = read_piece(bytes, value, pos) else {
            return pieces;
        };
        let (next, kind_text) = piece;
        pieces.push(kind_text);
        pos = skip_ws(bytes, next);
        if bytes.get(pos) != Some(&b'#') {
            return pieces;
        }
        pos += 1;
    }
}

fn skip_ws(bytes: &[u8], mut pos: usize) -> usize {
    while bytes.get(pos).is_some_and(u8::is_ascii_whitespace) {
        pos += 1;
    }
    pos
}

fn read_piece(bytes: &[u8], value: &str, pos: usize) -> Option<(usize, (PieceKind, String))> {
    match *bytes.get(pos)? {
        b'{' => {
            let close = matching_brace(bytes, pos)?;
            Some((
                close + 1,
                (PieceKind::Braced, value[pos + 1..close].to_string()),
            ))
        }
        b'"' => {
            let close = quoted_end(bytes, pos)?;
            Some((
                close + 1,
                (PieceKind::Quoted, value[pos + 1..close].to_string()),
            ))
        }
        _ => {
            let mut end = pos;
            while bytes
                .get(end)
                .is_some_and(|&b| !b.is_ascii_whitespace() && b != b'#')
            {
                end += 1;
            }
            (end > pos).then(|| (end, (PieceKind::Bare, value[pos..end].to_string())))
        }
    }
}

/// Index of the closing quote of a quoted piece opened at `open`;
/// `"` inside braces does not end it.
fn quoted_end(bytes: &[u8], open: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (i, &b) in bytes.iter().enumerate().skip(open + 1) {
        match b {
            b'{' => depth += 1,
            b'}' => depth = depth.saturating_sub(1),
            b'"' if depth == 0 => return Some(i),
            _ => {}
        }
    }
    None
}

/// Canonical form of a `@string` value for distinctness: a single-piece
/// value by its literal text (so `{X}` and `"X"` are the same definition,
/// matching the formatter's canonical literal), a concatenation by its
/// pieces so `{a} # {b}` still differs from `{ab}`.
fn normalized_string_value(value: &str) -> String {
    let pieces = parse_pieces(value);
    if pieces.len() == 1 {
        return pieces[0].1.trim().to_string();
    }
    pieces
        .iter()
        .map(|(kind, text)| match kind {
            PieceKind::Braced => format!("{{{}}}", text.trim()),
            PieceKind::Quoted => format!("\"{text}\""),
            PieceKind::Bare => text.clone(),
        })
        .collect::<Vec<_>>()
        .join("#")
}

/// Core literal text of a `@preamble` body: concatenation pieces joined
/// with delimiters (and empty `""` pads) removed.
fn preamble_core(body: &str) -> String {
    parse_pieces(body)
        .iter()
        .map(|(kind, text)| match kind {
            PieceKind::Braced => text.trim().to_string(),
            _ => text.clone(),
        })
        .collect()
}

/// Splits a `@string` body into `(name, normalized value)` at the first
/// `=` at brace depth zero.
fn string_definition(body: &str) -> Option<(String, String)> {
    let bytes = body.as_bytes();
    let mut depth = 0usize;
    for (i, &b) in bytes.iter().enumerate() {
        match b {
            b'{' => depth += 1,
            b'}' => depth = depth.saturating_sub(1),
            b'=' if depth == 0 => {
                let name = body[..i].trim().to_string();
                return (!name.is_empty()).then(|| {
                    (
                        name.to_ascii_lowercase(),
                        normalized_string_value(&body[i + 1..]),
                    )
                });
            }
            _ => {}
        }
    }
    None
}

/// Records one scanned item in `scan`.
fn record_item(scan: &mut SourceScan, kind: &str, body: &str, close: u8) {
    match kind {
        "string" => {
            if let Some(def) = string_definition(body) {
                scan.strings.push(def);
            }
        }
        "preamble" => {
            let core = preamble_core(body).trim().to_string();
            if !core.is_empty() {
                scan.preambles.push(core);
            }
        }
        "comment" => {}
        _ => {
            let key = body
                .split(|c| c == ',' || c == char::from(close))
                .next()
                .unwrap_or("")
                .trim();
            if !key.is_empty() {
                scan.entry_keys.push(key.to_string());
            }
        }
    }
}

fn scan_source(text: &str) -> SourceScan {
    let bytes = text.as_bytes();
    let mut scan = SourceScan::default();
    let mut pos = 0usize;
    while let Some(rel) = text[pos..].find('@') {
        let at = pos + rel;
        pos = at + 1;
        if commented_out(text, at) {
            continue;
        }
        let Some((kind, open, close)) = item_header(bytes, at) else {
            continue;
        };
        let Some(end) = item_end(bytes, open, close) else {
            break;
        };
        record_item(&mut scan, &kind, &text[open + 1..end], close);
        pos = end + 1;
    }
    scan
}

/// `(lowercased type, open index, close delimiter)` for the item at
/// `at`, or `None` when the `@` does not start an item.
fn item_header(bytes: &[u8], at: usize) -> Option<(String, usize, u8)> {
    let mut pos = at + 1;
    let start = pos;
    while bytes.get(pos).is_some_and(|&b| is_name_byte(b)) {
        pos += 1;
    }
    if pos == start {
        return None;
    }
    let kind = std::str::from_utf8(&bytes[start..pos])
        .ok()?
        .to_ascii_lowercase();
    let open = skip_ws(bytes, pos);
    let close = match bytes.get(open) {
        Some(b'{') => b'}',
        Some(b'(') => b')',
        _ => return None,
    };
    Some((kind, open, close))
}

// ----- Preservation comparison -----

fn counts_of(items: &[String]) -> BTreeMap<String, usize> {
    let mut counts = BTreeMap::new();
    for item in items {
        *counts.entry(item.clone()).or_default() += 1;
    }
    counts
}

fn name_counts(defs: &[(String, String)]) -> BTreeMap<String, usize> {
    let mut counts = BTreeMap::new();
    for (name, _) in defs {
        *counts.entry(name.clone()).or_default() += 1;
    }
    counts
}

/// First key whose count differs between the two multisets.
fn first_count_mismatch(
    expected: &BTreeMap<String, usize>,
    actual: &BTreeMap<String, usize>,
) -> Option<String> {
    for (key, want) in expected {
        match actual.get(key) {
            Some(got) if got == want => {}
            Some(got) => return Some(format!("{key:?}: expected {want}, found {got}")),
            None => return Some(format!("{key:?}: expected {want}, found 0 (missing)")),
        }
    }
    for (key, got) in actual {
        if !expected.contains_key(key) {
            return Some(format!("{key:?}: unexpected {got} occurrence(s)"));
        }
    }
    None
}

fn check_multiset(
    label: &str,
    what: &str,
    expected: &[String],
    actual: &[String],
    failures: &mut Vec<String>,
) {
    let want = counts_of(expected);
    let got = counts_of(actual);
    if let Some(detail) = first_count_mismatch(&want, &got) {
        failures.push(format!("{label}: {what} not preserved ({detail})"));
    }
}

fn check_strings(
    label: &str,
    expected: &[(String, String)],
    actual: &[(String, String)],
    failures: &mut Vec<String>,
) {
    // Exact-duplicate definitions collapse in the parser by design, so
    // occurrences are counted over distinct (name, value) definitions;
    // differing redefinitions keep distinct values and must all survive.
    let want: BTreeSet<&(String, String)> = expected.iter().collect();
    let got: BTreeSet<&(String, String)> = actual.iter().collect();
    if want != got {
        if let Some(def) = want.difference(&got).next() {
            failures.push(format!(
                "{label}: @string definition not preserved: {} = {:?}",
                def.0, def.1
            ));
        }
        if let Some(def) = got.difference(&want).next() {
            failures.push(format!(
                "{label}: unexpected @string definition in output: {} = {:?}",
                def.0, def.1
            ));
        }
        return;
    }
    let distinct: Vec<(String, String)> = want
        .iter()
        .map(|(n, v)| ((*n).clone(), (*v).clone()))
        .collect();
    let distinct_counts = name_counts(&distinct);
    let got_counts = name_counts(actual);
    if distinct_counts != got_counts {
        failures.push(format!(
            "{label}: @string occurrence counts differ: distinct definitions \
             {distinct_counts:?} vs output definitions {got_counts:?}"
        ));
    }
}

fn check_preservation(
    label: &str,
    input: &str,
    output: &str,
    parsed_entry_count: usize,
    failures: &mut Vec<String>,
) {
    let before = scan_source(input);
    let after = scan_source(output);
    if parsed_entry_count != before.entry_keys.len() {
        failures.push(format!(
            "{label}: parsed entry count {parsed_entry_count} != \
             independently scanned entry count {}",
            before.entry_keys.len()
        ));
    }
    check_multiset(
        label,
        "entry keys",
        &before.entry_keys,
        &after.entry_keys,
        failures,
    );
    check_multiset(
        label,
        "@preamble bodies",
        &before.preambles,
        &after.preambles,
        failures,
    );
    check_strings(label, &before.strings, &after.strings, failures);
}

// ----- Per-file invariant checks -----

fn check_engine_round(
    label: &str,
    engine: Engine,
    engine_name: &str,
    first: &str,
    failures: &mut Vec<String>,
) {
    match format_with(engine, first) {
        Ok((_, second)) => check_equal(
            label,
            &format!("{engine_name} idempotence"),
            first,
            &second,
            failures,
        ),
        Err(e) => failures.push(format!(
            "{label}: {engine_name} re-parse of formatted output failed: {e}"
        )),
    }
}

fn check_corpus_file(root: &Path, path: &Path, failures: &mut Vec<String>) {
    let label = path
        .strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .into_owned();
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) => {
            failures.push(format!("{label}: cannot read corpus file: {e}"));
            return;
        }
    };
    let nom = format_with(Engine::Nom, &text);
    let biblatex = format_with(Engine::Biblatex, &text);
    match (&nom, &biblatex) {
        (Ok((_, nom_out)), Ok((_, bib_out))) => {
            check_equal(
                &label,
                "nom/biblatex parser parity",
                nom_out,
                bib_out,
                failures,
            );
        }
        _ => {
            if let Err(e) = &nom {
                failures.push(format!("{label}: nom engine: {e}"));
            }
            if let Err(e) = &biblatex {
                failures.push(format!("{label}: biblatex engine: {e}"));
            }
        }
    }
    if let Ok((count, nom_out)) = &nom {
        check_engine_round(&label, Engine::Nom, "nom", nom_out, failures);
        check_preservation(&label, &text, nom_out, *count, failures);
    }
    if let Ok((_, bib_out)) = &biblatex {
        check_engine_round(&label, Engine::Biblatex, "biblatex", bib_out, failures);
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
fn corpus_parse_format_invariants() {
    // The formatter loads an external shortcuts registry from config;
    // disable config so the corpus check is hermetic and independent of
    // the developer's `shortcuts_bib` (the `--nocfg` test setup).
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
        check_corpus_file(root, path, &mut failures);
    }
    assert!(
        failures.is_empty(),
        "{} corpus invariant failure(s):\n{}",
        failures.len(),
        failures.join("\n\n")
    );
}
