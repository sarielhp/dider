//! Interactive terminal UI (`dider tui`) for local-paper tasks and CLI exploration.

pub mod app;
pub mod clap_bridge;
pub mod model;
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
                if !run_external_dider(&argv)? {
                    break;
                }
                app.refresh_workspace(&cwd);
            }
            AppAction::ShowExamples(path) => {
                let mut argv = path;
                argv.push("-E".to_string());
                if !run_external_dider(&argv)? {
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

fn run_external_dider(argv: &[String]) -> anyhow::Result<bool> {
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
    if read == 0 {
        return Ok(false);
    }
    Ok(!line.trim().eq_ignore_ascii_case("q"))
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
