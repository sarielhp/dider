use crate::models::BibEntry;

#[derive(Clone, Debug, Default)]
pub struct Candidate {
    pub source: String,
    pub title: Option<String>,
    pub authors: Vec<String>,
    pub year: Option<String>,
    pub doi: Option<String>,
    pub url: Option<String>,
    pub pages: Option<String>,
    pub volume: Option<String>,
    pub publisher: Option<String>,
    pub journal: Option<String>,
    pub booktitle: Option<String>,
    pub entry_type: Option<String>,
    pub isbn: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CandidateType {
    Journal,
    Conference,
    Book,
    Arxiv,
    Other,
}

impl CandidateType {
    pub fn suffix(&self) -> &'static str {
        match self {
            CandidateType::Journal => "-journal",
            CandidateType::Conference => "-conf",
            CandidateType::Book => "-book",
            CandidateType::Arxiv => "-arxiv",
            CandidateType::Other => "",
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            CandidateType::Journal => "Journal",
            CandidateType::Conference => "Conference",
            CandidateType::Book => "Book Chapter",
            CandidateType::Arxiv => "Preprint/arXiv",
            CandidateType::Other => "Other",
        }
    }
}

impl Candidate {
    pub fn from_bib_entry(entry: &BibEntry, source: &str) -> Self {
        let f = &entry.fields;
        Self {
            source: source.to_string(),
            title: f.get("title").cloned(),
            authors: f.get("author").map(|a| vec![a.clone()]).unwrap_or_default(),
            year: f.get("year").cloned(),
            doi: f.get("doi").cloned(),
            url: f.get("url").cloned(),
            pages: f.get("pages").cloned(),
            volume: f.get("volume").cloned(),
            publisher: f.get("publisher").cloned(),
            journal: f.get("journal").cloned(),
            booktitle: f.get("booktitle").cloned(),
            entry_type: Some(entry.entry_type.clone()),
            isbn: f.get("isbn").cloned(),
        }
    }

    pub fn synthesize_entry(&self) -> BibEntry {
        let entry_type = self.determine_synthesized_entry_type();
        let mut entry = BibEntry::new("temp", entry_type);
        self.populate_synthesized_fields(&mut entry);
        let gen_key = crate::key_generator::KeyGenerator::generate(&entry);
        if !gen_key.is_empty() {
            entry.key = gen_key;
        }
        entry
    }

    fn determine_synthesized_entry_type(&self) -> &'static str {
        match self.candidate_type() {
            CandidateType::Book => {
                let is_chapter = self.entry_type.as_deref().is_some_and(|et| {
                    let et_l = et.to_lowercase();
                    matches!(
                        et_l.as_str(),
                        "book-chapter"
                            | "inbook"
                            | "incollection"
                            | "parts in books or collections"
                    )
                });
                if is_chapter && self.booktitle.is_some() {
                    "incollection"
                } else {
                    "book"
                }
            }
            CandidateType::Conference => "inproceedings",
            CandidateType::Journal | CandidateType::Arxiv => "article",
            CandidateType::Other => {
                if self.journal.is_some() {
                    "article"
                } else if self.booktitle.is_some() {
                    "inproceedings"
                } else if self.publisher.is_some() {
                    "book"
                } else {
                    "misc"
                }
            }
        }
    }

    fn populate_synthesized_fields(&self, entry: &mut BibEntry) {
        if let Some(t) = &self.title {
            entry.fields.insert("title".to_string(), t.clone());
        }
        if !self.authors.is_empty() {
            entry
                .fields
                .insert("author".to_string(), self.authors.join(" and "));
        }
        if let Some(y) = &self.year {
            entry.fields.insert("year".to_string(), y.clone());
        }
        if let Some(d) = &self.doi {
            entry.fields.insert("doi".to_string(), d.clone());
        }
        if let Some(u) = &self.url {
            entry.fields.insert("url".to_string(), u.clone());
        }
        if let Some(p) = &self.pages {
            entry.fields.insert("pages".to_string(), p.clone());
        }
        if let Some(v) = &self.volume {
            entry.fields.insert("volume".to_string(), v.clone());
        }
        if let Some(publ) = &self.publisher {
            entry.fields.insert("publisher".to_string(), publ.clone());
        }
        if let Some(j) = &self.journal {
            entry.fields.insert("journal".to_string(), j.clone());
        }
        if let Some(b) = &self.booktitle {
            entry.fields.insert("booktitle".to_string(), b.clone());
        }
        if let Some(isbn) = &self.isbn {
            entry.fields.insert("isbn".to_string(), isbn.clone());
        }
        if self.is_arxiv()
            && let Some(aid) = self.extract_arxiv_id()
        {
            entry
                .fields
                .insert("archiveprefix".to_string(), "arXiv".to_string());
            entry.fields.insert("eprint".to_string(), aid);
        }
    }

    pub fn candidate_type(&self) -> CandidateType {
        if self.is_arxiv() {
            return CandidateType::Arxiv;
        }
        if let Some(et) = &self.entry_type {
            let et_lower = et.to_lowercase();
            if matches!(
                et_lower.as_str(),
                "book-chapter"
                    | "inbook"
                    | "incollection"
                    | "book"
                    | "monograph"
                    | "edited-book"
                    | "parts in books or collections"
                    | "books and theses"
            ) {
                return CandidateType::Book;
            }
            if matches!(
                et_lower.as_str(),
                "proceedings-article"
                    | "inproceedings"
                    | "conference"
                    | "proceedings"
                    | "conference and workshop papers"
            ) {
                return CandidateType::Conference;
            }
            if matches!(
                et_lower.as_str(),
                "journal-article" | "article" | "journal articles"
            ) {
                return CandidateType::Journal;
            }
        }
        if let Some(j) = &self.journal {
            let j_lower = j.to_lowercase();
            if j_lower == "corr" || j_lower.contains("arxiv") {
                CandidateType::Arxiv
            } else {
                CandidateType::Journal
            }
        } else if self.booktitle.is_some() {
            CandidateType::Conference
        } else {
            CandidateType::Other
        }
    }

    pub fn is_arxiv(&self) -> bool {
        if let Some(u) = &self.url
            && u.contains("arxiv.org")
        {
            return true;
        }
        if let Some(d) = &self.doi
            && (d.to_lowercase().contains("arxiv") || d.starts_with("10.48550"))
        {
            return true;
        }
        if let Some(j) = &self.journal
            && (j.eq_ignore_ascii_case("corr") || j.to_lowercase().contains("arxiv"))
        {
            return true;
        }
        false
    }

    pub fn extract_arxiv_id(&self) -> Option<String> {
        if let Some(u) = &self.url
            && let Some(id) = crate::pdf_extractor::extract_arxiv_id(u)
        {
            return Some(id);
        }
        if let Some(d) = &self.doi
            && let Some(id) = crate::pdf_extractor::extract_arxiv_id(d)
        {
            return Some(id);
        }
        if let Some(d) = &self.doi
            && let Some(id) = arxiv_id_from_doi(d)
        {
            return Some(id);
        }
        None
    }
}

/// The `10.48550/arXiv.<id>` DOI form (a dot, not the `arXiv:` prefix the
/// text extractor looks for), including old-style IDs (`.../math/0601001`).
fn arxiv_id_from_doi(doi: &str) -> Option<String> {
    const MARKER: &str = "10.48550/arxiv.";
    let bytes = doi.as_bytes();
    if bytes.len() < MARKER.len() {
        return None;
    }
    for start in 0..=bytes.len() - MARKER.len() {
        let matched = doi
            .get(start..start + MARKER.len())
            .is_some_and(|segment| segment.eq_ignore_ascii_case(MARKER));
        if matched {
            let rest = &doi[start + MARKER.len()..];
            let end = rest
                .find(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '.' | '/' | '-' | '+')))
                .unwrap_or(rest.len());
            let id = &rest[..end];
            return (!id.is_empty()).then(|| id.to_string());
        }
    }
    None
}

#[cfg(test)]
#[path = "candidate_tests.rs"]
mod tests;
