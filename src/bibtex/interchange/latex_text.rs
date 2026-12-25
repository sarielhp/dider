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

/// Text-mode commands for characters LaTeX reserves, as `to_latex` writes them.
const TEXT_SYMBOLS: &[(&str, char)] = &[
    ("textasciicircum", '^'),
    ("textasciitilde", '~'),
    ("textbackslash", '\\'),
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
        // `{!`}`/`{?`}` are special characters too, not only `{\...}`.
        if self.s[i + 1..].starts_with(['\\', '!', '?']) {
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
            _ => match math_command_to_unicode(&format!("\\{next}")) {
                // `\|` outside math is the double vertical line too.
                Some(sym) => self.push_at(i, 1 + next.len_utf8(), &sym.to_string()),
                None => self.push_at(i, 1 + next.len_utf8(), &next.to_string()),
            },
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
        // `\href{url}{text}` keeps only the text; `\cite{key}` and
        // `\noopsort{text}` contribute no plain text at all.
        if name == "href" {
            return skip_group(self.s, name_end);
        }
        if matches!(name, "cite" | "noopsort" | "ref" | "label") {
            return skip_group(self.s, name_end);
        }
        if name == "url" && self.s[name_end..].starts_with('{') {
            let end = group_end(self.s, name_end);
            let inner_end = if end > name_end + 1 && self.s.as_bytes()[end - 1] == b'}' {
                end - 1
            } else {
                end
            };
            self.out.push_str(&super::bridge::unescape_url_escapes(
                &self.s[name_end + 1..inner_end],
            ));
            return end;
        }
        let single = name.chars().next().filter(|_| name.len() == 1);
        if single.is_some_and(|c| LETTER_ACCENTS.contains(&c))
            && let Some(end) = self.bare_accent(i)
        {
            return end;
        }
        if name == "mathbb" {
            let end = skip_group(self.s, name_end);
            if end > name_end
                && let Some(sym) =
                    math_command_to_unicode(&format!("\\mathbb{}", &self.s[name_end..end]))
            {
                self.out.push(sym);
                return end;
            }
        }
        if let Some((_, symbol)) = TEXT_SYMBOLS.iter().find(|(n, _)| *n == name) {
            self.out.push(*symbol);
        } else if let Some(text) = special_to_unicode(&format!("{{\\{name}}}")) {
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
        if let Some(text) = decode_math(body) {
            self.out.push_str(&text);
        } else {
            self.out.push('$');
            self.out.push_str(body);
            self.out.push('$');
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

/// Offset past the braced group at `i`, or `i` itself when no group follows.
fn skip_group(s: &str, i: usize) -> usize {
    if s[i..].starts_with('{') {
        group_end(s, i)
    } else {
        i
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

/// The double-struck letter `\mathbb{X}` stands for, if the part of the
/// math body after `\mathbb` is exactly `{X}` with a known `X`: the symbol
/// and how many characters (`\mathbb` included) the body iterator must
/// skip past. Without this the command name is dropped like formatting
/// markup and only the bare letter survives (`$\mathbb{N}$` -> `N`).
fn mathbb_symbol(rest: &str, name_len: usize) -> Option<(char, usize)> {
    let inner = rest[name_len..].strip_prefix('{')?;
    let letter = inner.chars().next()?;
    if !inner[letter.len_utf8()..].starts_with('}') {
        return None;
    }
    let symbol = math_command_to_unicode(&format!("\\mathbb{{{letter}}}"))?;
    Some((symbol, name_len + letter.len_utf8() + 2))
}

/// Unicode text of simple math (`\alpha`, `\le`, `n \log n`); `None` when a
/// command has no Unicode form or the math has sub- or superscripts, so the
/// caller keeps the TeX source (`R^d` in plain text would lose the math).
fn decode_math(body: &str) -> Option<String> {
    if body.contains(['^', '_']) {
        return None;
    }
    // A lone `'`/`''` body is TeX prime notation, not a quote: the
    // forward table writes ′/″ exactly this way inside `$...$`.
    match body.trim() {
        "'" => return Some("\u{2032}".to_string()),
        "''" => return Some("\u{2033}".to_string()),
        _ => {}
    }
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
                    if next == ',' {
                        out.push(' ');
                    } else if let Some(sym) = math_command_to_unicode(&format!("\\{next}")) {
                        // `\|` is the double vertical line, not a bare `|`.
                        out.push(sym);
                    } else {
                        out.push(next);
                    }
                    continue;
                }
                let name = &rest[..len];
                if name == "mathbb"
                    && let Some((sym, skip)) = mathbb_symbol(rest, len)
                {
                    out.push(sym);
                    for _ in 0..skip {
                        chars.next();
                    }
                    continue;
                }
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

/// LaTeX form of an imported text value: whitespace collapsed, unbalanced
/// braces dropped, special characters escaped (see [`escape_specials`]),
/// and Unicode converted with the shared tables. Balanced braces are kept
/// as case protection.
pub fn to_latex(text: &str) -> String {
    let balanced = if braces_balanced(text) {
        text.to_string()
    } else {
        drop_unescaped_braces(text)
    };
    convert_value(&escape_specials(&collapse_whitespace(&balanced))).0
}

/// Escapes what LaTeX reads specially in text. `$...$` stays math when the
/// value has an even number of unescaped `$` (and no `$$`); otherwise each
/// `$` is a literal `\$`. Outside math, `_`, `^` and `~` become text
/// characters; `&`, `%` and `#` are escaped everywhere. An escape that is
/// already there (`\&`, `\$`) and commands (`\alpha`) are kept; a backslash
/// before whitespace or at the end is literal: `\textbackslash{}`.
fn escape_specials(text: &str) -> String {
    let math_ok = unescaped_dollars(text).is_multiple_of(2) && !text.contains("$$");
    let mut out = String::with_capacity(text.len() + 8);
    let mut in_math = false;
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.next() {
                Some(next) if !next.is_whitespace() => {
                    out.push('\\');
                    out.push(next);
                }
                next => {
                    out.push_str("\\textbackslash{}");
                    out.extend(next);
                }
            },
            '$' if math_ok => {
                in_math = !in_math;
                out.push('$');
            }
            '$' | '&' | '%' | '#' => {
                out.push('\\');
                out.push(c);
            }
            '_' if !in_math => out.push_str("\\_"),
            '^' if !in_math => out.push_str("\\textasciicircum{}"),
            '~' if !in_math => out.push_str("\\textasciitilde{}"),
            _ => out.push(c),
        }
    }
    out
}

/// Number of `$` not escaped by a backslash.
fn unescaped_dollars(s: &str) -> usize {
    let (mut n, mut escaped) = (0, false);
    for c in s.chars() {
        n += usize::from(c == '$' && !escaped);
        escaped = c == '\\' && !escaped;
    }
    n
}

/// `s` without its unescaped `{` and `}`.
fn drop_unescaped_braces(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut escaped = false;
    for c in s.chars() {
        if escaped || !matches!(c, '{' | '}') {
            out.push(c);
        }
        escaped = c == '\\' && !escaped;
    }
    out
}

fn braces_balanced(s: &str) -> bool {
    let mut depth = 0i64;
    let mut escaped = false;
    for c in s.chars() {
        if !escaped {
            match c {
                '{' => depth += 1,
                '}' => depth -= 1,
                _ => {}
            }
        }
        if depth < 0 {
            return false;
        }
        escaped = c == '\\' && !escaped;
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

    #[test]
    fn encode_makes_reserved_characters_latex_safe() {
        assert_eq!(
            to_latex("An O(n^2) bound for x_i with $5 cost #1 ~tilde \\ backslash {brace"),
            "An O(n\\textasciicircum{}2) bound for x\\_i with \\$5 cost \\#1 \
             \\textasciitilde{}tilde \\textbackslash{} backslash brace"
        );
        assert_eq!(to_latex("ends in \\"), "ends in \\textbackslash{}");
        assert_eq!(to_latex("x\\{y"), "x\\{y");
        assert_eq!(to_latex("{a \\} b"), "a \\} b");
        // Balanced math is kept as math, scripts and all.
        assert_eq!(to_latex("in $R^d$ for x_i"), "in {$R^d$} for x\\_i");
        assert_eq!(to_latex("$5 and $10"), "{$5 and $}10");
        assert_eq!(to_latex("$$x$$"), "\\$\\$x\\$\\$");
        for text in ["x^2 ~ y", "a \\ b", "cost: $5", "x_i^2"] {
            assert_eq!(to_unicode(&to_latex(text)), text, "{text}");
        }
    }

    #[test]
    fn href_cite_and_noopsort_do_not_leak_markup() {
        assert_eq!(
            to_unicode(r"\href{https://example.com}{Example Site} Homepage"),
            "Example Site Homepage"
        );
        assert_eq!(to_unicode(r"See \cite{doe99} now"), "See now");
        assert_eq!(to_unicode(r"{\noopsort{Smith}}Jones"), "Jones");
    }

    #[test]
    fn math_with_scripts_keeps_its_tex_source() {
        assert_eq!(to_unicode("$O(n^2)$ time"), "$O(n^2)$ time");
        assert_eq!(to_unicode("$x_i$"), "$x_i$");
        assert_eq!(to_unicode("\\textasciitilde{}x"), "~x");
    }

    #[test]
    fn url_preserves_tilde_dashes_and_unescapes_reserved_chars() {
        assert_eq!(
            to_unicode(r"\url{https://example.org/~knuth/a--b_1%20#frag}"),
            "https://example.org/~knuth/a--b_1%20#frag"
        );
        assert_eq!(
            to_unicode(r"{\url{https://example.org/~knuth/draft\_1.pdf}}"),
            "https://example.org/~knuth/draft_1.pdf"
        );
        assert_eq!(
            to_unicode_nocase(r"\url{https://example.org/~knuth/draft_1.pdf}"),
            "https://example.org/~knuth/draft_1.pdf"
        );
    }

    #[test]
    fn braces_balanced_tracks_escaped_backslashes() {
        assert!(braces_balanced(r"{a\\}"));
        assert!(!braces_balanced(r"{a\\"));
        assert!(!braces_balanced(r"a\\}"));
    }
}
