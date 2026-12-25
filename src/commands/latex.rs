use clap::Subcommand;

#[derive(Subcommand, Debug, Clone)]
pub enum LatexAction {
    #[command(
        about = "Check \\cite citations in .tex against .bib",
        long_about = "Scans a LaTeX document (.tex) for all \\cite{...} commands and verifies that every cited key exists in the bibliography.\n\nUses an explicit bibliography passed with --bib if given, else the .bib files the document declares in \\bibliography/\\addbibresource, else the configured 'main_bib'.\n\nReports any missing citation keys and exits with a non-zero exit code if citations are unresolved.\n\nWith --json, prints one JSON document ({tex_file, bib_file, total_citations, missing, ok}) on stdout instead of the text report; the exit status is unchanged."
    )]
    Check {
        #[arg(help = "LaTeX document (.tex) to audit")]
        file: String,
        #[arg(
            short = 'b',
            long,
            help = "Explicit bibliography file to check against",
            long_help = "Explicit bibliography file to check against (overrides the paper's own \\bibliography/\\addbibresource files; with neither, uses configured main_bib)"
        )]
        bib: Option<String>,
        #[arg(long = "json", help = "Print the result as JSON on stdout")]
        json: bool,
    },

    #[command(
        about = "Extract citations from .tex into .bib",
        long_about = "Extracts citations (including \\nocite{*}, crossref parents, and required @string macros) from a LaTeX manuscript (.tex) into a target bibliography (defaults to <latex-file>.bib, or -o <FILE>).\n\nHandles embedded \\begin{thebibliography} blocks automatically. Pass --compile to run latexmk afterward. Use global --offline or --no-ai to disable network or AI."
    )]
    Extract {
        #[arg(
            help = "LaTeX manuscript (.tex) file",
            long_help = "LaTeX manuscript (.tex) file to extract citations from"
        )]
        file: String,
        #[arg(
            long = "source",
            action = clap::ArgAction::Append,
            help = "Source .bib file(s) to draw entries from",
            long_help = "Source .bib file(s) to draw entries from (defaults to the paper's declared \\bibliography/\\addbibresource files when distinct from the output target, else configured main_bib)"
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
            long = "compile",
            help = "Run latexmk compilation pass afterward",
            long_help = "Runs latexmk after updating the target bibliography"
        )]
        compile: bool,
        #[arg(long = "global", help = "Use configured main bibliography")]
        global: bool,
        #[arg(long = "no-enrich", help = "Skip auto-enrichment on write")]
        no_enrich: bool,
    },

    #[command(
        about = "Re-key paper .bib and/or \\cite keys",
        long_about = "Re-keys the bibliography of a LaTeX paper and rewrites its \\cite keys in one step.\n\nBy default, re-keys the .bib files named by \\bibliography/\\addbibresource (or given with -b) and updates every \\cite in the paper and its \\input files atomically (saving <file>.bak unless --no-backup).\n\nPass --tex-only to leave the .bib unchanged and update \\cite keys from existing '% former-key:' comments (for a paper sharing an already re-keyed .bib file)."
    )]
    Rekey {
        #[arg(help = "LaTeX document (.tex) to update")]
        file: String,
        #[arg(
            short = 'b',
            long = "bib",
            help = "Bibliography file (repeatable)",
            long_help = "Bibliography file (.bib) to re-key (or read former-key comments from with --tex-only); repeat for several files"
        )]
        bib: Vec<String>,
        #[arg(
            long = "key-style",
            conflicts_with = "tex_only",
            help = "Key style (specs, bbt, alpha, ...)",
            long_help = "Key style to use (specs, bbt, alpha, author_year, emacs, or custom pattern)"
        )]
        key_style: Option<String>,
        #[arg(
            long = "tex-only",
            help = "Only update \\cite from former-key lines",
            long_help = "Leave the bibliography unchanged and rewrite \\cite keys from '% former-key:' comments"
        )]
        tex_only: bool,
        #[arg(
            short = 'c',
            long = "dry-run",
            help = "Print old -> new keys; modify nothing",
            long_help = "Print the old -> new key mapping and the files that would change; write nothing"
        )]
        dry_run: bool,
        #[arg(long = "no-backup", help = "Skip creating .bak files")]
        no_backup: bool,
    },

    #[command(
        about = "Pre-submission check of a LaTeX paper",
        long_about = "Runs every pre-submission check of a LaTeX paper in one pass and ends with a single PASS/FAIL line:\n  1. Citations: \\cite keys across \\input/\\include files that the bibliography lacks\n  2. Extraction: minimal .bib of cited entries, crossref parents, and referenced @string macros\n  3. Lint: 'clean lint' rules applied to that extracted .bib\n  4. Registry audit: 'clean audit' verification and publisher update check (skipped with --no-audit)\n\nNever modifies the .tex files or the bibliography read; the extracted .bib is written only with -o."
    )]
    Preflight(crate::commands::preflight::PreflightArgs),
}

pub async fn run(action: LatexAction) -> anyhow::Result<()> {
    let policy = crate::transport::current_policy();
    let offline = !policy.can_request_online();
    let no_ai = !policy.can_request_ai();

    match action {
        LatexAction::Check { file, bib, json } => {
            crate::commands::check_citations::run(&file, bib, json)
        }
        LatexAction::Extract {
            file,
            source,
            output,
            prune,
            compile,
            global,
            no_enrich,
        } => {
            let opts = crate::commands::extract::ExtractOptions {
                prune,
                no_compile: !compile,
                is_global: global,
                no_enrich: no_enrich || offline,
                offline,
                no_ai,
            };
            crate::commands::extract::run_extract(&file, &source, output.as_deref(), opts).await
        }
        LatexAction::Rekey {
            file,
            bib,
            key_style,
            tex_only,
            dry_run,
            no_backup,
        } => {
            if tex_only {
                if bib.len() > 1 {
                    anyhow::bail!(
                        "'dider latex rekey --tex-only' accepts at most one -b/--bib file."
                    );
                }
                crate::commands::fix_keys_one::run_with_options(
                    &file,
                    bib.first().map(String::as_str),
                    dry_run,
                    no_backup,
                )
            } else {
                let opts = crate::commands::fix_keys::FixKeysOptions {
                    bibs: bib,
                    key_style,
                    dry_run,
                    no_backup,
                };
                crate::commands::fix_keys::run(&file, opts)
            }
        }
        LatexAction::Preflight(args) => crate::commands::preflight::run(args).await,
    }
}
