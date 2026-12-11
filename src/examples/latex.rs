use colored::*;

pub fn dispatch(tokens: &[&str]) -> bool {
    if tokens.is_empty() {
        run_overview();
        return true;
    }

    match tokens[0] {
        "check" => run_check(),
        "extract" => run_extract(),
        "fix-keys" => run_fix_keys(),
        "preflight" => run_preflight(),
        _ => return false,
    }
    true
}

pub fn run_overview() {
    println!("{}", "=== dider latex Examples ===".bold().green());
    println!("Synchronize LaTeX manuscripts with BibTeX bibliographies.\n");
    print_example(
        "Check manuscript citations against configured main bibliography",
        "dider latex check paper.tex",
    );
    print_example(
        "Check citations against explicit local bibliography",
        "dider latex check paper.tex --bib local.bib",
    );
    print_example(
        "Extract minimal self-contained bibliography for manuscript",
        "dider latex extract paper.tex -o minimal.bib",
    );
    print_example(
        "Update \\cite{} references across LaTeX manuscript following key renaming",
        "dider latex fix-keys paper.tex",
    );
    print_example(
        "Run every pre-submission check and write the minimal .bib",
        "dider latex preflight paper.tex -b refs.bib -o submit.bib",
    );
}

pub fn run_check() {
    println!("{}", "=== dider latex check ===".bold().green());
    println!("Check \\cite citations in LaTeX document (.tex) against a bibliography.\n");
    println!("{}", "Usage:".bold().cyan());
    println!("  dider latex check <file.tex> [--bib <file.bib>]\n");
    println!("{}", "Examples:".bold().cyan());
    print_example(
        "Audit manuscript against configured main_bib",
        "dider latex check paper.tex",
    );
    print_example(
        "Audit manuscript against a specific local .bib file",
        "dider latex check paper.tex --bib references.bib",
    );
}

pub fn run_extract() {
    println!("{}", "=== dider latex extract ===".bold().green());
    println!("Extract minimal .bib containing only entries cited in .tex document.\n");
    println!("{}", "Usage:".bold().cyan());
    println!("  dider latex extract <file.tex> [-o <out.bib>]\n");
    println!("{}", "Examples:".bold().cyan());
    print_example(
        "Extract cited entries from main_bib into extracted.bib",
        "dider latex extract paper.tex",
    );
    print_example(
        "Extract cited entries into specific output file",
        "dider latex extract paper.tex -o sub_bib.bib",
    );
}

pub fn run_fix_keys() {
    println!("{}", "=== dider latex fix-keys ===".bold().green());
    println!(
        "Update \\cite keys in .tex following key formatting using former-key comments in bibliography.\n"
    );
    println!("{}", "Usage:".bold().cyan());
    println!("  dider latex fix-keys <file.tex>\n");
    println!("{}", "Examples:".bold().cyan());
    print_example(
        "Update \\cite references in manuscript following format keys",
        "dider latex fix-keys paper.tex",
    );
}

pub fn run_preflight() {
    println!("{}", "=== dider latex preflight ===".bold().green());
    println!(
        "Check a paper before submission: citations, minimal .bib, lint, and registry audit.\n"
    );
    println!("{}", "Usage:".bold().cyan());
    println!("  dider latex preflight <file.tex> [-b <file.bib>] [-o <out.bib>] [--no-audit]\n");
    println!("{}", "Examples:".bold().cyan());
    print_example(
        "Check the paper against the configured main_bib (report only)",
        "dider latex preflight paper.tex",
    );
    print_example(
        "Check against the paper's own bibliography, also listing unused entries",
        "dider latex preflight paper.tex -b refs.bib",
    );
    print_example(
        "Also write the minimal submission bibliography",
        "dider latex preflight paper.tex -b refs.bib -o submit.bib",
    );
    print_example(
        "Offline run: skip the registry audit",
        "dider latex preflight paper.tex -b refs.bib --no-audit",
    );
}

fn print_example(desc: &str, cmd: &str) {
    println!("  # {}", desc);
    println!("  {}\n", cmd.green());
}
