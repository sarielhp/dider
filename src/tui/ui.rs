//! `ratatui` renderer for `dider tui`.

use crate::tui::app::{App, Focus, InputMode, Tab};
use crate::tui::model::{FieldKind, FieldSpec, FieldValue, format_shell_preview};
use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, List, ListItem, ListState, Paragraph, Wrap};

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

    let right = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Percentage(70), Constraint::Percentage(30)])
        .split(cols[1]);

    render_form_pane(frame, app, right[0]);
    render_detail_pane(frame, app, right[1]);
}

fn render_list_pane(frame: &mut Frame, app: &App, area: Rect) {
    let indices = app.filtered_indices();
    let list = app.active_list();
    let selected_idx = app.selected_idx();
    let mut items = Vec::new();
    let mut selected_row = None;
    let mut last_group = String::new();

    for idx in indices {
        let spec = &list[idx];
        if spec.group != last_group {
            last_group = spec.group.clone();
            items.push(ListItem::new(Line::from(Span::styled(
                format!("── {} ", spec.group),
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            ))));
        }
        if idx == selected_idx {
            selected_row = Some(items.len());
        }
        items.push(ListItem::new(Line::from(format!("  {}", spec.title))));
    }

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
        Tab::Tasks => " Tasks ",
        Tab::Commands => " Commands (clap) ",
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
        let empty = Paragraph::new("Select a command.").block(
            Block::default()
                .borders(Borders::ALL)
                .border_style(Style::default().fg(border_color))
                .title(" Options "),
        );
        frame.render_widget(empty, area);
        return;
    };

    let mut items = Vec::with_capacity(spec.fields.len() + 1);
    items.push(ListItem::new(Line::from(Span::styled(
        " [ ▶ Run Command ]  (Enter or r)",
        Style::default()
            .fg(Color::Green)
            .add_modifier(Modifier::BOLD),
    ))));

    let max_val_width = area.width.saturating_sub(35).max(8) as usize;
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
                .title(format!(" {} ", spec.title)),
        )
        .highlight_style(
            Style::default()
                .bg(Color::Rgb(42, 54, 72))
                .add_modifier(Modifier::BOLD),
        )
        .highlight_symbol("▸");

    let mut state = ListState::default();
    state.select(Some(app.field_idx));
    frame.render_stateful_widget(widget, area, &mut state);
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
                "(none — Space/Enter)".to_string()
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

fn render_detail_pane(frame: &mut Frame, app: &App, area: Rect) {
    let text = match (app.focus, app.selected_spec()) {
        (Focus::Form, Some(spec)) if app.field_idx > 0 => spec
            .fields
            .get(app.field_idx - 1)
            .map(|f| f.help.as_str())
            .unwrap_or(&spec.summary),
        (_, Some(spec)) => spec.long_help.as_str(),
        (_, None) => "No command selected.",
    };
    let widget = Paragraph::new(text)
        .wrap(Wrap { trim: false })
        .style(Style::default().fg(Color::Gray))
        .block(Block::default().borders(Borders::ALL).title(" Details "));
    frame.render_widget(widget, area);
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

    let keys = match app.input_mode {
        InputMode::EditingText => " Editing: type text  Backspace:delete  Enter/Esc:done",
        InputMode::Filtering => " Filter: type query  Backspace:delete  Enter:apply  Esc:clear",
        InputMode::Normal => {
            " Tab:tab  /:filter  ↑↓:nav  Enter:edit  Space:toggle  r:run  E:ex  ?:help  q:quit"
        }
    };
    let footer = Paragraph::new(vec![
        preview_line,
        Line::from(Span::styled(keys, Style::default().fg(Color::DarkGray))),
    ])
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
        Line::from("  Enter / → / l     Open Options form / edit field"),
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
