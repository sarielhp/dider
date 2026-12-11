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

use std::collections::{BTreeMap, BTreeSet, HashSet};

use dider::bibtex::source_cleanup::clean_entries;
use dider::formatter::format_bibliography;
use dider::parser::Engine;

const DOCUMENT_COUNT: u64 = 300;
const SEED_BASE: u64 = 0x5EED_2026_1223_0001;

fn seed_for(index: u64) -> u64 {
    SEED_BASE.wrapping_add(index.wrapping_mul(0x9E37_79B9_7F4A_7C15)) | 1
}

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
fn check_document(seed: u64, doc: &str) -> Vec<String> {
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

fn assert_invariants(doc: &str) {
    dider::config::set_nocfg(true);
    let failures = check_document(0, doc);
    assert!(
        failures.is_empty(),
        "invariant failures for document:\n{doc}\n{}",
        failures.join("\n\n")
    );
}

// ----- Independent source scan (adapted from format_invariants.rs) -----

#[derive(Default)]
struct SourceScan {
    strings: Vec<(String, String)>,
    preambles: Vec<String>,
    entry_keys: Vec<String>,
    /// Lowercased bare macro names referenced by `@string` values,
    /// `@preamble` bodies, and entry fields (numeric bare words excluded).
    bare_refs: Vec<String>,
}

fn is_name_byte(b: u8) -> bool {
    !b.is_ascii_whitespace() && !b"{}()\",=#%@'".contains(&b)
}

fn commented_out(text: &str, at: usize) -> bool {
    let start = text[..at].rfind('\n').map_or(0, |i| i + 1);
    text[start..at].contains('%')
}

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

fn skip_ws(bytes: &[u8], mut pos: usize) -> usize {
    while bytes.get(pos).is_some_and(u8::is_ascii_whitespace) {
        pos += 1;
    }
    pos
}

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

fn preamble_core(body: &str) -> String {
    parse_pieces(body)
        .iter()
        .map(|(kind, text)| match kind {
            PieceKind::Braced => text.trim().to_string(),
            _ => text.clone(),
        })
        .collect()
}

fn string_definition(body: &str) -> Option<(String, String)> {
    let value = string_value_slice(body)?;
    let eq = body.len() - value.len() - 1;
    let name = body[..eq].trim().to_string();
    (!name.is_empty()).then(|| (name.to_ascii_lowercase(), normalized_string_value(value)))
}

fn string_value_slice(body: &str) -> Option<&str> {
    let bytes = body.as_bytes();
    let mut depth = 0usize;
    for (i, &b) in bytes.iter().enumerate() {
        match b {
            b'{' => depth += 1,
            b'}' => depth = depth.saturating_sub(1),
            b'=' if depth == 0 => return Some(&body[i + 1..]),
            _ => {}
        }
    }
    None
}

/// Bare (non-numeric) macro names in a `#`-separated value, lowercased.
fn bare_refs_in_value(value: &str) -> Vec<String> {
    parse_pieces(value)
        .into_iter()
        .filter_map(|(kind, text)| match kind {
            PieceKind::Bare if !text.bytes().all(|b| b.is_ascii_digit()) => {
                Some(text.to_ascii_lowercase())
            }
            _ => None,
        })
        .collect()
}

/// Bare macro names in one entry field value starting at `pos` in the
/// entry body; advances `pos` past the value.
fn value_bare_refs(bytes: &[u8], value: &str, pos: &mut usize) -> Vec<String> {
    let mut refs = Vec::new();
    loop {
        *pos = skip_ws(bytes, *pos);
        match bytes.get(*pos) {
            Some(b'{') => match matching_brace(bytes, *pos) {
                Some(close) => *pos = close + 1,
                None => return refs,
            },
            Some(b'"') => match quoted_end(bytes, *pos) {
                Some(close) => *pos = close + 1,
                None => return refs,
            },
            Some(_) => {
                let start = *pos;
                while bytes
                    .get(*pos)
                    .is_some_and(|&b| !b.is_ascii_whitespace() && b != b'#' && b != b',')
                {
                    *pos += 1;
                }
                if *pos > start {
                    let token = &value[start..*pos];
                    if !token.bytes().all(|b| b.is_ascii_digit()) {
                        refs.push(token.to_ascii_lowercase());
                    }
                }
            }
            None => return refs,
        }
        *pos = skip_ws(bytes, *pos);
        if bytes.get(*pos) == Some(&b'#') {
            *pos += 1;
        } else {
            return refs;
        }
    }
}

/// Bare macro names in every field of an entry body (`key, f = v, ...`).
fn entry_bare_refs(body: &str) -> Vec<String> {
    let bytes = body.as_bytes();
    let Some(comma) = body.find(',') else {
        return Vec::new();
    };
    let mut pos = comma + 1;
    let mut refs = Vec::new();
    while pos < bytes.len() {
        pos = skip_ws(bytes, pos);
        if bytes.get(pos) == Some(&b',') {
            pos += 1;
            continue;
        }
        let name_start = pos;
        while bytes.get(pos).is_some_and(|&b| is_name_byte(b)) {
            pos += 1;
        }
        if pos == name_start {
            break;
        }
        pos = skip_ws(bytes, pos);
        if bytes.get(pos) != Some(&b'=') {
            break;
        }
        pos += 1;
        refs.extend(value_bare_refs(bytes, body, &mut pos));
    }
    refs
}

fn record_item(scan: &mut SourceScan, kind: &str, body: &str, close: u8) {
    match kind {
        "string" => {
            if let Some(def) = string_definition(body) {
                scan.strings.push(def);
            }
            if let Some(value) = string_value_slice(body) {
                scan.bare_refs.extend(bare_refs_in_value(value));
            }
        }
        "preamble" => {
            let core = preamble_core(body).trim().to_string();
            if !core.is_empty() {
                scan.preambles.push(core);
            }
            scan.bare_refs.extend(bare_refs_in_value(body));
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
            scan.bare_refs.extend(entry_bare_refs(body));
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

// ----- Deterministic generator -----

/// xorshift64* with a fixed seed per document.
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed | 1)
    }

    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next_u64() % u64::try_from(n.max(1)).unwrap_or(1)) as usize
    }

    fn chance(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }

    fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.below(items.len())]
    }

    fn shuffle<T>(&mut self, items: &mut [T]) {
        for i in (1..items.len()).rev() {
            let j = self.below(i + 1);
            items.swap(i, j);
        }
    }
}

fn capitalize(word: &str) -> String {
    let mut chars = word.chars();
    match chars.next() {
        Some(first) => {
            first.to_ascii_uppercase().to_string() + &chars.as_str().to_ascii_lowercase()
        }
        None => String::new(),
    }
}

fn alternate_case(word: &str) -> String {
    word.chars()
        .enumerate()
        .map(|(i, c)| {
            if i % 2 == 0 {
                c.to_ascii_uppercase()
            } else {
                c.to_ascii_lowercase()
            }
        })
        .collect()
}

/// Random casing of a word: lower, UPPER, Capitalized, aLtErNaTiNg, as-is.
fn case_variant(rng: &mut Rng, word: &str) -> String {
    match rng.below(5) {
        0 => word.to_ascii_lowercase(),
        1 => word.to_ascii_uppercase(),
        2 => capitalize(word),
        3 => alternate_case(word),
        _ => word.to_string(),
    }
}

const GENERIC_LITERALS: &[&str] = &[
    "Computational Geometry",
    "{DNA} Computing",
    "Har{-}Peled and Others",
    "M{\\\"o}bius Strips",
    "Caf{\\\"o} Notes on {\\'E}tudes",
    "$O(n \\log n)$ Algorithms",
    "A = B, C: D Revisited",
    "C # Programming",
    "C\\# Programming",
    "{{Fully} Enclosed}",
    "{Nash} Equilibria",
    "50\\% of Cases",
    "On {Discrete} Structures and {Continuous} Relaxations",
    "A Very Long Title About Computational Geometry and Discrete Structures in Modern Computing",
];

const AUTHOR_LITERALS: &[&str] = &[
    "Har{-}Peled, Sariel",
    "Knuth, Donald E.",
    "M{\\\"o}bius, August and Jos{\\'e} Smith",
    "{von Neumann}, John",
    "Ada Lovelace and Alan Turing",
    "Doe, Jane and Har{-}Peled, Sariel",
];

const VENUE_LITERALS: &[&str] = &[
    "Proc. Sympos. Comput. Geom.",
    "Proc. 7th ",
    "Discrete & Computational Geometry",
    "J. ACM",
    "{Lecture Notes} in Computer Science",
    "Journal of {Algorithms}",
    "Proceedings of the Annual ACM Symposium on Computational Geometry and Discrete Structures",
];

const NOTE_LITERALS: &[&str] = &[
    "To appear in {Proc.}",
    "$\\alpha$-draft, {revised}",
    "See {Appendix} A",
    "100\\% checked",
    "Extended abstract",
];

const PREAMBLE_QUOTED_SAFE: &[&str] = &[
    "\\newcommand{\\gennote}{Generated note}",
    "\\providecommand{\\genmark}{x}",
    "\\def\\genprefix{Proc. }",
    "\\newcommand{\\genpair}[1]{(#1)}",
];

const PREAMBLE_BRACED_POOL: &[&str] = &[
    "\\newcommand{\\gennote}{Generated note}",
    "\\providecommand{\\genmark}{x}",
    "say \"hi\" there",
    "\\newcommand{\\genq}{\"quoted\"}",
];

const PAGE_LITERALS: &[&str] = &["12--23", "1--10", "e123--e130", "45--67"];

const URL_LITERALS: &[&str] = &[
    "https://example.org/papers/generated",
    "https://doi.org/10.1000/generated.2026",
    "https://example.org/conf/gen2026/program",
];

const DOI_LITERALS: &[&str] = &["10.1000/generated.2026", "10.1145/1234567.8901234"];

const MONTH_ABBR: &[&str] = &[
    "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
];

const MONTH_FULL: &[&str] = &[
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// Macro names that may be defined by `@string` in a generated document.
const MACRO_BASES: &[&str] = &["SOCG", "FOCS", "STOC", "IPL", "DCG", "ALGO", "GEOM", "NET"];

/// Macro names that are referenced but deliberately never defined in the
/// document (external abbreviations, as in a shared shortcuts file).
const EXTERNAL_MACROS: &[&str] = &["EXTPROC", "ALGORITHMICA", "JACM", "TOCS", "SIAMJ"];

#[derive(Clone, Copy, PartialEq)]
enum GenKind {
    Braced,
    Quoted,
    Bare,
}

#[derive(Clone)]
struct GenPiece {
    kind: GenKind,
    text: String,
}

impl GenPiece {
    fn braced(text: &str) -> Self {
        Self {
            kind: GenKind::Braced,
            text: text.to_string(),
        }
    }

    fn quoted(text: &str) -> Self {
        Self {
            kind: GenKind::Quoted,
            text: text.to_string(),
        }
    }

    fn bare(name: String) -> Self {
        Self {
            kind: GenKind::Bare,
            text: name,
        }
    }

    fn source(&self) -> String {
        match self.kind {
            GenKind::Braced => format!("{{{}}}", self.text),
            GenKind::Quoted => format!("\"{}\"", self.text),
            GenKind::Bare => self.text.clone(),
        }
    }
}

fn join_pieces(rng: &mut Rng, pieces: &[GenPiece]) -> String {
    let sep = rng.pick(&[" # ", " #", "# ", "#"]);
    pieces
        .iter()
        .map(GenPiece::source)
        .collect::<Vec<_>>()
        .join(sep)
}

#[derive(Clone, Copy, PartialEq)]
enum FieldKind {
    Generic,
    Venue,
    Month,
    Url,
    Pages,
    IsbnLike,
    Numeric { lo: u32, hi: u32 },
}

struct DocGen {
    rng: Rng,
    /// `@string` names as defined so far, in spelling and order.
    defined: Vec<String>,
    /// `(lowercased name, scanner-normalized value)` already emitted, so
    /// redefinitions always differ (exact duplicates collapse by design).
    used_defs: HashSet<(String, String)>,
    entry_counter: usize,
    unique_counter: usize,
}

impl DocGen {
    fn new(seed: u64) -> Self {
        Self {
            rng: Rng::new(seed),
            defined: Vec::new(),
            used_defs: HashSet::new(),
            entry_counter: 0,
            unique_counter: 0,
        }
    }

    fn lit<'a>(&mut self, pool: &'a [&str]) -> &'a str {
        self.rng.pick(pool)
    }

    fn joined(&mut self, pieces: Vec<GenPiece>) -> String {
        join_pieces(&mut self.rng, &pieces)
    }

    fn braced_lit(&mut self, pool: &[&str]) -> GenPiece {
        GenPiece::braced(self.lit(pool))
    }

    fn quoted_lit(&mut self, pool: &[&str]) -> GenPiece {
        GenPiece::quoted(self.lit(pool))
    }

    fn any_lit(&mut self, pool: &[&str]) -> GenPiece {
        if self.rng.chance(50) {
            self.braced_lit(pool)
        } else {
            self.quoted_lit(pool)
        }
    }

    /// A bare macro reference: usually a macro defined earlier in this
    /// document (in some casing), otherwise a deliberately undefined
    /// external name. Never the excluded name (no self-reference).
    fn macro_ref(&mut self, exclude_lower: Option<&str>) -> String {
        for _ in 0..16 {
            let candidate = if !self.defined.is_empty() && self.rng.chance(65) {
                self.rng.pick(&self.defined).clone()
            } else {
                (*self.rng.pick(EXTERNAL_MACROS)).to_string()
            };
            if exclude_lower.is_none_or(|ex| !candidate.eq_ignore_ascii_case(ex)) {
                return case_variant(&mut self.rng, &candidate);
            }
        }
        "EXTPROC".to_string()
    }

    fn macro_piece(&mut self, exclude_lower: Option<&str>) -> GenPiece {
        GenPiece::bare(self.macro_ref(exclude_lower))
    }

    /// A `#` concatenation of two or three pieces, always involving at
    /// least one bare macro reference.
    fn mixed_concat(&mut self, pool: &[&str], exclude_lower: Option<&str>) -> Vec<GenPiece> {
        match self.rng.below(6) {
            0 => vec![self.braced_lit(pool), self.macro_piece(exclude_lower)],
            1 => vec![self.quoted_lit(pool), self.macro_piece(exclude_lower)],
            2 => vec![self.macro_piece(exclude_lower), self.quoted_lit(pool)],
            3 => vec![
                self.braced_lit(pool),
                self.macro_piece(exclude_lower),
                self.quoted_lit(pool),
            ],
            4 => vec![
                self.quoted_lit(pool),
                self.macro_piece(exclude_lower),
                self.braced_lit(pool),
            ],
            _ => vec![self.macro_piece(exclude_lower), self.braced_lit(pool)],
        }
    }

    /// A `#` concatenation of literal pieces only.
    fn literal_concat(&mut self, pool: &[&str]) -> Vec<GenPiece> {
        let count = 2 + self.rng.below(2);
        (0..count).map(|_| self.any_lit(pool)).collect()
    }

    fn string_value_pieces(&mut self, current_lower: &str) -> Vec<GenPiece> {
        let pool: &[&str] = if self.rng.chance(70) {
            VENUE_LITERALS
        } else {
            GENERIC_LITERALS
        };
        match self.rng.below(100) {
            0..=29 => vec![self.braced_lit(pool)],
            30..=54 => vec![self.quoted_lit(pool)],
            55..=89 => self.mixed_concat(pool, Some(current_lower)),
            _ => vec![self.quoted_lit(pool), self.braced_lit(pool)],
        }
    }

    fn string_definition(&mut self) -> String {
        let base_lower = if !self.defined.is_empty() && self.rng.chance(30) {
            self.rng.pick(&self.defined).to_ascii_lowercase()
        } else {
            self.rng.pick(MACRO_BASES).to_ascii_lowercase()
        };
        let name = case_variant(&mut self.rng, &base_lower);
        let initial_pieces = self.string_value_pieces(&base_lower);
        let mut source = self.joined(initial_pieces);
        for _ in 0..6 {
            if !self
                .used_defs
                .contains(&(base_lower.clone(), normalized_string_value(&source)))
            {
                break;
            }
            let pieces = self.string_value_pieces(&base_lower);
            source = self.joined(pieces);
        }
        if self
            .used_defs
            .contains(&(base_lower.clone(), normalized_string_value(&source)))
        {
            self.unique_counter += 1;
            let unique = format!(
                "Generated {} rev{}",
                self.unique_counter,
                self.rng.below(100000)
            );
            source = GenPiece::braced(&unique).source();
        }
        self.used_defs
            .insert((base_lower.clone(), normalized_string_value(&source)));
        self.defined.push(name.clone());
        let keyword = case_variant(&mut self.rng, "string");
        let brace_gap = if self.rng.chance(10) { " " } else { "" };
        let eq = self.rng.pick(&[" = ", "=", " =", "= "]);
        format!("@{keyword}{brace_gap}{{{name}{eq}{source}}}")
    }

    fn preamble(&mut self) -> String {
        let pieces = match self.rng.below(100) {
            0..=24 => vec![self.braced_lit(PREAMBLE_BRACED_POOL)],
            25..=44 => vec![self.quoted_lit(PREAMBLE_QUOTED_SAFE)],
            45..=69 => self.mixed_concat(PREAMBLE_QUOTED_SAFE, None),
            70..=84 => vec![
                self.braced_lit(PREAMBLE_QUOTED_SAFE),
                self.macro_piece(None),
                self.quoted_lit(PREAMBLE_QUOTED_SAFE),
            ],
            _ => vec![
                self.quoted_lit(PREAMBLE_QUOTED_SAFE),
                self.braced_lit(PREAMBLE_QUOTED_SAFE),
            ],
        };
        let keyword = case_variant(&mut self.rng, "preamble");
        let source = join_pieces(&mut self.rng, &pieces);
        format!("@{keyword}{{{source}}}")
    }

    fn comment_block(&mut self) -> String {
        let n = self.rng.below(100000);
        match self.rng.below(4) {
            0 => format!("@comment{{generated comment {n}}}"),
            1 => format!("@comment{{{{nested}} note {n}}}"),
            2 => format!("@comment{{% generated percent note {n}}}"),
            _ => format!("@comment{{first line {n}\nsecond line}}"),
        }
    }

    fn percent_line(&mut self) -> String {
        format!("% generated note {}", self.rng.below(100000))
    }

    fn generic_pool(&mut self, field: &str) -> &'static [&'static str] {
        match field {
            "author" | "editor" => AUTHOR_LITERALS,
            "title" => GENERIC_LITERALS,
            _ => NOTE_LITERALS,
        }
    }

    fn url_literal(&mut self, field: &str) -> &'static str {
        if field == "doi" {
            self.lit(DOI_LITERALS)
        } else {
            self.lit(URL_LITERALS)
        }
    }

    fn field_value(&mut self, field: &str) -> String {
        if self.rng.chance(4) {
            return (*self.rng.pick(&["{}", "\"\"", "{ }"])).to_string();
        }
        match field_kind(field) {
            FieldKind::Month => self.month_value(),
            FieldKind::Numeric { lo, hi } => {
                let n = lo + u32::try_from(self.rng.below((hi - lo + 1) as usize)).unwrap_or(lo);
                match self.rng.below(100) {
                    0..=54 => n.to_string(),
                    55..=79 => format!("{{{n}}}"),
                    _ => format!("\"{n}\""),
                }
            }
            FieldKind::Venue => match self.rng.below(100) {
                0..=31 => self.macro_ref(None),
                32..=51 => self.braced_lit(VENUE_LITERALS).source(),
                52..=66 => self.quoted_lit(VENUE_LITERALS).source(),
                67..=91 => {
                    let pieces = self.mixed_concat(VENUE_LITERALS, None);
                    self.joined(pieces)
                }
                _ => {
                    if self.defined.is_empty() {
                        self.braced_lit(VENUE_LITERALS).source()
                    } else {
                        let name = self.rng.pick(&self.defined).clone();
                        format!("{{{name}}}")
                    }
                }
            },
            FieldKind::Url => match self.rng.below(100) {
                0..=34 => GenPiece::braced(self.url_literal(field)).source(),
                35..=54 => GenPiece::quoted(self.url_literal(field)).source(),
                55..=69 => self.macro_ref(None),
                70..=84 => {
                    let pieces = self.mixed_concat_url(field);
                    self.joined(pieces)
                }
                _ => {
                    let first = GenPiece::braced(self.url_literal(field));
                    let second = GenPiece::quoted(self.url_literal(field));
                    self.joined(vec![first, second])
                }
            },
            FieldKind::Pages => {
                if self.rng.chance(30) {
                    let pieces = self.literal_concat(PAGE_LITERALS);
                    self.joined(pieces)
                } else {
                    self.any_lit(PAGE_LITERALS).source()
                }
            }
            FieldKind::IsbnLike => {
                let text = format!(
                    "978-{}-{}-{}",
                    self.rng.below(10),
                    self.rng.below(10000),
                    self.rng.below(10)
                );
                if self.rng.chance(50) {
                    GenPiece::braced(&text).source()
                } else {
                    GenPiece::quoted(&text).source()
                }
            }
            FieldKind::Generic => {
                let pool = self.generic_pool(field);
                match self.rng.below(100) {
                    0..=29 => self.braced_lit(pool).source(),
                    30..=49 => self.quoted_lit(pool).source(),
                    50..=69 => {
                        let pieces = self.literal_concat(pool);
                        self.joined(pieces)
                    }
                    70..=89 => {
                        let pieces = self.mixed_concat(pool, None);
                        self.joined(pieces)
                    }
                    90..=96 => self.macro_ref(None),
                    _ => {
                        let lit = self.braced_lit(GENERIC_LITERALS);
                        let mac = self.macro_piece(None);
                        self.joined(vec![lit, mac, GenPiece::quoted(" (extended)")])
                    }
                }
            }
        }
    }

    fn mixed_concat_url(&mut self, field: &str) -> Vec<GenPiece> {
        match self.rng.below(3) {
            0 => vec![self.macro_piece(None), GenPiece::quoted("?generated=1")],
            1 => vec![
                GenPiece::braced(self.url_literal(field)),
                self.macro_piece(None),
            ],
            _ => vec![
                self.macro_piece(None),
                GenPiece::braced(self.url_literal(field)),
            ],
        }
    }

    fn month_value(&mut self) -> String {
        match self.rng.below(100) {
            0..=39 => {
                let abbr = self.lit(MONTH_ABBR).to_string();
                case_variant(&mut self.rng, &abbr)
            }
            40..=54 => self.macro_ref(None),
            55..=74 => {
                let name = if self.rng.chance(50) {
                    self.lit(MONTH_FULL)
                } else {
                    self.lit(MONTH_ABBR)
                };
                format!("{{{name}}}")
            }
            75..=89 => {
                let name = if self.rng.chance(50) {
                    self.lit(MONTH_FULL)
                } else {
                    self.lit(MONTH_ABBR)
                };
                format!("\"{name}\"")
            }
            _ => "{Summer}".to_string(),
        }
    }

    fn entry_key(&mut self) -> String {
        self.entry_counter += 1;
        let stem = self
            .rng
            .pick(&["gen", "doe", "harpeled", "knuth", "smith", "paper"]);
        let sep = self.rng.pick(&["", "_", "-"]);
        let key = format!("{stem}{sep}{}", self.entry_counter);
        if self.rng.chance(20) {
            capitalize(&key)
        } else {
            key
        }
    }

    fn entry(&mut self) -> String {
        let entry_type = *self.rng.pick(&["article", "inproceedings", "book", "misc"]);
        let optional: &[&str] = match entry_type {
            "article" => &[
                "journal", "year", "volume", "number", "pages", "month", "doi", "note",
            ],
            "inproceedings" => &[
                "booktitle",
                "year",
                "pages",
                "month",
                "publisher",
                "doi",
                "url",
                "note",
            ],
            "book" => &[
                "publisher",
                "year",
                "series",
                "edition",
                "isbn",
                "month",
                "url",
                "note",
            ],
            _ => &["year", "howpublished", "note", "url", "month", "doi"],
        };
        let mut fields: Vec<&str> = vec!["title"];
        if self.rng.chance(85) {
            fields.push("author");
        }
        for &field in optional {
            if self.rng.chance(45) && !fields.contains(&field) {
                fields.push(field);
            }
        }
        if fields.len() < 2 {
            fields.push("year");
        }
        self.rng.shuffle(&mut fields);
        let trailing_comma = self.rng.chance(50);
        let last = fields.len() - 1;
        let mut out = format!(
            "@{}{{{},",
            case_variant(&mut self.rng, entry_type),
            self.entry_key()
        );
        for (index, field) in fields.iter().enumerate() {
            let display = case_variant(&mut self.rng, field);
            let eq = self.rng.pick(&[" = ", "=", " ="]);
            let value = self.field_value(field);
            out.push('\n');
            out.push_str(&format!("  {display}{eq}{value}"));
            if index < last || trailing_comma {
                out.push(',');
            }
        }
        out.push_str("\n}");
        out
    }
}

fn field_kind(field: &str) -> FieldKind {
    match field {
        "month" => FieldKind::Month,
        "year" => FieldKind::Numeric { lo: 1950, hi: 2029 },
        "volume" => FieldKind::Numeric { lo: 1, hi: 40 },
        "number" => FieldKind::Numeric { lo: 1, hi: 12 },
        "journal" | "booktitle" | "publisher" | "series" | "school" | "institution"
        | "organization" => FieldKind::Venue,
        "url" | "doi" => FieldKind::Url,
        "pages" => FieldKind::Pages,
        "isbn" | "issn" => FieldKind::IsbnLike,
        _ => FieldKind::Generic,
    }
}

#[derive(Clone, Copy, PartialEq)]
enum ItemKind {
    StringDef,
    Preamble,
    CommentBlock,
    Percent,
    Entry,
}

struct GenItem {
    text: String,
    kind: ItemKind,
}

/// Builds one valid small BibTeX document from `seed`.
fn generate_document(seed: u64) -> String {
    let mut generator = DocGen::new(seed);
    let mut items: Vec<GenItem> = Vec::new();
    for _ in 0..1 + generator.rng.below(4) {
        items.push(GenItem {
            text: generator.string_definition(),
            kind: ItemKind::StringDef,
        });
    }
    if generator.rng.chance(35) {
        items.push(GenItem {
            text: generator.preamble(),
            kind: ItemKind::Preamble,
        });
    }
    if generator.rng.chance(30) {
        items.push(GenItem {
            text: generator.comment_block(),
            kind: ItemKind::CommentBlock,
        });
    }
    if generator.rng.chance(40) {
        items.push(GenItem {
            text: generator.percent_line(),
            kind: ItemKind::Percent,
        });
    }
    let entries = 1 + generator.rng.below(4);
    for index in 0..entries {
        if index > 0 {
            match generator.rng.below(100) {
                0..=17 => items.push(GenItem {
                    text: generator.string_definition(),
                    kind: ItemKind::StringDef,
                }),
                18..=27 => items.push(GenItem {
                    text: generator.preamble(),
                    kind: ItemKind::Preamble,
                }),
                28..=42 => items.push(GenItem {
                    text: generator.comment_block(),
                    kind: ItemKind::CommentBlock,
                }),
                43..=62 => items.push(GenItem {
                    text: generator.percent_line(),
                    kind: ItemKind::Percent,
                }),
                _ => {}
            }
        }
        items.push(GenItem {
            text: generator.entry(),
            kind: ItemKind::Entry,
        });
    }
    let mut out = String::new();
    for (index, item) in items.iter().enumerate() {
        if index > 0 {
            let prev = &items[index - 1];
            let tight_percent = prev.kind == ItemKind::Percent
                && item.kind == ItemKind::Entry
                && generator.rng.chance(75);
            let sep = if tight_percent || generator.rng.chance(25) {
                "\n"
            } else {
                "\n\n"
            };
            out.push_str(sep);
        }
        out.push_str(&item.text);
    }
    out.push('\n');
    out
}

#[test]
fn generated_parse_format_invariants() {
    // The formatter loads an external shortcuts registry from config;
    // disable config so the check is hermetic (as in the corpus test).
    dider::config::set_nocfg(true);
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

// ----- Minimized regressions for bugs found by the generator -----

#[test]
fn regression_url_and_doi_macro_references_stay_bare() {
    assert_invariants(
        "@string{EXTPROC = {https://example.org}}\n\
         @article{k, title = {T}, url = EXTPROC, doi = EXTPROC # \"10.1/x\", year = 2000}\n",
    );
}

#[test]
fn regression_long_braced_head_concatenation_is_not_wrapped() {
    assert_invariants(
        "@string{SOCG = {Proc}}\n\
         @article{k, title = {A Very Long Title About Computational Geometry and Discrete Structures} # SOCG # \" (extended)\", year = 2000}\n",
    );
}

#[test]
fn regression_preamble_braced_and_bare_macro_pieces_parse_in_both_engines() {
    assert_invariants(
        "@string{jacm = {J}}\n\
         @preamble{{a} # JACM # \"b\"}\n\
         @preamble{\"x\" # UNDEFJACM}\n\
         @article{k, title = {T}, year = 2000}\n",
    );
}

#[test]
fn regression_preamble_with_inner_quotes_reparses_in_both_engines() {
    assert_invariants(
        "@preamble{{\\newcommand{\\genq}{\"quoted\"}}}\n\
         @article{k, title = {T}, year = 2000}\n",
    );
}
