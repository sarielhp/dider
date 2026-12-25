//! The two parser engine adapters: `biblatex` validates while the data
//! comes from the exact raw scan; `nom-bibtex` is the fallback engine.

use super::BibParser;

use super::former_keys::{
    aligned_former_keys_map, clean_citation_key, push_comment_blob, with_ids,
};

use super::raw::scan_source;

use crate::models::{BibDatabase, BibEntry};

use std::collections::HashMap;

pub struct BiblatexAdapter;

pub(crate) fn contains_ascii_case_insensitive(haystack: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() {
        return true;
    }
    if haystack.len() < needle.len() {
        return false;
    }
    haystack
        .windows(needle.len())
        .any(|w| w.eq_ignore_ascii_case(needle))
}

pub(crate) fn has_unquoted_tag_values(content: &str) -> bool {
    let mut parts = content.split('=');
    let _ = parts.next();
    for part in parts {
        let val_trimmed = part.trim_start();
        if let Some(&first) = val_trimmed.as_bytes().first()
            && first.is_ascii_alphabetic()
        {
            return true;
        }
    }
    false
}

pub(crate) fn has_macros_or_metadata(content: &str) -> bool {
    let bytes = content.as_bytes();
    content.contains('%')
        || contains_ascii_case_insensitive(bytes, b"@string")
        || contains_ascii_case_insensitive(bytes, b"@preamble")
        || contains_ascii_case_insensitive(bytes, b"@comment")
        || has_unquoted_tag_values(content)
}

impl BibParser for BiblatexAdapter {
    /// biblatex only validates the syntax: it expands abbreviations, decodes
    /// accents, folds year/month into `date` and copies crossref parents into
    /// their children, so all data comes from the exact source scan that the
    /// nom engine uses too. Whenever that scan (or nom's grammar) rejects the
    /// input, the nom engine's own result is returned, so both engines always
    /// agree instead of biblatex writing degraded data.
    fn parse(content: &str) -> anyhow::Result<BibDatabase> {
        use biblatex::{Bibliography, ParseErrorKind};

        let Some(scan) = scan_source(content) else {
            return NomAdapter::parse(content);
        };
        let nom_input = scan.nom_input(content);
        if nom_bibtex::Bibtex::raw_parse(&nom_input).is_err() {
            return NomAdapter::parse(content);
        }
        // The biblatex crate recurses over macro uses and crossref/xdata
        // inheritance: a cycle there overflows the stack and aborts the
        // process, and a deep chain costs superlinearly. The scan (already
        // validated by the nom grammar above) carries the same data, so
        // skip the crate's validation for such graphs instead of dying.
        if scan.biblatex_recursion_risk() {
            return scan.into_database();
        }
        if let Err(e) = Bibliography::parse(&scan.biblatex_input(content)) {
            // The nom fallback keeps every copy and reports each duplicate key.
            if let ParseErrorKind::DuplicateKey(_) = e.kind {
                return NomAdapter::parse(content);
            }
            return Err(anyhow::anyhow!("Biblatex Error: {}", e));
        }
        scan.into_database()
    }
}

/// Source-level metadata recovered from the raw (unexpanded) scan: every
/// `@string` definition in file order and every `@preamble` block.
#[derive(Default)]
pub(crate) struct RawMetadata {
    pub macros: Vec<(String, String)>,
    pub preambles: Vec<String>,
}

pub struct NomAdapter;

impl NomAdapter {
    /// Raw-scans `content` without expanding macros. Returns `None` when the
    /// scan rejects the input so callers can fall back to other data.
    /// Every `@string` definition is kept in file order; only exact
    /// repetitions (same name and same value) are collapsed, so differing
    /// redefinitions survive and no macro is ever silently dropped.
    pub(crate) fn extract_raw_metadata(
        content: &str,
        _variables: &HashMap<String, String>,
    ) -> Option<RawMetadata> {
        if !has_macros_or_metadata(content) {
            return Some(RawMetadata::default());
        }
        let scan = scan_source(content)?;
        Some(RawMetadata {
            macros: scan.macros,
            preambles: scan.preambles,
        })
    }

    /// Engine-only data for input nom accepts but the exact scan does not:
    /// macros are expanded and unordered, so a warning is printed.
    fn parse_engine_data(content: &str, bib: &nom_bibtex::Bibtex) -> anyhow::Result<BibDatabase> {
        eprintln!(
            "Warning: could not read the exact source structure; macro references may be expanded"
        );
        let mut db = BibDatabase::new();
        let mut vars: Vec<(String, String)> = bib
            .variables()
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        vars.sort();
        db.macros = vars;
        for p in bib.preambles() {
            let trimmed = p.trim();
            if !trimmed.is_empty() {
                db.preambles.push(trimmed.to_string());
            }
        }
        for c in bib.comments() {
            push_comment_blob(&mut db.comments, c, true, false);
        }
        let mut former_keys_map = aligned_former_keys_map(
            content,
            bib.bibliographies().iter().map(|e| e.citation_key().trim()),
        );
        for entry in bib.bibliographies() {
            let key = clean_citation_key(entry.citation_key())?;
            let fields: HashMap<String, String> = entry
                .tags()
                .iter()
                .map(|(k, v)| (k.trim().to_ascii_lowercase(), v.clone()))
                .collect();
            let former = former_keys_map
                .get_mut(&key)
                .and_then(std::collections::VecDeque::pop_front)
                .unwrap_or_default();
            db.insert(BibEntry {
                former_keys: with_ids(former, &fields),
                key,
                entry_type: entry.entry_type().to_string(),
                fields,
                macro_refs: HashMap::new(),
                leading_comments: Vec::new(),
            });
        }
        Ok(db)
    }
}

impl BibParser for NomAdapter {
    /// nom-bibtex validates the syntax; the data comes from the exact source
    /// scan, which keeps every macro reference, concatenation piece and
    /// comment verbatim and per entry occurrence. With a successful scan
    /// the raw (unexpanded) grammar validates: the expanding parse would
    /// reject undefined or differently-cased macro references (e.g. in
    /// `@preamble` values) that the scan preserves verbatim.
    fn parse(content: &str) -> anyhow::Result<BibDatabase> {
        use nom_bibtex::Bibtex;
        let scan = scan_source(content);
        let nom_input = match &scan {
            Some(scan) => scan.nom_input(content),
            None => std::borrow::Cow::Borrowed(content),
        };
        if scan.is_some() {
            Bibtex::raw_parse(&nom_input).map_err(|e| anyhow::anyhow!("NomBibtex Error: {}", e))?;
        }
        if let Some(scan) = scan {
            scan.into_database()
        } else {
            // nom-bibtex 0.6 panics on unclosed braces/quotes (e.g., `@comment{`,
            // `@article{k, title={é`, `@article{k, title="é`). Reject unbalanced
            // delimiters before calling into the fallback grammar.
            check_delimiter_balance(&nom_input)?;
            let bib =
                Bibtex::parse(&nom_input).map_err(|e| anyhow::anyhow!("NomBibtex Error: {}", e))?;
            Self::parse_engine_data(content, &bib)
        }
    }
}

fn check_delimiter_balance(content: &str) -> anyhow::Result<()> {
    let mut brace_depth = 0usize;
    let mut in_quote = false;
    let mut quote_brace_depth = 0usize;
    let mut line = 1usize;
    let mut open_brace_line = 1usize;
    let mut open_quote_line = 1usize;
    let mut chars = content.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\n' {
            line += 1;
            continue;
        }
        if c == '\\' {
            if chars.next() == Some('\n') {
                line += 1;
            }
            continue;
        }
        if !in_quote && brace_depth == 0 && c == '%' {
            while chars.next_if(|&n| n != '\n').is_some() {}
            continue;
        }
        if c == '"' && (!in_quote || brace_depth == quote_brace_depth) {
            in_quote = !in_quote;
            if in_quote {
                quote_brace_depth = brace_depth;
                open_quote_line = line;
            }
            continue;
        }
        if c == '{' {
            if brace_depth == 0 {
                open_brace_line = line;
            }
            brace_depth += 1;
        } else if c == '}' {
            brace_depth = brace_depth.checked_sub(1).ok_or_else(|| {
                anyhow::anyhow!("BibTeX syntax error: unmatched '}}' at line {line}")
            })?;
        }
    }
    anyhow::ensure!(
        !in_quote,
        "BibTeX syntax error: unclosed '\"' at line {open_quote_line}"
    );
    anyhow::ensure!(
        brace_depth == 0,
        "BibTeX syntax error: unclosed '{{' at line {open_brace_line}"
    );
    Ok(())
}

#[cfg(test)]
#[path = "engines_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "engines_bug_hunt_tests.rs"]
mod bug_hunt_tests;
