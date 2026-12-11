//! Text conversion between BibTeX values (LaTeX markup) and the plain
//! Unicode text that RIS and CSL-JSON carry.
//!
//! Decoding (`to_unicode`) turns accents into letters (`{\"o}` -> `ö`),
//! ligatures into punctuation (`--` -> `–`), simple math into symbols
//! (`$\alpha$` -> `α`) and drops case-protecting braces. With CSL markup
//! enabled, case-protected groups (`{NP}`) become `<span class="nocase">`,
//! the CSL-JSON convention, so the protection survives a round trip.
//!
//! Encoding (`to_latex`) is the reverse used on import: special characters
//! are escaped and Unicode is converted with the shared `unicode_latex`
//! tables, exactly as `bibfile fix` writes it.

use crate::unicode_latex::{convert_value, math_command_to_unicode, special_to_unicode};

/// Formatting commands whose name is dropped and whose argument is kept.
const DROPPED_COMMANDS: &[&str] = &[
    "emph",
    "textit",
    "textbf",
    "textsc",
    "textrm",
    "texttt",
    "textsf",
    "textsl",
    "textup",
    "textnormal",
    "mbox",
    "hbox",
    "url",
    "em",
    "bf",
    "it",
    "sc",
    "rm",
    "tt",
    "sl",
    "sf",
    "protect",
    "relax",
    "ensuremath",
    "text",
    "mathrm",
    "mathit",
    "mathbf",
    "mathsf",
    "mathtt",
    "mathcal",
    "mathbb",
    "operatorname",
];

/// Math operator names written as upright words.
const MATH_OPERATORS: &[&str] = &[
    "log", "ln", "exp", "sin", "cos", "tan", "min", "max", "sup", "inf", "lim", "det", "deg",
    "dim", "gcd", "Pr",
];

/// Single-letter accent commands (`\H{o}`, `\v c`).
const LETTER_ACCENTS: &[char] = &['H', 'v', 'c', 'd', 'b', 'k', 'u', 'r'];

/// Plain Unicode text of a BibTeX value.
pub fn to_unicode(s: &str) -> String {
    Decoder::new(s, false).run()
}

/// Like [`to_unicode`], but case-protected groups become CSL
/// `<span class="nocase">` markup.
pub fn to_unicode_nocase(s: &str) -> String {
    Decoder::new(s, true).run()
}

struct Decoder<'a> {
    s: &'a str,
    out: String,
    nocase: bool,
    depth: usize,
    /// Brace depth of the open nocase span, if any.
    span_depth: Option<usize>,
}

const SPAN_OPEN: &str = "<span class=\"nocase\">";
const SPAN_CLOSE: &str = "</span>";

impl<'a> Decoder<'a> {
    fn new(s: &'a str, nocase: bool) -> Self {
        Self {
            s,
            out: String::with_capacity(s.len()),
            nocase,
            depth: 0,
            span_depth: None,
        }
    }

    fn run(mut self) -> String {
        let mut i = 0;
        while let Some(c) = self.s[i..].chars().next() {
            i = match c {
                '{' => self.open_group(i),
                '}' => self.close_group(i),
                '\\' => self.command(i),
                '$' => self.math(i),
                '-' => self.dashes(i),
                '~' => self.push_at(i, 1, " "),
                '`' | '\'' => self.quotes(i, c),
                _ => self.push_at(i, c.len_utf8(), &c.to_string()),
            };
        }
        if self.span_depth.is_some() {
            self.out.push_str(SPAN_CLOSE);
        }
        collapse_whitespace(&self.out)
    }

    fn push_at(&mut self, i: usize, len: usize, text: &str) -> usize {
        self.out.push_str(text);
        i + len
    }

    fn open_group(&mut self, i: usize) -> usize {
        if self.s[i + 1..].starts_with('\\') {
            let end = group_end(self.s, i);
            if let Some(letter) = special_to_unicode(&self.s[i..end]) {
                self.out.push_str(&letter);
                return end;
            }
        }
        self.depth += 1;
        if self.nocase && self.span_depth.is_none() && !self.s[i + 1..].starts_with('\\') {
            self.span_depth = Some(self.depth);
            self.out.push_str(SPAN_OPEN);
        }
        i + 1
    }

    fn close_group(&mut self, i: usize) -> usize {
        if self.span_depth == Some(self.depth) {
            self.span_depth = None;
            match self.out.strip_suffix(SPAN_OPEN) {
                Some(rest) => self.out.truncate(rest.len()),
                None => self.out.push_str(SPAN_CLOSE),
            }
        }
        self.depth = self.depth.saturating_sub(1);
        i + 1
    }

    fn command(&mut self, i: usize) -> usize {
        let rest = &self.s[i + 1..];
        let Some(next) = rest.chars().next() else {
            return i + 1;
        };
        if next.is_ascii_alphabetic() {
            return self.control_word(i);
        }
        match next {
            '&' | '%' | '$' | '#' | '_' | '{' | '}' => self.push_at(i, 2, &next.to_string()),
            '\\' | ',' | ' ' | ';' | ':' | '\n' => self.push_at(i, 2, " "),
            '-' | '/' | '@' => i + 2,
            '\'' | '"' | '^' | '`' | '~' | '=' | '.' => self
                .bare_accent(i)
                .unwrap_or_else(|| i + 1 + next.len_utf8()),
            _ => self.push_at(i, 1 + next.len_utf8(), &next.to_string()),
        }
    }

    /// An accent command without braces of its own at `i` (`\'e`, `\H{o}`).
    fn bare_accent(&mut self, i: usize) -> Option<usize> {
        let s = self.s;
        (3..=7)
            .map(|len| i + len)
            .filter(|&end| end <= s.len() && s.is_char_boundary(end))
            .find_map(|end| special_to_unicode(&format!("{{{}}}", &s[i..end])).map(|l| (end, l)))
            .map(|(end, letter)| {
                self.out.push_str(&letter);
                end
            })
    }

    fn control_word(&mut self, i: usize) -> usize {
        let name_end = self.s[i + 1..]
            .find(|c: char| !c.is_ascii_alphabetic())
            .map_or(self.s.len(), |j| i + 1 + j);
        let name = &self.s[i + 1..name_end];
        let single = name.chars().next().filter(|_| name.len() == 1);
        if single.is_some_and(|c| LETTER_ACCENTS.contains(&c))
            && let Some(end) = self.bare_accent(i)
        {
            return end;
        }
        if let Some(text) = special_to_unicode(&format!("{{\\{name}}}")) {
            self.out.push_str(&text);
        } else if let Some(symbol) = math_command_to_unicode(&format!("\\{name}")) {
            self.out.push(symbol);
        } else if !DROPPED_COMMANDS.contains(&name) {
            self.out.push_str(name);
        }
        // `\ldots{}`: the empty group only ends the command name.
        if self.s[name_end..].starts_with("{}") {
            return name_end + 2;
        }
        name_end
    }

    fn math(&mut self, i: usize) -> usize {
        let Some(len) = math_len(&self.s[i + 1..]) else {
            return self.push_at(i, 1, "$");
        };
        let body = &self.s[i + 1..i + 1 + len];
        match decode_math(body) {
            Some(text) => self.out.push_str(&text),
            None => {
                self.out.push('$');
                self.out.push_str(body);
                self.out.push('$');
            }
        }
        i + len + 2
    }

    fn dashes(&mut self, i: usize) -> usize {
        let run = self.s[i..].chars().take_while(|&c| c == '-').count();
        let text = match run {
            2 => "\u{2013}".to_string(),
            3 => "\u{2014}".to_string(),
            n => "-".repeat(n),
        };
        self.push_at(i, run, &text)
    }

    fn quotes(&mut self, i: usize, c: char) -> usize {
        let doubled = self.s[i + 1..].starts_with(c);
        let text = match (c, doubled) {
            ('`', true) => "\u{201C}",
            ('`', false) => "\u{2018}",
            ('\'', true) => "\u{201D}",
            _ => "'",
        };
        self.push_at(i, if doubled { 2 } else { 1 }, text)
    }
}

/// Byte offset just past the group that opens at `start`.
fn group_end(s: &str, start: usize) -> usize {
    let mut depth = 0usize;
    let mut escaped = false;
    for (j, c) in s[start..].char_indices() {
        match c {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return start + j + 1;
                }
            }
            _ => {}
        }
    }
    s.len()
}

/// Length of a math body up to its unescaped closing `$`.
fn math_len(s: &str) -> Option<usize> {
    let mut escaped = false;
    for (j, c) in s.char_indices() {
        match c {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            '$' => return Some(j),
            _ => {}
        }
    }
    None
}

/// Unicode text of simple math (`\alpha`, `\le`, `n \log n`); `None` when a
/// command has no Unicode form, so the caller keeps the TeX source.
fn decode_math(body: &str) -> Option<String> {
    let mut out = String::new();
    let mut chars = body.char_indices().peekable();
    while let Some((j, c)) = chars.next() {
        match c {
            '{' | '}' => {}
            '\\' => {
                let rest = &body[j + 1..];
                let len = rest
                    .find(|ch: char| !ch.is_ascii_alphabetic())
                    .unwrap_or(rest.len());
                if len == 0 {
                    let next = chars.next()?.1;
                    out.push(if next == ',' { ' ' } else { next });
                    continue;
                }
                let name = &rest[..len];
                if MATH_OPERATORS.contains(&name) {
                    out.push_str(name);
                } else if let Some(sym) = math_command_to_unicode(&format!("\\{name}")) {
                    out.push(sym);
                } else if !DROPPED_COMMANDS.contains(&name) {
                    return None;
                }
                for _ in 0..len {
                    chars.next();
                }
            }
            _ => out.push(c),
        }
    }
    Some(out.trim_end().to_string())
}

fn collapse_whitespace(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// LaTeX form of an imported text value: whitespace collapsed, `&`, `%`,
/// `#` and `_` escaped, unbalanced braces dropped, and Unicode converted
/// with the shared tables. Balanced braces are kept as case protection.
pub fn to_latex(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len() + 8);
    let mut prev = None;
    for c in text.chars() {
        if matches!(c, '&' | '%' | '#' | '_') && prev != Some('\\') {
            escaped.push('\\');
        }
        escaped.push(c);
        prev = Some(c);
    }
    let balanced = if braces_balanced(&escaped) {
        escaped
    } else {
        escaped.replace(['{', '}'], "")
    };
    convert_value(&collapse_whitespace(&balanced)).0
}

fn braces_balanced(s: &str) -> bool {
    let mut depth = 0i64;
    let mut prev = None;
    for c in s.chars() {
        if prev != Some('\\') {
            match c {
                '{' => depth += 1,
                '}' => depth -= 1,
                _ => {}
            }
        }
        if depth < 0 {
            return false;
        }
        prev = Some(c);
    }
    depth == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_accents_in_every_written_form() {
        assert_eq!(to_unicode("G{\\\"o}del"), "Gödel");
        assert_eq!(to_unicode("Erd{\\H{o}}s"), "Erdős");
        assert_eq!(to_unicode("Erd\\H{o}s"), "Erdős");
        assert_eq!(to_unicode("Fr\\'echet"), "Fréchet");
        assert_eq!(to_unicode("Fr{\\'{e}}chet"), "Fréchet");
        assert_eq!(to_unicode("{\\v C}ech"), "Čech");
        assert_eq!(to_unicode("Stra{\\ss}e"), "Straße");
        assert_eq!(to_unicode("{\\O}stergaard"), "Østergaard");
        assert_eq!(to_unicode("Gr\\\"obner"), "Gröbner");
    }

    #[test]
    fn decodes_punctuation_escapes_and_markup() {
        assert_eq!(to_unicode("pages 1--10"), "pages 1–10");
        assert_eq!(to_unicode("a---b"), "a—b");
        assert_eq!(to_unicode("``quoted''"), "“quoted”");
        assert_eq!(to_unicode("Smith \\& Sons 50\\%"), "Smith & Sons 50%");
        assert_eq!(to_unicode("D.~E. Knuth"), "D. E. Knuth");
        assert_eq!(
            to_unicode("\\emph{Very} {Big} \\textbf{Data}"),
            "Very Big Data"
        );
        assert_eq!(to_unicode("Har{-}Peled"), "Har-Peled");
        assert_eq!(to_unicode("\\LaTeX\\ book"), "LaTeX book");
        assert_eq!(to_unicode("Wait\\ldots{} now"), "Wait… now");
    }

    #[test]
    fn decodes_simple_math_and_keeps_unknown_math() {
        assert_eq!(to_unicode("{$\\alpha$}-shapes"), "α-shapes");
        assert_eq!(to_unicode("$\\epsilon$-nets"), "ϵ-nets");
        assert_eq!(to_unicode("$O(n \\log n)$ time"), "O(n log n) time");
        assert_eq!(to_unicode("$\\frac{1}{2}$"), "$\\frac{1}{2}$");
    }

    #[test]
    fn nocase_spans_mark_protected_groups() {
        assert_eq!(
            to_unicode_nocase("On {NP}-hard problems"),
            "On <span class=\"nocase\">NP</span>-hard problems"
        );
        assert_eq!(
            to_unicode_nocase("{{Nested} Group}"),
            "<span class=\"nocase\">Nested Group</span>"
        );
        assert_eq!(to_unicode_nocase("G{\\\"o}del"), "Gödel");
        assert_eq!(to_unicode_nocase("a {} b"), "a b");
    }

    #[test]
    fn encode_then_decode_round_trips() {
        for text in [
            "Erdős and Rényi",
            "α-shapes with ≤ and ∞",
            "Smith & Sons: 50% of #1",
            "pages 1–10 — “quoted”",
            "Łukasiewicz, Østergaard, Straße",
            "snake_case",
        ] {
            assert_eq!(to_unicode(&to_latex(text)), text, "{text}");
        }
    }

    #[test]
    fn encode_escapes_and_drops_unbalanced_braces() {
        assert_eq!(to_latex("A & B"), "A \\& B");
        assert_eq!(to_latex("A \\& B"), "A \\& B");
        assert_eq!(to_latex("x { y"), "x y");
        assert_eq!(to_latex("{NP} is } hard {"), "NP is hard");
        assert_eq!(to_latex("On {NP}-hard"), "On {NP}-hard");
        assert_eq!(to_latex("Gödel"), "G{\\\"o}del");
    }
}
