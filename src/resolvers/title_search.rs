use crate::models::BibEntry;
use crate::resolvers::{Candidate, CrossrefResolver, DblpResolver};
use reqwest::Client;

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
    // An exact generic/short title ("Introduction", "Test Title Words")
    // matches unrelated records easily; it is not evidence enough to
    // skip the corroborating DBLP search.
    if crate::matcher::Matcher::title_evidence_is_weak(title) {
        return false;
    }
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
#[path = "title_search_tests.rs"]
mod tests;
