use super::*;
use clap::CommandFactory;
use std::collections::BTreeSet;

fn parse_cli(args: &[&str]) -> Result<Cli, clap::Error> {
    let to_strs: Vec<String> = args.iter().map(|s| s.to_string()).collect();
    Cli::try_parse_from(&to_strs)
}

#[test]
fn test_no_hidden_commands_or_arguments() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    fn check_cmd(cmd: &clap::Command, path: &str) {
        let name = if path.is_empty() {
            cmd.get_name().to_string()
        } else {
            format!("{path} {}", cmd.get_name())
        };

        assert!(
            !cmd.is_hide_set(),
            "Violation of AGENTS.md: command '{name}' is marked hidden (`hide = true`)."
        );
        assert_eq!(
            cmd.get_all_aliases().count(),
            cmd.get_visible_aliases().count(),
            "Command '{name}' contains unadvertised aliases"
        );

        for arg in cmd.get_arguments() {
            assert_eq!(
                arg.get_all_aliases().unwrap_or_default(),
                arg.get_visible_aliases().unwrap_or_default(),
                "Argument '{}' on '{name}' contains unadvertised aliases",
                arg.get_id()
            );
            assert!(
                !arg.is_hide_set(),
                "Violation of AGENTS.md: argument '{}' on command '{name}' is marked hidden (`hide = true`).",
                arg.get_id()
            );
        }

        for sub in cmd.get_subcommands() {
            check_cmd(sub, &name);
        }
    }

    let cmd = Cli::command();
    check_cmd(&cmd, "");
}

#[test]
fn test_canonical_root_pillars_only() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let cmd = Cli::command();
    let actual: BTreeSet<&str> = cmd.get_subcommands().map(|s| s.get_name()).collect();
    let expected: BTreeSet<&str> = ["bib", "clean", "config", "latex", "pdf", "tui", "undo"]
        .into_iter()
        .collect();

    assert_eq!(
        actual, expected,
        "Root CLI must contain strictly the 6 canonical pillars."
    );
}

#[test]
fn test_about_and_help_lengths_within_limits() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    fn check_cmd(cmd: &clap::Command) {
        if let Some(about) = cmd.get_about() {
            let len = about.to_string().len();
            assert!(
                len <= 45,
                "Command '{}' about exceeds 45 chars (len={}): {}",
                cmd.get_name(),
                len,
                about
            );
        }
        for arg in cmd.get_arguments() {
            if let Some(help) = arg.get_help() {
                let len = help.to_string().len();
                assert!(
                    len <= 45,
                    "Command '{}' arg '{}' help exceeds 45 chars (len={}): {}",
                    cmd.get_name(),
                    arg.get_id(),
                    len,
                    help
                );
            }
        }
        for sub in cmd.get_subcommands() {
            check_cmd(sub);
        }
    }

    let cmd = Cli::command();
    check_cmd(&cmd);
}

#[test]
fn test_short_flags_have_one_meaning_across_the_tree() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    fn collect(cmd: &clap::Command, path: &str, map: &mut Vec<(char, String, String)>) {
        for arg in cmd.get_arguments() {
            if let (Some(s), Some(l)) = (arg.get_short(), arg.get_long()) {
                map.push((s, l.to_string(), path.to_string()));
            }
        }
        for sub in cmd.get_subcommands() {
            collect(sub, &format!("{path} {}", sub.get_name()), map);
        }
    }
    let mut cmd = Cli::command();
    cmd.build();
    let mut all = Vec::new();
    collect(&cmd, "dider", &mut all);
    for (short, expected) in [
        ('f', "file"),
        ('b', "bib"),
        ('i', "in-place"),
        ('o', "output"),
        ('c', "dry-run"),
        ('t', "threads"),
        ('r', "reset"),
        ('l', "local"),
    ] {
        for (s, long, path) in &all {
            if *s == short {
                assert_eq!(long, expected, "-{short} means --{long} in `{path}`");
            }
        }
    }
    assert!(
        !all.iter().any(|(s, _, _)| *s == 's'),
        "short flag -s must not be reused across commands"
    );
}

#[test]
fn test_json_flag_only_on_reporting_commands() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    for args in [
        vec!["dider", "clean", "audit", "refs.bib", "--json"],
        vec!["dider", "clean", "audit", "refs.bib", "-i", "--json"],
        vec!["dider", "clean", "lint", "refs.bib", "--json"],
        vec!["dider", "bib", "stats", "--json"],
        vec!["dider", "bib", "stats", "-f", "refs.bib", "--json"],
        vec!["dider", "latex", "check", "doc.tex", "--json"],
        vec![
            "dider", "latex", "check", "doc.tex", "-b", "refs.bib", "--json",
        ],
    ] {
        assert!(parse_cli(&args).is_ok(), "{args:?} must parse");
    }
    for args in [
        vec!["dider", "--json", "clean", "audit", "refs.bib"],
        vec!["dider", "bib", "find", "x", "--json"],
        vec!["dider", "latex", "extract", "doc.tex", "--json"],
        vec!["dider", "clean", "fix", "refs.bib", "--json"],
    ] {
        assert!(parse_cli(&args).is_err(), "{args:?} must not parse");
    }
}

#[test]
fn test_latex_subcommands_short_help_and_examples() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let mut cmd = Cli::command();
    cmd.build();
    let latex = cmd.find_subcommand_mut("latex").expect("latex cmd");
    let names: Vec<String> = latex
        .get_subcommands()
        .map(|s| s.get_name().to_string())
        .collect();
    assert_eq!(names, ["check", "extract", "rekey", "preflight"]);
    for name in &names {
        let sub = latex.find_subcommand_mut(name).expect("latex subcommand");
        let short = sub.render_help().to_string();
        let lines = short.lines().count();
        assert!(lines <= 21, "dider latex {name} -h has {lines} lines");
        let long = sub.render_long_help().to_string();
        assert!(
            long.len() > short.len(),
            "dider latex {name} -H adds nothing"
        );
        assert!(
            crate::examples::dispatch(&["latex", name.as_str()]),
            "dider latex {name} -E has no examples"
        );
    }
}

#[tokio::test]
async fn test_undo_command_parses_and_dispatches() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let bib = dir.path().join("refs.bib");
    std::fs::write(&bib, "rewritten\n").unwrap();
    let bib_arg = bib.to_string_lossy().to_string();

    let cli = parse_cli(&["dider", "undo", &bib_arg]).expect("undo parses");
    assert!(
        dispatch_command(cli.command.expect("command"), Default::default())
            .await
            .is_err()
    );
    assert_eq!(std::fs::read_to_string(&bib).unwrap(), "rewritten\n");

    std::fs::write(dir.path().join("refs.bib.bak"), "original\n").unwrap();
    let cli = parse_cli(&["dider", "undo", &bib_arg]).unwrap();
    dispatch_command(cli.command.unwrap(), Default::default())
        .await
        .unwrap();
    assert_eq!(std::fs::read_to_string(&bib).unwrap(), "original\n");

    assert!(parse_cli(&["dider", "undo"]).is_err());
    assert!(parse_cli(&["dider", "undo", "a.bib", "b.bib"]).is_err());
}

fn split_doc_command(line: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    for c in line.chars() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (None, '\'' | '"') => quote = Some(c),
            (None, ' ' | '\t') => {
                if !cur.is_empty() {
                    words.push(std::mem::take(&mut cur));
                }
            }
            (None, '#' | '|' | '>' | '&' | ';') if cur.is_empty() => break,
            (_, c) => cur.push(c),
        }
    }
    if !cur.is_empty() {
        words.push(cur);
    }
    words
}

fn is_meta_invocation(args: &[String]) -> bool {
    args.iter().any(|a| {
        matches!(
            a.as_str(),
            "-h" | "-H" | "--help" | "-E" | "--examples" | "-V" | "--version"
        )
    })
}

#[test]
fn test_documented_commands_parse() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let docs = [
        ("README.md", include_str!("../README.md")),
        ("docs/guide.md", include_str!("../docs/guide.md")),
    ];
    let mut failures = Vec::new();
    for (name, text) in docs {
        let mut in_code = false;
        for (idx, raw) in text.lines().enumerate() {
            let line = raw.trim();
            if line.starts_with("```") {
                in_code = !in_code;
                continue;
            }
            if !in_code || !line.starts_with("dider ") {
                continue;
            }
            let args = split_doc_command(line);
            if is_meta_invocation(&args) {
                continue;
            }
            if let Err(e) = Cli::try_parse_from(&args) {
                failures.push(format!("{name}:{}: `{line}`: {}", idx + 1, e.kind()));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "documented commands that do not parse:\n{}",
        failures.join("\n")
    );
}

#[test]
fn test_every_command_appears_in_readme_command_table() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    fn check(cmd: &clap::Command, table: &str, path: &str) {
        for sub in cmd.get_subcommands() {
            let name = sub.get_name();
            let here = if path.is_empty() {
                name.to_string()
            } else {
                format!("{path} {name}")
            };
            assert!(
                table.contains(&format!("`{name}`")),
                "`{name}` (dider {here}) missing from README.md's command table"
            );
            check(sub, table, &here);
        }
    }

    let readme = include_str!("../README.md");
    let start = readme
        .find("## Command Hierarchy & Usage")
        .expect("README command table heading");
    let rest = &readme[start..];
    let end = rest
        .find("\n###")
        .expect("end of README command table section");
    let table = &rest[..end];

    let mut cmd = Cli::command();
    cmd.build();
    check(&cmd, table, "");
}
