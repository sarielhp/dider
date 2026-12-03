use colored::*;

pub fn dispatch(tokens: &[&str]) -> bool {
    if tokens.is_empty() {
        run_overview();
        return true;
    }

    match tokens[0] {
        "init" => run_init(),
        "show" => run_show(),
        "set" => run_set(),
        "guide-gemini" => run_guide_gemini(),
        "dblp" => run_dblp(&tokens[1..]),
        "cache" => run_cache(&tokens[1..]),
        _ => return false,
    }
    true
}

pub fn run_overview() {
    println!("{}", "=== dider config Examples ===".bold().green());
    println!("Manage dider configuration, paths, search providers, and AI credentials.\n");
    print_example("Initialize default configuration file", "dider config init");
    print_example(
        "Display current configuration settings",
        "dider config show",
    );
    print_example(
        "Set primary master bibliography file",
        "dider config set main ~/papers/bib/geometry.bib",
    );
    print_example(
        "Set venue macros / shortcuts file",
        "dider config set shortcuts ~/papers/bib/shortcuts.bib",
    );
    print_example(
        "Save Google Gemini API key",
        "dider config set key AIzaSyDExampleKey12345",
    );
    print_example("Enable AI enrichment", "dider config set ai on");
    print_example(
        "Configure key formatting style",
        "dider config set key-style bbt",
    );
    print_example(
        "Get instructions for free Gemini key",
        "dider config guide-gemini",
    );
    print_example(
        "Display network query cache statistics",
        "dider config cache stats",
    );
}

pub fn run_init() {
    println!("{}", "=== dider config init ===".bold().green());
    println!("Initialize default ~/.config/dider/config.toml and check system tools.");
    println!("In a directory with exactly one .bib file, also scaffold a project-local config.\n");
    println!("{}", "Usage:".bold().cyan());
    println!("  dider config init\n");
    println!("{}", "Examples:".bold().cyan());
    print_example(
        "Initialize default configuration and probe system dependencies",
        "dider config init",
    );
}

pub fn run_show() {
    println!("{}", "=== dider config show ===".bold().green());
    println!("Display all current configuration settings and active API key status.\n");
    println!("{}", "Usage:".bold().cyan());
    println!("  dider config show\n");
    println!("{}", "Examples:".bold().cyan());
    print_example(
        "Inspect active configuration and resolved API keys",
        "dider config show",
    );
}

pub fn run_set() {
    println!("{}", "=== dider config set ===".bold().green());
    println!(
        "Update configuration keys (main, shortcuts, key, ai, web-search, search-provider, rewrite-keys, key-style, key-pattern).\n"
    );
    println!("{}", "Usage:".bold().cyan());
    println!("  dider config set <key> <value>\n");
    println!("{}", "Examples:".bold().cyan());
    print_example(
        "Save Gemini API key to configuration",
        "dider config set key AIzaSyDExampleKey12345",
    );
    print_example(
        "Configure citation key formatting style",
        "dider config set key-style bbt",
    );
    print_example("Enable AI metadata enrichment", "dider config set ai on");
    print_example(
        "Set primary master bibliography file",
        "dider config set main ~/papers/bib/geometry.bib",
    );
    print_example(
        "Set venue macros shortcuts bibliography",
        "dider config set shortcuts ~/papers/bib/shortcuts.bib",
    );
    print_example(
        "Configure custom key pattern",
        "dider config set key-pattern \"[author]_[year:4]\"",
    );
}

pub fn run_guide_gemini() {
    println!("{}", "=== dider config guide-gemini ===".bold().green());
    println!("Display step-by-step instructions for getting a free Google Gemini API key.\n");
    println!("{}", "Usage:".bold().cyan());
    println!("  dider config guide-gemini\n");
    println!("{}", "Examples:".bold().cyan());
    print_example(
        "Show guide for free Gemini API key",
        "dider config guide-gemini",
    );
}

pub fn run_dblp(tokens: &[&str]) {
    if tokens.is_empty() {
        println!("{}", "=== dider config dblp Examples ===".bold().green());
        println!("Manage local offline DBLP dataset and embedded SQLite FTS5 index.\n");
        println!("{}", "Usage:".bold().cyan());
        println!("  dider config dblp <install|status|remove>\n");
        println!("{}", "Examples:".bold().cyan());
        print_example(
            "Download and index dblp.xml.gz into local SQLite FTS5 database",
            "dider config dblp install",
        );
        print_example(
            "Index existing local dblp.xml.gz dump",
            "dider config dblp install --dump ~/Downloads/dblp.xml.gz",
        );
        print_example(
            "Check local DBLP database status and record count",
            "dider config dblp status",
        );
        print_example("Remove local DBLP database", "dider config dblp remove");
        return;
    }
    match tokens[0] {
        "install" => run_dblp_install(),
        "status" => run_dblp_status(),
        "remove" => run_dblp_remove(),
        _ => run_dblp(&[]),
    }
}

pub fn run_dblp_install() {
    println!("{}", "=== dider config dblp install ===".bold().green());
    println!("Download and index dblp.xml.gz into local SQLite database.");
    println!("The database is replaced only after a complete, successful index.\n");
    println!("{}", "Usage:".bold().cyan());
    println!("  dider config dblp install [--dump <file>]\n");
    println!("{}", "Examples:".bold().cyan());
    print_example(
        "Download and index DBLP dataset",
        "dider config dblp install",
    );
    print_example(
        "Index existing local dump",
        "dider config dblp install --dump dblp.xml.gz",
    );
}

pub fn run_dblp_status() {
    println!("{}", "=== dider config dblp status ===".bold().green());
    println!("Check local DBLP SQLite database status and record count.\n");
    println!("{}", "Usage:".bold().cyan());
    println!("  dider config dblp status\n");
    println!("{}", "Examples:".bold().cyan());
    print_example(
        "Check local DBLP database status",
        "dider config dblp status",
    );
}

pub fn run_dblp_remove() {
    println!("{}", "=== dider config dblp remove ===".bold().green());
    println!("Remove local SQLite DBLP database file (refuses files that are not one).\n");
    println!("{}", "Usage:".bold().cyan());
    println!("  dider config dblp remove\n");
    println!("{}", "Examples:".bold().cyan());
    print_example("Remove local DBLP database", "dider config dblp remove");
}

pub fn run_cache(tokens: &[&str]) {
    if tokens.is_empty() {
        println!("{}", "=== dider config cache ===".bold().green());
        println!("Manage persistent SQLite network query cache.\n");
        println!("{}", "Usage:".bold().cyan());
        println!("  dider config cache <COMMAND>\n");
        println!("{}", "Commands:".bold().cyan());
        println!("  stats        Display cache path, entries, and disk size");
        println!("  clean        Clear cached HTTP responses and OCR text\n");
        println!("{}", "Examples:".bold().cyan());
        print_example("Display cache statistics", "dider config cache stats");
        print_example("Clear cache database", "dider config cache clean");
        return;
    }
    match tokens[0] {
        "stats" => run_cache_stats(),
        "clean" => run_cache_clean(),
        _ => run_cache(&[]),
    }
}

pub fn run_cache_stats() {
    println!("{}", "=== dider config cache stats ===".bold().green());
    println!("Display network query cache path, entry count, and file size.\n");
    println!("{}", "Usage:".bold().cyan());
    println!("  dider config cache stats\n");
    println!("{}", "Examples:".bold().cyan());
    print_example("Display cache stats", "dider config cache stats");
}

pub fn run_cache_clean() {
    println!("{}", "=== dider config cache clean ===".bold().green());
    println!("Clear all cached HTTP responses and OCR text from local SQLite database.\n");
    println!("{}", "Usage:".bold().cyan());
    println!("  dider config cache clean\n");
    println!("{}", "Examples:".bold().cyan());
    print_example("Clear cache database", "dider config cache clean");
}

fn print_example(desc: &str, cmd: &str) {
    println!("  # {}", desc);
    println!("  {}\n", cmd.green());
}
