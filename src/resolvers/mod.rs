pub mod alternatives;
mod author_names;
pub mod consensus;
pub mod crossref_updates;
pub mod dblp_local;
pub mod doi_cache;
pub mod downloader;
pub mod enricher;
pub mod gallica;
pub mod importer;
pub mod md5;
pub mod openalex;
pub mod openlibrary;
pub mod semanticscholar;
pub mod shortcut_registry;
pub(crate) mod tier1;
pub mod web_search;
pub mod wikipedia;
pub mod zbmath;

// Re-exports for resolvers domain
pub use consensus::{
    apply_consensus_fixes, audit_title_similarity, check_author_mismatch, verify_by_consensus,
};
pub use downloader::Downloader;
pub use enricher::Enricher;
pub use gallica::GallicaResolver;
pub use importer::Importer;
pub use openalex::OpenAlexResolver;
pub use openlibrary::OpenLibraryResolver;
pub use semanticscholar::SemanticScholarResolver;
pub use shortcut_registry::ShortcutRegistry;
pub use web_search::WebSearchResolver;
pub use wikipedia::WikipediaResolver;
pub use zbmath::ZbMathResolver;

use crate::models::BibEntry;
use reqwest::Client;
use serde_json::Value;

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
        None
    }
}

pub fn url_encode(s: &str) -> String {
    let mut encoded = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.' || b == b'~' {
            encoded.push(b as char);
        } else {
            encoded.push_str(&format!("%{:02X}", b));
        }
    }
    encoded
}

pub fn strip_html_tags(s: &str) -> String {
    let unescaped = s
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&#39;", "'");
    let mut result = String::with_capacity(unescaped.len());
    let mut in_tag = false;
    for c in unescaped.chars() {
        if c == '<' {
            in_tag = true;
        } else if c == '>' {
            in_tag = false;
        } else if !in_tag {
            result.push(c);
        }
    }
    let replaced = result.replace("&amp;", "\\&");
    clean_latex_ampersands(&replaced).trim().to_string()
}

pub fn clean_latex_ampersands(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 4);
    let chars: Vec<char> = s.chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        if c == '&' && (i == 0 || chars[i - 1] != '\\') {
            out.push_str("\\&");
        } else {
            out.push(c);
        }
    }
    out
}

pub struct CrossrefResolver;

impl CrossrefResolver {
    pub async fn resolve(client: &Client, entry: &BibEntry) -> Vec<Candidate> {
        if let Some(doi) = entry.fields.get("doi")
            && let Some(cand) = Self::resolve_by_doi(client, doi).await
        {
            return vec![cand];
        }
        if let Some(title) = entry.fields.get("title") {
            let author = entry.fields.get("author").map(|s| s.as_str());
            return Self::resolve_by_query(client, title, author).await;
        }
        Vec::new()
    }

    /// Shares the memoized works record with the audit retraction check.
    pub async fn resolve_by_doi(client: &Client, doi: &str) -> Option<Candidate> {
        match crossref_updates::CrossrefWorks::global()
            .lookup(client, doi)
            .await
        {
            crossref_updates::WorkLookup::Found(message) => Self::build_candidate(&message),
            _ => None,
        }
    }

    pub async fn resolve_by_query(
        client: &Client,
        title: &str,
        author: Option<&str>,
    ) -> Vec<Candidate> {
        let mut url = format!(
            "https://api.crossref.org/works?query.title={}&rows=6",
            url_encode(title)
        );
        if let Some(a) = author {
            url.push_str(&format!("&query.author={}", url_encode(a)));
        }
        let bytes = match crate::transport::cached_get(client, &url, "crossref").await {
            Ok(Some(b)) => b,
            _ => return Vec::new(),
        };
        let body: Value = match serde_json::from_slice(&bytes) {
            Ok(v) => v,
            Err(_) => return Vec::new(),
        };
        let items = match body.pointer("/message/items").and_then(|v| v.as_array()) {
            Some(it) => it,
            None => return Vec::new(),
        };
        let works = crossref_updates::CrossrefWorks::global();
        for item in items {
            works.remember(item).await;
        }
        items.iter().filter_map(Self::build_candidate).collect()
    }

    fn build_candidate(item: &Value) -> Option<Candidate> {
        let raw_title = item.get("title")?.as_array()?.first()?.as_str()?;
        let title = strip_html_tags(raw_title);
        let raw_type = item.get("type").and_then(|v| v.as_str());
        let is_journal = raw_type == Some("journal-article");
        let container = item
            .get("container-title")
            .and_then(|v| v.as_array())
            .and_then(|a| a.first())
            .and_then(|v| v.as_str())
            .map(strip_html_tags);

        let doi = item
            .get("DOI")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());
        let url = item
            .get("URL")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
            .or_else(|| doi.as_ref().map(|d| format!("https://doi.org/{}", d)));

        Some(Candidate {
            source: "crossref".to_string(),
            title: Some(title),
            authors: Self::extract_authors(item.get("author")),
            year: Self::extract_year(item),
            doi,
            url,
            journal: if is_journal { container.clone() } else { None },
            booktitle: if !is_journal { container } else { None },
            volume: item
                .get("volume")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string()),
            pages: item
                .get("page")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string()),
            publisher: item
                .get("publisher")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string()),
            entry_type: raw_type.map(|s| s.to_string()),
            isbn: item.get("ISBN").and_then(|v| {
                v.as_str().map(|s| s.to_string()).or_else(|| {
                    v.as_array()
                        .and_then(|a| a.first())
                        .and_then(|s| s.as_str())
                        .map(|s| s.to_string())
                })
            }),
        })
    }

    fn extract_authors(val: Option<&Value>) -> Vec<String> {
        let arr = match val.and_then(|v| v.as_array()) {
            Some(a) => a,
            None => return Vec::new(),
        };
        arr.iter()
            .filter_map(|author| {
                let family = author.get("family")?.as_str()?;
                let given = author.get("given").and_then(|v| v.as_str());
                match given {
                    Some(g) => Some(format!("{} {}", g, family)),
                    None => Some(family.to_string()),
                }
            })
            .collect()
    }

    fn extract_year(item: &Value) -> Option<String> {
        for path in &[
            "/published-print/date-parts/0/0",
            "/issued/date-parts/0/0",
            "/published-online/date-parts/0/0",
        ] {
            if let Some(y) = item.pointer(path)
                && let Some(n) = y.as_i64()
            {
                return Some(n.to_string());
            }
        }
        None
    }
}

#[allow(dead_code)]
pub fn is_dblp_circuit_open() -> bool {
    crate::transport::global_registry().is_open(crate::transport::Upstream::Dblp)
}

#[allow(dead_code)]
pub fn record_dblp_success() {
    crate::transport::global_registry().record_success(crate::transport::Upstream::Dblp);
}

#[allow(dead_code)]
pub fn record_dblp_failure() {
    crate::transport::global_registry().record_failure(crate::transport::Upstream::Dblp);
}

#[cfg(test)]
pub fn reset_dblp_circuit_breaker() {
    crate::transport::global_registry().reset(crate::transport::Upstream::Dblp);
}

pub struct DblpResolver;

impl DblpResolver {
    pub async fn resolve(client: &Client, entry: &BibEntry) -> Vec<Candidate> {
        let title = match entry.fields.get("title") {
            Some(t) => t,
            None => return Vec::new(),
        };

        let local_matches = Self::resolve_local(entry, title).await;
        if !local_matches.is_empty() {
            return local_matches;
        }

        let query = match entry.fields.get("author") {
            Some(authors) => {
                let first_last = crate::matcher::Matcher::extract_lastnames(authors)
                    .into_iter()
                    .next()
                    .unwrap_or_default();
                format!("{} {}", first_last, title)
            }
            None => title.clone(),
        };

        let url = format!(
            "https://dblp.org/search/publ/api?format=json&h=10&q={}",
            url_encode(&query)
        );
        Self::resolve_publ_url(client, &url).await
    }

    /// Queries the local DBLP database on the blocking pool: the SQLite query
    /// is synchronous and would otherwise stall the Tier 1 providers that run
    /// concurrently with it on the same task.
    async fn resolve_local(entry: &BibEntry, title: &str) -> Vec<Candidate> {
        if crate::config::is_nocfg() {
            return Vec::new();
        }
        let db_path = crate::dblp_local::dblp_db_path();
        let title = title.to_string();
        let author = entry.fields.get("author").cloned();
        tokio::task::spawn_blocking(move || {
            crate::dblp_local::query_local_dblp(&db_path, &title, author.as_deref(), 10)
                .unwrap_or_default()
        })
        .await
        .unwrap_or_default()
    }

    pub async fn resolve_publ_url(client: &Client, url: &str) -> Vec<Candidate> {
        let bytes = match crate::transport::cached_get(client, url, "dblp").await {
            Ok(Some(b)) => b,
            _ => return Vec::new(),
        };

        let body: Value = match serde_json::from_slice(&bytes) {
            Ok(v) => v,
            Err(_) => return Vec::new(),
        };

        let hits = match body.pointer("/result/hits/hit") {
            Some(Value::Array(a)) => a.clone(),
            Some(obj @ Value::Object(_)) => vec![obj.clone()],
            _ => return Vec::new(),
        };

        hits.iter()
            .filter_map(|hit| hit.get("info").and_then(Self::build_candidate))
            .collect()
    }

    fn build_candidate(info: &Value) -> Option<Candidate> {
        let raw_title = info.get("title")?.as_str()?;
        let title = raw_title.trim_end_matches(".").trim().to_string();
        let raw_type = info.get("type").and_then(|v| v.as_str());
        let is_journal = raw_type == Some("Journal Articles");
        let is_book = raw_type == Some("Books and Theses");
        let venue = info
            .get("venue")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());

        let dblp_url = info
            .get("url")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());
        let ee_url = info
            .get("ee")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());

        let mut doi = info
            .get("doi")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());
        if doi.is_none()
            && let Some(ee) = ee_url.as_deref()
            && let Some(extracted) = crate::pdf_extractor::extract_doi(ee)
        {
            doi = Some(extracted);
        }

        let publisher = info
            .get("publisher")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());
        let isbn = Self::extract_isbn(info);

        Some(Candidate {
            source: "dblp".to_string(),
            title: Some(title),
            authors: Self::extract_authors(info.pointer("/authors/author")),
            year: info
                .get("year")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string()),
            doi,
            url: dblp_url.or(ee_url),
            journal: if is_journal { venue.clone() } else { None },
            booktitle: if !is_journal && !is_book { venue } else { None },
            volume: info
                .get("volume")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string()),
            pages: info
                .get("pages")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string()),
            publisher,
            isbn,
            entry_type: raw_type.map(|s| s.to_string()),
        })
    }

    fn extract_isbn(info: &Value) -> Option<String> {
        if let Some(isbn) = info.get("isbn") {
            if let Some(s) = isbn.as_str() {
                return Some(s.to_string());
            }
            if let Some(arr) = isbn.as_array()
                && let Some(s) = arr.first().and_then(|v| v.as_str())
            {
                return Some(s.to_string());
            }
        }
        if let Some(isbns) = info.pointer("/isbns/isbn") {
            if let Some(s) = isbns.as_str() {
                return Some(s.to_string());
            }
            if let Some(arr) = isbns.as_array()
                && let Some(s) = arr.first().and_then(|v| v.as_str())
            {
                return Some(s.to_string());
            }
        }
        None
    }

    fn extract_authors(val: Option<&Value>) -> Vec<String> {
        let items: Vec<&Value> = match val {
            Some(Value::Array(a)) => a.iter().collect(),
            Some(obj) => vec![obj],
            None => return Vec::new(),
        };

        items
            .into_iter()
            .filter_map(|item| {
                let name = match item {
                    Value::String(s) => s.as_str(),
                    Value::Object(map) => map.get("text")?.as_str()?,
                    _ => return None,
                };
                let parts: Vec<&str> = name.split_whitespace().collect();
                if let Some(last) = parts.last()
                    && last.len() == 4
                    && last.chars().all(|c| c.is_ascii_digit())
                {
                    return Some(parts[..parts.len() - 1].join(" "));
                }
                Some(name.to_string())
            })
            .collect()
    }
}

pub struct ArxivResolver;

impl ArxivResolver {
    pub async fn resolve(client: &Client, entry: &BibEntry) -> Vec<Candidate> {
        let arxiv_id = entry
            .fields
            .get("eprint")
            .cloned()
            .or_else(|| {
                entry
                    .fields
                    .get("url")
                    .and_then(|u| crate::pdf_extractor::extract_arxiv_id(u))
            })
            .or_else(|| {
                entry
                    .fields
                    .get("doi")
                    .and_then(|d| crate::pdf_extractor::extract_arxiv_id(d))
            });

        if let Some(id) = arxiv_id
            && let Some(cand) = Self::resolve_by_id(client, &id).await
        {
            return vec![cand];
        }
        Vec::new()
    }

    pub async fn resolve_by_id(client: &Client, id: &str) -> Option<Candidate> {
        let url = format!("https://export.arxiv.org/api/query?id_list={}", id);
        let bytes = match crate::transport::cached_get(client, &url, "arxiv").await {
            Ok(Some(b)) => b,
            _ => return None,
        };
        let body = std::str::from_utf8(&bytes).ok()?;
        let entry = crate::fetcher::parse_arxiv_response(id, body).ok()??;
        Some(Candidate::from_bib_entry(&entry, "arxiv"))
    }
}

pub fn is_formula_only(s: &str) -> bool {
    let trimmed = s.trim();
    if trimmed.is_empty() {
        return true;
    }

    let math_tokens = [
        "\\sum",
        "\\int",
        "\\prod",
        "\\frac",
        "\\partial",
        "\\sqrt",
        "\\alpha",
        "\\beta",
        "\\gamma",
        "\\lambda",
        "\\sigma",
        "\\epsilon",
        "\\infty",
        "\\approx",
        "\\neq",
        "\\le",
        "\\ge",
        "P(",
        "Pr(",
        "E[",
    ];
    let mut math_hits = 0;
    for tok in &math_tokens {
        math_hits += trimmed.matches(tok).count();
    }

    let equals_count = trimmed.matches('=').count();
    let semicolon_count = trimmed.matches(';').count();

    if math_hits >= 1 && (equals_count >= 1 || semicolon_count >= 1) {
        return true;
    }
    if equals_count >= 2 {
        return true;
    }

    let math_chars = trimmed
        .chars()
        .filter(|c| "=+\\^_{};*<>~|".contains(*c))
        .count();
    let alpha_chars = trimmed.chars().filter(|c| c.is_alphabetic()).count();

    if alpha_chars == 0 && !trimmed.is_empty() {
        return true;
    }
    if alpha_chars > 0 && (math_chars as f64 / alpha_chars as f64) > 0.20 && math_chars >= 3 {
        return true;
    }

    let words: Vec<&str> = trimmed.split_whitespace().collect();
    if words.len() >= 2 {
        let single_letter_words = words
            .iter()
            .filter(|w| {
                let clean = w.trim_matches(|c: char| !c.is_alphabetic());
                clean.len() == 1
            })
            .count();
        if single_letter_words * 2 >= words.len() && (equals_count >= 1 || math_chars >= 2) {
            return true;
        }
    }

    false
}

pub fn is_plausible_title(title: &str) -> bool {
    let trimmed = title.trim();
    if trimmed.chars().count() < 4 {
        return false;
    }
    if is_formula_only(trimmed) {
        return false;
    }
    let letter_count = trimmed.chars().filter(|c| c.is_alphabetic()).count();
    if letter_count < 3 {
        return false;
    }
    true
}

pub fn should_short_circuit_dblp(crossref_candidates: &[Candidate], title: &str) -> bool {
    crossref_candidates
        .iter()
        .filter_map(|c| c.title.as_deref())
        .any(|ct| crate::matcher::Matcher::score_similarity(ct, title) >= 0.85)
}

fn crossref_has_author_match(cands: &[Candidate], author: Option<&str>) -> bool {
    let author_str = match author {
        Some(a) if !a.trim().is_empty() => a,
        _ => return true,
    };
    let cited_lasts = crate::matcher::Matcher::extract_lastnames(author_str);
    if cited_lasts.is_empty() {
        return true;
    }
    cands.iter().any(|c| {
        let cand_lasts: Vec<String> = c
            .authors
            .iter()
            .flat_map(|ca| crate::matcher::Matcher::extract_lastnames(ca))
            .collect();
        cited_lasts.iter().any(|cl| {
            cand_lasts.contains(cl)
                || cand_lasts
                    .iter()
                    .any(|kal| strsim::jaro_winkler(cl, kal) >= 0.85)
        })
    })
}

pub async fn resolve_by_search(
    client: &Client,
    title: &str,
    author: Option<&str>,
) -> Vec<Candidate> {
    if !is_plausible_title(title) || is_formula_only(title) {
        return Vec::new();
    }

    let crossref_cands = CrossrefResolver::resolve_by_query(client, title, author).await;
    if should_short_circuit_dblp(&crossref_cands, title)
        && crossref_has_author_match(&crossref_cands, author)
    {
        return crossref_cands;
    }

    let mut all_cands = crossref_cands;
    let mut query_entry = BibEntry::new("search", "article");
    query_entry
        .fields
        .insert("title".to_string(), title.to_string());
    if let Some(a) = author {
        query_entry
            .fields
            .insert("author".to_string(), a.to_string());
    }
    let dblp_cands = DblpResolver::resolve(client, &query_entry).await;
    all_cands.extend(dblp_cands);
    all_cands
}

#[cfg(test)]
#[path = "mod_tests.rs"]
mod tests;
