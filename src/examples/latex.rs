use colored::*;

pub fn dispatch(tokens: &[&str]) -> bool {
    if tokens.is_empty() {
        run_overview();
        return true;
    }

    match tokens[0] {
        "check" => run_check(),
        "extract" => run_extract(),
        "rekey" => run_rekey(),
        "preflight" => run_preflight(),
        _ => return false,
    }
    true
}

pub fn run_overview() {
    println!("{}", "=== dider latex Examples ===".bold().green());
    println!("Synchronize LaTeX manuscripts with BibTeX bibliographies.\n");
    print_example(
        "Check \\cite citations against bibliography",
        "dider latex check paper.tex",
    );
    print_example(
        "Extract minimal bibliography for paper",
        "dider latex extract paper.tex -o refs.bib",
    );
    print_example(
        "Re-key paper .bib files and \\cite keys together",
        "dider latex rekey paper.tex",
    );
    print_example(
        "Update \\cite keys from former-key comments only",
        "dider latex rekey paper.tex --tex-only",
    );
    print_example(
        "Pre-submission check (citations, extract, lint, audit)",
        "dider latex preflight paper.tex -b refs.bib -o submit.bib",
    );
}

pub fn run_check() {
    println!("{}", "=== dider latex check ===".bold().green());
    println!("Verify every \\cite key in a .tex manuscript exists in the bibliography.\n");
    println!("{}", "Usage:".bold().cyan());
    println!("  dider latex check <file.tex> [-b <file.bib>] [--json]\n");
    println!("{}", "Examples:".bold().cyan());
    print_example(
        "Check citations in paper.tex",
        "dider latex check paper.tex",
    );
    print_example(
        "Check against an explicit .bib and emit JSON",
        "dider latex check paper.tex -b refs.bib --json",
    );
}

pub fn run_extract() {
    println!("{}", "=== dider latex extract ===".bold().green());
    println!("Extract cited entries (and macros/crossref parents) from .tex into .bib.\n");
    println!("{}", "Usage:".bold().cyan());
    println!(
        "  dider latex extract <file.tex> [--source <bib>]... [-o <out.bib>] [--prune] [--compile] [--global] [--no-enrich]\n"
    );
    println!("{}", "Examples:".bold().cyan());
    print_example(
        "Extract cited entries to paper.bib",
        "dider latex extract paper.tex",
    );
    print_example(
        "Extract from multiple sources and compile with latexmk",
        "dider latex extract paper.tex --source s1.bib --source s2.bib --compile",
    );
    print_example(
        "Extract offline and prune uncited entries",
        "dider --offline latex extract paper.tex --prune -o minimal.bib",
    );
}

pub fn run_rekey() {
    println!("{}", "=== dider latex rekey ===".bold().green());
    println!("Re-key the paper's bibliography and rewrite its \\cite keys atomically.\n");
    println!("{}", "Usage:".bold().cyan());
    println!(
        "  dider latex rekey <file.tex> [-b <file.bib>]... [--key-style <style>] [--tex-only] [-c] [--no-backup]\n"
    );
    println!("{}", "Examples:".bold().cyan());
    print_example(
        "Re-key paper .bib and \\cite keys",
        "dider latex rekey paper.tex",
    );
    print_example(
        "Preview key mapping without modifying files",
        "dider latex rekey paper.tex -c",
    );
    print_example(
        "Re-key specific files using Better BibTeX style",
        "dider latex rekey paper.tex -b refs.bib --key-style bbt",
    );
    print_example(
        "Update only \\cite keys from existing former-key comments",
        "dider latex rekey paper.tex --tex-only -b ../shared/refs.bib",
    );
}

pub fn run_preflight() {
    println!("{}", "=== dider latex preflight ===".bold().green());
    println!("Run citations, extraction, lint, and registry audit checks in one pass.\n");
    println!("{}", "Usage:".bold().cyan());
    println!("  dider latex preflight <file.tex> [-b <file.bib>] [-o <out.bib>] [--no-audit]\n");
    println!("{}", "Examples:".bold().cyan());
    print_example(
        "Full pre-submission check saving extracted .bib",
        "dider latex preflight paper.tex -b refs.bib -o submit.bib",
    );
    print_example(
        "Offline check skipping network registry audit",
        "dider latex preflight paper.tex --no-audit",
    );
}

fn print_example(desc: &str, cmd: &str) {
    println!("  # {}", desc.dimmed());
    println!("  {}", cmd);
    println!();
}
