pub mod alternatives;
pub mod arxiv;
mod author_names;
pub mod candidate;
pub mod consensus;
pub mod crossref;
pub mod crossref_updates;
pub mod dblp;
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
pub(crate) mod text_helpers;
pub(crate) mod tier1;
pub(crate) mod title_search;
pub mod web_search;
pub mod wikipedia;
pub mod zbmath;

// Re-exports for resolvers domain
pub use arxiv::ArxivResolver;
pub use candidate::{Candidate, CandidateType};
pub use consensus::{
    apply_consensus_fixes, audit_title_similarity, check_author_mismatch, verify_by_consensus,
};
pub use crossref::CrossrefResolver;
pub use dblp::DblpResolver;
pub use downloader::Downloader;
pub use enricher::Enricher;
pub use gallica::GallicaResolver;
pub use importer::Importer;
pub use openalex::OpenAlexResolver;
pub use openlibrary::OpenLibraryResolver;
pub use semanticscholar::SemanticScholarResolver;
pub use shortcut_registry::ShortcutRegistry;
pub use text_helpers::{clean_latex_ampersands, strip_html_tags, url_encode};
pub use title_search::{
    is_formula_only, is_plausible_title, resolve_by_search, should_short_circuit_dblp,
};
pub use web_search::WebSearchResolver;
pub use wikipedia::WikipediaResolver;
pub use zbmath::ZbMathResolver;

#[cfg(test)]
pub use dblp::{
    is_dblp_circuit_open, record_dblp_failure, record_dblp_success, reset_dblp_circuit_breaker,
};
