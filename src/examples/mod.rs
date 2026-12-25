pub mod bib;
pub mod clean;
pub mod config;
pub mod latex;
pub mod pdf;
pub mod tui;
pub mod undo;

use colored::*;

pub fn dispatch(tokens: &[&str]) -> bool {
    if tokens.is_empty() {
        run_root();
        return true;
    }

    match tokens[0] {
        "bib" => bib::dispatch(&tokens[1..]),
        "clean" => clean::dispatch(&tokens[1..]),
        "pdf" => pdf::dispatch(&tokens[1..]),
        "latex" => latex::dispatch(&tokens[1..]),
        "config" => config::dispatch(&tokens[1..]),
        "tui" => tui::dispatch(&tokens[1..]),
        "undo" => undo::dispatch(&tokens[1..]),
        _ => false,
    }
}

pub fn run_root() {
    println!(
        "{}",
        "=== dider Usage Examples & Workflows ===".bold().green()
    );
    println!(
        "{}",
        "dider provides 6 core command groups for BibTeX bibliographies & LaTeX manuscripts:\n"
            .white()
    );

    print_root_groups_1_and_2();
    print_root_groups_3_and_4();
    print_root_groups_5_and_6();

    println!(
        "{}: Run '<command> <subcommand> -E' (e.g. 'dider bib add -E') for targeted examples.",
        "Tip".bold().yellow()
    );
}

fn print_root_groups_1_and_2() {
    print_root_section(
        "1. Library & Entries (dider bib)",
        &[
            (
                "Import paper by DOI into main bib",
                "dider bib add 10.1145/3372278.3390678",
            ),
            (
                "Copy citation keys & macros from main_bib",
                "dider bib pull apt-ltat-79 ss-fmctp-77 -f paper.bib",
            ),
            (
                "Import RIS or CSL-JSON records",
                "dider bib import citations.ris -f refs.bib",
            ),
            (
                "Export bibliography as CSL-JSON",
                "dider bib export refs.bib --format csl-json -o refs.json",
            ),
            (
                "Search entries by author/title/key",
                "dider bib find attention vaswani",
            ),
            ("Display database statistics", "dider bib stats"),
            (
                "Merge incoming bib into main bib",
                "dider bib merge incoming.bib",
            ),
        ],
    );

    print_root_section(
        "2. Clean, Format, Enrich & Audit (dider clean)",
        &[
            (
                "Strict structural & syntax validation",
                "dider clean lint refs.bib",
            ),
            (
                "Repair syntax, macros, Unicode & duplicates in place",
                "dider clean fix refs.bib -i",
            ),
            (
                "Format layout (column 15 alignment) and re-key in place",
                "dider clean format refs.bib --rekey -i",
            ),
            (
                "Enrich missing metadata (DOIs, venues, pages) in place",
                "dider clean enrich refs.bib -i",
            ),
            (
                "Find companion publication versions",
                "dider clean versions refs.bib",
            ),
            (
                "Preview registry integrity & hallucination audit",
                "dider clean audit refs.bib",
            ),
            (
                "Audit bibliography in place with backup",
                "dider clean audit refs.bib -i",
            ),
            (
                "Mark un-indexable citation as manually verified",
                "dider clean verify note-24 -f paper.bib",
            ),
        ],
    );
}

fn print_root_groups_3_and_4() {
    print_root_section(
        "3. PDF Workflows (dider pdf)",
        &[
            (
                "Extract BibTeX metadata from a PDF paper",
                "dider pdf cite paper.pdf",
            ),
            (
                "Extract & audit cited references from a PDF",
                "dider pdf refs paper.pdf --audit",
            ),
            (
                "Download full-text paper PDFs for entries",
                "dider pdf fetch refs.bib ~/papers/pdf/",
            ),
        ],
    );

    print_root_section(
        "4. LaTeX Synchronization (dider latex)",
        &[
            (
                "Check \\cite citations in .tex against .bib",
                "dider latex check paper.tex",
            ),
            (
                "Extract minimal .bib for .tex document",
                "dider latex extract paper.tex -o minimal.bib",
            ),
            (
                "Re-key paper .bib files and \\cite keys",
                "dider latex rekey paper.tex",
            ),
            (
                "Update \\cite keys from former-key comments only",
                "dider latex rekey paper.tex --tex-only",
            ),
            (
                "Pre-submission check: cites, extract, lint, audit",
                "dider latex preflight paper.tex -b refs.bib -o submit.bib",
            ),
        ],
    );
}

fn print_root_groups_5_and_6() {
    print_root_section(
        "5. Configuration (dider config)",
        &[
            ("Initialize default configuration", "dider config init"),
            (
                "Set default bibliography",
                "dider config set main ~/papers/main.bib",
            ),
            (
                "Set journal/conference shortcuts",
                "dider config set shortcuts ~/papers/shortcuts.bib",
            ),
            ("View current configuration", "dider config show"),
        ],
    );

    print_root_section(
        "6. Undo In-Place Rewrites (dider undo)",
        &[
            (
                "Swap refs.bib with its refs.bib.bak backup",
                "dider undo refs.bib",
            ),
            ("Run again to switch back", "dider undo refs.bib"),
        ],
    );
}

fn print_root_section(header: &str, items: &[(&str, &str)]) {
    println!("{}", header.bold().cyan());
    for (desc, cmd) in items {
        println!("  # {}", desc.dimmed());
        println!("  {}", cmd);
    }
    println!();
}
