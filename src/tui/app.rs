//! Pure state machine for `dider tui`.

use crate::tui::clap_bridge::commands_from_clap;
use crate::tui::model::{
    BuiltCommand, CommandSpec, FieldKind, FieldSpec, FieldValue, TuiLaunchConfig, build_command,
    prepend_launch_flags, root_policy_fields_with,
};
use crate::tui::tasks::build_tasks;
use crate::tui::workspace::LocalWorkspace;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use std::collections::HashSet;
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TreeRow {
    Group {
        name: String,
        count: usize,
        expanded: bool,
    },
    Item(usize),
}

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
    pub launch_config: TuiLaunchConfig,
    pub tab: Tab,
    pub focus: Focus,
    pub input_mode: InputMode,
    pub filter_query: String,
    pub tasks: Vec<CommandSpec>,
    pub commands: Vec<CommandSpec>,
    pub expanded_task_groups: HashSet<String>,
    pub expanded_cmd_groups: HashSet<String>,
    pub task_row: usize,
    pub cmd_row: usize,
    pub form_values: Vec<FieldValue>,
    /// `0` is the `[ ▶ Run Command ]` row; `1..=fields.len()` are form fields.
    pub field_idx: usize,
    pub doc_scroll: u16,
    pub show_docs: bool,
    pub report_scroll: u16,
    pub show_report: bool,
    pub show_help: bool,
    pub status_message: Option<String>,
}

impl App {
    pub fn new(workspace: LocalWorkspace) -> Self {
        Self::with_launch_config(workspace, TuiLaunchConfig::default())
    }

    pub fn with_launch_config(workspace: LocalWorkspace, launch_config: TuiLaunchConfig) -> Self {
        let mut tasks = build_tasks(&workspace);
        let mut commands = commands_from_clap(&workspace);
        apply_launch_policy(&mut tasks, &launch_config);
        apply_launch_policy(&mut commands, &launch_config);
        let mut expanded_task_groups = HashSet::new();
        if let Some(first) = tasks.first() {
            expanded_task_groups.insert(first.group.clone());
        }
        let mut expanded_cmd_groups = HashSet::new();
        if let Some(first) = commands.first() {
            expanded_cmd_groups.insert(first.group.clone());
        }
        let task_row = if tasks.is_empty() { 0 } else { 1 };
        let cmd_row = if commands.is_empty() { 0 } else { 1 };
        let initial_values = tasks
            .first()
            .map(CommandSpec::default_values)
            .unwrap_or_default();
        Self {
            workspace,
            launch_config,
            tab: Tab::Tasks,
            focus: Focus::List,
            input_mode: InputMode::Normal,
            filter_query: String::new(),
            tasks,
            commands,
            expanded_task_groups,
            expanded_cmd_groups,
            task_row,
            cmd_row,
            form_values: initial_values,
            field_idx: 0,
            doc_scroll: 0,
            show_docs: false,
            report_scroll: 0,
            show_report: false,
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
        apply_launch_policy(&mut self.tasks, &self.launch_config);
        apply_launch_policy(&mut self.commands, &self.launch_config);
        if let Some(title) = prev_title
            && let Some(pos) = self.active_list().iter().position(|s| s.title == title)
        {
            let group = self.active_list()[pos].group.clone();
            self.active_expanded_mut().insert(group);
            if let Some(row) = self
                .visible_rows()
                .iter()
                .position(|r| matches!(r, TreeRow::Item(i) if *i == pos))
            {
                self.set_active_row(row);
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

    pub fn active_row(&self) -> usize {
        match self.tab {
            Tab::Tasks => self.task_row,
            Tab::Commands => self.cmd_row,
        }
    }

    fn set_active_row(&mut self, row: usize) {
        match self.tab {
            Tab::Tasks => self.task_row = row,
            Tab::Commands => self.cmd_row = row,
        }
    }

    fn active_expanded(&self) -> &HashSet<String> {
        match self.tab {
            Tab::Tasks => &self.expanded_task_groups,
            Tab::Commands => &self.expanded_cmd_groups,
        }
    }

    fn active_expanded_mut(&mut self) -> &mut HashSet<String> {
        match self.tab {
            Tab::Tasks => &mut self.expanded_task_groups,
            Tab::Commands => &mut self.expanded_cmd_groups,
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

    /// Builds the flattened tree rows reflecting group collapse state and active filter.
    pub fn visible_rows(&self) -> Vec<TreeRow> {
        let indices = self.filtered_indices();
        let list = self.active_list();
        let expanded_set = self.active_expanded();
        let filtering = !self.filter_query.trim().is_empty();
        let mut rows = Vec::new();
        let mut pos = 0;
        while pos < indices.len() {
            let group_name = list[indices[pos]].group.clone();
            let start = pos;
            while pos < indices.len() && list[indices[pos]].group == group_name {
                pos += 1;
            }
            let expanded = filtering || expanded_set.contains(&group_name);
            rows.push(TreeRow::Group {
                name: group_name,
                count: pos - start,
                expanded,
            });
            if expanded {
                for &item_idx in &indices[start..pos] {
                    rows.push(TreeRow::Item(item_idx));
                }
            }
        }
        rows
    }

    pub fn selected_tree_row(&self) -> Option<TreeRow> {
        self.visible_rows().get(self.active_row()).cloned()
    }

    pub fn selected_group(&self) -> Option<String> {
        match self.selected_tree_row() {
            Some(TreeRow::Group { name, .. }) => Some(name),
            _ => None,
        }
    }

    pub fn selected_spec(&self) -> Option<&CommandSpec> {
        match self.selected_tree_row() {
            Some(TreeRow::Item(idx)) => self.active_list().get(idx),
            _ => None,
        }
    }

    fn selected_item_index(&self) -> Option<usize> {
        match self.selected_tree_row() {
            Some(TreeRow::Item(idx)) => Some(idx),
            _ => None,
        }
    }

    pub fn built_command(&self) -> Option<BuiltCommand> {
        self.selected_spec().map(|spec| {
            let mut built = build_command(spec, &self.form_values);
            prepend_launch_flags(&mut built.argv, &self.launch_config);
            built
        })
    }

    pub fn handle_key(&mut self, key: KeyEvent) -> AppAction {
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            return AppAction::Quit;
        }
        if key.modifiers.contains(KeyModifiers::ALT) {
            return AppAction::Continue;
        }
        if self.show_help {
            if matches!(key.code, KeyCode::Esc | KeyCode::Char('?' | 'q')) {
                self.show_help = false;
            }
            return AppAction::Continue;
        }
        if self.show_docs {
            return scroll_overlay(
                key.code,
                'd',
                false,
                &mut self.show_docs,
                &mut self.doc_scroll,
            );
        }
        if self.show_report {
            return scroll_overlay(
                key.code,
                'R',
                true,
                &mut self.show_report,
                &mut self.report_scroll,
            );
        }
        match self.input_mode {
            InputMode::EditingText => self.handle_editing_key(key),
            InputMode::Filtering => self.handle_filtering_key(key),
            InputMode::Normal => self.handle_normal_key(key),
        }
    }

    pub fn selected_command_path(&self) -> Option<Vec<String>> {
        self.selected_spec().map(|s| s.path.clone())
    }

    fn handle_editing_key(&mut self, key: KeyEvent) -> AppAction {
        let Some(pos) = self.current_field_pos() else {
            self.input_mode = InputMode::Normal;
            return AppAction::Continue;
        };
        if key.modifiers.contains(KeyModifiers::CONTROL) {
            if key.code == KeyCode::Char('u')
                && let FieldValue::Text(s) = &mut self.form_values[pos]
            {
                s.clear();
            }
            return AppAction::Continue;
        }
        match key.code {
            KeyCode::Enter | KeyCode::Esc => {
                self.input_mode = InputMode::Normal;
                self.resolve_conflicts_for(pos);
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
        let prev = self.selected_item_index();
        if key.modifiers.contains(KeyModifiers::CONTROL) {
            if key.code == KeyCode::Char('u') {
                self.filter_query.clear();
                self.clamp_selection_from(prev, true);
            }
            return AppAction::Continue;
        }
        match key.code {
            KeyCode::Enter | KeyCode::Esc => {
                self.input_mode = InputMode::Normal;
                if key.code == KeyCode::Esc {
                    self.filter_query.clear();
                    self.clamp_selection_from(prev, true);
                }
            }
            KeyCode::Backspace => {
                self.filter_query.pop();
                self.clamp_selection_from(prev, true);
            }
            KeyCode::Char(c) => {
                self.filter_query.push(c);
                self.clamp_selection_from(prev, true);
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
            KeyCode::Char('d') => {
                self.show_docs = true;
                self.doc_scroll = 0;
            }
            KeyCode::Char('R') => {
                self.show_report = true;
                self.report_scroll = 0;
            }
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
            KeyCode::Char(' ') => self.toggle_selected_group(),
            KeyCode::Esc if !self.filter_query.is_empty() => {
                let prev = self.selected_item_index();
                self.filter_query.clear();
                self.clamp_selection_from(prev, true);
            }
            KeyCode::Enter | KeyCode::Right | KeyCode::Char('l') => self.activate_list_right(),
            KeyCode::Left | KeyCode::Char('h') => self.collapse_or_jump_parent(),
            _ => {}
        }
        AppAction::Continue
    }

    fn toggle_selected_group(&mut self) {
        let Some(TreeRow::Group { name, .. }) = self.selected_tree_row() else {
            return;
        };
        let set = self.active_expanded_mut();
        if !set.remove(&name) {
            set.insert(name);
        }
        self.doc_scroll = 0;
        self.reset_form();
    }

    fn activate_list_right(&mut self) {
        match self.selected_tree_row() {
            Some(TreeRow::Item(_)) => self.focus = Focus::Form,
            Some(TreeRow::Group { name, expanded, .. }) => {
                if !expanded {
                    self.active_expanded_mut().insert(name);
                }
                let next_row = self.active_row() + 1;
                if matches!(self.visible_rows().get(next_row), Some(TreeRow::Item(_))) {
                    self.set_active_row(next_row);
                }
                self.doc_scroll = 0;
                self.reset_form();
            }
            None => {}
        }
    }

    fn collapse_or_jump_parent(&mut self) {
        match self.selected_tree_row() {
            Some(TreeRow::Group { name, expanded, .. }) if expanded => {
                self.active_expanded_mut().remove(&name);
                self.doc_scroll = 0;
            }
            Some(TreeRow::Item(_)) => {
                let rows = self.visible_rows();
                let cur = self.active_row();
                if let Some(parent) = rows[..cur]
                    .iter()
                    .rposition(|r| matches!(r, TreeRow::Group { .. }))
                {
                    self.set_active_row(parent);
                    self.doc_scroll = 0;
                    self.reset_form();
                }
            }
            _ => {}
        }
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
        let Some(built) = self.built_command() else {
            return AppAction::Continue;
        };
        let first_missing = self.selected_spec().and_then(|spec| {
            spec.fields
                .iter()
                .zip(self.form_values.iter())
                .position(|(f, v)| f.required && v.is_empty())
        });
        if !built.missing.is_empty() {
            self.status_message = Some(format!("Missing required: {}", built.missing.join(", ")));
            if let Some(pos) = first_missing {
                self.focus = Focus::Form;
                self.field_idx = pos + 1;
            }
            return AppAction::Continue;
        }
        if let Err(msg) = validate_with_clap(&built.argv) {
            self.status_message = Some(msg);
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
        self.doc_scroll = 0;
        self.clamp_selection();
        self.reset_form();
    }

    fn move_list(&mut self, delta: isize) {
        let rows = self.visible_rows();
        if rows.is_empty() {
            return;
        }
        let max = rows.len() as isize - 1;
        let next = (self.active_row() as isize + delta).clamp(0, max) as usize;
        self.set_active_row(next);
        self.doc_scroll = 0;
        self.reset_form();
    }

    fn clamp_selection(&mut self) {
        let prev = self.selected_item_index();
        self.clamp_selection_from(prev, false);
    }

    fn clamp_selection_from(&mut self, prev: Option<usize>, prefer_item: bool) {
        let rows = self.visible_rows();
        if rows.is_empty() {
            self.set_active_row(0);
            self.doc_scroll = 0;
            self.reset_form();
            return;
        }
        let filtering = !self.filter_query.trim().is_empty();
        let cur = self.active_row();
        if filtering || prefer_item {
            if !matches!(rows.get(cur), Some(TreeRow::Item(_)))
                && let Some(first_item) = rows.iter().position(|r| matches!(r, TreeRow::Item(_)))
            {
                self.set_active_row(first_item);
            }
        } else if cur >= rows.len() {
            self.set_active_row(rows.len() - 1);
        }
        if self.selected_item_index() != prev {
            self.doc_scroll = 0;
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
        let Some((kind, required)) = self
            .selected_spec()
            .and_then(|s| s.fields.get(pos))
            .map(|f| (f.kind.clone(), f.required))
        else {
            return;
        };
        match kind {
            FieldKind::Bool => self.toggle_bool(pos),
            FieldKind::Choice(opts) => {
                self.cycle_from_list(pos, &opts, delta);
                self.resolve_conflicts_for(pos);
            }
            FieldKind::FilePicker(filter) => {
                let files = self.workspace.files_for_filter(filter);
                if files.is_empty() {
                    return;
                }
                let mut opts = if required {
                    Vec::new()
                } else {
                    vec![String::new()]
                };
                opts.extend(files);
                self.cycle_from_list(pos, &opts, delta);
            }
            FieldKind::Text => {}
        }
    }

    fn toggle_bool(&mut self, pos: usize) {
        if let Some(FieldValue::Bool(b)) = self.form_values.get_mut(pos) {
            *b = !*b;
        }
        self.resolve_conflicts_for(pos);
    }

    fn resolve_conflicts_for(&mut self, pos: usize) {
        let Some(flag) = self
            .selected_spec()
            .and_then(|s| s.fields.get(pos))
            .and_then(|f| f.flag.as_deref())
            .map(ToString::to_string)
        else {
            return;
        };
        if self.form_values.get(pos).is_none_or(FieldValue::is_empty) {
            return;
        }
        let clears: &[&str] = match flag.as_str() {
            "-i" | "--in-place" => &["-o", "--output"],
            "-o" | "--output" => &["-i", "--in-place"],
            "--rekey" => &["--no-rekey"],
            "--no-rekey" => &["--rekey"],
            "--versions" => &["--single"],
            "--single" => &["--versions"],
            "--verified-only" => &["--allow-unverified"],
            "--allow-unverified" => &["--verified-only"],
            "--tex-only" => &["--key-style"],
            "--key-style" => &["--tex-only"],
            _ => &[],
        };
        let Some(spec) = self.selected_spec() else {
            return;
        };
        let to_clear: Vec<usize> = spec
            .fields
            .iter()
            .enumerate()
            .filter(|(i, f)| *i != pos && f.flag.as_deref().is_some_and(|fl| clears.contains(&fl)))
            .map(|(i, _)| i)
            .collect();
        for idx in to_clear {
            match self.form_values.get_mut(idx) {
                Some(FieldValue::Bool(b)) => *b = false,
                Some(FieldValue::Text(s)) => s.clear(),
                None => {}
            }
        }
    }

    fn cycle_choice(&mut self, pos: usize, delta: isize) {
        if let Some(FieldKind::Choice(opts)) = self
            .selected_spec()
            .and_then(|s| s.fields.get(pos))
            .map(|f| f.kind.clone())
        {
            self.cycle_from_list(pos, &opts, delta);
            self.resolve_conflicts_for(pos);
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

fn scroll_overlay(
    code: KeyCode,
    close_key: char,
    allow_enter: bool,
    open: &mut bool,
    scroll: &mut u16,
) -> AppAction {
    match code {
        KeyCode::Esc | KeyCode::Char('q') => {
            *open = false;
            *scroll = 0;
        }
        KeyCode::Char(c) if c == close_key => {
            *open = false;
            *scroll = 0;
        }
        KeyCode::Enter if allow_enter => {
            *open = false;
            *scroll = 0;
        }
        KeyCode::Down | KeyCode::Char('j') => *scroll = scroll.saturating_add(1),
        KeyCode::Up | KeyCode::Char('k') => *scroll = scroll.saturating_sub(1),
        KeyCode::PageDown | KeyCode::Char(' ') => *scroll = scroll.saturating_add(6),
        KeyCode::PageUp => *scroll = scroll.saturating_sub(6),
        KeyCode::Home | KeyCode::Char('g') => *scroll = 0,
        KeyCode::End | KeyCode::Char('G') => *scroll = u16::MAX / 2,
        _ => {}
    }
    AppAction::Continue
}

fn apply_launch_policy(specs: &mut [CommandSpec], cfg: &TuiLaunchConfig) {
    let policy_fields: Vec<FieldSpec> = root_policy_fields_with(cfg);
    for spec in specs {
        spec.fields.retain(|f| !f.is_root_policy);
        spec.fields.extend(policy_fields.iter().cloned());
    }
}

fn validate_with_clap(argv: &[String]) -> Result<(), String> {
    use clap::Parser;
    let mut full = Vec::with_capacity(argv.len() + 1);
    full.push("dider".to_string());
    full.extend(argv.iter().cloned());
    crate::cli::Cli::try_parse_from(&full)
        .map(|_| ())
        .map_err(|e| {
            e.to_string()
                .lines()
                .find(|l| l.starts_with("error:"))
                .map_or_else(
                    || e.to_string(),
                    |l| l.trim_start_matches("error:").trim().to_string(),
                )
        })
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
