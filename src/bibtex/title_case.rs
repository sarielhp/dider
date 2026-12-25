//! Finds the capitalized words in a title that BibTeX styles must not
//! lowercase (names such as Lipschitz, acronyms such as NP) and protects them
//! with braces: `On Lipschitz Maps` -> `On {Lipschitz} Maps`.
//!
//! - Words with a capital after the first letter (`NP`, `LaTeX`, `McDonald`)
//!   are always protected.
//! - In a sentence-case title (most longer words lowercase), a capitalized
//!   word in the middle is the author's own evidence of a name.
//! - In a Title Case title every word is capitalized, so a word is protected
//!   only when the caller says it is a name.
//! - The first word, and the first word after a colon, are skipped: BibTeX
//!   keeps those capitals itself.
//!
//! Text already in braces, math (including `$$...$$` and `\(...\)`), and
//! LaTeX commands are left alone.

use crate::unicode_latex::special_to_unicode;

/// Short words that Title Case leaves lowercase; they say nothing about
/// whether a title is in sentence case.
const MINOR_WORDS: &[&str] = &[
    "about", "above", "across", "after", "against", "along", "among", "around", "before", "behind",
    "below", "beneath", "beside", "between", "beyond", "during", "from", "into", "near", "onto",
    "over", "past", "since", "than", "that", "through", "toward", "towards", "under", "until",
    "upon", "versus", "with", "within", "without",
];

/// One word of a title outside braces and math.
#[derive(Debug, Clone, PartialEq)]
pub struct Word {
    /// Byte range in the title.
    pub start: usize,
    pub end: usize,
    /// The word in plain Unicode (`Erd{\H{o}}s` -> `Erdős`); `None` when it
    /// contains something that is not a plain letter.
    pub text: Option<String>,
    /// First word of the title or of a part after a colon.
    pub initial: bool,
}

impl Word {
    fn first_upper(&self) -> bool {
        self.text
            .as_deref()
            .and_then(|t| t.chars().next())
            .is_some_and(char::is_uppercase)
    }

    /// A capital or digit after the first letter: `NP`, `LaTeX`, `II`.
    fn inner_capitals(&self) -> bool {
        self.text.as_deref().is_some_and(|t| {
            t.chars()
                .skip(1)
                .any(|c| c.is_uppercase() || c.is_ascii_digit())
        })
    }

    /// Capitalized with lowercase letters after: `Voronoi`.
    pub fn capitalized(&self) -> bool {
        self.first_upper() && !self.inner_capitals() && self.len() > 1
    }

    fn len(&self) -> usize {
        self.text.as_deref().map_or(0, |t| t.chars().count())
    }
}

/// Byte offset just past the brace group opening at `start`.
fn group_end(s: &str, start: usize) -> usize {
    let mut depth = 0usize;
    let mut escaped = false;
    for (i, c) in s[start..].char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match c {
            '\\' => escaped = true,
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return start + i + 1;
                }
            }
            _ => {}
        }
    }
    s.len()
}

/// Byte offset just past the `$...$` or `$$...$$` math starting at `i`
/// (an escaped `\$` inside does not end it).
fn dollar_math_end(s: &str, i: usize) -> usize {
    let (close, start) = if s[i + 1..].starts_with('$') {
        ("$$", i + 2)
    } else {
        ("$", i + 1)
    };
    math_span_end(s, start, close)
}

/// Byte offset just past the `\(`...`\)` or `\[`...`\]` math starting at `i`.
fn delimited_math_end(s: &str, i: usize, close: &str) -> usize {
    math_span_end(s, i + 2, close)
}

/// Scans from `start` to just past `close`, skipping a character escaped
/// with a backslash so it cannot be mistaken for (part of) the closer.
fn math_span_end(s: &str, start: usize, close: &str) -> usize {
    let mut j = start;
    while let Some(c) = s[j..].chars().next() {
        if s[j..].starts_with(close) {
            return j + close.len();
        }
        j += c.len_utf8();
        if c == '\\'
            && let Some(next) = s[j..].chars().next()
        {
            j += next.len_utf8();
        }
    }
    s.len()
}

/// The closing delimiter of the `\(`...`\)` / `\[`...`\]` math at `i`.
fn paren_math_close(s: &str, i: usize) -> Option<&'static str> {
    if s[i..].starts_with("\\(") {
        Some("\\)")
    } else if s[i..].starts_with("\\[") {
        Some("\\]")
    } else {
        None
    }
}

/// An accent command without its own braces at `i` (`\'e`, `\H{o}`,
/// `\v c`): its end and the letter it makes.
fn bare_accent(s: &str, i: usize) -> Option<(usize, String)> {
    // A letter accent is a one-letter control word, so it must be ended by
    // a brace, a backslash, whitespace or the end of the string. In
    // `\url{...}` / `\cite{...}` the letter after `\u` / `\c` continues a
    // longer control word (TeX maximal munch), not an accent argument;
    // treating it as one invented a phantom word and skewed case counts.
    let mut cmd_chars = s[i + 1..].chars();
    if cmd_chars.next().is_some_and(|c| c.is_ascii_alphabetic()) {
        match cmd_chars.next() {
            None | Some('{') | Some('\\') => {}
            Some(c) if c.is_whitespace() => {}
            Some(_) => return None,
        }
    }
    (3..=6)
        .map(|len| i + len)
        .filter(|&end| s.is_char_boundary(end.min(s.len())) && end <= s.len())
        .find_map(|end| special_to_unicode(&format!("{{{}}}", &s[i..end])).map(|l| (end, l)))
}

/// Scans a title into words, skipping braced text, math and commands.
struct Scanner<'a> {
    s: &'a str,
    words: Vec<Word>,
    current: Option<(usize, String, bool)>,
    /// The next word starts the title or follows a colon.
    at_start: bool,
}

impl<'a> Scanner<'a> {
    fn finish_word(&mut self, end: usize) {
        if let Some((start, text, plain)) = self.current.take() {
            self.words.push(Word {
                start,
                end,
                text: plain.then_some(text),
                initial: self.at_start,
            });
            self.at_start = false;
        }
    }

    fn push_letters(&mut self, at: usize, letters: &str, plain: bool) {
        let entry = self.current.get_or_insert((at, String::new(), true));
        entry.1.push_str(letters);
        entry.2 &= plain;
    }

    /// Returns the offset after whatever starts at `i`.
    fn step(&mut self, i: usize, c: char) -> usize {
        let s = self.s;
        match c {
            '{' if s[i + 1..].starts_with('\\') => {
                let end = group_end(s, i);
                let letter = special_to_unicode(&s[i..end]);
                let plain = letter.is_some();
                self.push_letters(i, &letter.unwrap_or_default(), plain);
                end
            }
            '{' => {
                self.finish_word(i);
                group_end(s, i)
            }
            '$' => {
                self.finish_word(i);
                dollar_math_end(s, i)
            }
            '\\' => {
                // `\(...\)` / `\[...\]` math is skipped like `$...$`.
                if let Some(close) = paren_math_close(s, i) {
                    self.finish_word(i);
                    return delimited_math_end(s, i, close);
                }
                // A bare accent inside a word (`Fr\'echet`) is a letter.
                if let Some((end, letter)) = bare_accent(s, i) {
                    self.push_letters(i, &letter, true);
                    return end;
                }
                self.finish_word(i);
                let name = match s[i + 1..].find(|ch: char| !ch.is_ascii_alphabetic()) {
                    Some(0) => {
                        let ch_len = s[i + 1..].chars().next().map_or(0, char::len_utf8);
                        i + 1 + ch_len
                    }
                    Some(j) => i + 1 + j,
                    None => s.len(),
                };
                name.min(s.len())
            }
            c if c.is_alphabetic() => {
                self.push_letters(i, &c.to_string(), true);
                i + c.len_utf8()
            }
            c => {
                self.finish_word(i);
                if c == ':' {
                    self.at_start = true;
                }
                i + c.len_utf8()
            }
        }
    }
}

/// The words of `title` outside braces, math and LaTeX commands.
pub fn title_words(title: &str) -> Vec<Word> {
    let mut sc = Scanner {
        s: title,
        words: Vec::new(),
        current: None,
        at_start: true,
    };
    let mut i = 0;
    while let Some(c) = title[i..].chars().next() {
        i = sc.step(i, c);
    }
    sc.finish_word(title.len());
    sc.words
}

/// Most longer words lowercase: the author wrote the title in sentence case,
/// so a capitalized word in the middle is deliberate.
pub fn is_sentence_case(words: &[Word]) -> bool {
    let (mut lower, mut upper) = (0, 0);
    for w in words.iter().filter(|w| !w.initial && w.len() >= 4) {
        let Some(text) = w.text.as_deref() else {
            continue;
        };
        if MINOR_WORDS.contains(&text.to_lowercase().as_str()) {
            continue;
        }
        if text.chars().next().is_some_and(char::is_lowercase) {
            lower += 1;
        } else if w.capitalized() {
            upper += 1;
        }
    }
    lower >= 1 && lower >= upper
}

/// Most words in capitals (`ON POLYGON CONTAINMENT`): nothing can be told
/// from the case, so the title is left alone.
pub fn is_all_caps(words: &[Word]) -> bool {
    let long: Vec<&str> = words
        .iter()
        .filter_map(|w| w.text.as_deref())
        .filter(|t| t.chars().count() >= 2)
        .collect();
    let caps = long
        .iter()
        .filter(|t| t.chars().all(|c| !c.is_lowercase()))
        .count();
    !long.is_empty() && caps * 2 > long.len()
}

/// Capitalized words of a Title Case title whose fate depends on whether
/// they are names (each in plain Unicode).
pub fn words_needing_verdict(title: &str) -> Vec<String> {
    let words = title_words(title);
    if is_sentence_case(&words) || is_all_caps(&words) {
        return Vec::new();
    }
    words
        .into_iter()
        .filter(|w| !w.initial && w.capitalized())
        .filter_map(|w| w.text)
        .collect()
}

/// Wraps the words of `title` that must keep their capitals in braces.
/// `is_name` says whether a capitalized word is a name (`Some(true)`), an
/// ordinary word (`Some(false)`), or unknown. In a Title Case title only
/// names are braced; in a sentence-case title every capitalized word is,
/// unless it is known to be ordinary. Returns the new title and the braced
/// words.
pub fn protect_title(title: &str, is_name: &dyn Fn(&str) -> Option<bool>) -> (String, Vec<String>) {
    let words = title_words(title);
    if is_all_caps(&words) {
        return (title.to_string(), Vec::new());
    }
    let sentence = is_sentence_case(&words);
    let mut out = String::with_capacity(title.len() + 8);
    let mut protected = Vec::new();
    let mut last = 0;
    for w in &words {
        let Some(text) = w.text.as_deref() else {
            continue;
        };
        let keep = w.inner_capitals() && w.len() > 1
            || !w.initial
                && w.capitalized()
                && if sentence {
                    is_name(text) != Some(false)
                } else {
                    is_name(text) == Some(true)
                }
            || sentence && !w.initial && w.first_upper() && w.len() == 1;
        if keep {
            out.push_str(&title[last..w.start]);
            out.push('{');
            out.push_str(&title[w.start..w.end]);
            out.push('}');
            last = w.end;
            protected.push(text.to_string());
        }
    }
    out.push_str(&title[last..]);
    (out, protected)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(w: &str) -> Option<bool> {
        match w {
            "Lipschitz" | "Voronoi" | "Erdős" | "Berlin" | "Fréchet" => Some(true),
            "Green" | "Approximating" => Some(false),
            _ => None,
        }
    }

    fn protect(t: &str) -> String {
        protect_title(t, &names).0
    }

    #[test]
    fn title_case_titles_protect_only_names_and_acronyms() {
        assert_eq!(
            protect("Approximating Lipschitz Maps in Berlin"),
            "Approximating {Lipschitz} Maps in {Berlin}"
        );
        assert_eq!(
            protect("The PTAS for Voronoi Diagrams Is NP-Hard"),
            "The {PTAS} for {Voronoi} Diagrams Is {NP}-Hard"
        );
        assert_eq!(
            protect("On the Erd{\\H{o}}s Problem"),
            "On the {Erd{\\H{o}}s} Problem"
        );
    }

    #[test]
    fn sentence_case_titles_keep_every_inner_capital() {
        assert_eq!(
            protect("On the Green's function of Hausdorff spaces in problem P"),
            "On the Green's function of {Hausdorff} spaces in problem {P}",
            "known ordinary words are not braced even in sentence case"
        );
        assert_eq!(
            protect("On the complexity of Approximating Fr\\'echet distances"),
            "On the complexity of Approximating {Fr\\'echet} distances"
        );
        assert_eq!(
            protect("POLYGON CONTAINMENT AND TRANSLATIONAL MINKOWSKI SUMS"),
            "POLYGON CONTAINMENT AND TRANSLATIONAL MINKOWSKI SUMS"
        );
        assert!(words_needing_verdict("On the Green's function of Hausdorff spaces").is_empty());
    }

    #[test]
    fn first_words_braces_math_and_commands_are_left_alone() {
        // First word, and first word after a colon, keep their capital anyway.
        assert_eq!(
            protect("Voronoi Diagrams: Lipschitz Maps"),
            "Voronoi Diagrams: Lipschitz Maps"
        );
        for t in [
            "On {Voronoi} Diagrams",
            "On {$N$} Points and $\\Delta$ Sets",
            "On \\emph{Lipschitz} Maps",
            "{On Lipschitz Maps}",
        ] {
            assert_eq!(protect(t), t, "{t}");
        }
    }

    #[test]
    fn verdicts_are_asked_only_for_title_case_inner_words() {
        assert_eq!(
            words_needing_verdict("Fast Algorithms for Voronoi Diagrams: Lipschitz Case"),
            vec!["Algorithms", "Voronoi", "Diagrams", "Case"]
        );
    }

    #[test]
    fn protection_is_idempotent() {
        for t in [
            "Approximating Lipschitz Maps in Berlin",
            "On the Green's function of Hausdorff spaces",
        ] {
            let once = protect(t);
            assert_eq!(protect(&once), once);
        }
    }

    #[test]
    fn math_is_never_braced_inside() {
        assert_eq!(
            protect("On $O(n \\log n)$ Bounds for Lipschitz Maps"),
            "On $O(n \\log n)$ Bounds for {Lipschitz} Maps"
        );
        assert_eq!(
            protect("On $\\mathbb{R}^d$ and Voronoi Diagrams"),
            "On $\\mathbb{R}^d$ and {Voronoi} Diagrams"
        );
        for (t, expected) in [
            (
                "On $$NP$$ and PSPACE Results",
                "On $$NP$$ and {PSPACE} Results",
            ),
            (
                "On \\(NP\\) and \\[PSPACE\\] and Lipschitz Maps",
                "On \\(NP\\) and \\[PSPACE\\] and {Lipschitz} Maps",
            ),
            (
                "On $x \\$ y NP$ and Lipschitz Maps",
                "On $x \\$ y NP$ and {Lipschitz} Maps",
            ),
            ("On $NP and Lipschitz Maps", "On $NP and Lipschitz Maps"),
            ("On \\$5 and Lipschitz Maps", "On \\$5 and {Lipschitz} Maps"),
        ] {
            assert_eq!(protect(t), expected, "{t}");
        }
    }

    #[test]
    fn commands_leave_no_phantom_words() {
        let t = "On \\url{https://x.org/NP} and \\cite{Lipschitz2020} Results";
        assert_eq!(protect(t), t, "\\url / \\cite are commands, not accents");
        let texts: Vec<Option<String>> = title_words(t).into_iter().map(|w| w.text).collect();
        assert_eq!(
            texts,
            vec![
                Some("On".to_string()),
                Some("and".to_string()),
                Some("Results".to_string())
            ]
        );
        assert_eq!(
            protect("On \\textsc{Voronoi} and \\emph{Lipschitz} Maps"),
            "On \\textsc{Voronoi} and \\emph{Lipschitz} Maps"
        );
        assert_eq!(
            protect("On \\LaTeX{} and Lipschitz Maps"),
            "On \\LaTeX{} and {Lipschitz} Maps"
        );
    }

    #[test]
    fn letter_accents_still_work_when_terminated() {
        // `\v{S}` ends the control word at the brace, `\v S` at the space,
        // and `\'e` is a control symbol: all still make one word.
        assert_eq!(
            protect("On the \\v{S}imek method and \\v S\\'ao results"),
            "On the {\\v{S}imek} method and {\\v S\\'ao} results"
        );
        let texts: Vec<Option<String>> = title_words("Caf\\'e \\v{S}imek")
            .into_iter()
            .map(|w| w.text)
            .collect();
        assert_eq!(
            texts,
            vec![Some("Café".to_string()), Some("Šimek".to_string())]
        );
    }

    #[test]
    fn backslash_before_multibyte_char_does_not_panic() {
        let texts: Vec<Option<String>> = title_words("On \\é and Lipschitz")
            .into_iter()
            .map(|w| w.text)
            .collect();
        assert_eq!(
            texts,
            vec![
                Some("On".to_string()),
                Some("and".to_string()),
                Some("Lipschitz".to_string())
            ]
        );
    }
}
