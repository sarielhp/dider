use clap::Subcommand;

#[derive(Subcommand, Debug, Clone)]
pub enum CleanAction {
    #[command(
        about = "Strict structural & syntax validation",
        long_about = "Performs strict structural, syntactic, and semantic validation on <file.bib>.\n\nChecks for:\n  - Unbalanced braces and quotes\n  - Missing required fields (author, title, year/date)\n  - Missing citation keys\n  - Duplicate citation keys within the database\n  - Unknown venue names that should use canonical @string macro shortcuts\n\nExits with status code 1 if errors are found. With --json, prints one JSON document ({file, ok, errors, warnings, infos}) on stdout instead of the text report; the exit status is unchanged."
    )]
    Lint(crate::commands::lint::LintArgs),

    #[command(
        about = "Fix legacy syntax and normalize entries",
        long_about = "Repairs, cleans up, and normalizes <file.bib> so BibTeX can read it.\n\nBy default the repaired bibliography is printed to stdout. Use -i (--in-place) to overwrite the file (a .bib.bak backup is kept unless --no-backup), or -o <file> to write elsewhere."
    )]
    Fix(crate::commands::fix::FixArgs),

    #[command(
        about = "Format layout and standardize keys",
        long_about = "Parses a .bib file and reformats every entry with consistent 2-space indentation, column-15 field-value alignment, and canonical field ordering (author, title, year, venue, volume, number, pages, doi, url, note).\n\nPass --rekey to standardize citation keys according to --key-style (or config) and record '% former-key:' comments for 'dider latex rekey --tex-only'.\n\nBy default prints to stdout. Use -i (--in-place) to overwrite the file (a .bak backup is kept unless --no-backup), or -o <file> to write elsewhere."
    )]
    Format(crate::commands::format::FormatArgs),

    #[command(
        about = "3-tier progressive metadata enrichment",
        long_about = "Enriches entries in <file.bib> with missing DOIs, URLs, publication venues, page numbers, and volume/issue numbers.\n\nBy default prints the enriched BibTeX to stdout. Use -i (--in-place) to overwrite the file (a .bak backup is kept unless --no-backup), or -o <file> to write elsewhere.\n\nArchitectural tiers:\n  - Tier 1: Queries DBLP, Crossref, arXiv DataCite, OpenAlex, and other selected APIs concurrently.\n  - Tier 2: Uses web search to discover candidate DOIs.\n  - Tier 3: Uses Google Gemini Flash to resolve informal titles (verified against doi.org)."
    )]
    Enrich(crate::commands::enrich::EnrichArgs),

    #[command(
        about = "Find companion publication versions",
        long_about = "Scans <file.bib> for entries and searches academic registries (DBLP, Crossref) for companion publication versions (journal, conference, book, or arXiv).\n\nBy default prints the companion entries to stdout. Use -i (--in-place) to append them to <file.bib>, or -o <file> to append them to another file (keeping a .bak backup unless --no-backup)."
    )]
    Versions(crate::commands::enrich::VersionsArgs),

    #[command(
        about = "Audit and triage bibliography",
        long_about = "Comprehensive bibliography audit: normalizes syntax, removes duplicate entries, verifies DOIs/arXiv IDs against academic registries, flags fabricated citations and semantic mismatches, enriches verified entries, flags retracted or corrected papers from Crossref update notices (incl. Retraction Watch; recorded in dider_update), and partitions the file into Verified, Unverified, and Quarantined blocks.\n\nBy default previews without modifying any file. Use -i (--in-place) to rewrite the file (saving <file>.bak unless --no-backup), or -o <file> to write elsewhere.\n\nWith --json, the report is printed as one JSON document on stdout instead of text (a preview run then prints no BibTeX preview)."
    )]
    Audit(crate::commands::audit::AuditArgs),

    #[command(
        about = "Mark citations as manually verified",
        long_about = "Marks one or more citation keys as manually verified (dider_audit = {MANUAL}), certifying un-indexable sources such as personal communications, archival records, or manuscripts."
    )]
    Verify {
        #[arg(required = true, num_args = 1.., help = "Citation keys to verify")]
        keys: Vec<String>,
        #[arg(short = 'f', long = "file", help = "Target bibliography file")]
        file: Option<String>,
        #[arg(long = "note", help = "Optional verification note")]
        note: Option<String>,
    },
}

pub async fn run(action: CleanAction) -> anyhow::Result<()> {
    match action {
        CleanAction::Lint(args) => crate::commands::lint::run(&args),
        CleanAction::Fix(args) => crate::commands::fix::run(args).await,
        CleanAction::Format(args) => crate::commands::format::run(args),
        CleanAction::Enrich(args) => crate::commands::enrich::run_enrich(args).await,
        CleanAction::Versions(args) => crate::commands::enrich::run_versions(args).await,
        CleanAction::Audit(args) => crate::commands::audit::run(args).await,
        CleanAction::Verify { keys, file, note } => {
            crate::commands::verify::run(&keys, file.as_deref(), note.as_deref())
        }
    }
}
