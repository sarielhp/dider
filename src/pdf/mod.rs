//! PDF processing domain: text and reference extraction, OCR, and reference parsing.

pub mod extractor;
pub mod extractor_metadata;
pub mod refs_authors;
pub mod refs_entry;
pub mod refs_extractor;
pub mod refs_math;
pub mod refs_ocr;
pub mod refs_ocr_tables;
pub mod refs_parser;
pub mod refs_section;
pub mod refs_segment;
pub mod refs_venue;

// Re-export primary extractors and parsers
pub use extractor::{
    PdfExtractionResult, compute_relative_pdf_path, extract_arxiv_id, extract_doi,
    extract_scanned_pdf, extract_text, extract_title_and_author, is_scanned_pdf, run_tesseract,
};
pub use refs_extractor::extract_references;
pub use refs_parser::{
    INFORMAL_RE, ParsedReference, disambiguate_key, is_suspicious_reference, parse_reference,
    strip_leading_label,
};
