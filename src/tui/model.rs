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

    // 3. Positional arguments in declaration order.
    for (field, val) in spec.fields.iter().zip(values.iter()) {
        if !field.is_root_policy && field.flag.is_none() {
            push_field_arg(field, val, &mut argv, &mut missing);
        }
    }

    // 4. Subcommand flags/options.
    for (field, val) in spec.fields.iter().zip(values.iter()) {
        if !field.is_root_policy && field.flag.is_some() {
            push_field_arg(field, val, &mut argv, &mut missing);
        }
    }

    BuiltCommand { argv, missing }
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
                if let Some(flag) = &field.flag {
                    for part in trimmed.split_whitespace() {
                        argv.push(flag.clone());
                        argv.push(part.to_string());
                    }
                } else {
                    argv.extend(trimmed.split_whitespace().map(ToString::to_string));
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

/// Standard root policy fields appended to every task and command form.
pub fn root_policy_fields() -> Vec<FieldSpec> {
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
            default_value: FieldValue::Bool(false),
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
            default_value: FieldValue::Bool(false),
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
            default_value: FieldValue::Text(String::new()),
        },
    ]
}
