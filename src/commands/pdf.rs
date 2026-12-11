use crate::config::Config;
use crate::fetcher::Fetcher;
use crate::formatter;
use crate::importer::Importer;
use crate::key_generator::KeyGenerator;
use crate::matcher::Matcher;
use crate::models::BibEntry;
use crate::pdf_extractor;
use crate::resolvers::{Candidate, CandidateType, CrossrefResolver, DblpResolver};
use std::path::Path;

pub async fn run(
    pdf_file: &str,
    output: Option<&str>,
    no_enrich: bool,
    no_ai: bool,
    select: bool,
    single: bool,
) -> anyhow::Result<()> {
    let pdf_path = Path::new(pdf_file);
    anyhow::ensure!(pdf_path.exists(), "PDF paper file not found: {}", pdf_file);

    eprintln!("Extracting text from PDF: {}...", pdf_file);
    let extracted = pdf_extractor::extract_text(pdf_path, no_ai).await?;

    let mut version_entries = resolve_versions(&extracted, select, single).await?;
    anyhow::ensure!(
        !version_entries.is_empty(),
        "No matching publication versions found"
    );

    let file_path = if let Some(out_bib) = output {
        pdf_extractor::compute_relative_pdf_path(Path::new(out_bib), pdf_path)
    } else {
        pdf_file.to_string()
    };

    let config = Config::load();
    let multi = version_entries.len() > 1;

    for (cand_type, entry) in &mut version_entries {
        entry.fields.insert("file".to_string(), file_path.clone());
        let base_key = KeyGenerator::generate(entry);
        if multi && !cand_type.suffix().is_empty() {
            entry.key = format!("{}{}", base_key, cand_type.suffix());
        } else {
            entry.key = base_key;
        }

        if !no_enrich
            && config.auto_enrich
            && let Err(e) =
                crate::enricher::Enricher::auto_enrich_single_entry(entry, &config, !no_ai).await
        {
            eprintln!("[WARN] Auto-enrichment failed for [{}]: {e:#}", entry.key);
        }
    }

    output_versions(&version_entries, output)?;
    Ok(())
}

fn output_versions(
    version_entries: &[(CandidateType, BibEntry)],
    output: Option<&str>,
) -> anyhow::Result<()> {
    if let Some(out_bib) = output {
        output_versions_to_file(version_entries, out_bib)
    } else {
        output_versions_to_stdout(version_entries);
        Ok(())
    }
}

fn output_versions_to_stdout(version_entries: &[(CandidateType, BibEntry)]) {
    let multi = version_entries.len() > 1;
    for (cand_type, entry) in version_entries {
        if multi {
            let venue = entry
                .fields
                .get("journal")
                .or_else(|| entry.fields.get("booktitle"))
                .cloned()
                .unwrap_or_else(|| cand_type.label().to_string());
            println!("\n% --- {} Version: {} ---", cand_type.label(), venue);
        }
        formatter::print_bibtex(&formatter::format_entry(entry));
    }
}

pub async fn extract_paper_single_entry(
    pdf_path: &Path,
    no_ai: bool,
    offline: bool,
) -> Option<BibEntry> {
    // Offline runs must not call Gemini Vision for scanned PDFs either.
    let extracted = pdf_extractor::extract_text(pdf_path, no_ai || offline)
        .await
        .ok()?;
    if offline {
        return build_offline_paper_entry(&extracted, pdf_path);
    }

    if let Ok(versions) = resolve_versions(&extracted, false, true).await
        && let Some((_, mut entry)) = versions.into_iter().next()
    {
        entry
            .fields
            .insert("file".to_string(), pdf_path.to_string_lossy().to_string());
        if entry.key.is_empty() {
            entry.key = KeyGenerator::generate(&entry);
        }
        return Some(entry);
    }

    build_offline_paper_entry(&extracted, pdf_path)
}

fn build_offline_paper_entry(
    extracted: &pdf_extractor::PdfExtractionResult,
    pdf_path: &Path,
) -> Option<BibEntry> {
    let (t, a) = determine_title_and_author(None, extracted);
    let title = t?;
    let mut entry = BibEntry::new("paper", "article");
    entry.fields.insert("title".to_string(), title);
    if let Some(author) = a {
        entry.fields.insert("author".to_string(), author);
    }
    let doi = extracted
        .ai_metadata
        .as_ref()
        .and_then(|m| m.doi.clone())
        .or_else(|| pdf_extractor::extract_doi(&extracted.text));
    if let Some(d) = doi {
        entry.fields.insert("doi".to_string(), d);
    }
    let arxiv = extracted
        .ai_metadata
        .as_ref()
        .and_then(|m| m.arxiv_id.clone())
        .or_else(|| pdf_extractor::extract_arxiv_id(&extracted.text));
    if let Some(a) = arxiv {
        entry.fields.insert("eprint".to_string(), a);
        entry
            .fields
            .insert("archiveprefix".to_string(), "arXiv".to_string());
    }
    entry
        .fields
        .insert("file".to_string(), pdf_path.to_string_lossy().to_string());
    entry.key = KeyGenerator::generate(&entry);
    Some(entry)
}

fn determine_title_and_author(
    initial_entry: Option<&BibEntry>,
    extracted: &pdf_extractor::PdfExtractionResult,
) -> (Option<String>, Option<String>) {
    let (mut title_opt, mut author_opt) = if let Some(e) = initial_entry {
        (
            e.fields.get("title").cloned(),
            e.fields.get("author").cloned(),
        )
    } else {
        (None, None)
    };

    if title_opt.is_none() {
        if let Some(m) = &extracted.ai_metadata
            && m.title.is_some()
        {
            title_opt = m.title.clone();
            if author_opt.is_none() {
                author_opt = m.authors.first().cloned();
            }
        } else {
            let (t, a) = pdf_extractor::extract_title_and_author(&extracted.text);
            title_opt = t;
            if author_opt.is_none() {
                author_opt = a;
            }
        }
    }

    (title_opt, author_opt)
}

async fn query_candidates_for_title(
    title: &str,
    author_opt: Option<&str>,
) -> anyhow::Result<Vec<Candidate>> {
    eprintln!("Searching academic databases for title: \"{}\"...", title);
    let client = Fetcher::build_resilient_client()?;
    let mut candidates = CrossrefResolver::resolve_by_query(&client, title, author_opt).await;

    let mut query_entry = BibEntry::new("search", "article");
    query_entry
        .fields
        .insert("title".to_string(), title.to_string());
    if let Some(a) = author_opt {
        query_entry
            .fields
            .insert("author".to_string(), a.to_string());
    }
    candidates.extend(DblpResolver::resolve(&client, &query_entry).await);
    Ok(candidates)
}

async fn resolve_versions(
    extracted: &pdf_extractor::PdfExtractionResult,
    select: bool,
    single: bool,
) -> anyhow::Result<Vec<(CandidateType, BibEntry)>> {
    let (initial_entry, initial_type) = resolve_initial_identifier(extracted).await?;
    let (title_opt, author_opt) = determine_title_and_author(initial_entry.as_ref(), extracted);

    let title = match title_opt {
        Some(t) => t,
        None => {
            if let Some(e) = initial_entry {
                return Ok(vec![(initial_type.unwrap_or(CandidateType::Other), e)]);
            }
            anyhow::bail!("Could not extract title or identifier from PDF");
        }
    };

    let candidates = query_candidates_for_title(&title, author_opt.as_deref()).await?;

    let matching = filter_and_score_candidates(&candidates, &title);
    if matching.is_empty() {
        if let Some(e) = initial_entry {
            return Ok(vec![(initial_type.unwrap_or(CandidateType::Other), e)]);
        }
        anyhow::bail!(
            "No academic records found with similarity >= 0.88 for title: {}",
            title
        );
    }

    if select && matching.len() > 1 {
        let chosen = select_version_interactive(&matching);
        let entry = build_entry_from_candidate(chosen.clone()).await?;
        return Ok(vec![(chosen.candidate_type(), entry)]);
    }

    if single && let Some(best) = select_best_candidate(&matching) {
        let entry = build_entry_from_candidate(best.clone()).await?;
        return Ok(vec![(best.candidate_type(), entry)]);
    }

    collect_version_entries(matching, initial_entry, initial_type).await
}

async fn resolve_initial_identifier(
    extracted: &pdf_extractor::PdfExtractionResult,
) -> anyhow::Result<(Option<BibEntry>, Option<CandidateType>)> {
    if let Some(meta) = &extracted.ai_metadata {
        if let Some(doi) = &meta.doi
            && let Some(e) = Importer::import_entry(doi).await?
        {
            let t = classify_entry(&e);
            return Ok((Some(e), Some(t)));
        }
        if let Some(arxiv) = &meta.arxiv_id
            && let Some(e) = Importer::import_entry(arxiv).await?
        {
            return Ok((Some(e), Some(CandidateType::Arxiv)));
        }
    }

    if let Some(doi) = pdf_extractor::extract_doi(&extracted.text) {
        eprintln!("Detected DOI: {}", doi);
        if let Some(e) = Importer::import_entry(&doi).await? {
            let t = classify_entry(&e);
            return Ok((Some(e), Some(t)));
        }
    }

    if let Some(arxiv) = pdf_extractor::extract_arxiv_id(&extracted.text) {
        eprintln!("Detected arXiv ID: {}", arxiv);
        if let Some(e) = Importer::import_entry(&arxiv).await? {
            return Ok((Some(e), Some(CandidateType::Arxiv)));
        }
    }

    Ok((None, None))
}

fn classify_entry(entry: &BibEntry) -> CandidateType {
    let et = entry.entry_type.to_lowercase();
    if entry.fields.get("archiveprefix").map(|s| s.as_str()) == Some("arXiv")
        || entry.fields.contains_key("eprint")
        || entry.fields.get("journal").map(|s| s.as_str()) == Some("CoRR")
    {
        CandidateType::Arxiv
    } else if et == "inbook" || et == "incollection" || et == "book" {
        CandidateType::Book
    } else if et == "inproceedings" || et == "conference" || entry.fields.contains_key("booktitle")
    {
        CandidateType::Conference
    } else if et == "article" || entry.fields.contains_key("journal") {
        CandidateType::Journal
    } else {
        CandidateType::Other
    }
}

async fn collect_version_entries(
    matching: Vec<Candidate>,
    initial_entry: Option<BibEntry>,
    initial_type: Option<CandidateType>,
) -> anyhow::Result<Vec<(CandidateType, BibEntry)>> {
    let mut journal_cand: Option<Candidate> = None;
    let mut conf_cand: Option<Candidate> = None;
    let mut book_cand: Option<Candidate> = None;
    let mut arxiv_cand: Option<Candidate> = None;

    for cand in matching {
        match cand.candidate_type() {
            CandidateType::Journal => {
                if journal_cand
                    .as_ref()
                    .is_none_or(|c| cand_quality(&cand) > cand_quality(c))
                {
                    journal_cand = Some(cand);
                }
            }
            CandidateType::Conference => {
                if conf_cand
                    .as_ref()
                    .is_none_or(|c| cand_quality(&cand) > cand_quality(c))
                {
                    conf_cand = Some(cand);
                }
            }
            CandidateType::Book => {
                if book_cand
                    .as_ref()
                    .is_none_or(|c| cand_quality(&cand) > cand_quality(c))
                {
                    book_cand = Some(cand);
                }
            }
            CandidateType::Arxiv => {
                if arxiv_cand
                    .as_ref()
                    .is_none_or(|c| cand_quality(&cand) > cand_quality(c))
                {
                    arxiv_cand = Some(cand);
                }
            }
            CandidateType::Other => {}
        }
    }

    let mut results = Vec::new();
    let targets = [
        (CandidateType::Journal, journal_cand),
        (CandidateType::Conference, conf_cand),
        (CandidateType::Book, book_cand),
        (CandidateType::Arxiv, arxiv_cand),
    ];

    for (vtype, cand_opt) in targets {
        if let Some(cand) = cand_opt {
            if initial_type == Some(vtype)
                && let Some(entry) = &initial_entry
            {
                results.push((vtype, entry.clone()));
            } else if let Ok(entry) = build_entry_from_candidate(cand).await {
                results.push((vtype, entry));
            }
        } else if initial_type == Some(vtype)
            && let Some(entry) = &initial_entry
        {
            results.push((vtype, entry.clone()));
        }
    }

    if results.is_empty()
        && let Some(e) = initial_entry
    {
        results.push((initial_type.unwrap_or(CandidateType::Other), e));
    }

    Ok(results)
}

fn cand_quality(c: &Candidate) -> usize {
    let mut score = 0;
    if c.doi.is_some() {
        score += 5;
    }
    if c.pages.is_some() {
        score += 2;
    }
    if c.volume.is_some() {
        score += 1;
    }
    if !c.authors.is_empty() {
        score += 2;
    }
    score
}

fn filter_and_score_candidates(candidates: &[Candidate], title: &str) -> Vec<Candidate> {
    let mut matching = Vec::new();
    let norm_title = Matcher::normalize_text(title);
    for c in candidates {
        if let Some(cand_title) = &c.title {
            let sim = Matcher::score_similarity(cand_title, title);
            let norm_cand = Matcher::normalize_text(cand_title);
            let lev = strsim::normalized_levenshtein(&norm_cand, &norm_title);
            if sim >= 0.88 && lev >= 0.70 {
                matching.push(c.clone());
            }
        }
    }
    matching
}

pub fn select_best_candidate(candidates: &[Candidate]) -> Option<Candidate> {
    candidates.iter().max_by_key(|c| cand_quality(c)).cloned()
}

fn select_version_interactive(candidates: &[Candidate]) -> Candidate {
    eprintln!("Found {} matching publication versions:", candidates.len());
    for (i, cand) in candidates.iter().enumerate() {
        let label = cand.candidate_type().label();
        let venue = cand
            .journal
            .as_deref()
            .or(cand.booktitle.as_deref())
            .unwrap_or("Unknown venue");
        let year = cand.year.as_deref().unwrap_or("n.d.");
        let doi = cand.doi.as_deref().unwrap_or("none");
        eprintln!(
            "  [{}] ({}) {} ({}), DOI: {}",
            i + 1,
            label,
            venue,
            year,
            doi
        );
    }
    eprint!("Select version [1]: ");
    use std::io::Write;
    let _ = std::io::stderr().flush();

    let mut input = String::new();
    if std::io::stdin().read_line(&mut input).is_ok() {
        let trimmed = input.trim();
        if let Ok(idx) = trimmed.parse::<usize>()
            && idx >= 1
            && idx <= candidates.len()
        {
            return candidates[idx - 1].clone();
        }
    }
    candidates[0].clone()
}

async fn build_entry_from_candidate(candidate: Candidate) -> anyhow::Result<BibEntry> {
    if candidate.is_arxiv()
        && let Some(ref arxiv_id) = candidate.extract_arxiv_id()
        && let Ok(Some(e)) = Importer::import_entry(arxiv_id).await
    {
        return Ok(e);
    }

    if let Some(doi) = &candidate.doi
        && let Ok(Some(e)) = Fetcher::fetch_doi(doi).await
    {
        return Ok(e);
    }

    if let Some(url) = &candidate.url
        && url.contains("dblp.org/rec/")
    {
        let client = Fetcher::build_resilient_client()?;
        if let Ok(Some(e)) = Fetcher::fetch_dblp_url(&client, url).await {
            return Ok(e);
        }
    }

    let mut entry = candidate.synthesize_entry();
    if entry.key.is_empty() || entry.key == "temp" {
        entry.key = "temp_key".to_string();
    }
    Ok(entry)
}

fn output_versions_to_file(
    version_entries: &[(CandidateType, BibEntry)],
    out_bib: &str,
) -> anyhow::Result<()> {
    let raw_target = Path::new(out_bib);
    if let Some(parent) = raw_target.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    let target = crate::fs_utils::resolved_write_target(raw_target)
        .unwrap_or_else(|_| raw_target.to_path_buf());
    let _lock = crate::fs_utils::lock_file_exclusive(&target)?;

    let mut content = if target.exists() {
        std::fs::read_to_string(&target)?
    } else {
        String::new()
    };

    let existing_db = if !content.trim().is_empty() {
        crate::parser::parse_bib(&content).unwrap_or_else(|e| {
            eprintln!(
                "[WARN] Could not parse {} ({e:#}); appending without duplicate checks",
                crate::fs_utils::format_display_path(out_bib)
            );
            crate::models::BibDatabase::new()
        })
    } else {
        crate::models::BibDatabase::new()
    };

    let index = crate::merger::MergeIndex::build(&existing_db);
    let mut added = Vec::new();
    let mut seen_keys = std::collections::HashSet::new();
    let mut seen_dois = std::collections::HashSet::new();

    for (cand_type, entry) in version_entries {
        let doi_opt = entry
            .fields
            .get("doi")
            .map(|d| Matcher::clean_doi(d))
            .filter(|d| !d.is_empty());
        let is_dup_doi = doi_opt
            .as_ref()
            .is_some_and(|d| !seen_dois.insert(d.clone()));

        if let Some(dup_key) = existing_duplicate(&index, &existing_db, *cand_type, entry) {
            eprintln!(
                "Entry [{}] already exists in {} (matches duplicate key/DOI [{}]). Skipping.",
                entry.key,
                crate::fs_utils::format_display_path(out_bib),
                dup_key
            );
        } else if !seen_keys.insert(entry.key.clone()) || is_dup_doi {
            eprintln!("Entry [{}] already exists in batch. Skipping.", entry.key);
        } else {
            added.push((*cand_type, entry));
        }
    }

    if !added.is_empty() {
        write_added_versions_to_target(&target, out_bib, &mut content, &added)?;
    }

    Ok(())
}

/// Key of an existing entry that duplicates `entry`. Key and DOI matches
/// always count; a title-only match counts only for the same manifestation,
/// because every version of a paper shares its title (an existing arXiv entry
/// must not block appending the journal version).
fn existing_duplicate<'a>(
    index: &'a crate::merger::MergeIndex,
    existing_db: &crate::models::BibDatabase,
    cand_type: CandidateType,
    entry: &BibEntry,
) -> Option<&'a str> {
    let matched = index.find_match(entry)?;
    let Some(existing) = existing_db.get(matched) else {
        return Some(matched);
    };
    let clean = |e: &BibEntry| e.fields.get("doi").map(|d| Matcher::clean_doi(d));
    let same_doi = clean(entry).is_some_and(|d| !d.is_empty() && clean(existing) == Some(d));
    let same_kind = cand_type == CandidateType::Other || classify_entry(existing) == cand_type;
    (matched == entry.key || same_doi || same_kind).then_some(matched)
}

fn write_added_versions_to_target(
    target: &Path,
    out_bib: &str,
    content: &mut String,
    added: &[(CandidateType, &BibEntry)],
) -> anyhow::Result<()> {
    for (_, entry) in added {
        let formatted = formatter::format_entry(entry);
        if !content.is_empty() && !content.ends_with('\n') {
            content.push('\n');
        }
        content.push_str(&formatted);
        content.push('\n');
        eprintln!(
            "Added [{}] to {}",
            entry.key,
            crate::fs_utils::format_display_path(out_bib)
        );
    }
    crate::fs_utils::backup_before_rewrite(target, content.as_bytes())?;
    crate::fs_utils::replace_atomically(target, content.as_bytes())?;

    eprintln!(
        "\nAdded {} publication version(s) to {}:",
        added.len(),
        crate::fs_utils::format_display_path(out_bib)
    );
    for (cand_type, entry) in added {
        let venue = entry
            .fields
            .get("journal")
            .or_else(|| entry.fields.get("booktitle"))
            .cloned()
            .unwrap_or_else(|| cand_type.label().to_string());
        eprintln!("  • [{}] ({}: {})", entry.key, cand_type.label(), venue);
    }
    Ok(())
}

#[allow(dead_code)]
pub fn append_to_output(entry: &BibEntry, target_path: &str) -> anyhow::Result<()> {
    output_versions_to_file(&[(CandidateType::Other, entry.clone())], target_path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_candidate_classification_and_ranking() {
        let journal_cand = Candidate {
            journal: Some("Journal of the ACM".to_string()),
            title: Some("Title 1".to_string()),
            ..Default::default()
        };

        let conf_cand = Candidate {
            booktitle: Some("STOC '24".to_string()),
            title: Some("Title 1".to_string()),
            ..Default::default()
        };

        let arxiv_cand = Candidate {
            url: Some("https://arxiv.org/abs/2104.12345".to_string()),
            title: Some("Title 1".to_string()),
            ..Default::default()
        };

        let book_cand = Candidate {
            booktitle: Some("A Journey Through Discrete Mathematics".to_string()),
            entry_type: Some("book-chapter".to_string()),
            title: Some("Title 1".to_string()),
            ..Default::default()
        };

        assert_eq!(journal_cand.candidate_type(), CandidateType::Journal);
        assert_eq!(conf_cand.candidate_type(), CandidateType::Conference);
        assert_eq!(book_cand.candidate_type(), CandidateType::Book);
        assert_eq!(arxiv_cand.candidate_type(), CandidateType::Arxiv);

        let best =
            select_best_candidate(&[arxiv_cand.clone(), conf_cand.clone(), journal_cand.clone()])
                .expect("expected best candidate");
        assert_eq!(best.journal.as_deref(), Some("Journal of the ACM"));
    }

    #[test]
    fn test_select_best_candidate_empty_returns_none() {
        assert!(select_best_candidate(&[]).is_none());
    }

    #[test]
    fn test_filter_and_score_candidates() {
        let c1 = Candidate {
            title: Some("Attention Is All You Need".to_string()),
            ..Default::default()
        };

        let c2 = Candidate {
            title: Some("Completely Unrelated Paper".to_string()),
            ..Default::default()
        };

        let matched = filter_and_score_candidates(&[c1, c2], "Attention Is All You Need");
        assert_eq!(matched.len(), 1);
        assert_eq!(
            matched[0].title.as_deref(),
            Some("Attention Is All You Need")
        );
    }

    #[test]
    fn test_append_to_output_and_duplicate_handling() {
        let temp_dir = tempfile::tempdir().unwrap();
        let target_bib = temp_dir.path().join("sub/references.bib");
        let target_str = target_bib.to_string_lossy().to_string();

        let mut entry = BibEntry::new("Vaswani2017", "inproceedings");
        entry
            .fields
            .insert("title".to_string(), "Attention Is All You Need".to_string());
        entry
            .fields
            .insert("file".to_string(), "papers/vaswani.pdf".to_string());

        assert!(!target_bib.exists());
        append_to_output(&entry, &target_str).unwrap();
        assert!(target_bib.exists());

        let content = std::fs::read_to_string(&target_bib).unwrap();
        assert!(content.contains("@inproceedings{Vaswani2017"));
        assert!(content.contains("file"));
        assert!(content.contains("papers/vaswani.pdf"));

        append_to_output(&entry, &target_str).unwrap();
        let content2 = std::fs::read_to_string(&target_bib).unwrap();
        assert_eq!(content, content2);
    }

    #[test]
    fn test_output_appends_other_versions_despite_shared_title() {
        let temp = tempfile::tempdir().unwrap();
        let out = temp.path().join("refs.bib");
        let original = "@string{focs = {Proc. FOCS}}\n@article{Doe-Graphs-2020-arxiv,\n  title = {Graphs Are Fun},\n  journal = {CoRR},\n  eprint = {2001.00001},\n  archiveprefix = {arXiv}\n}\n";
        std::fs::write(&out, original).unwrap();

        let mut journal = BibEntry::new("Doe-Graphs-2021-journal", "article");
        journal
            .fields
            .insert("title".to_string(), "Graphs Are Fun".to_string());
        journal
            .fields
            .insert("journal".to_string(), "J. Graph Theory".to_string());
        let mut arxiv_dup = BibEntry::new("Doe-Graphs-2020-arxiv2", "article");
        arxiv_dup
            .fields
            .insert("title".to_string(), "Graphs Are Fun".to_string());
        arxiv_dup
            .fields
            .insert("journal".to_string(), "CoRR".to_string());
        arxiv_dup
            .fields
            .insert("eprint".to_string(), "2001.00001".to_string());

        let versions = vec![
            (CandidateType::Journal, journal),
            (CandidateType::Arxiv, arxiv_dup),
        ];
        output_versions(&versions, Some(out.to_str().unwrap())).unwrap();

        let content = std::fs::read_to_string(&out).unwrap();
        assert!(content.starts_with(original), "existing text must be kept");
        assert!(
            content.contains("Doe-Graphs-2021-journal"),
            "journal version must not be blocked by the arXiv entry's title: {content}"
        );
        assert!(
            !content.contains("Doe-Graphs-2020-arxiv2"),
            "a second arXiv version with the same title is a duplicate"
        );
    }

    #[tokio::test]
    async fn test_pdf_run_rejects_non_pdf_input() {
        let temp = tempfile::tempdir().unwrap();
        let fake = temp.path().join("landing.pdf");
        std::fs::write(&fake, b"<html>not a pdf</html>").unwrap();
        let out = temp.path().join("out.bib");
        let err = run(
            fake.to_str().unwrap(),
            Some(out.to_str().unwrap()),
            true,
            true,
            false,
            false,
        )
        .await
        .unwrap_err();
        assert!(err.to_string().contains("not a PDF"), "{err}");
        assert!(!out.exists(), "nothing may be written for a non-PDF input");
    }

    #[tokio::test]
    async fn test_pdf_run_missing_file_fails() {
        let res = run(
            "nonexistent_path/missing.pdf",
            None,
            false,
            false,
            false,
            false,
        )
        .await;
        assert!(res.is_err());
        assert!(
            res.unwrap_err()
                .to_string()
                .contains("PDF paper file not found")
        );
    }

    #[tokio::test]
    async fn test_build_entry_from_candidate_fields() {
        let cand = Candidate {
            title: Some("Deep Residual Learning".to_string()),
            authors: vec!["Kaiming He".to_string(), "Xiangyu Zhang".to_string()],
            year: Some("2016".to_string()),
            booktitle: Some("CVPR".to_string()),
            ..Default::default()
        };

        let entry = build_entry_from_candidate(cand).await.unwrap();
        assert_eq!(entry.entry_type, "inproceedings");
        assert_eq!(
            entry.fields.get("title").map(|s| s.as_str()),
            Some("Deep Residual Learning")
        );
        assert_eq!(
            entry.fields.get("author").map(|s| s.as_str()),
            Some("Kaiming He and Xiangyu Zhang")
        );
        assert_eq!(entry.fields.get("year").map(|s| s.as_str()), Some("2016"));
        assert_eq!(
            entry.fields.get("booktitle").map(|s| s.as_str()),
            Some("CVPR")
        );
    }

    #[test]
    fn test_candidate_version_classification_and_suffixes() {
        let cand_conf = Candidate {
            booktitle: Some("NeurIPS".to_string()),
            ..Default::default()
        };
        assert_eq!(cand_conf.candidate_type(), CandidateType::Conference);
        assert_eq!(cand_conf.candidate_type().suffix(), "-conf");

        let cand_journal = Candidate {
            journal: Some("Journal of Machine Learning Research".to_string()),
            ..Default::default()
        };
        assert_eq!(cand_journal.candidate_type(), CandidateType::Journal);
        assert_eq!(cand_journal.candidate_type().suffix(), "-journal");

        let cand_arxiv = Candidate {
            journal: Some("CoRR".to_string()),
            url: Some("https://arxiv.org/abs/1706.03762".to_string()),
            ..Default::default()
        };
        assert_eq!(cand_arxiv.candidate_type(), CandidateType::Arxiv);
        assert_eq!(cand_arxiv.candidate_type().suffix(), "-arxiv");

        let cand_book = Candidate {
            booktitle: Some("A Journey Through Discrete Mathematics".to_string()),
            entry_type: Some("book-chapter".to_string()),
            ..Default::default()
        };
        assert_eq!(cand_book.candidate_type(), CandidateType::Book);
        assert_eq!(cand_book.candidate_type().suffix(), "-book");
        assert_eq!(cand_book.candidate_type().label(), "Book Chapter");
    }

    #[test]
    fn test_output_versions_batch_deduplication() {
        let temp = tempfile::tempdir().unwrap();
        let out_file = temp.path().join("versions.bib");
        let out_path = out_file.to_str().unwrap();

        let mut e1 = BibEntry::new("res-net-conf", "inproceedings");
        e1.fields.insert(
            "title".to_string(),
            "Deep Residual Learning for Image Recognition".to_string(),
        );
        e1.fields
            .insert("booktitle".to_string(), "CVPR".to_string());

        let mut e2 = BibEntry::new("res-net-arxiv", "article");
        e2.fields.insert(
            "title".to_string(),
            "Deep Residual Learning for Image Recognition (Preprint)".to_string(),
        );
        e2.fields.insert("journal".to_string(), "CoRR".to_string());

        let mut e1_dup = BibEntry::new("res-net-conf", "inproceedings");
        e1_dup.fields.insert(
            "title".to_string(),
            "Deep Residual Learning for Image Recognition".to_string(),
        );
        e1_dup
            .fields
            .insert("booktitle".to_string(), "CVPR".to_string());

        let versions = vec![
            (CandidateType::Conference, e1),
            (CandidateType::Arxiv, e2),
            (CandidateType::Conference, e1_dup),
        ];

        let res = output_versions(&versions, Some(out_path));
        assert!(res.is_ok());

        let content = std::fs::read_to_string(&out_file).unwrap();
        assert!(content.contains("res-net-conf"));
        assert!(content.contains("res-net-arxiv"));
        // Duplicate res-net-conf in batch should only appear once
        assert_eq!(content.matches("@inproceedings{res-net-conf,").count(), 1);

        let res2 = output_versions(&versions, Some(out_path));
        assert!(res2.is_ok());
        let content2 = std::fs::read_to_string(&out_file).unwrap();
        assert_eq!(content, content2);
    }
}
