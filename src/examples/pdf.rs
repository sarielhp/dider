use colored::*;

pub fn dispatch(tokens: &[&str]) -> bool {
    if tokens.is_empty() {
        run_overview();
        return true;
    }

    match tokens[0] {
        "cite" => run_cite(),
        "refs" => run_refs(),
        "fetch" => run_fetch(),
        _ => return false,
    }
    true
}

pub fn run_overview() {
    println!("{}", "=== dider pdf Examples ===".bold().green());
    println!("Work with PDF papers: extract BibTeX, extract/audit refs, and download PDFs.\n");
    print_example(
        "Extract BibTeX from a paper PDF",
        "dider pdf cite paper.pdf",
    );
    print_example(
        "Extract & audit cited references from a PDF",
        "dider pdf refs paper.pdf --audit",
    );
    print_example(
        "Download full-text PDFs for bibliography entries",
        "dider pdf fetch refs.bib ~/papers/pdf/",
    );
}

pub fn run_cite() {
    println!("{}", "=== dider pdf cite ===".bold().green());
    println!("Extract BibTeX metadata from a digital or scanned PDF paper.\n");
    println!("{}", "Usage:".bold().cyan());
    println!("  dider pdf cite <paper.pdf> [-o <out.bib>] [--no-enrich] [--versions | --single]\n");
    println!("{}", "Examples:".bold().cyan());
    print_example("Print BibTeX for a PDF paper", "dider pdf cite paper.pdf");
    print_example(
        "Pick publication version and append to refs.bib",
        "dider pdf cite paper.pdf --versions -o refs.bib",
    );
    print_example(
        "Extract offline without AI OCR",
        "dider --no-ai pdf cite scan.pdf --single",
    );
}

pub fn run_refs() {
    println!("{}", "=== dider pdf refs ===".bold().green());
    println!("Extract cited references from a PDF paper and optionally audit them.\n");
    println!("{}", "Usage:".bold().cyan());
    println!(
        "  dider pdf refs <paper.pdf> [--source <bib>]... [-o <out.bib|->] [--main] [--audit] [--append] [--no-enrich] [--force-ocr] [--log <file>]\n"
    );
    println!("{}", "Examples:".bold().cyan());
    print_example(
        "Extract references to <paper>_refs.bib",
        "dider pdf refs paper.pdf",
    );
    print_example(
        "Audit extracted references for hallucinations",
        "dider pdf refs paper.pdf --audit",
    );
    print_example(
        "Parse offline without network or AI",
        "dider --offline --no-ai pdf refs paper.pdf -o -",
    );
}

pub fn run_fetch() {
    println!("{}", "=== dider pdf fetch ===".bold().green());
    println!("Download full-text PDFs for entries in a .bib file.\n");
    println!("{}", "Usage:".bold().cyan());
    println!(
        "  dider pdf fetch <file.bib> <target_dir> [-t <threads>] [--timeout <secs>] [--overwrite]\n"
    );
    println!("{}", "Examples:".bold().cyan());
    print_example(
        "Download PDFs to ~/papers/pdf/",
        "dider pdf fetch refs.bib ~/papers/pdf/",
    );
    print_example(
        "Use 8 concurrent workers and 30s timeout",
        "dider pdf fetch refs.bib ~/papers/pdf/ -t 8 --timeout 30",
    );
    print_example(
        "Overwrite existing PDF files",
        "dider pdf fetch refs.bib ~/papers/pdf/ --overwrite",
    );
}

fn print_example(desc: &str, cmd: &str) {
    println!("  # {}", desc.dimmed());
    println!("  {}", cmd);
    println!();
}
