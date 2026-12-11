use colored::Colorize;

/// Format an error message with a bold red 'Error:' prefix.
pub fn error(msg: &str) -> String {
    format!("{} {}", "Error:".red().bold(), msg)
}

/// Format a warning message with a bold yellow 'Warning:' prefix.
pub fn warning(msg: &str) -> String {
    format!("{} {}", "Warning:".yellow().bold(), msg)
}

/// Format a hint message with a bold cyan 'Hint:' prefix.
pub fn hint(msg: &str) -> String {
    format!("{} {}", "Hint:".cyan().bold(), msg)
}

/// Format a success message with a bold green '✓' checkmark.
pub fn success(msg: &str) -> String {
    format!("{} {}", "✓".green().bold(), msg)
}

/// Print `value` as one pretty-printed JSON document on stdout. This is the
/// only stdout write of a command run with `--json`; every human-readable
/// line goes to stderr or is suppressed, so the output pipes into `jq`.
pub fn print_json<T: serde::Serialize>(value: &T) -> anyhow::Result<()> {
    use std::io::Write;
    let text = serde_json::to_string_pretty(value)?;
    let mut out = std::io::stdout().lock();
    writeln!(out, "{text}")?;
    out.flush()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ui_error_formatting() {
        let formatted = error("file not found: test.bib");
        assert!(formatted.contains("Error:"));
        assert!(formatted.contains("file not found: test.bib"));
    }

    #[test]
    fn test_ui_warning_formatting() {
        let formatted = warning("missing citation key");
        assert!(formatted.contains("Warning:"));
        assert!(formatted.contains("missing citation key"));
    }

    #[test]
    fn test_ui_hint_formatting() {
        let formatted = hint("run 'dider config init'");
        assert!(formatted.contains("Hint:"));
        assert!(formatted.contains("run 'dider config init'"));
    }

    #[test]
    fn test_ui_success_formatting() {
        let formatted = success("done");
        assert!(formatted.contains('✓'));
        assert!(formatted.contains("done"));
    }
}
