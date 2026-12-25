use colored::*;

pub fn dispatch(tokens: &[&str]) -> bool {
    if tokens.is_empty() {
        run_overview();
        return true;
    }

    match tokens[0] {
        "add" => run_add(),
        "pull" => run_pull(),
        "import" => run_import(),
        "export" => run_export(),
        "find" => run_find(),
        "stats" => run_stats(),
        "merge" => run_merge(),
        _ => return false,
    }
    true
}

pub fn run_overview() {
    println!("{}", "=== dider bib Examples ===".bold().green());
    println!("Manage entries in your primary bibliography (.bib) file.\n");
    print_example(
        "Import paper by DOI into main bibliography",
        "dider bib add 10.1145/3372278.3390678",
    );
    print_example(
        "Copy citation keys and macros from main_bib",
        "dider bib pull apt-ltat-79 ss-fmctp-77 -f paper.bib",
    );
    print_example(
        "Import RIS or CSL-JSON records",
        "dider bib import citations.ris -f refs.bib",
    );
    print_example(
        "Export bibliography as CSL-JSON",
        "dider bib export refs.bib --format csl-json -o refs.json",
    );
    print_example(
        "Search entries by keywords",
        "dider bib find attention vaswani",
    );
    print_example("Display entry statistics and coverage", "dider bib stats");
    print_example(
        "Merge incoming bibliography into main bibliography",
        "dider bib merge incoming.bib",
    );
}

pub fn run_add() {
    println!("{}", "=== dider bib add ===".bold().green());
    println!("Import an academic paper by DOI, arXiv ID, zbMATH ID, or URL.\n");
    println!("{}", "Usage:".bold().cyan());
    println!("  dider bib add <source> [-f <file>] [--no-enrich]\n");
    println!("{}", "Examples:".bold().cyan());
    print_example(
        "Import paper using canonical DOI",
        "dider bib add 10.1145/3372278.3390678",
    );
    print_example("Import paper from arXiv ID", "dider bib add 2106.09685");
    print_example(
        "Import paper using full arXiv abstract URL",
        "dider bib add https://arxiv.org/abs/1706.03762",
    );
    print_example(
        "Import paper using zbMATH identifier",
        "dider bib add zbl:0101.16301",
    );
    print_example(
        "Import into a specific project bibliography",
        "dider bib add 2106.09685 -f paper.bib --no-enrich",
    );
}

pub fn run_pull() {
    println!("{}", "=== dider bib pull ===".bold().green());
    println!("Copy citation keys from configured main_bib into a target .bib file");
    println!("along with their referenced @string venue macros and crossref parents.\n");
    println!("{}", "Usage:".bold().cyan());
    println!("  dider bib pull <key>... -f <target.bib> [--no-enrich]\n");
    println!("{}", "Examples:".bold().cyan());
    print_example(
        "Pull citation keys from main_bib into paper.bib",
        "dider bib pull apt-ltat-79 ss-fmctp-77 -f paper.bib",
    );
    print_example(
        "Pull without network metadata enrichment",
        "dider bib pull knuth1984 -f paper.bib --no-enrich",
    );
}

pub fn run_import() {
    println!("{}", "=== dider bib import ===".bold().green());
    println!("Convert RIS or CSL-JSON records to BibTeX and append them.\n");
    println!("{}", "Usage:".bold().cyan());
    println!("  dider bib import <file.ris|file.json> [-f <file.bib>] [--no-enrich]\n");
    println!("{}", "Examples:".bold().cyan());
    print_example(
        "Import an RIS export into main_bib",
        "dider bib import citations.ris",
    );
    print_example(
        "Import a CSL-JSON file into a project bibliography",
        "dider bib import library.json -f paper.bib",
    );
    print_example(
        "Preview converted entries on stdout without config",
        "dider --nocfg bib import citations.ris --no-enrich",
    );
}

pub fn run_export() {
    println!("{}", "=== dider bib export ===".bold().green());
    println!("Export a bibliography as RIS or CSL-JSON.\n");
    println!("{}", "Usage:".bold().cyan());
    println!("  dider bib export <file.bib> --format <ris|csl-json> [-o <out>]\n");
    println!("{}", "Examples:".bold().cyan());
    print_example(
        "Export as CSL-JSON to a file",
        "dider bib export refs.bib --format csl-json -o refs.json",
    );
    print_example(
        "Export as RIS to stdout",
        "dider bib export refs.bib --format ris",
    );
}

pub fn run_find() {
    println!("{}", "=== dider bib find ===".bold().green());
    println!("Search entries by key, author, title, or year.\n");
    println!("{}", "Usage:".bold().cyan());
    println!("  dider bib find <query>... [-f <file.bib>]\n");
    println!("{}", "Examples:".bold().cyan());
    print_example(
        "Search main bibliography",
        "dider bib find attention vaswani",
    );
    print_example(
        "Search a specific file",
        "dider bib find godel -f geometry.bib",
    );
}

pub fn run_stats() {
    println!("{}", "=== dider bib stats ===".bold().green());
    println!("Compute entry counts, DOI/URL coverage, and type breakdown.\n");
    println!("{}", "Usage:".bold().cyan());
    println!("  dider bib stats [-f <file.bib>] [--json]\n");
    println!("{}", "Examples:".bold().cyan());
    print_example("Stats for main bibliography", "dider bib stats");
    print_example(
        "Stats for a specific file as JSON",
        "dider bib stats -f refs.bib --json",
    );
}

pub fn run_merge() {
    println!("{}", "=== dider bib merge ===".bold().green());
    println!("Merge entries from a source .bib into -f <target.bib> or main_bib.\n");
    println!("{}", "Usage:".bold().cyan());
    println!(
        "  dider bib merge <source.bib> [-f <target.bib>] [--no-enrich] [--verified-only | --allow-unverified]\n"
    );
    println!("{}", "Examples:".bold().cyan());
    print_example(
        "Merge verified entries into main bibliography",
        "dider bib merge draft.bib --verified-only",
    );
    print_example(
        "Merge into an explicit target file",
        "dider bib merge draft.bib -f refs.bib",
    );
}

fn print_example(desc: &str, cmd: &str) {
    println!("  # {}", desc.dimmed());
    println!("  {}", cmd);
    println!();
}
