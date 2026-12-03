use colored::*;

pub fn dispatch(tokens: &[&str]) -> bool {
    if tokens.is_empty() {
        run_overview();
        return true;
    }

    match tokens[0] {
        "file" => run_file(),
        "keys" => run_keys(),
        _ => return false,
    }
    true
}

pub fn run_overview() {
    println!("{}", "=== dider bibfile format Examples ===".bold().green());
    println!("Format indentation, align fields, and standardize BibTeX citation keys.\n");
    print_example(
        "Format indentation and field alignment to stdout",
        "dider bibfile format file refs.bib",
    );
    print_example(
        "Format file in place with column-15 alignment",
        "dider bibfile format file refs.bib -i",
    );
    print_example(
        "Format file and automatically rewrite citation keys",
        "dider bibfile format file refs.bib -i --rewrite-keys",
    );
    print_example(
        "Standardize citation keys according to spec in place",
        "dider bibfile format keys refs.bib -i",
    );
    print_example(
        "Standardize keys using Better BibTeX style in place",
        "dider bibfile format keys refs.bib -i -s bbt",
    );
}

pub fn run_file() {
    println!("{}", "=== dider bibfile format file ===".bold().green());
    println!("Format indentation, column-15 alignment, and canonical field order.\n");
    println!("{}", "Usage:".bold().cyan());
    println!(
        "  dider bibfile format file <file.bib> [-i] [--rewrite-keys|--no-rewrite-keys] [-s <style>]\n"
    );
    println!("{}", "Examples:".bold().cyan());
    print_example(
        "Preview formatted bibliography to stdout",
        "dider bibfile format file refs.bib",
    );
    print_example(
        "Format bibliography file in place",
        "dider bibfile format file refs.bib -i",
    );
    print_example(
        "Format in place and rewrite keys using active style",
        "dider bibfile format file refs.bib -i --rewrite-keys",
    );
    print_example(
        "Format in place with explicit Better BibTeX key style",
        "dider bibfile format file refs.bib -i --rewrite-keys -s bbt",
    );
    print_example(
        "Format without rewriting keys even if enabled in config",
        "dider bibfile format file refs.bib -i --no-rewrite-keys",
    );
}

pub fn run_keys() {
    println!("{}", "=== dider bibfile format keys ===".bold().green());
    println!("Standardize citation keys according to spec or custom pattern.\n");
    println!("{}", "Usage:".bold().cyan());
    println!("  dider bibfile format keys <file.bib> [-i] [-s <style>]\n");
    println!("{}", "Examples:".bold().cyan());
    print_example(
        "Preview standardized keys to stdout",
        "dider bibfile format keys refs.bib",
    );
    print_example(
        "Standardize keys in place using default specs style",
        "dider bibfile format keys refs.bib -i",
    );
    print_example(
        "Standardize keys in place using Better BibTeX style",
        "dider bibfile format keys refs.bib -i -s bbt",
    );
    print_example(
        "Standardize keys in place using BibTeX Alpha style",
        "dider bibfile format keys refs.bib -i -s alpha",
    );
    print_example(
        "Standardize keys in place using AuthorYear style",
        "dider bibfile format keys refs.bib -i -s author_year",
    );
}

fn print_example(desc: &str, cmd: &str) {
    println!("  # {}", desc);
    println!("  {}\n", cmd.green());
}
