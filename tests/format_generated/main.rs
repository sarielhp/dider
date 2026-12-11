//! Generated-input invariants for the BibTeX parser/formatter pair.
//!
//! A small deterministic generator (xorshift64*, fixed seeds, no extra
//! crates) builds a few hundred small valid `.bib` documents combining
//! `@string` definitions (plain quoted/braced values, `#` concatenations
//! with other macros, differing redefinitions, unused macros, mixed-case
//! names), `@preamble` blocks (braced and quoted pieces, concatenations),
//! `%` comment lines, `@comment{...}` blocks, and entries whose fields
//! use braced values with nested braces, quoted values, bare macro
//! references, concatenations, bare numbers, month macros, LaTeX accents,
//! math, and hyphenated names.
//!
//! For every generated document the same properties as
//! `tests/format_invariants.rs` are asserted (the independent scanner and
//! check helpers are adapted from that file, since integration tests
//! cannot import each other):
//!
//! 1. Idempotence: formatting is byte-identical on a second pass, for
//!    each engine.
//! 2. Parser parity: the nom and biblatex engines produce byte-identical
//!    formatted output.
//! 3. Preservation: every `@string` definition, `@preamble`, and entry
//!    key survives and the entry count is unchanged (with the two
//!    documented normalizations from the corpus test: exact-duplicate
//!    `@string` definitions collapse, and an empty `@preamble` is
//!    dropped -- the generator therefore never relies on either).
//! 4. Every bare macro reference in the input still appears (at least as
//!    many times, case-insensitively) as a bare reference in the output,
//!    rather than being expanded or turned into a literal.
//!
//! On failure the seed and the generated document are printed. No
//! network access.

mod docgen;
mod generator;
mod props;
mod regressions;
mod scan;

use docgen::generate_document;
use props::{NOCFG_MUTEX, NocfgGuard, check_document};

const DOCUMENT_COUNT: u64 = 300;
const SEED_BASE: u64 = 0x5EED_2026_1223_0001;

fn seed_for(index: u64) -> u64 {
    SEED_BASE.wrapping_add(index.wrapping_mul(0x9E37_79B9_7F4A_7C15)) | 1
}

#[test]
fn generated_parse_format_invariants() {
    // The formatter loads an external shortcuts registry from config;
    // disable config so the check is hermetic (as in the corpus test).
    // Hold the binary-local mutex for the whole body and restore the
    // nocfg flag via the guard on drop (including on panic).
    let _lock = NOCFG_MUTEX.lock().unwrap_or_else(|e| e.into_inner());
    let _nocfg = NocfgGuard::set(true);
    let mut failures: Vec<String> = Vec::new();
    for index in 0..DOCUMENT_COUNT {
        let seed = seed_for(index);
        let doc = generate_document(seed);
        failures.extend(check_document(seed, &doc));
    }
    assert!(
        failures.is_empty(),
        "{} generated document(s) failed invariants:\n\n{}",
        failures.len(),
        failures.join("\n\n")
    );
}

#[test]
fn generator_is_deterministic_and_covers_required_shapes() {
    let seed = seed_for(7);
    assert_eq!(generate_document(seed), generate_document(seed));
    let docs: Vec<String> = (0..DOCUMENT_COUNT)
        .map(|index| generate_document(seed_for(index)))
        .collect();
    let lower = docs.join("\n").to_ascii_lowercase();
    for token in [
        "@string",
        "@preamble",
        "@comment{",
        "% generated",
        "#",
        "har{-}peled",
        "$o(n",
        r#"{\"o}"#,
        "month",
        "jan",
        "feb",
    ] {
        assert!(lower.contains(token), "generator never produced {token:?}");
    }
}
