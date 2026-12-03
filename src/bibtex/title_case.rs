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
//! Text already in braces, math, and LaTeX commands are left alone.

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

/// An accent command without its own braces at `i` (`\'e`, `\H{o}`,
/// `\v c`): its end and the letter it makes.
fn bare_accent(s: &str, i: usize) -> Option<(usize, String)> {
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
                s[i + 1..].find('$').map_or(s.len(), |j| i + j + 2)
            }
            '\\' => {
                // A bare accent inside a word (`Fr\'echet`) is a letter.
                if let Some((end, letter)) = bare_accent(s, i) {
                    self.push_letters(i, &letter, true);
                    return end;
                }
                self.finish_word(i);
                let name = s[i + 1..]
                    .find(|ch: char| !ch.is_ascii_alphabetic())
                    .map_or(s.len(), |j| i + 1 + j.max(1));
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
}
