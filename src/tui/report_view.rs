//! Cached command verdict indicators and full-screen report overlay for `dider tui`.

use crate::report_cache::{LoadedReport, ReportStatus};
use crate::tui::app::App;
use crate::tui::workspace::LocalWorkspace;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, Padding, Paragraph, Wrap};

const REPORT_BG: Color = Color::Rgb(22, 30, 44);
const REPORT_FG: Color = Color::Rgb(230, 236, 245);

/// Clean display label for a canonical report kind (`clean_audit` -> `audit`).
pub fn kind_label(kind: &str) -> String {
    match kind {
        "clean_audit" => "audit".to_string(),
        "clean_lint" => "lint".to_string(),
        "clean_fix" => "fix".to_string(),
        "clean_format" => "format".to_string(),
        "clean_enrich" => "enrich".to_string(),
        "clean_versions" => "versions".to_string(),
        "latex_rekey" => "rekey".to_string(),
        "latex_preflight" => "preflight".to_string(),
        "latex_check" => "check".to_string(),
        "latex_extract" => "extract".to_string(),
        other => other.replace('_', " "),
    }
}

/// Fixed-width `✓ ` / `✗ ` / `? ` prefix shown before every command in the menu.
pub fn menu_status_prefix(loaded: Option<&LoadedReport>) -> Span<'static> {
    let Some(loaded) = loaded else {
        return Span::raw("  ");
    };
    if !loaded.is_fresh() {
        Span::styled(
            "? ",
            Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD),
        )
    } else if loaded.report.status == ReportStatus::Passed {
        Span::styled(
            "✓ ",
            Style::default()
                .fg(Color::Green)
                .add_modifier(Modifier::BOLD),
        )
    } else {
        Span::styled(
            "✗ ",
            Style::default().fg(Color::Red).add_modifier(Modifier::BOLD),
        )
    }
}

/// Compact badge rendered in the TUI header for the latest cached report.
pub fn header_status_span(ws: &LocalWorkspace) -> Option<Span<'static>> {
    let loaded = ws.latest_report()?;
    let label = kind_label(&loaded.report.kind).to_ascii_uppercase();
    let (state, style) = if !loaded.is_fresh() {
        (
            "? STALE",
            Style::default()
                .fg(Color::Black)
                .bg(Color::Yellow)
                .add_modifier(Modifier::BOLD),
        )
    } else if loaded.report.status == ReportStatus::Passed {
        (
            "✓ PASSED",
            Style::default()
                .fg(Color::Black)
                .bg(Color::Green)
                .add_modifier(Modifier::BOLD),
        )
    } else {
        (
            "✗ FAIL",
            Style::default()
                .fg(Color::White)
                .bg(Color::Red)
                .add_modifier(Modifier::BOLD),
        )
    };
    Some(Span::styled(format!(" [{label}: {state}] "), style))
}

/// Compact 3-line status banner rendered above any command with a cached report.
pub fn render_status_strip(frame: &mut Frame, loaded: &LoadedReport, area: Rect) {
    let (border_color, verdict_span) = if !loaded.is_fresh() {
        (
            Color::Yellow,
            Span::styled(
                "? STALE",
                Style::default()
                    .fg(Color::Yellow)
                    .add_modifier(Modifier::BOLD),
            ),
        )
    } else if loaded.report.status == ReportStatus::Passed {
        (
            Color::Green,
            Span::styled(
                "✓ PASSED",
                Style::default()
                    .fg(Color::Green)
                    .add_modifier(Modifier::BOLD),
            ),
        )
    } else {
        (
            Color::Red,
            Span::styled(
                "✗ FAIL",
                Style::default().fg(Color::Red).add_modifier(Modifier::BOLD),
            ),
        )
    };
    let detail = if loaded.is_fresh() {
        loaded.report.headline.clone()
    } else {
        format!(
            "{}  (changed: {})",
            loaded.report.headline,
            loaded.stale_files.join(", ")
        )
    };
    let label = kind_label(&loaded.report.kind);
    let body = Paragraph::new(Line::from(vec![
        verdict_span,
        Span::raw("  "),
        Span::styled(detail, Style::default().fg(Color::White)),
    ]))
    .block(
        Block::default()
            .borders(Borders::ALL)
            .border_style(Style::default().fg(border_color))
            .title(format!(" Last {label} "))
            .title_bottom(
                Line::from(Span::styled(
                    " [R] Full Report ",
                    Style::default()
                        .fg(Color::Black)
                        .bg(Color::Cyan)
                        .add_modifier(Modifier::BOLD),
                ))
                .right_aligned(),
            ),
    );
    frame.render_widget(body, area);
}

/// Near-fullscreen dark-slate overlay displaying the cached command report.
pub fn render_report_overlay(frame: &mut Frame, app: &App, area: Rect) {
    let popup = Rect {
        x: area.x.saturating_add(1),
        y: area.y.saturating_add(1),
        width: area.width.saturating_sub(2).max(1),
        height: area.height.saturating_sub(2).max(1),
    };
    frame.render_widget(Clear, popup);

    let loaded = app
        .selected_spec()
        .and_then(|spec| app.workspace.report_for_command(&spec.path))
        .or_else(|| app.workspace.latest_report());

    let (title, lines) = match loaded {
        Some(l) => (
            format!(
                " Report: {} ({}) ",
                l.report.display_name,
                kind_label(&l.report.kind)
            ),
            build_report_lines(l),
        ),
        None => (
            " Report ".to_string(),
            vec![
                Line::from(Span::styled(
                    "No cached report for this directory.",
                    Style::default()
                        .fg(Color::Yellow)
                        .add_modifier(Modifier::BOLD),
                )),
                Line::from(""),
                Line::from(
                    "Run a command (such as Audit, Re-key, or Preflight) to record a cached report.",
                ),
            ],
        ),
    };
    let footer = Line::from(Span::styled(
        " ↑↓/j/k/PgDn/PgUp/g/G:scroll  Esc/q/R:close ",
        Style::default()
            .fg(Color::Cyan)
            .add_modifier(Modifier::BOLD),
    ));
    let widget = Paragraph::new(lines)
        .scroll((app.report_scroll, 0))
        .wrap(Wrap { trim: false })
        .style(Style::default().fg(REPORT_FG).bg(REPORT_BG))
        .block(
            Block::default()
                .borders(Borders::ALL)
                .border_style(Style::default().fg(Color::Cyan))
                .style(Style::default().bg(REPORT_BG))
                .padding(Padding::new(2, 2, 1, 1))
                .title(Span::styled(
                    title,
                    Style::default()
                        .fg(Color::Cyan)
                        .add_modifier(Modifier::BOLD),
                ))
                .title_bottom(footer.right_aligned()),
        );
    frame.render_widget(widget, popup);
}

fn build_report_lines(loaded: &LoadedReport) -> Vec<Line<'static>> {
    let status_span = if !loaded.is_fresh() {
        Span::styled(
            format!("? STALE  —  {}", loaded.report.headline),
            Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD),
        )
    } else if loaded.report.status == ReportStatus::Passed {
        Span::styled(
            format!("✓ {}", loaded.report.headline),
            Style::default()
                .fg(Color::Green)
                .add_modifier(Modifier::BOLD),
        )
    } else {
        Span::styled(
            format!("✗ {}", loaded.report.headline),
            Style::default().fg(Color::Red).add_modifier(Modifier::BOLD),
        )
    };
    let mut lines = vec![
        Line::from(status_span),
        Line::from(""),
        Line::from(format!("Command:   {}", loaded.report.command)),
        Line::from(format!("Recorded:  {}", loaded.report.timestamp)),
        Line::from(format!(
            "Checked:   {} hashed file(s)",
            loaded.report.files.len()
        )),
    ];
    if !loaded.is_fresh() {
        lines.push(Line::from(Span::styled(
            format!(
                "Stale:     modified or missing since last run: {}",
                loaded.stale_files.join(", ")
            ),
            Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD),
        )));
    }
    lines.push(Line::from(""));
    for raw in &loaded.report.summary_lines {
        let style = if raw.contains("[ERROR]") {
            Style::default().fg(Color::Red)
        } else if raw.contains("[WARN]") {
            Style::default().fg(Color::Yellow)
        } else {
            Style::default().fg(REPORT_FG)
        };
        lines.push(Line::from(Span::styled(raw.clone(), style)));
    }
    lines
}

#[cfg(test)]
#[path = "report_view_tests.rs"]
mod tests;
