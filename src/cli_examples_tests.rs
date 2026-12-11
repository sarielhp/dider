use super::tests::{parse_cli, parse_or_has_examples};
use super::*;

#[test]
fn test_examples_flag_contexts() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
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
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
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
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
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
