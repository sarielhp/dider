//! Dynamic `clap::Command` introspection for Tab 2 ("All Commands").

use crate::cli::Cli;
use crate::tui::model::{
    CommandSpec, FieldKind, FieldSpec, FieldValue, FileFilter, root_policy_fields,
};
use crate::tui::workspace::LocalWorkspace;
use clap::{Arg, ArgAction, CommandFactory};

/// Discovers every non-TUI leaf command directly from [`Cli::command()`].
pub fn commands_from_clap(ws: &LocalWorkspace) -> Vec<CommandSpec> {
    let mut root = Cli::command();
    root.build();
    let mut out = Vec::new();
    let mut path = Vec::new();
    collect_leaves(&root, &mut path, ws, &mut out);
    out
}

fn collect_leaves(
    cmd: &clap::Command,
    path: &mut Vec<String>,
    ws: &LocalWorkspace,
    out: &mut Vec<CommandSpec>,
) {
    let subs: Vec<&clap::Command> = cmd.get_subcommands().collect();
    if subs.is_empty() && !path.is_empty() {
        out.push(build_spec(cmd, path, ws));
        return;
    }
    for sub in subs {
        let name = sub.get_name();
        if path.is_empty() && name == "tui" {
            continue;
        }
        path.push(name.to_string());
        collect_leaves(sub, path, ws, out);
        path.pop();
    }
}

fn build_spec(cmd: &clap::Command, path: &[String], ws: &LocalWorkspace) -> CommandSpec {
    let group = path.first().cloned().unwrap_or_default();
    let title = path.join(" ");
    let summary = cmd.get_about().map(ToString::to_string).unwrap_or_default();
    let long_help = crate::tui::task_docs::command_guide(path)
        .map(ToString::to_string)
        .or_else(|| cmd.get_long_about().map(ToString::to_string))
        .unwrap_or_else(|| summary.clone());

    let mut fields: Vec<FieldSpec> = cmd
        .get_arguments()
        .filter(|arg| !should_skip_arg(arg))
        .map(|arg| arg_to_field(arg, path, ws))
        .collect();
    fields.extend(root_policy_fields());

    CommandSpec {
        group,
        title,
        path: path.to_vec(),
        summary,
        long_help,
        fields,
    }
}

fn should_skip_arg(arg: &Arg) -> bool {
    if arg.is_global_set() {
        return true;
    }
    matches!(
        arg.get_id().as_str(),
        "help" | "help_short" | "examples" | "version"
    )
}

fn arg_to_field(arg: &Arg, path: &[String], ws: &LocalWorkspace) -> FieldSpec {
    let id = arg.get_id().to_string();
    let is_positional = arg.is_positional();
    let flag = if is_positional {
        None
    } else {
        arg.get_long()
            .map(|l| format!("--{l}"))
            .or_else(|| arg.get_short().map(|s| format!("-{s}")))
    };
    let label = match &flag {
        Some(f) => format!("{id} ({f})"),
        None => format!("<{id}>"),
    };
    let help = arg
        .get_long_help()
        .or_else(|| arg.get_help())
        .map(ToString::to_string)
        .unwrap_or_default();
    let required = arg.is_required_set();
    let multi_word = is_multi_value(arg);
    let kind = infer_kind(arg, path);
    let default_value = infer_default(&kind, required, ws);

    let is_latex_bib = id == "bib"
        && matches!(
            (
                path.first().map(String::as_str),
                path.get(1).map(String::as_str),
            ),
            (Some("latex"), Some("preflight" | "check"))
        );
    let empty_hint = is_latex_bib
        .then(|| {
            ws.declared_bib_hint().or_else(|| {
                ws.default_file(FileFilter::Bib)
                    .is_none()
                    .then(|| ws.main_bib_hint())
                    .flatten()
            })
        })
        .flatten();

    FieldSpec {
        id,
        label,
        help,
        flag,
        required,
        multi_word,
        is_root_policy: false,
        kind,
        default_value,
        empty_hint,
    }
}

fn is_multi_value(arg: &Arg) -> bool {
    match arg.get_action() {
        ArgAction::Append => true,
        _ => arg.get_num_args().is_some_and(|r| r.max_values() > 1),
    }
}

fn infer_kind(arg: &Arg, path: &[String]) -> FieldKind {
    if matches!(arg.get_action(), ArgAction::SetTrue | ArgAction::SetFalse) {
        return FieldKind::Bool;
    }
    let possible: Vec<String> = arg
        .get_possible_values()
        .iter()
        .map(|v| v.get_name().to_string())
        .collect();
    if !possible.is_empty() {
        let mut opts = possible;
        if !arg.is_required_set() {
            opts.insert(0, String::new());
        }
        return FieldKind::Choice(opts);
    }
    if let Some(filter) = infer_file_filter(arg, path) {
        return FieldKind::FilePicker(filter);
    }
    FieldKind::Text
}

fn infer_file_filter(arg: &Arg, path: &[String]) -> Option<FileFilter> {
    let id = arg.get_id().as_str();
    let pillar = path.first().map(String::as_str).unwrap_or("");
    let sub = path.get(1).map(String::as_str).unwrap_or("");
    if pillar == "undo" {
        return Some(FileFilter::BakTarget);
    }
    if id == "pdf_file" || id == "pdf" {
        return Some(FileFilter::Pdf);
    }
    if id == "bib_file"
        || id == "bib"
        || id == "source"
            && matches!(
                (pillar, sub),
                ("bib", "merge") | ("latex", "extract") | ("pdf", "refs")
            )
    {
        return Some(FileFilter::Bib);
    }
    if id == "file" {
        return match (pillar, sub) {
            ("latex", _) => Some(FileFilter::Tex),
            ("pdf", "fetch") | ("clean", _) | ("bib", _) => Some(FileFilter::Bib),
            _ => Some(FileFilter::Any),
        };
    }
    None
}

fn infer_default(kind: &FieldKind, required: bool, ws: &LocalWorkspace) -> FieldValue {
    match kind {
        FieldKind::Bool => FieldValue::Bool(false),
        FieldKind::Choice(opts) if required => {
            FieldValue::Text(opts.first().cloned().unwrap_or_default())
        }
        FieldKind::FilePicker(filter) if required => {
            FieldValue::Text(ws.default_file(*filter).unwrap_or_default())
        }
        _ => FieldValue::Text(String::new()),
    }
}
