use clap::builder::styling::{AnsiColor, Effects, Styles};
use clap::{Parser, Subcommand, ValueEnum};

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

#[derive(ValueEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum CacheMode {
    On,
    Off,
    Refresh,
}

#[derive(Parser, Debug)]
#[command(name = "dider")]
// The root short help puts the tagline directly above the usage line (no
// blank line) to stay within 21 lines; -H prints the long description.
#[command(
    about = "A unified CLI tool for BibTeX bibliographies",
    long_about = "dider is a high-performance command-line utility for working with BibTeX bibliography files and LaTeX manuscripts.\n\nIt provides unified workflows for:\n  - Bibliography and entry management (add, pull, import, export, find, stats, merge)\n  - Cleaning, linting, formatting, enriching, auditing, and verifying .bib files\n  - PDF ingestion, cited-reference extraction, and batch PDF downloading\n  - LaTeX manuscript synchronization (check, extract, rekey, preflight)\n  - Configuration, local DBLP mirror, and persistent query cache\n  - Interactive local-paper and command navigator (tui) and atomic undo\n",
    help_template = "{before-help}{about-with-newline}{usage-heading} {usage}\n{all-args}{after-help}"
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
        value_enum,
        hide_possible_values = true,
        help = "Cache mode: on, off, or refresh",
        long_help = "Persistent query and OCR cache mode: on, off, or refresh (re-fetch upstream and update cache)"
    )]
    pub cache: Option<CacheMode>,

    #[arg(long = "offline", help = "Disable all network requests")]
    pub offline: bool,

    #[arg(long = "no-ai", help = "Disable AI/Gemini assistance")]
    pub no_ai: bool,

    #[arg(long = "nocfg", help = "Ignore config, AI keys, and local DBLP")]
    pub nocfg: bool,

    #[command(subcommand)]
    pub command: Option<Commands>,
}

#[derive(Subcommand, Debug)]
pub enum Commands {
    #[command(
        name = "bib",
        about = "Library and entry management",
        before_long_help = "Commands for managing entries in your primary bibliography and external .bib files.\n\nSupports adding entries by DOI/arXiv/zbMATH/URL, pulling keys from main_bib, importing and exporting RIS and CSL-JSON, searching entries, computing coverage statistics, and merging bibliographies."
    )]
    Bib {
        #[command(subcommand)]
        action: commands::bib::BibAction,
    },

    #[command(
        name = "clean",
        about = "Lint, fix, format, enrich, and audit .bib",
        long_about = "Commands for validating, repairing, formatting, enriching, auditing, and verifying BibTeX files.\n\nAll transforming commands default to a safe stdout/preview mode: pass -i (--in-place) to overwrite the file (saving <file>.bak unless --no-backup), or -o <file> to write elsewhere."
    )]
    Clean {
        #[command(subcommand)]
        action: commands::clean::CleanAction,
    },

    #[command(
        name = "pdf",
        about = "Extract BibTeX/refs and download PDFs",
        long_about = "Commands for working with PDF papers: extracting BibTeX metadata for a paper (cite), extracting and optionally auditing its cited references (refs), and batch-downloading PDFs for bibliography entries (fetch)."
    )]
    Pdf {
        #[command(subcommand)]
        action: commands::pdf_cli::PdfAction,
    },

    #[command(
        name = "latex",
        about = "LaTeX citation sync and preflight checks",
        long_about = "Commands for synchronizing LaTeX manuscripts with BibTeX bibliographies.\n\nAudits \\cite citations for missing entries, extracts minimal self-contained bibliographies (optionally running latexmk with --compile), re-keys bibliographies and/or \\cite tags, and runs a combined read-only pre-submission check (preflight)."
    )]
    Latex {
        #[command(subcommand)]
        action: commands::latex::LatexAction,
    },

    #[command(
        name = "config",
        about = "Configuration and local databases",
        long_about = "Manage user configuration stored at ~/.config/dider/config.toml.\n\nConfigure primary bibliography files, venue shortcut dictionaries, AI feature toggles, web search providers, citation key formatting patterns, local DBLP mirror, and persistent query cache."
    )]
    Config {
        #[command(subcommand)]
        action: commands::config::ConfigAction,
    },

    #[command(
        name = "tui",
        about = "Interactive task & command navigator",
        long_about = "Launches an interactive terminal UI for navigating local paper workflows (preflight, audit, check, extract, fix, enrich, format, rekey, undo) and exploring all dider commands and options with a live command preview."
    )]
    Tui,

    #[command(
        name = "undo",
        about = "Swap a file with its <file>.bak backup",
        long_about = "Reverts the last write dider made to <file> by restoring <file>.bak.\n\nThe two files are exchanged atomically, so the replaced version moves into <file>.bak and running undo again switches back. Symlinks are followed: the backup beside the link's target is used and the link itself is kept.\n\nIf <file> is missing, <file>.bak is moved into its place. If both hold the same bytes, nothing changes. Without a backup, undo fails with a non-zero exit."
    )]
    Undo(commands::undo::UndoArgs),
}

pub async fn run_cli() -> anyhow::Result<()> {
    let raw_args: Vec<String> = std::env::args().collect();
    run_cli_with_args(&raw_args).await
}

pub async fn run_cli_with_args(raw_args: &[String]) -> anyhow::Result<()> {
    let has_examples_flag = raw_args.iter().any(|a| a == "-E" || a == "--examples");

    let cli = match Cli::try_parse_from(raw_args) {
        Ok(c) => c,
        Err(e) => {
            if has_examples_flag {
                run_examples_from_args(raw_args);
                return Ok(());
            }
            e.exit();
        }
    };

    if cli.examples {
        run_examples_from_args(raw_args);
        return Ok(());
    }

    apply_global_policy(&cli);
    apply_parser_engine(cli.parser.as_deref());

    let tui_cfg = crate::tui::model::TuiLaunchConfig {
        offline: cli.offline,
        no_ai: cli.no_ai,
        cache: cli.cache,
        nocfg: cli.nocfg,
        parser: cli.parser.clone(),
    };

    if let Some(cmd) = cli.command {
        dispatch_command(cmd, tui_cfg).await
    } else {
        use std::io::IsTerminal;
        if std::io::stdin().is_terminal() && std::io::stdout().is_terminal() {
            crate::tui::run(tui_cfg)
        } else {
            use clap::CommandFactory;
            Cli::command().print_help()?;
            std::process::exit(2);
        }
    }
}

fn apply_global_policy(cli: &Cli) {
    crate::config::set_nocfg(cli.nocfg);
    if cli.nocfg {
        crate::transport::set_global_policy(crate::transport::RequestPolicy::default());
    }
    match cli.cache {
        Some(CacheMode::On) => crate::transport::set_global_no_cache(false),
        Some(CacheMode::Off) => crate::transport::set_global_no_cache(true),
        Some(CacheMode::Refresh) => crate::transport::set_global_refresh_cache(true),
        None => {}
    }
    if cli.offline {
        crate::transport::set_global_offline(true);
    }
    if cli.no_ai {
        crate::transport::set_global_allow_ai(false);
    }
}

pub fn run_examples_from_args(args: &[String]) {
    // Keep only command-path tokens: drop flags and the value that follows
    // bare `--parser` or `--cache` (`--flag=val` is a single token).
    let mut tokens: Vec<&str> = Vec::new();
    let mut skip_value = false;
    for a in args.iter().skip(1).map(String::as_str) {
        if skip_value {
            skip_value = false;
            continue;
        }
        if a == "--parser" || a == "--cache" {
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

async fn dispatch_command(
    cmd: Commands,
    tui_cfg: crate::tui::model::TuiLaunchConfig,
) -> anyhow::Result<()> {
    match cmd {
        Commands::Bib { action } => commands::bib::run(action).await,
        Commands::Clean { action } => commands::clean::run(action).await,
        Commands::Pdf { action } => commands::pdf_cli::run(action).await,
        Commands::Latex { action } => commands::latex::run(action).await,
        Commands::Config { action } => commands::config::run(action).await,
        Commands::Tui => crate::tui::run(tui_cfg),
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
