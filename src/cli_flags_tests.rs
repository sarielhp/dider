use super::tests::parse_cli;
use super::*;

#[test]
fn test_global_policy_flags() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let on = parse_cli(&["dider", "--cache", "on", "config", "show"]).expect("--cache on");
    assert_eq!(on.cache, Some(CacheMode::On));

    let off = parse_cli(&["dider", "--cache", "off", "config", "show"]).expect("--cache off");
    assert_eq!(off.cache, Some(CacheMode::Off));

    let refresh =
        parse_cli(&["dider", "--cache", "refresh", "config", "show"]).expect("--cache refresh");
    assert_eq!(refresh.cache, Some(CacheMode::Refresh));

    assert!(parse_cli(&["dider", "--cache", "bogus", "config", "show"]).is_err());
    assert!(parse_cli(&["dider", "--no-cache", "config", "show"]).is_err());
    assert!(parse_cli(&["dider", "--refresh-cache", "config", "show"]).is_err());

    let offline = parse_cli(&["dider", "--offline", "--no-ai", "pdf", "refs", "p.pdf"])
        .expect("--offline --no-ai");
    assert!(offline.offline && offline.no_ai);

    // Policy flags are root-only so subcommand `-h` stays compact.
    assert!(parse_cli(&["dider", "pdf", "refs", "p.pdf", "--offline"]).is_err());
    assert!(parse_cli(&["dider", "pdf", "refs", "p.pdf", "--no-ai"]).is_err());
    assert!(parse_cli(&["dider", "pdf", "cite", "p.pdf", "--no-ai"]).is_err());
    assert!(parse_cli(&["dider", "latex", "extract", "p.tex", "--offline"]).is_err());
}

#[test]
fn test_clean_uniform_write_flags_and_conflicts() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    for cmd in ["fix", "format", "enrich", "versions", "audit"] {
        assert!(parse_cli(&["dider", "clean", cmd, "a.bib"]).is_ok());
        assert!(parse_cli(&["dider", "clean", cmd, "a.bib", "-i"]).is_ok());
        assert!(parse_cli(&["dider", "clean", cmd, "a.bib", "--in-place"]).is_ok());
        assert!(parse_cli(&["dider", "clean", cmd, "a.bib", "-o", "b.bib"]).is_ok());
        assert!(parse_cli(&["dider", "clean", cmd, "a.bib", "--output", "b.bib"]).is_ok());
        assert!(parse_cli(&["dider", "clean", cmd, "a.bib", "-i", "--no-backup"]).is_ok());
        assert!(parse_cli(&["dider", "clean", cmd, "a.bib", "-o", "b.bib", "--no-backup"]).is_ok());
        assert!(parse_cli(&["dider", "clean", cmd, "a.bib", "-i", "-o", "b.bib"]).is_err());
    }
}

#[test]
fn test_clean_audit_and_fix_junk_field_polarity() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let audit = parse_cli(&["dider", "clean", "audit", "a.bib", "--strip-junk-fields"]).unwrap();
    match audit.command {
        Some(Commands::Clean {
            action: commands::clean::CleanAction::Audit(args),
        }) => {
            assert!(args.strip_junk_fields);
            assert!(!args.in_place);
        }
        other => panic!("expected clean audit, got {other:?}"),
    }
    assert!(parse_cli(&["dider", "clean", "audit", "a.bib", "--keep-junk-fields"]).is_err());

    let fix = parse_cli(&["dider", "clean", "fix", "a.bib", "--strip-junk-fields"]).unwrap();
    match fix.command {
        Some(Commands::Clean {
            action: commands::clean::CleanAction::Fix(args),
        }) => assert!(args.strip_junk_fields),
        other => panic!("expected clean fix, got {other:?}"),
    }
}

#[test]
fn test_latex_extract_and_rekey_flags() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let ext = parse_cli(&[
        "dider",
        "latex",
        "extract",
        "doc.tex",
        "--source",
        "a.bib",
        "--compile",
        "--prune",
        "--no-enrich",
        "-o",
        "out.bib",
    ])
    .expect("latex extract");
    match ext.command {
        Some(Commands::Latex {
            action:
                commands::latex::LatexAction::Extract {
                    compile,
                    prune,
                    no_enrich,
                    source,
                    output,
                    ..
                },
        }) => {
            assert!(compile && prune && no_enrich);
            assert_eq!(source, vec!["a.bib"]);
            assert_eq!(output.as_deref(), Some("out.bib"));
        }
        other => panic!("expected latex extract, got {other:?}"),
    }
    assert!(parse_cli(&["dider", "latex", "extract", "doc.tex", "--no-compile"]).is_err());
    assert!(parse_cli(&["dider", "latex", "extract", "doc.tex", "-f", "out.bib"]).is_err());

    assert!(parse_cli(&["dider", "latex", "rekey", "doc.tex", "--tex-only", "-c"]).is_ok());
    assert!(
        parse_cli(&[
            "dider",
            "latex",
            "rekey",
            "doc.tex",
            "--tex-only",
            "--key-style",
            "bbt"
        ])
        .is_err()
    );
}

#[test]
fn test_bib_pull_requires_keys_and_file() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    assert!(parse_cli(&["dider", "bib", "pull", "k1", "-f", "paper.bib"]).is_ok());
    assert!(parse_cli(&["dider", "bib", "pull", "k1"]).is_err());
    assert!(parse_cli(&["dider", "bib", "pull", "-f", "paper.bib"]).is_err());
}
