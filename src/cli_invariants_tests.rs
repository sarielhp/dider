use super::*;
use clap::CommandFactory;
use std::collections::BTreeSet;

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
fn test_removed_aliases_and_abbreviations_are_rejected() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    for args in [
        vec!["dider", "b", "stats"],
        vec!["dider", "bib", "stats"],
        vec!["dider", "bibfile", "s"],
        vec!["dider", "conf", "show"],
        vec!["dider", "config", "cache", "rm"],
        vec!["dider", "audit", "refs.bib", "--check"],
        vec!["dider", "audit", "refs.bib", "--out", "out.bib"],
        vec!["dider", "enrich", "metadata", "refs.bib", "--inplace"],
        vec!["dider", "examples"],
    ] {
        assert!(
            parse_cli(&args).is_err(),
            "Removed shortcut parsed: {args:?}"
        );
    }
}

#[test]
fn test_canonical_root_pillars_only() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let cmd = Cli::command();
    let actual: BTreeSet<&str> = cmd.get_subcommands().map(|s| s.get_name()).collect();
    let expected: BTreeSet<&str> = ["audit", "bibfile", "config", "enrich", "latex", "undo"]
        .into_iter()
        .collect();

    assert_eq!(
        actual, expected,
        "Violation of AGENTS.md: root CLI must contain strictly the 6 canonical commands."
    );
}

#[test]
fn test_config_short_help_line_count() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let mut cmd = Cli::command();
    cmd.build();
    let config_cmd = cmd.find_subcommand_mut("config").expect("config cmd");
    let help_text = config_cmd.render_help().to_string();
    let line_count = help_text.lines().count();
    assert!(
        line_count <= 21,
        "dider config -h line count must be <= 21 lines, got {line_count}"
    );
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
    assert_eq!(
        names,
        ["check", "extract", "fix-keys", "fix-keys-one", "preflight"]
    );
    for name in &names {
        let sub = latex.find_subcommand_mut(name).expect("latex subcommand");
        let short = sub.render_help().to_string();
        let lines = short.lines().count();
        assert!(
            lines <= 21,
            "dider latex {name} -h has {lines} lines (max 21)"
        );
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

fn parse_cli(args: &[&str]) -> Result<Cli, clap::Error> {
    let to_strs: Vec<String> = args.iter().map(|s| s.to_string()).collect();
    let proc = preprocess_args(&to_strs);
    Cli::try_parse_from(&proc)
}

#[test]
fn test_canonical_in_place_flags() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let in_place_cases = [
        vec![
            "dider",
            "bibfile",
            "format",
            "file",
            "refs.bib",
            "--in-place",
        ],
        vec![
            "dider",
            "bibfile",
            "format",
            "file",
            "refs.bib",
            "--in-place",
        ],
        vec![
            "dider",
            "bibfile",
            "format",
            "keys",
            "refs.bib",
            "--in-place",
        ],
        vec![
            "dider",
            "bibfile",
            "format",
            "keys",
            "refs.bib",
            "--in-place",
        ],
        vec!["dider", "enrich", "metadata", "refs.bib", "--in-place"],
        vec!["dider", "enrich", "metadata", "refs.bib", "--in-place"],
    ];
    for cmd in in_place_cases {
        assert!(
            parse_cli(&cmd).is_ok(),
            "Failed to parse in-place: {:?}",
            cmd
        );
    }
}

#[test]
fn test_canonical_output_flags() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let output_cases = [
        vec![
            "dider", "enrich", "metadata", "refs.bib", "--output", "out.bib",
        ],
        vec![
            "dider", "enrich", "metadata", "refs.bib", "--output", "out.bib",
        ],
        vec![
            "dider", "latex", "extract", "doc.tex", "--output", "out.bib",
        ],
        vec![
            "dider", "latex", "extract", "doc.tex", "--output", "out.bib",
        ],
        vec![
            "dider",
            "latex",
            "preflight",
            "doc.tex",
            "--output",
            "out.bib",
        ],
    ];
    for cmd in output_cases {
        assert!(parse_cli(&cmd).is_ok(), "Failed to parse output: {:?}", cmd);
    }
}

#[test]
fn test_latex_preflight_interface_is_minimal() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let mut cmd = Cli::command();
    cmd.build();
    let preflight = cmd
        .find_subcommand_mut("latex")
        .and_then(|l| l.find_subcommand_mut("preflight"))
        .expect("latex preflight");
    let own: BTreeSet<&str> = preflight
        .get_arguments()
        .filter(|a| !a.is_global_set())
        .map(|a| a.get_id().as_str())
        .collect();
    let expected: BTreeSet<&str> = ["file", "bib", "output", "no_audit"].into_iter().collect();
    assert_eq!(own, expected);
    let lines = preflight.render_help().to_string().lines().count();
    assert!(lines <= 21, "latex preflight -h has {lines} lines");
    for args in [
        vec!["dider", "latex", "preflight", "p.tex", "--bib", "r.bib"],
        vec!["dider", "latex", "preflight", "p.tex", "--no-audit"],
        vec!["dider", "latex", "preflight", "p.tex", "-E"],
    ] {
        assert!(parse_cli(&args).is_ok(), "{args:?}");
    }
    assert!(parse_cli(&["dider", "latex", "preflight", "p.tex", "--dry-run"]).is_err());
}

#[test]
fn test_canonical_bibfile_flags() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let bibfile_cases = [
        vec!["dider", "bibfile", "add", "10.1234/test", "-f", "out.bib"],
        vec![
            "dider",
            "bibfile",
            "add",
            "10.1234/test",
            "--file",
            "out.bib",
        ],
        vec!["dider", "bibfile", "find", "query", "-f", "search.bib"],
        vec!["dider", "bibfile", "find", "query", "--file", "search.bib"],
        vec!["dider", "bibfile", "stats", "-f", "stats.bib"],
        vec!["dider", "bibfile", "stats", "--file", "stats.bib"],
        vec!["dider", "bibfile", "merge", "in.bib", "-f", "target.bib"],
        vec![
            "dider",
            "bibfile",
            "merge",
            "in.bib",
            "--file",
            "target.bib",
        ],
        vec!["dider", "bibfile", "extract", "doc.tex", "--global"],
        vec!["dider", "bibfile", "extract", "doc.tex", "-o", "target.bib"],
        vec![
            "dider",
            "bibfile",
            "extract",
            "doc.tex",
            "--output",
            "target.bib",
        ],
        vec![
            "dider",
            "bibfile",
            "extract",
            "doc.tex",
            "--output",
            "target.bib",
        ],
        vec!["dider", "bibfile", "extract", "doc.tex", "-s", "source.bib"],
        vec![
            "dider",
            "bibfile",
            "extract",
            "doc.tex",
            "--source",
            "source.bib",
        ],
        vec!["dider", "bibfile", "extract", "doc.tex", "--prune"],
        vec!["dider", "bibfile", "extract", "doc.tex", "--no-compile"],
    ];
    for cmd in bibfile_cases {
        assert!(
            parse_cli(&cmd).is_ok(),
            "Failed to parse bibfile: {:?}",
            cmd
        );
    }
    assert!(parse_cli(&["dider", "bibfile", "extract", "doc.tex", "-f", "target.bib"]).is_err());
    assert!(
        parse_cli(&[
            "dider",
            "bibfile",
            "extract",
            "doc.tex",
            "--file",
            "target.bib"
        ])
        .is_err()
    );
}

#[test]
fn test_canonical_bibfile_pdf_flags() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let pdf_cases = [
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
            "--output",
            "out.bib",
        ],
        vec!["dider", "bibfile", "pdf", "paper.pdf", "--no-enrich"],
        vec!["dider", "bibfile", "pdf", "paper.pdf", "--no-ai"],
        vec!["dider", "bibfile", "pdf", "paper.pdf", "--versions"],
    ];
    for cmd in pdf_cases {
        assert!(
            parse_cli(&cmd).is_ok(),
            "Failed to parse bibfile pdf: {:?}",
            cmd
        );
    }
}

#[test]
fn test_canonical_bibfile_refs_flags() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let refs_cases = [
        vec!["dider", "bibfile", "refs", "paper.pdf"],
        vec!["dider", "bibfile", "refs", "paper.pdf", "-o", "out.bib"],
        vec![
            "dider",
            "bibfile",
            "refs",
            "paper.pdf",
            "--output",
            "out.bib",
        ],
        vec![
            "dider",
            "bibfile",
            "refs",
            "paper.pdf",
            "--output",
            "out.bib",
        ],
        vec!["dider", "bibfile", "refs", "paper.pdf", "--audit"],
        vec!["dider", "bibfile", "refs", "paper.pdf", "--append"],
        vec!["dider", "bibfile", "refs", "paper.pdf", "-o", "-"],
        vec!["dider", "bibfile", "refs", "paper.pdf", "--offline"],
        vec!["dider", "bibfile", "refs", "paper.pdf", "--no-enrich"],
        vec!["dider", "bibfile", "refs", "paper.pdf"],
        vec![
            "dider",
            "bibfile",
            "refs",
            "paper.pdf",
            "--audit",
            "-o",
            "out.bib",
        ],
    ];
    for cmd in refs_cases {
        assert!(
            parse_cli(&cmd).is_ok(),
            "Failed to parse bibfile refs: {:?}",
            cmd
        );
    }
}

#[test]
fn test_canonical_bibfile_import_export_flags() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    for args in [
        vec!["dider", "bibfile", "import", "refs.ris"],
        vec!["dider", "bibfile", "import", "refs.json", "-f", "out.bib"],
        vec![
            "dider", "bibfile", "import", "refs.ris", "--file", "out.bib",
        ],
        vec!["dider", "bibfile", "import", "refs.ris", "--no-enrich"],
        vec!["dider", "bibfile", "-f", "out.bib", "import", "refs.ris"],
        vec!["dider", "bibfile", "export", "refs.bib", "--format", "ris"],
        vec![
            "dider",
            "bibfile",
            "export",
            "refs.bib",
            "--format",
            "csl-json",
            "-o",
            "refs.json",
        ],
        vec![
            "dider", "bibfile", "export", "refs.bib", "--format", "ris", "--output", "x.ris",
        ],
    ] {
        assert!(parse_cli(&args).is_ok(), "Failed to parse: {args:?}");
    }
    for args in [
        vec!["dider", "bibfile", "export", "refs.bib"],
        vec![
            "dider", "bibfile", "export", "refs.bib", "--format", "bibtex",
        ],
        vec!["dider", "bibfile", "export", "refs.bib", "--format", "json"],
        vec!["dider", "bibfile", "export", "refs.bib", "-f", "ris"],
        vec!["dider", "bibfile", "import", "refs.ris", "-o", "out.bib"],
        vec!["dider", "bibfile", "import"],
    ] {
        assert!(parse_cli(&args).is_err(), "{args:?} must not parse");
    }
}

/// Splits a documented shell line into words, honouring simple single and
/// double quotes and stopping at a trailing `#` comment or shell operator.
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
            let words = split_doc_command(line);
            let args = preprocess_args(&words);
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

fn is_meta_invocation(args: &[String]) -> bool {
    args.iter().any(|a| {
        matches!(
            a.as_str(),
            "-h" | "-H" | "--help" | "-E" | "--examples" | "-V" | "--version"
        )
    })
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
        ('i', "in-place"),
        ('o', "output"),
        ('c', "dry-run"),
    ] {
        for (s, long, path) in &all {
            if *s == short {
                assert_eq!(long, expected, "-{short} means --{long} in `{path}`");
            }
        }
    }
}

#[test]
fn test_json_flag_only_on_reporting_commands() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    for args in [
        vec!["dider", "audit", "refs.bib", "--json"],
        vec!["dider", "audit", "refs.bib", "--dry-run", "--json"],
        vec!["dider", "bibfile", "lint", "refs.bib", "--json"],
        vec!["dider", "bibfile", "stats", "--json"],
        vec!["dider", "bibfile", "stats", "-f", "refs.bib", "--json"],
        vec!["dider", "bibfile", "-f", "refs.bib", "stats", "--json"],
        vec!["dider", "latex", "check", "doc.tex", "--json"],
        vec![
            "dider", "latex", "check", "doc.tex", "-b", "refs.bib", "--json",
        ],
    ] {
        assert!(parse_cli(&args).is_ok(), "{args:?} must parse");
    }
    for args in [
        vec!["dider", "--json", "audit", "refs.bib"],
        vec!["dider", "bibfile", "find", "x", "--json"],
        vec!["dider", "latex", "extract", "doc.tex", "--json"],
        vec!["dider", "bibfile", "fix", "refs.bib", "--json"],
    ] {
        assert!(parse_cli(&args).is_err(), "{args:?} must not parse");
    }
}

#[test]
fn test_removed_duplicate_commands_do_not_parse() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    for args in [
        vec!["dider", "config", "set-main", "x.bib"],
        vec!["dider", "config", "reset-main"],
        vec!["dider", "--enable-cache", "config", "show"],
        vec![
            "dider",
            "enrich",
            "metadata",
            "a.bib",
            "--web-search",
            "false",
        ],
        vec!["dider", "enrich", "metadata", "a.bib", "--ai", "false"],
        vec!["dider", "bibfile", "refs", "p.pdf", "--stdout"],
        vec!["dider", "bibfile", "check-citations", "p.tex"],
    ] {
        assert!(parse_cli(&args).is_err(), "{args:?} must not parse");
    }
    assert!(parse_cli(&["dider", "config", "set", "main", ""]).is_ok());
}

#[tokio::test]
async fn test_undo_command_parses_and_dispatches() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let bib = dir.path().join("refs.bib");
    std::fs::write(&bib, "rewritten\n").unwrap();
    let bib_arg = bib.to_string_lossy().to_string();

    let cli = parse_cli(&["dider", "undo", &bib_arg]).expect("undo parses");
    let cmd = cli.command.expect("command");
    assert!(
        dispatch_command(cmd).await.is_err(),
        "undo without a backup must fail"
    );
    assert_eq!(std::fs::read_to_string(&bib).unwrap(), "rewritten\n");

    std::fs::write(dir.path().join("refs.bib.bak"), "original\n").unwrap();
    let cli = parse_cli(&["dider", "undo", &bib_arg]).unwrap();
    dispatch_command(cli.command.unwrap()).await.unwrap();
    assert_eq!(std::fs::read_to_string(&bib).unwrap(), "original\n");

    assert!(parse_cli(&["dider", "undo"]).is_err());
    assert!(parse_cli(&["dider", "undo", "a.bib", "b.bib"]).is_err());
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
