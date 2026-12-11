use super::{Enricher, clean_doi_preserving_case};
use crate::matcher::Matcher;
use crate::models::BibEntry;
use crate::resolvers::Candidate;
use colored::Colorize;

impl Enricher {
    pub(crate) fn needs_enrichment(entry: &BibEntry, overwrite: bool) -> bool {
        if overwrite {
            return true;
        }
        let is_book = entry.entry_type.eq_ignore_ascii_case("book");
        if is_book
            && (!entry.fields.contains_key("publisher") || !entry.fields.contains_key("isbn"))
        {
            return true;
        }
        !entry.fields.contains_key("doi")
            || !entry.fields.contains_key("url")
            || !entry.fields.contains_key("pages")
            || !entry.fields.contains_key("volume")
    }

    pub(crate) fn resolve_field_value(field: &str, clean: &str) -> Option<String> {
        if field == "pages" {
            Some(Self::normalize_pages(clean))
        } else if field == "url" {
            Self::format_url_field(clean)
        } else if field == "doi" {
            let cleaned = clean_doi_preserving_case(clean);
            if crate::matcher::DOI_OK.is_match(&cleaned) {
                Some(cleaned)
            } else {
                None
            }
        } else {
            Some(clean.to_string())
        }
    }

    pub(crate) fn apply_candidate(
        entry: &mut BibEntry,
        cand: &Candidate,
        overwrite: bool,
    ) -> Vec<String> {
        let mut changes = Vec::new();
        if super::super::author_names::enrich_author_names(entry, cand) {
            changes.push("author".to_string());
        }
        let field_map = [
            ("doi", cand.doi.as_deref()),
            ("url", cand.url.as_deref()),
            ("pages", cand.pages.as_deref()),
            ("volume", cand.volume.as_deref()),
            ("publisher", cand.publisher.as_deref()),
            ("journal", cand.journal.as_deref()),
            ("booktitle", cand.booktitle.as_deref()),
            ("isbn", cand.isbn.as_deref()),
        ];

        for (field, val_opt) in field_map {
            let Some(val) = val_opt else {
                continue;
            };
            let clean = val.trim();
            // `--overwrite` never replaces an `@string` reference with text.
            if clean.is_empty()
                || entry.is_macro_reference(field)
                || (!overwrite && entry.fields.contains_key(field))
            {
                continue;
            }
            if let Some(final_val) = Self::resolve_field_value(field, clean) {
                entry.fields.insert(field.to_string(), final_val);
                changes.push(field.to_string());
            }
        }
        changes
    }

    fn format_url_field(clean: &str) -> Option<String> {
        if clean.starts_with("http://")
            || clean.starts_with("https://")
            || clean.starts_with("ftp://")
        {
            return Some(clean.to_string());
        }
        if clean.starts_with("www.") {
            return Some(format!("https://{}", clean));
        }
        let cleaned_doi = Matcher::clean_doi(clean);
        if crate::matcher::DOI_OK.is_match(&cleaned_doi) {
            return crate::fetcher::doi_url(&cleaned_doi).ok();
        }
        None
    }

    fn normalize_pages(pages: &str) -> String {
        let replaced = pages.replace(['\u{2013}', '\u{2014}'], "--");
        if replaced.contains("--") {
            replaced
        } else if let Some(pos) = replaced.find('-') {
            format!("{}--{}", replaced[..pos].trim(), replaced[pos + 1..].trim())
        } else {
            replaced
        }
    }

    pub(crate) fn log_enrichment(key: &str, source: &str, score: f64, changes: &[String]) {
        let pct = (score * 100.0).round();
        let fields_str = changes
            .iter()
            .map(|f| {
                if crate::alt_fields::is_alt_field(f) {
                    format!("?{}", f).yellow().to_string()
                } else {
                    format!("+{}", f).green().to_string()
                }
            })
            .collect::<Vec<_>>()
            .join(" ");

        eprintln!(
            "  [{}] {} ({:.1}% match): {}",
            source.to_uppercase().cyan(),
            key.bold(),
            pct,
            fields_str
        );
    }
}

#[cfg(test)]
#[path = "enricher_apply_tests.rs"]
mod tests;
