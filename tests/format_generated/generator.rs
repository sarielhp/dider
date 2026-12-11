//! Deterministic generator primitives: the xorshift64* RNG, casing
//! helpers, literal pools, value pieces, and field kinds. The document
//! builder that consumes them lives in `docgen`.

// ----- Deterministic generator -----

/// xorshift64* with a fixed seed per document.
pub(super) struct Rng(u64);

impl Rng {
    pub(super) fn new(seed: u64) -> Self {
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

    pub(super) fn below(&mut self, n: usize) -> usize {
        (self.next_u64() % u64::try_from(n.max(1)).unwrap_or(1)) as usize
    }

    pub(super) fn chance(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }

    pub(super) fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.below(items.len())]
    }

    pub(super) fn shuffle<T>(&mut self, items: &mut [T]) {
        for i in (1..items.len()).rev() {
            let j = self.below(i + 1);
            items.swap(i, j);
        }
    }
}

pub(super) fn capitalize(word: &str) -> String {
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
pub(super) fn case_variant(rng: &mut Rng, word: &str) -> String {
    match rng.below(5) {
        0 => word.to_ascii_lowercase(),
        1 => word.to_ascii_uppercase(),
        2 => capitalize(word),
        3 => alternate_case(word),
        _ => word.to_string(),
    }
}

pub(super) const GENERIC_LITERALS: &[&str] = &[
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

pub(super) const AUTHOR_LITERALS: &[&str] = &[
    "Har{-}Peled, Sariel",
    "Knuth, Donald E.",
    "M{\\\"o}bius, August and Jos{\\'e} Smith",
    "{von Neumann}, John",
    "Ada Lovelace and Alan Turing",
    "Doe, Jane and Har{-}Peled, Sariel",
];

pub(super) const VENUE_LITERALS: &[&str] = &[
    "Proc. Sympos. Comput. Geom.",
    "Proc. 7th ",
    "Discrete & Computational Geometry",
    "J. ACM",
    "{Lecture Notes} in Computer Science",
    "Journal of {Algorithms}",
    "Proceedings of the Annual ACM Symposium on Computational Geometry and Discrete Structures",
];

pub(super) const NOTE_LITERALS: &[&str] = &[
    "To appear in {Proc.}",
    "$\\alpha$-draft, {revised}",
    "See {Appendix} A",
    "100\\% checked",
    "Extended abstract",
];

pub(super) const PREAMBLE_QUOTED_SAFE: &[&str] = &[
    "\\newcommand{\\gennote}{Generated note}",
    "\\providecommand{\\genmark}{x}",
    "\\def\\genprefix{Proc. }",
    "\\newcommand{\\genpair}[1]{(#1)}",
];

pub(super) const PREAMBLE_BRACED_POOL: &[&str] = &[
    "\\newcommand{\\gennote}{Generated note}",
    "\\providecommand{\\genmark}{x}",
    "say \"hi\" there",
    "\\newcommand{\\genq}{\"quoted\"}",
];

pub(super) const PAGE_LITERALS: &[&str] = &["12--23", "1--10", "e123--e130", "45--67"];

pub(super) const URL_LITERALS: &[&str] = &[
    "https://example.org/papers/generated",
    "https://doi.org/10.1000/generated.2026",
    "https://example.org/conf/gen2026/program",
];

pub(super) const DOI_LITERALS: &[&str] = &["10.1000/generated.2026", "10.1145/1234567.8901234"];

pub(super) const MONTH_ABBR: &[&str] = &[
    "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
];

pub(super) const MONTH_FULL: &[&str] = &[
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
pub(super) const MACRO_BASES: &[&str] =
    &["SOCG", "FOCS", "STOC", "IPL", "DCG", "ALGO", "GEOM", "NET"];

/// Macro names that are referenced but deliberately never defined in the
/// document (external abbreviations, as in a shared shortcuts file).
pub(super) const EXTERNAL_MACROS: &[&str] = &["EXTPROC", "ALGORITHMICA", "JACM", "TOCS", "SIAMJ"];

#[derive(Clone, Copy, PartialEq)]
enum GenKind {
    Braced,
    Quoted,
    Bare,
}

#[derive(Clone)]
pub(super) struct GenPiece {
    kind: GenKind,
    text: String,
}

impl GenPiece {
    pub(super) fn braced(text: &str) -> Self {
        Self {
            kind: GenKind::Braced,
            text: text.to_string(),
        }
    }

    pub(super) fn quoted(text: &str) -> Self {
        Self {
            kind: GenKind::Quoted,
            text: text.to_string(),
        }
    }

    pub(super) fn bare(name: String) -> Self {
        Self {
            kind: GenKind::Bare,
            text: name,
        }
    }

    pub(super) fn source(&self) -> String {
        match self.kind {
            GenKind::Braced => format!("{{{}}}", self.text),
            GenKind::Quoted => format!("\"{}\"", self.text),
            GenKind::Bare => self.text.clone(),
        }
    }
}

pub(super) fn join_pieces(rng: &mut Rng, pieces: &[GenPiece]) -> String {
    let sep = rng.pick(&[" # ", " #", "# ", "#"]);
    pieces
        .iter()
        .map(GenPiece::source)
        .collect::<Vec<_>>()
        .join(sep)
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum FieldKind {
    Generic,
    Venue,
    Month,
    Url,
    Pages,
    IsbnLike,
    Numeric { lo: u32, hi: u32 },
}
