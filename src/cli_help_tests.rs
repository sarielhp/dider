use super::tests::parse_cli;
use super::*;

#[test]
fn test_diagnostic_messages_cite_canonical_commands() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let download_content = std::fs::read_to_string("src/commands/download.rs").unwrap();
    assert!(download_content.contains("dider pdf fetch"));

    let check_content = std::fs::read_to_string("src/commands/check_citations.rs").unwrap();
    assert!(check_content.contains("dider latex check"));
    assert!(check_content.contains("dider config set main <path>"));

    let fix_content = std::fs::read_to_string("src/commands/fix_keys.rs").unwrap();
    assert!(fix_content.contains("dider latex rekey <file.tex>"));
    let fix_one_content = std::fs::read_to_string("src/commands/fix_keys_one.rs").unwrap();
    assert!(fix_one_content.contains("dider latex rekey --tex-only <file.tex>"));
    assert!(fix_one_content.contains("dider clean format --rekey -i <file.bib>"));

    let lint_content = std::fs::read_to_string("src/commands/lint.rs").unwrap();
    assert!(lint_content.contains("dider clean lint"));

    let stats_content = std::fs::read_to_string("src/commands/stats.rs").unwrap();
    assert!(stats_content.contains("dider config set main <path>"));

    let find_content = std::fs::read_to_string("src/commands/find.rs").unwrap();
    assert!(find_content.contains("dider config set main <path>"));

    let extract_content = std::fs::read_to_string("src/commands/extract.rs").unwrap();
    assert!(extract_content.contains("dider config set main <path>"));
}

#[test]
fn test_subcommand_short_help_does_not_contain_global_parser() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    use clap::CommandFactory;

    let mut cmd = Cli::command();
    cmd.build();

    let clean = cmd.find_subcommand_mut("clean").expect("clean");
    let enrich = clean.find_subcommand_mut("enrich").expect("enrich");
    let help_text = enrich.render_help().to_string();
    assert!(
        !help_text.contains("--parser <PARSER>"),
        "Subcommand clean enrich -h must not contain global parser flag"
    );

    let mut cmd = Cli::command();
    cmd.build();
    let latex = cmd.find_subcommand_mut("latex").expect("latex");
    let extract = latex.find_subcommand_mut("extract").expect("extract");
    let help_text = extract.render_help().to_string();
    assert!(
        !help_text.contains("--parser <PARSER>"),
        "Subcommand latex extract -h must not contain global parser flag"
    );
}

#[test]
fn test_all_subcommand_short_help_line_counts_le_21() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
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

    let mut cmd = Cli::command();
    cmd.build();
    check_help_lines(&mut cmd, "dider");
}

#[test]
fn test_extended_help_flag() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    for args in [
        vec!["dider", "-H"],
        vec!["dider", "bib", "-H"],
        vec!["dider", "bib", "add", "-H"],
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

    let find_res = parse_cli(&["dider", "bib", "find", "--", "--help"]);
    assert!(find_res.is_ok());
}
