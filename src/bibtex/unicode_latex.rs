//! Converts Unicode characters in field values to their LaTeX forms so a
//! bibliography works with classic BibTeX and pdfLaTeX: accented letters
//! become accent commands (`é` -> `{\'e}`), typographic punctuation becomes
//! its ASCII ligature (`–` -> `--`), and Greek letters and math symbols
//! become math commands (`α` -> `$\alpha$`, or `\alpha` inside `$...$`).
//! Characters without a standard LaTeX form are left as they are and listed.
//!
//! Accents are written in the braced form BibTeX treats as one letter
//! (`{\H{o}}`), and existing unbraced accents (`Erd\H{o}s`) get braces, so
//! BibTeX sorts them correctly and does not lowercase them in titles.

use crate::models::BibDatabase;
use regex::Regex;
use std::sync::LazyLock;
use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

/// Fields whose values are taken literally (links, identifiers, paths).
const VERBATIM_FIELDS: &[&str] = &[
    "url", "doi", "eprint", "file", "pdf", "urlraw", "verba", "verbb", "verbc",
];

/// Text-mode replacements.
const TEXT: &[(char, &str)] = &[
    ('ß', "{\\ss}"),
    ('ẞ', "{\\SS}"),
    ('æ', "{\\ae}"),
    ('Æ', "{\\AE}"),
    ('œ', "{\\oe}"),
    ('Œ', "{\\OE}"),
    ('ø', "{\\o}"),
    ('Ø', "{\\O}"),
    ('å', "{\\aa}"),
    ('Å', "{\\AA}"),
    ('ł', "{\\l}"),
    ('Ł', "{\\L}"),
    ('ı', "{\\i}"),
    ('ȷ', "{\\j}"),
    ('\u{2013}', "--"),
    ('\u{2014}', "---"),
    ('\u{2010}', "-"),
    ('\u{2011}', "-"),
    ('\u{2018}', "`"),
    ('\u{2019}', "'"),
    ('\u{201C}', "``"),
    ('\u{201D}', "''"),
    ('\u{00A0}', "~"),
    ('\u{2009}', "\\,"),
    ('\u{202F}', "\\,"),
    ('\u{2002}', " "),
    ('\u{2003}', " "),
    ('\u{200B}', ""),
    ('\u{FEFF}', ""),
    ('\u{00AD}', "\\-"),
    ('…', "{\\ldots}"),
    ('§', "{\\S}"),
    ('¶', "{\\P}"),
    ('©', "{\\copyright}"),
    ('£', "{\\pounds}"),
    ('†', "{\\dag}"),
    ('‡', "{\\ddag}"),
    ('¡', "{!`}"),
    ('¿', "{?`}"),
    ('•', "{\\textbullet}"),
    ('™', "{\\texttrademark}"),
    ('®', "{\\textregistered}"),
    ('€', "{\\texteuro}"),
    ('\u{FB00}', "ff"),
    ('\u{FB01}', "fi"),
    ('\u{FB02}', "fl"),
    ('\u{FB03}', "ffi"),
    ('\u{FB04}', "ffl"),
    // Greek capitals that look like Latin letters.
    ('Α', "A"),
    ('Β', "B"),
    ('Ε', "E"),
    ('Ζ', "Z"),
    ('Η', "H"),
    ('Ι', "I"),
    ('Κ', "K"),
    ('Μ', "M"),
    ('Ν', "N"),
    ('Ο', "O"),
    ('Ρ', "P"),
    ('Τ', "T"),
    ('Χ', "X"),
];

/// Math-mode replacements (wrapped in `$...$` outside math).
const MATH: &[(char, &str)] = &[
    ('α', "\\alpha"),
    ('β', "\\beta"),
    ('γ', "\\gamma"),
    ('δ', "\\delta"),
    ('ε', "\\varepsilon"),
    ('ϵ', "\\epsilon"),
    ('ζ', "\\zeta"),
    ('η', "\\eta"),
    ('θ', "\\theta"),
    ('ϑ', "\\vartheta"),
    ('ι', "\\iota"),
    ('κ', "\\kappa"),
    ('λ', "\\lambda"),
    ('μ', "\\mu"),
    ('µ', "\\mu"),
    ('ν', "\\nu"),
    ('ξ', "\\xi"),
    ('ο', "o"),
    ('π', "\\pi"),
    ('ϖ', "\\varpi"),
    ('ρ', "\\rho"),
    ('ϱ', "\\varrho"),
    ('σ', "\\sigma"),
    ('ς', "\\varsigma"),
    ('τ', "\\tau"),
    ('υ', "\\upsilon"),
    ('φ', "\\varphi"),
    ('ϕ', "\\phi"),
    ('χ', "\\chi"),
    ('ψ', "\\psi"),
    ('ω', "\\omega"),
    ('Γ', "\\Gamma"),
    ('Δ', "\\Delta"),
    ('Θ', "\\Theta"),
    ('Λ', "\\Lambda"),
    ('Ξ', "\\Xi"),
    ('Π', "\\Pi"),
    ('Σ', "\\Sigma"),
    ('Υ', "\\Upsilon"),
    ('Φ', "\\Phi"),
    ('Ψ', "\\Psi"),
    ('Ω', "\\Omega"),
    ('\u{2212}', "-"),
    ('×', "\\times"),
    ('÷', "\\div"),
    ('±', "\\pm"),
    ('∓', "\\mp"),
    ('·', "\\cdot"),
    ('⋅', "\\cdot"),
    ('∘', "\\circ"),
    ('°', "^{\\circ}"),
    ('∙', "\\bullet"),
    ('≤', "\\le"),
    ('≥', "\\ge"),
    ('≠', "\\neq"),
    ('≈', "\\approx"),
    ('≡', "\\equiv"),
    ('≅', "\\cong"),
    ('∼', "\\sim"),
    ('∝', "\\propto"),
    ('≪', "\\ll"),
    ('≫', "\\gg"),
    ('∞', "\\infty"),
    ('∈', "\\in"),
    ('∉', "\\notin"),
    ('∋', "\\ni"),
    ('⊂', "\\subset"),
    ('⊆', "\\subseteq"),
    ('⊃', "\\supset"),
    ('⊇', "\\supseteq"),
    ('∪', "\\cup"),
    ('∩', "\\cap"),
    ('∖', "\\setminus"),
    ('∅', "\\emptyset"),
    ('∀', "\\forall"),
    ('∃', "\\exists"),
    ('¬', "\\neg"),
    ('∧', "\\wedge"),
    ('∨', "\\vee"),
    ('⊕', "\\oplus"),
    ('⊗', "\\otimes"),
    ('⊥', "\\perp"),
    ('∂', "\\partial"),
    ('∇', "\\nabla"),
    ('∑', "\\sum"),
    ('∏', "\\prod"),
    ('∫', "\\int"),
    ('√', "\\surd"),
    ('∠', "\\angle"),
    ('△', "\\triangle"),
    ('∣', "\\mid"),
    ('∥', "\\parallel"),
    ('‖', "\\|"),
    ('⟨', "\\langle"),
    ('⟩', "\\rangle"),
    ('⌊', "\\lfloor"),
    ('⌋', "\\rfloor"),
    ('⌈', "\\lceil"),
    ('⌉', "\\rceil"),
    ('→', "\\to"),
    ('←', "\\leftarrow"),
    ('↔', "\\leftrightarrow"),
    ('⇒', "\\Rightarrow"),
    ('⇐', "\\Leftarrow"),
    ('⇔', "\\Leftrightarrow"),
    ('↦', "\\mapsto"),
    ('′', "'"),
    ('″', "''"),
    ('ℓ', "\\ell"),
    ('ℏ', "\\hbar"),
    ('ℵ', "\\aleph"),
    ('ℕ', "\\mathbb{N}"),
    ('ℤ', "\\mathbb{Z}"),
    ('ℚ', "\\mathbb{Q}"),
    ('ℝ', "\\mathbb{R}"),
    ('ℂ', "\\mathbb{C}"),
    ('⁰', "^{0}"),
    ('¹', "^{1}"),
    ('²', "^{2}"),
    ('³', "^{3}"),
    ('⁴', "^{4}"),
    ('⁵', "^{5}"),
    ('⁶', "^{6}"),
    ('⁷', "^{7}"),
    ('⁸', "^{8}"),
    ('⁹', "^{9}"),
    ('⁺', "^{+}"),
    ('⁻', "^{-}"),
    ('ⁱ', "^{i}"),
    ('ⁿ', "^{n}"),
    ('₀', "_{0}"),
    ('₁', "_{1}"),
    ('₂', "_{2}"),
    ('₃', "_{3}"),
    ('₄', "_{4}"),
    ('₅', "_{5}"),
    ('₆', "_{6}"),
    ('₇', "_{7}"),
    ('₈', "_{8}"),
    ('₉', "_{9}"),
];

/// Combining accents: the LaTeX command and whether it sits above the letter
/// (an accented `i` or `j` then uses the dotless `\i` or `\j`).
const ACCENTS: &[(char, &str, bool)] = &[
    ('\u{0300}', "`", true),
    ('\u{0301}', "'", true),
    ('\u{0302}', "^", true),
    ('\u{0303}', "~", true),
    ('\u{0304}', "=", true),
    ('\u{0306}', "u", true),
    ('\u{0307}', ".", true),
    ('\u{0308}', "\"", true),
    ('\u{030A}', "r", true),
    ('\u{030B}', "H", true),
    ('\u{030C}', "v", true),
    ('\u{0323}', "d", false),
    ('\u{0327}', "c", false),
    ('\u{0328}', "k", false),
    ('\u{0331}', "b", false),
];

fn lookup<'a>(table: &'a [(char, &'a str)], c: char) -> Option<&'a str> {
    table.iter().find(|(k, _)| *k == c).map(|(_, v)| *v)
}

/// `base` with the combining `marks` applied, innermost first, e.g.
/// `{\'e}`, `{\v{c}}`, `{\'{\i}}`, `{\'{\^e}}`. `None` if a mark is unknown.
fn accented(base: char, marks: &[char]) -> Option<String> {
    if marks.is_empty() {
        return None;
    }
    // A mark above the letter (in any position: `\d{\i}` under an acute
    // accent still needs the dotless form) drops the dot of `i`/`j`.
    let any_above = marks
        .iter()
        .any(|m| ACCENTS.iter().any(|a| a.0 == *m && a.2));
    let mut inner = match base {
        'i' if any_above => "\\i".to_string(),
        'j' if any_above => "\\j".to_string(),
        _ => base.to_string(),
    };
    for mark in marks {
        let (_, cmd, _) = ACCENTS.iter().find(|a| a.0 == *mark)?;
        let symbol = !cmd.chars().all(|c| c.is_ascii_alphabetic());
        let single = inner.len() == 1;
        inner = if symbol && single {
            format!("\\{cmd}{inner}")
        } else {
            format!("\\{cmd}{{{inner}}}")
        };
    }
    Some(format!("{{{inner}}}"))
}

/// What one character (with its combining marks) turns into.
enum Piece {
    Text(String),
    Math(&'static str),
    Unknown,
}

fn convert_cluster(base: char, extra_marks: &[char]) -> Piece {
    if extra_marks.is_empty() {
        if let Some(t) = lookup(TEXT, base) {
            return Piece::Text(t.to_string());
        }
        if let Some((_, m)) = MATH.iter().find(|(k, _)| *k == base) {
            return Piece::Math(m);
        }
    }
    let mut decomposed = std::iter::once(base).nfd();
    let Some(letter) = decomposed.next() else {
        return Piece::Unknown;
    };
    let marks: Vec<char> = decomposed.chain(extra_marks.iter().copied()).collect();
    if !letter.is_ascii_alphabetic() || marks.is_empty() {
        return Piece::Unknown;
    }
    accented(letter, &marks).map_or(Piece::Unknown, Piece::Text)
}

/// Builds the converted string, tracking `$...$` so math symbols are only
/// wrapped in `$` outside math, and adjacent ones share one `$...$`.
#[derive(Default)]
struct Writer {
    out: String,
    in_math: bool,
    pending_math: String,
    /// A math control word was just written inside `$...$`; a following
    /// letter needs a separating space.
    after_control_word: bool,
    /// The previous source character was an unescaped backslash, so a `$`
    /// seen now is escaped (`\$`); after `\\` the next `$` opens math.
    escaped: bool,
}

impl Writer {
    fn flush_math(&mut self) {
        if !self.pending_math.is_empty() {
            self.out.push('$');
            self.out.push_str(&self.pending_math);
            self.out.push('$');
            self.pending_math.clear();
        }
    }

    fn ascii(&mut self, c: char) {
        self.flush_math();
        if self.after_control_word && c.is_ascii_alphabetic() {
            self.out.push(' ');
        }
        self.after_control_word = false;
        let was_escaped = self.escaped;
        if c == '$' && !was_escaped {
            self.in_math = !self.in_math;
        }
        self.escaped = c == '\\' && !was_escaped;
        self.out.push(c);
    }

    fn text(&mut self, s: &str) {
        self.flush_math();
        self.after_control_word = false;
        self.escaped = false;
        self.out.push_str(s);
    }

    /// Copies a span taken literally (`\url{...}`, the first argument of
    /// `\href{...}{...}`): no conversion, no `$` toggling, no reporting.
    fn verbatim(&mut self, s: &str) {
        self.flush_math();
        self.after_control_word = false;
        self.escaped = false;
        self.out.push_str(s);
    }

    fn math(&mut self, s: &str) {
        self.escaped = false;
        let ends_in_word = s.ends_with(|c: char| c.is_ascii_alphabetic()) && s.starts_with('\\');
        if self.in_math {
            if self.after_control_word && s.starts_with(|c: char| c.is_ascii_alphabetic()) {
                self.out.push(' ');
            }
            self.out.push_str(s);
            self.after_control_word = ends_in_word;
        } else {
            if s.starts_with(|c: char| c.is_ascii_alphabetic())
                && self
                    .pending_math
                    .ends_with(|c: char| c.is_ascii_alphabetic())
            {
                self.pending_math.push(' ');
            }
            self.pending_math.push_str(s);
        }
    }
}

/// If a `\url{...}` or a `\href{...}` (first argument only) starts at
/// `chars[i]`, the index just past the span taken literally. The URL in
/// either command is not text: converting an accented letter or a math
/// symbol inside it would corrupt the link.
fn verbatim_span_end(chars: &[char], i: usize) -> Option<usize> {
    let mut j = i + 1;
    while chars.get(j).is_some_and(|c| c.is_ascii_alphabetic()) {
        j += 1;
    }
    let name: String = chars[i + 1..j].iter().collect();
    if name != "url" && name != "href" {
        return None;
    }
    while chars.get(j).is_some_and(|c| c.is_whitespace()) {
        j += 1;
    }
    if chars.get(j) != Some(&'{') {
        return None;
    }
    let mut depth = 0usize;
    let mut p = j;
    while let Some(&c) = chars.get(p) {
        match c {
            '\\' => p += 1,
            '{' => depth += 1,
            '}' => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(p + 1);
                }
            }
            _ => {}
        }
        p += 1;
    }
    None
}

/// Converts `s`; returns the new text and the characters left unconverted.
pub fn to_latex(s: &str) -> (String, Vec<char>) {
    if s.is_ascii() {
        return (s.to_string(), Vec::new());
    }
    let chars: Vec<char> = s.nfc().collect();
    let mut w = Writer::default();
    let mut unknown = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '\\'
            && let Some(end) = verbatim_span_end(&chars, i)
        {
            w.verbatim(&chars[i..end].iter().collect::<String>());
            i = end;
            continue;
        }
        let mut j = i + 1;
        while j < chars.len() && is_combining_mark(chars[j]) {
            j += 1;
        }
        let marks = &chars[i + 1..j];
        if c.is_ascii() && marks.is_empty() {
            w.ascii(c);
        } else {
            match convert_cluster(c, marks) {
                Piece::Text(t) => w.text(&t),
                Piece::Math(m) => w.math(m),
                Piece::Unknown => {
                    unknown.extend(chars[i..j].iter().filter(|c| !c.is_ascii()));
                    w.text(&chars[i..j].iter().collect::<String>());
                }
            }
        }
        i = j;
    }
    w.flush_math();
    (w.out, unknown)
}

/// An accent command and its argument: `\"o`, `\'{e}`, `\H{o}`, `\v C`,
/// `\'\i`, `\c{c}`.
static ACCENT_CMD: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"\\(?:([`'^"~=.])|([Hvcdbkur]))(\s*)(\{\s*(?:[A-Za-z]|\\[ij])\s*\}|\\[ij]\b|[A-Za-z])"#,
    )
    .expect("valid regex")
});

/// Wraps accents that are not inside braces (`Erd\H{o}s`) in braces
/// (`Erd{\H{o}}s`), the form BibTeX treats as one letter. Math is skipped.
pub fn brace_accents(s: &str) -> String {
    if !s.contains('\\') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len() + 8);
    let (mut depth, mut in_math, mut prev) = (0usize, false, None::<char>);
    let mut pos = 0;
    let mut advance = |upto: usize, pos: &mut usize, out: &mut String| {
        for c in s[*pos..upto].chars() {
            if prev != Some('\\') {
                match c {
                    '{' => depth += 1,
                    '}' => depth = depth.saturating_sub(1),
                    // A `$` inside braces (a `\url{...$...}` argument, a
                    // braced group) does not open math at this level; only
                    // a depth-zero `$` toggles, so it cannot leak state.
                    '$' if depth == 0 => in_math = !in_math,
                    _ => {}
                }
            }
            prev = if prev == Some('\\') && c == '\\' {
                None
            } else {
                Some(c)
            };
            out.push(c);
        }
        *pos = upto;
        (depth, in_math, prev)
    };
    for m in ACCENT_CMD.captures_iter(s) {
        // INVARIANT: group 0 always exists in a match.
        let whole = m.get(0).expect("match");
        let (d, math, before) = advance(whole.start(), &mut pos, &mut out);
        let bare_letter_arg = m.get(2).is_some()
            && m[3].is_empty()
            && m[4].starts_with(|c: char| c.is_ascii_alphabetic());
        if d == 0 && !math && before != Some('\\') && !bare_letter_arg {
            out.push('{');
            advance(whole.end(), &mut pos, &mut out);
            out.push('}');
        }
    }
    advance(s.len(), &mut pos, &mut out);
    out
}

/// Converts one field value: Unicode to LaTeX, then braces bare accents.
pub fn convert_value(s: &str) -> (String, Vec<char>) {
    let (text, unknown) = to_latex(s);
    (brace_math(&brace_accents(&text)), unknown)
}

/// Byte offset just past the unescaped `close` delimiter that ends math
/// started before `from`, if any.
fn math_end(s: &str, from: usize, close: &str) -> Option<usize> {
    let mut i = from;
    while i < s.len() {
        let rest = &s[i..];
        if rest.starts_with(close) {
            return Some(i + close.len());
        }
        let step = if rest.starts_with('\\') { 1 } else { 0 };
        i += step + rest[step..].chars().next().map_or(1, char::len_utf8);
    }
    None
}

/// Number of unescaped `$` in `s`.
fn dollar_count(s: &str) -> usize {
    let mut n = 0;
    let mut escaped = false;
    for c in s.chars() {
        n += usize::from(c == '$' && !escaped);
        escaped = c == '\\' && !escaped;
    }
    n
}

/// True when two unescaped `$` are adjacent (display math). An escaped
/// `\$` next to a math-opening `$` (`\$$x$`) is not display math.
fn has_display_math(s: &str) -> bool {
    let (mut escaped, mut prev_dollar) = (false, false);
    for c in s.chars() {
        let dollar = c == '$' && !escaped;
        if dollar && prev_dollar {
            return true;
        }
        prev_dollar = dollar;
        escaped = c == '\\' && !escaped;
    }
    false
}

/// What is wrong with the `$` delimiters of `s`, if anything.
pub fn math_problem(s: &str) -> Option<&'static str> {
    if has_display_math(s) {
        Some("'$$' starts display math; probably two math parts written together or a typo")
    } else if dollar_count(s) % 2 == 1 {
        Some("odd number of '$'")
    } else {
        None
    }
}

/// Wraps math that is not inside braces (`$\Delta$`, `\(M\)`) in braces
/// (`{$\Delta$}`), because BibTeX lowercases titles without knowing about
/// math (`$\Delta$` would print as `$\delta$`). Values with an odd number of
/// `$` or with `$$` are left as they are.
pub fn brace_math(s: &str) -> String {
    let has_math = s.contains('$') || s.contains("\\(");
    if !has_math || has_display_math(s) || dollar_count(s) % 2 == 1 {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len() + 4);
    let (mut depth, mut i) = (0usize, 0);
    while i < s.len() {
        let rest = &s[i..];
        let open = if depth > 0 {
            None
        } else if rest.starts_with('$') {
            Some(("$", 1))
        } else if rest.starts_with("\\(") {
            Some(("\\)", 2))
        } else {
            None
        };
        if let Some(end) = open.and_then(|(close, len)| math_end(s, i + len, close)) {
            // `{\(M\)}` would be a BibTeX special character, whose letters
            // BibTeX lowercases, so `\(...\)` becomes `{$...$}`.
            let inner = &s[i + open.map_or(1, |o| o.1)..end - open.map_or(1, |o| o.0.len())];
            out.push_str("{$");
            out.push_str(inner);
            out.push_str("$}");
            i = end;
            continue;
        }
        let step = if rest.starts_with('\\') { 1 } else { 0 };
        let len = step + rest[step..].chars().next().map_or(0, char::len_utf8);
        match rest.as_bytes()[0] {
            b'{' => depth += 1,
            b'}' => depth = depth.saturating_sub(1),
            _ => {}
        }
        out.push_str(&s[i..i + len.max(1)]);
        i += len.max(1);
    }
    out
}

/// Outcome of converting a whole database.
#[derive(Default, Debug, Clone)]
pub struct UnicodeReport {
    /// Field values (and `@string` values) that changed.
    pub values_converted: usize,
    /// `(where, characters)` for values that kept characters with no LaTeX
    /// form; `where` is `[key] field` or `@string name`.
    pub unconverted: Vec<(String, String)>,
    /// `(where, problem)` for values whose math delimiters look wrong.
    pub math_problems: Vec<(String, &'static str)>,
}

fn note_unknown(report: &mut UnicodeReport, place: String, unknown: Vec<char>) {
    if unknown.is_empty() {
        return;
    }
    let mut seen = Vec::new();
    for c in unknown {
        if !seen.contains(&c) {
            seen.push(c);
        }
    }
    report.unconverted.push((place, seen.into_iter().collect()));
}

/// Deepest accent nesting [`special_to_unicode`] accepts. Real stacked
/// accents nest two or three deep (`{\'{\^e}}`); the cap keeps a crafted
/// `{\'{\'...}}` from recursing without bound.
const MAX_ACCENT_NESTING: usize = 8;

fn accent_mark(cmd: &str) -> Option<char> {
    ACCENTS.iter().find(|a| a.1 == cmd).map(|a| a.0)
}

fn skip_ascii_ws(bytes: &[u8], mut i: usize) -> usize {
    while bytes.get(i).is_some_and(u8::is_ascii_whitespace) {
        i += 1;
    }
    i
}

/// Byte just past the `}` matching the `{` at `start` in `bytes`.
fn matching_brace_end(bytes: &[u8], start: usize) -> Option<usize> {
    let mut depth = 0usize;
    let mut i = start;
    while let Some(&b) = bytes.get(i) {
        match b {
            b'\\' => i += 1,
            b'{' => depth += 1,
            b'}' => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(i + 1);
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

/// The decomposed Unicode string (base letter, then its combining marks
/// innermost first) that the inside of an accent argument stands for: a
/// letter, `\i`/`\j`, an accent expression, or a braced group holding one.
fn accent_arg_value(content: &str, depth: usize) -> Option<String> {
    if depth > MAX_ACCENT_NESTING {
        return None;
    }
    let content = content.trim();
    if let Some(rest) = content.strip_prefix('{') {
        let end = matching_brace_end(content.as_bytes(), 0)?;
        if end != content.len() {
            return None;
        }
        return accent_arg_value(&rest[..end - 2], depth + 1);
    }
    if let Some((value, end)) = parse_accent_expr(content, depth) {
        return (end == content.len()).then_some(value);
    }
    let bytes = content.as_bytes();
    match bytes {
        [b'\\', b'i'] => Some("i".to_string()),
        [b'\\', b'j'] => Some("j".to_string()),
        [b] if b.is_ascii_alphabetic() => Some((*b as char).to_string()),
        _ => None,
    }
}

/// Parses one accent expression at the start of `s` (`\'e`, `\H{o}`,
/// `\v C`, `\'{\i}`, `\d{\i}`): the decomposed string it stands for and
/// the byte index just past it. The outer accent is applied last, so its
/// combining mark goes after the argument's marks (`{\'{\^e}}` is
/// `e` + circumflex + acute).
fn parse_accent_expr(s: &str, depth: usize) -> Option<(String, usize)> {
    if depth > MAX_ACCENT_NESTING {
        return None;
    }
    let bytes = s.as_bytes();
    if bytes.first() != Some(&b'\\') {
        return None;
    }
    let cmd = (*bytes.get(1)? as char).to_string();
    let mark = accent_mark(&cmd)?;
    let start = skip_ascii_ws(bytes, 2);
    let (mut value, end) = if bytes.get(start) == Some(&b'{') {
        let group_end = matching_brace_end(bytes, start)?;
        let inner = accent_arg_value(&s[start + 1..group_end - 1], depth + 1)?;
        (inner, group_end)
    } else if s[start..].starts_with("\\i") {
        ("i".to_string(), start + 2)
    } else if s[start..].starts_with("\\j") {
        ("j".to_string(), start + 2)
    } else if bytes.get(start).is_some_and(u8::is_ascii_alphabetic) {
        (((*bytes.get(start)?) as char).to_string(), start + 1)
    } else {
        return None;
    };
    value.push(mark);
    Some((value, end))
}

/// The Unicode letter a BibTeX special character such as `{\H{o}}`,
/// `{\'{\^e}}` (stacked accents) or `{\ss}` stands for; `None` for
/// anything more complex.
pub fn special_to_unicode(group: &str) -> Option<String> {
    if let Some((c, _)) = TEXT.iter().find(|(_, v)| *v == group) {
        return Some(c.to_string());
    }
    let inner = group.strip_prefix('{')?.strip_suffix('}')?;
    let (value, end) = parse_accent_expr(inner.trim(), 0)?;
    (skip_ascii_ws(inner.trim().as_bytes(), end) == inner.trim().len())
        .then(|| value.nfc().collect())
}

/// The Unicode character a math command such as `\alpha` or `\le` stands
/// for (the reverse of the math table); `None` for unknown commands.
pub fn math_command_to_unicode(command: &str) -> Option<char> {
    MATH.iter()
        .find(|(_, v)| v.starts_with('\\') && *v == command)
        .map(|(c, _)| *c)
}

pub fn is_verbatim_field(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    let base = crate::alt_fields::formatting_base(&name);
    VERBATIM_FIELDS.contains(&base)
}

/// Converts every entry field (except URL-like ones) and `@string` value.
pub fn convert_database(db: &mut BibDatabase) -> UnicodeReport {
    let mut report = UnicodeReport::default();
    for entry in &mut db.entries {
        let mut names: Vec<String> = entry.fields.keys().cloned().collect();
        names.sort();
        for name in names {
            if is_verbatim_field(&name) {
                continue;
            }
            let old = entry.fields[&name].clone();
            let (new, unknown) = convert_value(&old);
            let place = format!("[{}] {name}", entry.key);
            if let Some(problem) = math_problem(&old) {
                report.math_problems.push((place.clone(), problem));
            }
            note_unknown(&mut report, place, unknown);
            if new == old {
                continue;
            }
            if entry.macro_refs.get(&name) == Some(&old) {
                entry.macro_refs.insert(name.clone(), new.clone());
            }
            entry.fields.insert(name, new);
            report.values_converted += 1;
        }
    }
    for (name, value) in &mut db.macros {
        let (new, unknown) = convert_value(value);
        note_unknown(&mut report, format!("@string {name}"), unknown);
        if new != *value {
            *value = new;
            report.values_converted += 1;
        }
    }
    report
}

#[cfg(test)]
mod tests {
    use super::*;

    fn conv(s: &str) -> String {
        to_latex(s).0
    }

    #[test]
    fn accented_letters() {
        assert_eq!(conv("Erdős"), "Erd{\\H{o}}s");
        assert_eq!(conv("Gödel"), "G{\\\"o}del");
        assert_eq!(conv("Café"), "Caf{\\'e}");
        assert_eq!(conv("Čech"), "{\\v{C}}ech");
        assert_eq!(conv("Ç"), "{\\c{C}}");
        assert_eq!(conv("Łukasz Kowalik"), "{\\L}ukasz Kowalik");
        assert_eq!(conv("Håstad"), "H{\\aa}stad");
        assert_eq!(conv("Paß"), "Pa{\\ss}");
        assert_eq!(conv("Ñ"), "{\\~N}");
        assert_eq!(conv("ą"), "{\\k{a}}");
    }

    #[test]
    fn dotless_i_and_stacked_accents() {
        assert_eq!(conv("í"), "{\\'{\\i}}");
        assert_eq!(conv("ï"), "{\\\"{\\i}}");
        assert_eq!(conv("į"), "{\\k{i}}");
        assert_eq!(conv("ế"), "{\\'{\\^e}}");
        // Decomposed input (e + combining acute) is handled the same way.
        assert_eq!(conv("e\u{0301}"), "{\\'e}");
    }

    #[test]
    fn punctuation_and_spaces() {
        assert_eq!(conv("1–10"), "1--10");
        assert_eq!(conv("a — b"), "a --- b");
        assert_eq!(conv("“quoted” ‘x’"), "``quoted'' `x'");
        assert_eq!(conv("A.\u{00A0}B"), "A.~B");
        assert_eq!(conv("e\u{FB03}cient"), "efficient");
    }

    #[test]
    fn math_symbols_outside_and_inside_math() {
        assert_eq!(conv("α-approximation"), "$\\alpha$-approximation");
        assert_eq!(conv("O(n²)"), "O(n$^{2}$)");
        assert_eq!(conv("εδ"), "$\\varepsilon\\delta$");
        assert_eq!(conv("$α$"), "$\\alpha$");
        assert_eq!(conv("$αn$"), "$\\alpha n$");
        assert_eq!(conv("$x ≤ y$"), "$x \\le y$");
        assert_eq!(conv("cost \\$5 and α"), "cost \\$5 and $\\alpha$");
    }

    #[test]
    fn unknown_characters_are_kept_and_listed() {
        let (out, unknown) = to_latex("Zhang 张 and ș");
        assert_eq!(out, "Zhang 张 and ș");
        assert_eq!(unknown, vec!['张', 'ș']);
    }

    #[test]
    fn conversion_is_idempotent_and_ascii_untouched() {
        for s in ["Erdős–Rényi", "α ≤ β", "{\\\"o}", "plain"] {
            let once = conv(s);
            assert_eq!(conv(&once), once);
        }
    }

    #[test]
    fn database_skips_urls_and_converts_strings() {
        let mut db = BibDatabase::new();
        let mut e = crate::models::BibEntry::new("k", "article");
        e.fields.insert("author".into(), "Pál Erdős".into());
        e.fields.insert("url".into(), "https://x.org/é".into());
        db.entries.push(e);
        db.macros.push(("jx".into(), "{Jürgen}".into()));
        let rep = convert_database(&mut db);
        assert_eq!(rep.values_converted, 2);
        assert_eq!(db.entries[0].fields["author"], "P{\\'a}l Erd{\\H{o}}s");
        assert_eq!(db.entries[0].fields["url"], "https://x.org/é");
        assert_eq!(db.macros[0].1, "{J{\\\"u}rgen}");
    }

    #[test]
    fn math_gets_braces_so_bibtex_keeps_its_case() {
        let b = |s: &str| convert_value(s).0;
        assert_eq!(b("On $\\Delta$-Graphs"), "On {$\\Delta$}-Graphs");
        assert_eq!(b("$N$ and \\(M\\)"), "{$N$} and {$M$}");
        assert_eq!(b("Δ-graphs"), "{$\\Delta$}-graphs");
        assert_eq!(b("$x \\$ y$ costs \\$5"), "{$x \\$ y$} costs \\$5");
        assert_eq!(b("$\\{a\\}$"), "{$\\{a\\}$}");
        // Already braced, odd `$`, display math: unchanged.
        for s in [
            "{$N^2$}",
            "{On $N$ Points}",
            "${N}$x$",
            "$$x$$",
            "cost \\$5",
        ] {
            assert_eq!(b(s), s, "{s}");
        }
        assert!(math_problem("$a$$b$").is_some());
        assert!(math_problem("${N}$x$").is_some());
        assert!(math_problem("$a$ costs \\$5").is_none());
        let once = b("Erdős on $\\Delta$ and α");
        assert_eq!(b(&once), once);
    }

    #[test]
    fn special_characters_map_back_to_unicode() {
        assert_eq!(special_to_unicode("{\\H{o}}").as_deref(), Some("ő"));
        assert_eq!(special_to_unicode("{\\\"o}").as_deref(), Some("ö"));
        assert_eq!(special_to_unicode("{\\'e}").as_deref(), Some("é"));
        assert_eq!(special_to_unicode("{\\v C}").as_deref(), Some("Č"));
        assert_eq!(special_to_unicode("{\\'\\i}").as_deref(), Some("í"));
        assert_eq!(special_to_unicode("{\\ss}").as_deref(), Some("ß"));
        assert_eq!(special_to_unicode("{\\emph{x}}"), None);
        // Every letter `to_latex` writes as a special character maps back.
        for c in "őöéČíßŁåçñûǎęż".chars() {
            let latex = to_latex(&c.to_string()).0;
            assert_eq!(special_to_unicode(&latex), Some(c.to_string()), "{latex}");
        }
    }

    #[test]
    fn bare_accents_get_braces() {
        let b = |s: &str| convert_value(s).0;
        assert_eq!(b("Erd\\H{o}s"), "Erd{\\H{o}}s");
        assert_eq!(b("G\\\"odel"), "G{\\\"o}del");
        assert_eq!(b("\\v C ech"), "{\\v C} ech");
        assert_eq!(b("\\'\\i"), "{\\'\\i}");
        assert_eq!(b("\\c{c}\\c{s}"), "{\\c{c}}{\\c{s}}");
        // Already braced, inside braces, in math, longer commands, `\\`.
        for s in [
            "{\\\"o}",
            "{\\H{o}}",
            "{Erd\\H{o}s}",
            "{$\\v{x}$}",
            "\\Huge x",
            "\\url{x}",
            "\\v{ab}",
            "a\\\\H x",
            "\\def x",
        ] {
            assert_eq!(b(s), s, "{s}");
        }
        let once = b("Erd\\H{o}s and Erdős");
        assert_eq!(b(&once), once);
    }
}

#[cfg(test)]
#[path = "unicode_latex_bug_hunt_tests.rs"]
mod bug_hunt_tests;
