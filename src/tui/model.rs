//! Shared data model for TUI tasks, clap-discovered commands, and argv building.

/// Local file type filter used by [`FieldKind::FilePicker`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileFilter {
    Tex,
    Bib,
    Pdf,
    BakTarget,
    Any,
}

/// Interactive widget type for a command option or positional argument.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FieldKind {
    Bool,
    Choice(Vec<String>),
    FilePicker(FileFilter),
    Text,
}

/// Current user-selected value of a form field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FieldValue {
    Bool(bool),
    Text(String),
}

impl FieldValue {
    pub fn as_bool(&self) -> bool {
        matches!(self, FieldValue::Bool(true))
    }

    pub fn as_text(&self) -> &str {
        match self {
            FieldValue::Text(s) => s.as_str(),
            FieldValue::Bool(_) => "",
        }
    }

    pub fn is_empty(&self) -> bool {
        match self {
            FieldValue::Bool(b) => !*b,
            FieldValue::Text(s) => s.trim().is_empty(),
        }
    }
}

/// Schema for a single form field mapped onto a CLI flag or positional argument.
#[derive(Debug, Clone)]
pub struct FieldSpec {
    pub id: String,
    pub label: String,
    pub help: String,
    pub flag: Option<String>,
    pub required: bool,
    pub multi_word: bool,
    pub is_root_policy: bool,
    pub kind: FieldKind,
    pub default_value: FieldValue,
    pub empty_hint: Option<String>,
}

/// Schema for a runnable task or CLI leaf command.
#[derive(Debug, Clone)]
pub struct CommandSpec {
    pub group: String,
    pub title: String,
    pub path: Vec<String>,
    pub summary: String,
    pub long_help: String,
    pub fields: Vec<FieldSpec>,
}

impl CommandSpec {
    /// Fresh default values matching `self.fields`.
    pub fn default_values(&self) -> Vec<FieldValue> {
        self.fields
            .iter()
            .map(|f| f.default_value.clone())
            .collect()
    }
}

/// Result of assembling argv tokens from a [`CommandSpec`] and its values.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuiltCommand {
    pub argv: Vec<String>,
    pub missing: Vec<String>,
}

/// Builds canonical `dider` argv tokens (without the leading binary name).
pub fn build_command(spec: &CommandSpec, values: &[FieldValue]) -> BuiltCommand {
    let mut argv = Vec::new();
    let mut missing = Vec::new();

    // 1. Root policy flags must precede the subcommand path.
    for (field, val) in spec.fields.iter().zip(values.iter()) {
        if field.is_root_policy {
            push_field_arg(field, val, &mut argv, &mut missing);
        }
    }

    // 2. Subcommand path tokens.
    argv.extend(spec.path.iter().cloned());

    // 3. Positionals and options. If any positional starts with '-' (other than
    // lone '-'), emit options first and separate positionals with '--'.
    let has_dash_pos = spec
        .fields
        .iter()
        .zip(values.iter())
        .any(|(f, v)| !f.is_root_policy && f.flag.is_none() && starts_with_dash(f, v));

    if has_dash_pos {
        push_option_args(spec, values, &mut argv, &mut missing);
        argv.push("--".to_string());
        push_positional_args(spec, values, &mut argv, &mut missing);
    } else {
        push_positional_args(spec, values, &mut argv, &mut missing);
        push_option_args(spec, values, &mut argv, &mut missing);
    }

    BuiltCommand { argv, missing }
}

fn starts_with_dash(field: &FieldSpec, val: &FieldValue) -> bool {
    let FieldValue::Text(s) = val else {
        return false;
    };
    let t = s.trim();
    if t.is_empty() {
        return false;
    }
    if field.multi_word {
        return split_shell_words(t)
            .iter()
            .any(|tok| tok.starts_with('-') && tok != "-");
    }
    t.starts_with('-') && t != "-"
}

/// Splits a multi-word input respecting single quotes, double quotes, and
/// backslash escapes. Unclosed quotes gracefully retain the remaining text.
pub(crate) fn split_shell_words(input: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut current = String::new();
    let mut in_token = false;
    let mut quote: Option<char> = None;
    let mut chars = input.chars();
    while let Some(c) = chars.next() {
        if let Some(q) = quote {
            if c == q {
                quote = None;
            } else if c == '\\' && q == '"' {
                if let Some(next) = chars.next() {
                    current.push(next);
                } else {
                    current.push('\\');
                }
            } else {
                current.push(c);
            }
            continue;
        }
        match c {
            '\'' | '"' => {
                quote = Some(c);
                in_token = true;
            }
            '\\' => {
                in_token = true;
                if let Some(next) = chars.next() {
                    current.push(next);
                } else {
                    current.push('\\');
                }
            }
            c if c.is_whitespace() => {
                if in_token {
                    words.push(std::mem::take(&mut current));
                    in_token = false;
                }
            }
            _ => {
                in_token = true;
                current.push(c);
            }
        }
    }
    if in_token {
        words.push(current);
    }
    words
}

fn push_positional_args(
    spec: &CommandSpec,
    values: &[FieldValue],
    argv: &mut Vec<String>,
    missing: &mut Vec<String>,
) {
    for (field, val) in spec.fields.iter().zip(values.iter()) {
        if !field.is_root_policy && field.flag.is_none() {
            push_field_arg(field, val, argv, missing);
        }
    }
}

fn push_option_args(
    spec: &CommandSpec,
    values: &[FieldValue],
    argv: &mut Vec<String>,
    missing: &mut Vec<String>,
) {
    for (field, val) in spec.fields.iter().zip(values.iter()) {
        if !field.is_root_policy && field.flag.is_some() {
            push_field_arg(field, val, argv, missing);
        }
    }
}

fn push_field_arg(
    field: &FieldSpec,
    val: &FieldValue,
    argv: &mut Vec<String>,
    missing: &mut Vec<String>,
) {
    match val {
        FieldValue::Bool(true) => {
            if let Some(flag) = &field.flag {
                argv.push(flag.clone());
            }
        }
        FieldValue::Bool(false) => {}
        FieldValue::Text(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                if field.required {
                    missing.push(field.label.clone());
                }
                return;
            }
            if field.multi_word {
                let parts = split_shell_words(trimmed);
                if let Some(flag) = &field.flag {
                    for part in parts {
                        argv.push(flag.clone());
                        argv.push(part);
                    }
                } else {
                    argv.extend(parts);
                }
            } else {
                if let Some(flag) = &field.flag {
                    argv.push(flag.clone());
                }
                argv.push(trimmed.to_string());
            }
        }
    }
}

/// Formats argv as a copy-pasteable shell command starting with `dider`.
pub fn format_shell_preview(argv: &[String]) -> String {
    let mut out = String::from("dider");
    for tok in argv {
        out.push(' ');
        out.push_str(&shell_quote(tok));
    }
    out
}

fn shell_quote(tok: &str) -> String {
    let needs_quote = tok.is_empty()
        || tok.chars().any(|c| {
            c.is_whitespace()
                || matches!(
                    c,
                    '\'' | '"' | '$' | '`' | '\\' | '&' | '|' | ';' | '(' | ')' | '<' | '>' | '*'
                )
        });
    if !needs_quote {
        return tok.to_string();
    }
    format!("'{}'", tok.replace('\'', "'\\''"))
}

/// Root policy flags forwarded when launching `dider tui`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TuiLaunchConfig {
    pub offline: bool,
    pub no_ai: bool,
    pub cache: Option<crate::cli::CacheMode>,
    pub nocfg: bool,
    pub parser: Option<String>,
}

/// Standard root policy fields appended to every task and command form.
pub fn root_policy_fields() -> Vec<FieldSpec> {
    root_policy_fields_with(&TuiLaunchConfig::default())
}

/// Root policy fields seeded from launch-time CLI flags.
pub fn root_policy_fields_with(cfg: &TuiLaunchConfig) -> Vec<FieldSpec> {
    let cache_default = match cfg.cache {
        Some(crate::cli::CacheMode::On) => "on",
        Some(crate::cli::CacheMode::Off) => "off",
        Some(crate::cli::CacheMode::Refresh) => "refresh",
        None => "",
    };
    vec![
        FieldSpec {
            id: "root_offline".to_string(),
            label: "Offline (--offline)".to_string(),
            help: "Disable all network requests (global root flag)".to_string(),
            flag: Some("--offline".to_string()),
            required: false,
            multi_word: false,
            is_root_policy: true,
            kind: FieldKind::Bool,
            default_value: FieldValue::Bool(cfg.offline),
            empty_hint: None,
        },
        FieldSpec {
            id: "root_no_ai".to_string(),
            label: "No AI (--no-ai)".to_string(),
            help: "Disable Gemini/AI assistance (global root flag)".to_string(),
            flag: Some("--no-ai".to_string()),
            required: false,
            multi_word: false,
            is_root_policy: true,
            kind: FieldKind::Bool,
            default_value: FieldValue::Bool(cfg.no_ai),
            empty_hint: None,
        },
        FieldSpec {
            id: "root_cache".to_string(),
            label: "Cache (--cache)".to_string(),
            help: "Persistent cache mode: default, on, off, or refresh".to_string(),
            flag: Some("--cache".to_string()),
            required: false,
            multi_word: false,
            is_root_policy: true,
            kind: FieldKind::Choice(vec![
                String::new(),
                "on".to_string(),
                "off".to_string(),
                "refresh".to_string(),
            ]),
            default_value: FieldValue::Text(cache_default.to_string()),
            empty_hint: None,
        },
    ]
}

/// Prepends non-form launch-time root flags (`--nocfg`, `--parser`).
pub fn prepend_launch_flags(argv: &mut Vec<String>, cfg: &TuiLaunchConfig) {
    let mut prefix = Vec::new();
    if cfg.nocfg {
        prefix.push("--nocfg".to_string());
    }
    if let Some(parser) = cfg.parser.as_deref()
        && !parser.trim().is_empty()
    {
        prefix.push("--parser".to_string());
        prefix.push(parser.trim().to_string());
    }
    if !prefix.is_empty() {
        prefix.append(argv);
        *argv = prefix;
    }
}
