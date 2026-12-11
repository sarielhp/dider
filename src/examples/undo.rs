use colored::*;

pub fn dispatch(_tokens: &[&str]) -> bool {
    println!("{}", "=== dider undo Usage Examples ===".bold().green());
    println!("  # Restore refs.bib from refs.bib.bak after an in-place rewrite");
    println!("  {}", "dider undo refs.bib".green());
    println!();
    println!("  # Run again to switch back: the replaced version went into refs.bib.bak");
    println!("  {}", "dider undo refs.bib".green());
    println!();
    println!("  # Restore an extracted bibliography after 'dider latex extract' overwrote it");
    println!("  {}", "dider undo minimal.bib".green());
    println!();
    println!("  # Restore the target of a symlinked main bibliography (the link is kept)");
    println!("  {}", "dider undo ~/papers/main.bib".green());
    println!();
    true
}
