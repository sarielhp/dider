use crate::matcher::Matcher;
use crate::models::BibEntry;
use crate::resolvers::{Candidate, audit_title_similarity, url_encode};
use reqwest::Client;

/// Digital archive resolver for Bibliothèque nationale de France (Gallica SRU)
/// and French mathematical archives (NUMDAM).
pub struct GallicaResolver;

impl GallicaResolver {
    pub async fn resolve(client: &Client, entry: &BibEntry) -> Vec<Candidate> {
        let title = match entry.fields.get("title") {
            Some(t) if !t.trim().is_empty() => t.as_str(),
            _ => return Vec::new(),
        };
        let author = entry.fields.get("author").map(|s| s.as_str());
        let year = entry.fields.get("year").map(|s| s.as_str());
        let venue = entry
            .fields
            .get("journal")
            .or_else(|| entry.fields.get("booktitle"))
            .map(|s| s.as_str());
        let volume = entry.fields.get("volume").map(|s| s.as_str());
        let pages = entry.fields.get("pages").map(|s| s.as_str());

        Self::resolve_by_query(client, title, author, year, venue, volume, pages).await
    }

    pub async fn resolve_by_query(
        client: &Client,
        title: &str,
        author: Option<&str>,
        year: Option<&str>,
        venue: Option<&str>,
        volume: Option<&str>,
        pages: Option<&str>,
    ) -> Vec<Candidate> {
        if let Some(cand) =
            Self::try_numdam(client, title, author, year, venue, volume, pages).await
        {
            return vec![cand];
        }

        Self::query_gallica_sru(client, title, author, year, venue).await
    }

    async fn try_numdam(
        client: &Client,
        title: &str,
        author: Option<&str>,
        year: Option<&str>,
        venue: Option<&str>,
        volume: Option<&str>,
        pages: Option<&str>,
    ) -> Option<Candidate> {
        let v = venue?;
        let y = year?;
        let vol = volume?;
        let p = pages?;

        let first_page = p.split('-').next()?.trim();
        if first_page.is_empty() {
            return None;
        }

        let prefix =
            if v.contains("Journal de Math") || v.contains("JMPA") || v.contains("Liouville") {
                "JMPA"
            } else if v.contains("Bulletin de la Société Mathématique") || v.contains("BSMF") {
                "BSMF"
            } else if v.contains("Annales Scientifiques de l'École Normale") || v.contains("ASENS")
            {
                "ASENS"
            } else {
                return None;
            };

        let candidate_urls = [
            format!("https://www.numdam.org/item/{prefix}_{y}_2_{vol}__{first_page}_0/"),
            format!("https://www.numdam.org/item/{prefix}_{y}_1_{vol}__{first_page}_0/"),
            format!("https://www.numdam.org/item/{prefix}_{y}__{vol}__{first_page}_0/"),
        ];

        for test_url in candidate_urls {
            if crate::resolvers::consensus::check_archive_url_live(client, &test_url).await {
                return Some(Candidate {
                    source: "numdam".to_string(),
                    title: Some(title.to_string()),
                    authors: author.map(|a| vec![a.to_string()]).unwrap_or_default(),
                    year: Some(y.to_string()),
                    url: Some(test_url),
                    journal: Some(v.to_string()),
                    volume: Some(vol.to_string()),
                    pages: Some(p.to_string()),
                    ..Default::default()
                });
            }
        }

        None
    }

    async fn query_gallica_sru(
        client: &Client,
        title: &str,
        author: Option<&str>,
        year: Option<&str>,
        venue: Option<&str>,
    ) -> Vec<Candidate> {
        let queries = Self::build_gallica_queries(title, author, year, venue);
        for q in queries {
            let url = format!(
                "https://gallica.bnf.fr/SRU?operation=searchRetrieve&version=1.2&query={}&maximumRecords=5",
                url_encode(&q)
            );
            let bytes = match crate::transport::cached_get(client, &url, "gallica").await {
                Ok(Some(b)) => b,
                _ => continue,
            };
            let xml_str = match std::str::from_utf8(&bytes) {
                Ok(s) => s,
                Err(_) => continue,
            };

            let cands = Self::parse_gallica_sru_response(xml_str, title, author, year);
            if !cands.is_empty() {
                return cands;
            }
        }

        Vec::new()
    }

    fn build_gallica_queries(
        title: &str,
        author: Option<&str>,
        year: Option<&str>,
        venue: Option<&str>,
    ) -> Vec<String> {
        let mut queries = Vec::new();
        let norm_author = author.map(crate::resolvers::consensus::normalize_for_consensus);
        let lastname = norm_author
            .as_deref()
            .and_then(|a| Matcher::extract_lastnames(a).into_iter().next());

        let norm_title = crate::resolvers::consensus::normalize_for_consensus(title);
        let title_words: Vec<&str> = norm_title
            .split_whitespace()
            .filter(|w| w.len() >= 4 && *w != "dans" && *w != "avec" && *w != "pour")
            .collect();

        if let (Some(l), Some(y)) = (lastname.as_deref(), year) {
            queries.push(format!("gallica all \"{l}\" and dc.date adj \"{y}\""));
            if let Some(first_kw) = title_words.first() {
                queries.push(format!(
                    "gallica all \"{l}\" and gallica all \"{first_kw}\" and dc.date adj \"{y}\""
                ));
            }
        }

        if let (Some(l), Some(v)) = (lastname.as_deref(), venue) {
            let norm_venue = crate::resolvers::consensus::normalize_for_consensus(v);
            let first_venue_word = norm_venue.split_whitespace().next().unwrap_or("");
            if !first_venue_word.is_empty() {
                queries.push(format!(
                    "dc.title all \"{first_venue_word}\" and gallica all \"{l}\""
                ));
            }
        }

        if let Some(l) = lastname.as_deref()
            && let Some(first_kw) = title_words.first()
        {
            queries.push(format!(
                "dc.creator all \"{l}\" and dc.title all \"{first_kw}\""
            ));
        }

        queries
    }

    pub fn parse_gallica_sru_response(
        xml_str: &str,
        cited_title: &str,
        cited_author: Option<&str>,
        cited_year: Option<&str>,
    ) -> Vec<Candidate> {
        let Ok(doc) = roxmltree::Document::parse(xml_str) else {
            return Vec::new();
        };

        let mut candidates = Vec::new();
        for rec_node in doc.descendants().filter(|n| n.has_tag_name("record")) {
            if let Some(cand) =
                Self::parse_single_record(rec_node, cited_title, cited_author, cited_year)
            {
                candidates.push(cand);
            }
        }

        candidates
    }

    fn parse_single_record(
        rec_node: roxmltree::Node<'_, '_>,
        cited_title: &str,
        cited_author: Option<&str>,
        cited_year: Option<&str>,
    ) -> Option<Candidate> {
        let mut title = None;
        let mut date = None;
        let mut ark_url = None;
        let mut creators = Vec::new();

        for child in rec_node.descendants() {
            if child.has_tag_name("title") && title.is_none() {
                title = child.text().map(|s| s.trim().to_string());
            } else if child.has_tag_name("creator") {
                if let Some(c) = child.text() {
                    creators.push(c.trim().to_string());
                }
            } else if child.has_tag_name("date") && date.is_none() {
                date = child.text().map(|s| s.trim().to_string());
            } else if child.has_tag_name("identifier")
                && ark_url.is_none()
                && let Some(id) = child.text()
                && id.contains("ark:/12148/")
            {
                let clean_url = id.trim().replace("http://", "https://");
                ark_url = Some(clean_url);
            }
        }

        let cand_url = ark_url?;
        let cand_title = title.as_deref().unwrap_or(cited_title);

        if !Self::matches_criteria(
            cand_title,
            &creators,
            date.as_deref(),
            cited_title,
            cited_author,
            cited_year,
        ) {
            return None;
        }

        Some(Candidate {
            source: "gallica".to_string(),
            title: Some(cand_title.to_string()),
            authors: if creators.is_empty() {
                cited_author
                    .map(|a| vec![a.to_string()])
                    .unwrap_or_default()
            } else {
                creators
            },
            year: date.or_else(|| cited_year.map(str::to_string)),
            url: Some(cand_url),
            ..Default::default()
        })
    }

    fn matches_criteria(
        cand_title: &str,
        creators: &[String],
        cand_date: Option<&str>,
        cited_title: &str,
        cited_author: Option<&str>,
        cited_year: Option<&str>,
    ) -> bool {
        let sim = audit_title_similarity(cand_title, cited_title);
        let author_match = if let Some(a) = cited_author {
            let lasts = Matcher::extract_lastnames(a);
            lasts.iter().any(|l| {
                let norm_l = crate::resolvers::consensus::normalize_for_consensus(l);
                creators.iter().any(|c| {
                    crate::resolvers::consensus::normalize_for_consensus(c).contains(&norm_l)
                }) || crate::resolvers::consensus::normalize_for_consensus(cand_title)
                    .contains(&norm_l)
            })
        } else {
            true
        };

        let year_match = match (cand_date, cited_year) {
            (Some(cd), Some(cy)) => cd.contains(cy),
            _ => true,
        };

        sim >= 0.40 || (author_match && year_match)
    }
}

#[cfg(test)]
#[path = "gallica_tests.rs"]
mod tests;
