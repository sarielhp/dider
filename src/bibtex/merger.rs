use crate::matcher::Matcher;
use crate::models::{BibDatabase, BibEntry};

use strsim::jaro_winkler;

use std::collections::{HashMap, HashSet};

pub struct MergeIndex {
    /// Lowercased key -> key as written; BibTeX ignores case in keys.
    keys: HashMap<String, String>,
    dois: HashMap<String, String>,
    exact_titles: HashMap<String, String>,
    titles: Vec<(String, String)>,
    trigrams: HashMap<[u8; 3], Vec<usize>>,
    short_titles: Vec<usize>,
}

impl MergeIndex {
    pub fn build(target: &BibDatabase) -> Self {
        let mut idx = Self {
            keys: HashMap::new(),
            dois: HashMap::new(),
            exact_titles: HashMap::new(),
            titles: Vec::new(),
            trigrams: HashMap::new(),
            short_titles: Vec::new(),
        };
        for entry in target.iter() {
            idx.add_entry(entry);
        }
        idx
    }

    pub fn add_entry(&mut self, entry: &BibEntry) {
        self.keys
            .entry(entry.key.to_lowercase())
            .or_insert_with(|| entry.key.clone());
        if let Some(doi) = entry.fields.get("doi") {
            let cleaned = Matcher::clean_doi(doi);
            if !cleaned.is_empty() {
                self.dois.insert(cleaned, entry.key.clone());
            }
        }
        if let Some(title) = entry.fields.get("title") {
            let norm = Merger::normalize_title(title);
            if !norm.is_empty() {
                self.exact_titles
                    .entry(norm.clone())
                    .or_insert_with(|| entry.key.clone());
                let idx = self.titles.len();
                self.titles.push((entry.key.clone(), norm.clone()));
                Self::index_title_trigrams(&mut self.trigrams, &mut self.short_titles, idx, &norm);
            }
        }
    }

    fn index_title_trigrams(
        trigrams: &mut HashMap<[u8; 3], Vec<usize>>,
        short_titles: &mut Vec<usize>,
        idx: usize,
        norm: &str,
    ) {
        let bytes = norm.as_bytes();
        if bytes.len() < 3 {
            short_titles.push(idx);
            return;
        }
        let mut seen_grams = HashSet::new();
        for gram in bytes.windows(3) {
            let tri = [gram[0], gram[1], gram[2]];
            if seen_grams.insert(tri) {
                trigrams.entry(tri).or_default().push(idx);
            }
        }
    }

    pub fn find_match<'a>(&'a self, entry: &BibEntry) -> Option<&'a str> {
        if let Some(k) = self.keys.get(&entry.key.to_lowercase()) {
            return Some(k.as_str());
        }
        if let Some(doi) = entry.fields.get("doi") {
            let cleaned = Matcher::clean_doi(doi);
            if !cleaned.is_empty()
                && let Some(matched_key) = self.dois.get(&cleaned)
            {
                return Some(matched_key.as_str());
            }
        }
        self.find_title_match(entry)
    }

    fn find_title_match<'a>(&'a self, entry: &BibEntry) -> Option<&'a str> {
        let title = entry.fields.get("title")?;
        let norm = Merger::normalize_title(title);
        if norm.is_empty() {
            return None;
        }
        if let Some(matched_key) = self.exact_titles.get(&norm) {
            return Some(matched_key.as_str());
        }

        let candidates = self.fuzzy_candidates(&norm);
        let n_len = norm.len() as isize;
        for idx in candidates {
            let (target_key, target_title) = &self.titles[idx];
            let t_len = target_title.len() as isize;
            if (n_len - t_len).abs() > 15 {
                continue;
            }
            if jaro_winkler(&norm, target_title) > 0.95 {
                return Some(target_key.as_str());
            }
        }
        None
    }

    pub fn find_duplicate_entry<'a>(
        &self,
        entry: &BibEntry,
        target_bib: &'a BibDatabase,
    ) -> Option<&'a BibEntry> {
        let matched_key = self.find_match(entry)?;
        target_bib.get(matched_key)
    }

    fn fuzzy_candidates(&self, norm: &str) -> HashSet<usize> {
        let bytes = norm.as_bytes();
        if bytes.len() < 3 {
            let mut candidates: HashSet<usize> = self.short_titles.iter().copied().collect();
            for (idx, (_, t)) in self.titles.iter().enumerate() {
                if t.len() <= 15 {
                    candidates.insert(idx);
                }
            }
            return candidates;
        }

        let total_grams = bytes.len() - 2;
        let mut counts = HashMap::<usize, usize>::new();
        let mut seen_grams = HashSet::new();
        for gram in bytes.windows(3) {
            let tri = [gram[0], gram[1], gram[2]];
            if seen_grams.insert(tri)
                && let Some(indices) = self.trigrams.get(&tri)
            {
                for &idx in indices {
                    *counts.entry(idx).or_default() += 1;
                }
            }
        }

        let min_overlap = if total_grams <= 4 {
            1
        } else {
            (total_grams * 6 / 10).max(1)
        };

        let mut candidates: HashSet<usize> = counts
            .into_iter()
            .filter_map(|(idx, count)| (count >= min_overlap).then_some(idx))
            .collect();

        if norm.len() <= 15 {
            candidates.extend(self.short_titles.iter().copied());
        }

        candidates
    }
}

#[derive(Default, Clone, Copy, Debug)]
pub struct MergeOptions {
    pub verified_only: bool,
    pub allow_unverified: bool,
}

pub struct Merger;

impl Merger {
    pub fn merge(source_bib: &BibDatabase, target_bib: BibDatabase) -> BibDatabase {
        Self::merge_with_options(source_bib, target_bib, MergeOptions::default())
    }

    pub fn merge_with_options(
        source_bib: &BibDatabase,
        mut target_bib: BibDatabase,
        options: MergeOptions,
    ) -> BibDatabase {
        Self::merge_headers(source_bib, &mut target_bib);
        let mut index = MergeIndex::build(&target_bib);

        for source_entry in source_bib.iter() {
            Self::merge_single_entry(source_entry, &mut target_bib, &mut index, options);
        }
        target_bib
    }

    fn merge_single_entry(
        source_entry: &BibEntry,
        target_bib: &mut BibDatabase,
        index: &mut MergeIndex,
        options: MergeOptions,
    ) {
        let Some(matched_key) = index.find_match(source_entry) else {
            if source_entry.is_explicitly_unverified() && !options.allow_unverified {
                println!(
                    "Skipping [{}] -> marked as unverified/hallucination.",
                    source_entry.key
                );
                return;
            }
            if options.verified_only && !Self::is_entry_verified(source_entry) {
                println!(
                    "Skipping [{}] -> unverified entry (--verified-only active).",
                    source_entry.key
                );
                return;
            }
            index.add_entry(source_entry);
            target_bib.insert(source_entry.clone());
            return;
        };

        let matched_key = matched_key.to_string();
        if !Self::is_entry_verified(source_entry) {
            // Unresolved `*_alt` alternatives are kept even from an
            // unverified duplicate: they are open questions, not values. An
            // entry marked as a hallucination contributes nothing.
            let trusted = !source_entry.is_explicitly_unverified() || options.allow_unverified;
            let united = trusted
                && target_bib
                    .get_mut(&matched_key)
                    .is_some_and(|target| crate::alt_fields::absorb_entry(target, source_entry));
            let what = if united {
                "Skipping (kept its *_alt alternatives)"
            } else {
                "Skipping"
            };
            println!(
                "Duplicate found for [{}] -> [{}]. {what}.",
                source_entry.key, matched_key
            );
            return;
        }

        let Some(target_entry) = target_bib.get_mut(&matched_key) else {
            return;
        };

        if Self::fill_entry(target_entry, source_entry) {
            println!(
                "Duplicate found for [{}] -> [{}]. Filled missing fields from verified entry.",
                source_entry.key, matched_key
            );
        } else {
            println!(
                "Duplicate found for [{}] -> [{}]. Verified entry had no new fields.",
                source_entry.key, matched_key
            );
        }
    }

    pub fn is_entry_verified(entry: &BibEntry) -> bool {
        if entry.is_explicitly_unverified() {
            return false;
        }
        if entry.is_manually_verified() {
            return true;
        }
        if let Some(audit) = entry.fields.get("dider_audit") {
            let audit_upper = audit.to_ascii_uppercase();
            if audit_upper.contains("VERIFIED") && !audit_upper.contains("UNVERIFIED") {
                return true;
            }
        }
        false
    }

    pub fn fill_entry(target: &mut BibEntry, source: &BibEntry) -> bool {
        let mut changed = Self::absorb_duplicate(target, source);
        changed |= Self::sync_keywords(target, source);
        changed |= Self::mark_entry_verified_and_dated(target, source);
        changed
    }

    /// Folds a duplicate's bibliographic content into `target` without
    /// touching verification state: upgrades a `misc` type, copies missing
    /// non-dider fields, and records the duplicate's keys as former keys.
    pub(crate) fn absorb_duplicate(target: &mut BibEntry, source: &BibEntry) -> bool {
        let mut changed = false;
        if target.entry_type.eq_ignore_ascii_case("misc")
            && !source.entry_type.eq_ignore_ascii_case("misc")
        {
            target.entry_type = source.entry_type.clone();
            changed = true;
        }
        changed |= Self::fill_missing_fields(target, source);
        changed |= Self::absorb_update_notices(target, source);
        changed |= Self::record_provenance(target, source);
        for comment in &source.leading_comments {
            if !crate::alt_fields::is_alt_comment(comment)
                && !target.leading_comments.contains(comment)
            {
                target.leading_comments.push(comment.clone());
                changed = true;
            }
        }
        // `*_alt` fields and their source comments are united, not copied.
        changed |= crate::alt_fields::absorb_entry(target, source);
        changed
    }

    /// Carries the duplicate's publisher update notices (`dider_update`,
    /// e.g. a retraction) recorded for the target's DOI, so merging never
    /// erases a serious flag. Runs after the DOI itself may have been filled.
    fn absorb_update_notices(target: &mut BibEntry, source: &BibEntry) -> bool {
        use crate::resolvers::crossref_updates::{UPDATE_FIELD, united_update_field};
        let (Some(incoming), Some(doi)) =
            (source.fields.get(UPDATE_FIELD), target.fields.get("doi"))
        else {
            return false;
        };
        let own = target.fields.get(UPDATE_FIELD).map(String::as_str);
        let Some(united) = united_update_field(own, incoming, doi) else {
            return false;
        };
        target.fields.insert(UPDATE_FIELD.to_string(), united);
        target.macro_refs.remove(UPDATE_FIELD);
        true
    }

    /// Copies fields the target lacks, carrying the macro-reference marker
    /// along so `journal = IPL` stays a reference instead of becoming the
    /// literal `{IPL}` when the merged file is written.
    fn fill_missing_fields(target: &mut BibEntry, source: &BibEntry) -> bool {
        let mut changed = false;
        for (k, v) in &source.fields {
            if k.starts_with("dider_") || k == "keywords" || crate::alt_fields::is_alt_field(k) {
                continue;
            }
            let is_missing_or_empty = match target.fields.get(k) {
                None => true,
                Some(existing) => existing.trim().is_empty(),
            };
            if is_missing_or_empty && !v.trim().is_empty() {
                target.fields.insert(k.clone(), v.clone());
                if source.is_macro_reference(k) {
                    target.macro_refs.insert(k.clone(), v.clone());
                } else {
                    target.macro_refs.remove(k);
                }
                changed = true;
            }
        }
        changed
    }

    /// Remembers the reconciled duplicate's key (and its own former keys) so
    /// `\cite{...}` tags written against the source key can still be
    /// rewritten to the surviving entry.
    fn record_provenance(target: &mut BibEntry, source: &BibEntry) -> bool {
        let before = target.former_keys.len();
        if source.key != target.key {
            target.add_former_key(&source.key);
        }
        for former in &source.former_keys {
            if former != &target.key {
                target.add_former_key(former);
            }
        }
        target.former_keys.len() != before
    }

    fn sync_keywords(target: &mut BibEntry, source: &BibEntry) -> bool {
        if let Some(kw) = target.fields.get_mut("keywords") {
            if kw.to_ascii_lowercase().contains("unverified") {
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
                return true;
            }
        } else if let Some(source_kw) = source.fields.get("keywords") {
            target
                .fields
                .insert("keywords".to_string(), source_kw.clone());
            return true;
        }
        false
    }

    fn mark_entry_verified_and_dated(target: &mut BibEntry, source: &BibEntry) -> bool {
        let mut changed = false;

        let verified_val = source
            .fields
            .get("dider_verified")
            .cloned()
            .unwrap_or_else(|| "true".to_string());
        if target.fields.get("dider_verified") != Some(&verified_val) {
            target
                .fields
                .insert("dider_verified".to_string(), verified_val);
            changed = true;
        }

        if let Some(audit) = source.fields.get("dider_audit") {
            if target.fields.get("dider_audit") != Some(audit) {
                target
                    .fields
                    .insert("dider_audit".to_string(), audit.clone());
                changed = true;
            }
        } else if target
            .fields
            .get("dider_audit")
            .is_some_and(|a| a.contains("UNVERIFIED"))
        {
            target
                .fields
                .insert("dider_audit".to_string(), "VERIFIED".to_string());
            changed = true;
        }

        changed |= Self::sync_processing_date(target, source);
        changed |= Self::sync_dider_note(target, source);

        changed
    }

    fn sync_processing_date(target: &mut BibEntry, source: &BibEntry) -> bool {
        if let Some(date) = source.fields.get("dider_en") {
            if target.fields.get("dider_en") != Some(date) {
                target.fields.insert("dider_en".to_string(), date.clone());
                return true;
            }
        } else if let Some(legacy_date) = source.fields.get("dider_enriched") {
            if target.fields.get("dider_enriched") != Some(legacy_date) {
                target
                    .fields
                    .insert("dider_enriched".to_string(), legacy_date.clone());
                return true;
            }
        } else {
            let today = crate::enricher::current_date_stamp();
            if target.fields.get("dider_en") != Some(&today) {
                target.fields.insert("dider_en".to_string(), today);
                return true;
            }
        }
        false
    }

    fn sync_dider_note(target: &mut BibEntry, source: &BibEntry) -> bool {
        if let Some(source_note) = source.fields.get("dider_note") {
            if target.fields.get("dider_note") != Some(source_note) {
                target
                    .fields
                    .insert("dider_note".to_string(), source_note.clone());
                return true;
            }
        } else if target
            .fields
            .get("dider_note")
            .is_some_and(|n| n.contains("Unverified reference"))
        {
            target.fields.remove("dider_note");
            return true;
        }

        false
    }

    /// BibTeX macro names are case-insensitive, so `IPL` and `ipl` are the
    /// same definition and must not both be carried over.
    fn merge_headers(source_bib: &BibDatabase, target_bib: &mut BibDatabase) {
        let mut seen_macros: HashSet<String> = target_bib
            .macros
            .iter()
            .map(|(k, _)| k.to_ascii_lowercase())
            .collect();
        for (k, v) in &source_bib.macros {
            if seen_macros.insert(k.to_ascii_lowercase()) {
                target_bib.macros.push((k.clone(), v.clone()));
            }
        }
        Self::append_unique_strings(&source_bib.preambles, &mut target_bib.preambles);
        Self::append_comment_sequence(&source_bib.comments, &mut target_bib.comments);
    }

    /// Comments are stored one line per item, so deduplicating them line by
    /// line would drop repeated lines such as closing `% ----` rules or a
    /// `% TODO` the target also has. The source's comments are appended as one
    /// block unless that exact contiguous sequence is already in the target
    /// (which keeps merging the same source twice idempotent).
    fn append_comment_sequence(source: &[String], target: &mut Vec<String>) {
        let block: Vec<&String> = source.iter().filter(|c| !c.trim().is_empty()).collect();
        if block.is_empty() {
            return;
        }
        let existing: Vec<&String> = target.iter().filter(|c| !c.trim().is_empty()).collect();
        let present = existing.windows(block.len()).any(|window| {
            window
                .iter()
                .zip(&block)
                .all(|(have, want)| have.trim() == want.trim())
        });
        if !present {
            target.extend(block.into_iter().cloned());
        }
    }

    fn append_unique_strings(source: &[String], target: &mut Vec<String>) {
        let mut seen: HashSet<String> = target.iter().cloned().collect();
        for item in source {
            if seen.insert(item.clone()) {
                target.push(item.clone());
            }
        }
    }

    pub fn find_duplicate<'a>(
        entry: &BibEntry,
        target_bib: &'a BibDatabase,
    ) -> Option<&'a BibEntry> {
        let index = MergeIndex::build(target_bib);
        let matched_key = index.find_match(entry)?;
        target_bib.get(matched_key)
    }

    pub fn normalize_title(title: &str) -> String {
        title
            .to_lowercase()
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .collect()
    }
}

#[cfg(test)]
#[path = "merger_tests.rs"]
mod tests;
