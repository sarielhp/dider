use crate::models::{BibDatabase, BibEntry};

use regex::Regex;
use std::sync::LazyLock;

static MATH_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?s)\$\$.*?\$\$|\$[^$]*\$|\\\(.*?\\\)").unwrap());

const STOP_WORDS: &[&str] = &[
    "of",
    "and",
    "for",
    "on",
    "in",
    "to",
    "from",
    "via",
    "the",
    "with",
    "a",
    "an",
    "at",
    "by",
    "or",
    "into",
    "during",
    "including",
    "until",
    "against",
    "among",
    "throughout",
    "despite",
    "towards",
    "upon",
    "concerning",
    "about",
    "like",
    "through",
    "over",
    "before",
    "between",
    "after",
    "since",
    "without",
    "under",
    "within",
    "along",
    "following",
    "across",
    "behind",
    "beyond",
    "plus",
    "except",
    "but",
    "up",
    "out",
    "around",
    "down",
    "off",
    "above",
    "near",
];

pub struct KeyGenerator;

impl KeyGenerator {
    pub fn generate(entry: &BibEntry) -> String {
        Self::generate_with_style(entry, "specs")
    }

    pub fn generate_with_style(entry: &BibEntry, style: &str) -> String {
        let s = style.trim().to_lowercase();
        match s.as_str() {
            "author_year" | "auth_year" | "authoryear" | "author-year" | "harvard" => {
                Self::generate_author_year(entry)
            }
            "alpha" | "amsalpha" | "alphanumeric" => Self::generate_alpha(entry),
            "better_bibtex" | "betterbibtex" | "bbt" | "better-bibtex" => {
                Self::generate_better_bibtex(entry)
            }
            "emacs" | "autokey" | "bibtex_mode" | "bibtex-mode" => Self::generate_emacs(entry),
            "specs" | "dider" | "bibtool" => Self::generate_specs(entry),
            _ => {
                if s.contains('[') && s.contains(']') {
                    Self::generate_from_pattern(entry, style)
                } else {
                    Self::generate_specs(entry)
                }
            }
        }
    }

    pub fn generate_specs(entry: &BibEntry) -> String {
        let authors = Self::generate_authors(entry);
        let title = Self::generate_title(entry);
        let year = Self::generate_year(entry);
        format!("{}-{}-{}", authors, title, year)
    }

    pub fn generate_from_pattern(entry: &BibEntry, pattern: &str) -> String {
        if !pattern.contains('[') {
            return pattern.to_string();
        }
        let (year_2d, year_4d) = Self::extract_years(entry);
        let auth_lower = Self::generate_authors(entry);
        let auth_upper = auth_lower.to_ascii_uppercase();
        let last_names = Self::get_author_last_names(entry);
        let author_raw = last_names
            .first()
            .cloned()
            .unwrap_or_else(|| "key".to_string());
        let author_lower = author_raw.to_lowercase();
        let author_upper = author_lower.to_ascii_uppercase();
        let author_cap = capitalize(&author_raw);
        let title_initials = Self::generate_title(entry);
        let first_word_lower = Self::generate_first_title_word(entry);
        let first_word_cap = capitalize(&first_word_lower);

        Self::expand_pattern(pattern, |token| match token {
            "[auth:lower]" | "[auth]" | "[authors]" => Some(&auth_lower),
            "[auth:upper]" | "[AUTH]" | "[AUTHORS]" => Some(&auth_upper),
            "[author:lower]" | "[author]" => Some(&author_lower),
            "[author:upper]" => Some(&author_upper),
            "[Author]" => Some(&author_cap),
            "[year:4]" | "[year]" => Some(&year_4d),
            "[year:2]" => Some(&year_2d),
            "[title]" => Some(&title_initials),
            "[firstword]" | "[veryshorttitle]" => Some(&first_word_lower),
            "[Firstword]" => Some(&first_word_cap),
            _ => None,
        })
    }

    fn expand_pattern<'a>(pattern: &'a str, resolve: impl Fn(&str) -> Option<&'a str>) -> String {
        let mut out = String::with_capacity(pattern.len() + 32);
        let mut rest = pattern;
        while let Some(start) = rest.find('[') {
            out.push_str(&rest[..start]);
            rest = &rest[start..];
            let Some(end) = rest.find(']') else {
                break;
            };
            let token = &rest[..=end];
            if let Some(val) = resolve(token) {
                out.push_str(val);
            } else {
                out.push_str(token);
            }
            rest = &rest[end + 1..];
        }
        out.push_str(rest);
        out
    }

    pub(crate) fn split_authors(field: &str) -> Vec<&str> {
        let b = field.as_bytes();
        let (mut depth, mut start, mut out) = (0i32, 0usize, Vec::new());
        let mut i = 0usize;
        while i < b.len() {
            match b[i] {
                b'{' => depth += 1,
                b'}' => depth -= 1,
                _ if depth == 0
                    && (b[i] == b'a' || b[i] == b'A')
                    && (i == 0
                        || field[..i].chars().next_back().is_some_and(|c| {
                            c.is_whitespace() || (c == '~' && !field[..i - 1].ends_with('\\'))
                        }))
                    && i + 3 <= b.len()
                    && b[i..i + 3].eq_ignore_ascii_case(b"and")
                    && (i + 3 == b.len()
                        || field[i + 3..]
                            .chars()
                            .next()
                            .is_some_and(|c| c.is_whitespace() || c == '~')) =>
                {
                    out.push(field[start..i].trim());
                    i += 3;
                    start = i;
                    continue;
                }
                _ => {}
            }
            i += 1;
        }
        out.push(field[start..].trim());
        out.into_iter()
            .filter(|s| !s.is_empty())
            .filter(|s| {
                let lower = s.to_ascii_lowercase().replace(['~', '\u{a0}'], " ");
                let raw = lower
                    .trim_matches(|c: char| c == '{' || c == '}' || c == '.' || c.is_whitespace());
                raw != "others" && raw != "et al" && raw != "et al."
            })
            .collect()
    }

    const PARTICLES: &'static [&'static str] = &[
        "van", "von", "de", "der", "del", "della", "da", "di", "du", "la", "le", "ter", "te",
        "den", "des", "al", "el", "bin", "ibn", "san", "santa",
    ];

    fn is_particle(token: &str) -> bool {
        let lower = token.to_lowercase();
        let trimmed = lower.trim_matches(|c: char| !c.is_alphabetic());
        Self::PARTICLES.contains(&trimmed)
    }

    pub(crate) fn take_particle_aware_surname(tokens: &[&str]) -> String {
        if tokens.is_empty() {
            return String::new();
        }
        if tokens.len() == 1 {
            return tokens[0].to_string();
        }

        let has_any_uppercase = tokens.iter().any(|t| {
            let decoded = Self::safe_decode(t);
            decoded
                .chars()
                .map(fold_latin_accent)
                .find(|c| c.is_alphabetic())
                .is_some_and(|c| c.is_uppercase())
        });

        for (i, token) in tokens.iter().enumerate().take(tokens.len() - 1) {
            let is_known = Self::is_particle(token);
            let is_intermediate_lowercase = i > 0 && has_any_uppercase && {
                let decoded = Self::safe_decode(token);
                decoded
                    .chars()
                    .map(fold_latin_accent)
                    .find(|c| c.is_alphabetic())
                    .is_some_and(|c| c.is_lowercase())
            };

            if is_known || is_intermediate_lowercase {
                return tokens[i..].join(" ");
            }
        }

        tokens.last().unwrap_or(&"").to_string()
    }

    fn extract_author_last_name(name: &str) -> String {
        let raw = name.trim();
        if raw.starts_with('{') && raw.ends_with('}') && raw.len() >= 2 {
            let inner = raw[1..raw.len() - 1].trim();
            return Self::clean_name(inner);
        }
        let trimmed = raw.trim_matches(|c| c == '{' || c == '}').trim();
        let last = if let Some((pre_comma, _post_comma)) = trimmed.split_once(',') {
            pre_comma.trim().to_string()
        } else {
            let spaced = unescaped_ties_to_spaces(trimmed);
            let tokens: Vec<&str> = spaced
                .split(char::is_whitespace)
                .filter(|t| !t.is_empty())
                .collect();
            Self::take_particle_aware_surname(&tokens)
        };
        Self::clean_name(&last)
    }

    /// Last names from the first creator field (author, editor,
    /// organization, then key) that yields any name; an empty or
    /// contentless field does not block the fallback chain (SPECS 2.1).
    fn creator_last_names(entry: &BibEntry) -> Vec<String> {
        for field_name in ["author", "editor", "organization", "key"] {
            if let Some(field) = entry.fields.get(field_name) {
                let names: Vec<String> = Self::split_authors(field)
                    .into_iter()
                    .map(Self::extract_author_last_name)
                    .filter(|n| !n.is_empty())
                    .collect();
                if !names.is_empty() {
                    return names;
                }
            }
        }
        Vec::new()
    }

    fn generate_authors(entry: &BibEntry) -> String {
        let names = Self::creator_last_names(entry);
        if !names.is_empty() {
            let mut initials = String::new();
            for name in names.iter().take(5) {
                let clean = Self::extract_author_last_name(name);
                if let Some(c) = clean.chars().next() {
                    initials.push(c.to_ascii_lowercase());
                }
            }
            if !initials.is_empty() {
                return initials;
            }
        }
        "key".to_string()
    }

    fn generate_title(entry: &BibEntry) -> String {
        if let Some(title_field) = entry.fields.get("title") {
            let title_str = title_field.as_str();
            let decoded = Self::safe_decode(title_str);

            let raw_words: Vec<&str> = decoded
                .split(|c: char| {
                    c.is_whitespace()
                        || c == '-'
                        || c == '\u{2010}'
                        || c == '\u{2011}'
                        || c == '\u{2212}'
                        || c == '—'
                        || c == '–'
                })
                .collect();

            let words: Vec<String> = raw_words
                .into_iter()
                .map(|w| {
                    w.chars()
                        .map(fold_latin_accent)
                        .filter(|c| c.is_ascii_alphanumeric())
                        .collect::<String>()
                        .to_lowercase()
                })
                .filter(|clean| !clean.is_empty() && !STOP_WORDS.contains(&clean.as_str()))
                .collect();

            if words.len() == 1 {
                return words[0].chars().take(5).collect();
            }
            if !words.is_empty() {
                return words
                    .iter()
                    .take(5)
                    .filter_map(|w| w.chars().next())
                    .collect();
            }
        }
        "notitle".to_string()
    }

    pub fn extract_years(entry: &BibEntry) -> (String, String) {
        static YEAR_4D: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
            regex::Regex::new(r"(?:^|\D)(1[89][0-9]{2}|20[0-9]{2})(?:\D|$)").unwrap()
        });
        static YEAR_ANY4D: std::sync::LazyLock<regex::Regex> =
            std::sync::LazyLock::new(|| regex::Regex::new(r"(?:^|\D)([0-9]{4})(?:\D|$)").unwrap());
        static YEAR_2D: std::sync::LazyLock<regex::Regex> =
            std::sync::LazyLock::new(|| regex::Regex::new(r"(?:^|\D)([0-9]{2})(?:\D|$)").unwrap());

        for field_name in ["year", "date"] {
            if let Some(val) = entry.fields.get(field_name) {
                let trimmed = val.trim();
                if let Some(cap) = YEAR_4D.captures(trimmed) {
                    let full = cap[1].to_string();
                    let two_d = full[2..4].to_string();
                    return (two_d, full);
                }
                if let Some(cap) = YEAR_ANY4D.captures(trimmed) {
                    let full = cap[1].to_string();
                    return (full[2..4].to_string(), full);
                }
                if let Some(cap) = YEAR_2D.captures(trimmed) {
                    let suffix = cap[1].to_string();
                    let num: u32 = suffix.parse().unwrap_or(0);
                    let cur2 = (jiff::Timestamp::now()
                        .to_zoned(jiff::tz::TimeZone::UTC)
                        .year()
                        % 100) as u32;
                    let century = if num > cur2 + 1 { "19" } else { "20" };
                    return (suffix, format!("{}{:02}", century, num));
                }
            }
        }
        ("00".to_string(), "2000".to_string())
    }

    pub fn generate_year(entry: &BibEntry) -> String {
        Self::extract_years(entry).0
    }

    pub fn generate_full_year(entry: &BibEntry) -> String {
        Self::extract_years(entry).1
    }

    fn clean_name(s: &str) -> String {
        Self::safe_decode(s)
            .chars()
            .map(fold_latin_accent)
            .filter(|c| c.is_ascii_alphabetic())
            .collect()
    }

    /// Removes math and LaTeX markup (shared with the matcher) so that only
    /// the words a reader sees contribute letters to the key.
    fn safe_decode(s: &str) -> String {
        // `\$` is a literal dollar, not a math delimiter: protect it from
        // MATH_RE behind a sentinel and restore it afterwards.
        let protected = s.replace("\\$", "\u{E000}");
        let no_math = MATH_RE.replace_all(&protected, " ");
        crate::matcher::Matcher::strip_latex(&no_math).replace('\u{E000}', "$")
    }

    pub fn get_author_last_names(entry: &BibEntry) -> Vec<String> {
        Self::creator_last_names(entry)
    }

    pub fn generate_first_title_word(entry: &BibEntry) -> String {
        if let Some(title_field) = entry.fields.get("title") {
            let decoded = Self::safe_decode(title_field);
            let words: Vec<&str> = decoded
                .split(|c: char| {
                    c.is_whitespace()
                        || c == '-'
                        || c == '\u{2010}'
                        || c == '\u{2011}'
                        || c == '\u{2212}'
                        || c == '—'
                        || c == '–'
                })
                .collect();
            for word in words {
                let clean: String = word
                    .chars()
                    .map(fold_latin_accent)
                    .filter(|c| c.is_ascii_alphanumeric())
                    .collect::<String>()
                    .to_lowercase();
                if !clean.is_empty() && !STOP_WORDS.contains(&clean.as_str()) {
                    return clean;
                }
            }
        }
        "notitle".to_string()
    }

    fn generate_author_year(entry: &BibEntry) -> String {
        let last_names = Self::get_author_last_names(entry);
        let first_author = last_names
            .first()
            .map_or_else(|| "key".to_string(), |s| s.to_lowercase());
        let year = Self::generate_full_year(entry);
        format!("{}{}", first_author, year)
    }

    fn generate_alpha(entry: &BibEntry) -> String {
        let last_names = Self::get_author_last_names(entry);
        let year_2d = Self::generate_year(entry);
        if last_names.is_empty() {
            return format!("key{}", year_2d);
        }
        if last_names.len() == 1 {
            let name = &last_names[0];
            let prefix: String = name.chars().take(3).collect();
            let cap_prefix = if let Some(first) = prefix.chars().next() {
                let rest: String = prefix
                    .chars()
                    .skip(1)
                    .map(|c| c.to_ascii_lowercase())
                    .collect();
                format!("{}{}", first.to_ascii_uppercase(), rest)
            } else {
                "Key".to_string()
            };
            format!("{}{}", cap_prefix, year_2d)
        } else {
            let mut initials = String::new();
            for name in last_names.iter().take(5) {
                if let Some(c) = name.chars().next() {
                    initials.push(c.to_ascii_uppercase());
                }
            }
            format!("{}{}", initials, year_2d)
        }
    }

    fn generate_better_bibtex(entry: &BibEntry) -> String {
        let last_names = Self::get_author_last_names(entry);
        let first_author = last_names
            .first()
            .map_or_else(|| "key".to_string(), |s| s.to_lowercase());
        let year = Self::generate_full_year(entry);
        let first_word = Self::generate_first_title_word(entry);
        format!("{}{}{}", first_author, year, first_word)
    }

    fn generate_emacs(entry: &BibEntry) -> String {
        let last_names = Self::get_author_last_names(entry);
        let first_author = last_names
            .first()
            .map_or_else(|| "key".to_string(), |s| s.to_lowercase());
        let year = Self::generate_full_year(entry);
        let title_initials = Self::generate_title(entry);
        format!("{}_{}_{}", first_author, year, title_initials)
    }

    pub fn extract_tag_suffix(key: &str) -> Option<&str> {
        let recognized = [
            "-arxiv",
            "-conf",
            "-journal",
            "-book",
            "-old",
            "-draft",
            "-orig",
            "-full",
            "-extended",
        ];
        for tag in recognized {
            if let Some(start) = key.len().checked_sub(tag.len())
                && let Some(suffix) = key.get(start..)
                && suffix.eq_ignore_ascii_case(tag)
            {
                return Some(suffix);
            }
        }
        None
    }

    /// Rewrites every key to `style`. Two passes keep rewriting stable
    /// (SPECS §2.3): an entry whose key already has the form
    /// `base[a-z suffix][tag]` for its own base keeps it, and only the
    /// remaining entries receive fresh keys, skipping the reserved ones. A
    /// second run therefore never swaps keys between entries.
    pub fn rewrite_database(mut bib: BibDatabase, style: &str) -> (BibDatabase, Vec<String>) {
        let mut fix_log = Vec::new();
        let mut mappings = std::collections::HashMap::new();
        let mut new_bib = BibDatabase::new();
        new_bib.macros = bib.macros;
        new_bib.preambles = bib.preambles;
        new_bib.comments = bib.comments;

        let planned: Vec<(BibEntry, String, String)> = bib
            .entries
            .drain(..)
            .map(|entry| {
                let tag = Self::extract_tag_suffix(&entry.key)
                    .map(|t| t.to_lowercase())
                    .unwrap_or_default();
                let base = Self::generate_with_style(&entry, style);
                (entry, base, tag)
            })
            .collect();

        let mut used_keys = std::collections::HashSet::new();
        let reserved: Vec<bool> = planned
            .iter()
            .map(|(entry, base, tag)| {
                Self::key_fits_base(&entry.key, base, tag) && used_keys.insert(entry.key.clone())
            })
            .collect();

        let mut counters: std::collections::HashMap<(String, String), usize> =
            std::collections::HashMap::new();
        for ((mut entry, base, tag), keep) in planned.into_iter().zip(reserved) {
            let old_key = entry.key.clone();
            let new_key = if keep {
                old_key.clone()
            } else {
                Self::allocate_key(&base, &tag, &mut used_keys, &mut counters)
            };

            if !Self::is_valid_citation_key(&new_key) {
                eprintln!(
                    "Warning: generated key '{}' for entry '{}' is not a valid citation key; keeping the original",
                    new_key, old_key
                );
                new_bib.insert(entry);
                continue;
            }

            if old_key != new_key {
                fix_log.push(format!("{} -> {}", old_key, new_key));
                mappings.insert(old_key.clone(), new_key.clone());
                entry.add_former_key(&old_key);
                entry.key = new_key;
            }
            entry.former_keys.retain(|k| k != &entry.key);

            new_bib.insert(entry);
        }

        for entry in &mut new_bib.entries {
            entry.rewrite_references(&mappings);
        }
        (new_bib, fix_log)
    }

    /// True when `key` is `base`, optionally followed by a lowercase collision
    /// suffix, followed by `tag` — i.e. a key this generator could have
    /// produced for the entry.
    fn key_fits_base(key: &str, base: &str, tag: &str) -> bool {
        key.strip_prefix(base)
            .and_then(|rest| rest.strip_suffix(tag))
            .is_some_and(|suffix| suffix.chars().all(|c| c.is_ascii_lowercase()))
    }

    /// Returns `base + tag` when free, otherwise the first `base + suffix +
    /// tag` not yet taken; the chosen key is recorded in `used_keys`.
    fn allocate_key(
        base: &str,
        tag: &str,
        used_keys: &mut std::collections::HashSet<String>,
        counters: &mut std::collections::HashMap<(String, String), usize>,
    ) -> String {
        let plain = format!("{}{}", base, tag);
        if used_keys.insert(plain.clone()) {
            return plain;
        }
        let counter = counters
            .entry((base.to_string(), tag.to_string()))
            .or_insert(0);
        loop {
            let suffix = Self::generate_suffix(*counter);
            *counter += 1;
            let cand = format!("{}{}{}", base, suffix, tag);
            if used_keys.insert(cand.clone()) {
                return cand;
            }
        }
    }

    pub fn generate_suffix(mut idx: usize) -> String {
        let mut suffix = String::new();
        loop {
            let rem = idx % 26;
            suffix.insert(0, (b'a' + rem as u8) as char);
            if idx < 26 {
                break;
            }
            idx = (idx / 26) - 1;
        }
        suffix
    }

    pub fn is_valid_citation_key(key: &str) -> bool {
        !key.is_empty()
            && !key.chars().any(|c| {
                c.is_whitespace()
                    || matches!(
                        c,
                        ',' | '{' | '}' | '%' | '"' | '#' | '\\' | '(' | ')' | '='
                    )
            })
    }
}

fn capitalize(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        None => String::new(),
        Some(f) => f.to_uppercase().collect::<String>() + &chars.as_str().to_lowercase(),
    }
}

/// A tie `~` separates name parts, but `\~` is the tilde accent (`E{\~g}ecio{\~g}lu`).
fn unescaped_ties_to_spaces(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut escaped = false;
    for c in s.chars() {
        out.push(if c == '~' && !escaped { ' ' } else { c });
        escaped = c == '\\' && !escaped;
    }
    out
}

fn fold_latin_accent(c: char) -> char {
    match c {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'ă' | 'ą' | 'ǎ' | 'æ' => 'a',
        'À' | 'Á' | 'Â' | 'Ã' | 'Ä' | 'Å' | 'Ā' | 'Ă' | 'Ą' | 'Ǎ' | 'Æ' => 'A',
        'ç' | 'ć' | 'ĉ' | 'ċ' | 'č' => 'c',
        'Ç' | 'Ć' | 'Ĉ' | 'Ċ' | 'Č' => 'C',
        'ď' | 'đ' => 'd',
        'Ď' | 'Đ' => 'D',
        'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' => 'e',
        'È' | 'É' | 'Ê' | 'Ë' | 'Ē' | 'Ĕ' | 'Ė' | 'Ę' | 'Ě' => 'E',
        'ĝ' | 'ğ' | 'ġ' | 'ģ' => 'g',
        'Ĝ' | 'Ğ' | 'Ġ' | 'Ģ' => 'G',
        'ĥ' | 'ħ' => 'h',
        'Ĥ' | 'Ħ' => 'H',
        'ì' | 'í' | 'î' | 'ï' | 'ĩ' | 'ī' | 'ĭ' | 'į' | 'ǐ' => 'i',
        'Ì' | 'Í' | 'Î' | 'Ï' | 'Ĩ' | 'Ī' | 'Ĭ' | 'Į' | 'Ǐ' => 'I',
        'ĵ' => 'j',
        'Ĵ' => 'J',
        'ķ' => 'k',
        'Ķ' => 'K',
        'ĺ' | 'ļ' | 'ľ' | 'ŀ' | 'ł' => 'l',
        'Ĺ' | 'Ļ' | 'Ľ' | 'Ŀ' | 'Ł' => 'L',
        'ñ' | 'ń' | 'ņ' | 'ň' | 'ŋ' => 'n',
        'Ñ' | 'Ń' | 'Ņ' | 'Ň' | 'Ŋ' => 'N',
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' | 'ŏ' | 'ő' | 'ǒ' | 'œ' => 'o',
        'Ò' | 'Ó' | 'Ô' | 'Õ' | 'Ö' | 'Ø' | 'Ō' | 'Ŏ' | 'Ő' | 'Ǒ' | 'Œ' => 'O',
        'ŕ' | 'ŗ' | 'ř' => 'r',
        'Ŕ' | 'Ŗ' | 'Ř' => 'R',
        'ś' | 'ŝ' | 'ş' | 'š' | 'ș' | 'ß' | 'ſ' => 's',
        'Ś' | 'Ŝ' | 'Ş' | 'Š' | 'Ș' => 'S',
        'ţ' | 'ť' | 'ŧ' | 'ț' => 't',
        'Ţ' | 'Ť' | 'Ŧ' | 'Ț' => 'T',
        'ù' | 'ú' | 'û' | 'ü' | 'ũ' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' | 'ǔ' => 'u',
        'Ù' | 'Ú' | 'Û' | 'Ü' | 'Ũ' | 'Ū' | 'Ŭ' | 'Ů' | 'Ű' | 'Ų' | 'Ǔ' => 'U',
        'ŵ' => 'w',
        'Ŵ' => 'W',
        'ý' | 'ÿ' | 'ŷ' => 'y',
        'Ý' | 'Ÿ' | 'Ŷ' => 'Y',
        'ź' | 'ż' | 'ž' => 'z',
        'Ź' | 'Ż' | 'Ž' => 'Z',
        'ð' => 'd',
        'Ð' => 'D',
        'þ' => 't',
        'Þ' => 'T',
        'ı' => 'i',
        'ẞ' => 'S',
        other if other.is_ascii_alphanumeric() => other,
        _ => ' ',
    }
}

#[cfg(test)]
#[path = "key_generator_styles_tests.rs"]
mod styles_tests;

#[cfg(test)]
#[path = "key_generator_names_tests.rs"]
mod names_tests;

#[cfg(test)]
#[path = "key_generator_titles_tests.rs"]
mod titles_tests;

#[cfg(test)]
#[path = "key_generator_years_tests.rs"]
mod years_tests;

#[cfg(test)]
#[path = "key_generator_collisions_tests.rs"]
mod collisions_tests;
