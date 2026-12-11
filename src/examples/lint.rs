use colored::*;

pub fn dispatch(_tokens: &[&str]) -> bool {
    run();
    true
}

pub fn run() {
    println!("{}", "=== dider bibfile lint Examples ===".bold().green());
    println!("Perform strict structural and semantic validation on BibTeX files.\n");
    println!("{}", "Usage:".bold().cyan());
    println!("  dider bibfile lint <file.bib> [--json]\n");
    println!("{}", "Examples:".bold().cyan());
    print_example(
        "Validate syntax, required fields, and venue macro consistency",
        "dider bibfile lint refs.bib",
    );
    print_example(
        "Lint incoming bibliography before merging",
        "dider bibfile lint incoming.bib",
    );
    print_example(
        "Findings as JSON for CI (exit status 1 on errors, as without --json)",
        "dider bibfile lint refs.bib --json | jq '.errors | length'",
    );
}

fn print_example(desc: &str, cmd: &str) {
    println!("  # {}", desc);
    println!("  {}\n", cmd.green());
}
