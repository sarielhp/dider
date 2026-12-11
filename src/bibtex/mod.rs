//! Core BibTeX domain: data models, parsing, formatting, key generation,
//! matching, merging, and linting.

pub mod alt_fields;
pub mod cleanup;
pub mod dedup;
pub mod formatter;
pub mod interchange;
pub mod key_generator;
pub mod latex_bib_extractor;
pub mod latex_parser;
pub mod linter;
pub mod matcher;
pub(crate) mod matcher_evidence;
pub mod merger;
pub mod models;
pub mod parser;
pub mod source_cleanup;
pub(crate) mod source_cleanup_entry;
pub mod title_case;
pub mod title_names;
pub mod unicode_latex;
pub(crate) mod unicode_latex_accents;
pub(crate) mod unicode_latex_tables;

// Primary re-exports for the bibtex domain
pub use formatter::{
    colorize_bibtex, format_bibliography, format_bibliography_with_options, format_entry,
    print_bibtex,
};
pub use key_generator::KeyGenerator;
pub use latex_bib_extractor::{
    ExtractedBibitem, extract_and_parse_thebibliography, extract_bibitem_entries_from_content,
    extract_thebibliography_content, has_thebibliography, parse_latex_bibitem,
};
pub use latex_parser::LatexParser;
pub use linter::{LintResult, Linter};
pub use matcher::{DOI_OK, Matcher, PreparedEntry, YEAR_RE};
pub use merger::{MergeIndex, Merger};
pub use models::{BibDatabase, BibEntry};
pub use parser::{
    Engine, active_engine, load_bib_file, parse_bib, parse_bib_with_hint, set_engine,
};
