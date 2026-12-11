use super::*;

#[tokio::test]
async fn test_fix_missing_file_is_error() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let err = run(FixArgs {
        file: "/nonexistent/nope.bib".to_string(),
        dry_run: false,
        in_place: false,
        output: None,
        no_backup: false,
        strip_junk_fields: false,
    })
    .await
    .unwrap_err()
    .to_string();
    assert!(
        err.contains("file not found: /nonexistent/nope.bib"),
        "{err}"
    );
}

#[test]
fn test_normalize_pages_field() {
    let (res, chg) = normalize_pages_field("180 - 187");
    assert!(chg);
    assert_eq!(res, "180--187");

    let (res2, chg2) = normalize_pages_field("10--20");
    assert!(!chg2);
    assert_eq!(res2, "10--20");
}

#[test]
fn test_normalize_doi_field() {
    let (res, chg) = normalize_doi_field("https://doi.org/10.1007/3-540-45749-6\\_7");
    assert!(chg);
    assert_eq!(res, "10.1007/3-540-45749-6_7");
}

#[test]
fn test_fix_preserves_custom_fields_by_default() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let bib = "@article(test,\n  author = {Smith},\n  title = {Paper},\n  year = {2020},\n  pages = {1-10},\n  my_custom = {keep_me},\n  timestamp = {2020-01-01}\n)\n";
    let (db, rep) = fix_and_parse(bib, false).unwrap();
    assert_eq!(rep.parens_upgraded, 1);
    assert_eq!(rep.pages_fixed, 1);
    assert_eq!(rep.junk_fields_removed, 0);
    let entry = db.entries.first().unwrap();
    assert_eq!(entry.fields.get("my_custom").unwrap(), "keep_me");
    assert_eq!(entry.fields.get("timestamp").unwrap(), "2020-01-01");
}

#[test]
fn test_fix_strips_junk_fields_when_flag_enabled() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let bib = "@article{test,\n  author = {Smith},\n  title = {Paper},\n  year = {2020},\n  my_custom = {keep_me},\n  timestamp = {2020-01-01}\n}\n";
    let (db, rep) = fix_and_parse(bib, true).unwrap();
    assert_eq!(rep.junk_fields_removed, 1);
    let entry = db.entries.first().unwrap();
    assert_eq!(entry.fields.get("my_custom").unwrap(), "keep_me");
    assert!(!entry.fields.contains_key("timestamp"));
}

#[test]
fn test_repair_entry_unbraces_shortcuts() {
    let mut entry = BibEntry::new("key", "article");
    entry.set_field("journal", "{ALGORITHMICA}");
    entry.set_field("booktitle", "{Discrete & Computational Geometry}");

    let mut shortcuts = crate::shortcut_registry::ShortcutRegistry::default();
    shortcuts.parse_content(
        r#"
@string{ALGORITHMICA = "Algorithmica"}
@string{DCG = "Discrete & Computational Geometry"}
"#,
    );

    let mut report = FixReport::default();
    repair_entry(&mut entry, false, &shortcuts, &mut report);

    assert_eq!(entry.fields.get("journal").unwrap(), "ALGORITHMICA");
    assert_eq!(entry.fields.get("booktitle").unwrap(), "DCG");
    assert_eq!(report.shortcuts_unbraced, 2);
}

#[test]
fn test_fix_and_parse_resolves_undefined_macros() {
    let _mutex = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let temp_dir = tempfile::tempdir().unwrap();
    let shortcuts_path = temp_dir.path().join("shortcuts.bib");
    std::fs::write(
        &shortcuts_path,
        "@string{IPL = \"Inform. Process. Lett.\"}\n@string{CACM = \"Commun. ACM\"}\n",
    )
    .unwrap();

    let config_toml = format!("shortcuts_bib = \"{}\"\n", shortcuts_path.display());
    std::fs::write(temp_dir.path().join("config.toml"), config_toml).unwrap();

    let _guard = crate::config::TestEnvGuard::set("DIDER_CONFIG_DIR", temp_dir.path());

    let bib = "@article{test, author = {Author}, title = {Title}, journal = IPL, year = 1980}\n";
    let (db, rep) = fix_and_parse(bib, false).unwrap();
    assert!(rep.macros_resolved.contains(&"IPL".to_string()));
    assert!(db.macros.iter().any(|(k, _)| k == "IPL"));
}

#[test]
fn test_fix_padded_shortcut_heals_and_padded_redefinitions_conflict() {
    let _mutex = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let temp_dir = tempfile::tempdir().unwrap();
    let shortcuts_path = temp_dir.path().join("shortcuts.bib");
    std::fs::write(
        &shortcuts_path,
        "@string{IPL = {Inform. Process. Lett. }}\n",
    )
    .unwrap();
    let config_toml = format!("shortcuts_bib = \"{}\"\n", shortcuts_path.display());
    std::fs::write(temp_dir.path().join("config.toml"), config_toml).unwrap();
    let _guard = crate::config::TestEnvGuard::set("DIDER_CONFIG_DIR", temp_dir.path());

    let bib = "@string{SOCG = {Proc. Annu. Sympos. Comput. Geom. }}\n\
               @string{SOCG = \"Proc. Annu. Sympos. Comput. Geom.\"}\n\
               @string{X = { Foo }}\n\
               @string{X = \"Foo\"}\n\
               @article{k, author = {A}, title = {T}, journal = IPL,\n\
               booktitle = SOCG, year = 2000}\n";
    let (mut db, mut report) = fix_and_parse(bib, false).unwrap();
    assert!(report.macros_resolved.contains(&"IPL".to_string()));
    // The healed definition keeps the shortcuts file's padding.
    assert!(
        db.macros
            .iter()
            .any(|(k, v)| k == "IPL" && v == "Inform. Process. Lett. "),
        "{:?}",
        db.macros
    );
    // Padding is significant (macros are concatenated and BibTeX uses
    // the last definition), so both padded redefinitions survive parsing.
    assert_eq!(
        db.macros
            .iter()
            .filter(|(k, _)| k == "SOCG")
            .cloned()
            .collect::<Vec<_>>(),
        vec![
            (
                "SOCG".to_string(),
                "Proc. Annu. Sympos. Comput. Geom. ".to_string()
            ),
            (
                "SOCG".to_string(),
                "Proc. Annu. Sympos. Comput. Geom.".to_string()
            ),
        ],
        "{:?}",
        db.macros
    );
    assert_eq!(
        db.macros
            .iter()
            .filter(|(k, _)| k == "X")
            .cloned()
            .collect::<Vec<_>>(),
        vec![
            ("X".to_string(), " Foo ".to_string()),
            ("X".to_string(), "Foo".to_string()),
        ],
        "{:?}",
        db.macros
    );
    // ...and whole-file cleanup reports them as conflicting.
    clean_database(&mut db, &mut report, None);
    assert_eq!(
        report.notes.conflicting_macros,
        vec!["SOCG".to_string(), "X".to_string()]
    );
}

#[test]
fn test_fix_args_no_visible_check_alias() {
    use clap::CommandFactory;

    #[derive(clap::Parser, Debug)]
    struct FixWrapper {
        #[command(flatten)]
        args: FixArgs,
    }

    let mut cmd = FixWrapper::command();
    let help = cmd.render_help().to_string();
    assert!(help.contains("--dry-run"), "help must contain --dry-run");
    // visible_alias would render '--check' in the options list
    assert!(
        !help.contains("--check"),
        "help must not advertise --check as a visible alias"
    );
}

#[test]
fn test_fix_args_dry_run_and_in_place_conflict_with_output() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    #[derive(clap::Parser, Debug)]
    struct FixWrapper {
        #[command(flatten)]
        args: FixArgs,
    }
    use clap::Parser;
    assert!(FixWrapper::try_parse_from(["fix", "a.bib", "-c", "-o", "b.bib"]).is_err());
    assert!(FixWrapper::try_parse_from(["fix", "a.bib", "-c", "-i"]).is_err());
    assert!(FixWrapper::try_parse_from(["fix", "a.bib", "-i", "-o", "b.bib"]).is_err());
    assert!(FixWrapper::try_parse_from(["fix", "a.bib", "-i"]).is_ok());
}

#[tokio::test]
async fn test_fix_default_is_preview_and_in_place_writes_backup() {
    // `run` loads the shortcuts registry and configured main bib.
    let _mutex = crate::config::TEST_ENV_MUTEX.lock().await;
    let temp_dir = tempfile::tempdir().unwrap();
    let bib = temp_dir.path().join("legacy.bib");
    let original =
        "@article(k2000,\n  author = {A},\n  title = {T},\n  year = {2000},\n  pages = {1-5}\n)\n";
    std::fs::write(&bib, original).unwrap();
    let base = FixArgs {
        file: bib.to_string_lossy().to_string(),
        dry_run: false,
        in_place: false,
        output: None,
        no_backup: false,
        strip_junk_fields: false,
    };

    run(base.clone()).await.unwrap();
    assert_eq!(
        std::fs::read_to_string(&bib).unwrap(),
        original,
        "default must not write"
    );
    assert!(!temp_dir.path().join("legacy.bib.bak").exists());

    run(FixArgs {
        in_place: true,
        ..base
    })
    .await
    .unwrap();
    let fixed = std::fs::read_to_string(&bib).unwrap();
    assert!(fixed.contains("@article{k2000,"), "{fixed}");
    assert!(fixed.contains("1--5"), "{fixed}");
    assert_eq!(
        std::fs::read_to_string(temp_dir.path().join("legacy.bib.bak")).unwrap(),
        original
    );
}

const MESSY_BIB: &str = r#"% My bibliography -- contact me@example.org

@book{vol93, title = {Volume 93}, year = 1993, editor = {Ed Itor}, publisher = {Pub}}
@string{SOCG91 = "Proc. 7th " # SOCG}
@inproceedings{a91,
  % checked against the proceedings
  author = {Ann Smith and Bo Lee},
  title = {On Foo Bar},
  booktitle = SOCG91,
  year = 1991,
  pages = {1-10},
  note = {},
  year = {1992}
}
@string{SOCG = {Sympos. Comput. Geom.}}
@string{UNUSED = {Nobody uses this}}
@article{j93, author = {Smith, A.}, title = {On Foo Bar}, journal = {J}, year = 1993, crossref = {vol93}}
@inproceedings{SL91, author = {Smith, A. and Lee, B.}, title = {On {Foo}-Bar}, year = {1991}, pages = {1--10}, url = {http://x.org}}
@article{wrongdoi, author = {Carl Jones}, title = {Something Else}, journal = {J}, year = 2000, doi = {10.1/abc}}
@article{rightdoi, author = {Dee Kay}, title = {Real Title}, journal = {J}, year = 2005, doi = {https://doi.org/10.1/ABC}}
@article{uni, author = {Paul Erdős and Kurt G\"odel}, title = {α-approximations — a “survey”}, journal = {J}, year = 2010, url = {http://x.org/é}}
"#;

/// Runs `fix` on a file that BibTeX rejects, checks every cleanup step,
/// that a second run changes nothing, and (when `bibtex` is installed)
/// that BibTeX reads the result without errors.
#[tokio::test]
async fn test_fix_cleans_messy_file_idempotently() {
    let _mutex = crate::config::TEST_ENV_MUTEX.lock().await;
    let temp_dir = tempfile::tempdir().unwrap();
    let _guard = crate::config::TestEnvGuard::set("DIDER_CONFIG_DIR", temp_dir.path());
    let messy = temp_dir.path().join("messy.bib");
    let clean = temp_dir.path().join("clean.bib");
    let again = temp_dir.path().join("again.bib");
    std::fs::write(&messy, MESSY_BIB).unwrap();
    let args = |file: &Path, out: &Path| FixArgs {
        file: file.to_string_lossy().to_string(),
        dry_run: false,
        in_place: false,
        output: Some(out.to_string_lossy().to_string()),
        no_backup: false,
        strip_junk_fields: false,
    };
    run(args(&messy, &clean)).await.unwrap();
    let out = std::fs::read_to_string(&clean).unwrap();

    assert!(
        out.starts_with("% My bibliography -- contact me(at)example.org"),
        "{out}"
    );
    let pos = |needle: &str| {
        out.find(needle)
            .unwrap_or_else(|| panic!("{needle}\n{out}"))
    };
    assert!(pos("@string{SOCG =") < pos("@string{SOCG91 ="));
    assert!(out.contains("@string{UNUSED ="), "unused macros are kept");
    assert!(out.contains(
        "% checked against the proceedings\n% dider: dropped repeated field year = {1992}\n% former-key: SL91\n@inproceedings{a91,"
    ));
    assert!(!out.contains("@inproceedings{SL91"), "duplicate merged");
    assert!(
        out.contains("Paul Erd{\\H{o}}s and Kurt G{\\\"o}del"),
        "{out}"
    );
    assert!(
        out.contains("{$\\alpha$}-approximations --- a ``survey''"),
        "{out}"
    );
    assert!(out.contains("http://x.org/é"), "URLs are left as they are");
    assert!(out.contains("http://x.org"), "merge filled the url");
    assert!(!out.contains("note"), "empty field removed");
    assert!(
        pos("@article{j93") < pos("@book{vol93"),
        "crossref target moved last"
    );
    assert!(out.contains("@article{wrongdoi") && out.contains("@article{rightdoi"));

    run(args(&clean, &again)).await.unwrap();
    assert_eq!(out, std::fs::read_to_string(&again).unwrap(), "idempotent");
    assert_bibtex_reads(temp_dir.path(), "clean");
}

#[tokio::test]
async fn test_fix_output_creates_missing_parent_directory() {
    let _mutex = crate::config::TEST_ENV_MUTEX.lock().await;
    let temp_dir = tempfile::tempdir().unwrap();
    let _guard = crate::config::TestEnvGuard::set("DIDER_CONFIG_DIR", temp_dir.path());
    let bib = temp_dir.path().join("in.bib");
    let original =
        "@article{k,\n  author = {A},\n  title = {T},\n  year = {2020},\n  pages = {1-5}\n}\n";
    std::fs::write(&bib, original).unwrap();
    let out = temp_dir.path().join("sub/dir/out.bib");
    run(FixArgs {
        file: bib.to_string_lossy().to_string(),
        dry_run: false,
        in_place: false,
        output: Some(out.to_string_lossy().to_string()),
        no_backup: false,
        strip_junk_fields: false,
    })
    .await
    .unwrap();
    let written = std::fs::read_to_string(&out).unwrap();
    assert!(written.contains("1--5"), "{written}");
    assert_eq!(std::fs::read_to_string(&bib).unwrap(), original);
}

#[tokio::test]
async fn test_fix_output_to_existing_directory_fails_without_writing() {
    let _mutex = crate::config::TEST_ENV_MUTEX.lock().await;
    let temp_dir = tempfile::tempdir().unwrap();
    let _guard = crate::config::TestEnvGuard::set("DIDER_CONFIG_DIR", temp_dir.path());
    let bib = temp_dir.path().join("in.bib");
    let original = "@article{k, author = {A}, title = {T}, year = {2020}}\n";
    std::fs::write(&bib, original).unwrap();
    let out_dir = temp_dir.path().join("outdir.bib");
    std::fs::create_dir(&out_dir).unwrap();
    for no_backup in [false, true] {
        let res = run(FixArgs {
            file: bib.to_string_lossy().to_string(),
            dry_run: false,
            in_place: false,
            output: Some(out_dir.to_string_lossy().to_string()),
            no_backup,
            strip_junk_fields: false,
        })
        .await;
        assert!(res.is_err(), "no_backup={no_backup}");
        assert!(out_dir.is_dir());
        assert_eq!(std::fs::read_to_string(&bib).unwrap(), original);
        assert!(!temp_dir.path().join("outdir.bib.bak").exists());
    }
}

#[tokio::test]
async fn test_fix_output_naming_the_input_file_rewrites_it_with_backup() {
    let _mutex = crate::config::TEST_ENV_MUTEX.lock().await;
    let temp_dir = tempfile::tempdir().unwrap();
    let _guard = crate::config::TestEnvGuard::set("DIDER_CONFIG_DIR", temp_dir.path());
    let bib = temp_dir.path().join("in.bib");
    let original = "@article{k, author = {A}, title = {T}, year = {2020}, pages = {1-5}}\n";
    std::fs::write(&bib, original).unwrap();
    run(FixArgs {
        file: bib.to_string_lossy().to_string(),
        dry_run: false,
        in_place: false,
        output: Some(bib.to_string_lossy().to_string()),
        no_backup: false,
        strip_junk_fields: false,
    })
    .await
    .unwrap();
    let written = std::fs::read_to_string(&bib).unwrap();
    assert!(written.contains("1--5"), "{written}");
    assert_eq!(
        std::fs::read_to_string(temp_dir.path().join("in.bib.bak")).unwrap(),
        original
    );
}

#[tokio::test]
async fn test_fix_in_place_normalizes_crlf_and_backs_up_original_bytes() {
    let _mutex = crate::config::TEST_ENV_MUTEX.lock().await;
    let temp_dir = tempfile::tempdir().unwrap();
    let _guard = crate::config::TestEnvGuard::set("DIDER_CONFIG_DIR", temp_dir.path());
    let bib = temp_dir.path().join("crlf.bib");
    let original = "@article{k,\r\n  author = {A},\r\n  title = {T},\r\n  year = {2020}\r\n}\r\n";
    std::fs::write(&bib, original).unwrap();
    run(FixArgs {
        file: bib.to_string_lossy().to_string(),
        dry_run: false,
        in_place: true,
        output: None,
        no_backup: false,
        strip_junk_fields: false,
    })
    .await
    .unwrap();
    let fixed = std::fs::read_to_string(&bib).unwrap();
    assert!(!fixed.contains('\r'), "{fixed}");
    assert!(crate::parser::parse_bib(&fixed).unwrap().get("k").is_some());
    assert_eq!(
        std::fs::read(temp_dir.path().join("crlf.bib.bak")).unwrap(),
        original.as_bytes()
    );
}

#[tokio::test]
async fn test_fix_in_place_empty_file_stays_empty_without_backup() {
    let _mutex = crate::config::TEST_ENV_MUTEX.lock().await;
    let temp_dir = tempfile::tempdir().unwrap();
    let _guard = crate::config::TestEnvGuard::set("DIDER_CONFIG_DIR", temp_dir.path());
    let bib = temp_dir.path().join("empty.bib");
    std::fs::write(&bib, "").unwrap();
    run(FixArgs {
        file: bib.to_string_lossy().to_string(),
        dry_run: false,
        in_place: true,
        output: None,
        no_backup: false,
        strip_junk_fields: false,
    })
    .await
    .unwrap();
    assert_eq!(std::fs::read_to_string(&bib).unwrap(), "");
    assert!(!temp_dir.path().join("empty.bib.bak").exists());
}

#[test]
#[ignore = "design question: a leading UTF-8 BOM parses as a @comment holding the BOM and is re-emitted by fix/format; stripping it belongs to the shared parser (outside src/commands/), so decide there whether BOMs are dropped or kept"]
fn test_fix_strips_leading_bom_instead_of_emitting_comment() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let (db, _report) = fix_and_parse(
        "\u{feff}@article{k, author = {A}, title = {T}, year = {2020}}\n",
        false,
    )
    .unwrap();
    let formatted = crate::formatter::format_bibliography(&db);
    assert!(!formatted.contains('\u{feff}'), "{formatted}");
    assert!(formatted.contains("@article{k,"));
}

fn assert_bibtex_reads(dir: &Path, stem: &str) {
    let aux = format!("\\relax\n\\citation{{*}}\n\\bibstyle{{plain}}\n\\bibdata{{{stem}}}\n");
    std::fs::write(dir.join("t.aux"), aux).unwrap();
    let Ok(status) = std::process::Command::new("bibtex")
        .arg("t")
        .current_dir(dir)
        .stdout(std::process::Stdio::null())
        .status()
    else {
        return; // bibtex is not installed
    };
    let log = std::fs::read_to_string(dir.join("t.blg")).unwrap_or_default();
    assert!(!log.contains("error message"), "bibtex errors:\n{log}");
    assert!(
        status.code().is_some_and(|c| c < 2),
        "bibtex failed:\n{log}"
    );
}
