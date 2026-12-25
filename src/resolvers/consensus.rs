use crate::matcher::Matcher;
use crate::models::BibEntry;
use crate::resolvers::{
    Candidate, CrossrefResolver, DblpResolver, openalex::OpenAlexResolver,
    openlibrary::OpenLibraryResolver,
};
use reqwest::Client;
use std::collections::HashSet;

pub fn normalize_for_consensus(text: &str) -> String {
    let stripped = Matcher::strip_latex(text);
    // Ligatures and ß expand to two letters *before* the one-char folding:
    // folding `æ` to `e` would make "Æther" disagree with "Aether".
    let mut expanded = String::with_capacity(stripped.len());
    for c in stripped.chars() {
        match c {
            'æ' | 'Æ' => expanded.push_str("ae"),
            'œ' | 'Œ' => expanded.push_str("oe"),
            'ß' | 'ẞ' => expanded.push_str("ss"),
            other => expanded.push(other),
        }
    }
    let mut out = String::with_capacity(expanded.len());
    let mut in_whitespace = false;
    for raw_c in expanded.chars() {
        let c = Matcher::fold_diacritic_to_ascii(raw_c);
        if c.is_alphanumeric() {
            out.push(c);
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

/// Registries prefix retracted titles (`RETRACTED: ...`, `RETRACTED ARTICLE:
/// ...`); the marker is not part of the cited title, so it is ignored.
fn strip_retraction_marker(title: &str) -> &str {
    let t = title.trim_start();
    for marker in ["RETRACTED ARTICLE:", "RETRACTED:", "WITHDRAWN:"] {
        if let Some(head) = t.get(..marker.len())
            && head.eq_ignore_ascii_case(marker)
        {
            return t[marker.len()..].trim_start();
        }
    }
    t
}

pub fn audit_title_similarity(s1: &str, s2: &str) -> f64 {
    let n1 = normalize_for_consensus(strip_retraction_marker(s1));
    let n2 = normalize_for_consensus(strip_retraction_marker(s2));
    if n1.is_empty() || n2.is_empty() {
        return 0.0;
    }
    let jw = if n1 == n2 {
        1.0
    } else {
        strsim::jaro_winkler(&n1, &n2)
    };
    let stop_words = [
        "the", "a", "an", "and", "or", "of", "in", "on", "at", "to", "for", "with", "by", "from",
    ];
    let words1: HashSet<&str> = n1
        .split_whitespace()
        .filter(|w| !stop_words.contains(w))
        .collect();
    let words2: HashSet<&str> = n2
        .split_whitespace()
        .filter(|w| !stop_words.contains(w))
        .collect();
    if words1.is_empty() || words2.is_empty() {
        return jw;
    }
    let intersection = words1.intersection(&words2).count();
    let union = words1.union(&words2).count();
    let jaccard = intersection as f64 / union as f64;
    0.5 * jw + 0.5 * jaccard
}

/// Drops a trailing `et al.` / `et al` so the surname before it is read as
/// the author: `extract_lastnames("Doe et al.")` alone yields `["al"]`,
/// which would report every et-al entry as author-mismatched.
fn strip_trailing_et_al(authors: &str) -> &str {
    let mut s = authors.trim();
    loop {
        let t = s.trim_end().trim_end_matches('.').trim_end();
        let at_tail = t
            .get(t.len().saturating_sub(5)..)
            .is_some_and(|tail| tail.eq_ignore_ascii_case("et al"));
        let before = at_tail.then(|| t.get(..t.len() - 5)).flatten();
        let Some(before) =
            before.filter(|b| b.is_empty() || b.ends_with(|c: char| c.is_whitespace() || c == ','))
        else {
            return t;
        };
        s = before.trim_end().trim_end_matches(',');
    }
}

fn audit_lastnames(authors: &str) -> Vec<String> {
    let mut lasts = Matcher::extract_lastnames(strip_trailing_et_al(authors));
    if lasts.len() > 1 {
        lasts.retain(|last| last != "al");
    }
    lasts
}

pub fn check_author_mismatch(cited_author: Option<&str>, resolved_author: Option<&str>) -> bool {
    let (Some(cited_a), Some(resolved_a)) = (cited_author, resolved_author) else {
        return false;
    };
    let cited_lasts = audit_lastnames(cited_a);
    let res_lasts = audit_lastnames(resolved_a);
    if cited_lasts.is_empty() || res_lasts.is_empty() {
        return false;
    }
    let has_overlap = cited_lasts.iter().any(|cl| {
        let cl_norm = normalize_for_consensus(cl);
        res_lasts.iter().any(|rl| {
            let rl_norm = normalize_for_consensus(rl);
            cl_norm == rl_norm
                || (!cl_norm.is_empty()
                    && !rl_norm.is_empty()
                    && strsim::jaro_winkler(&cl_norm, &rl_norm) >= 0.85)
        })
    });
    !has_overlap
}

pub fn extract_archive_source(url: &str) -> Option<String> {
    let lower = url.to_lowercase();
    if lower.contains("gallica.bnf.fr") {
        Some("gallica".to_string())
    } else if lower.contains("numdam.org") {
        Some("numdam".to_string())
    } else if lower.contains("eudml.org") {
        Some("eudml".to_string())
    } else if lower.contains("archive.org") {
        Some("internet_archive".to_string())
    } else if lower.contains("jstor.org") {
        Some("jstor".to_string())
    } else if lower.contains("openlibrary.org") {
        Some("openlibrary".to_string())
    } else if lower.contains("persee.fr") {
        Some("persee".to_string())
    } else {
        None
    }
}

pub fn is_valid_archive_url(url: &str) -> bool {
    let lower = url.to_lowercase();
    lower.contains("gallica.bnf.fr/ark:/12148/")
        || lower.contains("numdam.org/item/")
        || lower.contains("eudml.org/doc/")
        || lower.contains("archive.org/details/")
        || lower.contains("wikipedia.org/wiki/")
}

pub async fn check_archive_url_live(client: &Client, url: &str) -> bool {
    if !crate::transport::current_policy().can_request_online() {
        return false;
    }
    let Ok(vetted_url) = crate::resolvers::downloader::vet_remote_url(url).await else {
        return false;
    };

    let head_res = client
        .head(vetted_url.as_str())
        .header("User-Agent", crate::transport::DEFAULT_USER_AGENT)
        .timeout(std::time::Duration::from_secs(5))
        .send()
        .await;

    match head_res {
        Ok(r) if r.status().is_success() || r.status().is_redirection() => true,
        _ => {
            let get_res = client
                .get(vetted_url.as_str())
                .header("User-Agent", crate::transport::DEFAULT_USER_AGENT)
                .timeout(std::time::Duration::from_secs(5))
                .send()
                .await;
            matches!(get_res, Ok(r) if r.status().is_success() || r.status().is_redirection())
        }
    }
}

pub fn is_candidate_match(cand: &Candidate, entry: &BibEntry, min_sim: f64) -> bool {
    let cited_title = entry.fields.get("title").map_or("", |s| s.as_str());
    let cand_title = cand.title.as_deref().unwrap_or("");
    let sim = audit_title_similarity(cand_title, cited_title);
    if sim < min_sim {
        return false;
    }

    let cited_author = entry.fields.get("author").map(|s| s.as_str());
    let cand_author = (!cand.authors.is_empty()).then(|| cand.authors.join(" and "));
    if check_author_mismatch(cited_author, cand_author.as_deref()) && sim < 0.88 {
        return false;
    }

    let y1 = entry
        .fields
        .get("year")
        .and_then(|y| y.trim().parse::<u32>().ok());
    let y2 = cand
        .year
        .as_deref()
        .and_then(|y| y.trim().parse::<u32>().ok());
    if let (Some(year1), Some(year2)) = (y1, y2)
        && year1.abs_diff(year2) > 2
    {
        return false;
    }

    true
}

pub fn do_candidates_agree(c1: &Candidate, c2: &Candidate) -> bool {
    let t1 = c1.title.as_deref().unwrap_or("");
    let t2 = c2.title.as_deref().unwrap_or("");
    let sim = audit_title_similarity(t1, t2);
    if sim < 0.70 {
        return false;
    }

    let a1 = (!c1.authors.is_empty()).then(|| c1.authors.join(" and "));
    let a2 = (!c2.authors.is_empty()).then(|| c2.authors.join(" and "));
    if check_author_mismatch(a1.as_deref(), a2.as_deref()) && sim < 0.85 {
        return false;
    }

    let y1 = c1
        .year
        .as_deref()
        .and_then(|y| y.trim().parse::<u32>().ok());
    let y2 = c2
        .year
        .as_deref()
        .and_then(|y| y.trim().parse::<u32>().ok());
    if let (Some(year1), Some(year2)) = (y1, y2)
        && year1.abs_diff(year2) > 2
    {
        return false;
    }

    true
}

async fn query_registry_sources(
    client: &Client,
    entry: &BibEntry,
    title: &str,
    author: Option<&str>,
    has_source: &(impl Fn(&str) -> bool + Sync),
) -> Vec<Candidate> {
    let crossref_fut = async {
        if has_source("crossref")
            && !crate::transport::global_registry().is_open(crate::transport::Upstream::Crossref)
        {
            CrossrefResolver::resolve_by_query(client, title, author).await
        } else {
            Vec::new()
        }
    };

    let openalex_fut = async {
        if has_source("openalex")
            && !crate::transport::global_registry().is_open(crate::transport::Upstream::OpenAlex)
        {
            OpenAlexResolver::resolve_by_query(client, title, author).await
        } else {
            Vec::new()
        }
    };

    let dblp_fut = async {
        if has_source("dblp")
            && !crate::transport::global_registry().is_open(crate::transport::Upstream::Dblp)
        {
            DblpResolver::resolve(client, entry).await
        } else {
            Vec::new()
        }
    };

    let s2_fut = async {
        if (has_source("semanticscholar") || has_source("s2"))
            && !crate::transport::global_registry()
                .is_open(crate::transport::Upstream::SemanticScholar)
        {
            crate::resolvers::SemanticScholarResolver::resolve(client, entry).await
        } else {
            Vec::new()
        }
    };

    let (mut c1, c2, c3, c4) = tokio::join!(crossref_fut, openalex_fut, dblp_fut, s2_fut);
    c1.extend(c2);
    c1.extend(c3);
    c1.extend(c4);
    c1
}

async fn query_archive_sources(
    client: &Client,
    entry: &BibEntry,
    title: &str,
    author: Option<&str>,
    has_source: &(impl Fn(&str) -> bool + Sync),
) -> Vec<Candidate> {
    let openlib_fut = async {
        if has_source("openlibrary") {
            OpenLibraryResolver::resolve_by_query(client, title, author).await
        } else {
            Vec::new()
        }
    };

    let wiki_fut = async {
        if has_source("wikipedia") || has_source("wiki") {
            let year = entry.fields.get("year").map(|s| s.as_str());
            crate::resolvers::WikipediaResolver::resolve_by_query(client, title, author, year).await
        } else {
            Vec::new()
        }
    };

    let gallica_fut = async {
        if has_source("gallica") || has_source("numdam") {
            crate::resolvers::GallicaResolver::resolve(client, entry).await
        } else {
            Vec::new()
        }
    };

    let ai_fut = async {
        let policy = crate::transport::current_policy();
        if policy.can_request_ai() && (has_source("gemini_ai") || has_source("ai")) {
            crate::ai::GeminiResolver::verify_paper(client, entry)
                .await
                .into_iter()
                .collect()
        } else {
            Vec::new()
        }
    };

    let (mut c1, c2, c3, c4) = tokio::join!(openlib_fut, wiki_fut, gallica_fut, ai_fut);
    c1.extend(c2);
    c1.extend(c3);
    c1.extend(c4);
    c1
}

pub async fn query_all_sources(
    client: &Client,
    entry: &BibEntry,
    enabled_sources: &[String],
) -> Vec<Candidate> {
    let title = match entry.fields.get("title") {
        Some(t) if !t.trim().is_empty() => t.as_str(),
        _ => return Vec::new(),
    };
    let author = entry.fields.get("author").map(|s| s.as_str());

    let has_source = |s: &str| {
        if enabled_sources.is_empty() {
            s != "gemini_ai" && s != "ai"
        } else {
            enabled_sources.iter().any(|es| es.eq_ignore_ascii_case(s))
        }
    };

    let (mut reg_cands, arch_cands) = tokio::join!(
        query_registry_sources(client, entry, title, author, &has_source),
        query_archive_sources(client, entry, title, author, &has_source)
    );
    reg_cands.extend(arch_cands);
    reg_cands
}

pub async fn evaluate_consensus(
    candidates: &[Candidate],
    entry: &BibEntry,
    client: &Client,
) -> (Vec<String>, Option<Candidate>) {
    let mut matching_cands = Vec::new();
    for cand in candidates {
        if is_candidate_match(cand, entry, 0.70) {
            matching_cands.push(cand.clone());
        }
    }

    if matching_cands.is_empty() {
        return (Vec::new(), None);
    }

    let mut agreeing_sources = HashSet::new();
    let cited_title = entry.fields.get("title").map_or("", |s| s.as_str());
    let mut best_cand: Option<Candidate> = None;
    let mut best_score = f64::NEG_INFINITY;

    for cand in &matching_cands {
        agreeing_sources.insert(cand.source.clone());

        if let Some(ref u) = cand.url
            && let Some(archive) = extract_archive_source(u)
            && (is_valid_archive_url(u) || check_archive_url_live(client, u).await)
        {
            agreeing_sources.insert(archive);
        }

        let score = consensus_candidate_score(cand, cited_title);
        if score > best_score {
            best_score = score;
            best_cand = Some(cand.clone());
        }
    }

    if let Some(entry_url) = entry.fields.get("url")
        && let Some(archive) = extract_archive_source(entry_url)
        && (is_valid_archive_url(entry_url) || check_archive_url_live(client, entry_url).await)
    {
        agreeing_sources.insert(archive);
    }

    if let Some(canonical) = &mut best_cand {
        for candidate in &matching_cands {
            if let Some(authors) = super::author_names::merge_author_names(
                &canonical.authors.join(" and "),
                &candidate.authors.join(" and "),
            ) {
                canonical.authors = vec![authors];
            }
        }
    }

    let sources_list: Vec<String> = agreeing_sources.into_iter().collect();
    (sources_list, best_cand)
}

/// Ranks a matching candidate: title similarity dominates, with a small bonus
/// for carrying a resolvable identifier so ties favour DOI-bearing records.
pub(crate) fn consensus_candidate_score(cand: &Candidate, cited_title: &str) -> f64 {
    let cand_title = cand.title.as_deref().unwrap_or("");
    let sim = audit_title_similarity(cand_title, cited_title);
    let doi_bonus = if cand.doi.is_some() { 0.05 } else { 0.0 };
    let url_bonus = if cand.url.is_some() { 0.01 } else { 0.0 };
    sim + doi_bonus + url_bonus
}

pub async fn verify_by_consensus(
    client: &Client,
    entry: &BibEntry,
    sources: &[String],
) -> (crate::commands::audit::AuditStatus, Option<Candidate>) {
    use crate::commands::audit::AuditStatus;

    let candidates = query_all_sources(client, entry, sources).await;
    let (agreeing_sources, best_cand) = evaluate_consensus(&candidates, entry, client).await;

    let has_verified_doi = best_cand
        .as_ref()
        .and_then(|c| c.doi.as_ref())
        .is_some_and(|d| crate::matcher::DOI_OK.is_match(d));

    if agreeing_sources.len() >= 2 || has_verified_doi {
        let canonical = best_cand.unwrap_or_default();
        let source_label = if agreeing_sources.len() >= 2 {
            let mut sorted = agreeing_sources;
            sorted.sort();
            format!("consensus({})", sorted.join(","))
        } else {
            canonical.source.clone()
        };

        (
            AuditStatus::Verified {
                source: source_label,
                resolved_title: canonical.title.clone().unwrap_or_default(),
                fixed_doi: canonical.doi.clone(),
            },
            Some(canonical),
        )
    } else if agreeing_sources.len() == 1 {
        let reason = if is_historical(entry) {
            "HISTORICAL_INSUFFICIENT_CONSENSUS".to_string()
        } else {
            "INSUFFICIENT_CONSENSUS".to_string()
        };
        (AuditStatus::Unverified { reason }, best_cand)
    } else {
        let reason = if is_historical(entry) {
            "HISTORICAL_NOT_IN_ARCHIVES".to_string()
        } else {
            "NOT_IN_REGISTRIES".to_string()
        };
        (AuditStatus::Unverified { reason }, None)
    }
}

pub fn is_historical(entry: &BibEntry) -> bool {
    entry
        .fields
        .get("year")
        .and_then(|y| crate::matcher::YEAR_RE.find(y))
        .and_then(|m| m.as_str().parse::<i32>().ok())
        .is_some_and(|y| y < 1950)
}

/// Fills a venue field from the candidate. An existing value is kept; it is
/// canonicalized to a macro only when it already names the candidate's venue
/// (so "Communications of the ACM" becomes `CACM`, but an existing "Nature"
/// is never replaced by the candidate's venue). A macro reference is kept.
fn apply_consensus_venue(entry: &mut BibEntry, field: &str, value: Option<&str>) {
    let Some(v) = value.map(str::trim).filter(|v| !v.is_empty()) else {
        return;
    };
    let shortcuts = crate::shortcut_registry::ShortcutRegistry::load(None);
    let canonical_macro = shortcuts.normalize_venue_field(v);
    if let Some(existing) = entry
        .fields
        .get(field)
        .filter(|existing| !existing.trim().is_empty())
        .cloned()
    {
        if !entry.is_macro_reference(field)
            && let (Some(canonical), Some(existing_canonical)) =
                (&canonical_macro, shortcuts.normalize_venue_field(&existing))
            && existing_canonical == *canonical
        {
            entry.fields.insert(field.to_string(), canonical.clone());
        }
        return;
    }
    match canonical_macro {
        Some(canonical) => {
            entry.fields.insert(field.to_string(), canonical);
        }
        None => {
            entry.fields.insert(field.to_string(), v.to_string());
        }
    }
}

pub fn apply_consensus_fixes(entry: &mut BibEntry, cand: &Candidate) {
    super::author_names::enrich_author_names(entry, cand);
    apply_consensus_venue(entry, "journal", cand.journal.as_deref());
    apply_consensus_venue(entry, "booktitle", cand.booktitle.as_deref());

    if let Some(existing) = entry.fields.get("pages").cloned() {
        if existing.contains('-') && !existing.contains("--") {
            let normalized = existing.replace('-', "--");
            entry.fields.insert("pages".to_string(), normalized);
        }
    } else if let Some(ref p) = cand.pages {
        let normalized = if p.contains('-') && !p.contains("--") {
            p.replace('-', "--")
        } else {
            p.clone()
        };
        entry.fields.insert("pages".to_string(), normalized);
    }

    if let Some(ref v) = cand.volume
        && !entry.fields.contains_key("volume")
    {
        entry.fields.insert("volume".to_string(), v.clone());
    }

    if let Some(ref y) = cand.year
        && !entry.fields.contains_key("year")
    {
        entry.fields.insert("year".to_string(), y.clone());
    }

    if let Some(ref u) = cand.url
        && !entry.fields.contains_key("url")
    {
        entry.fields.insert("url".to_string(), u.clone());
    }

    if let Some(ref d) = cand.doi
        && !entry.fields.contains_key("doi")
        && crate::matcher::DOI_OK.is_match(d)
    {
        entry.fields.insert("doi".to_string(), d.clone());
    }
}

#[cfg(test)]
#[path = "consensus_tests.rs"]
mod tests;
