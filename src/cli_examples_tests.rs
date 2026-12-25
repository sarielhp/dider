use super::tests::{parse_cli, parse_or_has_examples};
use super::*;

#[test]
fn test_examples_flag_contexts() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let cli = parse_cli(&["dider", "-E"]).expect("dider -E");
    assert!(cli.examples);

    let cli = parse_cli(&["dider", "bib", "stats", "-E"]).expect("dider bib stats -E");
    assert!(cli.examples);
    assert!(matches!(cli.command, Some(Commands::Bib { .. })));

    let cli = parse_cli(&["dider", "latex", "extract", "paper.tex", "-E"])
        .expect("dider latex extract paper.tex -E");
    assert!(cli.examples);
    assert!(matches!(cli.command, Some(Commands::Latex { .. })));

    let cli = parse_cli(&["dider", "--examples"]).expect("dider --examples");
    assert!(cli.examples);

    assert!(parse_or_has_examples(&["dider", "bib", "-E"]));
    assert!(parse_or_has_examples(&["dider", "clean", "audit", "-E"]));
    assert!(parse_or_has_examples(&["dider", "pdf", "refs", "-E"]));
}

const ALL_EXAMPLE_SUBCOMMANDS: &[&[&str]] = &[
    &[],
    &["bib"],
    &["bib", "add"],
    &["bib", "pull"],
    &["bib", "import"],
    &["bib", "export"],
    &["bib", "find"],
    &["bib", "stats"],
    &["bib", "merge"],
    &["clean"],
    &["clean", "lint"],
    &["clean", "fix"],
    &["clean", "format"],
    &["clean", "enrich"],
    &["clean", "versions"],
    &["clean", "audit"],
    &["clean", "verify"],
    &["pdf"],
    &["pdf", "cite"],
    &["pdf", "refs"],
    &["pdf", "fetch"],
    &["latex"],
    &["latex", "check"],
    &["latex", "extract"],
    &["latex", "rekey"],
    &["latex", "preflight"],
    &["config"],
    &["config", "init"],
    &["config", "show"],
    &["config", "set"],
    &["config", "dblp"],
    &["config", "dblp", "install"],
    &["config", "dblp", "status"],
    &["config", "dblp", "remove"],
    &["config", "cache"],
    &["config", "cache", "stats"],
    &["config", "cache", "clean"],
    &["tui"],
    &["undo"],
];

#[test]
fn test_examples_dispatch_all_subcommands() {
    for path in ALL_EXAMPLE_SUBCOMMANDS {
        assert!(examples::dispatch(path), "Failed dispatch for {:?}", path);
    }

    assert!(!examples::dispatch(&["bibfile"]));
    assert!(!examples::dispatch(&["enrich"]));
    assert!(!examples::dispatch(&["audit"]));
    assert!(!examples::dispatch(&["format"]));
    assert!(!examples::dispatch(&["lint"]));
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
fn test_examples_flag_non_hijacking() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let find_cmd = ["dider", "bib", "find", "examples"];
    let cli = parse_cli(&find_cmd).expect("bib find examples");
    assert!(!cli.examples);
    match cli.command {
        Some(Commands::Bib {
            action: commands::bib::BibAction::Find { query, .. },
        }) => assert_eq!(query, vec!["examples"]),
        other => panic!("Expected BibAction::Find, got {other:?}"),
    }
}
