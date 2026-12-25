use crate::config::Config;
use crate::enricher::{EnrichOptions, Enricher};
use crate::formatter;
use crate::shortcut_registry::ShortcutRegistry;
use clap::Args;
use std::path::Path;

#[derive(Args, Debug, Clone)]
pub struct EnrichArgs {
    #[arg(help = "Path to .bib file to enrich")]
    pub file: String,
    #[arg(
        short = 'i',
        long = "in-place",
        conflicts_with = "output",
        help = "Overwrite the input file in place"
    )]
    pub in_place: bool,
    #[arg(short = 'o', long = "output", help = "Write output to specified file")]
    pub output: Option<String>,
    #[arg(long = "no-backup", help = "Skip creating .bak file")]
    pub no_backup: bool,
    #[arg(
        short = 't',
        long,
        default_value_t = 5,
        help = "Number of worker threads",
        long_help = "Number of entries enriched at the same time. Within each entry the Tier 1 APIs are always queried concurrently."
    )]
    pub threads: usize,
    #[arg(
        long = "providers",
        help = "Comma-separated API providers (dblp,...)",
        long_help = "Comma-separated list of API providers (dblp,crossref,arxiv,openalex,semanticscholar)"
    )]
    pub providers: Option<String>,
    #[arg(long, help = "Overwrite non-empty fields")]
    pub overwrite: bool,
    #[arg(
        long,
        default_value_t = 0.82,
        help = "Minimum title similarity (0.0 - 1.0)"
    )]
    pub min_score: f64,
    #[arg(
        long,
        help = "Active tiers to run (e.g. '1', '1,2')",
        long_help = "Active tiers to run (e.g. '1', '1,2', or '1,2,3'). Tier 1 = academic APIs, 2 = web search, 3 = Gemini AI; omitting a tier disables it. Without --tiers, tier 1 always runs and tiers 2 and 3 follow the enable_web_search and enable_ai configuration keys."
    )]
    pub tiers: Option<String>,
    #[arg(long = "force-enrich", help = "Re-enrich already stamped entries")]
    pub force_enrich: bool,
}

#[derive(Args, Debug, Clone)]
pub struct VersionsArgs {
    #[arg(help = "Path to .bib file to scan for versions")]
    pub file: String,
    #[arg(
        short = 'i',
        long = "in-place",
        conflicts_with = "output",
        help = "Append companion versions in place"
    )]
    pub in_place: bool,
    #[arg(
        short = 'o',
        long = "output",
        help = "Append companion versions to file"
    )]
    pub output: Option<String>,
    #[arg(long = "no-backup", help = "Skip creating .bak file")]
    pub no_backup: bool,
    #[arg(long = "no-enrich", help = "Skip auto-enrichment on write")]
    pub no_enrich: bool,
}

pub async fn run_enrich(args: EnrichArgs) -> anyhow::Result<()> {
    let destination = OutputMode::from_flags(args.in_place, args.output);
    run_metadata_pipeline(MetadataPipelineArgs {
        file: &args.file,
        destination,
        no_backup: args.no_backup,
        threads: args.threads,
        sources: args.providers,
        overwrite: args.overwrite,
        min_score: args.min_score,
        tiers: args.tiers,
        force_enrich: args.force_enrich,
    })
    .await
}

pub async fn run_versions(args: VersionsArgs) -> anyhow::Result<()> {
    let destination = OutputMode::from_flags(args.in_place, args.output);
    handle_versions(args.file, destination, args.no_backup, args.no_enrich).await
}

/// Where an enrich subcommand sends its result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OutputMode {
    Stdout,
    InPlace,
    File(String),
}

impl OutputMode {
    pub fn from_flags(in_place: bool, output: Option<String>) -> Self {
        if in_place {
            OutputMode::InPlace
        } else if let Some(path) = output {
            OutputMode::File(path)
        } else {
            OutputMode::Stdout
        }
    }

    fn writes_input_file(&self) -> bool {
        matches!(self, OutputMode::InPlace)
    }
}

/// Parses `--tiers` ("1", "1,2", "1, 3") into the set of enabled tiers.
/// Unknown tokens are an error rather than being silently ignored.
pub(crate) fn parse_tiers(spec: &str) -> anyhow::Result<std::collections::HashSet<u8>> {
    let mut tiers = std::collections::HashSet::new();
    for token in spec.split(',') {
        let token = token.trim();
        if token.is_empty() {
            continue;
        }
        match token.parse::<u8>() {
            Ok(t @ 1..=3) => {
                tiers.insert(t);
            }
            _ => anyhow::bail!("unknown tier '{token}' in --tiers (expected 1, 2, or 3)"),
        }
    }
    anyhow::ensure!(
        !tiers.is_empty(),
        "--tiers must name at least one tier (1, 2, or 3)"
    );
    Ok(tiers)
}

/// Arguments of the `clean enrich` pipeline.
pub struct MetadataPipelineArgs<'a> {
    pub file: &'a str,
    pub destination: OutputMode,
    pub no_backup: bool,
    pub threads: usize,
    pub sources: Option<String>,
    pub overwrite: bool,
    pub min_score: f64,
    pub tiers: Option<String>,
    pub force_enrich: bool,
}

pub async fn run_metadata_pipeline(args: MetadataPipelineArgs<'_>) -> anyhow::Result<()> {
    let MetadataPipelineArgs {
        file,
        destination,
        no_backup,
        threads,
        sources,
        overwrite,
        min_score,
        tiers,
        force_enrich,
    } = args;
    let raw_path = Path::new(file);
    if !raw_path.exists() {
        anyhow::bail!("file not found: {}", file);
    }
    let path = crate::fs_utils::resolved_write_target(raw_path)?;

    let _lock = if destination.writes_input_file() {
        Some(crate::fs_utils::lock_file_exclusive(&path)?)
    } else {
        None
    };

    let bib = crate::parser::load_bib_file(&path)
        .map_err(|e| anyhow::anyhow!("Failed to parse bib file: {:#}", e))?;

    let shortcuts = ShortcutRegistry::load(None);
    let mut ws = Config::web_search_enabled();
    let mut ai_enabled = Config::ai_enabled();
    let mut tier1_enabled = true;

    if let Some(t) = tiers {
        let active = parse_tiers(&t)?;
        tier1_enabled = active.contains(&1);
        ws = active.contains(&2);
        ai_enabled = active.contains(&3) && !crate::config::is_nocfg();
    }

    let src_list = if tier1_enabled {
        sources
            .unwrap_or_else(|| "dblp,crossref,arxiv,openalex,semanticscholar".to_string())
            .split(',')
            .map(|s| s.trim().to_string())
            .collect()
    } else {
        Vec::new()
    };

    eprintln!(
        "Enriching {}...",
        crate::fs_utils::format_display_path(file)
    );
    let enriched_bib = Enricher::enrich(
        bib,
        &shortcuts,
        src_list,
        threads,
        EnrichOptions {
            overwrite,
            min_score,
            web_search: ws,
            ai: ai_enabled,
            force_enrich,
        },
    )
    .await?;

    let formatted = formatter::format_bibliography(&enriched_bib);
    emit_enriched_output(file, &path, &formatted, &destination, no_backup)
}

fn emit_enriched_output(
    file: &str,
    path: &Path,
    formatted: &str,
    destination: &OutputMode,
    no_backup: bool,
) -> anyhow::Result<()> {
    match destination {
        OutputMode::InPlace => {
            if !no_backup {
                crate::fs_utils::backup_before_rewrite(path, formatted.as_bytes())?;
            }
            crate::fs_utils::replace_atomically(path, formatted.as_bytes())?;
            eprintln!(
                "Saved enriched bibliography in place to {}.",
                crate::fs_utils::format_display_path(file)
            );
        }
        OutputMode::File(out_file) => {
            let out_target = crate::fs_utils::prepare_output_target(Path::new(out_file))?;
            if !no_backup {
                crate::fs_utils::backup_before_rewrite(&out_target, formatted.as_bytes())?;
            }
            crate::fs_utils::replace_atomically(&out_target, formatted.as_bytes())?;
            eprintln!(
                "Saved enriched bibliography to {}.",
                crate::fs_utils::format_display_path(out_file)
            );
        }
        OutputMode::Stdout => formatter::print_bibtex(formatted),
    }
    Ok(())
}

async fn handle_versions(
    file: String,
    destination: OutputMode,
    no_backup: bool,
    no_enrich: bool,
) -> anyhow::Result<()> {
    let path = Path::new(&file);
    anyhow::ensure!(path.exists(), "File not found: {}", file);
    let resolved_path = crate::fs_utils::resolved_write_target(path)?;
    let content = std::fs::read_to_string(&resolved_path)?;
    let path_str = resolved_path.to_string_lossy();
    let bib = crate::parser::parse_bib_with_hint(&content, Some(&path_str))
        .map_err(|e| anyhow::anyhow!("Failed to parse bib file: {:#}", e))?;

    let total = bib.entries.len();
    let spinner = (total > 0)
        .then(|| {
            crate::Spinner::new_interactive(format!("Checking companion versions (0/{total})..."))
        })
        .flatten();
    if spinner.is_none() {
        // Progress goes to stderr so stdout carries only BibTeX.
        eprintln!("Scanning {total} entries for companion publication versions...");
    }
    let mut new_entries = Vec::new();
    let config = Config::load();
    let client = crate::fetcher::Fetcher::build_resilient_client()?;

    for (idx, entry) in bib.entries.iter().enumerate() {
        if let Some(sp) = spinner.as_ref() {
            sp.set_message(format!(
                "Checking companion versions ({}/{total})...",
                idx + 1
            ));
        }
        let companions = find_entry_companions(entry, &bib, &new_entries, &client).await;
        for mut comp in companions {
            if !no_enrich
                && config.auto_enrich
                && let Err(e) = crate::enricher::Enricher::auto_enrich_single_entry(
                    &mut comp,
                    &config,
                    Config::ai_enabled(),
                )
                .await
            {
                eprintln!("  [WARN] Auto-enrichment failed for [{}]: {e:#}", comp.key);
            }
            new_entries.push(comp);
        }
    }
    if let Some(mut sp) = spinner {
        sp.finish_and_clear();
    }

    save_or_print_versions(&new_entries, &resolved_path, &file, &destination, no_backup)
}

async fn find_entry_companions(
    entry: &crate::models::BibEntry,
    bib: &crate::models::BibDatabase,
    new_entries: &[crate::models::BibEntry],
    client: &reqwest::Client,
) -> Vec<crate::models::BibEntry> {
    let Some(title) = entry.fields.get("title") else {
        return Vec::new();
    };
    let author = entry.fields.get("author").map(|s| s.as_str());

    let mut candidates =
        crate::resolvers::CrossrefResolver::resolve_by_query(client, title, author).await;
    let mut query_entry = crate::models::BibEntry::new("search", "article");
    query_entry
        .fields
        .insert("title".to_string(), title.clone());
    if let Some(a) = author {
        query_entry
            .fields
            .insert("author".to_string(), a.to_string());
    }
    candidates.extend(crate::resolvers::DblpResolver::resolve(client, &query_entry).await);

    let current_type = classify_existing_entry(entry);
    let mut found = Vec::new();

    let norm_title = crate::matcher::Matcher::normalize_text(title);
    for cand in candidates {
        let cand_title_str = cand.title.as_deref().unwrap_or("");
        let sim = crate::matcher::Matcher::score_similarity(cand_title_str, title);
        let norm_cand = crate::matcher::Matcher::normalize_text(cand_title_str);
        let lev = strsim::normalized_levenshtein(&norm_cand, &norm_title);
        if sim < 0.88 || lev < 0.70 {
            continue;
        }
        let ctype = cand.candidate_type();
        if ctype == current_type || ctype == crate::resolvers::CandidateType::Other {
            continue;
        }
        let base_key = crate::key_generator::KeyGenerator::generate(entry);
        let companion_key = format!("{}{}", base_key, ctype.suffix());
        if companion_key_taken(&companion_key, bib, new_entries)
            || candidate_already_present(&cand, bib, new_entries)
        {
            continue;
        }
        if let Ok(companion) = build_companion_entry(cand, &companion_key).await {
            eprintln!(
                "  Found {} version for [{}]: [{}]",
                ctype.label(),
                entry.key,
                companion.key
            );
            found.push(companion);
        }
    }
    found
}

/// BibTeX keys compare case-insensitively.
fn companion_key_taken(
    key: &str,
    bib: &crate::models::BibDatabase,
    new_entries: &[crate::models::BibEntry],
) -> bool {
    bib.iter()
        .chain(new_entries)
        .any(|e| e.key.eq_ignore_ascii_case(key))
}

/// arXiv id without its version suffix, lowercased ("2101.00001v2" -> "2101.00001").
fn arxiv_base_id(id: &str) -> String {
    let id = id.trim().to_lowercase();
    let id = id.strip_prefix("arxiv:").unwrap_or(&id);
    match id.rfind('v') {
        Some(pos) if pos > 0 && id[pos + 1..].chars().all(|c| c.is_ascii_digit()) => {
            id[..pos].to_string()
        }
        _ => id.to_string(),
    }
}

/// True when the candidate's DOI or arXiv id already appears in the
/// bibliography or among companions found earlier in this run, so the
/// version is present under some other key and must not be duplicated.
fn candidate_already_present(
    cand: &crate::resolvers::Candidate,
    bib: &crate::models::BibDatabase,
    new_entries: &[crate::models::BibEntry],
) -> bool {
    let clean = crate::matcher::Matcher::clean_doi;
    let doi = cand.doi.as_deref().map(clean).filter(|d| !d.is_empty());
    let arxiv = cand
        .is_arxiv()
        .then(|| cand.extract_arxiv_id())
        .flatten()
        .map(|id| arxiv_base_id(&id));
    bib.iter().chain(new_entries).any(|e| {
        let same_doi = doi
            .as_ref()
            .is_some_and(|d| e.fields.get("doi").is_some_and(|x| clean(x) == *d));
        let same_arxiv = arxiv.as_ref().is_some_and(|a| {
            e.fields
                .get("eprint")
                .is_some_and(|x| arxiv_base_id(x) == *a)
        });
        same_doi || same_arxiv
    })
}

/// Appends `new_entries` to `target` under an exclusive lock, preserving the
/// existing bytes (macros, preambles, comments) and skipping entries whose
/// key is already present. With `backup`, the previous bytes go to the
/// undo backup first. Returns the number of entries appended.
fn append_companions_to_file(
    target: &Path,
    new_entries: &[crate::models::BibEntry],
    backup: bool,
) -> anyhow::Result<usize> {
    let _lock = crate::fs_utils::lock_file_exclusive(target)?;
    let mut content = if target.exists() {
        std::fs::read_to_string(target)?
    } else {
        String::new()
    };
    let mut keys: std::collections::HashSet<String> = match crate::parser::parse_bib(&content) {
        Ok(db) => db.iter().map(|e| e.key.to_lowercase()).collect(),
        Err(e) => {
            eprintln!(
                "  [WARN] Could not parse {} ({e:#}); appending without key checks",
                target.display()
            );
            std::collections::HashSet::new()
        }
    };
    let mut added = 0;
    for e in new_entries {
        if !keys.insert(e.key.to_lowercase()) {
            eprintln!(
                "  Skipping [{}]: key already in {}",
                e.key,
                target.display()
            );
            continue;
        }
        if !content.is_empty() && !content.ends_with('\n') {
            content.push('\n');
        }
        content.push_str(&formatter::format_entry(e));
        content.push('\n');
        added += 1;
    }
    if added > 0 {
        if backup {
            crate::fs_utils::backup_before_rewrite(target, content.as_bytes())?;
        }
        crate::fs_utils::replace_atomically(target, content.as_bytes())?;
    }
    Ok(added)
}

fn save_or_print_versions(
    new_entries: &[crate::models::BibEntry],
    resolved_path: &Path,
    file: &str,
    destination: &OutputMode,
    no_backup: bool,
) -> anyhow::Result<()> {
    if new_entries.is_empty() {
        eprintln!("No new companion publication versions found.");
        return Ok(());
    }
    eprintln!("\nFound {} companion version(s).", new_entries.len());
    match destination {
        OutputMode::InPlace => {
            let added = append_companions_to_file(resolved_path, new_entries, !no_backup)?;
            eprintln!("Appended {added} companion version(s) in place to {file}.");
        }
        OutputMode::File(out_path) => {
            let out_target = crate::fs_utils::prepare_output_target(Path::new(out_path))?;
            let added = append_companions_to_file(&out_target, new_entries, !no_backup)?;
            eprintln!("Appended {added} companion version(s) to {out_path}.");
        }
        OutputMode::Stdout => {
            for e in new_entries {
                formatter::print_bibtex(&formatter::format_entry(e));
            }
        }
    }
    Ok(())
}

fn classify_existing_entry(entry: &crate::models::BibEntry) -> crate::resolvers::CandidateType {
    let et = entry.entry_type.to_lowercase();
    if entry.fields.get("archiveprefix").map(|s| s.as_str()) == Some("arXiv")
        || entry.fields.contains_key("eprint")
        || entry.fields.get("journal").map(|s| s.as_str()) == Some("CoRR")
    {
        crate::resolvers::CandidateType::Arxiv
    } else if et == "inbook" || et == "incollection" || et == "book" {
        crate::resolvers::CandidateType::Book
    } else if et == "inproceedings" || et == "conference" || entry.fields.contains_key("booktitle")
    {
        crate::resolvers::CandidateType::Conference
    } else if et == "article" || entry.fields.contains_key("journal") {
        crate::resolvers::CandidateType::Journal
    } else {
        crate::resolvers::CandidateType::Other
    }
}

async fn build_companion_entry(
    cand: crate::resolvers::Candidate,
    key: &str,
) -> anyhow::Result<crate::models::BibEntry> {
    if cand.is_arxiv()
        && let Some(ref aid) = cand.extract_arxiv_id()
    {
        match crate::importer::Importer::import_entry(aid).await {
            Ok(Some(mut e)) => {
                e.key = key.to_string();
                return Ok(e);
            }
            Ok(None) => {}
            Err(e) => {
                eprintln!(
                    "  [WARN] Failed importing canonical arXiv entry {aid} for [{key}]: {e:#}"
                )
            }
        }
    }
    if let Some(doi) = &cand.doi {
        match crate::fetcher::Fetcher::fetch_doi(doi).await {
            Ok(Some(mut e)) => {
                e.key = key.to_string();
                return Ok(e);
            }
            Ok(None) => {}
            Err(e) => eprintln!("  [WARN] Failed fetching canonical DOI {doi} for [{key}]: {e:#}"),
        }
    }
    if let Some(url) = &cand.url
        && url.contains("dblp.org/rec/")
    {
        let client = crate::fetcher::Fetcher::build_resilient_client()?;
        match crate::fetcher::Fetcher::fetch_dblp_url(&client, url).await {
            Ok(Some(mut e)) => {
                e.key = key.to_string();
                return Ok(e);
            }
            Ok(None) => {}
            Err(e) => eprintln!("  [WARN] Failed fetching DBLP record {url} for [{key}]: {e:#}"),
        }
    }
    let mut entry = cand.synthesize_entry();
    entry.key = key.to_string();
    Ok(entry)
}

#[cfg(test)]
#[path = "enrich_tests.rs"]
mod tests;
