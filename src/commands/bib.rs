use clap::Subcommand;

#[derive(Subcommand, Debug, Clone)]
pub enum BibAction {
    #[command(
        override_usage = "dider bibfile add [OPTIONS] <SOURCE>\n       dider bibfile add key <KEY>... -f <FILE> [OPTIONS]",
        about = "Import paper by DOI, arXiv, zbMATH, or key",
        long_about = "Resolves an identifier or URL (DOI, arXiv ID, zbMATH Zbl ID, arXiv abstract URL, or web page), fetches its canonical metadata from CrossRef/DataCite/arXiv/zbMATH, formats the entry according to dider standards, and appends it to the specified bibliography file or configured 'main_bib'.\n\nAlternatively, use 'dider bibfile add key <key>... -f <file.bib>' to import one or more citation keys directly from configured 'main_bib', pulling along all referenced venue macros and preambles."
    )]
    Add {
        #[arg(
            help = "Source identifier, URL, or 'key'",
            long_help = "Source identifier (DOI, arXiv ID, zbMATH Zbl ID, URL) or 'key' followed by citation keys"
        )]
        source: String,
        #[arg(
            help = "Citation keys when using 'key' mode",
            num_args = 0..
        )]
        keys: Vec<String>,
        #[arg(short = 'f', long = "file", help = "Target bibliography file")]
        file: Option<String>,
        #[arg(long = "no-enrich", help = "Skip auto-enrichment on write")]
        no_enrich: bool,
    },

    #[command(
        about = "Import RIS or CSL-JSON records",
        long_about = "Reads an RIS (.ris) or CSL-JSON (.json) file, as exported by publishers, Zotero, Mendeley or Crossref, and converts every record to a BibTeX entry: SPECS.md citation keys, LaTeX-safe text (accents, &, %, dashes), month macros, and venue names written as @string shortcuts when they match shortcuts.bib, exactly as 'bibfile add' writes them.\n\nThe format is recognized from the content. Entries are appended to -f <file> or the configured 'main_bib' (printed to stdout when neither is set); the existing text, @string definitions, @preamble and comments are left untouched. A record whose DOI or title is already in the target is skipped; a different work whose key is taken gets a collision suffix (a, b, ...).\n\nRIS: TY, AU/A1, ED/A2, TI/T1, T2/BT/JO/JF, T3, PY/Y1, DA, VL, IS, SP, EP, PB, CY, SN, DO, UR, KW, AB.\nCSL-JSON: an array of items (or one item) with type, author/editor, title, container-title, collection-title, issued, volume, issue, page, DOI, URL, ISBN, ISSN, publisher."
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
        long_about = "Merges all entries from <source.bib> into <target.bib>.\n\nEntries with matching citation keys or matching DOIs/titles are reconciled according to precedence rules, preserving richer metadata and resolving conflicting fields.\n\nIf <target.bib> is omitted, merges into -f <file> or the configured 'main_bib'."
    )]
    Merge {
        #[arg(
            help = "Source .bib file to merge from",
            long_help = "Source .bib file to merge from"
        )]
        source: String,
        #[arg(
            help = "Target .bib file (defaults to main_bib)",
            long_help = "Target .bib file (defaults to configured main_bib)",
            conflicts_with = "file"
        )]
        target: Option<String>,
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

    #[command(
        about = "Formatting & citation key standardization",
        long_about = "Commands for formatting and standardizing BibTeX files.\n\nAligns fields at column 15, applies canonical field ordering, normalizes venue names to @string macros, and standardizes citation keys."
    )]
    Format {
        #[command(subcommand)]
        action: crate::commands::format::FormatAction,
    },

    #[command(
        about = "Extract citations & compile with latexmk",
        long_about = "Extracts citations from a LaTeX manuscript (.tex), populates the target bibliography from source bibliographies (or configured main_bib), and runs latexmk to compile the document."
    )]
    Extract {
        #[arg(
            help = "LaTeX manuscript (.tex) file",
            long_help = "LaTeX manuscript (.tex) file to extract citations from"
        )]
        latex_file: String,
        #[arg(
            short = 's',
            long = "source",
            action = clap::ArgAction::Append,
            help = "Source .bib file(s) to draw entries from",
            long_help = "Source .bib file(s) to draw entries from (defaults to configured main_bib)"
        )]
        source: Vec<String>,
        #[arg(
            short = 'o',
            long = "output",
            help = "Output bibliography path",
            long_help = "Output bibliography path (defaults to <latex-file>.bib)"
        )]
        output: Option<String>,
        #[arg(
            long = "prune",
            help = "Prune target bib to cited entries only",
            long_help = "Prunes target bibliography down to ONLY entries cited in the document"
        )]
        prune: bool,
        #[arg(
            long = "no-compile",
            help = "Skip latexmk compilation pass",
            long_help = "Skips the latexmk compilation pass, only updating the target bibliography"
        )]
        no_compile: bool,
        #[arg(long = "global", help = "Use configured main bibliography")]
        global: bool,
        #[arg(long = "no-enrich", help = "Skip auto-enrichment on write")]
        no_enrich: bool,
        #[arg(
            long = "offline",
            help = "Run in offline mode without querying network"
        )]
        offline: bool,
        #[arg(long = "no-ai", help = "Disable AI semantic disambiguation")]
        no_ai: bool,
    },

    #[command(
        about = "Strict structural & syntax validation",
        long_about = "Performs strict structural, syntactic, and semantic validation on <file.bib>.\n\nChecks for:\n  - Unbalanced braces and quotes\n  - Missing required fields (author, title, year/date)\n  - Missing citation keys\n  - Duplicate citation keys within the database\n  - Unknown venue names that should use canonical @string macro shortcuts\n\nExits with status code 1 if errors are found. With --json, prints one JSON document ({file, ok, errors, warnings}) on stdout instead of the text report; the exit status is unchanged."
    )]
    Lint(crate::commands::lint::LintArgs),

    #[command(
        about = "Fix legacy syntax and normalize entries",
        long_about = "Repairs, cleans up, and normalizes <file.bib> so BibTeX can read it.\n\nFixes applied:\n  - Moves % comments from inside entries to just above the entry\n  - Drops repeated fields in an entry (BibTeX keeps the first); a differing repeat is kept as a comment\n  - Merges duplicate entries (identical, same DOI, or same title, type and authors) unless a core field conflicts: authors or editors in order, title, year, volume, number, pages, or the venue's edition (SODA_1999 vs SODA_2000), or when the DOI's record fits only one of them (looked up once, cached); such pairs are only reported. Nothing is lost: keywords are combined and overridden values kept as comments\n  - Keeps every @string (used or not) at the top, each after the macros it uses\n  - Moves crossref targets after the entries citing them\n  - Converts Unicode to standard LaTeX ({\\H{o}}, {\\'e}, --, $\\alpha$) and braces bare accents and math (Erd\\H{o}s -> Erd{\\H{o}}s, $N$ -> {$N$}) so BibTeX keeps their case; URL, DOI and file fields are left as they are
  - Braces names and acronyms in titles ({Lipschitz}, {NP}) so styles that lowercase titles keep them; new title words are looked up once on Wiktionary and cached in title_names.tsv in the config directory (editable)
  - Writes hyphenated surnames as Har{-}Peled (dblp's form) so BibTeX treats each as one name; first names keep their hyphen\n  - Removes empty fields and replaces stray '@' in comments with '(at)'
  - Converts legacy outer parentheses delimiters '@type(...)' to canonical '@type{...}'\n  - Upgrades single hyphens in page ranges to double hyphens / en-dashes\n  - Normalizes DOIs (stripping URL/scheme prefixes and unescaping underscores)\n  - Cleans escaped characters in URLs (e.g. unescaping \\%)\n  - Normalizes Unicode dashes in numbers\n\nReported, not changed: one-letter journal or booktitle values, characters with no LaTeX form, suspected duplicates, conflicting or undefined @string macros, macro cycles, missing crossref targets, keys equal up to case.\n\nOptionally strips deprecated crawler metadata fields (timestamp, bibsource, biburl, keyent) when --strip-junk-fields is explicitly passed.\n\nBy default the repaired bibliography is printed to stdout. Use -i (--in-place) to overwrite the file (a .bib.bak backup is kept unless --no-backup), or -o <file> to write elsewhere."
    )]
    Fix(crate::commands::fix::FixArgs),

    #[command(
        about = "Extract BibTeX from PDF (digital or scan)",
        long_about = "Extracts BibTeX metadata from a digital or scanned PDF paper.\n\nExtracts text using pdftotext, scans for DOI/arXiv identifiers, runs OCR (Gemini Vision or Tesseract) if scanned, and searches academic databases (CrossRef, DBLP). Attaches the PDF path in the 'file' field and formats the entry."
    )]
    Pdf {
        #[arg(help = "Path to PDF paper file", long_help = "Path to PDF paper file")]
        pdf_file: String,
        #[arg(
            short = 'o',
            long = "output",
            help = "Output bibliography file",
            long_help = "Output bibliography file to append extracted entry to"
        )]
        output: Option<String>,
        #[arg(long = "no-enrich", help = "Skip auto-enrichment on write")]
        no_enrich: bool,
        #[arg(long = "no-ai", help = "Bypass AI and force offline OCR")]
        no_ai: bool,
        #[arg(
            long = "versions",
            conflicts_with = "single",
            help = "Interactively select publication version"
        )]
        versions: bool,
        #[arg(
            long = "single",
            help = "Emit only the single best publication version"
        )]
        single: bool,
    },

    #[command(
        about = "Extract & audit references from paper PDF",
        long_about = "Extracts cited references from a PDF paper, resolves them against academic registries (CrossRef, DBLP, arXiv), and formats a canonical bibliography.\n\nOptionally runs an AI hallucination audit to flag fabricated DOIs, semantic title mismatches, and unindexed citations."
    )]
    Refs {
        #[arg(help = "Path to PDF paper file", long_help = "Path to PDF paper file")]
        pdf_file: String,
        #[arg(
            short = 's',
            long = "source",
            action = clap::ArgAction::Append,
            help = "Source .bib file(s) for local matching",
            long_help = "Source .bib file(s) to match citations against before network queries (defaults to configured main_bib)"
        )]
        source: Vec<String>,
        #[arg(
            short = 'o',
            long = "output",
            help = "Output bibliography file (- for stdout)",
            long_help = "Output bibliography file (defaults to <paper>_refs.bib); pass - to print entries to stdout"
        )]
        output: Option<String>,
        #[arg(
            long = "main",
            help = "Sync verified entries to main_bib",
            long_help = "Syncs verified novel entries into configured main_bib and enriches matching existing entries without altering their keys"
        )]
        main: bool,
        #[arg(
            long = "audit",
            help = "Audit citation integrity for AI artifacts",
            long_help = "Audit citation authenticity and detect AI-generated hallucinations"
        )]
        audit: bool,
        #[arg(
            long = "append",
            help = "Append to target bibliography",
            long_help = "Append extracted entries to target bibliography instead of overwriting"
        )]
        append: bool,
        #[arg(
            long = "offline",
            help = "Parse locally without network queries",
            long_help = "Parse references locally using heuristics without querying external APIs"
        )]
        offline: bool,
        #[arg(long = "no-enrich", help = "Skip auto-enrichment on write")]
        no_enrich: bool,
        #[arg(
            long = "no-ai",
            help = "Bypass AI and force offline heuristic parsing",
            long_help = "Bypasses Gemini AI batch citation parsing and forces deterministic heuristic parsing"
        )]
        no_ai: bool,
        #[arg(
            long = "force-ocr",
            help = "Force fresh OCR on tail pages",
            long_help = "Bypasses legacy embedded pdftotext stream and forces fresh 300 DPI OCR extraction"
        )]
        force_ocr: bool,
        #[arg(
            long = "log",
            help = "Append run metrics to JSONL log file",
            long_help = "Append structured JSON Lines metrics to log file"
        )]
        log: Option<String>,
    },

    #[command(
        about = "Mark citations as manually verified",
        long_about = "Marks one or more citation keys as manually verified (dider_audit = {MANUAL}), certifying un-indexable sources such as personal communications, archival records, or manuscripts."
    )]
    Verify {
        #[arg(required = true, num_args = 1.., help = "Citation keys to verify")]
        keys: Vec<String>,
        #[arg(short = 'f', long = "file", help = "Target bibliography file")]
        file: Option<String>,
        #[arg(long = "note", help = "Optional verification note")]
        note: Option<String>,
    },
}

pub async fn run(action: BibAction) -> anyhow::Result<()> {
    match action {
        BibAction::Add {
            source,
            keys,
            file,
            no_enrich,
        } => handle_add(source, keys, file, no_enrich).await,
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
        BibAction::Find { query, file } => handle_find(query, file).await,
        BibAction::Stats { file, json } => handle_stats(file, json).await,
        BibAction::Merge {
            source,
            target,
            file,
            no_enrich,
            verified_only,
            allow_unverified,
        } => {
            handle_merge(
                source,
                target,
                file,
                no_enrich,
                verified_only,
                allow_unverified,
            )
            .await
        }
        BibAction::Format { action } => crate::commands::format::run(action).await,
        BibAction::Extract {
            latex_file,
            source,
            output,
            prune,
            no_compile,
            global,
            no_enrich,
            offline,
            no_ai,
        } => {
            handle_extract(
                latex_file, source, output, prune, no_compile, global, no_enrich, offline, no_ai,
            )
            .await
        }
        BibAction::Lint(args) => crate::commands::lint::run(&args).await,
        BibAction::Fix(args) => crate::commands::fix::run(args).await,
        BibAction::Pdf {
            pdf_file,
            output,
            no_enrich,
            no_ai,
            versions,
            single,
        } => {
            crate::commands::pdf::run(
                &pdf_file,
                output.as_deref(),
                no_enrich,
                no_ai,
                versions,
                single,
            )
            .await
        }
        BibAction::Refs {
            pdf_file,
            source,
            output,
            main,
            audit,
            append,
            offline,
            no_enrich,
            no_ai,
            force_ocr,
            log,
        } => {
            // `-o -` prints to stdout instead of writing a file.
            let stdout = output.as_deref() == Some("-");
            let output = if stdout { None } else { output };
            handle_refs(
                &pdf_file, &source, output, main, audit, append, stdout, offline, no_enrich, no_ai,
                force_ocr, log,
            )
            .await
        }
        BibAction::Verify { keys, file, note } => {
            crate::commands::verify::run(&keys, file.as_deref(), note.as_deref()).await
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn handle_refs(
    pdf_file: &str,
    source: &[String],
    output: Option<String>,
    main: bool,
    audit: bool,
    append: bool,
    stdout: bool,
    offline: bool,
    no_enrich: bool,
    no_ai: bool,
    force_ocr: bool,
    log: Option<String>,
) -> anyhow::Result<()> {
    crate::commands::refs::run(
        pdf_file,
        source,
        output.as_deref(),
        main,
        audit,
        append,
        stdout,
        offline,
        no_enrich,
        no_ai,
        force_ocr,
        log.as_deref(),
    )
    .await
}

async fn handle_add(
    source: String,
    keys: Vec<String>,
    file: Option<String>,
    no_enrich: bool,
) -> anyhow::Result<()> {
    crate::commands::add::run(&source, &keys, file.as_deref(), no_enrich).await
}

async fn handle_find(query: Vec<String>, file: Option<String>) -> anyhow::Result<()> {
    crate::commands::find::run(&query, file.as_deref()).await
}

async fn handle_stats(file: Option<String>, json: bool) -> anyhow::Result<()> {
    crate::commands::stats::run(file.as_deref(), json).await
}

async fn handle_merge(
    source: String,
    target: Option<String>,
    file: Option<String>,
    no_enrich: bool,
    verified_only: bool,
    allow_unverified: bool,
) -> anyhow::Result<()> {
    crate::commands::merge::run(
        &source,
        target,
        file.as_deref(),
        no_enrich,
        verified_only,
        allow_unverified,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn handle_extract(
    latex_file: String,
    source: Vec<String>,
    output: Option<String>,
    prune: bool,
    no_compile: bool,
    global: bool,
    no_enrich: bool,
    offline: bool,
    no_ai: bool,
) -> anyhow::Result<()> {
    crate::commands::extract::run_bibfile_extract_opts(
        &latex_file,
        &source,
        output.as_deref(),
        prune,
        no_compile,
        global,
        no_enrich,
        offline,
        no_ai,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    #[derive(Parser, Debug)]
    struct Wrapper {
        #[command(subcommand)]
        action: BibAction,
    }

    #[test]
    fn test_bib_action_no_single_letter_f_alias() {
        let res = Wrapper::try_parse_from(["test", "f", "file", "refs.bib"]);
        assert!(res.is_err(), "single letter 'f' should not route to Format");
    }
}
