use super::*;

pub(super) fn parse_cli(args: &[&str]) -> Result<Cli, clap::Error> {
    let to_strs: Vec<String> = args.iter().map(|s| s.to_string()).collect();
    Cli::try_parse_from(&to_strs)
}

pub(super) fn parse_or_has_examples(args: &[&str]) -> bool {
    let to_strs: Vec<String> = args.iter().map(|s| s.to_string()).collect();
    let has_examples = to_strs.iter().any(|arg| arg == "-E" || arg == "--examples");
    Cli::try_parse_from(&to_strs).map_or(has_examples, |cli| cli.examples)
}

#[test]
fn test_canonical_root_routes() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    assert!(parse_cli(&["dider", "bib"]).is_err());
    assert!(parse_cli(&["dider", "clean"]).is_err());
    assert!(parse_cli(&["dider", "pdf"]).is_err());
    assert!(parse_cli(&["dider", "latex"]).is_err());
    assert!(parse_cli(&["dider", "config"]).is_err());

    let b = parse_cli(&["dider", "bib", "stats"]).expect("bib stats");
    assert!(matches!(
        b.command,
        Some(Commands::Bib {
            action: commands::bib::BibAction::Stats { .. }
        })
    ));

    let cl = parse_cli(&["dider", "clean", "audit", "paper.bib"]).expect("clean audit");
    assert!(matches!(
        cl.command,
        Some(Commands::Clean {
            action: commands::clean::CleanAction::Audit(..)
        })
    ));

    let p = parse_cli(&["dider", "pdf", "cite", "paper.pdf"]).expect("pdf cite");
    assert!(matches!(
        p.command,
        Some(Commands::Pdf {
            action: commands::pdf_cli::PdfAction::Cite { .. }
        })
    ));

    let l = parse_cli(&["dider", "latex", "check", "paper.tex"]).expect("latex check");
    assert!(matches!(
        l.command,
        Some(Commands::Latex {
            action: commands::latex::LatexAction::Check { .. }
        })
    ));

    let c = parse_cli(&["dider", "config", "show"]).expect("config show");
    assert!(matches!(
        c.command,
        Some(Commands::Config {
            action: commands::config::ConfigAction::Show
        })
    ));
}

#[test]
fn test_canonical_bib_routes() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    assert!(matches!(
        parse_cli(&["dider", "bib", "add", "10.1234/test"])
            .expect("bib add")
            .command,
        Some(Commands::Bib {
            action: commands::bib::BibAction::Add { .. }
        })
    ));
    assert!(matches!(
        parse_cli(&["dider", "bib", "pull", "k1", "k2", "-f", "paper.bib"])
            .expect("bib pull")
            .command,
        Some(Commands::Bib {
            action: commands::bib::BibAction::Pull { .. }
        })
    ));
    assert!(matches!(
        parse_cli(&["dider", "bib", "import", "in.ris"])
            .expect("bib import")
            .command,
        Some(Commands::Bib {
            action: commands::bib::BibAction::Import { .. }
        })
    ));
    assert!(matches!(
        parse_cli(&["dider", "bib", "export", "refs.bib", "--format", "ris"])
            .expect("bib export")
            .command,
        Some(Commands::Bib {
            action: commands::bib::BibAction::Export { .. }
        })
    ));
    assert!(matches!(
        parse_cli(&["dider", "bib", "find", "attention", "vaswani"])
            .expect("bib find")
            .command,
        Some(Commands::Bib {
            action: commands::bib::BibAction::Find { .. }
        })
    ));
    assert!(matches!(
        parse_cli(&["dider", "bib", "stats"])
            .expect("bib stats")
            .command,
        Some(Commands::Bib {
            action: commands::bib::BibAction::Stats { .. }
        })
    ));
    assert!(matches!(
        parse_cli(&["dider", "bib", "merge", "src.bib", "-f", "target.bib"])
            .expect("bib merge")
            .command,
        Some(Commands::Bib {
            action: commands::bib::BibAction::Merge { .. }
        })
    ));
}

#[test]
fn test_canonical_clean_pdf_latex_config_routes() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    for args in [
        vec!["dider", "clean", "lint", "refs.bib"],
        vec!["dider", "clean", "fix", "refs.bib"],
        vec!["dider", "clean", "format", "refs.bib"],
        vec!["dider", "clean", "format", "refs.bib", "--rekey"],
        vec!["dider", "clean", "enrich", "refs.bib"],
        vec!["dider", "clean", "versions", "refs.bib"],
        vec!["dider", "clean", "audit", "refs.bib"],
        vec!["dider", "clean", "audit", "refs.bib", "-i"],
        vec!["dider", "clean", "verify", "note-24", "-f", "refs.bib"],
        vec!["dider", "pdf", "cite", "paper.pdf"],
        vec!["dider", "pdf", "refs", "paper.pdf"],
        vec!["dider", "pdf", "fetch", "refs.bib", "pdfs/"],
        vec!["dider", "latex", "check", "paper.tex"],
        vec!["dider", "latex", "extract", "paper.tex"],
        vec!["dider", "latex", "extract", "paper.tex", "--compile"],
        vec!["dider", "latex", "rekey", "paper.tex"],
        vec!["dider", "latex", "rekey", "paper.tex", "--tex-only"],
        vec!["dider", "latex", "preflight", "paper.tex"],
        vec!["dider", "config", "init"],
        vec!["dider", "config", "show"],
        vec!["dider", "config", "set", "main", "~/papers.bib"],
        vec!["dider", "config", "set", "main", ""],
        vec!["dider", "config", "dblp", "install"],
        vec!["dider", "config", "dblp", "status"],
        vec!["dider", "config", "dblp", "remove"],
        vec!["dider", "config", "cache", "stats"],
        vec!["dider", "config", "cache", "clean"],
        vec!["dider", "tui"],
    ] {
        assert!(parse_cli(&args).is_ok(), "Failed to parse: {args:?}");
    }
}

#[test]
fn test_old_paths_and_removed_commands_are_rejected() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    for args in [
        vec!["dider", "bibfile", "stats"],
        vec!["dider", "enrich", "refs.bib"],
        vec!["dider", "enrich", "metadata", "refs.bib"],
        vec!["dider", "audit", "refs.bib"],
        vec!["dider", "latex", "fix-keys", "paper.tex"],
        vec!["dider", "latex", "fix-keys-one", "paper.tex"],
        vec!["dider", "config", "guide-gemini"],
        vec!["dider", "bib", "add", "key", "k1", "-f", "refs.bib"],
        vec!["dider", "bib", "merge", "src.bib", "target.bib"],
        vec!["dider", "clean", "audit", "refs.bib", "-c"],
        vec!["dider", "clean", "fix", "refs.bib", "-c"],
        vec!["dider", "clean", "format", "refs.bib", "-c"],
        vec!["dider", "clean", "enrich", "refs.bib", "-c"],
        vec!["dider", "clean", "versions", "refs.bib", "-c"],
        vec!["dider", "clean", "audit", "refs.bib", "-s", "dblp"],
        vec!["dider", "clean", "enrich", "refs.bib", "-s", "dblp"],
        vec!["dider", "clean", "format", "refs.bib", "-s", "bbt"],
        vec!["dider", "latex", "rekey", "paper.tex", "-s", "bbt"],
        vec!["dider", "pdf", "refs", "paper.pdf", "-s", "main.bib"],
        vec!["dider", "latex", "extract", "paper.tex", "-s", "main.bib"],
        vec!["dider", "format", "file", "test.bib"],
        vec!["dider", "lint", "test.bib"],
    ] {
        assert!(
            parse_cli(&args).is_err(),
            "Should reject old path: {args:?}"
        );
    }
}
