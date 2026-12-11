use clap::Subcommand;

#[derive(Subcommand, Debug, Clone)]
pub enum LatexAction {
    #[command(
        about = "Check \\cite citations in .tex against .bib",
        long_about = "Scans a LaTeX document (.tex) for all \\cite{...} commands and verifies that every cited key exists in the bibliography.\n\nUses the configured 'main_bib' by default, or an explicit bibliography passed with --bib.\n\nReports any missing citation keys and exits with a non-zero exit code if citations are unresolved."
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

    #[command(
        about = "Pre-submission check of a LaTeX paper",
        long_about = "Runs every pre-submission check of a LaTeX paper in one pass and ends with a single PASS/FAIL line:\n  1. Citations: \\cite keys across \\input/\\include files that the bibliography lacks (as 'latex check'); with -b, also entries nothing cites\n  2. Extraction: the minimal .bib of the cited entries, their crossref parents, and only the @string macros they reference (as 'latex extract', without enrichment)\n  3. Lint: the 'bibfile lint' rules applied to that extracted .bib\n  4. Registry audit: the 'dider audit' verification of the extracted entries (network; skipped with --no-audit or when requests are disabled, and reported as inconclusive when registries are unreachable)\n\nUses the configured 'main_bib' unless -b names the bibliography. Never modifies the .tex files or the bibliography read; the extracted .bib is written only with -o (an existing file is backed up to '<file>.bak').\n\nFails (non-zero exit) on missing citations, lint errors, or audit findings (fabricated DOIs, DOIs belonging to another record, identifiers resolving to a different work). Unused entries, lint warnings, and unverified entries are reported without failing."
    )]
    Preflight(crate::commands::preflight::PreflightArgs),
}

pub async fn run(action: LatexAction) -> anyhow::Result<()> {
    match action {
        LatexAction::Check { file, bib } => handle_check(file, bib).await,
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
        LatexAction::Preflight(args) => crate::commands::preflight::run(args).await,
    }
}

async fn handle_check(file: String, bib: Option<String>) -> anyhow::Result<()> {
    crate::commands::check_citations::run(&file, bib).await
}

async fn handle_fix_keys(file: String, bib: Option<String>) -> anyhow::Result<()> {
    crate::commands::fix_keys::run(&file, bib.as_deref()).await
}
