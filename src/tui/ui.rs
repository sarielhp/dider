//! `ratatui` renderer for `dider tui`.

use crate::tui::app::{App, Focus, InputMode, Tab, TreeRow};
use crate::tui::model::{FieldKind, FieldSpec, FieldValue, format_shell_preview};
use crate::tui::{report_view, task_docs};
use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{
    Block, Borders, Clear, List, ListItem, ListState, Padding, Paragraph, Wrap,
};

const DOCS_BG: Color = Color::Rgb(22, 30, 44);
const DOCS_FG: Color = Color::Rgb(230, 236, 245);

/// Draws the full TUI frame.
pub fn draw(frame: &mut Frame, app: &App) {
    let area = frame.area();
    if area.width < 40 || area.height < 12 {
        let msg = Paragraph::new(
            "Terminal too small (need >= 40x12).\nResize window or press q to quit.",
        )
        .wrap(Wrap { trim: false })
        .style(Style::default().fg(Color::Yellow))
        .block(Block::default().borders(Borders::ALL).title(" dider tui "));
        frame.render_widget(msg, area);
        return;
    }
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3),
            Constraint::Min(10),
            Constraint::Length(4),
        ])
        .split(area);

    render_header(frame, app, chunks[0]);
    render_body(frame, app, chunks[1]);
    render_footer(frame, app, chunks[2]);

    if app.show_docs {
        render_docs_overlay(frame, app, area);
    }
    if app.show_report {
        report_view::render_report_overlay(frame, app, area);
    }
    if app.show_help {
        render_help_overlay(frame, area);
    }
}

fn render_header(frame: &mut Frame, app: &App, area: Rect) {
    let tab1_style = if app.tab == Tab::Tasks {
        Style::default()
            .fg(Color::Black)
            .bg(Color::Green)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(Color::Gray)
    };
    let tab2_style = if app.tab == Tab::Commands {
        Style::default()
            .fg(Color::Black)
            .bg(Color::Cyan)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(Color::Gray)
    };

    let mut spans = vec![
        Span::styled(" [1] Local Paper & Tasks ", tab1_style),
        Span::raw("  "),
        Span::styled(" [2] All Commands ", tab2_style),
        Span::raw("   "),
    ];
    let badge = app.workspace.summary_badge();
    if app.input_mode == InputMode::Filtering || !app.filter_query.is_empty() {
        let cursor = if app.input_mode == InputMode::Filtering {
            "▏"
        } else {
            ""
        };
        let inner_w = area.width.saturating_sub(2) as usize;
        let tabs_w = 48usize;
        let chrome_w = 3 + cursor.chars().count();
        let budget = inner_w.saturating_sub(tabs_w + badge.chars().count() + chrome_w);
        let shown = if budget >= 4 {
            tail_window(&app.filter_query, budget)
        } else {
            tail_window(&app.filter_query, 8)
        };
        spans.push(Span::styled(
            format!("/{shown}{cursor}  "),
            Style::default().fg(Color::Yellow),
        ));
    }
    spans.push(Span::styled(badge, Style::default().fg(Color::DarkGray)));
    if let Some(report_badge) = report_view::header_status_span(&app.workspace) {
        spans.push(Span::raw("  "));
        spans.push(report_badge);
    }

    let header = Paragraph::new(Line::from(spans)).block(
        Block::default()
            .borders(Borders::ALL)
            .title(" dider tui ")
            .title_style(
                Style::default()
                    .fg(Color::Green)
                    .add_modifier(Modifier::BOLD),
            ),
    );
    frame.render_widget(header, area);
}

fn render_body(frame: &mut Frame, app: &App, area: Rect) {
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(42), Constraint::Percentage(58)])
        .split(area);

    render_list_pane(frame, app, cols[0]);
    render_form_pane(frame, app, cols[1]);
}

fn render_list_pane(frame: &mut Frame, app: &App, area: Rect) {
    let rows = app.visible_rows();
    let list = app.active_list();
    let mut items = Vec::with_capacity(rows.len());

    for row in &rows {
        match row {
            TreeRow::Group {
                name,
                count,
                expanded,
            } => {
                let marker = if *expanded { "▾" } else { "▸" };
                items.push(ListItem::new(Line::from(Span::styled(
                    format!("{marker} {name} ({count})"),
                    Style::default()
                        .fg(Color::Cyan)
                        .add_modifier(Modifier::BOLD),
                ))));
            }
            TreeRow::Item(idx) => {
                let spec = &list[*idx];
                let loaded = app.workspace.exact_report_for_command(&spec.path);
                let spans = vec![
                    Span::raw("  "),
                    report_view::menu_status_prefix(loaded),
                    Span::raw(spec.title.clone()),
                ];
                items.push(ListItem::new(Line::from(spans)));
            }
        }
    }

    let selected_row = (!rows.is_empty()).then_some(app.active_row().min(rows.len() - 1));
    if items.is_empty() {
        items.push(ListItem::new(Line::from(Span::styled(
            "  (no matches)",
            Style::default().fg(Color::DarkGray),
        ))));
    }

    let border_color = if app.focus == Focus::List {
        Color::Green
    } else {
        Color::DarkGray
    };
    let title = match app.tab {
        Tab::Tasks => " Tasks (←/→ fold) ",
        Tab::Commands => " Commands (←/→ fold) ",
    };
    let widget = List::new(items)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .border_style(Style::default().fg(border_color))
                .title(title),
        )
        .highlight_style(
            Style::default()
                .bg(Color::Rgb(36, 70, 52))
                .fg(Color::White)
                .add_modifier(Modifier::BOLD),
        )
        .highlight_symbol("▸");

    let mut state = ListState::default();
    state.select(selected_row);
    frame.render_stateful_widget(widget, area, &mut state);
}

fn render_form_pane(frame: &mut Frame, app: &App, area: Rect) {
    let border_color = if app.focus == Focus::Form {
        Color::Green
    } else {
        Color::DarkGray
    };
    let Some(spec) = app.selected_spec() else {
        let body = match app.selected_group() {
            Some(group) => format!(
                "Category: {group}\n\nPress Enter, →, or Space to expand and choose a task."
            ),
            None => "Select a command.".to_string(),
        };
        let empty = Paragraph::new(body).wrap(Wrap { trim: false }).block(
            Block::default()
                .borders(Borders::ALL)
                .border_style(Style::default().fg(border_color))
                .title(" Options ")
                .title_bottom(docs_action_badge().right_aligned()),
        );
        frame.render_widget(empty, area);
        return;
    };

    let form_area = if let Some(loaded) = app.workspace.exact_report_for_command(&spec.path) {
        let chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Length(3), Constraint::Min(5)])
            .split(area);
        report_view::render_status_strip(frame, loaded, chunks[0]);
        chunks[1]
    } else {
        area
    };

    let mut items = Vec::with_capacity(spec.fields.len() + 1);
    items.push(ListItem::new(Line::from(Span::styled(
        " [ ▶ Run Command ]  (Enter or r)",
        Style::default()
            .fg(Color::Green)
            .add_modifier(Modifier::BOLD),
    ))));

    let max_val_width = form_area.width.saturating_sub(35).max(8) as usize;
    for (i, field) in spec.fields.iter().enumerate() {
        let val = &app.form_values[i];
        let editing = app.input_mode == InputMode::EditingText && app.field_idx == i + 1;
        items.push(render_field_row(field, val, editing, max_val_width));
    }

    let widget = List::new(items)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .border_style(Style::default().fg(border_color))
                .title(format!(" {} ", spec.title))
                .title_bottom(docs_action_badge().right_aligned()),
        )
        .highlight_style(
            Style::default()
                .bg(Color::Rgb(42, 54, 72))
                .add_modifier(Modifier::BOLD),
        )
        .highlight_symbol("▸");

    let mut state = ListState::default();
    state.select(Some(app.field_idx));
    frame.render_stateful_widget(widget, form_area, &mut state);
}

fn render_field_row(
    field: &FieldSpec,
    val: &FieldValue,
    editing: bool,
    max_val_width: usize,
) -> ListItem<'static> {
    let req_mark = if field.required && val.is_empty() {
        Span::styled(
            "* ",
            Style::default().fg(Color::Red).add_modifier(Modifier::BOLD),
        )
    } else {
        Span::raw("  ")
    };
    let label = Span::styled(
        format!("{:<26}", field.label),
        Style::default().fg(if field.is_root_policy {
            Color::Yellow
        } else {
            Color::White
        }),
    );
    let value_span = match (&field.kind, val) {
        (FieldKind::Bool, FieldValue::Bool(true)) => {
            Span::styled("[x]", Style::default().fg(Color::Green))
        }
        (FieldKind::Bool, FieldValue::Bool(false)) => {
            Span::styled("[ ]", Style::default().fg(Color::DarkGray))
        }
        (FieldKind::Choice(_), FieldValue::Text(s)) => {
            let shown = if s.is_empty() { "default" } else { s.as_str() };
            Span::styled(format!("< {shown} >"), Style::default().fg(Color::Cyan))
        }
        (FieldKind::FilePicker(_), FieldValue::Text(s)) => {
            let suffix = if editing { "▏" } else { "" };
            let shown = if s.is_empty() && !editing {
                if let Some(hint) = &field.empty_hint {
                    format!("({})", head_window(hint, max_val_width.saturating_sub(3)))
                } else {
                    "(none — Space/Enter)".to_string()
                }
            } else if editing {
                tail_window(s, max_val_width.saturating_sub(5))
            } else {
                s.clone()
            };
            let style = if editing {
                Style::default().fg(Color::Yellow)
            } else if s.is_empty() {
                Style::default().fg(Color::DarkGray)
            } else {
                Style::default().fg(Color::Cyan)
            };
            Span::styled(format!("< {shown}{suffix} >"), style)
        }
        (FieldKind::Text, FieldValue::Text(s)) => {
            let suffix = if editing { "▏" } else { "" };
            let shown = if s.is_empty() && !editing {
                "(Enter to type)".to_string()
            } else if editing {
                tail_window(s, max_val_width.saturating_sub(1))
            } else {
                s.clone()
            };
            let style = if editing {
                Style::default().fg(Color::Yellow)
            } else if s.is_empty() {
                Style::default().fg(Color::DarkGray)
            } else {
                Style::default().fg(Color::White)
            };
            Span::styled(format!("{shown}{suffix}"), style)
        }
        _ => Span::raw(""),
    };
    ListItem::new(Line::from(vec![
        req_mark,
        label,
        Span::raw(" "),
        value_span,
    ]))
}

fn head_window(s: &str, max_chars: usize) -> String {
    let limit = max_chars.max(4);
    if s.chars().count() <= limit {
        return s.to_string();
    }
    let mut out = String::with_capacity(limit + 3);
    out.extend(s.chars().take(limit - 1));
    out.push('…');
    out
}

fn tail_window(s: &str, max_chars: usize) -> String {
    let limit = max_chars.max(4);
    let count = s.chars().count();
    if count <= limit {
        return s.to_string();
    }
    let skip = count - (limit - 1);
    let mut out = String::with_capacity(s.len());
    out.push('…');
    out.extend(s.chars().skip(skip));
    out
}

fn docs_action_badge() -> Line<'static> {
    Line::from(Span::styled(
        " [d] Full Docs  [E] Examples ",
        Style::default()
            .fg(Color::Black)
            .bg(Color::Cyan)
            .add_modifier(Modifier::BOLD),
    ))
}

fn near_fullscreen_rect(area: Rect) -> Rect {
    if area.width < 10 || area.height < 8 {
        return area;
    }
    Rect::new(
        area.x + 1,
        area.y + 1,
        area.width.saturating_sub(2),
        area.height.saturating_sub(2),
    )
}

fn render_docs_overlay(frame: &mut Frame, app: &App, area: Rect) {
    let popup = near_fullscreen_rect(area);
    frame.render_widget(Clear, popup);

    let (title, lines) = if let Some(spec) = app.selected_spec() {
        (
            " Command Docs — ↑↓/PgUp/PgDn:scroll  Esc/d/q:close ",
            build_command_doc_lines(spec),
        )
    } else if let Some(group) = app.selected_group() {
        (
            " Category Docs — ↑↓/PgUp/PgDn:scroll  Esc/d/q:close ",
            build_group_doc_lines(app, &group),
        )
    } else {
        (
            " Docs — Esc/d/q:close ",
            vec![Line::from("No command or category selected.")],
        )
    };

    let base_style = Style::default().fg(DOCS_FG).bg(DOCS_BG);
    let title_style = Style::default()
        .fg(Color::Black)
        .bg(Color::Cyan)
        .add_modifier(Modifier::BOLD);
    let widget = Paragraph::new(lines)
        .style(base_style)
        .wrap(Wrap { trim: false })
        .scroll((app.doc_scroll, 0))
        .block(
            Block::default()
                .borders(Borders::ALL)
                .border_style(Style::default().fg(Color::Cyan).bg(DOCS_BG))
                .style(base_style)
                .padding(Padding::horizontal(1))
                .title(Span::styled(title, title_style)),
        );
    frame.render_widget(widget, popup);
}

fn build_command_doc_lines(spec: &crate::tui::model::CommandSpec) -> Vec<Line<'static>> {
    let mut lines = vec![Line::from(vec![
        Span::styled(
            spec.title.clone(),
            Style::default()
                .fg(Color::Green)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw("  —  "),
        Span::styled(
            format!("dider {}", spec.path.join(" ")),
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        ),
    ])];
    lines.push(Line::from(""));
    for raw in spec.long_help.lines() {
        lines.push(Line::from(raw.to_string()));
    }
    let regular: Vec<&FieldSpec> = spec.fields.iter().filter(|f| !f.is_root_policy).collect();
    let policy: Vec<&FieldSpec> = spec.fields.iter().filter(|f| f.is_root_policy).collect();
    append_doc_fields(&mut lines, "Options:", &regular, Color::Yellow);
    append_doc_fields(&mut lines, "Global Policy Flags:", &policy, Color::DarkGray);
    lines
}

fn append_doc_fields(
    lines: &mut Vec<Line<'static>>,
    heading: &str,
    fields: &[&FieldSpec],
    heading_color: Color,
) {
    if fields.is_empty() {
        return;
    }
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        heading.to_string(),
        Style::default()
            .fg(heading_color)
            .add_modifier(Modifier::BOLD),
    )));
    for field in fields {
        let req = if field.required { " (required)" } else { "" };
        lines.push(Line::from(vec![
            Span::styled(
                format!("  {}{req}: ", field.label),
                Style::default()
                    .fg(Color::White)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(field.help.clone(), Style::default().fg(Color::Gray)),
        ]));
    }
}

fn build_group_doc_lines(app: &App, group: &str) -> Vec<Line<'static>> {
    let mut lines = vec![
        Line::from(Span::styled(
            group.to_string(),
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from(""),
    ];
    for raw in task_docs::group_guide(group).lines() {
        lines.push(Line::from(raw.to_string()));
    }
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "Included tasks:",
        Style::default()
            .fg(Color::Yellow)
            .add_modifier(Modifier::BOLD),
    )));
    for spec in app.active_list().iter().filter(|s| s.group == group) {
        lines.push(Line::from(vec![
            Span::styled(
                format!("  • {}: ", spec.title),
                Style::default()
                    .fg(Color::White)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(spec.summary.clone(), Style::default().fg(Color::Gray)),
        ]));
    }
    lines
}

fn render_footer(frame: &mut Frame, app: &App, area: Rect) {
    let preview_line = match (&app.status_message, app.built_command()) {
        (Some(msg), _) => Line::from(Span::styled(
            format!(" ! {msg}"),
            Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD),
        )),
        (None, Some(built)) if !built.missing.is_empty() => Line::from(vec![
            Span::styled(
                format!("$ {}", format_shell_preview(&built.argv)),
                Style::default().fg(Color::DarkGray),
            ),
            Span::styled(
                format!("   [missing: {}]", built.missing.join(", ")),
                Style::default().fg(Color::Yellow),
            ),
        ]),
        (None, Some(built)) => Line::from(Span::styled(
            format!("$ {}", format_shell_preview(&built.argv)),
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        )),
        (None, None) => Line::from(""),
    };

    let keys_line = match app.input_mode {
        InputMode::EditingText => Line::from(Span::styled(
            " Editing: type text  Backspace:delete  Enter/Esc:done",
            Style::default().fg(Color::DarkGray),
        )),
        InputMode::Filtering => Line::from(Span::styled(
            " Filter: type query  Backspace:delete  Enter:apply  Esc:clear",
            Style::default().fg(Color::DarkGray),
        )),
        InputMode::Normal => Line::from(vec![
            Span::styled(
                " Tab:tab  /:filter  ↑↓:nav  ←→:fold/edit  ",
                Style::default().fg(Color::DarkGray),
            ),
            Span::styled(
                "d:Full Docs",
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::raw("  "),
            Span::styled(
                "R:Report",
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                "  r:run  E:ex  ?:help  q:quit",
                Style::default().fg(Color::DarkGray),
            ),
        ]),
    };
    let footer = Paragraph::new(vec![preview_line, keys_line])
        .block(Block::default().borders(Borders::ALL).title(" Command "));
    frame.render_widget(footer, area);
}

fn render_help_overlay(frame: &mut Frame, area: Rect) {
    let popup = centered_rect(78, 68, area);
    frame.render_widget(Clear, popup);
    let lines = vec![
        Line::from(Span::styled(
            "dider tui — Keyboard Shortcuts",
            Style::default()
                .fg(Color::Green)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from(""),
        Line::from("  1 / 2 / Tab       Switch Tasks vs All Commands"),
        Line::from("  /                 Filter list live"),
        Line::from("  ↑ / ↓ or k / j    Move selection / form row"),
        Line::from("  Enter / → / l     Expand group / open Options / edit field"),
        Line::from("  ← / h             Jump to parent group / collapse group"),
        Line::from("  d                 Full-screen docs for command & options"),
        Line::from("  R                 Full-screen cached command report"),
        Line::from("  ✓ / ✗ / ?         Menu status: passed / failed / files changed"),
        Line::from("  Esc               Return to list pane"),
        Line::from("  Space / ← / →     Toggle bool / cycle choice or local file"),
        Line::from("  e                 Edit text or custom file path"),
        Line::from("  x / Backspace     Clear field"),
        Line::from("  r                 Run command (leaves TUI cleanly)"),
        Line::from("  E                 Show built-in examples for command"),
        Line::from("  ? / q / Ctrl+C    Toggle help / quit"),
    ];
    let help = Paragraph::new(lines)
        .block(Block::default().borders(Borders::ALL).title(" Help "))
        .wrap(Wrap { trim: false });
    frame.render_widget(help, popup);
}

fn centered_rect(percent_x: u16, percent_y: u16, area: Rect) -> Rect {
    let vertical = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Percentage((100 - percent_y) / 2),
            Constraint::Percentage(percent_y),
            Constraint::Percentage((100 - percent_y) / 2),
        ])
        .split(area);
    Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage((100 - percent_x) / 2),
            Constraint::Percentage(percent_x),
            Constraint::Percentage((100 - percent_x) / 2),
        ])
        .split(vertical[1])[1]
}
