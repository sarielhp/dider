//! Pure state machine for `dider tui`.

use crate::tui::clap_bridge::commands_from_clap;
use crate::tui::model::{BuiltCommand, CommandSpec, FieldKind, FieldValue, build_command};
use crate::tui::tasks::build_tasks;
use crate::tui::workspace::LocalWorkspace;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Tasks,
    Commands,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Focus {
    List,
    Form,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputMode {
    Normal,
    EditingText,
    Filtering,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AppAction {
    Continue,
    Quit,
    Run(Vec<String>),
    ShowExamples(Vec<String>),
}

/// Complete interactive state of the TUI.
pub struct App {
    pub workspace: LocalWorkspace,
    pub tab: Tab,
    pub focus: Focus,
    pub input_mode: InputMode,
    pub filter_query: String,
    pub tasks: Vec<CommandSpec>,
    pub commands: Vec<CommandSpec>,
    pub task_idx: usize,
    pub cmd_idx: usize,
    pub form_values: Vec<FieldValue>,
    /// `0` is the `[ ▶ Run Command ]` row; `1..=fields.len()` are form fields.
    pub field_idx: usize,
    pub show_help: bool,
    pub status_message: Option<String>,
}

impl App {
    pub fn new(workspace: LocalWorkspace) -> Self {
        let tasks = build_tasks(&workspace);
        let commands = commands_from_clap(&workspace);
        let initial_values = tasks
            .first()
            .map(CommandSpec::default_values)
            .unwrap_or_default();
        Self {
            workspace,
            tab: Tab::Tasks,
            focus: Focus::List,
            input_mode: InputMode::Normal,
            filter_query: String::new(),
            tasks,
            commands,
            task_idx: 0,
            cmd_idx: 0,
            form_values: initial_values,
            field_idx: 0,
            show_help: false,
            status_message: None,
        }
    }

    /// Re-scans `dir` after a command executes and preserves selection where possible.
    pub fn refresh_workspace(&mut self, dir: &Path) {
        let prev_title = self.selected_spec().map(|s| s.title.clone());
        self.workspace = LocalWorkspace::scan(dir);
        self.tasks = build_tasks(&self.workspace);
        self.commands = commands_from_clap(&self.workspace);
        if let Some(title) = prev_title {
            let list = self.active_list();
            if let Some(pos) = list.iter().position(|s| s.title == title) {
                self.set_selected_idx(pos);
            }
        }
        self.clamp_selection();
        self.reset_form();
    }

    pub fn active_list(&self) -> &[CommandSpec] {
        match self.tab {
            Tab::Tasks => &self.tasks,
            Tab::Commands => &self.commands,
        }
    }

    pub fn filtered_indices(&self) -> Vec<usize> {
        let q = self.filter_query.trim().to_ascii_lowercase();
        self.active_list()
            .iter()
            .enumerate()
            .filter(|(_, spec)| matches_filter(spec, &q))
            .map(|(idx, _)| idx)
            .collect()
    }

    pub fn selected_idx(&self) -> usize {
        match self.tab {
            Tab::Tasks => self.task_idx,
            Tab::Commands => self.cmd_idx,
        }
    }

    fn set_selected_idx(&mut self, idx: usize) {
        match self.tab {
            Tab::Tasks => self.task_idx = idx,
            Tab::Commands => self.cmd_idx = idx,
        }
    }

    pub fn selected_spec(&self) -> Option<&CommandSpec> {
        self.active_list().get(self.selected_idx())
    }

    pub fn built_command(&self) -> Option<BuiltCommand> {
        self.selected_spec()
            .map(|spec| build_command(spec, &self.form_values))
    }

    pub fn handle_key(&mut self, key: KeyEvent) -> AppAction {
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            return AppAction::Quit;
        }
        if self.show_help {
            if matches!(key.code, KeyCode::Esc | KeyCode::Char('?' | 'q')) {
                self.show_help = false;
            }
            return AppAction::Continue;
        }
        match self.input_mode {
            InputMode::EditingText => self.handle_editing_key(key),
            InputMode::Filtering => self.handle_filtering_key(key),
            InputMode::Normal => self.handle_normal_key(key),
        }
    }

    fn handle_editing_key(&mut self, key: KeyEvent) -> AppAction {
        let Some(pos) = self.current_field_pos() else {
            self.input_mode = InputMode::Normal;
            return AppAction::Continue;
        };
        match key.code {
            KeyCode::Enter | KeyCode::Esc => {
                self.input_mode = InputMode::Normal;
            }
            KeyCode::Backspace => {
                if let FieldValue::Text(s) = &mut self.form_values[pos] {
                    s.pop();
                }
            }
            KeyCode::Char(c) => {
                if let FieldValue::Text(s) = &mut self.form_values[pos] {
                    s.push(c);
                }
            }
            _ => {}
        }
        AppAction::Continue
    }

    fn handle_filtering_key(&mut self, key: KeyEvent) -> AppAction {
        match key.code {
            KeyCode::Enter | KeyCode::Esc => {
                self.input_mode = InputMode::Normal;
                if key.code == KeyCode::Esc {
                    self.filter_query.clear();
                    self.clamp_selection();
                }
            }
            KeyCode::Backspace => {
                self.filter_query.pop();
                self.clamp_selection();
            }
            KeyCode::Char(c) => {
                self.filter_query.push(c);
                self.clamp_selection();
            }
            _ => {}
        }
        AppAction::Continue
    }

    fn handle_normal_key(&mut self, key: KeyEvent) -> AppAction {
        self.status_message = None;
        match key.code {
            KeyCode::Char('q') => return AppAction::Quit,
            KeyCode::Char('?') => self.show_help = true,
            KeyCode::Char('/') => {
                self.input_mode = InputMode::Filtering;
                self.focus = Focus::List;
            }
            KeyCode::Char('1') => self.switch_tab(Tab::Tasks),
            KeyCode::Char('2') => self.switch_tab(Tab::Commands),
            KeyCode::Tab => {
                let next = match self.tab {
                    Tab::Tasks => Tab::Commands,
                    Tab::Commands => Tab::Tasks,
                };
                self.switch_tab(next);
            }
            KeyCode::Char('r') => return self.trigger_run(),
            KeyCode::Char('E') => {
                if let Some(spec) = self.selected_spec() {
                    return AppAction::ShowExamples(spec.path.clone());
                }
            }
            _ => return self.handle_focused_key(key.code),
        }
        AppAction::Continue
    }

    fn handle_focused_key(&mut self, code: KeyCode) -> AppAction {
        match self.focus {
            Focus::List => self.handle_list_key(code),
            Focus::Form => self.handle_form_key(code),
        }
    }

    fn handle_list_key(&mut self, code: KeyCode) -> AppAction {
        match code {
            KeyCode::Up | KeyCode::Char('k') => self.move_list(-1),
            KeyCode::Down | KeyCode::Char('j') => self.move_list(1),
            KeyCode::Enter | KeyCode::Right | KeyCode::Char('l')
                if self.selected_spec().is_some() =>
            {
                self.focus = Focus::Form;
            }
            _ => {}
        }
        AppAction::Continue
    }

    fn handle_form_key(&mut self, code: KeyCode) -> AppAction {
        let Some(field_count) = self.selected_spec().map(|s| s.fields.len()) else {
            self.focus = Focus::List;
            return AppAction::Continue;
        };
        match code {
            KeyCode::Esc => self.focus = Focus::List,
            KeyCode::Up | KeyCode::Char('k') => {
                self.field_idx = self.field_idx.saturating_sub(1);
            }
            KeyCode::Down | KeyCode::Char('j') => {
                if self.field_idx < field_count {
                    self.field_idx += 1;
                }
            }
            KeyCode::Enter => return self.activate_form_row(),
            KeyCode::Char(' ') => self.cycle_or_toggle_current(1),
            KeyCode::Right | KeyCode::Char('l') => self.cycle_or_toggle_current(1),
            KeyCode::Left | KeyCode::Char('h') => self.cycle_or_toggle_current(-1),
            KeyCode::Char('e') => self.start_edit_if_text(),
            KeyCode::Backspace | KeyCode::Char('x') => self.clear_current_field(),
            _ => {}
        }
        AppAction::Continue
    }

    fn activate_form_row(&mut self) -> AppAction {
        if self.field_idx == 0 {
            return self.trigger_run();
        }
        let Some(pos) = self.current_field_pos() else {
            return AppAction::Continue;
        };
        let Some(kind) = self
            .selected_spec()
            .and_then(|s| s.fields.get(pos))
            .map(|f| f.kind.clone())
        else {
            return AppAction::Continue;
        };
        match kind {
            FieldKind::Bool => self.toggle_bool(pos),
            FieldKind::Choice(_) => self.cycle_choice(pos, 1),
            FieldKind::FilePicker(_) | FieldKind::Text => {
                self.input_mode = InputMode::EditingText;
            }
        }
        AppAction::Continue
    }

    fn trigger_run(&mut self) -> AppAction {
        let Some(spec) = self.selected_spec() else {
            return AppAction::Continue;
        };
        let built = build_command(spec, &self.form_values);
        let first_missing = spec
            .fields
            .iter()
            .zip(self.form_values.iter())
            .position(|(f, v)| f.required && v.is_empty());
        if !built.missing.is_empty() {
            self.status_message = Some(format!("Missing required: {}", built.missing.join(", ")));
            if let Some(pos) = first_missing {
                self.focus = Focus::Form;
                self.field_idx = pos + 1;
            }
            return AppAction::Continue;
        }
        AppAction::Run(built.argv)
    }

    fn switch_tab(&mut self, tab: Tab) {
        if self.tab == tab {
            return;
        }
        self.tab = tab;
        self.focus = Focus::List;
        self.clamp_selection();
        self.reset_form();
    }

    fn move_list(&mut self, delta: isize) {
        let indices = self.filtered_indices();
        if indices.is_empty() {
            return;
        }
        let current = self.selected_idx();
        let pos = indices.iter().position(|&i| i == current).unwrap_or(0) as isize;
        let max = indices.len() as isize - 1;
        let next = (pos + delta).clamp(0, max) as usize;
        self.set_selected_idx(indices[next]);
        self.reset_form();
    }

    fn clamp_selection(&mut self) {
        let indices = self.filtered_indices();
        if let Some(&first) = indices.first()
            && !indices.contains(&self.selected_idx())
        {
            self.set_selected_idx(first);
            self.reset_form();
        }
    }

    fn reset_form(&mut self) {
        self.form_values = self
            .selected_spec()
            .map(CommandSpec::default_values)
            .unwrap_or_default();
        self.field_idx = 0;
    }

    fn current_field_pos(&self) -> Option<usize> {
        self.field_idx.checked_sub(1)
    }

    fn cycle_or_toggle_current(&mut self, delta: isize) {
        let Some(pos) = self.current_field_pos() else {
            return;
        };
        let Some(kind) = self
            .selected_spec()
            .and_then(|s| s.fields.get(pos))
            .map(|f| f.kind.clone())
        else {
            return;
        };
        match kind {
            FieldKind::Bool => self.toggle_bool(pos),
            FieldKind::Choice(opts) => self.cycle_from_list(pos, &opts, delta),
            FieldKind::FilePicker(filter) => {
                let mut opts = vec![String::new()];
                opts.extend(self.workspace.files_for_filter(filter));
                if opts.len() > 1 {
                    self.cycle_from_list(pos, &opts, delta);
                }
            }
            FieldKind::Text => {}
        }
    }

    fn toggle_bool(&mut self, pos: usize) {
        if let Some(FieldValue::Bool(b)) = self.form_values.get_mut(pos) {
            *b = !*b;
        }
    }

    fn cycle_choice(&mut self, pos: usize, delta: isize) {
        if let Some(FieldKind::Choice(opts)) = self
            .selected_spec()
            .and_then(|s| s.fields.get(pos))
            .map(|f| f.kind.clone())
        {
            self.cycle_from_list(pos, &opts, delta);
        }
    }

    fn cycle_from_list(&mut self, pos: usize, opts: &[String], delta: isize) {
        if opts.is_empty() {
            return;
        }
        let Some(FieldValue::Text(cur)) = self.form_values.get_mut(pos) else {
            return;
        };
        let idx = opts.iter().position(|o| o == cur).unwrap_or(0) as isize;
        let len = opts.len() as isize;
        let next = ((idx + delta) % len + len) % len;
        *cur = opts[next as usize].clone();
    }

    fn start_edit_if_text(&mut self) {
        let Some(pos) = self.current_field_pos() else {
            return;
        };
        if let Some(FieldKind::Text | FieldKind::FilePicker(_)) = self
            .selected_spec()
            .and_then(|s| s.fields.get(pos))
            .map(|f| &f.kind)
        {
            self.input_mode = InputMode::EditingText;
        }
    }

    fn clear_current_field(&mut self) {
        let Some(pos) = self.current_field_pos() else {
            return;
        };
        match self.form_values.get_mut(pos) {
            Some(FieldValue::Text(s)) => s.clear(),
            Some(FieldValue::Bool(b)) => *b = false,
            None => {}
        }
    }
}

fn matches_filter(spec: &CommandSpec, query: &str) -> bool {
    if query.is_empty() {
        return true;
    }
    let hay = format!(
        "{} {} {} {}",
        spec.group,
        spec.title,
        spec.path.join(" "),
        spec.summary
    )
    .to_ascii_lowercase();
    query.split_whitespace().all(|term| hay.contains(term))
}
