use super::refs::{CitationStatus, ResolvedCitation};
use crate::config::Config;
use crate::formatter;
use crate::models::{BibDatabase, BibEntry};
use crate::pdf_refs_parser;
use std::collections::HashSet;
use std::path::PathBuf;

pub fn apply_field_enrichment(target: &mut BibEntry, canonical: &BibEntry) -> bool {
    let mut changed = false;
    for (k, v) in &canonical.fields {
        if k != "keywords" && !target.fields.contains_key(k) {
            target.fields.insert(k.clone(), v.clone());
            changed = true;
        }
    }
    if let Some(kw) = target.fields.get_mut("keywords")
        && kw.contains("unverified")
    {
        let cleaned = kw
            .split(',')
            .map(|s| s.trim())
            .filter(|s| !s.eq_ignore_ascii_case("unverified"))
            .collect::<Vec<_>>()
            .join(", ");
        if cleaned.is_empty() {
            target.fields.remove("keywords");
        } else {
            *kw = cleaned;
        }
        changed = true;
    }
    if let Some(cn) = canonical.fields.get("dider_note")
        && target
            .fields
            .get("dider_note")
            .is_none_or(|n| n.starts_with("Unverified"))
    {
        target.fields.insert("dider_note".to_string(), cn.clone());
        changed = true;
    }
    if let Some(note) = target.fields.get("note")
        && note.contains("UNVERIFIED REFERENCE")
    {
        target.fields.remove("note");
        changed = true;
    }
    changed
}

pub enum SyncEntryOutcome {
    Added,
    Updated,
    Quarantined,
    Unchanged,
}

/// Network-related switches for syncing resolved citations into `main_bib`.
/// `offline` disables auto-enrichment entirely so no registry is contacted.
#[derive(Debug, Clone, Copy, Default)]
pub struct SyncOptions {
    pub no_enrich: bool,
    pub no_ai: bool,
    pub offline: bool,
}

pub async fn sync_single_entry_to_db(
    r: &ResolvedCitation,
    db: &mut BibDatabase,
    index: &mut crate::merger::MergeIndex,
    used_keys: &mut HashSet<String>,
    opts: SyncOptions,
    config: &Config,
) -> SyncEntryOutcome {
    let is_verified = matches!(
        &r.status,
        CitationStatus::VerifiedCanonical { entry: Some(_), .. }
    );

    if !is_verified {
        return SyncEntryOutcome::Quarantined;
    }

    let mut entry = r.entry.clone();
    if !opts.no_enrich && !opts.offline && config.auto_enrich {
        let _ =
            crate::enricher::Enricher::auto_enrich_single_entry(&mut entry, config, !opts.no_ai)
                .await;
    }

    if let Some(existing_key) = index.find_match(&entry) {
        let existing_key = existing_key.to_string();
        if let Some(target) = db.get_mut(&existing_key)
            && apply_field_enrichment(target, &entry)
        {
            return SyncEntryOutcome::Updated;
        }
        SyncEntryOutcome::Unchanged
    } else {
        entry.key = pdf_refs_parser::disambiguate_key(&entry.key, used_keys);
        used_keys.insert(entry.key.clone());
        index.add_entry(&entry);
        db.insert(entry);
        SyncEntryOutcome::Added
    }
}

pub async fn sync_to_main_bib(
    resolved: &[ResolvedCitation],
    opts: SyncOptions,
    config: &Config,
) -> anyhow::Result<()> {
    let global_main = Config::get("global_main_bib").unwrap_or_default();
    let main_bib_path = if !global_main.is_empty() {
        global_main
    } else {
        Config::get("main_bib").unwrap_or_default()
    };
    if main_bib_path.is_empty() {
        anyhow::bail!("main_bib is not configured. Run 'dider config set main <path>'");
    }

    let target_path = PathBuf::from(&main_bib_path);
    if let Some(parent) = target_path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }

    let _lock = crate::fs_utils::lock_file_exclusive(&target_path)?;
    let mut db = if target_path.exists() {
        let content = std::fs::read_to_string(&target_path)?;
        crate::parser::parse_bib(&content)
            .map_err(|e| anyhow::anyhow!("Failed to parse main_bib {}: {e:?}", main_bib_path))?
    } else {
        BibDatabase::new()
    };

    let mut added = 0;
    let mut updated = 0;
    let mut quarantined = 0;

    let mut index = crate::merger::MergeIndex::build(&db);
    let mut used_keys: HashSet<String> = db.entries.iter().map(|e| e.key.clone()).collect();

    for r in resolved {
        match sync_single_entry_to_db(r, &mut db, &mut index, &mut used_keys, opts, config).await {
            SyncEntryOutcome::Added => added += 1,
            SyncEntryOutcome::Updated => updated += 1,
            SyncEntryOutcome::Quarantined => quarantined += 1,
            SyncEntryOutcome::Unchanged => {}
        }
    }

    if added > 0 || updated > 0 {
        let formatted = formatter::format_bibliography(&db);
        crate::fs_utils::backup_before_rewrite(&target_path, formatted.as_bytes())?;
        crate::fs_utils::replace_atomically(&target_path, formatted.as_bytes())?;
        eprintln!(
            "==> Synced with main_bib '{}': {} added, {} updated.",
            target_path.display(),
            added,
            updated
        );
    } else {
        eprintln!(
            "==> main_bib '{}' already up to date.",
            target_path.display()
        );
    }

    if quarantined > 0 {
        eprintln!(
            "    (Excluded {} unverified reference(s) from main_bib)",
            quarantined
        );
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_sync_single_entry_incremental_index() {
        let mut db = BibDatabase::new();
        let mut index = crate::merger::MergeIndex::build(&db);
        let mut used_keys = HashSet::new();
        let config = Config::default();

        let mut entry1 = BibEntry::new("smith2020", "article");
        entry1
            .fields
            .insert("title".to_string(), "Randomized Algorithms".to_string());
        let res1 = ResolvedCitation {
            index: 1,
            parsed: pdf_refs_parser::parse_reference("[1] J. Smith, Randomized Algorithms, 2020."),
            status: CitationStatus::VerifiedCanonical {
                source: "crossref".to_string(),
                resolved_title: "Randomized Algorithms".to_string(),
                is_preprint: false,
                entry: Some(entry1.clone()),
            },
            entry: entry1.clone(),
        };

        let opts = SyncOptions {
            no_enrich: true,
            no_ai: true,
            offline: false,
        };
        let outcome1 =
            sync_single_entry_to_db(&res1, &mut db, &mut index, &mut used_keys, opts, &config)
                .await;
        assert!(matches!(outcome1, SyncEntryOutcome::Added));
        assert!(db.get("smith2020").is_some());
        assert!(used_keys.contains("smith2020"));

        let mut entry2 = BibEntry::new("different_key", "article");
        entry2
            .fields
            .insert("title".to_string(), "Randomized Algorithms".to_string());
        let res2 = ResolvedCitation {
            index: 2,
            parsed: pdf_refs_parser::parse_reference("[2] J. Smith, Randomized Algorithms, 2020."),
            status: CitationStatus::VerifiedCanonical {
                source: "crossref".to_string(),
                resolved_title: "Randomized Algorithms".to_string(),
                is_preprint: false,
                entry: Some(entry2.clone()),
            },
            entry: entry2,
        };
        let outcome2 =
            sync_single_entry_to_db(&res2, &mut db, &mut index, &mut used_keys, opts, &config)
                .await;
        assert!(matches!(outcome2, SyncEntryOutcome::Unchanged));
        assert_eq!(db.len(), 1);
    }
}
