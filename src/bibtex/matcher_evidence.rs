//! Weak-evidence and venue corroboration checks for `Matcher`: generic
//! and common-surname word lists, title/year evidence, and venue
//! agreement. Split from `matcher` along that seam; the `Matcher`
//! methods keep their original paths.

use crate::bibtex::matcher::{Matcher, PreparedEntry, YEAR_RE};
use crate::models::BibEntry;
use crate::resolvers::Candidate;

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

impl Matcher {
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

    pub(crate) fn has_weak_evidence_prepared(
        prepared: &PreparedEntry,
        candidate: &Candidate,
    ) -> bool {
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

    pub(crate) fn year_gap_prepared(
        prepared: &PreparedEntry,
        candidate: &Candidate,
    ) -> Option<i32> {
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
    pub(crate) fn has_clear_venue_mismatch(
        prepared: &PreparedEntry,
        candidate: &Candidate,
    ) -> bool {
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
}
