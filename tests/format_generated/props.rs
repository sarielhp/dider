//! Property-check helpers: idempotence, parser parity, preservation,
//! and bare-reference checks. The independent source scanner lives in
//! `scan` because the checks plus the scanner exceed the file-size budget
//! if kept together; both are adapted from `tests/format_invariants.rs`
//! (integration tests cannot import each other).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;

/// Serializes every test in this binary that flips the global nocfg flag
/// or reads config through it. (Integration tests link the library built
/// without `cfg(test)`, so `crate::config::TEST_ENV_MUTEX` is unavailable
/// here; this binary-local mutex is the equivalent serializer.)
pub(super) static NOCFG_MUTEX: Mutex<()> = Mutex::new(());

/// Restores the global nocfg flag on drop (including on panic). Hold
/// [`NOCFG_MUTEX`] alongside it.
pub(super) struct NocfgGuard(bool);

impl NocfgGuard {
    pub(super) fn set(value: bool) -> Self {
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

use dider::bibtex::source_cleanup::clean_entries;
use dider::formatter::format_bibliography;
use dider::parser::Engine;

use super::scan::{SourceScan, scan_source};

// ----- Shared parse/format driver (adapted from format_invariants.rs) -----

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

/// Checks one document against all invariants; returns failure reports
/// (without the document itself, which the caller adds for context).
pub(super) fn check_document(seed: u64, doc: &str) -> Vec<String> {
    let label = format!("seed {seed} (0x{seed:016x})");
    let mut failures: Vec<String> = Vec::new();
    let nom = format_with(Engine::Nom, doc);
    let biblatex = format_with(Engine::Biblatex, doc);
    match (&nom, &biblatex) {
        (Ok((_, nom_out)), Ok((_, bib_out))) => {
            check_equal(
                &label,
                "nom/biblatex parser parity",
                nom_out,
                bib_out,
                &mut failures,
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
        check_engine_round(&label, Engine::Nom, "nom", nom_out, &mut failures);
        let before = scan_source(doc);
        let after = scan_source(nom_out);
        check_preservation(&label, &before, &after, *count, &mut failures);
        check_bare_refs(&label, &before, &after, &mut failures);
    }
    if let Ok((_, bib_out)) = &biblatex {
        check_engine_round(&label, Engine::Biblatex, "biblatex", bib_out, &mut failures);
    }
    if failures.is_empty() {
        failures
    } else {
        vec![format!(
            "{label}: {} invariant failure(s)\n--- generated document (seed {seed}) ---\n{doc}--- failure details ---\n{}",
            failures.len(),
            failures.join("\n")
        )]
    }
}

pub(super) fn assert_invariants(doc: &str) {
    let _lock = NOCFG_MUTEX.lock().unwrap_or_else(|e| e.into_inner());
    let _nocfg = NocfgGuard::set(true);
    let failures = check_document(0, doc);
    assert!(
        failures.is_empty(),
        "invariant failures for document:\n{doc}\n{}",
        failures.join("\n\n")
    );
}

// ----- Preservation comparison (adapted from format_invariants.rs) -----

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
    before: &SourceScan,
    after: &SourceScan,
    parsed_entry_count: usize,
    failures: &mut Vec<String>,
) {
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

/// Every bare macro reference in the input must still be present (at
/// least as many times, case-insensitively) as a bare reference in the
/// output. Extra bare references are allowed: the formatter legitimately
/// canonicalizes a braced literal that names a macro (e.g. a braced
/// month or venue) into the bare macro name.
fn check_bare_refs(
    label: &str,
    before: &SourceScan,
    after: &SourceScan,
    failures: &mut Vec<String>,
) {
    let want = counts_of(&before.bare_refs);
    let got = counts_of(&after.bare_refs);
    for (name, count) in &want {
        let found = got.get(name).copied().unwrap_or(0);
        if found < *count {
            failures.push(format!(
                "{label}: bare macro reference {name:?} appears {count} time(s) \
                 in the input but only {found} time(s) as a bare reference in the output"
            ));
        }
    }
}
