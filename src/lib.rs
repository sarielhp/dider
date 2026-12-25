pub mod bibtex;
pub mod cli;
pub mod commands;
pub mod config;
pub mod diagnostics;
pub mod examples;
pub mod fs_utils;
pub mod pdf;
pub mod progress;
pub mod report_cache;
pub mod resolvers;
pub mod transport;
pub mod tui;
pub mod ui;

// Re-exports for transport domain
pub use transport::ai;
pub use transport::fetcher;
pub use transport::http_cache;

// Re-exports for resolvers domain
pub use resolvers::dblp_local;
pub use resolvers::downloader;
pub use resolvers::enricher;
pub use resolvers::importer;
pub use resolvers::openalex;
pub use resolvers::openlibrary;
pub use resolvers::shortcut_registry;
pub use resolvers::web_search;

// Re-exports for pdf domain
pub use pdf::extractor as pdf_extractor;
pub use pdf::refs_authors as pdf_refs_authors;
pub use pdf::refs_entry as pdf_refs_entry;
pub use pdf::refs_extractor as pdf_refs_extractor;
pub use pdf::refs_math as pdf_refs_math;
pub use pdf::refs_ocr as pdf_refs_ocr;
pub use pdf::refs_ocr_tables as pdf_refs_ocr_tables;
pub use pdf::refs_parser as pdf_refs_parser;

// Re-exports for bibtex domain
pub use bibtex::alt_fields;
pub use bibtex::cleanup;
pub use bibtex::dedup;
pub use bibtex::formatter;
pub use bibtex::interchange;
pub use bibtex::key_generator;
pub use bibtex::latex_bib_extractor;
pub use bibtex::latex_parser;
pub use bibtex::linter;
pub use bibtex::matcher;
pub use bibtex::merger;
pub use bibtex::models;
pub use bibtex::parser;
pub use bibtex::source_cleanup;
pub use bibtex::title_case;
pub use bibtex::title_names;
pub use bibtex::unicode_latex;

pub use cli::run_cli;
pub use parser::load_bib_file;

// Primary high-level public facade
pub use bibtex::{
    BibDatabase, BibEntry, KeyGenerator, Merger, format_bibliography, format_entry, parse_bib,
};
pub use pdf::{PdfExtractionResult, extract_references, extract_text};
pub use progress::{ProgressHandle, Spinner};
pub use resolvers::{
    Candidate, CrossrefResolver, DblpResolver, Enricher, OpenAlexResolver, ZbMathResolver,
};
