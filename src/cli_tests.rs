use super::*;

pub(super) fn parse_cli(args: &[&str]) -> Result<Cli, clap::Error> {
    let to_strs: Vec<String> = args.iter().map(|s| s.to_string()).collect();
    let proc = preprocess_args(&to_strs);
    Cli::try_parse_from(&proc)
}

pub(super) fn parse_or_has_examples(args: &[&str]) -> bool {
    let to_strs: Vec<String> = args.iter().map(|s| s.to_string()).collect();
    let proc = preprocess_args(&to_strs);
    let has_examples = proc.iter().any(|arg| arg == "-E" || arg == "--examples");
    Cli::try_parse_from(&proc).map_or(has_examples, |cli| cli.examples)
}

#[test]
fn test_canonical_root_routes() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    // Omitting subcommand is rejected by Clap
    assert!(parse_cli(&["dider", "bibfile"]).is_err());
    assert!(parse_cli(&["dider", "config"]).is_err());
    assert!(parse_cli(&["dider", "enrich"]).is_err());
    assert!(parse_cli(&["dider", "latex"]).is_err());

    // With subcommands, canonical commands route properly
    let b = parse_cli(&["dider", "bibfile", "stats"]).expect("dider b stats should parse");
    assert!(matches!(
        b.command,
        Some(Commands::Bibfile {
            action: commands::bib::BibAction::Stats { .. }
        })
    ));

    let c = parse_cli(&["dider", "config", "show"]).expect("dider c show should parse");
    assert!(matches!(
        c.command,
        Some(Commands::Config {
            action: commands::config::ConfigAction::Show
        })
    ));

    let e = parse_cli(&["dider", "enrich", "metadata", "paper.bib"])
        .expect("dider e metadata should parse");
    assert!(matches!(
        e.command,
        Some(Commands::Enrich {
            action: commands::enrich::EnrichAction::Metadata { .. }
        })
    ));

    let l =
        parse_cli(&["dider", "latex", "check", "paper.tex"]).expect("dider l check should parse");
    assert!(matches!(
        l.command,
        Some(Commands::Latex {
            action: commands::latex::LatexAction::Check { .. }
        })
    ));
}

#[test]
fn test_canonical_bibfile_routes() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let cli = parse_cli(&["dider", "bibfile", "add", "10.1234/test"]).expect("b a");
    assert!(matches!(
        cli.command,
        Some(Commands::Bibfile {
            action: commands::bib::BibAction::Add { .. }
        })
    ));

    let cli = parse_cli(&["dider", "bibfile", "extract", "paper.tex"]).expect("b e");
    assert!(matches!(
        cli.command,
        Some(Commands::Bibfile {
            action: commands::bib::BibAction::Extract { .. }
        })
    ));

    let cli = parse_cli(&["dider", "bibfile", "lint", "test.bib"]).expect("b l");
    assert!(matches!(
        cli.command,
        Some(Commands::Bibfile {
            action: commands::bib::BibAction::Lint(..)
        })
    ));

    let cli = parse_cli(&["dider", "bibfile", "merge", "src.bib", "target.bib"]).expect("b m");
    assert!(matches!(
        cli.command,
        Some(Commands::Bibfile {
            action: commands::bib::BibAction::Merge { .. }
        })
    ));

    let cli = parse_cli(&["dider", "bibfile", "stats"]).expect("b s");
    assert!(matches!(
        cli.command,
        Some(Commands::Bibfile {
            action: commands::bib::BibAction::Stats { .. }
        })
    ));

    let cli = parse_cli(&["dider", "bibfile", "format", "paper.bib"]).expect("b f");
    assert!(matches!(
        cli.command,
        Some(Commands::Bibfile {
            action: commands::bib::BibAction::Format { .. }
        })
    ));

    let cli = parse_cli(&["dider", "bibfile", "pdf", "paper.pdf"]).expect("b p");
    assert!(matches!(
        cli.command,
        Some(Commands::Bibfile {
            action: commands::bib::BibAction::Pdf { .. }
        })
    ));

    let cli = parse_cli(&["dider", "bibfile", "refs", "paper.pdf"]).expect("b r");
    assert!(matches!(
        cli.command,
        Some(Commands::Bibfile {
            action: commands::bib::BibAction::Refs { .. }
        })
    ));
}

#[test]
fn test_canonical_latex_config_enrich_routes() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let cli = parse_cli(&["dider", "latex", "check", "paper.tex"]).expect("l c");
    assert!(matches!(
        cli.command,
        Some(Commands::Latex {
            action: commands::latex::LatexAction::Check { .. }
        })
    ));

    let cli = parse_cli(&["dider", "latex", "fix-keys", "paper.tex"]).expect("l f");
    assert!(matches!(
        cli.command,
        Some(Commands::Latex {
            action: commands::latex::LatexAction::FixKeys { .. }
        })
    ));

    let cli = parse_cli(&["dider", "latex", "fix-keys-one", "paper.tex"]).expect("l f1");
    assert!(matches!(
        cli.command,
        Some(Commands::Latex {
            action: commands::latex::LatexAction::FixKeysOne { .. }
        })
    ));
    let cli = parse_cli(&[
        "dider",
        "latex",
        "preflight",
        "paper.tex",
        "-b",
        "refs.bib",
        "-o",
        "submit.bib",
        "--no-audit",
    ])
    .expect("l p");
    match cli.command {
        Some(Commands::Latex {
            action: commands::latex::LatexAction::Preflight(args),
        }) => {
            assert_eq!(args.file, "paper.tex");
            assert_eq!(args.bib.as_deref(), Some("refs.bib"));
            assert_eq!(args.output.as_deref(), Some("submit.bib"));
            assert!(args.no_audit);
        }
        other => panic!("expected latex preflight, got {other:?}"),
    }

    let cli = parse_cli(&["dider", "config", "show"]).expect("c s");
    assert!(matches!(
        cli.command,
        Some(Commands::Config {
            action: commands::config::ConfigAction::Show
        })
    ));

    let cli = parse_cli(&["dider", "config", "init"]).expect("c i");
    assert!(matches!(
        cli.command,
        Some(Commands::Config {
            action: commands::config::ConfigAction::Init
        })
    ));

    let cli = parse_cli(&["dider", "enrich", "metadata", "paper.bib"]).expect("e m");
    assert!(matches!(
        cli.command,
        Some(Commands::Enrich {
            action: commands::enrich::EnrichAction::Metadata { .. }
        })
    ));

    let cli = parse_cli(&["dider", "enrich", "download", "paper.bib", "dir/"]).expect("e d");
    assert!(matches!(
        cli.command,
        Some(Commands::Enrich {
            action: commands::enrich::EnrichAction::Download { .. }
        })
    ));
}

#[test]
fn test_cli_root_commands_parsing() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let cli = parse_cli(&["dider", "config", "init"]).expect("config init should parse");
    assert!(matches!(cli.command, Some(Commands::Config { .. })));

    let cli = parse_cli(&["dider", "bibfile", "stats"]).expect("bib stats should parse");
    assert!(matches!(cli.command, Some(Commands::Bibfile { .. })));

    let cli = parse_cli(&["dider", "bibfile", "stats"]).expect("bibfile stats should parse");
    assert!(matches!(cli.command, Some(Commands::Bibfile { .. })));

    let cli =
        parse_cli(&["dider", "bibfile", "format", "file", "test.bib"]).expect("format file parse");
    assert!(matches!(
        cli.command,
        Some(Commands::Bibfile {
            action: commands::bib::BibAction::Format { .. }
        })
    ));

    let cli = parse_cli(&["dider", "enrich", "download", "test.bib", "dir/"])
        .expect("enrich download should parse");
    assert!(matches!(cli.command, Some(Commands::Enrich { .. })));

    let cli = parse_cli(&["dider", "latex", "check", "paper.tex"]).expect("latex check parse");
    assert!(matches!(cli.command, Some(Commands::Latex { .. })));

    let cli = parse_cli(&["dider", "bibfile", "lint", "test.bib"]).expect("lint should parse");
    assert!(matches!(
        cli.command,
        Some(Commands::Bibfile {
            action: commands::bib::BibAction::Lint(..)
        })
    ));

    // Non-canonical flat commands must fail
    assert!(parse_cli(&["dider", "format", "file", "test.bib"]).is_err());
    assert!(parse_cli(&["dider", "lint", "test.bib"]).is_err());
}

#[test]
fn test_cli_config_all_subcommands() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let commands = [
        vec!["dider", "config", "init"],
        vec!["dider", "config", "show"],
        vec!["dider", "config", "set", "main", "~/papers.bib"],
        vec!["dider", "config", "set", "main", ""],
        vec!["dider", "config", "guide-gemini"],
        vec!["dider", "config", "set", "key", "KEY123"],
        vec!["dider", "config", "set", "ai", "on"],
        vec!["dider", "config", "set", "web-search", "off"],
        vec!["dider", "config", "set", "search-provider", "duckduckgo"],
        vec!["dider", "config", "set", "rewrite-keys", "on"],
        vec!["dider", "config", "set", "key-style", "bbt"],
        vec!["dider", "config", "set", "key-pattern", "[author]_[year]"],
        vec!["dider", "config", "set", "shortcuts", "shortcuts.bib"],
        vec!["dider", "config", "show", "-E"],
        vec!["dider", "config", "dblp", "install"],
        vec!["dider", "config", "dblp", "status"],
        vec!["dider", "config", "dblp", "remove"],
        vec![
            "dider",
            "config",
            "dblp",
            "install",
            "--dump",
            "dump.xml.gz",
        ],
        vec!["dider", "config", "cache", "stats"],
        vec!["dider", "config", "cache", "clean"],
        vec!["dider", "config", "cache", "stats"],
        vec!["dider", "config", "cache", "clean"],
    ];
    for cmd in commands {
        assert!(parse_cli(&cmd).is_ok(), "Failed to parse: {:?}", cmd);
    }
}

#[test]
fn test_cli_bib_and_format_subcommands() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let bib_cmds = [
        vec!["dider", "bibfile", "add", "10.1234/test"],
        vec!["dider", "bibfile", "find", "attention", "vaswani"],
        vec!["dider", "bibfile", "stats"],
        vec!["dider", "bibfile", "merge", "source.bib", "target.bib"],
        vec!["dider", "bibfile", "stats", "-E"],
        vec!["dider", "bibfile", "add", "10.1234/test"],
        vec!["dider", "bibfile", "add", "10.1234/test", "-f", "my.bib"],
        vec!["dider", "bibfile", "find", "attention", "vaswani"],
        vec!["dider", "bibfile", "find", "attention", "-f", "my.bib"],
        vec!["dider", "bibfile", "stats"],
        vec!["dider", "bibfile", "stats", "-f", "my.bib"],
        vec!["dider", "bibfile", "merge", "source.bib", "target.bib"],
        vec!["dider", "bibfile", "merge", "source.bib", "-f", "my.bib"],
        vec!["dider", "bibfile", "extract", "doc.tex"],
        vec!["dider", "bibfile", "extract", "doc.tex", "-o", "custom.bib"],
        vec!["dider", "bibfile", "extract", "doc.tex", "--global"],
        vec!["dider", "bibfile", "lint", "test.bib"],
        vec!["dider", "bibfile", "format", "file", "paper.bib", "-i"],
        vec!["dider", "bibfile", "format", "keys", "paper.bib", "-i"],
        vec!["dider", "bibfile", "format", "file", "paper.bib", "-i"],
        vec!["dider", "bibfile", "format", "keys", "paper.bib", "-i"],
        vec![
            "dider",
            "bibfile",
            "format",
            "file",
            "paper.bib",
            "-i",
            "--rewrite-keys",
        ],
        vec![
            "dider",
            "bibfile",
            "format",
            "keys",
            "paper.bib",
            "-i",
            "-s",
            "alpha",
        ],
        vec!["dider", "bibfile", "pdf", "paper.pdf"],
        vec!["dider", "bibfile", "pdf", "paper.pdf", "-o", "out.bib"],
        vec![
            "dider",
            "bibfile",
            "pdf",
            "paper.pdf",
            "--output",
            "out.bib",
        ],
        vec![
            "dider",
            "bibfile",
            "pdf",
            "paper.pdf",
            "--no-enrich",
            "--no-ai",
            "--versions",
        ],
        vec!["dider", "bibfile", "pdf", "paper.pdf"],
    ];
    for cmd in bib_cmds {
        assert!(parse_cli(&cmd).is_ok(), "Failed to parse: {:?}", cmd);
    }
}

#[test]
fn test_cli_enrich_and_latex_subcommands() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let enrich_cmds = [
        vec![
            "dider",
            "enrich",
            "metadata",
            "paper.bib",
            "-i",
            "--tiers",
            "1,2",
        ],
        vec![
            "dider",
            "enrich",
            "download",
            "paper.bib",
            "out_dir/",
            "-t",
            "8",
        ],
        vec!["dider", "enrich", "metadata", "paper.bib", "-E"],
    ];
    for cmd in enrich_cmds {
        assert!(parse_cli(&cmd).is_ok(), "Failed to parse: {:?}", cmd);
    }

    let latex_cmds = [
        vec!["dider", "latex", "check", "paper.tex", "--bib", "refs.bib"],
        vec![
            "dider",
            "latex",
            "extract",
            "paper.tex",
            "-o",
            "extracted.bib",
        ],
        vec!["dider", "latex", "fix-keys", "paper.tex"],
        vec![
            "dider",
            "latex",
            "fix-keys",
            "paper.tex",
            "-b",
            "a.bib",
            "-b",
            "b.bib",
        ],
        vec![
            "dider",
            "latex",
            "fix-keys",
            "paper.tex",
            "-s",
            "bbt",
            "-c",
            "--no-backup",
        ],
        vec![
            "dider",
            "latex",
            "fix-keys-one",
            "paper.tex",
            "-b",
            "refs.bib",
        ],
        vec!["dider", "latex", "check", "paper.tex", "-E"],
    ];
    for cmd in latex_cmds {
        assert!(parse_cli(&cmd).is_ok(), "Failed to parse: {:?}", cmd);
    }
}

#[test]
fn test_mandatory_positional_arguments_rejected_when_missing() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let missing_args_cases = [
        vec!["dider", "enrich", "metadata"],
        vec!["dider", "enrich", "download"],
        vec!["dider", "enrich", "download", "refs.bib"],
        vec!["dider", "latex", "check"],
        vec!["dider", "latex", "extract"],
        vec!["dider", "latex", "fix-keys"],
        vec!["dider", "latex", "fix-keys-one"],
        vec!["dider", "latex", "preflight"],
        vec!["dider", "bibfile", "add"],
        vec!["dider", "bibfile", "find"],
        vec!["dider", "bibfile", "add"],
        vec!["dider", "bibfile", "find"],
        vec!["dider", "bibfile", "extract"],
        vec!["dider", "bibfile", "lint"],
        vec!["dider", "bibfile", "format", "file"],
        vec!["dider", "bibfile", "format", "keys"],
        vec!["dider", "bibfile", "format", "file"],
        vec!["dider", "bibfile", "format", "keys"],
    ];
    for cmd in missing_args_cases {
        assert!(
            parse_cli(&cmd).is_err(),
            "Expected error for missing mandatory arguments in {:?}",
            cmd
        );
    }

    let extra_args_cases = [
        vec!["dider", "bibfile", "stats", "extra_bib.bib"],
        vec!["dider", "bibfile", "stats", "extra_bib.bib"],
        vec!["dider", "config", "init", "unexpected_arg"],
        vec!["dider", "config", "show", "extra"],
        vec![
            "dider",
            "bibfile",
            "format",
            "file",
            "refs.bib",
            "unexpected_second_file.bib",
        ],
    ];
    for cmd in extra_args_cases {
        assert!(
            parse_cli(&cmd).is_err(),
            "Expected error for extra unparsed arguments in {:?}",
            cmd
        );
    }
}

#[test]
fn test_cli_config_dblp_actions() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let cli = parse_cli(&["dider", "config", "dblp", "install"]).expect("config dblp install");
    match cli.command {
        Some(Commands::Config {
            action:
                commands::config::ConfigAction::Dblp {
                    action: commands::config::DblpAction::Install { dump },
                },
        }) => {
            assert!(dump.is_none());
        }
        _ => panic!("unexpected command structure"),
    }

    let cli = parse_cli(&[
        "dider",
        "config",
        "dblp",
        "install",
        "--dump",
        "dblp.xml.gz",
    ])
    .expect("c d i --dump");
    match cli.command {
        Some(Commands::Config {
            action:
                commands::config::ConfigAction::Dblp {
                    action: commands::config::DblpAction::Install { dump },
                },
        }) => {
            assert_eq!(dump, Some(std::path::PathBuf::from("dblp.xml.gz")));
        }
        _ => panic!("unexpected command structure"),
    }

    let cli = parse_cli(&["dider", "config", "dblp", "status"]).expect("c d s");
    match cli.command {
        Some(Commands::Config {
            action:
                commands::config::ConfigAction::Dblp {
                    action: commands::config::DblpAction::Status,
                },
        }) => {}
        _ => panic!("unexpected command structure"),
    }

    let cli = parse_cli(&["dider", "config", "dblp", "remove"]).expect("c d rm");
    match cli.command {
        Some(Commands::Config {
            action:
                commands::config::ConfigAction::Dblp {
                    action: commands::config::DblpAction::Remove,
                },
        }) => {}
        _ => panic!("unexpected command structure"),
    }
}

#[test]
fn test_cli_config_cache_actions() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let cli = parse_cli(&["dider", "config", "cache", "stats"]).expect("config cache stats");
    match cli.command {
        Some(Commands::Config {
            action:
                commands::config::ConfigAction::Cache {
                    action: commands::config::CacheAction::Stats,
                },
        }) => {}
        _ => panic!("unexpected command structure"),
    }

    let cli = parse_cli(&["dider", "config", "cache", "stats"]).expect("c c s");
    match cli.command {
        Some(Commands::Config {
            action:
                commands::config::ConfigAction::Cache {
                    action: commands::config::CacheAction::Stats,
                },
        }) => {}
        _ => panic!("unexpected command structure"),
    }

    let cli = parse_cli(&["dider", "config", "cache", "clean"]).expect("c c rm");
    match cli.command {
        Some(Commands::Config {
            action:
                commands::config::ConfigAction::Cache {
                    action: commands::config::CacheAction::Clean,
                },
        }) => {}
        _ => panic!("unexpected command structure"),
    }

    let cli = parse_cli(&["dider", "config", "cache", "clean"]).expect("config cache clean");
    match cli.command {
        Some(Commands::Config {
            action:
                commands::config::ConfigAction::Cache {
                    action: commands::config::CacheAction::Clean,
                },
        }) => {}
        _ => panic!("unexpected command structure"),
    }
}

#[test]
fn test_missing_subcommand_exits_with_clap_missing_subcommand_error() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let roots = ["bibfile", "config", "enrich", "latex"];
    for root in roots {
        let err = parse_cli(&["dider", root]).expect_err("Root command alone must fail");
        assert!(
            matches!(
                err.kind(),
                clap::error::ErrorKind::MissingSubcommand
                    | clap::error::ErrorKind::DisplayHelpOnMissingArgumentOrSubcommand
            ),
            "Command 'dider {root}' must fail with missing subcommand error, got {:?}",
            err.kind()
        );
    }
}

#[test]
fn test_parser_flag_beats_dider_parser_env_both_directions() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    {
        let _env = crate::config::TestEnvGuard::set("DIDER_PARSER", "biblatex");
        let from_env = parse_cli(&["dider", "config", "show"]).expect("env parser parses");
        assert_eq!(from_env.parser.as_deref(), Some("biblatex"));
        let from_flag =
            parse_cli(&["dider", "--parser", "nom", "config", "show"]).expect("flag parser parses");
        assert_eq!(from_flag.parser.as_deref(), Some("nom"), "flag beats env");
    }
    {
        let _env = crate::config::TestEnvGuard::set("DIDER_PARSER", "nom");
        let from_flag = parse_cli(&["dider", "--parser=biblatex", "config", "show"])
            .expect("flag parser parses");
        assert_eq!(
            from_flag.parser.as_deref(),
            Some("biblatex"),
            "flag beats env"
        );
        let from_env = parse_cli(&["dider", "config", "show"]).expect("env parser parses");
        assert_eq!(from_env.parser.as_deref(), Some("nom"));
    }
}

#[test]
#[ignore = "design question: there is no `config get`/`config unset` subcommand (only set/show, with an empty value clearing some keys). Should the CLI grow canonical get/unset subcommands, or is `config show` plus empty-value clearing the intended interface?"]
fn design_question_config_get_and_unset_subcommands_exist() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    assert!(parse_cli(&["dider", "config", "get", "main"]).is_ok());
    assert!(parse_cli(&["dider", "config", "unset", "main"]).is_ok());
}
