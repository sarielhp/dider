use colored::*;

pub fn dispatch(tokens: &[&str]) -> bool {
    if tokens.is_empty() {
        run_overview();
        return true;
    }

    match tokens[0] {
        "metadata" => run_metadata(),
        "download" => run_download(),
        "versions" => run_versions(),
        _ => return false,
    }
    true
}

pub fn run_overview() {
    println!("{}", "=== dider enrich Examples ===".bold().green());
    println!("Enrich metadata (DOIs, URLs, pages, venues) and download full-text paper PDFs.");
    println!("Passing <file.bib> directly (e.g. 'dider enrich refs.bib -i') enriches metadata.\n");
    print_example(
        "Direct enrichment shorthand in place (equivalent to 'enrich metadata')",
        "dider enrich refs.bib -i",
    );
    print_example(
        "Enrich entries and print formatted BibTeX to stdout",
        "dider enrich refs.bib",
    );
    print_example(
        "Progressive 3-tier metadata enrichment in place",
        "dider enrich metadata refs.bib -i",
    );
    print_example(
        "Deterministic enrichment using direct APIs only (Tier 1)",
        "dider enrich refs.bib --tiers 1",
    );
    print_example(
        "Save enriched bibliography to a new output file",
        "dider enrich refs.bib -o enriched.bib",
    );
    print_example(
        "Download paper PDFs for all entries in a .bib file",
        "dider enrich download refs.bib ~/papers/pdf/",
    );
    print_example(
        "Download PDFs using 8 concurrent workers",
        "dider enrich download refs.bib ~/papers/pdf/ --threads 8",
    );
    print_example(
        "Find companion publication versions across DBLP and Crossref",
        "dider enrich versions refs.bib",
    );
}

pub fn run_metadata() {
    println!("{}", "=== dider enrich metadata ===".bold().green());
    println!("3-tier progressive enrichment (APIs -> Web search -> AI) for missing fields.");
    println!(
        "Note: 'dider enrich <file.bib>' is a direct shorthand for 'dider enrich metadata <file.bib>'.\n"
    );
    println!("{}", "Usage:".bold().cyan());
    println!(
        "  dider enrich <file.bib> [-i] [-o <out.bib>] [-t <threads>] [-f] [--tiers <1,2,3>]\n  dider enrich metadata <file.bib> [-i] [-o <out.bib>] [-t <threads>] [-f] [--tiers <1,2,3>]\n"
    );
    println!("{}", "What it does:".bold().cyan());
    println!("  - Scans entries in <file.bib> and queries academic databases (DBLP, Crossref,");
    println!("    arXiv, OpenAlex) to automatically discover missing metadata: DOIs, publication");
    println!("    venues, volume, issue, page numbers, and URLs.");
    println!("  - Preserves existing fields unless -f (--overwrite) is specified.");
    println!("  - Stamps enriched entries with dider_en = {{YYYY-MM-DD}} to skip on future runs.");
    println!(
        "  - Records conflicting or uncertain values as <field>_alt (doi_alt, pages_alt, ...)"
    );
    println!("    next to the kept value, with a %% dider-enrich: comment naming the sources.");
    println!("  - Emits enriched BibTeX to stdout by default (use -i to update in place).\n");
    println!("{}", "Examples:".bold().cyan());
    print_example(
        "Enrich missing fields in place using shorthand syntax",
        "dider enrich refs.bib -i",
    );
    print_example(
        "Enrich entries and stream output to stdout (safe inspection)",
        "dider enrich refs.bib",
    );
    print_example(
        "Enrich missing fields in place using full 3-tier pipeline",
        "dider enrich metadata refs.bib -i",
    );
    print_example(
        "Save enriched results to a separate file",
        "dider enrich refs.bib -o enriched.bib",
    );
    print_example(
        "Run fast deterministic enrichment (Tier 1 APIs only: DBLP, Crossref, arXiv, OpenAlex)",
        "dider enrich refs.bib --tiers 1",
    );
    print_example(
        "Run with 8 worker threads and overwrite existing non-empty fields",
        "dider enrich refs.bib -i --threads 8 --overwrite",
    );
    print_example(
        "Filter API sources to Crossref and DBLP only",
        "dider enrich refs.bib -i --sources crossref,dblp",
    );
    print_example(
        "List entries left with unresolved *_alt alternatives to review by hand",
        "dider bibfile lint refs.bib",
    );
}

pub fn run_download() {
    println!("{}", "=== dider enrich download ===".bold().green());
    println!(
        "Download full-text PDF papers for entries in a bibliography into target directory.\n"
    );
    println!("{}", "Usage:".bold().cyan());
    println!(
        "  dider enrich download <file.bib> <target_dir> [-t <threads>] [--timeout <secs>] [--overwrite]\n"
    );
    println!("{}", "What it does:".bold().cyan());
    println!("  - Finds open-access PDFs via Unpaywall/OpenAlex (DOI), arXiv, or a .pdf url.");
    println!("  - Saves <key>.pdf; rejects non-PDF responses; never leaves partial files.");
    println!("  - Skips existing non-empty PDFs unless --overwrite is given.\n");
    println!("{}", "Examples:".bold().cyan());
    print_example(
        "Download all available paper PDFs into folder",
        "dider enrich download refs.bib ~/papers/pdf/",
    );
    print_example(
        "Download using 8 concurrent workers and 30-second timeout",
        "dider enrich download refs.bib ~/papers/pdf/ --threads 8 --timeout 30",
    );
    print_example(
        "Force redownload and overwrite existing PDF files",
        "dider enrich download refs.bib ~/papers/pdf/ --overwrite",
    );
}

pub fn run_versions() {
    println!("{}", "=== dider enrich versions ===".bold().green());
    println!("Find companion publication versions (conference, journal, arXiv) for entries.\n");
    println!("{}", "Usage:".bold().cyan());
    println!(
        "  dider enrich versions <file.bib> [-c | -i [--no-backup] | -o <out.bib>] [--no-enrich]\n"
    );
    println!("{}", "Examples:".bold().cyan());
    print_example(
        "Scan bibliography and print companion versions (BibTeX on stdout)",
        "dider enrich versions refs.bib > companions.bib",
    );
    print_example(
        "Append discovered companion versions to the file in place",
        "dider enrich versions refs.bib -i",
    );
    print_example(
        "Append companion versions to another file, keeping its contents",
        "dider enrich versions refs.bib -o companions.bib",
    );
}

fn print_example(desc: &str, cmd: &str) {
    println!("  # {}", desc);
    println!("  {}\n", cmd.green());
}
