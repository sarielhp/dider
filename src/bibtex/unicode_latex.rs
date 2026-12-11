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

pub use crate::bibtex::unicode_latex_accents::special_to_unicode;
pub(crate) use crate::bibtex::unicode_latex_tables::{ACCENTS, MATH, TEXT, VERBATIM_FIELDS};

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
#[path = "unicode_latex_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "unicode_latex_bug_hunt_tests.rs"]
mod bug_hunt_tests;
