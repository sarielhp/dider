use super::*;

fn parse_cli(args: &[&str]) -> Result<Cli, clap::Error> {
    let to_strs: Vec<String> = args.iter().map(|s| s.to_string()).collect();
    let proc = preprocess_args(&to_strs);
    Cli::try_parse_from(&proc)
}

fn parse_or_has_examples(args: &[&str]) -> bool {
    let to_strs: Vec<String> = args.iter().map(|s| s.to_string()).collect();
    let proc = preprocess_args(&to_strs);
    let has_examples = proc.iter().any(|arg| arg == "-E" || arg == "--examples");
    Cli::try_parse_from(&proc).map_or(has_examples, |cli| cli.examples)
}

#[test]
fn test_canonical_root_routes() {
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
fn test_examples_flag_contexts() {
    let cli = parse_cli(&["dider", "-E"]).expect("dider -E");
    assert!(cli.examples);

    let cli = parse_cli(&["dider", "bibfile", "stats", "-E"]).expect("dider b stats -E");
    assert!(cli.examples);
    assert!(matches!(cli.command, Some(Commands::Bibfile { .. })));

    let cli = parse_cli(&["dider", "bibfile", "extract", "paper.tex", "-E"])
        .expect("dider b e paper.tex -E");
    assert!(cli.examples);
    assert!(matches!(cli.command, Some(Commands::Bibfile { .. })));

    let cli = parse_cli(&["dider", "--examples"]).expect("dider examples");
    assert!(cli.examples);

    assert!(parse_or_has_examples(&["dider", "bibfile", "-E"]));
    assert!(parse_or_has_examples(&[
        "dider", "bibfile", "extract", "-E"
    ]));
}

#[test]
fn test_cli_root_commands_parsing() {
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

const ALL_EXAMPLE_SUBCOMMANDS: &[&[&str]] = &[
    &["config", "init"],
    &["config", "show"],
    &["config", "set"],
    &["config", "guide-gemini"],
    &["config", "dblp"],
    &["config", "dblp", "install"],
    &["config", "dblp", "status"],
    &["config", "dblp", "remove"],
    &["config", "cache"],
    &["config", "cache", "stats"],
    &["config", "cache", "clean"],
    &["config"],
    &["bibfile", "add"],
    &["bibfile", "import"],
    &["bibfile", "export"],
    &["bibfile", "find"],
    &["bibfile", "stats"],
    &["bibfile", "merge"],
    &["bibfile", "extract"],
    &["bibfile", "refs"],
    &["bibfile", "lint"],
    &["bibfile", "fix"],
    &["bibfile", "pdf"],
    &["bibfile", "verify"],
    &["bibfile", "format", "file"],
    &["bibfile", "format", "keys"],
    &["bibfile", "format"],
    &["bibfile"],
    &["enrich", "metadata"],
    &["enrich", "download"],
    &["enrich", "versions"],
    &["enrich"],
    &["latex", "check"],
    &["latex", "extract"],
    &["latex", "fix-keys"],
    &["latex", "fix-keys-one"],
    &["latex", "preflight"],
    &["latex"],
    &["audit"],
    &["undo"],
    &[],
];

#[test]
fn test_examples_dispatch_all_subcommands() {
    for path in ALL_EXAMPLE_SUBCOMMANDS {
        assert!(examples::dispatch(path), "Failed dispatch for {:?}", path);
    }

    // Flat non-canonical commands are rejected by examples::dispatch
    assert!(!examples::dispatch(&["format"]));
    assert!(!examples::dispatch(&["lint"]));
    assert!(!examples::dispatch(&["add"]));
    assert!(!examples::dispatch(&["download"]));
    assert!(!examples::dispatch(&["check-citations"]));
}

#[test]
fn test_all_clap_paths_listed_in_example_coverage() {
    use clap::CommandFactory;
    use std::collections::BTreeSet;

    fn collect(cmd: &clap::Command, path: &mut Vec<String>, out: &mut BTreeSet<Vec<String>>) {
        out.insert(path.clone());
        for sub in cmd.get_subcommands() {
            path.push(sub.get_name().to_string());
            collect(sub, path, out);
            path.pop();
        }
    }

    let mut cmd = Cli::command();
    cmd.build();
    let mut actual = BTreeSet::new();
    collect(&cmd, &mut Vec::new(), &mut actual);
    let listed: BTreeSet<Vec<String>> = ALL_EXAMPLE_SUBCOMMANDS
        .iter()
        .map(|p| p.iter().map(|s| (*s).to_string()).collect())
        .collect();
    assert_eq!(
        actual, listed,
        "ALL_EXAMPLE_SUBCOMMANDS must list every clap command path (and no others)"
    );
}

#[test]
fn test_examples_flag_symmetry_and_non_hijacking() {
    use clap::CommandFactory;

    let root_help = Cli::command().render_help().to_string();
    assert!(root_help.contains("-E, --examples"));

    let mut cmd = Cli::command();
    cmd.build();
    let bib_help = cmd
        .find_subcommand_mut("bibfile")
        .expect("bibfile subcmd")
        .render_help()
        .to_string();
    assert!(bib_help.contains("-E, --examples"));

    let cases = [
        vec!["dider", "-E"],
        vec!["dider", "--examples"],
        vec!["dider", "bibfile", "stats", "-E"],
        vec!["dider", "bibfile", "stats", "-E"],
        vec!["dider", "bibfile", "format", "refs.bib", "-E"],
        vec!["dider", "enrich", "download", "refs.bib", "target/", "-E"],
    ];
    for cmd in cases {
        let cli = parse_cli(&cmd).expect("examples flag should parse");
        assert!(cli.examples);
    }

    let incomplete_cases = [
        vec!["dider", "bibfile", "-E"],
        vec!["dider", "bibfile", "-E"],
        vec!["dider", "bibfile", "format", "file", "-E"],
        vec!["dider", "enrich", "download", "--examples"],
    ];
    for cmd in incomplete_cases {
        assert!(parse_or_has_examples(&cmd));
    }

    let find_cmd = ["dider", "bibfile", "find", "examples"];
    let cli = parse_cli(&find_cmd).expect("bib find examples should parse");
    assert!(!cli.examples);
    match cli.command {
        Some(Commands::Bibfile {
            action: commands::bib::BibAction::Find { query, .. },
        }) => assert_eq!(query, vec!["examples"]),
        _ => panic!("Expected BibAction::Find with query ['examples']"),
    }

    let find_multi = ["dider", "bibfile", "find", "counter", "examples"];
    let cli = parse_cli(&find_multi).expect("bib find counter examples should parse");
    assert!(!cli.examples);
    match cli.command {
        Some(Commands::Bibfile {
            action: commands::bib::BibAction::Find { query, .. },
        }) => assert_eq!(query, vec!["counter", "examples"]),
        _ => panic!("Expected BibAction::Find with query ['counter', 'examples']"),
    }
}

#[test]
fn test_mandatory_positional_arguments_rejected_when_missing() {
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
fn test_fix_keys_diagnostic_message() {
    let content =
        std::fs::read_to_string("src/commands/fix_keys_one.rs").expect("read fix_keys_one.rs");
    assert!(
        content.contains("dider bibfile format keys -i <file.bib>"),
        "fix_keys_one.rs must suggest canonical format keys command"
    );
    assert!(
        content.contains("dider latex fix-keys <file.tex>"),
        "fix_keys_one.rs must suggest the one-step re-keying command"
    );
}

#[test]
fn test_preprocess_args_rewriting() {
    let to_strs = |cmd: &[&str]| cmd.iter().map(|s| s.to_string()).collect::<Vec<_>>();

    let raw = to_strs(&["dider", "bibfile", "format", "-i", "refs.bib"]);
    assert_eq!(
        preprocess_args(&raw),
        to_strs(&["dider", "bibfile", "format", "file", "-i", "refs.bib"])
    );

    let raw = to_strs(&["dider", "bibfile", "format", "--rewrite-keys", "refs.bib"]);
    assert_eq!(
        preprocess_args(&raw),
        to_strs(&[
            "dider",
            "bibfile",
            "format",
            "file",
            "--rewrite-keys",
            "refs.bib"
        ])
    );

    let raw = to_strs(&["dider", "bibfile", "format", "refs.bib", "-i"]);
    assert_eq!(
        preprocess_args(&raw),
        to_strs(&["dider", "bibfile", "format", "file", "refs.bib", "-i"])
    );

    let raw = to_strs(&["dider", "enrich", "-i", "refs.bib"]);
    assert_eq!(
        preprocess_args(&raw),
        to_strs(&["dider", "enrich", "metadata", "-i", "refs.bib"])
    );

    let raw = to_strs(&["dider", "enrich", "--in-place", "refs.bib"]);
    assert_eq!(
        preprocess_args(&raw),
        to_strs(&["dider", "enrich", "metadata", "--in-place", "refs.bib"])
    );

    // A positional that merely equals a group name must pass through intact.
    for raw in [
        to_strs(&["dider", "bibfile", "find", "enrich", "-f", "x.bib"]),
        to_strs(&["dider", "bibfile", "find", "format", "-f", "x.bib"]),
        to_strs(&["dider", "bibfile", "verify", "format", "-f", "x.bib"]),
        to_strs(&["dider", "config", "set", "key-pattern", "format"]),
        to_strs(&["dider", "format", "-i", "refs.bib"]),
    ] {
        assert_eq!(preprocess_args(&raw), raw, "must not inject into {raw:?}");
    }

    for meta in ["-h", "-H", "--help", "help", "-V", "--version"] {
        let raw_fmt = to_strs(&["dider", "format", meta]);
        assert_eq!(preprocess_args(&raw_fmt), raw_fmt);
        let raw_enr = to_strs(&["dider", "enrich", meta]);
        assert_eq!(preprocess_args(&raw_enr), raw_enr);
    }

    let explicit = to_strs(&["dider", "format", "file", "-i", "refs.bib"]);
    assert_eq!(preprocess_args(&explicit), explicit);
    let explicit_keys = to_strs(&["dider", "format", "keys", "-i", "refs.bib"]);
    assert_eq!(preprocess_args(&explicit_keys), explicit_keys);
    let explicit_dl = to_strs(&["dider", "enrich", "download", "refs.bib", "out/"]);
    assert_eq!(preprocess_args(&explicit_dl), explicit_dl);
}

#[test]
fn test_cli_canonical_flags() {
    let enrich_inplace = ["dider", "enrich", "metadata", "refs.bib", "--in-place"];
    assert!(parse_cli(&enrich_inplace).is_ok());

    let enrich_out = [
        "dider", "enrich", "metadata", "refs.bib", "--output", "out.bib",
    ];
    assert!(parse_cli(&enrich_out).is_ok());

    let enrich_conflict = [
        "dider",
        "enrich",
        "metadata",
        "refs.bib",
        "--in-place",
        "--output",
        "out.bib",
    ];
    assert!(parse_cli(&enrich_conflict).is_err());

    let latex_extract_alias = [
        "dider",
        "latex",
        "extract",
        "paper.tex",
        "--output",
        "out.bib",
    ];
    assert!(parse_cli(&latex_extract_alias).is_ok());

    let latex_check_short = ["dider", "latex", "check", "paper.tex", "-b", "refs.bib"];
    assert!(parse_cli(&latex_check_short).is_ok());

    let format_preprocessed = ["dider", "bibfile", "format", "-i", "refs.bib"];
    assert!(parse_cli(&format_preprocessed).is_ok());
}

#[test]
fn test_auto_enrich_and_provenance_cli_flags() {
    let cli = parse_cli(&["dider", "bibfile", "add", "10.1234/test", "--no-enrich"])
        .expect("b a --no-enrich");
    match cli.command {
        Some(Commands::Bibfile {
            action: commands::bib::BibAction::Add { no_enrich, .. },
        }) => {
            assert!(no_enrich);
        }
        _ => panic!("unexpected command structure"),
    }

    let cli = parse_cli(&[
        "dider",
        "bibfile",
        "merge",
        "src.bib",
        "target.bib",
        "--no-enrich",
    ])
    .expect("b m --no-enrich");
    match cli.command {
        Some(Commands::Bibfile {
            action: commands::bib::BibAction::Merge { no_enrich, .. },
        }) => {
            assert!(no_enrich);
        }
        _ => panic!("unexpected command structure"),
    }

    let cli = parse_cli(&["dider", "bibfile", "extract", "paper.tex", "--no-enrich"])
        .expect("b e --no-enrich");
    match cli.command {
        Some(Commands::Bibfile {
            action: commands::bib::BibAction::Extract { no_enrich, .. },
        }) => {
            assert!(no_enrich);
        }
        _ => panic!("unexpected command structure"),
    }

    let cli = parse_cli(&["dider", "enrich", "metadata", "paper.bib", "--force-enrich"])
        .expect("e m --force-enrich");
    match cli.command {
        Some(Commands::Enrich {
            action: commands::enrich::EnrichAction::Metadata { force_enrich, .. },
        }) => {
            assert!(force_enrich);
        }
        _ => panic!("unexpected command structure"),
    }

    let cli =
        parse_cli(&["dider", "config", "set", "auto-enrich", "off"]).expect("c set auto-enrich");
    match cli.command {
        Some(Commands::Config {
            action: commands::config::ConfigAction::Set { key, value, .. },
        }) => {
            assert_eq!(key, "auto-enrich");
            assert_eq!(value, "off");
        }
        _ => panic!("unexpected command structure"),
    }

    let cli = parse_cli(&["dider", "config", "set", "mark-enriched", "off"])
        .expect("c set mark-enriched");
    match cli.command {
        Some(Commands::Config {
            action: commands::config::ConfigAction::Set { key, value, .. },
        }) => {
            assert_eq!(key, "mark-enriched");
            assert_eq!(value, "off");
        }
        _ => panic!("unexpected command structure"),
    }
}

#[test]
fn test_cli_config_dblp_actions() {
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
fn test_cli_cache_override_flags() {
    let cli = parse_cli(&["dider", "--cache", "config", "show"]).expect("--cache parse");
    assert!(cli.cache);
    assert!(!cli.no_cache);

    let cli2 = parse_cli(&["dider", "--cache", "config", "show"]).expect("--cache parse");
    assert!(cli2.cache);
    assert!(!cli2.no_cache);

    let cli3 = parse_cli(&["dider", "--no-cache", "config", "show"]).expect("--no-cache parse");
    assert!(!cli3.cache);
    assert!(cli3.no_cache);

    let cli4 =
        parse_cli(&["dider", "--refresh-cache", "config", "show"]).expect("--refresh-cache parse");
    assert!(cli4.refresh_cache);

    let err = parse_cli(&["dider", "--cache", "--no-cache", "config", "show"]);
    assert!(err.is_err(), "Expected --cache and --no-cache to conflict");
}

#[test]
fn test_preprocess_args_permutes_file_flag_only_for_supported_subcommands() {
    let to_strs = |cmd: &[&str]| cmd.iter().map(|s| s.to_string()).collect::<Vec<_>>();

    // Supported: add, find, stats, merge
    let raw = to_strs(&["dider", "bibfile", "-f", "refs.bib", "add", "10.1234/test"]);
    assert_eq!(
        preprocess_args(&raw),
        to_strs(&["dider", "bibfile", "add", "10.1234/test", "-f", "refs.bib"])
    );

    let raw = to_strs(&["dider", "bibfile", "-f", "refs.bib", "stats"]);
    assert_eq!(
        preprocess_args(&raw),
        to_strs(&["dider", "bibfile", "stats", "-f", "refs.bib"])
    );

    // Unsupported: lint, format, pdf - must not permute -f to the end
    let raw = to_strs(&["dider", "bibfile", "-f", "refs.bib", "lint"]);
    assert_eq!(preprocess_args(&raw), raw);

    let raw = to_strs(&["dider", "bibfile", "-f", "refs.bib", "format", "file"]);
    assert_eq!(preprocess_args(&raw), raw);
}

#[test]
fn test_merge_conflicts_with_target_and_file_flag() {
    let both = [
        "dider",
        "bibfile",
        "merge",
        "in.bib",
        "target_a.bib",
        "-f",
        "target_b.bib",
    ];
    let res = parse_cli(&both);
    assert!(
        res.is_err(),
        "Expected error when passing both target and -f to merge"
    );

    let positional_only = ["dider", "bibfile", "merge", "in.bib", "target_a.bib"];
    assert!(parse_cli(&positional_only).is_ok());

    let flag_only = ["dider", "bibfile", "merge", "in.bib", "-f", "target_b.bib"];
    assert!(parse_cli(&flag_only).is_ok());
}

#[test]
fn test_extract_rejects_f_flag_for_output() {
    let with_f = ["dider", "bibfile", "extract", "doc.tex", "-f", "out.bib"];
    assert!(
        parse_cli(&with_f).is_err(),
        "bibfile extract must reject -f"
    );

    let with_file = [
        "dider", "bibfile", "extract", "doc.tex", "--file", "out.bib",
    ];
    assert!(
        parse_cli(&with_file).is_err(),
        "bibfile extract must reject --file"
    );

    let with_o = ["dider", "bibfile", "extract", "doc.tex", "-o", "out.bib"];
    assert!(parse_cli(&with_o).is_ok(), "bibfile extract must accept -o");

    let with_out = [
        "dider", "bibfile", "extract", "doc.tex", "--output", "out.bib",
    ];
    assert!(
        parse_cli(&with_out).is_ok(),
        "bibfile extract must accept --out"
    );
}

#[test]
fn test_missing_subcommand_exits_with_clap_missing_subcommand_error() {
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
fn test_diagnostic_messages_cite_canonical_commands() {
    let download_content = std::fs::read_to_string("src/commands/download.rs").unwrap();
    assert!(download_content.contains("dider enrich download"));

    let check_content = std::fs::read_to_string("src/commands/check_citations.rs").unwrap();
    assert!(check_content.contains("dider latex check"));
    assert!(check_content.contains("dider config set main <path>"));

    let fix_content = std::fs::read_to_string("src/commands/fix_keys.rs").unwrap();
    assert!(fix_content.contains("dider latex fix-keys <file.tex>"));
    let fix_one_content = std::fs::read_to_string("src/commands/fix_keys_one.rs").unwrap();
    assert!(fix_one_content.contains("dider latex fix-keys-one <file.tex>"));

    let format_keys_content = std::fs::read_to_string("src/commands/format_keys.rs").unwrap();
    assert!(format_keys_content.contains("dider bibfile format keys"));

    let lint_content = std::fs::read_to_string("src/commands/lint.rs").unwrap();
    assert!(lint_content.contains("dider bibfile lint"));

    let stats_content = std::fs::read_to_string("src/commands/stats.rs").unwrap();
    assert!(stats_content.contains("dider config set main <path>"));

    let find_content = std::fs::read_to_string("src/commands/find.rs").unwrap();
    assert!(find_content.contains("dider config set main <path>"));

    let extract_content = std::fs::read_to_string("src/commands/extract.rs").unwrap();
    assert!(extract_content.contains("dider config set main <path>"));
}

#[test]
fn test_subcommand_short_help_does_not_contain_global_parser() {
    use clap::CommandFactory;

    let mut cmd = Cli::command();
    cmd.build();

    let enrich = cmd.find_subcommand_mut("enrich").expect("enrich");
    let metadata = enrich.find_subcommand_mut("metadata").expect("metadata");
    let help_text = metadata.render_help().to_string();
    assert!(
        !help_text.contains("--parser <PARSER>"),
        "Subcommand metadata -h must not contain global parser flag"
    );

    let mut cmd = Cli::command();
    cmd.build();
    let bib = cmd.find_subcommand_mut("bibfile").expect("bibfile");
    let extract = bib.find_subcommand_mut("extract").expect("extract");
    let help_text = extract.render_help().to_string();
    assert!(
        !help_text.contains("--parser <PARSER>"),
        "Subcommand extract -h must not contain global parser flag"
    );
}

#[test]
fn test_all_subcommand_short_help_line_counts_le_21() {
    use clap::CommandFactory;

    fn check_help_lines(cmd: &mut clap::Command, path: &str) {
        let help = cmd.render_help().to_string();
        let lines = help.lines().count();
        assert!(
            lines <= 21,
            "Short help for '{path}' exceeds 21 lines (got {lines}):\n{help}"
        );
        for sub in cmd.get_subcommands_mut() {
            let sub_name = sub.get_name().to_string();
            let new_path = format!("{path} {sub_name}");
            check_help_lines(sub, &new_path);
        }
    }

    // `build()` propagates global flags so the count matches real `-h` output.
    // The walk starts at the root, so `dider -h` itself is checked too.
    let mut cmd = Cli::command();
    cmd.build();
    check_help_lines(&mut cmd, "dider");
}

#[test]
fn test_extended_help_flag() {
    for args in [
        vec!["dider", "-H"],
        vec!["dider", "bibfile", "-H"],
        vec!["dider", "bibfile", "add", "-H"],
    ] {
        let long: Vec<&str> = args
            .iter()
            .map(|a| if *a == "-H" { "--help" } else { a })
            .collect();
        let short_err = parse_cli(&args).unwrap_err();
        let long_err = parse_cli(&long).unwrap_err();
        assert_eq!(short_err.kind(), clap::error::ErrorKind::DisplayHelp);
        assert_eq!(short_err.to_string(), long_err.to_string(), "{args:?}");
    }

    let err = parse_cli(&["dider", "--help"]).unwrap_err();
    assert_eq!(err.kind(), clap::error::ErrorKind::DisplayHelp);
    let out = err.to_string();
    assert!(out.contains("unified workflows for:"));

    let err_bib = parse_cli(&["dider", "bibfile", "--help"]).unwrap_err();
    assert_eq!(err_bib.kind(), clap::error::ErrorKind::DisplayHelp);

    let err_add = parse_cli(&["dider", "bibfile", "add", "--help"]).unwrap_err();
    assert_eq!(err_add.kind(), clap::error::ErrorKind::DisplayHelp);
    let add_out = err_add.to_string();
    assert!(add_out.contains("dider bibfile add key <KEY>... -f <FILE>"));

    // Literal --help after -- should be treated as query/argument, not help flag
    let find_res = parse_cli(&["dider", "bibfile", "find", "--", "--help"]);
    assert!(find_res.is_ok());
}

#[test]
fn test_nocfg_flag_and_preprocess_args() {
    let stats_cli = parse_cli(&["dider", "--nocfg", "bibfile", "stats"]).expect("nocfg stats");
    assert!(stats_cli.nocfg);

    let enrich_cli = parse_cli(&["dider", "--nocfg", "enrich", "paper.bib"]).expect("nocfg enrich");
    assert!(enrich_cli.nocfg);
    assert!(matches!(
        enrich_cli.command,
        Some(Commands::Enrich {
            action: commands::enrich::EnrichAction::Metadata { .. }
        })
    ));

    let fmt_cli =
        parse_cli(&["dider", "--nocfg", "bibfile", "format", "paper.bib"]).expect("nocfg format");
    assert!(fmt_cli.nocfg);
    assert!(matches!(
        fmt_cli.command,
        Some(Commands::Bibfile {
            action: commands::bib::BibAction::Format { .. }
        })
    ));

    let file_first_cli = parse_cli(&["dider", "--nocfg", "bibfile", "-f", "my.bib", "stats"])
        .expect("nocfg -f stats");
    assert!(file_first_cli.nocfg);
    assert!(matches!(
        file_first_cli.command,
        Some(Commands::Bibfile {
            action: commands::bib::BibAction::Stats { .. }
        })
    ));
}

#[test]
fn test_cache_flags_conflict_and_refresh_combines() {
    // --cache and --no-cache are contradictory: clap rejects the pair.
    assert!(parse_cli(&["dider", "--cache", "--no-cache", "config", "show"]).is_err());
    // --refresh-cache is orthogonal: it may combine with either cache flag
    // (should_read_cache is false either way; see RequestPolicy).
    let refreshed = parse_cli(&["dider", "--refresh-cache", "--cache", "config", "show"])
        .expect("refresh+cache parses");
    assert!(refreshed.refresh_cache && refreshed.cache && !refreshed.no_cache);
    let refreshed_off = parse_cli(&["dider", "--refresh-cache", "--no-cache", "config", "show"])
        .expect("refresh+no-cache parses");
    assert!(refreshed_off.refresh_cache && refreshed_off.no_cache);
    // Neither cache flag set: the config file's enable_cache decides
    // (see test_request_policy_default_follows_config).
    let plain = parse_cli(&["dider", "config", "show"]).expect("plain parses");
    assert!(!plain.cache && !plain.no_cache && !plain.refresh_cache && !plain.nocfg);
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
    assert!(parse_cli(&["dider", "config", "get", "main"]).is_ok());
    assert!(parse_cli(&["dider", "config", "unset", "main"]).is_ok());
}
