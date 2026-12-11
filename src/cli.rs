use clap::builder::styling::{AnsiColor, Effects, Styles};
use clap::{Parser, Subcommand};

use crate::commands;
use crate::examples;

pub fn cli_styles() -> Styles {
    Styles::styled()
        .header(AnsiColor::Green.on_default() | Effects::BOLD)
        .usage(AnsiColor::Green.on_default() | Effects::BOLD)
        .literal(AnsiColor::Cyan.on_default() | Effects::BOLD)
        .placeholder(AnsiColor::Yellow.on_default())
        .error(AnsiColor::Red.on_default() | Effects::BOLD)
        .valid(AnsiColor::Green.on_default() | Effects::BOLD)
}

#[derive(Parser, Debug)]
#[command(name = "dider")]
// The root short help puts the tagline directly above the usage line (no
// blank line) to stay within 21 lines; -H prints the long description.
#[command(
    about = "A unified CLI tool for BibTeX bibliographies",
    long_about = "dider is a high-performance command-line utility for working with BibTeX bibliography files and LaTeX manuscripts.\n\nIt provides unified workflows for:\n  - Configuration management (default bibliography, shortcuts, API keys)\n  - Bibliography & entry management (adding, searching, merging, and entry stats)\n  - Indentation, column alignment, canonical field ordering, and deterministic key generation\n  - 3-tier progressive metadata enrichment and full-text PDF paper downloading\n  - LaTeX manuscript synchronization (citation checking, extraction, and key renaming)\n  - Strict syntactic, structural, and venue macro linting\n",
    help_template = "{before-help}{about-with-newline}{usage-heading} {usage}\n\n{all-args}{after-help}"
)]
#[command(version, disable_help_subcommand = true, disable_help_flag = true)]
#[command(styles = cli_styles())]
pub struct Cli {
    #[arg(
        short = 'h',
        global = true,
        action = clap::ArgAction::Help,
        help = "Print help"
    )]
    help_short: Option<bool>,

    #[arg(
        id = "help",
        short = 'H',
        long = "help",
        global = true,
        action = clap::ArgAction::HelpLong,
        help = "Print detailed help"
    )]
    help_long: Option<bool>,

    #[arg(
        short = 'E',
        long = "examples",
        global = true,
        help = "Show practical usage examples"
    )]
    pub examples: bool,

    #[arg(long, help = "Parser engine: biblatex or nom", env = "DIDER_PARSER")]
    pub parser: Option<String>,

    #[arg(
        long = "cache",
        help = "Enable persistent query and OCR cache",
        conflicts_with = "no_cache"
    )]
    pub cache: bool,

    #[arg(long = "no-cache", help = "Bypass persistent network cache")]
    pub no_cache: bool,

    #[arg(
        long = "refresh-cache",
        help = "Refresh cached responses from upstream"
    )]
    pub refresh_cache: bool,

    #[arg(long = "nocfg", help = "Ignore config, AI keys, and local DBLP")]
    pub nocfg: bool,

    #[command(subcommand)]
    pub command: Option<Commands>,
}

#[derive(Subcommand, Debug)]
pub enum Commands {
    #[command(
        name = "audit",
        about = "Audit and triage bibliography",
        long_about = "Comprehensive bibliography audit: normalizes syntax, removes duplicate entries (same DOI, or same title, type, and year), verifies DOIs/arXiv IDs against academic registries, flags fabricated citations and semantic mismatches, enriches verified entries, flags retracted or corrected papers from Crossref update notices (incl. Retraction Watch; recorded in dider_update), and partitions the file into Verified, Unverified, and Quarantined blocks.\n\nModifies the file in place by default, saving the previous version to <file>.bak (revert with 'dider undo <file>').\n\nWith --json, the report is printed as one JSON document on stdout instead of text (a --dry-run then prints no BibTeX preview); the bibliography written and the exit status are the same as without --json."
    )]
    Audit(commands::audit::AuditArgs),

    // Thirteen subcommands: the short help drops the one-line description
    // (shown by `dider -h`) to stay within 21 lines; -H prints it in full.
    #[command(
        name = "bibfile",
        about = "Bibliography & entry management commands",
        help_template = "{before-help}{usage-heading} {usage}\n\n{all-args}{after-help}",
        before_long_help = "Commands for managing entries in your primary bibliography and external .bib files.\n\nSupports adding entries by DOI/arXiv/URL, importing and exporting RIS and CSL-JSON, searching entries by keywords, generating database statistics, and merging bibliographies."
    )]
    Bibfile {
        #[command(subcommand)]
        action: commands::bib::BibAction,
    },

    #[command(
        name = "config",
        about = "Configuration & persistent preferences",
        long_about = "Manage user configuration stored at ~/.config/dider/config.toml.\n\nConfigure primary bibliography files, venue shortcut dictionaries, AI feature toggles, web search providers, and citation key formatting patterns."
    )]
    Config {
        #[command(subcommand)]
        action: commands::config::ConfigAction,
    },

    #[command(
        name = "enrich",
        override_usage = "dider enrich [OPTIONS] <FILE>\n       dider enrich [OPTIONS] <COMMAND>",
        about = "Metadata enrichment and PDF asset fetching",
        long_about = "Commands for enriching incomplete BibTeX entries with missing fields and downloading full-text PDF papers.\n\nRunning 'dider enrich <file>' directly is shorthand for 'dider enrich metadata <file>'. It inspects each entry in <file>, queries online academic databases (DBLP, Crossref, arXiv, OpenAlex) to discover missing metadata (DOIs, URLs, publication venues, volume, issue, and pages), and prints the enriched BibTeX to stdout (or overwrites the file in place with -i).\n\nUses a 3-tier progressive enrichment architecture combining direct academic APIs, web search DOI discovery, and AI semantic disambiguation."
    )]
    Enrich {
        #[command(subcommand)]
        action: commands::enrich::EnrichAction,
    },

    #[command(
        name = "latex",
        about = "LaTeX synchronization & citation auditing",
        long_about = "Commands for synchronizing LaTeX manuscripts with BibTeX bibliographies.\n\nAudits \\cite citations for missing entries, extracts minimal self-contained bibliographies, re-keys a paper's bibliography together with its \\cite keys, updates \\cite references following citation key changes, and runs a combined read-only pre-submission check (preflight)."
    )]
    Latex {
        #[command(subcommand)]
        action: commands::latex::LatexAction,
    },

    #[command(
        name = "undo",
        about = "Swap a file with its <file>.bak backup",
        long_about = "Reverts the last write dider made to <file> by restoring <file>.bak. Every command that rewrites an existing file, in place or through -o (audit, bibfile add/export -o/extract/fix/import/merge/pdf/refs/verify, bibfile format file/keys, enrich, latex extract/fix-keys/fix-keys-one/preflight -o) first saves the previous version there, replacing any older backup; a rewrite that changes nothing keeps the existing backup.\n\nThe two files are exchanged atomically, so the replaced version moves into <file>.bak and running undo again switches back. Symlinks are followed: the backup beside the link's target is used and the link itself is kept.\n\nIf <file> is missing, <file>.bak is moved into its place. If both hold the same bytes, nothing changes. Without a backup, undo fails with a non-zero exit.\n\nOnly one level is kept. A run with --no-backup leaves <file>.bak as it was, so a later undo skips that run and reverts to the version before the earlier backed-up write."
    )]
    Undo(commands::undo::UndoArgs),
}

pub async fn run_cli() -> anyhow::Result<()> {
    let raw_args: Vec<String> = std::env::args().collect();
    run_cli_with_args(&raw_args).await
}

pub async fn run_cli_with_args(raw_args: &[String]) -> anyhow::Result<()> {
    let processed_args = preprocess_args(raw_args);

    let has_examples_flag = raw_args.iter().any(|a| a == "-E" || a == "--examples");

    let cli = match Cli::try_parse_from(&processed_args) {
        Ok(c) => c,
        Err(e) => {
            if has_examples_flag {
                run_examples_from_args(&processed_args);
                return Ok(());
            }
            e.exit();
        }
    };

    if cli.examples {
        run_examples_from_args(&processed_args);
        return Ok(());
    }

    crate::config::set_nocfg(cli.nocfg);
    if cli.nocfg {
        crate::transport::set_global_policy(crate::transport::RequestPolicy::default());
    }
    if cli.cache {
        crate::transport::set_global_no_cache(false);
    }
    if cli.no_cache {
        crate::transport::set_global_no_cache(true);
    }
    if cli.refresh_cache {
        crate::transport::set_global_refresh_cache(true);
    }

    apply_parser_engine(cli.parser.as_deref());

    if let Some(cmd) = cli.command {
        dispatch_command(cmd).await
    } else {
        use clap::CommandFactory;
        Cli::command().print_help()?;
        std::process::exit(2);
    }
}

pub fn run_examples_from_args(args: &[String]) {
    // Keep only command-path tokens: drop flags and the value that follows a
    // bare `--parser` (`--parser=nom` is a single token and needs no skip).
    let mut tokens: Vec<&str> = Vec::new();
    let mut skip_value = false;
    for a in args.iter().skip(1).map(String::as_str) {
        if skip_value {
            skip_value = false;
            continue;
        }
        if a == "--parser" {
            skip_value = true;
            continue;
        }
        if !a.starts_with('-') {
            tokens.push(a);
        }
    }

    if !examples::dispatch(&tokens) {
        examples::run_root();
    }
}

fn command_start_index(raw_args: &[String]) -> usize {
    let mut i = 1;
    while i < raw_args.len() {
        let arg = raw_args[i].as_str();
        if arg == "--parser" {
            i += 2;
            continue;
        }
        if arg.starts_with('-') {
            i += 1;
            continue;
        }
        return i;
    }
    raw_args.len()
}

pub fn preprocess_args(raw_args: &[String]) -> Vec<String> {
    if raw_args.len() < 3 {
        return raw_args.to_vec();
    }

    let cmd_idx = command_start_index(raw_args);
    let mut new_args = Vec::with_capacity(raw_args.len() + 1);
    new_args.push(raw_args[0].clone());

    let mut i = 1;
    while i < raw_args.len() {
        let curr = &raw_args[i];
        new_args.push(curr.clone());

        // Only a token in the subcommand slot may receive a default
        // subcommand: `enrich` directly after the binary (or leading flags),
        // `format` directly after a leading `bibfile`. A positional that merely
        // equals one of these words (e.g. `bibfile find enrich`) passes through.
        let in_subcommand_slot = (curr == "enrich" && i == cmd_idx)
            || (curr == "format" && i == cmd_idx + 1 && raw_args[cmd_idx] == "bibfile");
        if in_subcommand_slot && i + 1 < raw_args.len() {
            let next = &raw_args[i + 1];
            if should_insert_default_subcmd(curr, next) {
                let sub = if curr == "format" { "file" } else { "metadata" };
                new_args.push(sub.to_string());
            }
        } else if curr == "bibfile" && i == cmd_idx && i + 3 < raw_args.len() {
            let subcmd = &raw_args[i + 3];
            let accepts_file = matches!(
                subcmd.as_str(),
                "add" | "import" | "find" | "stats" | "merge"
            );
            if (raw_args[i + 1] == "-f" || raw_args[i + 1] == "--file")
                && !subcmd.starts_with('-')
                && accepts_file
            {
                let file_flag = raw_args[i + 1].clone();
                let file_val = raw_args[i + 2].clone();
                let subcmd_str = raw_args[i + 3].clone();
                new_args.push(subcmd_str);
                i += 4;
                while i < raw_args.len() {
                    new_args.push(raw_args[i].clone());
                    i += 1;
                }
                new_args.push(file_flag);
                new_args.push(file_val);
                break;
            }
        }
        i += 1;
    }

    new_args
}

pub fn is_meta_flag(arg: &str) -> bool {
    matches!(
        arg,
        "-h" | "-H" | "--help" | "help" | "-V" | "--version" | "-E" | "--examples"
    )
}

pub fn should_insert_default_subcmd(cmd: &str, next_arg: &str) -> bool {
    if is_meta_flag(next_arg) {
        return false;
    }
    if cmd == "format" && (next_arg == "file" || next_arg == "keys") {
        return false;
    }
    if cmd == "enrich"
        && (next_arg == "metadata" || next_arg == "download" || next_arg == "versions")
    {
        return false;
    }
    true
}

fn apply_parser_engine(parser_opt: Option<&str>) {
    if let Some(p) = parser_opt {
        if let Ok(engine) = crate::parser::Engine::from_str(p) {
            crate::parser::set_engine(engine);
        } else {
            eprintln!(
                "Warning: Unknown parser '{}'. Defaulting to auto engine.",
                p
            );
        }
    }
}

async fn dispatch_command(cmd: Commands) -> anyhow::Result<()> {
    match cmd {
        Commands::Audit(args) => commands::audit::run(args).await,
        Commands::Bibfile { action } => commands::bib::run(action).await,
        Commands::Config { action } => commands::config::run(action).await,
        Commands::Enrich { action } => commands::enrich::run(action).await,
        Commands::Latex { action } => commands::latex::run(action).await,
        Commands::Undo(args) => commands::undo::run(&args.file),
    }
}

#[cfg(test)]
#[path = "cli_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "cli_examples_tests.rs"]
mod examples_tests;

#[cfg(test)]
#[path = "cli_help_tests.rs"]
mod help_tests;

#[cfg(test)]
#[path = "cli_flags_tests.rs"]
mod flags_tests;

#[cfg(test)]
#[path = "cli_invariants_tests.rs"]
mod invariants_tests;
