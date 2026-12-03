use crate::models::BibEntry;
use crate::pdf_refs_parser::{ParsedReference, is_publisher_or_city_anchor};
use std::collections::HashSet;

fn determine_entry_type(
    is_phd: bool,
    is_inproc: bool,
    is_techrep: bool,
    is_book: bool,
    has_venue: bool,
) -> &'static str {
    if is_phd {
        "phdthesis"
    } else if is_inproc {
        "inproceedings"
    } else if is_techrep {
        "techreport"
    } else if is_book {
        "book"
    } else if has_venue {
        "article"
    } else {
        "misc"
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
        let is_phd = self.venue.as_ref().is_some_and(|v| {
            let vl = v.to_lowercase();
            vl.contains("thesis") || vl.contains("dissertation")
        });
        let is_inproc = self.venue.as_ref().is_some_and(|v| {
            let vl = v.to_lowercase();
            vl.contains("proc") || vl.contains("symp") || vl.contains("conf")
        });
        let is_techrep = self.venue.as_ref().is_some_and(|v| {
            let vl = v.to_lowercase();
            vl.contains("tech") || vl.contains("report") || vl.contains("manuscript")
        });
        let is_book = self.is_book_like();

        let entry_type =
            determine_entry_type(is_phd, is_inproc, is_techrep, is_book, self.venue.is_some());
        let base_key = self.derive_fallback_key();
        let mut entry = BibEntry::new(&base_key, entry_type);

        if let Some(t) = &self.title {
            entry.fields.insert("title".to_string(), t.clone());
        } else {
            entry.fields.insert("title".to_string(), self.raw.clone());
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
            let field_name = if is_phd {
                "school"
            } else if is_inproc {
                "booktitle"
            } else if is_techrep {
                "institution"
            } else if entry_type == "book" {
                "publisher"
            } else if entry_type == "article" {
                "journal"
            } else {
                "howpublished"
            };
            entry.fields.insert(field_name.to_string(), v.clone());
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
    let first = match s.chars().next() {
        Some(c) => c,
        None => return true,
    };
    let last = match s.chars().last() {
        Some(c) => c,
        None => return true,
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
