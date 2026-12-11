use colored::*;

pub fn dispatch(tokens: &[&str]) -> bool {
    if tokens.is_empty() {
        run_overview();
        return true;
    }

    match tokens[0] {
        "add" => run_add(),
        "import" => run_import(),
        "export" => run_export(),
        "find" => run_find(),
        "stats" => run_stats(),
        "merge" => run_merge(),
        "extract" => run_extract(),
        "pdf" => run_pdf(),
        "refs" => run_refs(),
        "fix" => run_fix(),
        "verify" => run_verify(),
        "lint" => return crate::examples::lint::dispatch(&tokens[1..]),
        "format" => return crate::examples::format::dispatch(&tokens[1..]),
        _ => return false,
    }
    true
}

pub fn run_overview() {
    println!("{}", "=== dider bibfile Examples ===".bold().green());
    println!("Manage entries in your primary bibliography (.bib) file.\n");
    print_example(
        "Import paper by DOI into main bibliography",
        "dider bibfile add 10.1145/3372278.3390678",
    );
    print_example(
        "Import paper by arXiv identifier",
        "dider bibfile add 2106.09685",
    );
    print_example(
        "Import paper by zbMATH identifier",
        "dider bibfile add zbl:0101.16301",
    );
    print_example(
        "Import citation keys from main_bib into target file (resolves macros)",
        "dider bibfile add key apt-ltat-79 ss-fmctp-77 -f paper.bib",
    );
    print_example(
        "Import RIS or CSL-JSON records exported by a publisher or Zotero",
        "dider bibfile import citations.ris -f refs.bib",
    );
    print_example(
        "Export a bibliography as CSL-JSON for pandoc or Zotero",
        "dider bibfile export refs.bib --format csl-json -o refs.json",
    );
    print_example(
        "Search entries by keywords",
        "dider bibfile find attention vaswani",
    );
    print_example(
        "Display entry statistics and field coverage",
        "dider bibfile stats",
    );
    print_example(
        "Merge incoming bibliography into main bibliography",
        "dider bibfile merge incoming.bib",
    );
    print_example(
        "Merge incoming bibliography into explicit target file",
        "dider bibfile merge incoming.bib target.bib",
    );
    print_example(
        "Format bibliography entries and standardize keys",
        "dider bibfile format file paper.bib -i",
    );
    print_example(
        "Extract citations from manuscript and compile with latexmk",
        "dider bibfile extract paper.tex",
    );
}

pub fn run_extract() {
    println!("{}", "=== dider bibfile extract ===".bold().green());
    println!("Extract citations from LaTeX document and compile with latexmk.\n");
    println!("{}", "Usage:".bold().cyan());
    println!(
        "  dider bibfile extract <latex-file> [-s <source.bib>...] [-o <target.bib>] [--prune] [--no-compile]\n"
    );
    println!("{}", "Examples:".bold().cyan());
    print_example(
        "Extract citations to paper.bib and build PDF",
        "dider bibfile extract paper.tex",
    );
    print_example(
        "Extract from multiple sources into target bibliography",
        "dider bibfile extract paper.tex -s s1.bib -s s2.bib -o refs.bib",
    );
    print_example(
        "Prune target bibliography down to cited entries only",
        "dider bibfile extract paper.tex --prune",
    );
    print_example(
        "Extract citations and update bibliography without compiling",
        "dider bibfile extract paper.tex --no-compile",
    );
}

pub fn run_add() {
    println!("{}", "=== dider bibfile add ===".bold().green());
    println!("Add & import academic paper by DOI/arXiv/URL, or copy keys from main_bib.\n");
    println!("{}", "Usage:".bold().cyan());
    println!("  dider bibfile add <source> [-f <file>] [--no-enrich]");
    println!("  dider bibfile add key <key>... -f <target.bib> [--no-enrich]\n");
    println!("{}", "Examples:".bold().cyan());
    print_example(
        "Import paper using canonical DOI",
        "dider bibfile add 10.1145/3372278.3390678",
    );
    print_example(
        "Import paper from arXiv ID (e.g. LoRA paper)",
        "dider bibfile add 2106.09685",
    );
    print_example(
        "Import paper using full arXiv abstract URL",
        "dider bibfile add https://arxiv.org/abs/1706.03762",
    );
    print_example(
        "Import paper using DBLP key identifier",
        "dider bibfile add journals/dcg/AronovEGS92",
    );
    print_example(
        "Import paper using zbMATH identifier",
        "dider bibfile add zbl:0101.16301",
    );
    print_example(
        "Import citation keys from main_bib into target file (resolves macros)",
        "dider bibfile add key apt-ltat-79 ss-fmctp-77 -f paper.bib",
    );
    print_example(
        "Import citation key without network metadata enrichment",
        "dider bibfile add key knuth1984 -f paper.bib --no-enrich",
    );
}

pub fn run_import() {
    println!("{}", "=== dider bibfile import ===".bold().green());
    println!("Convert RIS or CSL-JSON records to BibTeX and append them like 'bibfile add'.");
    println!("Records already in the target (same DOI or title) are skipped.\n");
    println!("{}", "Usage:".bold().cyan());
    println!("  dider bibfile import <file.ris|file.json> [-f <file.bib>] [--no-enrich]\n");
    println!("{}", "Examples:".bold().cyan());
    print_example(
        "Import an RIS export (ACM, Springer, ScienceDirect) into main_bib",
        "dider bibfile import citations.ris",
    );
    print_example(
        "Import a CSL-JSON file (Zotero, Crossref) into a project bibliography",
        "dider bibfile import library.json -f paper.bib",
    );
    print_example(
        "Import without network metadata enrichment",
        "dider bibfile import citations.ris -f paper.bib --no-enrich",
    );
    print_example(
        "Preview the converted entries without any configuration",
        "dider --nocfg bibfile import citations.ris --no-enrich",
    );
}

pub fn run_export() {
    println!("{}", "=== dider bibfile export ===".bold().green());
    println!(
        "Write a bibliography as RIS or CSL-JSON: macros expanded, LaTeX turned into Unicode."
    );
    println!("The .bib file is only read.\n");
    println!("{}", "Usage:".bold().cyan());
    println!("  dider bibfile export <file.bib> --format ris|csl-json [-o <file>]\n");
    println!("{}", "Examples:".bold().cyan());
    print_example(
        "Export CSL-JSON for pandoc --citeproc",
        "dider bibfile export refs.bib --format csl-json -o refs.json",
    );
    print_example(
        "Export RIS for EndNote, Mendeley, or Zotero",
        "dider bibfile export refs.bib --format ris -o refs.ris",
    );
    print_example(
        "Print RIS to stdout",
        "dider bibfile export refs.bib --format ris",
    );
}

pub fn run_find() {
    println!("{}", "=== dider bibfile find ===".bold().green());
    println!("Search entries by key, author, title, or year; every term must match.");
    println!("Matching ignores case, LaTeX markup, and accents.\n");
    println!("{}", "Usage:".bold().cyan());
    println!("  dider bibfile find <query>... [-f <file.bib>]\n");
    println!("{}", "Examples:".bold().cyan());
    print_example(
        "Search entries matching a topic keyword",
        "dider bibfile find transformer",
    );
    print_example(
        "Search entries matching multiple query terms",
        "dider bibfile find vaswani attention 2017",
    );
    print_example(
        "Search by citation key prefix or fragment",
        "dider bibfile find Vasw-Attn",
    );
    print_example(
        "Accent-insensitive search in a specific file",
        "dider bibfile find godel -f refs.bib",
    );
}

pub fn run_stats() {
    println!("{}", "=== dider bibfile stats ===".bold().green());
    println!("Analyze main bibliography: entry counts, types breakdown, and DOI/URL coverage.\n");
    println!("{}", "Usage:".bold().cyan());
    println!("  dider bibfile stats [-f <file.bib>] [--json]\n");
    println!("{}", "Examples:".bold().cyan());
    print_example(
        "Generate coverage and entry statistics report",
        "dider bibfile stats",
    );
    print_example(
        "Analyze a specific bibliography",
        "dider bibfile stats -f refs.bib",
    );
    print_example(
        "Machine-readable stats for scripts (one JSON document on stdout)",
        "dider bibfile stats -f refs.bib --json | jq .with_doi",
    );
}

pub fn run_merge() {
    println!("{}", "=== dider bibfile merge ===".bold().green());
    println!("Merge source bib into target bib with intelligent field and key reconciliation.\n");
    println!("{}", "Usage:".bold().cyan());
    println!("  dider bibfile merge <source.bib> [target.bib]\n");
    println!("{}", "Examples:".bold().cyan());
    print_example(
        "Merge incoming bibliography directly into configured main_bib",
        "dider bibfile merge incoming.bib",
    );
    print_example(
        "Merge incoming bibliography into explicit target file",
        "dider bibfile merge incoming.bib references.bib",
    );
}

pub fn run_pdf() {
    println!("{}", "=== dider bibfile pdf ===".bold().green());
    println!("Extract BibTeX from PDF (digital or scanned paper).\n");
    println!("{}", "Usage:".bold().cyan());
    println!(
        "  dider bibfile pdf <paper.pdf> [-o <target.bib>] [--no-enrich] [--no-ai] [--versions | --single]\n"
    );
    println!("{}", "Examples:".bold().cyan());
    print_example(
        "Print every publication version found (arXiv, conference, journal) to stdout",
        "dider bibfile pdf paper.pdf > paper.bib",
    );
    print_example(
        "Append new versions to references.bib (keeps its contents; relative PDF path)",
        "dider bibfile pdf paper.pdf -o references.bib",
    );
    print_example(
        "Emit only the single best publication version",
        "dider bibfile pdf paper.pdf --single",
    );
    print_example(
        "Interactively choose one publication version",
        "dider bibfile pdf paper.pdf --versions -o references.bib",
    );
    print_example(
        "Force offline OCR bypassing AI",
        "dider bibfile pdf paper.pdf --no-ai",
    );
}

pub fn run_refs() {
    println!("{}", "=== dider bibfile refs ===".bold().green());
    println!("Extract & audit cited references from paper PDF.\n");
    println!("{}", "Usage:".bold().cyan());
    println!(
        "  dider bibfile refs <paper.pdf> [-s <source.bib>...] [-o <target.bib>|-] [--main] [--audit] [--append] [--offline] [--no-enrich] [--no-ai]\n"
    );
    println!("{}", "Examples:".bold().cyan());
    print_example(
        "Extract references to default <paper>_refs.bib",
        "dider bibfile refs paper.pdf",
    );
    print_example(
        "Match against local source bibliography before network",
        "dider bibfile refs paper.pdf -s ~/texmf/bib/master.bib",
    );
    print_example(
        "Sync verified references and updates into configured main_bib",
        "dider bibfile refs paper.pdf --main",
    );
    print_example(
        "Run citation authenticity & AI hallucination audit",
        "dider bibfile refs paper.pdf --audit",
    );
    print_example(
        "Extract references and append to target bibliography",
        "dider bibfile refs paper.pdf -o main.bib --append",
    );
    print_example(
        "Print extracted BibTeX entries directly to stdout",
        "dider bibfile refs paper.pdf -o -",
    );
    print_example(
        "Local heuristic extraction without network queries",
        "dider bibfile refs paper.pdf --offline",
    );
    print_example(
        "Bypass AI and force offline heuristic parsing",
        "dider bibfile refs paper.pdf --no-ai",
    );
}

pub fn run_fix() {
    println!("{}", "=== dider bibfile fix ===".bold().green());
    println!("Repair and upgrade legacy or malformed BibTeX syntax.\n");
    println!("{}", "Usage:".bold().cyan());
    println!(
        "  dider bibfile fix <file.bib> [-c] [-i] [-o <out.bib>] [--no-backup] [--strip-junk-fields]\n"
    );
    println!("{}", "Examples:".bold().cyan());
    print_example(
        "Fix legacy parentheses, unescape URLs, and double-hyphen page numbers in place",
        "dider bibfile fix refs.bib -i",
    );
    print_example(
        "Preview fixes without modifying file",
        "dider bibfile fix refs.bib -c",
    );
    print_example(
        "Save repaired bibliography to new file",
        "dider bibfile fix refs.bib -o fixed.bib",
    );
    print_example(
        "Strip non-standard crawler metadata fields in place",
        "dider bibfile fix refs.bib -i --strip-junk-fields",
    );
}

pub fn run_verify() {
    println!("{}", "=== dider bibfile verify ===".bold().green());
    println!(
        "Mark citation entries as manually verified (stamps dider_audit = MANUAL with today's date).\n"
    );
    println!("{}", "Usage:".bold().cyan());
    println!("  dider bibfile verify <KEYS>... [-f <file.bib>] [--note <text>]\n");
    println!("{}", "Examples:".bold().cyan());
    print_example(
        "Mark one entry in the configured main_bib as manually verified",
        "dider bibfile verify hp-cvd-11",
    );
    print_example(
        "Mark several entries in a specific bibliography",
        "dider bibfile verify hp-cvd-11 ss-77 -f refs.bib",
    );
    print_example(
        "Record why the entry was verified by hand",
        "dider bibfile verify note-24 -f paper.bib --note \"Personal communication\"",
    );
}

fn print_example(desc: &str, cmd: &str) {
    println!("  # {}", desc);
    println!("  {}\n", cmd.green());
}
