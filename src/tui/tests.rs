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
    assert_eq!(tasks[0].group, "Local Paper");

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

    // Move to "Audit paper bibliography" (second task)
    app.handle_key(key(KeyCode::Char('j')));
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
