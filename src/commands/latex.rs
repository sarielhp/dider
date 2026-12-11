use clap::Subcommand;

#[derive(Subcommand, Debug, Clone)]
pub enum LatexAction {
    #[command(
        about = "Check \\cite citations in .tex against .bib",
        long_about = "Scans a LaTeX document (.tex) for all \\cite{...} commands and verifies that every cited key exists in the bibliography.\n\nUses an explicit bibliography passed with --bib if given, else the .bib files the document declares in \\bibliography/\\addbibresource (all of them together; a declared file that cannot be found in the document tree is an error naming it), else the configured 'main_bib' that 'latex extract' reads (the global main_bib, else the project one).\n\nReports any missing citation keys and exits with a non-zero exit code if citations are unresolved.\n\nWith --json, prints one JSON document ({tex_file, bib_file, total_citations, missing, ok}) on stdout instead of the text report; the exit status is unchanged."
    )]
    Check {
        #[arg(help = "LaTeX document (.tex) to audit")]
        file: String,
        #[arg(
            short = 'b',
            long,
            help = "Explicit bibliography file to check against",
            long_help = "Explicit bibliography file to check against (overrides the paper's own \\bibliography/\\addbibresource files, the default without -b; with neither, the configured main_bib that latex extract reads: the global main_bib, else the project one)"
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
        about = "Re-key paper's .bib files and its \\cite keys",
        long_about = "Re-keys the bibliography of a LaTeX paper and rewrites its \\cite keys in one step.\n\nThe .bib files are the ones named by \\bibliography{...} or \\addbibresource{...} in the document or the files it \\input's (only files inside the document's directory), or those given with -b. Each is re-keyed exactly as 'dider bibfile format keys -i' does, recording every old key as a '% former-key:' comment; @string definitions, @preamble, comments and macro references are kept. Then every \\cite, \\citep, \\parencite, ... in the document and its \\input files is rewritten to the new keys.\n\nAll files are computed first and written together: if anything fails (a parse error, two .bib files producing the same key, a write error), no file is changed. Each changed file's previous version is saved to <file>.bak (revert with 'dider undo <file>') unless --no-backup is given. Running it again changes nothing.\n\nThe globally configured main bibliography is never re-keyed through discovery; pass it with -b to re-key it on purpose. Other papers sharing a re-keyed .bib file can then be updated with 'dider latex fix-keys-one'."
    )]
    FixKeys {
        #[arg(help = "LaTeX document (.tex) to update")]
        file: String,
        #[arg(
            short = 'b',
            long = "bib",
            help = "Bibliography file to re-key (repeatable)",
            long_help = "Bibliography file (.bib) to re-key; repeat for several files (default: the files named by \\bibliography or \\addbibresource)"
        )]
        bib: Vec<String>,
        #[arg(
            short = 's',
            long,
            help = "Key style (specs, bbt, alpha, ...)",
            long_help = "Key style to use (specs, bbt, alpha, author_year, emacs, or custom pattern)"
        )]
        key_style: Option<String>,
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
        about = "Update \\cite keys from former-key comments",
        long_about = "Updates \\cite{...} citation tags across the specified LaTeX document (.tex) and its \\input files using the '% former-key:' comments already in the bibliography (.bib); the bibliography itself is not changed.\n\nUse it for a paper whose .bib file was re-keyed elsewhere, e.g. by 'dider bibfile format keys -i' or by 'dider latex fix-keys' on another paper sharing the file.\n\nHandles multiple comma-separated keys inside \\cite, \\citep, \\citet, etc."
    )]
    FixKeysOne {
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
        long_about = "Runs every pre-submission check of a LaTeX paper in one pass and ends with a single PASS/FAIL line:\n  1. Citations: \\cite keys across \\input/\\include files that the bibliography lacks (as 'latex check'); with -b or the paper's own declared bibliography, also entries nothing cites\n  2. Extraction: the minimal .bib of the cited entries, their crossref parents, and only the @string macros they reference (as 'latex extract', without enrichment)\n  3. Lint: the 'bibfile lint' rules applied to that extracted .bib\n  4. Registry audit: the 'dider audit' verification of the extracted entries and its publisher update check (network; skipped with --no-audit or when requests are disabled, and reported as inconclusive when registries are unreachable)\n\nUses -b if given, else the .bib files the document declares in \\bibliography/\\addbibresource (a declared file that cannot be found in the document tree is an error naming it), else the configured 'main_bib'. Never modifies the .tex files or the bibliography read; the extracted .bib is written only with -o (an existing file is backed up to '<file>.bak').\n\nFails (non-zero exit) on missing citations, lint errors, or audit findings (fabricated DOIs, DOIs belonging to another record, identifiers resolving to a different work, retractions, withdrawals and expressions of concern, also ones an earlier audit recorded in dider_update). Unused entries, lint warnings, unverified entries, and corrections or errata are reported without failing."
    )]
    Preflight(crate::commands::preflight::PreflightArgs),
}

pub async fn run(action: LatexAction) -> anyhow::Result<()> {
    match action {
        LatexAction::Check { file, bib, json } => handle_check(file, bib, json),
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
        LatexAction::FixKeys {
            file,
            bib,
            key_style,
            dry_run,
            no_backup,
        } => {
            let opts = crate::commands::fix_keys::FixKeysOptions {
                bibs: bib,
                key_style,
                dry_run,
                no_backup,
            };
            crate::commands::fix_keys::run(&file, opts)
        }
        LatexAction::FixKeysOne { file, bib } => handle_fix_keys_one(file, bib),
        LatexAction::Preflight(args) => crate::commands::preflight::run(args).await,
    }
}

fn handle_check(file: String, bib: Option<String>, json: bool) -> anyhow::Result<()> {
    crate::commands::check_citations::run(&file, bib, json)
}

fn handle_fix_keys_one(file: String, bib: Option<String>) -> anyhow::Result<()> {
    crate::commands::fix_keys_one::run(&file, bib.as_deref())
}
