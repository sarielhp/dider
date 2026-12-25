use colored::*;

pub fn dispatch(tokens: &[&str]) -> bool {
    if tokens.is_empty() {
        run_overview();
        return true;
    }

    match tokens[0] {
        "lint" => run_lint(),
        "fix" => run_fix(),
        "format" => run_format(),
        "enrich" => run_enrich(),
        "versions" => run_versions(),
        "audit" => run_audit(),
        "verify" => run_verify(),
        _ => return false,
    }
    true
}

pub fn run_overview() {
    println!("{}", "=== dider clean Examples ===".bold().green());
    println!("Validate, repair, format, enrich, audit, and verify .bib files.");
    println!("All transforming commands preview on stdout unless -i or -o is given.\n");
    print_example("Validate syntax and venues", "dider clean lint refs.bib");
    print_example(
        "Fix legacy syntax and resolve macros in place",
        "dider clean fix refs.bib -i",
    );
    print_example(
        "Format layout and re-key entries in place",
        "dider clean format refs.bib --rekey -i",
    );
    print_example(
        "Enrich missing DOIs, venues, and pages",
        "dider clean enrich refs.bib -i",
    );
    print_example(
        "Find companion publication versions",
        "dider clean versions refs.bib",
    );
    print_example(
        "Preview registry audit without modifying file",
        "dider clean audit refs.bib",
    );
    print_example(
        "Audit bibliography in place with backup",
        "dider clean audit refs.bib -i",
    );
    print_example(
        "Manually attest an un-indexable citation",
        "dider clean verify note-24 -f paper.bib --note \"Personal communication\"",
    );
}

pub fn run_lint() {
    println!("{}", "=== dider clean lint ===".bold().green());
    println!("Strict structural, syntactic, and venue macro validation.\n");
    println!("{}", "Usage:".bold().cyan());
    println!("  dider clean lint <file.bib> [--json]\n");
    println!("{}", "Examples:".bold().cyan());
    print_example("Lint a bibliography file", "dider clean lint refs.bib");
    print_example(
        "Emit machine-readable JSON findings",
        "dider clean lint refs.bib --json",
    );
}

pub fn run_fix() {
    println!("{}", "=== dider clean fix ===".bold().green());
    println!("Repair legacy syntax, resolve missing macros, normalize Unicode, and deduplicate.\n");
    println!("{}", "Usage:".bold().cyan());
    println!(
        "  dider clean fix <file.bib> [-i | -o <out.bib>] [--no-backup] [--strip-junk-fields]\n"
    );
    println!("{}", "Examples:".bold().cyan());
    print_example("Preview repairs on stdout", "dider clean fix refs.bib");
    print_example(
        "Apply repairs in place (creates refs.bib.bak)",
        "dider clean fix refs.bib -i",
    );
    print_example(
        "Write repaired file and drop crawler metadata fields",
        "dider clean fix refs.bib -o clean.bib --strip-junk-fields",
    );
}

pub fn run_format() {
    println!("{}", "=== dider clean format ===".bold().green());
    println!("Align fields at column 15, sort canonically, and optionally standardize keys.\n");
    println!("{}", "Usage:".bold().cyan());
    println!(
        "  dider clean format <file.bib> [-i | -o <out.bib>] [--no-backup] [--rekey | --no-rekey] [--key-style <style>]\n"
    );
    println!("{}", "Examples:".bold().cyan());
    print_example(
        "Preview formatted output on stdout",
        "dider clean format refs.bib",
    );
    print_example("Format in place", "dider clean format refs.bib -i");
    print_example(
        "Format and standardize keys in place",
        "dider clean format refs.bib --rekey -i",
    );
    print_example(
        "Re-key using Better BibTeX style",
        "dider clean format refs.bib --rekey --key-style bbt -i",
    );
}

pub fn run_enrich() {
    println!("{}", "=== dider clean enrich ===".bold().green());
    println!("3-tier progressive metadata enrichment (APIs -> web search -> Gemini AI).\n");
    println!("{}", "Usage:".bold().cyan());
    println!(
        "  dider clean enrich <file.bib> [-i | -o <out.bib>] [--no-backup] [-t <N>] [--providers <list>] [--tiers <1,2,3>] [--overwrite]\n"
    );
    println!("{}", "Examples:".bold().cyan());
    print_example(
        "Preview enrichment on stdout",
        "dider clean enrich refs.bib",
    );
    print_example("Enrich in place", "dider clean enrich refs.bib -i");
    print_example(
        "Tier 1 academic APIs only",
        "dider clean enrich refs.bib --tiers 1 -i",
    );
    print_example(
        "Use specific providers with 8 threads",
        "dider clean enrich refs.bib --providers crossref,dblp -t 8 -o out.bib",
    );
}

pub fn run_versions() {
    println!("{}", "=== dider clean versions ===".bold().green());
    println!("Discover companion publication versions (journal, conf, book, arXiv).\n");
    println!("{}", "Usage:".bold().cyan());
    println!("  dider clean versions <file.bib> [-i | -o <out.bib>] [--no-backup] [--no-enrich]\n");
    println!("{}", "Examples:".bold().cyan());
    print_example(
        "Print companion entries to stdout",
        "dider clean versions refs.bib > companions.bib",
    );
    print_example(
        "Append companion entries in place",
        "dider clean versions refs.bib -i",
    );
    print_example(
        "Append companion entries to another file",
        "dider clean versions refs.bib -o companions.bib",
    );
}

pub fn run_audit() {
    println!("{}", "=== dider clean audit ===".bold().green());
    println!("Verify citations against registries, detect hallucinations, and triage entries.\n");
    println!("{}", "Usage:".bold().cyan());
    println!(
        "  dider clean audit <file.bib> [-i | -o <out.bib>] [--no-backup] [-r] [--strip-junk-fields] [-t <N>] [--providers <list>] [--json]\n"
    );
    println!("{}", "Examples:".bold().cyan());
    print_example(
        "Preview audit report without modifying file",
        "dider clean audit refs.bib",
    );
    print_example(
        "Audit in place (saves refs.bib.bak)",
        "dider clean audit refs.bib -i",
    );
    print_example(
        "Write audited output to a separate file",
        "dider clean audit refs.bib -o audited.bib",
    );
    print_example(
        "Emit JSON audit report without touching file",
        "dider clean audit refs.bib --json > audit.json",
    );
}

pub fn run_verify() {
    println!("{}", "=== dider clean verify ===".bold().green());
    println!("Mark un-indexable citations as manually verified (dider_audit = {{MANUAL}}).\n");
    println!("{}", "Usage:".bold().cyan());
    println!("  dider clean verify <key>... [-f <file.bib>] [--note <text>]\n");
    println!("{}", "Examples:".bold().cyan());
    print_example(
        "Attest a personal communication",
        "dider clean verify note-24 -f paper.bib --note \"Personal communication\"",
    );
    print_example(
        "Verify keys in configured main_bib",
        "dider clean verify archive-1952 memo-2024",
    );
}

fn print_example(desc: &str, cmd: &str) {
    println!("  # {}", desc.dimmed());
    println!("  {}", cmd);
    println!();
}
