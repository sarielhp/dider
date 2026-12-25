use clap::Subcommand;

#[derive(Subcommand, Debug, Clone)]
pub enum BibAction {
    #[command(
        about = "Import paper by DOI, arXiv, zbMATH, or URL",
        long_about = "Resolves an identifier or URL (DOI, arXiv ID, zbMATH Zbl ID, arXiv abstract URL, or web page), fetches its canonical metadata from CrossRef/DataCite/arXiv/zbMATH, formats the entry according to dider standards, and appends it to the specified bibliography file or configured 'main_bib'.\n\nTo copy existing keys from your configured 'main_bib' into a target file, use 'dider bib pull <key>... -f <file.bib>'."
    )]
    Add {
        #[arg(
            help = "Source identifier or URL",
            long_help = "Source identifier (DOI, arXiv ID, zbMATH Zbl ID, or URL)"
        )]
        source: String,
        #[arg(short = 'f', long = "file", help = "Target bibliography file")]
        file: Option<String>,
        #[arg(long = "no-enrich", help = "Skip auto-enrichment on write")]
        no_enrich: bool,
    },

    #[command(
        about = "Copy keys and macros from main_bib",
        long_about = "Imports one or more citation keys directly from configured 'main_bib' into the target file specified by -f/--file, pulling along all referenced venue @string macros, preambles, and crossref parents."
    )]
    Pull {
        #[arg(required = true, num_args = 1.., help = "Citation keys to import from main_bib")]
        keys: Vec<String>,
        #[arg(short = 'f', long = "file", help = "Target bibliography file")]
        file: String,
        #[arg(long = "no-enrich", help = "Skip auto-enrichment on write")]
        no_enrich: bool,
    },

    #[command(
        about = "Import RIS or CSL-JSON records",
        long_about = "Reads an RIS (.ris) or CSL-JSON (.json) file, as exported by publishers, Zotero, Mendeley or Crossref, and converts every record to a BibTeX entry: SPECS.md citation keys, LaTeX-safe text (accents, &, %, dashes), month macros, and venue names written as @string shortcuts when they match shortcuts.bib, exactly as 'bib add' writes them.\n\nThe format is recognized from the content. Entries are appended to -f <file> or the configured 'main_bib' (printed to stdout when neither is set); the existing text, @string definitions, @preamble and comments are left untouched. A record whose DOI or title is already in the target is skipped; a different work whose key is taken gets a collision suffix (a, b, ...).\n\nRIS: TY, AU/A1, ED/A2, TI/T1, T2/BT/JO/JF, T3, PY/Y1, DA, VL, IS, SP, EP, PB, CY, SN, DO, UR, KW, AB.\nCSL-JSON: an array of items (or one item) with type, author/editor, title, container-title, collection-title, issued, volume, issue, page, DOI, URL, ISBN, ISSN, publisher."
    )]
    Import {
        #[arg(
            help = "RIS or CSL-JSON file to import",
            long_help = "RIS (.ris) or CSL-JSON (.json) file to import; the format is recognized from the content"
        )]
        input: String,
        #[arg(short = 'f', long = "file", help = "Target bibliography file")]
        file: Option<String>,
        #[arg(long = "no-enrich", help = "Skip auto-enrichment on write")]
        no_enrich: bool,
    },

    #[command(
        about = "Export bibliography as RIS or CSL-JSON",
        long_about = "Writes every entry of <file.bib> as RIS or CSL-JSON for reference managers and citation processors (Zotero, Mendeley, EndNote, pandoc, citeproc).\n\n@string macros are expanded to their values (the file's own definitions, then shortcuts.bib, then the month names), fields missing from an entry are inherited from its crossref parent, LaTeX accents and dashes become Unicode, author and editor lists are split into family and given names, and entry types are mapped to their RIS/CSL equivalents. In CSL-JSON, case-protected title text ({NP}) is kept as <span class=\"nocase\">.\n\nThe .bib file is never modified. Output goes to stdout, or to -o <file>."
    )]
    Export {
        #[arg(help = "Bibliography file to export")]
        bib_file: String,
        #[arg(
            long = "format",
            value_enum,
            help = "Output format",
            long_help = "Output format: ris or csl-json"
        )]
        format: crate::interchange::Format,
        #[arg(short = 'o', long = "output", help = "Output file (default: stdout)")]
        output: Option<String>,
    },

    #[command(
        about = "Search entries by key, author, title, year",
        long_about = "Searches entry keys, authors, titles, and years in the specified bibliography file or configured 'main_bib'.\n\nEvery query term must match (a quoted phrase is one term). Matching ignores case, LaTeX markup, and accents, so 'godel' finds G{\\\"o}del and Gödel.\n\nDisplays matching entries with highlighted keys, author names, titles, and publication years."
    )]
    Find {
        #[arg(required = true, num_args = 1.., help = "Search query terms")]
        query: Vec<String>,
        #[arg(short = 'f', long = "file", help = "Bibliography file to search")]
        file: Option<String>,
    },

    #[command(
        about = "Coverage & stats for bibliography",
        long_about = "Analyzes the specified bibliography file or configured 'main_bib' and displays summary statistics:\n  - Total number of entries\n  - DOI coverage percentage and count (non-empty doi fields)\n  - URL coverage percentage and count (non-empty url fields)\n  - Breakdown of entry types formatted as a clean table.\n\nWith --json, prints one JSON document ({file, total, with_doi, with_url, types}) on stdout instead of the text report."
    )]
    Stats {
        #[arg(short = 'f', long = "file", help = "Bibliography file to analyze")]
        file: Option<String>,
        #[arg(long = "json", help = "Print stats as JSON on stdout")]
        json: bool,
    },

    #[command(
        about = "Merge source bib into target bib",
        long_about = "Merges all entries from <source.bib> into -f <file> (or the configured 'main_bib' when -f is omitted).\n\nEntries with matching citation keys or matching DOIs/titles are reconciled according to precedence rules, preserving richer metadata and resolving conflicting fields."
    )]
    Merge {
        #[arg(
            help = "Source .bib file to merge from",
            long_help = "Source .bib file to merge from"
        )]
        source: String,
        #[arg(short = 'f', long = "file", help = "Target bibliography file")]
        file: Option<String>,
        #[arg(long = "no-enrich", help = "Skip auto-enrichment on write")]
        no_enrich: bool,
        #[arg(
            long = "verified-only",
            conflicts_with = "allow_unverified",
            help = "Only merge verified entries"
        )]
        verified_only: bool,
        #[arg(long = "allow-unverified", help = "Allow merging unverified entries")]
        allow_unverified: bool,
    },
}

pub async fn run(action: BibAction) -> anyhow::Result<()> {
    match action {
        BibAction::Add {
            source,
            file,
            no_enrich,
        } => crate::commands::add::run(&source, file.as_deref(), no_enrich).await,
        BibAction::Pull {
            keys,
            file,
            no_enrich,
        } => crate::commands::add::run_pull(&keys, &file, no_enrich).await,
        BibAction::Import {
            input,
            file,
            no_enrich,
        } => crate::commands::import::run(&input, file.as_deref(), no_enrich).await,
        BibAction::Export {
            bib_file,
            format,
            output,
        } => crate::commands::export::run(&bib_file, format, output.as_deref()),
        BibAction::Find { query, file } => crate::commands::find::run(&query, file.as_deref()),
        BibAction::Stats { file, json } => crate::commands::stats::run(file.as_deref(), json),
        BibAction::Merge {
            source,
            file,
            no_enrich,
            verified_only,
            allow_unverified,
        } => {
            crate::commands::merge::run(
                &source,
                None,
                file.as_deref(),
                no_enrich,
                verified_only,
                allow_unverified,
            )
            .await
        }
    }
}
