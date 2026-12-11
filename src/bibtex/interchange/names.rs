//! Personal and corporate names in the three notations: BibTeX name lists
//! (`von Last, Jr, First and ...`), RIS (`Last, First, Suffix`), and the
//! structured family/given form of CSL-JSON.

use super::latex_text::{to_latex, to_unicode};
use crate::key_generator::KeyGenerator;

/// One name in plain Unicode. `literal` marks a corporate or otherwise
/// indivisible name, kept whole in `family`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Person {
    pub family: String,
    pub given: String,
    pub suffix: String,
    pub literal: bool,
}

impl Person {
    pub fn literal(name: &str) -> Self {
        Self {
            family: name.trim().to_string(),
            literal: true,
            ..Self::default()
        }
    }

    /// `Family, Given` (`Family, Given, Suffix` with a suffix): the RIS form.
    pub fn ris_name(&self) -> String {
        let mut parts = vec![self.family.as_str()];
        if !self.literal {
            parts.extend([self.given.as_str(), self.suffix.as_str()]);
        }
        while parts.len() > 1 && parts.last().is_some_and(|p| p.is_empty()) {
            parts.pop();
        }
        parts.join(", ")
    }

    /// The BibTeX form: `{Corporate Name}`, `Family, Given`, or
    /// `Family, Suffix, Given`, with Unicode converted to LaTeX.
    pub fn bibtex_name(&self) -> String {
        let family = to_latex(&self.family);
        if self.literal && !family.is_empty() {
            return format!("{{{family}}}");
        }
        let given = to_latex(&self.given);
        let suffix = to_latex(&self.suffix);
        match (given.is_empty(), suffix.is_empty()) {
            (true, true) if family.split_whitespace().count() > 1 => format!("{{{family}}}"),
            (true, true) => family,
            (false, true) => format!("{family}, {given}"),
            (_, false) => format!("{family}, {suffix}, {given}"),
        }
    }
}

/// Splits a BibTeX name list (LaTeX markup) into plain-text names; `others`
/// is dropped since neither RIS nor CSL-JSON can express it.
pub fn parse_bibtex_names(value: &str) -> Vec<Person> {
    KeyGenerator::split_authors(value)
        .into_iter()
        .map(parse_bibtex_name)
        .filter(|p| !p.family.is_empty())
        .collect()
}

fn parse_bibtex_name(name: &str) -> Person {
    if is_single_group(name) {
        return Person::literal(&to_unicode(name));
    }
    let parts = top_level_commas(name);
    match parts.as_slice() {
        [family, given] => person(family, given, ""),
        [family, suffix, given, ..] => person(family, given, suffix),
        _ => parse_given_first(name),
    }
}

/// `First von Last`: the surname is the last word plus any particles
/// before it, the same rule the key generator uses.
pub fn parse_given_first(name: &str) -> Person {
    let tokens: Vec<&str> = name.split_whitespace().collect();
    let surname = KeyGenerator::take_particle_aware_surname(&tokens);
    let count = surname.split_whitespace().count().min(tokens.len());
    let given = tokens[..tokens.len() - count].join(" ");
    person(&surname, &given, "")
}

/// A RIS author: `Last, First, Suffix`. A name without a comma is one
/// indivisible name (`World Health Organization`), as Zotero reads it,
/// unless it has an initial (`S. Har-Peled`, as IEEE writes authors).
pub fn parse_ris_name(name: &str) -> Person {
    let parts: Vec<&str> = name.split(',').map(str::trim).collect();
    match parts.as_slice() {
        [single] if has_initial(single) => parse_given_first(single),
        [single] => Person::literal(single),
        [family, given] => person(family, given, ""),
        [family, given, suffix, ..] => person(family, given, suffix),
        [] => Person::default(),
    }
}

/// True when some word before the last is an initial (`J.`, `J`, `J.-P.`).
fn has_initial(name: &str) -> bool {
    let words: Vec<&str> = name.split_whitespace().collect();
    words.len() > 1
        && words[..words.len() - 1].iter().any(|w| {
            let letters: Vec<char> = w.chars().filter(|c| c.is_alphabetic()).collect();
            letters.iter().all(|c| c.is_uppercase())
                && letters.len() <= 2
                && (w.ends_with('.') || letters.len() == 1)
        })
}

fn person(family: &str, given: &str, suffix: &str) -> Person {
    Person {
        family: to_unicode(family),
        given: to_unicode(given),
        suffix: to_unicode(suffix),
        literal: false,
    }
}

/// True when the whole name is one braced group (`{World Health Org.}`),
/// not a name that merely starts with a special character (`{\"O}zg{\"u}r`).
fn is_single_group(name: &str) -> bool {
    let name = name.trim();
    if !name.starts_with('{') || name.starts_with("{\\") {
        return false;
    }
    let mut depth = 0usize;
    for (i, c) in name.char_indices() {
        match c {
            '{' => depth += 1,
            '}' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return i + 1 == name.len();
                }
            }
            _ => {}
        }
    }
    false
}

fn top_level_commas(name: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let (mut depth, mut start) = (0usize, 0usize);
    for (i, c) in name.char_indices() {
        match c {
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                parts.push(name[start..i].trim());
                start = i + 1;
            }
            _ => {}
        }
    }
    parts.push(name[start..].trim());
    parts
}

/// Joins names into a BibTeX `author`/`editor` value. Hyphenated surnames
/// are braced (`Har{-}Peled`) exactly as `bibfile fix` writes them.
pub fn bibtex_name_list(people: &[Person]) -> String {
    let joined = people
        .iter()
        .map(Person::bibtex_name)
        .filter(|n| !n.is_empty())
        .collect::<Vec<_>>()
        .join(" and ");
    crate::cleanup::brace_surnames(&joined).0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(value: &str) -> Vec<(String, String, String, bool)> {
        parse_bibtex_names(value)
            .into_iter()
            .map(|p| (p.family, p.given, p.suffix, p.literal))
            .collect()
    }

    fn n(f: &str, g: &str, s: &str, l: bool) -> (String, String, String, bool) {
        (f.into(), g.into(), s.into(), l)
    }

    #[test]
    fn parses_every_bibtex_name_form() {
        assert_eq!(
            names(
                "G{\\\"o}del, Kurt and van der Berg, Jan and Knuth, Jr., Donald E. and \
                 {World Health Organization} and Ludwig van Beethoven and Har{-}Peled, Sariel and others"
            ),
            vec![
                n("Gödel", "Kurt", "", false),
                n("van der Berg", "Jan", "", false),
                n("Knuth", "Donald E.", "Jr.", false),
                n("World Health Organization", "", "", true),
                n("van Beethoven", "Ludwig", "", false),
                n("Har-Peled", "Sariel", "", false),
            ]
        );
        assert_eq!(names("Plato"), vec![n("Plato", "", "", false)]);
        assert_eq!(
            names("{\\\"O}zg{\\\"u}r Ulusoy"),
            vec![n("Ulusoy", "Özgür", "", false)]
        );
    }

    #[test]
    fn parses_ris_names() {
        let p = parse_ris_name("Smith, John A., Jr.");
        assert_eq!((p.family.as_str(), p.given.as_str()), ("Smith", "John A."));
        assert_eq!(p.suffix, "Jr.");
        let q = parse_ris_name("World Health Organization");
        assert_eq!(q, Person::literal("World Health Organization"));
        assert_eq!(parse_ris_name("NASA"), Person::literal("NASA"));
        for (ieee, family, given) in [
            ("S. Har-Peled", "Har-Peled", "S."),
            ("J.-P. Serre", "Serre", "J.-P."),
            ("K He", "He", "K"),
            ("Mark de Berg", "Mark de Berg", ""),
        ] {
            let p = parse_ris_name(ieee);
            assert_eq!(
                (p.family.as_str(), p.given.as_str()),
                (family, given),
                "{ieee}"
            );
        }
        assert_eq!(p.ris_name(), "Smith, John A., Jr.");
        assert_eq!(Person::literal("ACM").ris_name(), "ACM");
    }

    #[test]
    fn writes_bibtex_names() {
        let people = vec![
            parse_ris_name("Erdős, Paul"),
            Person::literal("World Health Organization"),
            parse_ris_name("Har-Peled, Sariel"),
            parse_ris_name("Knuth, Donald E., Jr."),
        ];
        assert_eq!(
            bibtex_name_list(&people),
            "Erd{\\H{o}}s, Paul and {World Health Organization} and Har{-}Peled, Sariel \
             and Knuth, Jr., Donald E."
        );
    }

    #[test]
    fn single_word_and_comma_literals_stay_braced() {
        assert_eq!(Person::literal("NASA").bibtex_name(), "{NASA}");
        assert_eq!(Person::literal("Smith,Inc.").bibtex_name(), "{Smith,Inc.}");
        // Braced, the literal survives a BibTeX reparse as a literal.
        let people = vec![Person::literal("NASA"), parse_ris_name("Doe, Jane")];
        let listed = bibtex_name_list(&people);
        assert_eq!(listed, "{NASA} and Doe, Jane");
        assert_eq!(parse_bibtex_names(&listed)[0], Person::literal("NASA"));
    }
}
