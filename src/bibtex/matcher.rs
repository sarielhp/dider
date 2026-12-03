use crate::models::BibEntry;
use crate::resolvers::Candidate;
use regex::Regex;
use std::sync::LazyLock;

pub static YEAR_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\d{4}").unwrap());
pub static DOI_OK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^10\.\d{4,9}/[-._;()/:A-Za-z0-9<>#\[\]+]+$").unwrap());
static AND_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i) +(?:and|&) +").unwrap());
/// `\url{...}` carries no words a reader would index; drop it whole.
static URL_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\\url\s*\{[^}]*\}").unwrap());
/// `\href{target}{text}` keeps only the visible text.
static HREF_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\\href\s*\{[^}]*\}\s*\{([^}]*)\}").unwrap());
/// Bare font switches such as `{\em Word}`; `\b` keeps `\emph{..}` intact.
static FONT_SWITCH_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\\(?:em|it|bf|sc|sf|tt|rm|sl)\b").unwrap());
/// Symbol accents (`\'e`, `\"{U}`) may be glued to their letter.
static SYMBOL_ACCENT_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"\\['`\^~=\."]\s*\{?([a-zA-Z])\}?"#).unwrap());
/// Letter accents (`\v{s}`, `\H o`) need a brace or space before the letter,
/// otherwise `\underline` would be read as `\u` + `nderline`.
static LETTER_ACCENT_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\\[vcurHk](?:\s+\{?|\{)([a-zA-Z])\}?").unwrap());
static COMMAND_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\\(?:[a-zA-Z]+)\s*\{([^}]*)\}").unwrap());

pub struct PreparedEntry<'a> {
    pub entry: &'a BibEntry,
    pub cleaned_doi: Option<String>,
    pub normalized_title: Option<String>,
    pub lastnames: Vec<String>,
    pub parsed_year: Option<i32>,
}

pub struct Matcher;

impl Matcher {
    pub fn prepare_entry(entry: &BibEntry) -> PreparedEntry<'_> {
        let cleaned_doi = entry.fields.get("doi").map(|d| Self::clean_doi(d));
        let normalized_title = entry.fields.get("title").map(|t| Self::normalize_text(t));
        let lastnames = entry
            .fields
            .get("author")
            .map(|a| Self::extract_lastnames(a))
            .unwrap_or_default();
        let parsed_year = entry
            .fields
            .get("year")
            .and_then(|y| YEAR_RE.find(y))
            .and_then(|m| m.as_str().parse::<i32>().ok());

        PreparedEntry {
            entry,
            cleaned_doi,
            normalized_title,
            lastnames,
            parsed_year,
        }
    }

    #[allow(dead_code)]
    pub fn score(entry: &BibEntry, candidate: &Candidate) -> f64 {
        let prepared = Self::prepare_entry(entry);
        Self::score_prepared(&prepared, candidate)
    }

    pub fn score_prepared(prepared: &PreparedEntry, candidate: &Candidate) -> f64 {
        if let Some(doi_score) = Self::check_doi_prepared(prepared, candidate) {
            return doi_score;
        }

        let title_sim = Self::compute_title_similarity_prepared(prepared, candidate);
        if title_sim < 0.60 {
            return 0.0;
        }

        let author_sim = Self::compute_author_similarity_prepared(prepared, candidate);
        let year_sim = Self::compute_year_similarity_prepared(prepared, candidate);

        (title_sim * 0.65) + (author_sim * 0.20) + (year_sim * 0.15)
    }

    fn check_doi_prepared(prepared: &PreparedEntry, candidate: &Candidate) -> Option<f64> {
        let clean_e = prepared.cleaned_doi.as_ref()?;
        let c_doi = candidate.doi.as_ref()?;

        let clean_c = Self::clean_doi(c_doi);

        if clean_e == &clean_c {
            Some(1.0)
        } else if !clean_e.is_empty()
            && !clean_c.is_empty()
            && !clean_e.contains("arxiv")
            && !clean_c.contains("arxiv")
        {
            Some(0.0)
        } else {
            None
        }
    }

    #[cfg(test)]
    pub fn compute_title_similarity(entry: &BibEntry, candidate: &Candidate) -> f64 {
        let prepared = Self::prepare_entry(entry);
        Self::compute_title_similarity_prepared(&prepared, candidate)
    }

    fn compute_title_similarity_prepared(prepared: &PreparedEntry, candidate: &Candidate) -> f64 {
        let norm_e = match prepared.normalized_title.as_ref() {
            Some(t) => t,
            None => return 0.0,
        };
        let c_title = match candidate.title.as_ref() {
            Some(t) => t,
            None => return 0.0,
        };

        let norm_c = Self::normalize_text(c_title);

        if norm_e.is_empty() || norm_c.is_empty() {
            return 0.0;
        }
        if norm_e == &norm_c {
            return 1.0;
        }

        strsim::jaro_winkler(norm_e, &norm_c)
    }

    fn compute_author_similarity_prepared(prepared: &PreparedEntry, candidate: &Candidate) -> f64 {
        if !prepared.entry.fields.contains_key("author") {
            return 0.7;
        }
        if candidate.authors.is_empty() {
            return 0.7;
        }

        let cand_lastnames: Vec<String> = candidate
            .authors
            .iter()
            .flat_map(|a| Self::extract_lastnames(a))
            .collect();

        if prepared
            .lastnames
            .iter()
            .any(|e| cand_lastnames.contains(e))
        {
            return 1.0;
        }

        if let (Some(first_e), Some(first_c)) = (prepared.lastnames.first(), cand_lastnames.first())
            && strsim::jaro_winkler(first_e, first_c) >= 0.85
        {
            return 0.85;
        }

        0.2
    }

    fn compute_year_similarity_prepared(prepared: &PreparedEntry, candidate: &Candidate) -> f64 {
        let y1 = match prepared.parsed_year {
            Some(y) => y,
            None => return 0.8,
        };
        let c_year_str = match candidate.year.as_ref() {
            Some(y) => y,
            None => return 0.8,
        };

        let y2 = YEAR_RE
            .find(c_year_str)
            .and_then(|m| m.as_str().parse::<i32>().ok());

        match y2 {
            Some(b) => match (y1 - b).abs() {
                0 => 1.0,
                1 => 0.9,
                2 => 0.7,
                3..=5 => 0.4,
                _ => 0.0,
            },
            None => 0.8,
        }
    }

    pub fn is_doi_link(url: &str) -> bool {
        Self::extract_doi_from_url(url).is_some()
    }

    pub fn extract_doi_from_url(url: &str) -> Option<String> {
        let s = url.trim();
        let lower = s.to_lowercase();
        let prefixes = [
            "https://doi.org/",
            "http://doi.org/",
            "https://dx.doi.org/",
            "http://dx.doi.org/",
            "https://www.doi.org/",
            "http://www.doi.org/",
            "doi.org/",
            "dx.doi.org/",
            "doi:",
        ];

        for prefix in prefixes {
            if lower.starts_with(prefix) {
                let rest = s[prefix.len()..].trim().trim_matches('/');
                if !rest.is_empty() && !rest.eq_ignore_ascii_case("index.html") {
                    return Some(rest.to_string());
                }
                return None;
            }
        }

        if s.starts_with("10.") && s.contains('/') {
            Some(s.to_string())
        } else {
            None
        }
    }

    pub fn clean_doi(doi: &str) -> String {
        let s = doi.trim();
        let lower = s.to_lowercase();
        let stripped = lower
            .trim_start_matches("https://doi.org/")
            .trim_start_matches("http://doi.org/")
            .trim_start_matches("https://dx.doi.org/")
            .trim_start_matches("http://dx.doi.org/")
            .trim_start_matches("https://www.doi.org/")
            .trim_start_matches("http://www.doi.org/")
            .trim_start_matches("doi.org/")
            .trim_start_matches("dx.doi.org/")
            .trim_start_matches("doi:");
        stripped.trim().to_string()
    }

    /// Reduces LaTeX markup to the text a reader sees: `\url{..}` vanishes,
    /// `\href{u}{text}` keeps `text`, bare font switches (`\em`, `\bf`, ...)
    /// are dropped, accents collapse to their base letter, `\cmd{arg}` keeps
    /// `arg`, and all braces are removed. Shared by the key generator and the
    /// resolvers so every caller agrees on what a title's words are.
    pub fn strip_latex(s: &str) -> String {
        let no_url = URL_RE.replace_all(s, " ");
        let no_href = HREF_RE.replace_all(&no_url, "$1");
        let no_font = FONT_SWITCH_RE.replace_all(&no_href, "");
        let no_symbol_accents = SYMBOL_ACCENT_RE.replace_all(&no_font, "$1");
        let no_letter_accents = LETTER_ACCENT_RE.replace_all(&no_symbol_accents, "$1");
        let no_commands = COMMAND_RE.replace_all(&no_letter_accents, "$1");
        no_commands.replace(['{', '}'], "")
    }

    pub fn fold_diacritic_to_ascii(c: char) -> char {
        match c {
            'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'ă' | 'ą' | 'À' | 'Á' | 'Â' | 'Ã' | 'Ä'
            | 'Å' | 'Ā' | 'Ă' | 'Ą' => 'a',
            'ç' | 'ć' | 'č' | 'ĉ' | 'ċ' | 'Ç' | 'Ć' | 'Č' | 'Ĉ' | 'Ċ' => 'c',
            'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' | 'È' | 'É' | 'Ê' | 'Ë' | 'Ē'
            | 'Ĕ' | 'Ė' | 'Ę' | 'Ě' => 'e',
            'ì' | 'í' | 'î' | 'ï' | 'ī' | 'ĭ' | 'į' | 'ı' | 'Ì' | 'Í' | 'Î' | 'Ï' | 'Ī' | 'Ĭ'
            | 'Į' => 'i',
            'ñ' | 'ń' | 'ņ' | 'ň' | 'Ñ' | 'Ń' | 'Ņ' | 'Ň' => 'n',
            'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' | 'ŏ' | 'ő' | 'Ò' | 'Ó' | 'Ô' | 'Õ' | 'Ö'
            | 'Ø' | 'Ō' | 'Ŏ' | 'Ő' => 'o',
            'ù' | 'ú' | 'û' | 'ü' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' | 'Ù' | 'Ú' | 'Û' | 'Ü' | 'Ū'
            | 'Ŭ' | 'Ů' | 'Ű' | 'Ų' => 'u',
            'ý' | 'ÿ' | 'Ý' | 'Ÿ' => 'y',
            'ř' | 'ŕ' | 'ŗ' | 'Ř' | 'Ŕ' | 'Ŗ' => 'r',
            'š' | 'ś' | 'ş' | 'ș' | 'ŝ' | 'Š' | 'Ś' | 'Ş' | 'Ș' | 'Ŝ' => 's',
            'ť' | 'ţ' | 'ț' | 'Ť' | 'Ţ' | 'Ț' => 't',
            'ž' | 'ź' | 'ż' | 'Ž' | 'Ź' | 'Ż' => 'z',
            'æ' | 'Æ' | 'œ' | 'Œ' => 'e',
            'ß' => 's',
            other => other.to_ascii_lowercase(),
        }
    }

    pub fn normalize_text(text: &str) -> String {
        let mut out = String::with_capacity(text.len());
        let mut in_whitespace = false;
        for c in text.chars() {
            if c.is_alphanumeric() {
                for lc in c.to_lowercase() {
                    out.push(lc);
                }
                in_whitespace = false;
            } else if !in_whitespace && !out.is_empty() {
                out.push(' ');
                in_whitespace = true;
            }
        }
        if out.ends_with(' ') {
            out.pop();
        }
        out
    }

    pub fn score_similarity(s1: &str, s2: &str) -> f64 {
        let n1 = Self::normalize_text(s1);
        let n2 = Self::normalize_text(s2);
        if n1.is_empty() || n2.is_empty() {
            return 0.0;
        }
        if n1 == n2 {
            return 1.0;
        }
        strsim::jaro_winkler(&n1, &n2)
    }

    pub fn repair_glued_and(text: &str) -> String {
        static GLUED_AND_MID_RE: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"([A-Za-z]+)AND([A-Za-z]+)").unwrap());
        static GLUED_AND_END_RE: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"([A-Za-z]+)AND(\s+|$)").unwrap());
        static AND_INITIAL_RE: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"\bAND\s*([A-Z]\.)").unwrap());

        const EXCLUSIONS: &[&str] = &[
            "l", "r", "st", "br", "h", "b", "isl", "engl", "holl", "dem", "exp", "comm", "underst",
        ];

        static PUNCT_AND_RE: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"([.,;])\s*AND\s*([A-Za-z]+)").unwrap());
        static SPATIAL_AND_RE: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"(?i)\bA\s+N\s+D\b").unwrap());

        let spatial_replaced = SPATIAL_AND_RE.replace_all(text, "AND");
        let punct_replaced = PUNCT_AND_RE.replace_all(&spatial_replaced, "$1 AND $2");

        let mid_replaced =
            GLUED_AND_MID_RE.replace_all(&punct_replaced, |caps: &regex::Captures| {
                let prefix = &caps[1];
                if EXCLUSIONS.contains(&prefix.to_lowercase().as_str()) {
                    caps[0].to_string()
                } else {
                    format!("{} AND {}", prefix, &caps[2])
                }
            });

        let end_replaced = GLUED_AND_END_RE.replace_all(&mid_replaced, |caps: &regex::Captures| {
            let prefix = &caps[1];
            if EXCLUSIONS.contains(&prefix.to_lowercase().as_str()) {
                caps[0].to_string()
            } else {
                format!("{} AND {}", prefix, &caps[2])
            }
        });

        AND_INITIAL_RE
            .replace_all(&end_replaced, "AND $1")
            .to_string()
    }

    pub fn extract_lastnames(authors: &str) -> Vec<String> {
        let stripped = Self::strip_latex(authors);
        let repaired = Self::repair_glued_and(&stripped);
        let parts = AND_RE.split(&repaired);
        parts
            .filter_map(|part| {
                let raw = part.trim();
                if raw.is_empty() {
                    return None;
                }
                // The surname part is before the comma ("Last, First") or the
                // whole name ("First Last"); its last word is the key, so
                // "S. Har-Peled" and "Har-Peled, Sariel" both give "har peled",
                // and "A. van der Stappen" and "van der Stappen, A." both give
                // "stappen". Hyphens become spaces only after the split.
                let surname = raw.split(',').next().unwrap_or(raw);
                // `~` (a tie) separates words too: "U.~Feige".
                let last = surname
                    .split(|c: char| c.is_whitespace() || c == '~')
                    .rfind(|w| !w.is_empty())?;
                let clean = Self::normalize_text(last);
                (!clean.is_empty()).then_some(clean)
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn lastnames_agree_across_name_formats() {
        let both = |a: &str, b: &str| {
            assert_eq!(
                Matcher::extract_lastnames(a),
                Matcher::extract_lastnames(b),
                "{a} / {b}"
            );
        };
        both("S. {Har{-}Peled}", "Har-Peled, Sariel");
        both(
            "Sariel Har-Peled and Jim Ruppert",
            "Har-Peled, S. and Ruppert, J.",
        );
        both("A. F. van der Stappen", "van der Stappen, A. F.");
        both("Peter van {Emde Boas}", "Emde Boas, P. van");
        both("U.~Feige", "U. Feige");
        both("Yong-Yeol~Ahn and Sue Moon", "Y.Y. Ahn and S. Moon");
        assert_eq!(
            Matcher::extract_lastnames("S. Har-Peled"),
            vec!["har peled"]
        );
    }

    #[test]
    fn test_clean_doi() {
        assert_eq!(
            Matcher::clean_doi("https://doi.org/10.1145/299649.299783"),
            "10.1145/299649.299783"
        );
        assert_eq!(
            Matcher::clean_doi("doi:10.1109/dac.1988.14808"),
            "10.1109/dac.1988.14808"
        );
    }

    #[test]
    fn test_is_doi_link_and_extract_doi() {
        assert!(Matcher::is_doi_link(
            "https://doi.org/10.1145/299649.299783"
        ));
        assert!(Matcher::is_doi_link("http://dx.doi.org/10.1000/182"));
        assert!(Matcher::is_doi_link("https://doi.org/10.1234/bad_doi"));
        assert!(Matcher::is_doi_link("doi:10.1000/182"));
        assert!(Matcher::is_doi_link("10.1000/182"));

        assert_eq!(
            Matcher::extract_doi_from_url("https://doi.org/10.1145/299649.299783"),
            Some("10.1145/299649.299783".to_string())
        );
        assert_eq!(
            Matcher::extract_doi_from_url("http://dx.doi.org/10.1000/182"),
            Some("10.1000/182".to_string())
        );
        assert_eq!(
            Matcher::extract_doi_from_url("https://doi.org/10.1007/BFb0023820"),
            Some("10.1007/BFb0023820".to_string())
        );

        assert!(!Matcher::is_doi_link("https://arxiv.org/abs/2104.12345"));
        assert!(!Matcher::is_doi_link("https://example.com/paper.pdf"));
        assert!(!Matcher::is_doi_link("https://doi.org/"));
        assert_eq!(
            Matcher::extract_doi_from_url("https://example.com/foo"),
            None
        );
    }

    #[test]
    fn test_matcher_score() {
        let mut fields = HashMap::new();
        fields.insert(
            "title".to_string(),
            "Theory of Reproducing Kernels".to_string(),
        );
        fields.insert("author".to_string(), "N. Aronszajn".to_string());
        fields.insert("year".to_string(), "1950".to_string());
        let entry = BibEntry {
            key: "Aronszajn1950".to_string(),
            entry_type: "article".to_string(),
            fields,
            former_keys: Vec::new(),
            macro_refs: std::collections::HashMap::new(),
            leading_comments: Vec::new(),
        };

        let candidate = Candidate {
            source: "crossref".to_string(),
            title: Some("Theory of reproducing kernels".to_string()),
            authors: vec!["N Aronszajn".to_string()],
            year: Some("1950".to_string()),
            doi: Some("10.1090/S0002-9947-1950-0051437-7".to_string()),
            ..Default::default()
        };

        let score = Matcher::score(&entry, &candidate);
        assert!(score >= 0.85);
    }

    #[test]
    fn test_matcher_regexes_and_empty_title() {
        // 1. Unicode letters preserved
        let norm = Matcher::normalize_text("École Normale");
        assert!(norm.contains("école"), "Expected accents preserved: {norm}");

        // 2. Empty title similarity scores 0.0
        let mut e1 = BibEntry::new("article", "k1");
        e1.fields.insert("title".to_string(), "!!!".to_string());
        let c1 = Candidate {
            title: Some("???".to_string()),
            ..Default::default()
        };
        assert_eq!(Matcher::compute_title_similarity(&e1, &c1), 0.0);

        // 3. Comma-separated authors & LaTeX accents
        let authors = r"Knuth, Donald E. and Leslie Lamport and Ir{\'e}n{\'e}e-Jules Bienaym{\'e}";
        let lastnames = Matcher::extract_lastnames(authors);
        assert_eq!(lastnames, vec!["knuth", "lamport", "bienayme"]);

        // 4. YEAR_RE matches 4 digits
        assert!(YEAR_RE.is_match("Published in 2021"));
        assert!(!YEAR_RE.is_match("dddd"));
    }

    #[test]
    fn test_strip_latex_handles_urls_font_switches_and_letter_accents() {
        assert_eq!(Matcher::strip_latex(r"\underline{Foo} Bar"), "Foo Bar");
        assert_eq!(
            Matcher::strip_latex(r"\url{http://x.org} Url Title").trim(),
            "Url Title"
        );
        assert_eq!(
            Matcher::strip_latex(r"{\em Emphasized} Title").trim(),
            "Emphasized Title"
        );
        assert_eq!(
            Matcher::strip_latex(r"\href{u}{Linked} Title"),
            "Linked Title"
        );
        assert_eq!(Matcher::strip_latex(r"\emph{Kept} Words"), "Kept Words");
        assert_eq!(
            Matcher::strip_latex(r"Erd{\H o}s and \v{C}apek"),
            "Erdos and Capek"
        );
        assert_eq!(
            Matcher::strip_latex(r#"\"{U}ber {\"O}sterlund"#),
            "Uber Osterlund"
        );
    }

    #[test]
    fn test_matcher_normalize_text_zero_regex_equivalence() {
        assert_eq!(
            Matcher::normalize_text("   -- Hello, World! --   "),
            "hello world"
        );
        assert_eq!(
            Matcher::normalize_text("Hélène & François: L'été (2024)"),
            "hélène françois l été 2024"
        );
        assert_eq!(Matcher::normalize_text("!!!???"), "");
        assert_eq!(Matcher::normalize_text("word"), "word");
    }

    #[test]
    fn test_matcher_prepared_entry_equivalence() {
        let mut fields = HashMap::new();
        fields.insert(
            "title".to_string(),
            "Fast Matrix Multiplication Revisited".to_string(),
        );
        fields.insert("author".to_string(), "V. Williams and R. Xu".to_string());
        fields.insert("year".to_string(), "2023".to_string());
        fields.insert("doi".to_string(), "10.1145/3618260.3649767".to_string());
        let entry = BibEntry {
            key: "Williams2023".to_string(),
            entry_type: "inproceedings".to_string(),
            fields,
            former_keys: Vec::new(),
            macro_refs: std::collections::HashMap::new(),
            leading_comments: Vec::new(),
        };

        let prepared = Matcher::prepare_entry(&entry);

        let cand_exact = Candidate {
            source: "crossref".to_string(),
            title: Some("Fast Matrix Multiplication Revisited".to_string()),
            authors: vec!["Virginia Williams".to_string(), "Renfei Xu".to_string()],
            year: Some("2023".to_string()),
            doi: Some("10.1145/3618260.3649767".to_string()),
            ..Default::default()
        };

        assert_eq!(
            Matcher::score(&entry, &cand_exact),
            Matcher::score_prepared(&prepared, &cand_exact)
        );

        let cand_fuzzy = Candidate {
            source: "dblp".to_string(),
            title: Some("Fast Matrix Multiplication Revisited".to_string()),
            authors: vec!["Virginia Vassilevska Williams".to_string()],
            year: Some("2023".to_string()),
            doi: None,
            ..Default::default()
        };

        let score_orig = Matcher::score(&entry, &cand_fuzzy);
        let score_prep = Matcher::score_prepared(&prepared, &cand_fuzzy);
        assert_eq!(score_orig, score_prep);
        assert!(score_orig > 0.8);
    }

    #[test]
    fn test_matcher_score_similarity() {
        assert_eq!(Matcher::score_similarity("", "foo"), 0.0);
        assert_eq!(
            Matcher::score_similarity(
                "Fast Matrix Multiplication Revisited",
                "fast matrix multiplication revisited"
            ),
            1.0
        );
        let sim = Matcher::score_similarity(
            "Fast Matrix Multiplication Revisited.",
            "Fast Matrix Multiplication Revisited",
        );
        assert!(sim > 0.99);
    }

    #[test]
    fn test_repair_glued_and_in_authors() {
        assert_eq!(
            Matcher::repair_glued_and("PREPARATAAND S.J. HONG"),
            "PREPARATA AND S.J. HONG"
        );
        assert_eq!(
            Matcher::repair_glued_and("BENTLEYAND M.I. SHAMOS"),
            "BENTLEY AND M.I. SHAMOS"
        );
        assert_eq!(
            Matcher::repair_glued_and("SHAMOSAND D. HOEY"),
            "SHAMOS AND D. HOEY"
        );
        assert_eq!(
            Matcher::repair_glued_and("ANDJ.L. BENTLEY"),
            "AND J.L. BENTLEY"
        );
        assert_eq!(Matcher::repair_glued_and("HOLLAND, 1980"), "HOLLAND, 1980");

        let lasts = Matcher::extract_lastnames("PREPARATAAND S.J. HONG");
        assert_eq!(lasts, vec!["preparata", "hong"]);
    }
}
