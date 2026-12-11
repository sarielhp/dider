use clap::Subcommand;

#[derive(Subcommand, Debug, Clone)]
pub enum LatexAction {
    #[command(
        about = "Check \\cite citations in .tex against .bib",
        long_about = "Scans a LaTeX document (.tex) for all \\cite{...} commands and verifies that every cited key exists in the bibliography.\n\nUses the configured 'main_bib' by default, or an explicit bibliography passed with --bib.\n\nReports any missing citation keys and exits with a non-zero exit code if citations are unresolved.\n\nWith --json, prints one JSON document ({tex_file, bib_file, total_citations, missing, ok}) on stdout instead of the text report; the exit status is unchanged."
    )]
    Check {
        #[arg(help = "LaTeX document (.tex) to audit")]
        file: String,
        #[arg(
            short = 'b',
            long,
            help = "Explicit bibliography file to check against",
            long_help = "Explicit bibliography file to check against (overrides main_bib)"
        )]
        bib: Option<String>,
        #[arg(long = "json", help = "Print the result as JSON on stdout")]
        json: bool,
    },

    #[command(
        about = "Extract minimal .bib for .tex document",
        long_about = "Extracts only the BibTeX entries cited in a LaTeX document (.tex), together with their crossref/xdata parents, from the configured 'main_bib' and writes them into a compact, self-contained .bib file.\n\nDefaults to 'extracted.bib' unless an output file is specified with -o (--output). Refuses to overwrite the configured main bibliography; an existing output file is backed up to '<output>.bak' first.\n\nA document carrying an embedded \\begin{thebibliography} is converted offline, without enrichment; use 'dider bibfile extract' for the full resolver pipeline."
    )]
    Extract {
        #[arg(
            help = "LaTeX document (.tex) to extract from",
            long_help = "LaTeX document (.tex) to extract citations from"
        )]
        file: String,
        #[arg(
            short = 'o',
            long = "output",
            help = "Output .bib file path",
            long_help = "Output .bib file path (default: extracted.bib)"
        )]
        output: Option<String>,
        #[arg(long = "no-enrich", help = "Skip auto-enrichment of extracted entries")]
        no_enrich: bool,
        #[arg(long = "offline", help = "Skip network queries (implies --no-enrich)")]
        offline: bool,
    },

    #[command(
        about = "Update \\cite keys in LaTeX document",
        long_about = "Updates \\cite{...} citation tags across the specified LaTeX document (.tex) using former-key comments from the bibliography (.bib).\n\nHandles multiple comma-separated keys inside \\cite, \\citep, \\citet, etc."
    )]
    FixKeys {
        #[arg(help = "LaTeX document (.tex) to update")]
        file: String,
        #[arg(
            short = 'b',
            long = "bib",
            help = "Bibliography file (.bib) to read",
            long_help = "Bibliography file (.bib) containing former-key comments (auto-detected if omitted)"
        )]
        bib: Option<String>,
    },
}

pub async fn run(action: LatexAction) -> anyhow::Result<()> {
    match action {
        LatexAction::Check { file, bib, json } => handle_check(file, bib, json).await,
        LatexAction::Extract {
            file,
            output,
            no_enrich,
            offline,
        } => {
            let opts = crate::commands::extract::LatexExtractOptions {
                no_enrich: no_enrich || offline,
                offline,
            };
            crate::commands::extract::run(&file, output, opts).await
        }
        LatexAction::FixKeys { file, bib } => handle_fix_keys(file, bib).await,
    }
}

async fn handle_check(file: String, bib: Option<String>, json: bool) -> anyhow::Result<()> {
    crate::commands::check_citations::run(&file, bib, json).await
}

async fn handle_fix_keys(file: String, bib: Option<String>) -> anyhow::Result<()> {
    crate::commands::fix_keys::run(&file, bib.as_deref()).await
}
