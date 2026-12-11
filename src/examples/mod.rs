pub mod audit;
pub mod bib;
pub mod config;
pub mod enrich;
pub mod format;
pub mod latex;
pub mod lint;
pub mod undo;

use colored::*;

pub fn dispatch(tokens: &[&str]) -> bool {
    if tokens.is_empty() {
        run_root();
        return true;
    }

    match tokens[0] {
        "audit" => audit::dispatch(&tokens[1..]),
        "bibfile" => bib::dispatch(&tokens[1..]),
        "config" => config::dispatch(&tokens[1..]),
        "enrich" => enrich::dispatch(&tokens[1..]),
        "latex" => latex::dispatch(&tokens[1..]),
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
        "{}: Run '<command> <subcommand> -E' (e.g. 'dider bibfile add -E') for targeted examples.",
        "Tip".bold().yellow()
    );
}

fn print_root_groups_1_and_2() {
    print_root_section(
        "1. Configuration (dider config)",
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
        "2. Bibliography & Entries (dider bibfile)",
        &[
            (
                "Import paper by DOI into main bib",
                "dider bibfile add 10.1145/3372278.3390678",
            ),
            ("Import paper by arXiv ID", "dider bibfile add 2106.09685"),
            (
                "Import citation keys from main bib into target file",
                "dider bibfile add key apt-ltat-79 ss-fmctp-77 -f paper.bib",
            ),
            (
                "Import RIS or CSL-JSON records into main bib",
                "dider bibfile import citations.ris",
            ),
            (
                "Export bibliography as CSL-JSON",
                "dider bibfile export refs.bib --format csl-json -o refs.json",
            ),
            (
                "Search entries by author/title/key",
                "dider bibfile find attention vaswani",
            ),
            (
                "Display database statistics & coverage",
                "dider bibfile stats",
            ),
            (
                "Merge incoming bib into main bib",
                "dider bibfile merge incoming.bib",
            ),
            (
                "Format file (column 15 alignment) in place",
                "dider bibfile format file refs.bib -i",
            ),
            (
                "Standardize keys according to spec in place",
                "dider bibfile format keys refs.bib -i",
            ),
            (
                "Strict syntax, required fields & venue macro linting",
                "dider bibfile lint refs.bib",
            ),
            (
                "Extract BibTeX metadata from PDF paper",
                "dider bibfile pdf paper.pdf",
            ),
        ],
    );
}

fn print_root_groups_3_and_4() {
    print_root_section(
        "3. Enrichment & PDF Downloads (dider enrich)",
        &[
            (
                "Enrich metadata (DOIs, venues, pages) in place",
                "dider enrich refs.bib -i",
            ),
            (
                "Progressive 3-tier metadata enrichment",
                "dider enrich metadata refs.bib -i",
            ),
            (
                "Enrich using direct APIs only (Tier 1)",
                "dider enrich refs.bib --tiers 1",
            ),
            (
                "Download full-text paper PDFs",
                "dider enrich download refs.bib ~/papers/pdf/",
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
                "Re-key the paper's .bib files and \\cite keys",
                "dider latex fix-keys paper.tex",
            ),
            (
                "Update \\cite keys from former-key comments",
                "dider latex fix-keys-one paper.tex",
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
        "5. Bibliography Audit & Quarantine (dider audit)",
        &[
            (
                "Audit bibliography in place with auto-backup",
                "dider audit refs.bib",
            ),
            (
                "Preview audit report without modifying file",
                "dider audit refs.bib --dry-run",
            ),
            (
                "Write audited bibliography to new file",
                "dider audit refs.bib -o audited.bib",
            ),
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
        println!("  # {}", desc);
        println!("  {}", cmd.green());
    }
    println!();
}
