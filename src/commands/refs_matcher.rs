use crate::key_generator::KeyGenerator;
use crate::matcher::Matcher;
use crate::models::BibEntry;
use crate::resolvers::Candidate;
use regex::Regex;
use std::sync::LazyLock;

pub(crate) async fn resolve_candidate_entry(
    cand: &Candidate,
    client: &reqwest::Client,
) -> Option<BibEntry> {
    if let Some(doi) = cand.doi.as_deref()
        && !doi.trim().is_empty()
        && let Ok(Some(mut entry)) =
            crate::fetcher::Fetcher::fetch_doi_with_client(client, doi).await
    {
        ensure_standard_key(&mut entry);
        return Some(entry);
    }

    if let Some(url) = &cand.url
        && url.contains("dblp.org/rec/")
        && let Ok(Some(mut entry)) = crate::fetcher::Fetcher::fetch_dblp_url(client, url).await
    {
        ensure_standard_key(&mut entry);
        return Some(entry);
    }

    let mut entry = cand.synthesize_entry();
    ensure_standard_key(&mut entry);
    Some(entry)
}

pub fn ensure_standard_key(entry: &mut BibEntry) {
    if entry.key.is_empty()
        || entry.key == "temp"
        || entry.key == "temp_key"
        || entry.key.starts_with("DBLP:")
        || entry.key.starts_with("UNVERIFIED-")
    {
        let gen_key = KeyGenerator::generate(entry);
        if !gen_key.is_empty() {
            entry.key = gen_key;
        }
    }
}

pub fn validate_candidate_has_title_and_author(cand: &Candidate) -> bool {
    let title = match &cand.title {
        Some(t) if !t.trim().is_empty() => t.trim(),
        _ => return false,
    };
    if title.to_lowercase().contains("notitle") {
        return false;
    }
    !cand.authors.is_empty() && cand.authors.iter().any(|a| !a.trim().is_empty())
}

fn parse_year_num(s: &str) -> Option<i32> {
    static YEAR_RE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\b(18\d{2}|19\d{2}|20[0-2]\d|2030)\b").unwrap());
    YEAR_RE.find(s).and_then(|m| m.as_str().parse::<i32>().ok())
}

pub fn is_book_candidate(cand: &Candidate) -> bool {
    cand.entry_type
        .as_deref()
        .is_some_and(|et| et.eq_ignore_ascii_case("book"))
        || cand.source.eq_ignore_ascii_case("openlibrary")
        || cand.candidate_type() == crate::resolvers::CandidateType::Book
}

pub fn check_candidate_year_bounds(cand: &Candidate, cited_year: Option<&str>) -> bool {
    let cy = match cited_year.and_then(parse_year_num) {
        Some(y) => y,
        None => return true,
    };
    let ky = match cand.year.as_deref().and_then(parse_year_num) {
        Some(y) => y,
        None => return true,
    };
    let diff = (cy - ky).abs();
    if is_book_candidate(cand) {
        diff <= 50
    } else {
        diff <= 2
    }
}

pub fn check_candidate_author_overlap(cand: &Candidate, cited_authors: Option<&str>) -> bool {
    let cited = match cited_authors {
        Some(a) if !a.trim().is_empty() => a,
        _ => return true,
    };
    if cand.authors.is_empty() {
        return false;
    }
    let cited_lasts = Matcher::extract_lastnames(cited);
    if cited_lasts.is_empty() {
        return true;
    }
    let cand_lasts: Vec<String> = cand
        .authors
        .iter()
        .flat_map(|a| Matcher::extract_lastnames(a))
        .collect();
    if cand_lasts.is_empty() {
        return false;
    }

    for cl in &cited_lasts {
        for kal in &cand_lasts {
            if cl == kal || strsim::jaro_winkler(cl, kal) >= 0.85 {
                return true;
            }
        }
    }
    false
}

pub fn find_best_matching_candidate(
    candidates: &[Candidate],
    title: &str,
    cited_authors: Option<&str>,
    cited_year: Option<&str>,
    min_score: f64,
) -> Option<Candidate> {
    let mut best_cand: Option<Candidate> = None;
    let mut best_score = 0.0;

    for cand in candidates {
        if !validate_candidate_has_title_and_author(cand) {
            continue;
        }
        if !check_candidate_author_overlap(cand, cited_authors) {
            continue;
        }

        let year_ok = check_candidate_year_bounds(cand, cited_year);

        if let Some(ct) = &cand.title {
            let score = Matcher::score_similarity(ct, title);
            let year_match = year_ok || (is_book_candidate(cand) && score >= 0.85);
            if year_match && score >= min_score && score > best_score {
                best_score = score;
                best_cand = Some(cand.clone());
            }
        }
    }

    best_cand
}

pub fn check_author_overlap(entry: &BibEntry, authors: Option<&str>) -> bool {
    let entry_authors = match entry.fields.get("author") {
        Some(a) => a,
        None => return false,
    };
    let raw_authors = match authors {
        Some(a) if !a.trim().is_empty() => a,
        _ => return false,
    };

    let entry_lasts = Matcher::extract_lastnames(entry_authors);
    let raw_lasts = Matcher::extract_lastnames(raw_authors);

    entry_lasts.iter().any(|e| raw_lasts.contains(e))
}
