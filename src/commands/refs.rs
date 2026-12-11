use crate::models::BibEntry;
use crate::pdf_refs_parser::ParsedReference;

pub use super::refs_matcher::*;
pub use super::refs_pipeline::*;
pub use super::refs_report::*;
pub(crate) use super::refs_resolve::*;
pub use super::refs_sync::*;
pub use super::refs_writer::*;
pub use std::collections::HashSet;

#[derive(Debug, Clone)]
pub enum CitationStatus {
    VerifiedCanonical {
        source: String,
        resolved_title: String,
        is_preprint: bool,
        entry: Option<BibEntry>,
    },
    SemanticMismatch {
        doi: String,
        cited_title: String,
        resolved_title: String,
        resolved_venue: Option<String>,
    },
    FabricatedDOI {
        doi: String,
        status_code: Option<u16>,
    },
    UnindexedOrHallucinated {
        title: String,
        authors: Option<String>,
        year: Option<String>,
    },
    InformalWorkingPaper {
        title: String,
        authors: Option<String>,
        year: Option<String>,
        marker: String,
    },
    OfflineFallback,
}

#[derive(Debug, Clone)]
pub struct ResolvedCitation {
    pub index: usize,
    pub parsed: ParsedReference,
    pub status: CitationStatus,
    pub entry: BibEntry,
}
