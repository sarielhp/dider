use colored::*;

pub fn dispatch(tokens: &[&str]) -> bool {
    if !tokens.is_empty() {
        return false;
    }
    println!("{}", "=== dider tui ===".bold().green());
    println!("Launch the interactive terminal UI for local-paper workflows and CLI exploration.\n");
    println!("{}", "Usage:".bold().cyan());
    println!("  dider tui");
    println!("  dider            (when stdin/stdout are interactive TTYs)\n");
    println!("{}", "Key workflows:".bold().cyan());
    println!("  Tab 1: Local Paper & Tasks  (auto-detects .tex, .bib, .pdf, and .bak in cwd)");
    println!("  Tab 2: All Commands         (auto-generated from clap definitions with / search)");
    println!("  Press 'r' to run with live output and return to the TUI afterward.");
    true
}
