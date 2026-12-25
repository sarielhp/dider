use super::app::{App, AppAction, Focus, InputMode, Tab};
use super::clap_bridge::commands_from_clap;
use super::model::{FieldKind, FieldValue, FileFilter, build_command, format_shell_preview};
use super::tasks::build_tasks;
use super::workspace::LocalWorkspace;
use crate::cli::Cli;
use clap::Parser;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use std::collections::BTreeSet;

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

fn ctrl(c: char) -> KeyEvent {
    KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL)
}

fn sample_workspace() -> LocalWorkspace {
    LocalWorkspace {
        cwd_label: "my-paper".to_string(),
        tex_files: vec!["paper.tex".to_string()],
        bib_files: vec!["refs.bib".to_string(), "paper_refs.bib".to_string()],
        pdf_files: vec!["draft.pdf".to_string()],
        bak_targets: vec!["refs.bib".to_string()],
        main_bib: Some("/tmp/main.bib".to_string()),
        primary_tex_has_declared_bib: false,
        declared_bibs: Vec::new(),
        command_reports: std::collections::HashMap::new(),
    }
}

#[test]
fn test_workspace_scan_prioritizes_documentclass_and_declared_bib() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("alpha.tex"), "\\section{Intro}\n").unwrap();
    std::fs::write(
        dir.path().join("main.tex"),
        "\\documentclass{article}\n% \\bibliography{ignored}\n\\bibliography{paper}\n",
    )
    .unwrap();
    std::fs::write(dir.path().join("a_refs.bib"), "").unwrap();
    std::fs::write(dir.path().join("aaa.bib"), "").unwrap();
    std::fs::write(dir.path().join("paper.bib"), "").unwrap();
    std::fs::write(dir.path().join("paper.bib.bak"), "").unwrap();
    std::fs::write(dir.path().join("scan.pdf"), b"%PDF-1.4").unwrap();

    let ws = LocalWorkspace::scan(dir.path());
    assert_eq!(ws.tex_files, vec!["main.tex", "alpha.tex"]);
    assert_eq!(ws.bib_files, vec!["paper.bib", "aaa.bib", "a_refs.bib"]);
    assert_eq!(ws.pdf_files, vec!["scan.pdf"]);
    assert_eq!(ws.bak_targets, vec!["paper.bib"]);
    assert!(ws.summary_badge().contains("2 .tex"));
    assert!(ws.summary_badge().contains("3 .bib"));
    assert!(ws.summary_badge().contains("1 .bak"));
}

#[test]
fn test_workspace_scan_empty_dir() {
    let dir = tempfile::tempdir().unwrap();
    let ws = LocalWorkspace::scan(dir.path());
    assert!(ws.tex_files.is_empty());
    assert!(ws.bib_files.is_empty());
    assert!(ws.summary_badge().contains("no local paper files"));
}

#[test]
fn test_all_tasks_build_valid_cli_invocations() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let ws = sample_workspace();
    let tasks = build_tasks(&ws);
    assert!(!tasks.is_empty());
    assert_eq!(tasks[0].group, "Quick Actions");

    for spec in &tasks {
        let mut values = spec.default_values();
        for (field, val) in spec.fields.iter().zip(values.iter_mut()) {
            if field.required && val.is_empty() {
                *val = match &field.kind {
                    FieldKind::Text | FieldKind::FilePicker(_) => {
                        FieldValue::Text("sample".to_string())
                    }
                    FieldKind::Choice(opts) => {
                        FieldValue::Text(opts.first().cloned().unwrap_or_default())
                    }
                    FieldKind::Bool => FieldValue::Bool(true),
                };
            }
        }
        let built = build_command(spec, &values);
        assert!(
            built.missing.is_empty(),
            "task '{}' missing {:?}",
            spec.title,
            built.missing
        );

        let mut full_argv = vec!["dider".to_string()];
        full_argv.extend(built.argv.clone());
        assert!(
            Cli::try_parse_from(&full_argv).is_ok(),
            "task '{}' produced invalid argv: {:?}",
            spec.title,
            full_argv
        );
    }
}

#[test]
fn test_clap_bridge_covers_all_non_tui_leaf_commands() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let ws = sample_workspace();
    let cmds = commands_from_clap(&ws);
    let titles: BTreeSet<&str> = cmds.iter().map(|c| c.title.as_str()).collect();

    assert_eq!(cmds.len(), 30, "expected 30 leaf commands, got {titles:?}");
    assert!(!titles.contains("tui"));
    assert!(titles.contains("clean audit"));
    assert!(titles.contains("bib pull"));
    assert!(titles.contains("latex rekey"));
    assert!(titles.contains("pdf refs"));
    assert!(titles.contains("config dblp install"));
    assert!(titles.contains("undo"));
}

#[test]
fn test_shell_preview_quotes_spaces() {
    let argv = vec![
        "clean".to_string(),
        "verify".to_string(),
        "note-24".to_string(),
        "--note".to_string(),
        "Personal communication".to_string(),
    ];
    assert_eq!(
        format_shell_preview(&argv),
        "dider clean verify note-24 --note 'Personal communication'"
    );
}

#[test]
fn test_app_navigation_toggle_filter_and_run() {
    let mut app = App::new(sample_workspace());
    assert_eq!(app.tab, Tab::Tasks);
    assert_eq!(app.focus, Focus::List);

    // Opens directly on "Audit paper bibliography" inside Quick Actions
    assert_eq!(
        app.selected_spec().unwrap().title,
        "Audit paper bibliography"
    );
    app.handle_key(key(KeyCode::Char('j')));
    assert_eq!(
        app.selected_spec().unwrap().title,
        "Re-key paper .bib & \\cite tags"
    );
    app.handle_key(key(KeyCode::Char('k')));
    assert_eq!(
        app.selected_spec().unwrap().title,
        "Audit paper bibliography"
    );

    // Enter Form pane, toggle "Write in place (-i)" (row 2)
    app.handle_key(key(KeyCode::Enter));
    assert_eq!(app.focus, Focus::Form);
    app.handle_key(key(KeyCode::Char('j'))); // field_idx 1 = Bibliography
    app.handle_key(key(KeyCode::Char('j'))); // field_idx 2 = Write in place (-i)
    app.handle_key(key(KeyCode::Char(' ')));

    // Run via 'r'
    let action = app.handle_key(key(KeyCode::Char('r')));
    assert_eq!(
        action,
        AppAction::Run(vec![
            "clean".to_string(),
            "audit".to_string(),
            "refs.bib".to_string(),
            "-i".to_string(),
        ])
    );

    // Cycle local file on Bibliography field
    app.handle_key(key(KeyCode::Char('k'))); // back to Bibliography
    app.handle_key(key(KeyCode::Right));
    assert_eq!(
        app.form_values[0],
        FieldValue::Text("paper_refs.bib".to_string())
    );

    // Switch to Tab 2 and filter live
    app.handle_key(key(KeyCode::Tab));
    assert_eq!(app.tab, Tab::Commands);
    app.handle_key(key(KeyCode::Char('/')));
    assert_eq!(app.input_mode, InputMode::Filtering);
    for c in "cache stats".chars() {
        app.handle_key(key(KeyCode::Char(c)));
    }
    app.handle_key(key(KeyCode::Enter));
    assert_eq!(app.filtered_indices().len(), 1);
    assert_eq!(app.selected_spec().unwrap().title, "config cache stats");

    // Ctrl+C always quits
    assert_eq!(app.handle_key(ctrl('c')), AppAction::Quit);
}

#[test]
fn test_app_missing_required_field_blocks_run_and_focuses_it() {
    let mut app = App::new(sample_workspace());
    // Filter to "Add paper by DOI"
    app.handle_key(key(KeyCode::Char('/')));
    for c in "add paper".chars() {
        app.handle_key(key(KeyCode::Char(c)));
    }
    app.handle_key(key(KeyCode::Enter));
    let action = app.handle_key(key(KeyCode::Char('r')));
    assert_eq!(action, AppAction::Continue);
    assert!(
        app.status_message
            .as_deref()
            .unwrap()
            .contains("Missing required")
    );
    assert_eq!(app.focus, Focus::Form);
    assert_eq!(app.field_idx, 1);

    // Edit text inline and run
    app.handle_key(key(KeyCode::Enter));
    assert_eq!(app.input_mode, InputMode::EditingText);
    for c in "2106.09685".chars() {
        app.handle_key(key(KeyCode::Char(c)));
    }
    app.handle_key(key(KeyCode::Enter));
    assert_eq!(
        app.handle_key(key(KeyCode::Char('r'))),
        AppAction::Run(vec![
            "bib".to_string(),
            "add".to_string(),
            "2106.09685".to_string(),
            "-f".to_string(),
            "refs.bib".to_string(),
        ])
    );

    // Check file filter helper
    assert_eq!(
        sample_workspace().files_for_filter(FileFilter::BakTarget),
        vec!["refs.bib"]
    );
}

#[test]
fn test_required_file_picker_never_cycles_to_empty() {
    let mut app = App::new(sample_workspace());
    app.handle_key(key(KeyCode::Char('/')));
    for c in "lint paper .bib".chars() {
        app.handle_key(key(KeyCode::Char(c)));
    }
    app.handle_key(key(KeyCode::Enter));
    app.handle_key(key(KeyCode::Enter)); // enter form
    app.handle_key(key(KeyCode::Char('j'))); // Bibliography (required)
    assert_eq!(app.form_values[0], FieldValue::Text("refs.bib".to_string()));
    app.handle_key(key(KeyCode::Char(' ')));
    assert_eq!(
        app.form_values[0],
        FieldValue::Text("paper_refs.bib".to_string())
    );
    app.handle_key(key(KeyCode::Char(' ')));
    assert_eq!(app.form_values[0], FieldValue::Text("refs.bib".to_string()));
}

#[test]
fn test_mutually_exclusive_flags_auto_clear_and_clap_validates() {
    let mut app = App::new(sample_workspace());
    // Opens directly on "Audit paper bibliography" inside Quick Actions
    app.handle_key(key(KeyCode::Enter));
    // Toggle -i (field_idx 2 -> pos 1)
    app.handle_key(key(KeyCode::Char('j')));
    app.handle_key(key(KeyCode::Char('j')));
    app.handle_key(key(KeyCode::Char(' ')));
    assert_eq!(app.form_values[1], FieldValue::Bool(true));
    // Enter -o (field_idx 3 -> pos 2) and type out.bib; -i must auto-clear
    app.handle_key(key(KeyCode::Char('j')));
    app.handle_key(key(KeyCode::Enter));
    for c in "out.bib".chars() {
        app.handle_key(key(KeyCode::Char(c)));
    }
    app.handle_key(key(KeyCode::Enter));
    assert_eq!(app.form_values[1], FieldValue::Bool(false));
    assert_eq!(app.form_values[2], FieldValue::Text("out.bib".to_string()));

    // Invalid numeric arg in Tab 2 clean enrich is blocked by clap validation
    app.handle_key(key(KeyCode::Esc));
    app.handle_key(key(KeyCode::Tab));
    app.handle_key(key(KeyCode::Char('/')));
    for c in "clean enrich".chars() {
        app.handle_key(key(KeyCode::Char(c)));
    }
    app.handle_key(key(KeyCode::Enter));
    app.handle_key(key(KeyCode::Enter));
    for _ in 0..5 {
        app.handle_key(key(KeyCode::Char('j')));
    }
    app.handle_key(key(KeyCode::Enter));
    for c in "abc".chars() {
        app.handle_key(key(KeyCode::Char(c)));
    }
    app.handle_key(key(KeyCode::Enter));
    assert_eq!(app.handle_key(key(KeyCode::Char('r'))), AppAction::Continue);
    assert!(app.status_message.is_some());
}

#[test]
fn test_dash_prefixed_positional_inserts_double_dash() {
    let ws = LocalWorkspace {
        cwd_label: "d".to_string(),
        bib_files: vec!["-weird.bib".to_string()],
        ..Default::default()
    };
    let tasks = build_tasks(&ws);
    let audit = tasks
        .iter()
        .find(|t| t.title == "Audit paper bibliography")
        .unwrap();
    let mut vals = audit.default_values();
    vals[1] = FieldValue::Bool(true); // -i
    let built = build_command(audit, &vals);
    assert_eq!(built.argv, vec!["clean", "audit", "-i", "--", "-weird.bib"]);
    let mut full = vec!["dider".to_string()];
    full.extend(built.argv);
    assert!(Cli::try_parse_from(&full).is_ok());
}

#[test]
fn test_header_keeps_workspace_badge_when_filtered_and_esc_clears_filter() {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    let mut app = App::new(sample_workspace());
    app.handle_key(key(KeyCode::Char('/')));
    for c in "format".chars() {
        app.handle_key(key(KeyCode::Char(c)));
    }
    app.handle_key(key(KeyCode::Enter));

    let backend = TestBackend::new(110, 24);
    let mut term = Terminal::new(backend).unwrap();
    term.draw(|f| super::ui::draw(f, &app)).unwrap();
    let buf = term.backend().buffer();
    let header: String = (0..110).map(|x| buf[(x, 1)].symbol()).collect();
    assert!(header.contains("/format"), "header={header:?}");
    assert!(header.contains("1 .bak"), "header={header:?}");

    app.handle_key(key(KeyCode::Esc));
    assert!(app.filter_query.is_empty());
}

#[test]
fn test_launch_config_forwards_root_flags_to_preview_and_argv() {
    use super::model::TuiLaunchConfig;
    let cfg = TuiLaunchConfig {
        offline: true,
        no_ai: true,
        cache: Some(crate::cli::CacheMode::Off),
        nocfg: true,
        parser: Some("nom".to_string()),
    };
    let app = App::with_launch_config(sample_workspace(), cfg);
    let built = app.built_command().unwrap();
    assert_eq!(
        built.argv,
        vec![
            "--nocfg",
            "--parser",
            "nom",
            "--offline",
            "--no-ai",
            "--cache",
            "off",
            "clean",
            "audit",
            "refs.bib",
        ]
    );
    let mut full = vec!["dider".to_string()];
    full.extend(built.argv);
    assert!(Cli::try_parse_from(&full).is_ok());
}

#[test]
fn test_tiny_terminal_renders_resize_message_cleanly() {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    let app = App::new(sample_workspace());
    let backend = TestBackend::new(20, 6);
    let mut term = Terminal::new(backend).unwrap();
    term.draw(|f| super::ui::draw(f, &app)).unwrap();
    let buf = term.backend().buffer();
    let all: String = (0..6)
        .flat_map(|y| (0..20).map(move |x| (x, y)))
        .map(|(x, y)| buf[(x, y)].symbol())
        .collect();
    assert!(all.contains("too small"), "rendered={all:?}");
}

#[test]
fn test_alt_modifier_ignored_and_ctrl_u_clears_edit() {
    let mut app = App::new(sample_workspace());
    assert_eq!(
        app.handle_key(KeyEvent::new(KeyCode::Char('q'), KeyModifiers::ALT)),
        AppAction::Continue
    );
    // Enter Add paper by DOI edit, type text, clear with Ctrl+u
    app.handle_key(key(KeyCode::Char('/')));
    for c in "add paper".chars() {
        app.handle_key(key(KeyCode::Char(c)));
    }
    app.handle_key(key(KeyCode::Enter));
    app.handle_key(key(KeyCode::Enter));
    app.handle_key(key(KeyCode::Char('j')));
    app.handle_key(key(KeyCode::Enter));
    for c in "junk".chars() {
        app.handle_key(key(KeyCode::Char(c)));
    }
    app.handle_key(KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL));
    assert_eq!(app.form_values[0], FieldValue::Text(String::new()));
}

#[test]
fn test_all_clap_bridge_commands_build_parseable_argv() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let ws = sample_workspace();
    for spec in commands_from_clap(&ws) {
        let mut values = spec.default_values();
        for (field, val) in spec.fields.iter().zip(values.iter_mut()) {
            if field.required && val.is_empty() {
                *val = match &field.kind {
                    FieldKind::Text | FieldKind::FilePicker(_) => {
                        FieldValue::Text("sample".to_string())
                    }
                    FieldKind::Choice(opts) => {
                        FieldValue::Text(opts.first().cloned().unwrap_or_default())
                    }
                    FieldKind::Bool => FieldValue::Bool(true),
                };
            }
        }
        let built = build_command(&spec, &values);
        assert!(
            built.missing.is_empty(),
            "clap command '{}' missing {:?}",
            spec.title,
            built.missing
        );
        let mut full = vec!["dider".to_string()];
        full.extend(built.argv);
        assert!(
            Cli::try_parse_from(&full).is_ok(),
            "clap command '{}' produced unparseable argv: {full:?}",
            spec.title
        );
    }
}

#[test]
fn test_declared_bib_leaves_latex_b_flag_empty() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("main.tex"),
        "\\documentclass{article}\n\\input{back}\n",
    )
    .unwrap();
    std::fs::write(dir.path().join("back.tex"), "\\bibliography{a,b}\n").unwrap();
    std::fs::write(dir.path().join("a.bib"), "").unwrap();
    std::fs::write(dir.path().join("b.bib"), "").unwrap();

    let ws_declared = LocalWorkspace::scan(dir.path());
    assert!(ws_declared.primary_tex_has_declared_bib);
    for task in build_tasks(&ws_declared) {
        if matches!(
            task.path.as_slice(),
            [p, c] if p == "latex" && (c == "preflight" || c == "check" || c == "rekey")
        ) {
            let built = build_command(&task, &task.default_values());
            assert!(
                !built.argv.iter().any(|a| a == "-b"),
                "expected no default -b for declared multi-bib in {:?}: {:?}",
                task.path,
                built.argv
            );
        }
    }

    let dir_undeclared = tempfile::tempdir().unwrap();
    std::fs::write(
        dir_undeclared.path().join("main.tex"),
        "\\documentclass{article}\n\\cite{x}\n",
    )
    .unwrap();
    std::fs::write(dir_undeclared.path().join("refs.bib"), "").unwrap();
    let ws_undeclared = LocalWorkspace::scan(dir_undeclared.path());
    assert!(!ws_undeclared.primary_tex_has_declared_bib);
    let preflight = build_tasks(&ws_undeclared)
        .into_iter()
        .find(|t| t.path == ["latex", "preflight"])
        .unwrap();
    let built = build_command(&preflight, &preflight.default_values());
    assert!(built.argv.windows(2).any(|w| w == ["-b", "refs.bib"]));
}

#[test]
fn test_multi_word_split_respects_quotes_and_dashes() {
    use super::model::split_shell_words;
    assert_eq!(
        split_shell_words(r#""literate programming" knuth 'donald e' a\ b"#),
        vec!["literate programming", "knuth", "donald e", "a b"]
    );
    assert_eq!(
        split_shell_words(r#""unclosed phrase"#),
        vec!["unclosed phrase"]
    );

    let ws = sample_workspace();
    let find_spec = build_tasks(&ws)
        .into_iter()
        .find(|t| t.path == ["bib", "find"])
        .unwrap();
    let mut vals = find_spec.default_values();
    vals[0] = FieldValue::Text(r#""literate programming" -dash"#.to_string());
    let built = build_command(&find_spec, &vals);
    let dd_pos = built
        .argv
        .iter()
        .position(|a| a == "--")
        .expect("expected '--' before dash-prefixed multi-word token");
    assert_eq!(
        &built.argv[dd_pos + 1..],
        &["literate programming", "-dash"]
    );
}

#[test]
fn test_no_match_filter_hides_selection_and_blocks_run() {
    let mut app = App::new(sample_workspace());
    app.handle_key(key(KeyCode::Char('/')));
    for c in "zzzzzz_no_such_command".chars() {
        app.handle_key(key(KeyCode::Char(c)));
    }
    app.handle_key(key(KeyCode::Enter));
    assert!(app.selected_spec().is_none());
    assert_eq!(app.handle_key(key(KeyCode::Char('r'))), AppAction::Continue);
    assert_eq!(app.handle_key(key(KeyCode::Enter)), AppAction::Continue);
    assert_eq!(app.focus, Focus::List);
    // Clearing filter with Esc restores selection.
    app.handle_key(key(KeyCode::Esc));
    assert!(app.selected_spec().is_some());
}

#[test]
fn test_ctrl_chars_ignored_in_editing_and_filtering() {
    let mut app = App::new(sample_workspace());
    app.handle_key(key(KeyCode::Char('/')));
    app.handle_key(key(KeyCode::Char('a')));
    app.handle_key(ctrl('w'));
    assert_eq!(app.filter_query, "a");
    app.handle_key(ctrl('u'));
    assert_eq!(app.filter_query, "");
    app.handle_key(key(KeyCode::Esc));

    // Add paper by DOI text edit ignores Ctrl+a/Ctrl+w.
    app.handle_key(key(KeyCode::Char('/')));
    for c in "add paper".chars() {
        app.handle_key(key(KeyCode::Char(c)));
    }
    app.handle_key(key(KeyCode::Enter));
    app.handle_key(key(KeyCode::Enter));
    app.handle_key(key(KeyCode::Char('j')));
    app.handle_key(key(KeyCode::Enter));
    app.handle_key(key(KeyCode::Char('x')));
    app.handle_key(ctrl('a'));
    app.handle_key(ctrl('w'));
    assert_eq!(app.form_values[0], FieldValue::Text("x".to_string()));
}

#[test]
fn test_clap_bridge_source_field_filters() {
    let ws = sample_workspace();
    let specs = commands_from_clap(&ws);
    let bib_add = specs.iter().find(|s| s.path == ["bib", "add"]).unwrap();
    let bib_add_src = bib_add.fields.iter().find(|f| f.id == "source").unwrap();
    assert_eq!(bib_add_src.kind, FieldKind::Text);

    let pdf_refs = specs.iter().find(|s| s.path == ["pdf", "refs"]).unwrap();
    let pdf_refs_src = pdf_refs.fields.iter().find(|f| f.id == "source").unwrap();
    assert_eq!(pdf_refs_src.kind, FieldKind::FilePicker(FileFilter::Bib));

    let bib_merge = specs.iter().find(|s| s.path == ["bib", "merge"]).unwrap();
    let bib_merge_src = bib_merge.fields.iter().find(|f| f.id == "source").unwrap();
    assert_eq!(bib_merge_src.kind, FieldKind::FilePicker(FileFilter::Bib));
}

#[test]
fn test_all_clap_bridge_individual_fields_parse() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let ws = sample_workspace();
    for spec in commands_from_clap(&ws) {
        let mut base = spec.default_values();
        for (field, val) in spec.fields.iter().zip(base.iter_mut()) {
            if field.required && val.is_empty() {
                *val = match &field.kind {
                    FieldKind::Text | FieldKind::FilePicker(_) => {
                        FieldValue::Text("sample".to_string())
                    }
                    FieldKind::Choice(opts) => {
                        FieldValue::Text(opts.first().cloned().unwrap_or_default())
                    }
                    FieldKind::Bool => FieldValue::Bool(true),
                };
            }
        }
        for (i, field) in spec.fields.iter().enumerate() {
            let mut vals = base.clone();
            vals[i] = match &field.kind {
                FieldKind::Bool => FieldValue::Bool(true),
                FieldKind::Choice(opts) => FieldValue::Text(
                    opts.iter()
                        .find(|o| !o.is_empty())
                        .cloned()
                        .unwrap_or_default(),
                ),
                FieldKind::FilePicker(_) => FieldValue::Text(if field.multi_word {
                    "a.bib b.bib".to_string()
                } else {
                    "sample.bib".to_string()
                }),
                FieldKind::Text => {
                    let numeric = matches!(
                        field.id.as_str(),
                        "threads" | "timeout" | "limit" | "min_citations" | "max" | "min_score"
                    );
                    let sample = if numeric {
                        if field.id == "min_score" { "0.8" } else { "3" }
                    } else if field.multi_word {
                        "alpha beta"
                    } else {
                        "val"
                    };
                    FieldValue::Text(sample.to_string())
                }
            };
            let built = build_command(&spec, &vals);
            let mut full = vec!["dider".to_string()];
            full.extend(built.argv);
            assert!(
                Cli::try_parse_from(&full).is_ok(),
                "cmd '{}' field '{}' produced unparseable argv: {full:?}",
                spec.title,
                field.label
            );
        }
    }
}

#[test]
fn test_long_text_edit_keeps_cursor_visible() {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    let mut app = App::new(sample_workspace());
    app.handle_key(key(KeyCode::Char('/')));
    for c in "add paper".chars() {
        app.handle_key(key(KeyCode::Char(c)));
    }
    app.handle_key(key(KeyCode::Enter));
    app.handle_key(key(KeyCode::Enter));
    app.handle_key(key(KeyCode::Char('j')));
    app.handle_key(key(KeyCode::Enter));
    for _ in 0..80 {
        app.handle_key(key(KeyCode::Char('a')));
    }
    for c in "END".chars() {
        app.handle_key(key(KeyCode::Char(c)));
    }

    let backend = TestBackend::new(90, 24);
    let mut term = Terminal::new(backend).unwrap();
    term.draw(|f| super::ui::draw(f, &app)).unwrap();
    let buf = term.backend().buffer();
    let all: String = (0..24)
        .flat_map(|y| (0..90).map(move |x| (x, y)))
        .map(|(x, y)| buf[(x, y)].symbol())
        .collect();
    assert!(all.contains("END▏"), "expected visible cursor tail");
    assert!(all.contains('…'), "expected ellipsis prefix");
}

#[test]
fn test_header_truncates_filter_to_keep_workspace_badge() {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    let mut ws = sample_workspace();
    ws.bak_targets = vec!["paper.tex".to_string(), "refs.bib".to_string()];
    let mut app = App::new(ws);
    app.handle_key(key(KeyCode::Char('/')));
    for c in "Re-key paper .bib".chars() {
        app.handle_key(key(KeyCode::Char(c)));
    }
    app.handle_key(key(KeyCode::Enter));

    let backend = TestBackend::new(100, 24);
    let mut term = Terminal::new(backend).unwrap();
    term.draw(|f| super::ui::draw(f, &app)).unwrap();
    let buf = term.backend().buffer();
    let header_line: String = (0..100).map(|x| buf[(x, 1)].symbol()).collect();
    assert!(
        header_line.contains("2 .bak"),
        "expected full workspace badge in header: {header_line}"
    );
    assert!(
        header_line.contains('…'),
        "expected filter truncated with ellipsis: {header_line}"
    );
}

#[test]
fn test_workspace_discovers_declared_subdir_bib_and_sets_hint() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("bib")).unwrap();
    std::fs::write(dir.path().join("bib/paper.bib"), "").unwrap();
    std::fs::write(dir.path().join("other.bib"), "").unwrap();
    std::fs::write(
        dir.path().join("paper.tex"),
        "\\documentclass{article}\n\\bibliography{./bib/paper}\n",
    )
    .unwrap();

    let ws = LocalWorkspace::scan(dir.path());
    assert_eq!(ws.declared_bibs, vec!["bib/paper.bib"]);
    assert_eq!(ws.bib_files, vec!["bib/paper.bib", "other.bib"]);

    let tasks = build_tasks(&ws);
    let audit = tasks
        .iter()
        .find(|t| t.title == "Audit paper bibliography")
        .unwrap();
    assert_eq!(audit.default_values()[0].as_text(), "bib/paper.bib");

    let preflight = tasks
        .iter()
        .find(|t| t.title == "Preflight paper (all-in-one check)")
        .unwrap();
    let bib_field = preflight.fields.iter().find(|f| f.id == "bib").unwrap();
    assert_eq!(preflight.default_values()[1].as_text(), "");
    assert_eq!(
        bib_field.empty_hint.as_deref(),
        Some("auto from .tex: bib/paper.bib")
    );

    let cmds = commands_from_clap(&ws);
    let clap_preflight = cmds.iter().find(|c| c.title == "latex preflight").unwrap();
    let clap_bib = clap_preflight
        .fields
        .iter()
        .find(|f| f.id == "bib")
        .unwrap();
    assert_eq!(
        clap_bib.empty_hint.as_deref(),
        Some("auto from .tex: bib/paper.bib")
    );
}

#[test]
fn test_preflight_renders_auto_from_tex_hint_without_overriding_argv() {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    let ws = LocalWorkspace {
        cwd_label: "my-paper".to_string(),
        tex_files: vec!["paper.tex".to_string()],
        bib_files: vec!["shortcuts.bib".to_string(), "paper.bib".to_string()],
        primary_tex_has_declared_bib: true,
        declared_bibs: vec!["shortcuts.bib".to_string(), "paper.bib".to_string()],
        ..Default::default()
    };
    let mut app = App::new(ws);
    // Navigate from Quick Actions -> Local Paper: Check -> Preflight paper
    app.handle_key(key(KeyCode::Left));
    app.handle_key(key(KeyCode::Left));
    app.handle_key(key(KeyCode::Down));
    app.handle_key(key(KeyCode::Enter));
    assert_eq!(
        app.selected_spec().unwrap().title,
        "Preflight paper (all-in-one check)"
    );
    let built = build_command(app.selected_spec().unwrap(), &app.form_values);
    assert_eq!(built.argv, vec!["latex", "preflight", "paper.tex"]);

    let backend = TestBackend::new(110, 24);
    let mut term = Terminal::new(backend).unwrap();
    term.draw(|f| super::ui::draw(f, &app)).unwrap();
    let buf = term.backend().buffer();
    let narrow: String = (0..24)
        .flat_map(|y| (0..110).map(move |x| (x, y)))
        .map(|(x, y)| buf[(x, y)].symbol())
        .collect();
    assert!(
        narrow.contains("auto from .tex:"),
        "expected 'auto from .tex:' prefix preserved when narrow: {narrow}"
    );

    let wide_backend = TestBackend::new(140, 24);
    let mut wide_term = Terminal::new(wide_backend).unwrap();
    wide_term.draw(|f| super::ui::draw(f, &app)).unwrap();
    let wide_buf = wide_term.backend().buffer();
    let wide: String = (0..24)
        .flat_map(|y| (0..140).map(move |x| (x, y)))
        .map(|(x, y)| wide_buf[(x, y)].symbol())
        .collect();
    assert!(
        wide.contains("auto from .tex: shortcuts.bib, paper.bib"),
        "expected full auto-from-.tex hint in wide form: {wide}"
    );
}

#[test]
fn test_workspace_discovers_multiline_bib_in_nested_inputs() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("sections")).unwrap();
    std::fs::create_dir_all(dir.path().join("bib")).unwrap();
    std::fs::write(dir.path().join("bib/shortcuts.bib"), "").unwrap();
    std::fs::write(dir.path().join("bib/paper.bib"), "").unwrap();
    std::fs::write(
        dir.path().join("paper.tex"),
        "\\documentclass{article}\n\\input{sections/body}\n",
    )
    .unwrap();
    std::fs::write(
        dir.path().join("sections/body.tex"),
        "\\section{Intro}\n\\input{sections/refs}\n",
    )
    .unwrap();
    std::fs::write(
        dir.path().join("sections/refs.tex"),
        "\\bibliography{\n  ../bib/shortcuts,\n  ../bib/paper\n}\n",
    )
    .unwrap();

    let ws = LocalWorkspace::scan(dir.path());
    assert_eq!(ws.declared_bibs, vec!["bib/shortcuts.bib", "bib/paper.bib"]);
    assert_eq!(ws.bib_files, vec!["bib/paper.bib", "bib/shortcuts.bib"]);

    let tasks = build_tasks(&ws);
    let preflight = tasks
        .iter()
        .find(|t| t.title == "Preflight paper (all-in-one check)")
        .unwrap();
    let bib_field = preflight.fields.iter().find(|f| f.id == "bib").unwrap();
    assert_eq!(preflight.default_values()[1].as_text(), "");
    assert_eq!(
        bib_field.empty_hint.as_deref(),
        Some("auto from .tex: bib/shortcuts.bib, bib/paper.bib")
    );
}

#[test]
fn test_hierarchical_tree_fold_expand_and_filter() {
    use super::app::TreeRow;

    let mut app = App::new(sample_workspace());
    let rows = app.visible_rows();
    // 6 collapsed-by-default group headers + 2 open items under "Quick Actions"
    assert_eq!(rows.len(), 8, "rows={rows:?}");
    assert_eq!(
        app.selected_spec().unwrap().title,
        "Audit paper bibliography"
    );

    // Left jumps to parent group header; Left again collapses it
    app.handle_key(key(KeyCode::Left));
    assert_eq!(app.selected_group().as_deref(), Some("Quick Actions"));
    app.handle_key(key(KeyCode::Left));
    assert_eq!(app.visible_rows().len(), 6);

    // Enter re-expands and lands on the first child
    app.handle_key(key(KeyCode::Enter));
    assert_eq!(app.visible_rows().len(), 8);
    assert_eq!(
        app.selected_spec().unwrap().title,
        "Audit paper bibliography"
    );

    // Collapse "Quick Actions", then move to collapsed "PDF Tools" group and toggle with Space
    app.handle_key(key(KeyCode::Left));
    app.handle_key(key(KeyCode::Left));
    app.handle_key(key(KeyCode::Down));
    assert_eq!(app.selected_group().as_deref(), Some("Local Paper: Check"));
    app.handle_key(key(KeyCode::Down));
    assert_eq!(app.selected_group().as_deref(), Some("Local Paper: Clean"));
    app.handle_key(key(KeyCode::Down));
    assert_eq!(app.selected_group().as_deref(), Some("PDF Tools"));
    app.handle_key(key(KeyCode::Char(' ')));
    assert!(matches!(
        app.selected_tree_row(),
        Some(TreeRow::Group {
            name,
            expanded: true,
            ..
        }) if name == "PDF Tools"
    ));

    // Filtering auto-expands matching collapsed groups and lands on the first item
    app.handle_key(key(KeyCode::Char('/')));
    for c in "download pdf".chars() {
        app.handle_key(key(KeyCode::Char(c)));
    }
    app.handle_key(key(KeyCode::Enter));
    assert_eq!(
        app.selected_spec().unwrap().title,
        "Download PDFs for .bib entries"
    );

    // Clearing filter restores manual collapse state
    app.handle_key(key(KeyCode::Esc));
    assert!(app.filter_query.is_empty());
    assert!(!app.expanded_task_groups.contains("Local Paper: Clean"));
}

#[test]
fn test_all_tasks_and_commands_have_detailed_guides() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let ws = sample_workspace();
    for spec in build_tasks(&ws).into_iter().chain(commands_from_clap(&ws)) {
        assert!(
            spec.long_help.len() > spec.summary.len(),
            "missing detailed guide for '{}' ({:?})",
            spec.title,
            spec.path
        );
        assert!(
            spec.long_help.contains('\n'),
            "expected multi-line guide for '{}' ({:?})",
            spec.title,
            spec.path
        );
        assert!(
            spec.long_help.contains("Files:") || spec.long_help.contains("Network:"),
            "expected Files:/Network: notes for '{}' ({:?})",
            spec.title,
            spec.path
        );
    }
}

#[test]
fn test_docs_overlay_toggles_scrolls_and_lists_options() {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    let mut app = App::new(sample_workspace());
    app.handle_key(key(KeyCode::Enter)); // enter Form pane
    app.handle_key(key(KeyCode::Char('j'))); // focus LaTeX file field
    assert_eq!(app.focus, Focus::Form);

    let backend = TestBackend::new(110, 32);
    let mut term = Terminal::new(backend).unwrap();
    term.draw(|f| super::ui::draw(f, &app)).unwrap();
    let buf = term.backend().buffer();
    let base: String = (0..32)
        .flat_map(|y| (0..110).map(move |x| (x, y)))
        .map(|(x, y)| buf[(x, y)].symbol())
        .collect();
    assert!(!base.contains("What This Command Does"));
    assert!(!base.contains("Option Details"));
    assert!(
        base.contains("[d] Full Docs"),
        "expected [d] Full Docs badge"
    );
    assert!(
        base.contains("d:Full Docs"),
        "expected d:Full Docs footer hint"
    );

    // Open near-fullscreen docs overlay with 'd' while in Form focus
    app.handle_key(key(KeyCode::Char('d')));
    assert!(app.show_docs);
    term.draw(|f| super::ui::draw(f, &app)).unwrap();
    let buf = term.backend().buffer();
    assert_eq!(
        buf[(2, 2)].bg,
        ratatui::style::Color::Rgb(22, 30, 44),
        "expected distinct docs background color inside overlay"
    );
    assert_eq!(
        buf[(108, 30)].bg,
        ratatui::style::Color::Rgb(22, 30, 44),
        "expected near-fullscreen overlay covering (1..width-1, 1..height-1)"
    );
    let overlay: String = (0..32)
        .flat_map(|y| (0..110).map(move |x| (x, y)))
        .map(|(x, y)| buf[(x, y)].symbol())
        .collect();
    assert!(overlay.contains("Command Docs"), "overlay={overlay}");
    assert!(overlay.contains("Audits every entry"), "overlay={overlay}");
    assert!(overlay.contains("Files:"), "overlay={overlay}");
    assert!(overlay.contains("Options:"), "overlay={overlay}");

    // Scroll inside overlay and verify 'q' closes overlay instead of quitting
    assert_eq!(app.doc_scroll, 0);
    app.handle_key(key(KeyCode::Char('j')));
    assert_eq!(app.doc_scroll, 1);
    app.handle_key(key(KeyCode::PageDown));
    assert_eq!(app.doc_scroll, 7);
    app.handle_key(key(KeyCode::Char('k')));
    assert_eq!(app.doc_scroll, 6);
    app.handle_key(key(KeyCode::Char('g')));
    assert_eq!(app.doc_scroll, 0);
    assert_eq!(app.handle_key(key(KeyCode::Char('q'))), AppAction::Continue);
    assert!(!app.show_docs);

    // Group header docs overlay lists included tasks
    app.handle_key(key(KeyCode::Esc)); // back to List
    app.handle_key(key(KeyCode::Left)); // jump to parent group
    app.handle_key(key(KeyCode::Char('d')));
    assert!(app.show_docs);
    term.draw(|f| super::ui::draw(f, &app)).unwrap();
    let buf = term.backend().buffer();
    let group_overlay: String = (0..32)
        .flat_map(|y| (0..110).map(move |x| (x, y)))
        .map(|(x, y)| buf[(x, y)].symbol())
        .collect();
    assert!(group_overlay.contains("Category Docs"));
    assert!(group_overlay.contains("Included tasks:"));
    assert!(group_overlay.contains("Audit paper bibliography"));
    assert!(group_overlay.contains("Re-key paper"));
}
