use super::tests::parse_cli;
use super::*;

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
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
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
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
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
fn test_cli_cache_override_flags() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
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
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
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
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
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
fn test_nocfg_flag_and_preprocess_args() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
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
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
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
