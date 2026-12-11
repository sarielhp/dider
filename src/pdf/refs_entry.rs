use crate::models::BibEntry;
use crate::pdf_refs_parser::{ParsedReference, is_publisher_or_city_anchor};
use std::collections::HashSet;

/// Classification of a synthesized fallback entry. Variants are resolved
/// in priority order (thesis beats proceedings, which beats a technical
/// report, which beats a book-like venue), so a single enum replaces the
/// five overlapping bools that used to be threaded through
/// `determine_entry_type`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SynthesizedKind {
    Thesis,
    Proceedings,
    TechReport,
    Book,
    Article,
    Misc,
}

impl SynthesizedKind {
    fn classify(venue: Option<&str>, is_book: bool) -> Self {
        let Some(venue) = venue else {
            // `is_book` cannot be true for a venue-less reference (it is
            // derived from the venue), but keep the old priority mapping
            // for completeness.
            return if is_book { Self::Book } else { Self::Misc };
        };
        let vl = venue.to_lowercase();
        if vl.contains("thesis") || vl.contains("dissertation") {
            Self::Thesis
        } else if vl.contains("proc") || vl.contains("symp") || vl.contains("conf") {
            Self::Proceedings
        } else if vl.contains("tech") || vl.contains("report") || vl.contains("manuscript") {
            Self::TechReport
        } else if vl.contains("arxiv") {
            Self::Misc
        } else if is_book {
            Self::Book
        } else {
            Self::Article
        }
    }

    fn entry_type(self) -> &'static str {
        match self {
            Self::Thesis => "phdthesis",
            Self::Proceedings => "inproceedings",
            Self::TechReport => "techreport",
            Self::Book => "book",
            Self::Article => "article",
            Self::Misc => "misc",
        }
    }

    fn venue_field(self) -> &'static str {
        match self {
            Self::Thesis => "school",
            Self::Proceedings => "booktitle",
            Self::TechReport => "institution",
            Self::Book => "publisher",
            Self::Article => "journal",
            Self::Misc => "howpublished",
        }
    }
}

impl ParsedReference {
    pub fn is_book_like(&self) -> bool {
        if let Some(v) = &self.venue {
            is_publisher_or_city_anchor(v)
        } else {
            false
        }
    }

    pub fn synthesize_entry(&self) -> BibEntry {
        let kind = SynthesizedKind::classify(self.venue.as_deref(), self.is_book_like());
        let entry_type = kind.entry_type();
        let base_key = self.derive_fallback_key();
        let mut entry = BibEntry::new(&base_key, entry_type);

        match &self.title {
            Some(t) if !t.trim().is_empty() => {
                entry.fields.insert("title".to_string(), t.clone());
            }
            _ if !self.raw.trim().is_empty() => {
                entry.fields.insert("title".to_string(), self.raw.clone());
            }
            _ => {}
        }

        if let Some(a) = &self.authors {
            entry.fields.insert("author".to_string(), a.clone());
        }
        if let Some(y) = &self.year {
            entry.fields.insert("year".to_string(), y.clone());
        }
        if let Some(d) = &self.doi {
            entry.fields.insert("doi".to_string(), d.clone());
        }
        if let Some(ar) = &self.arxiv_id {
            entry.fields.insert("eprint".to_string(), ar.clone());
            entry
                .fields
                .insert("archiveprefix".to_string(), "arXiv".to_string());
        }
        if let Some(p) = &self.pages {
            entry.fields.insert("pages".to_string(), p.clone());
        }
        if let Some(v) = &self.volume {
            entry.fields.insert("volume".to_string(), v.clone());
        }
        if let Some(v) = &self.venue {
            entry
                .fields
                .insert(kind.venue_field().to_string(), v.clone());
        }

        entry.fields.insert(
            "dider_note".to_string(),
            format!("Unverified reference: \"{}\"", self.raw),
        );

        entry
    }

    pub fn derive_fallback_key(&self) -> String {
        if let Some(k) = &self.key {
            return k.clone();
        }

        if let Some(auth) = &self.authors {
            let lastnames = crate::matcher::Matcher::extract_lastnames(auth);
            if let Some(last) = lastnames.first() {
                let capitalized = capitalize_first(last);
                if let Some(y) = &self.year {
                    return format!("UNVERIFIED-{}{}", capitalized, y);
                }
                return format!("UNVERIFIED-{}", capitalized);
            }
        }

        if let Some(lbl) = &self.label {
            let clean_lbl: String = lbl.chars().filter(|c| c.is_alphanumeric()).collect();
            if !clean_lbl.is_empty() {
                return format!("UNVERIFIED-Ref{}", clean_lbl);
            }
        }

        "UNVERIFIED-RefUnknown".to_string()
    }
}

pub fn disambiguate_key(base_key: &str, used_keys: &mut HashSet<String>) -> String {
    if !used_keys.contains(base_key) {
        used_keys.insert(base_key.to_string());
        return base_key.to_string();
    }

    let mut suffix_char = b'a';
    while suffix_char <= b'z' {
        let candidate = format!("{}{}", base_key, suffix_char as char);
        if !used_keys.contains(&candidate) {
            used_keys.insert(candidate.clone());
            return candidate;
        }
        suffix_char += 1;
    }

    let mut counter = 1;
    loop {
        let candidate = format!("{}_{}", base_key, counter);
        if !used_keys.contains(&candidate) {
            used_keys.insert(candidate.clone());
            return candidate;
        }
        counter += 1;
    }
}

fn capitalize_first(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        None => String::new(),
        Some(f) => f.to_uppercase().collect::<String>() + chars.as_str(),
    }
}

pub fn is_suspicious_reference(parsed: &ParsedReference) -> bool {
    is_suspicious_title(parsed.title.as_deref())
        || is_suspicious_author(parsed.authors.as_deref())
        || is_suspicious_venue(parsed.venue.as_deref())
}

fn is_suspicious_title(title: Option<&str>) -> bool {
    let t = match title {
        Some(s) => s.trim(),
        None => return true,
    };
    if t.len() < 12 || t.split_whitespace().count() <= 1 {
        return true;
    }
    starts_or_ends_with_ocr_noise(t)
}

fn starts_or_ends_with_ocr_noise(s: &str) -> bool {
    let Some(first) = s.chars().next() else {
        return true;
    };
    let Some(last) = s.chars().last() else {
        return true;
    };
    is_ocr_noise_char(first) || is_ocr_noise_char(last)
}

fn is_ocr_noise_char(c: char) -> bool {
    matches!(
        c,
        '[' | ']'
            | '{'
            | '}'
            | '('
            | ')'
            | '<'
            | '>'
            | '~'
            | '@'
            | '$'
            | '|'
            | '\\'
            | '/'
            | '^'
            | '*'
            | '%'
            | '_'
    )
}

fn is_suspicious_author(author: Option<&str>) -> bool {
    let a = match author {
        Some(s) => s.trim(),
        None => return false,
    };
    if a.contains(':') || a.contains(';') {
        return true;
    }
    if a.len() > 80 && contains_sentence_tokens(a) {
        return true;
    }
    false
}

fn contains_sentence_tokens(s: &str) -> bool {
    let lower = s.to_lowercase();
    let sentence_words = [
        " the ",
        " that ",
        " which ",
        " this ",
        " with ",
        " from ",
        " were ",
        " been ",
        " have ",
        " between ",
        " demonstrated ",
        " observed ",
        " published ",
        " paper ",
        " university ",
        " department ",
    ];
    sentence_words.iter().any(|w| lower.contains(w))
}

fn is_suspicious_venue(venue: Option<&str>) -> bool {
    let v = match venue {
        Some(s) => s.trim(),
        None => return false,
    };
    if v.starts_with(';') || v.starts_with(':') {
        return true;
    }
    let words: Vec<&str> = v.split_whitespace().collect();
    if let Some(first) = words.first() {
        if first.ends_with(';') {
            return true;
        }
        let clean = first.trim_end_matches([';', ',', ':', '.']);
        if clean.len() <= 2
            && clean.chars().all(|c| c.is_ascii_uppercase())
            && clean != "J"
            && words.len() > 1
            && words[1].ends_with(';')
        {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn synthesized_kind_priority_and_mappings() {
        // Thesis wins over proceedings, proceedings over tech report,
        // tech report over book-like, and any remaining venue is an article.
        let cases = [
            (
                Some("Doctoral Dissertation, Yale"),
                false,
                SynthesizedKind::Thesis,
            ),
            (Some("Thesis Proc. Conf."), false, SynthesizedKind::Thesis),
            (
                Some("Symposium on Geometry"),
                false,
                SynthesizedKind::Proceedings,
            ),
            (
                Some("IEEE Conf. Technical Report"),
                false,
                SynthesizedKind::Proceedings,
            ),
            (Some("Technical Report"), false, SynthesizedKind::TechReport),
            (
                Some("Manuscript, Springer"),
                true,
                SynthesizedKind::TechReport,
            ),
            (Some("Oxford University Press"), true, SynthesizedKind::Book),
            (Some("Nature Physics"), false, SynthesizedKind::Article),
            (None, false, SynthesizedKind::Misc),
            (None, true, SynthesizedKind::Book),
        ];
        for (venue, is_book, expected) in cases {
            assert_eq!(
                SynthesizedKind::classify(venue, is_book),
                expected,
                "{venue:?} is_book={is_book}"
            );
        }
        assert_eq!(SynthesizedKind::Thesis.entry_type(), "phdthesis");
        assert_eq!(SynthesizedKind::Proceedings.entry_type(), "inproceedings");
        assert_eq!(SynthesizedKind::TechReport.entry_type(), "techreport");
        assert_eq!(SynthesizedKind::Book.entry_type(), "book");
        assert_eq!(SynthesizedKind::Article.entry_type(), "article");
        assert_eq!(SynthesizedKind::Misc.entry_type(), "misc");
        assert_eq!(SynthesizedKind::Thesis.venue_field(), "school");
        assert_eq!(SynthesizedKind::Proceedings.venue_field(), "booktitle");
        assert_eq!(SynthesizedKind::TechReport.venue_field(), "institution");
        assert_eq!(SynthesizedKind::Book.venue_field(), "publisher");
        assert_eq!(SynthesizedKind::Article.venue_field(), "journal");
        assert_eq!(SynthesizedKind::Misc.venue_field(), "howpublished");
    }

    fn parsed_with_venue(venue: Option<&str>) -> ParsedReference {
        ParsedReference {
            raw: "raw reference".to_string(),
            title: Some("Some Title".to_string()),
            venue: venue.map(str::to_string),
            ..Default::default()
        }
    }

    #[test]
    fn synthesize_entry_uses_kind_for_type_and_venue_field() {
        let cases = [
            ("Doctoral Dissertation", "phdthesis", "school"),
            ("Proc. IEEE Conf.", "inproceedings", "booktitle"),
            ("Technical Report", "techreport", "institution"),
            ("Oxford University Press", "book", "publisher"),
            ("Nature Physics", "article", "journal"),
        ];
        for (venue, entry_type, field) in cases {
            let entry = parsed_with_venue(Some(venue)).synthesize_entry();
            assert_eq!(entry.entry_type, entry_type, "{venue}");
            assert_eq!(
                entry.fields.get(field).map(String::as_str),
                Some(venue),
                "{venue} -> {field}"
            );
        }

        let entry = parsed_with_venue(None).synthesize_entry();
        assert_eq!(entry.entry_type, "misc");
        for field in [
            "school",
            "booktitle",
            "institution",
            "publisher",
            "journal",
            "howpublished",
        ] {
            assert!(!entry.fields.contains_key(field), "{field}");
        }
    }
}
