use colored::*;

pub fn dispatch(_tokens: &[&str]) -> bool {
    println!("{}", "=== dider audit Usage Examples ===".bold().green());
    println!("  # Full audit: sanitize, verify, enrich, and quarantine hallucinations in place");
    println!("  {}", "dider audit refs.bib".green());
    println!();
    println!("  # Preview audit triage report without modifying files");
    println!("  {}", "dider audit refs.bib --dry-run".green());
    println!();
    println!("  # Write partitioned bibliography to separate file");
    println!("  {}", "dider audit refs.bib -o audited.bib".green());
    println!();
    println!("  # Re-check retraction / correction notices with fresh Crossref records");
    println!(
        "  {}",
        "dider --refresh-cache audit refs.bib --dry-run".green()
    );
    println!();
    println!("  # Skip creating .bak backup file");
    println!("  {}", "dider audit refs.bib --no-backup".green());
    println!();
    println!("  # Specify worker threads and registries");
    println!(
        "  {}",
        "dider audit refs.bib -t 8 -s dblp,crossref,arxiv".green()
    );
    println!();
    true
}
