//! Interactive terminal UI (`dider tui`) for local-paper tasks and CLI exploration.

pub mod app;
pub mod clap_bridge;
pub mod model;
pub mod report_view;
pub mod task_docs;
pub mod tasks;
pub mod ui;
pub mod workspace;

use app::{App, AppAction};
use colored::Colorize;
use crossterm::event::{self, Event, KeyEventKind};
use crossterm::execute;
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use model::{TuiLaunchConfig, format_shell_preview};
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use std::io::{self, IsTerminal, Write};
use std::process::Command;
use workspace::LocalWorkspace;

struct TerminalGuard;

impl TerminalGuard {
    fn enter() -> anyhow::Result<Self> {
        enable_raw_mode()?;
        execute!(io::stdout(), EnterAlternateScreen)?;
        Ok(Self)
    }
}

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        let _ = disable_raw_mode();
        let _ = execute!(io::stdout(), LeaveAlternateScreen);
    }
}

/// Runs the interactive TUI loop, suspending cleanly to execute chosen commands.
pub fn run(launch_config: TuiLaunchConfig) -> anyhow::Result<()> {
    anyhow::ensure!(
        io::stdin().is_terminal() && io::stdout().is_terminal(),
        "'dider tui' requires an interactive terminal (TTY)."
    );

    let cwd = std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."));
    let mut app = App::with_launch_config(LocalWorkspace::scan(&cwd), launch_config);

    loop {
        match run_ui_session(&mut app)? {
            AppAction::Quit => break,
            AppAction::Continue => {}
            AppAction::Run(argv) => {
                let cmd_path = app.selected_command_path();
                let outcome = run_external_dider(&argv)?;
                if let Some(path) = cmd_path {
                    record_tui_command_report(&path, &argv, &cwd, &outcome);
                }
                if !outcome.continue_tui {
                    break;
                }
                app.refresh_workspace(&cwd);
            }
            AppAction::ShowExamples(path) => {
                let mut argv = path;
                argv.push("-E".to_string());
                if !run_external_dider(&argv)?.continue_tui {
                    break;
                }
            }
        }
    }
    Ok(())
}

fn run_ui_session(app: &mut App) -> anyhow::Result<AppAction> {
    let _guard = TerminalGuard::enter()?;
    let backend = CrosstermBackend::new(io::stdout());
    let mut terminal = Terminal::new(backend)?;
    terminal.clear()?;

    loop {
        terminal.draw(|frame| ui::draw(frame, app))?;
        let Event::Key(key) = event::read()? else {
            continue;
        };
        if key.kind != KeyEventKind::Press {
            continue;
        }
        match app.handle_key(key) {
            AppAction::Continue => {}
            action => return Ok(action),
        }
    }
}

struct RunOutcome {
    continue_tui: bool,
    succeeded: bool,
    exit_code: Option<i32>,
}

const RICH_REPORT_KINDS: &[&str] = &[
    "clean_audit",
    "latex_preflight",
    "latex_rekey",
    "latex_check",
    "clean_lint",
];

fn run_external_dider(argv: &[String]) -> anyhow::Result<RunOutcome> {
    let exe = std::env::current_exe()?;
    println!(
        "\n{} {}\n",
        "==>".green().bold(),
        format_shell_preview(argv).cyan().bold()
    );
    let status = Command::new(exe).args(argv).status()?;
    println!();
    if status.success() {
        println!("{}", "[ok] command finished cleanly".green().bold());
    } else if let Some(code) = status.code() {
        println!(
            "{}",
            format!("[exit {code}] command returned non-zero status")
                .yellow()
                .bold()
        );
    } else {
        println!("{}", "[terminated by signal]".red().bold());
    }

    print!("Press Enter to return to dider TUI (or 'q' + Enter to quit): ");
    io::stdout().flush()?;
    let mut line = String::new();
    let read = io::stdin().read_line(&mut line)?;
    let continue_tui = read > 0 && !line.trim().eq_ignore_ascii_case("q");
    Ok(RunOutcome {
        continue_tui,
        succeeded: status.success(),
        exit_code: status.code(),
    })
}

fn record_tui_command_report(
    cmd_path: &[String],
    argv: &[String],
    cwd: &std::path::Path,
    outcome: &RunOutcome,
) {
    use crate::report_cache::{
        CachedReport, ReportStatus, fingerprint_file, load_report, save_report,
    };

    let kind = cmd_path.join("_");
    let ws = LocalWorkspace::scan(cwd);
    let target = report_target_for_kind(&kind, cwd, &ws);
    if RICH_REPORT_KINDS.contains(&kind.as_str())
        && load_report(&kind, &target).is_some_and(|r| r.is_fresh())
    {
        return;
    }

    let mut files = Vec::new();
    let include_tex = kind.starts_with("latex_") || !ws.tex_files.is_empty();
    for bib in &ws.bib_files {
        if let Some(fp) = fingerprint_file(&cwd.join(bib)) {
            files.push(fp);
        }
    }
    if include_tex {
        for tex in &ws.tex_files {
            if let Some(fp) = fingerprint_file(&cwd.join(tex)) {
                files.push(fp);
            }
        }
    }
    let exit_label = outcome
        .exit_code
        .map_or_else(|| "signal".to_string(), |c| format!("exit {c}"));
    let (status, headline) = if outcome.succeeded {
        (ReportStatus::Passed, "PASSED · exit 0".to_string())
    } else {
        (ReportStatus::Failed, format!("FAIL · {exit_label}"))
    };
    let preview = format_shell_preview(argv);
    let mut summary_lines = vec![
        format!("Status: {headline}"),
        format!("Command: {preview}"),
        format!("Hashed files: {}", files.len()),
    ];
    for fp in &files {
        if let Some(name) = std::path::Path::new(&fp.path).file_name() {
            summary_lines.push(format!("  - {}", name.to_string_lossy()));
        }
    }
    save_report(&CachedReport::new(
        &kind,
        &target,
        status,
        headline,
        preview,
        files,
        summary_lines,
    ));
}

fn report_target_for_kind(
    kind: &str,
    cwd: &std::path::Path,
    ws: &LocalWorkspace,
) -> std::path::PathBuf {
    if kind.starts_with("clean_")
        && let Some(bib) = ws.bib_files.first()
    {
        return cwd.join(bib);
    }
    if kind.starts_with("latex_")
        && let Some(tex) = ws.tex_files.first()
    {
        return cwd.join(tex);
    }
    cwd.to_path_buf()
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
