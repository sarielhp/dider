use clap::Subcommand;

#[derive(Subcommand, Debug, Clone)]
pub enum PdfAction {
    #[command(
        about = "Extract BibTeX from PDF (digital or scan)",
        long_about = "Extracts BibTeX metadata from a digital or scanned PDF paper.\n\nExtracts text using pdftotext, scans for DOI/arXiv identifiers, runs OCR (Gemini Vision or Tesseract) if scanned, and searches academic databases (CrossRef, DBLP). Attaches the PDF path in the 'file' field and formats the entry. Use global --no-ai or --offline to bypass AI/network."
    )]
    Cite {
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
        long_about = "Extracts cited references from a PDF paper, resolves them against academic registries (CrossRef, DBLP, arXiv), and formats a canonical bibliography.\n\nOptionally runs an AI hallucination audit to flag fabricated DOIs, semantic title mismatches, and unindexed citations. Use global --offline or --no-ai to disable network or AI."
    )]
    Refs {
        #[arg(help = "Path to PDF paper file", long_help = "Path to PDF paper file")]
        pdf_file: String,
        #[arg(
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
        #[arg(long = "no-enrich", help = "Skip auto-enrichment on write")]
        no_enrich: bool,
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
        about = "Download PDF papers for entries",
        long_about = "Parses <file.bib> and downloads full-text PDFs for each entry into <target_dir> (created if missing).\n\nResolves open-access PDFs via Unpaywall and OpenAlex (by DOI), arXiv (eprint, arXiv DOI, or arxiv.org URL), and the entry's url field when it links a .pdf file.\n\nSaves each file as <key>.pdf. Skips existing non-empty files unless --overwrite is given. Exits non-zero if any entry fails."
    )]
    Fetch {
        #[arg(help = "Path to .bib file")]
        file: String,
        #[arg(help = "Target directory to save downloaded PDFs")]
        target: String,
        #[arg(
            short = 't',
            long,
            default_value_t = 5,
            help = "Concurrent download threads"
        )]
        threads: usize,
        #[arg(long, default_value_t = 25, help = "HTTP download timeout in seconds")]
        timeout: u64,
        #[arg(long, help = "Overwrite existing PDF files")]
        overwrite: bool,
    },
}

pub async fn run(action: PdfAction) -> anyhow::Result<()> {
    let policy = crate::transport::current_policy();
    let offline = !policy.can_request_online();
    let no_ai = !policy.can_request_ai();

    match action {
        PdfAction::Cite {
            pdf_file,
            output,
            no_enrich,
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
        PdfAction::Refs {
            pdf_file,
            source,
            output,
            main,
            audit,
            append,
            no_enrich,
            force_ocr,
            log,
        } => {
            // `-o -` prints to stdout instead of writing a file.
            let stdout = output.as_deref() == Some("-");
            let output = if stdout { None } else { output.as_deref() };
            crate::commands::refs::run(&crate::commands::refs::RefsArgs {
                pdf_file: &pdf_file,
                source: &source,
                output,
                main,
                audit,
                append,
                stdout,
                offline,
                no_enrich,
                no_ai,
                force_ocr,
                log: log.as_deref(),
            })
            .await
        }
        PdfAction::Fetch {
            file,
            target,
            threads,
            timeout,
            overwrite,
        } => crate::commands::download::run(&file, &target, threads, timeout, overwrite).await,
    }
}
