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

/// Conservative cap for matches whose evidence is weak (generic/short
/// title or a sole very common surname, with no corroborating venue,
/// pages, publisher or ISBN), whose years differ by more than
/// [`MAX_PLAUSIBLE_YEAR_GAP`], or whose venues clearly disagree. The
/// enricher's default acceptance threshold is 0.82, so 0.81 keeps such
/// candidates out of auto-accept while leaving them in the plausible
/// band (default floor 0.72) for the stricter alternative screening in
/// `resolvers::alternatives`. An exact DOI match is exempt: it is an
/// identifier, not title/author evidence.
pub(crate) const BELOW_AUTO_ACCEPT_CAP: f64 = 0.81;

/// Largest year gap the consensus matcher also treats as a different
/// work (`resolvers::consensus::is_candidate_match` uses the same veto).
pub(crate) const MAX_PLAUSIBLE_YEAR_GAP: i32 = 2;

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
        let normalized_title = entry
            .fields
            .get("title")
            .map(|t| Self::fold_text(&Self::normalize_text(&Self::strip_latex(t))));
        let lastnames = entry
            .fields
            .get("author")
            .map(|a| Self::extract_lastnames(a))
            .unwrap_or_default()
            .iter()
            .map(|n| Self::fold_text(n))
            .collect();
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

    #[cfg(test)]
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

        let score = (title_sim * 0.65) + (author_sim * 0.20) + (year_sim * 0.15);
        if Self::has_weak_evidence_prepared(prepared, candidate)
            || Self::year_gap_prepared(prepared, candidate)
                .is_some_and(|gap| gap > MAX_PLAUSIBLE_YEAR_GAP)
            || Self::has_clear_venue_mismatch(prepared, candidate)
        {
            score.min(BELOW_AUTO_ACCEPT_CAP)
        } else {
            score
        }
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
        let Some(norm_e) = prepared.normalized_title.as_ref() else {
            return 0.0;
        };
        let Some(c_title) = candidate.title.as_ref() else {
            return 0.0;
        };

        let norm_c = Self::fold_text(&Self::normalize_text(&Self::strip_latex(c_title)));

        if norm_e.is_empty() || norm_c.is_empty() {
            return 0.0;
        }
        if norm_e == &norm_c {
            return 1.0;
        }

        strsim::jaro_winkler(norm_e, &norm_c)
    }

    pub(crate) fn candidate_lastnames(candidate: &Candidate) -> Vec<String> {
        candidate
            .authors
            .iter()
            .flat_map(|a| Self::extract_lastnames(a))
            .map(|n| Self::fold_text(&n))
            .collect()
    }

    fn compute_author_similarity_prepared(prepared: &PreparedEntry, candidate: &Candidate) -> f64 {
        if !prepared.entry.fields.contains_key("author") {
            return 0.7;
        }
        if candidate.authors.is_empty() {
            return 0.7;
        }

        let cand_lastnames = Self::candidate_lastnames(candidate);
        let matched = prepared
            .lastnames
            .iter()
            .filter(|e| cand_lastnames.contains(e))
            .count();
        if matched > 0 {
            // Proportional, not any-overlap: one shared surname out of
            // several authors on either side is only partial agreement.
            // Full lists that agree (initials vs full names included,
            // since only surnames are compared) still score 1.0.
            let recall = matched as f64 / prepared.lastnames.len() as f64;
            let precision = (matched as f64 / cand_lastnames.len() as f64).min(1.0);
            return 2.0 * recall * precision / (recall + precision);
        }

        if let (Some(first_e), Some(first_c)) = (prepared.lastnames.first(), cand_lastnames.first())
            && strsim::jaro_winkler(first_e, first_c) >= 0.85
        {
            return 0.85;
        }

        0.2
    }

    fn compute_year_similarity_prepared(prepared: &PreparedEntry, candidate: &Candidate) -> f64 {
        let Some(y1) = prepared.parsed_year else {
            return 0.8;
        };
        let Some(c_year_str) = candidate.year.as_ref() else {
            return 0.8;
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

    fn clean_doi_suffix(s: &str) -> String {
        let mut out = s.trim().trim_matches('/').trim().to_string();
        // A DOI value never contains "http" after its prefix, and never
        // ends with "." (sentence punctuation after a DOI/URL).
        if let Some(pos) = out
            .as_bytes()
            .windows(4)
            .position(|w| w.eq_ignore_ascii_case(b"http"))
        {
            out.truncate(pos);
        }
        while out.ends_with(['.', ',', ';', ':', '/']) {
            out.pop();
        }
        out.trim().to_string()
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
                let rest = Self::clean_doi_suffix(&s[prefix.len()..]);
                if !rest.is_empty() && !rest.eq_ignore_ascii_case("index.html") {
                    return Some(rest);
                }
                return None;
            }
        }

        if s.starts_with("10.") && s.contains('/') {
            let cleaned = Self::clean_doi_suffix(s);
            if cleaned.is_empty() {
                None
            } else {
                Some(cleaned)
            }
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
        Self::clean_doi_suffix(stripped)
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

    /// Folds accented letters (`Krivošija`, `Fréchet`) so that spellings
    /// with and without diacritics compare equal.
    pub(crate) fn fold_text(s: &str) -> String {
        s.chars().map(Self::fold_diacritic_to_ascii).collect()
    }

    pub fn fold_diacritic_to_ascii(c: char) -> char {
        match c {
            'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'ă' | 'ą' | 'À' | 'Á' | 'Â' | 'Ã' | 'Ä'
            | 'Å' | 'Ā' | 'Ă' | 'Ą' => 'a',
            'ç' | 'ć' | 'č' | 'ĉ' | 'ċ' | 'Ç' | 'Ć' | 'Č' | 'Ĉ' | 'Ċ' => 'c',
            'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' | 'È' | 'É' | 'Ê' | 'Ë' | 'Ē'
            | 'Ĕ' | 'Ė' | 'Ę' | 'Ě' | 'æ' | 'Æ' | 'œ' | 'Œ' => 'e',
            'ì' | 'í' | 'î' | 'ï' | 'ī' | 'ĭ' | 'į' | 'ı' | 'Ì' | 'Í' | 'Î' | 'Ï' | 'Ī' | 'Ĭ'
            | 'Į' => 'i',
            'ñ' | 'ń' | 'ņ' | 'ň' | 'Ñ' | 'Ń' | 'Ņ' | 'Ň' => 'n',
            'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' | 'ŏ' | 'ő' | 'Ò' | 'Ó' | 'Ô' | 'Õ' | 'Ö'
            | 'Ø' | 'Ō' | 'Ŏ' | 'Ő' => 'o',
            'ù' | 'ú' | 'û' | 'ü' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' | 'Ù' | 'Ú' | 'Û' | 'Ü' | 'Ū'
            | 'Ŭ' | 'Ů' | 'Ű' | 'Ų' => 'u',
            'ý' | 'ÿ' | 'Ý' | 'Ÿ' => 'y',
            'ř' | 'ŕ' | 'ŗ' | 'Ř' | 'Ŕ' | 'Ŗ' => 'r',
            'š' | 'ś' | 'ş' | 'ș' | 'ŝ' | 'Š' | 'Ś' | 'Ş' | 'Ș' | 'Ŝ' | 'ß' => 's',
            'ť' | 'ţ' | 'ț' | 'Ť' | 'Ţ' | 'Ț' => 't',
            'ž' | 'ź' | 'ż' | 'Ž' | 'Ź' | 'Ż' => 'z',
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
#[path = "matcher_tests.rs"]
mod tests;
