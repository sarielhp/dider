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

/// Title words carrying no identifying content on their own: a title made
/// only of these (or a single word at all) matches unrelated papers.
const GENERIC_TITLE_WORDS: &[&str] = &[
    "test",
    "title",
    "words",
    "word",
    "introduction",
    "preface",
    "editorial",
    "untitled",
    "foreword",
    "abstract",
    "conclusion",
    "conclusions",
    "overview",
    "summary",
    "announcement",
    "commentary",
    "remark",
    "remarks",
    "note",
    "notes",
    "unknown",
    "miscellaneous",
    "misc",
    "example",
    "sample",
    "dummy",
    "placeholder",
    "lorem",
    "ipsum",
    "paper",
    "article",
    "study",
    "report",
    "review",
    "results",
    "research",
    "general",
    "no",
    "none",
];

/// Surnames borne by very large numbers of authors (plus the canonical
/// placeholder "Doe"): a sole-author overlap on one of these is weak
/// evidence that two records are the same work.
const COMMON_SURNAMES: &[&str] = &[
    "doe",
    "smith",
    "johnson",
    "williams",
    "brown",
    "jones",
    "garcia",
    "miller",
    "davis",
    "rodriguez",
    "martinez",
    "hernandez",
    "lopez",
    "gonzalez",
    "wilson",
    "anderson",
    "thomas",
    "taylor",
    "moore",
    "jackson",
    "martin",
    "lee",
    "perez",
    "thompson",
    "white",
    "harris",
    "sanchez",
    "clark",
    "ramirez",
    "lewis",
    "robinson",
    "walker",
    "young",
    "allen",
    "king",
    "wright",
    "scott",
    "torres",
    "nguyen",
    "hill",
    "flores",
    "green",
    "adams",
    "nelson",
    "baker",
    "hall",
    "rivera",
    "campbell",
    "mitchell",
    "carter",
    "roberts",
    "wang",
    "li",
    "zhang",
    "liu",
    "chen",
    "yang",
    "huang",
    "zhou",
    "wu",
    "xu",
    "sun",
    "hu",
    "zhu",
    "gao",
    "lin",
    "he",
    "guo",
    "ma",
    "luo",
    "kim",
    "park",
    "choi",
    "khan",
    "patel",
    "singh",
    "kumar",
    "sharma",
    "ali",
    "ahmed",
    "mohammed",
    "hossain",
    "rahman",
    "sato",
    "suzuki",
    "takahashi",
    "tanaka",
    "watanabe",
    "yamamoto",
    "nakamura",
    "kobayashi",
];

/// Venue/publisher words so generic that sharing one ("Journal",
/// "Transactions", ...) is no evidence two venues are the same.
const GENERIC_VENUE_WORDS: &[&str] = &[
    "the",
    "of",
    "and",
    "for",
    "journal",
    "transactions",
    "proceedings",
    "review",
    "letters",
    "bulletin",
    "quarterly",
    "annual",
    "magazine",
    "series",
    "international",
    "research",
    "science",
    "sciences",
    "studies",
    "advances",
    "reports",
    "news",
    "communications",
    "press",
    "publishing",
    "publisher",
];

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

    fn candidate_lastnames(candidate: &Candidate) -> Vec<String> {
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

    /// Whether a title carries too little identifying content to
    /// distinguish works on its own: a single word, or only generic
    /// words ("Test Title Words", "Introduction", "Untitled").
    pub(crate) fn title_evidence_is_weak(title: &str) -> bool {
        let normalized = Self::normalize_text(&Self::strip_latex(title));
        Self::normalized_title_is_weak(&normalized)
    }

    fn normalized_title_is_weak(normalized: &str) -> bool {
        let tokens: Vec<&str> = normalized.split_whitespace().collect();
        tokens.len() == 1
            || (!tokens.is_empty() && tokens.iter().all(|t| GENERIC_TITLE_WORDS.contains(t)))
    }

    /// Whether an entry/candidate pair rests only on weak evidence: a
    /// weak title or a sole very common surname, with no corroborating
    /// venue, pages, publisher or ISBN agreement.
    pub(crate) fn has_weak_evidence(entry: &BibEntry, candidate: &Candidate) -> bool {
        let prepared = Self::prepare_entry(entry);
        Self::has_weak_evidence_prepared(&prepared, candidate)
    }

    fn has_weak_evidence_prepared(prepared: &PreparedEntry, candidate: &Candidate) -> bool {
        if Self::has_corroboration(prepared, candidate) {
            return false;
        }
        let weak_title = prepared
            .normalized_title
            .as_deref()
            .is_some_and(Self::normalized_title_is_weak);
        weak_title || Self::sole_common_surname_overlap(prepared, candidate)
    }

    fn surname_is_common(surname: &str) -> bool {
        surname
            .split_whitespace()
            .last()
            .is_some_and(|last| COMMON_SURNAMES.contains(&last))
    }

    fn sole_common_surname_overlap(prepared: &PreparedEntry, candidate: &Candidate) -> bool {
        let cand_lastnames = Self::candidate_lastnames(candidate);
        if prepared.lastnames.len() != 1 || cand_lastnames.len() != 1 {
            return false;
        }
        let entry_name = &prepared.lastnames[0];
        let cand_name = &cand_lastnames[0];
        Self::surname_is_common(entry_name)
            && (entry_name == cand_name || strsim::jaro_winkler(entry_name, cand_name) >= 0.85)
    }

    /// Absolute year gap when both sides state a year.
    pub(crate) fn entry_year_gap(entry: &BibEntry, candidate: &Candidate) -> Option<i32> {
        let prepared = Self::prepare_entry(entry);
        Self::year_gap_prepared(&prepared, candidate)
    }

    fn year_gap_prepared(prepared: &PreparedEntry, candidate: &Candidate) -> Option<i32> {
        let y1 = prepared.parsed_year?;
        let y2 = candidate
            .year
            .as_deref()
            .and_then(|y| YEAR_RE.find(y))
            .and_then(|m| m.as_str().parse::<i32>().ok())?;
        Some((y1 - y2).abs())
    }

    fn normalized_field(entry_value: Option<&String>, cand_value: Option<&String>) -> bool {
        match (entry_value, cand_value) {
            (Some(a), Some(b)) => {
                let (na, nb) = (Self::normalize_text(a), Self::normalize_text(b));
                !na.is_empty() && na == nb
            }
            _ => false,
        }
    }

    fn entry_venue_values(prepared: &PreparedEntry) -> Vec<String> {
        ["journal", "booktitle"]
            .iter()
            .filter(|field| !prepared.entry.is_macro_reference(field))
            .filter_map(|field| prepared.entry.fields.get(*field))
            .cloned()
            .collect()
    }

    fn candidate_venue_values(candidate: &Candidate) -> Vec<String> {
        [candidate.journal.as_ref(), candidate.booktitle.as_ref()]
            .into_iter()
            .flatten()
            .cloned()
            .collect()
    }

    fn venue_tokens(text: &str, exclude_generic: bool) -> Vec<String> {
        Self::normalize_text(&Self::strip_latex(text))
            .split_whitespace()
            .filter(|t| {
                t.len() >= 3
                    && (!exclude_generic || !GENERIC_VENUE_WORDS.contains(t))
                    && !matches!(*t, "the" | "and" | "for" | "de" | "der" | "van" | "von")
            })
            .map(str::to_string)
            .collect()
    }

    fn tokens_overlap(left: &[String], right: &[String]) -> bool {
        // Prefix allowance covers venue abbreviations ("Comput." for
        // "Computer"); a shared generic word alone never reaches here
        // because corroboration compares substantive tokens only.
        left.iter().any(|x| {
            right.iter().any(|y| {
                x == y
                    || (x.len() >= 4
                        && y.len() >= 4
                        && (x.starts_with(y.as_str()) || y.starts_with(x.as_str())))
            })
        })
    }

    fn substantive_venues_overlap(prepared: &PreparedEntry, candidate: &Candidate) -> bool {
        let entry_tokens: Vec<String> = Self::entry_venue_values(prepared)
            .iter()
            .flat_map(|v| Self::venue_tokens(v, true))
            .collect();
        let cand_tokens: Vec<String> = Self::candidate_venue_values(candidate)
            .iter()
            .flat_map(|v| Self::venue_tokens(v, true))
            .collect();
        Self::tokens_overlap(&entry_tokens, &cand_tokens)
    }

    fn publisher_matches(prepared: &PreparedEntry, candidate: &Candidate) -> bool {
        let (Some(own), Some(theirs)) = (
            prepared.entry.fields.get("publisher"),
            candidate.publisher.as_ref(),
        ) else {
            return false;
        };
        Self::tokens_overlap(
            &Self::venue_tokens(own, true),
            &Self::venue_tokens(theirs, true),
        )
    }

    /// Agreement beyond title/author/year that can rescue weak evidence.
    fn has_corroboration(prepared: &PreparedEntry, candidate: &Candidate) -> bool {
        Self::normalized_field(prepared.entry.fields.get("pages"), candidate.pages.as_ref())
            || Self::normalized_field(prepared.entry.fields.get("isbn"), candidate.isbn.as_ref())
            || Self::substantive_venues_overlap(prepared, candidate)
            || Self::publisher_matches(prepared, candidate)
    }

    /// Entry/candidate form of [`Self::has_clear_venue_mismatch`], for
    /// the alternatives screening which works from the raw entry.
    pub(crate) fn venue_mismatches(entry: &BibEntry, candidate: &Candidate) -> bool {
        let prepared = Self::prepare_entry(entry);
        Self::has_clear_venue_mismatch(&prepared, candidate)
    }

    /// One venue abbreviates the other as an acronym token ("LNCS" for
    /// "Lecture Notes in Computer Science", "JACM" for "Journal of the
    /// ACM"): the acronym's letters appear in order in the full name.
    fn venue_acronym_matches(abbreviated: &str, full: &str) -> bool {
        let Some(acronym) = abbreviated
            .split(|c: char| !c.is_alphanumeric())
            .filter(|t| t.len() >= 2 && t.chars().all(|c| c.is_ascii_uppercase()))
            .max_by_key(|t| t.len())
        else {
            return false;
        };
        let letters: String = Self::normalize_text(&Self::strip_latex(full))
            .chars()
            .filter(|c| c.is_alphanumeric())
            .collect();
        let mut remaining = letters.chars();
        acronym
            .to_lowercase()
            .chars()
            .all(|n| remaining.by_ref().any(|c| c == n))
    }

    /// Both sides name venues, no venue token agrees (abbreviations
    /// allowed), no pair of venue strings is textually close, and the
    /// pages do not agree either: a clear venue mismatch. A macro venue
    /// on the entry side is unresolved text, never a mismatch.
    fn has_clear_venue_mismatch(prepared: &PreparedEntry, candidate: &Candidate) -> bool {
        let entry_venues = Self::entry_venue_values(prepared);
        let cand_venues = Self::candidate_venue_values(candidate);
        if entry_venues.is_empty() || cand_venues.is_empty() {
            return false;
        }
        if Self::normalized_field(prepared.entry.fields.get("pages"), candidate.pages.as_ref()) {
            return false;
        }
        let entry_tokens: Vec<String> = entry_venues
            .iter()
            .flat_map(|v| Self::venue_tokens(v, false))
            .collect();
        let cand_tokens: Vec<String> = cand_venues
            .iter()
            .flat_map(|v| Self::venue_tokens(v, false))
            .collect();
        if Self::tokens_overlap(&entry_tokens, &cand_tokens) {
            return false;
        }
        if entry_venues.iter().any(|e| {
            cand_venues
                .iter()
                .any(|c| Self::venue_acronym_matches(e, c) || Self::venue_acronym_matches(c, e))
        }) {
            return false;
        }
        !entry_venues.iter().any(|e| {
            cand_venues
                .iter()
                .any(|c| Self::score_similarity(e, c) >= 0.60)
        })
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

    /// Folds accented letters (`Krivošija`, `Fréchet`) so that spellings
    /// with and without diacritics compare equal.
    fn fold_text(s: &str) -> String {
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
