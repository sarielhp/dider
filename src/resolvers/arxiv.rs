use crate::models::BibEntry;
use crate::resolvers::Candidate;
use reqwest::Client;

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
        let encoded = crate::resolvers::url_encode(id.trim());
        let url = format!("https://export.arxiv.org/api/query?id_list={encoded}");
        let Ok(Some(bytes)) = crate::transport::cached_get(client, &url, "arxiv").await else {
            return None;
        };
        let body = std::str::from_utf8(&bytes).ok()?;
        let entry = crate::fetcher::parse_arxiv_response(id, body)?;
        Some(Candidate::from_bib_entry(&entry, "arxiv"))
    }
}
