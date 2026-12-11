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
mod tests {
    use super::*;

    #[test]
    fn test_merge_index_incremental_add_and_match() {
        let mut target_bib = BibDatabase::new();
        let mut e1 = BibEntry::new("k1", "article");
        e1.fields
            .insert("doi".to_string(), "10.1000/182".to_string());
        target_bib.insert(e1);

        let mut index = MergeIndex::build(&target_bib);

        let query_e1 = BibEntry::new("k1", "article");
        assert_eq!(index.find_match(&query_e1), Some("k1"));
        // BibTeX ignores case in keys; the key comes back as written.
        assert_eq!(index.find_match(&BibEntry::new("K1", "misc")), Some("k1"));

        let mut e2 = BibEntry::new("k2", "inproceedings");
        e2.fields.insert(
            "title".to_string(),
            "Algorithmic Foundations of Modern Cryptography".to_string(),
        );
        assert_eq!(index.find_match(&e2), None);

        index.add_entry(&e2);
        target_bib.insert(e2.clone());

        assert_eq!(index.find_match(&e2), Some("k2"));

        let mut query_title = BibEntry::new("diff_key", "misc");
        query_title.fields.insert(
            "title".to_string(),
            "Algorithmic Foundations of Modern Cryptography".to_string(),
        );
        assert_eq!(index.find_match(&query_title), Some("k2"));
        assert_eq!(
            index
                .find_duplicate_entry(&query_title, &target_bib)
                .map(|e| e.key.as_str()),
            Some("k2")
        );
    }

    #[test]
    fn test_merger_matches_keys_and_dois() {
        let mut target_bib = BibDatabase::new();
        let mut e1 = BibEntry::new("k1", "article");
        e1.fields
            .insert("doi".to_string(), "10.1000/182".to_string());
        target_bib.insert(e1);

        let mut e2 = BibEntry::new("k2", "article");
        e2.fields
            .insert("title".to_string(), "Unique Title Here".to_string());
        target_bib.insert(e2);

        // 1. Key match with different/missing title and doi
        let e_key_match = BibEntry::new("k1", "misc");
        assert_eq!(
            Merger::find_duplicate(&e_key_match, &target_bib)
                .unwrap()
                .key,
            "k1"
        );

        // 2. DOI match with different key
        let mut e_doi_match = BibEntry::new("diff_key", "article");
        e_doi_match
            .fields
            .insert("doi".to_string(), "https://doi.org/10.1000/182".to_string());
        assert_eq!(
            Merger::find_duplicate(&e_doi_match, &target_bib)
                .unwrap()
                .key,
            "k1"
        );

        // 3. Title match
        let mut e_title_match = BibEntry::new("diff_key2", "article");
        e_title_match
            .fields
            .insert("title".to_string(), "Unique Title Here".to_string());
        assert_eq!(
            Merger::find_duplicate(&e_title_match, &target_bib)
                .unwrap()
                .key,
            "k2"
        );

        // 4. Non-matching entry
        let mut e_new = BibEntry::new("k3", "book");
        e_new
            .fields
            .insert("title".to_string(), "Completely Different".to_string());
        assert!(Merger::find_duplicate(&e_new, &target_bib).is_none());
    }

    #[test]
    fn test_merger_merge_indexed_deduplication() {
        let mut target_bib = BibDatabase::new();
        let mut e1 = BibEntry::new("orig1", "article");
        e1.fields
            .insert("doi".to_string(), "10.1234/test".to_string());
        target_bib.insert(e1);

        let mut source_bib = BibDatabase::new();
        // Matching DOI with different key
        let mut s1 = BibEntry::new("source1", "article");
        s1.fields.insert(
            "doi".to_string(),
            "https://doi.org/10.1234/test".to_string(),
        );
        source_bib.insert(s1);

        // New unique entry
        let mut s2 = BibEntry::new("source2", "book");
        s2.fields
            .insert("title".to_string(), "Brand New Book".to_string());
        source_bib.insert(s2);

        // Duplicate of s2 within same source batch
        let mut s3 = BibEntry::new("source3", "book");
        s3.fields
            .insert("title".to_string(), "Brand New Book".to_string());
        source_bib.insert(s3);

        let merged = Merger::merge(&source_bib, target_bib);
        assert_eq!(merged.len(), 2);
        assert!(merged.get("orig1").is_some());
        assert!(merged.get("source2").is_some());
        assert!(merged.get("source1").is_none());
        assert!(merged.get("source3").is_none());
    }

    #[test]
    fn test_merger_exact_title_fast_path_and_fuzzy_fallback() {
        let mut target_bib = BibDatabase::new();
        let mut t1 = BibEntry::new("target1", "article");
        t1.fields.insert(
            "title".to_string(),
            "Distributed Consensus Algorithms in Modern Cloud Networks".to_string(),
        );
        target_bib.insert(t1);

        // 1. Exact match (different casing and punctuation) -> O(1) exact match path
        let mut exact_entry = BibEntry::new("src_exact", "article");
        exact_entry.fields.insert(
            "title".to_string(),
            "distributed consensus algorithms: in modern cloud networks!".to_string(),
        );
        assert_eq!(
            Merger::find_duplicate(&exact_entry, &target_bib)
                .unwrap()
                .key,
            "target1"
        );

        // 2. Approximate match (minor typo, > 0.95 similarity, within 15 char len) -> fuzzy fallback
        let mut fuzzy_entry = BibEntry::new("src_fuzzy", "article");
        fuzzy_entry.fields.insert(
            "title".to_string(),
            "Distributed Consensus Algorithms in Modern Clud Networks".to_string(),
        );
        assert_eq!(
            Merger::find_duplicate(&fuzzy_entry, &target_bib)
                .unwrap()
                .key,
            "target1"
        );

        // 3. Different title -> not a duplicate
        let mut diff_entry = BibEntry::new("src_diff", "article");
        diff_entry.fields.insert(
            "title".to_string(),
            "Byzantine Fault Tolerance in Decentralized Ledger Architectures".to_string(),
        );
        assert!(Merger::find_duplicate(&diff_entry, &target_bib).is_none());
    }

    #[test]
    fn test_merger_trigram_blocking_avoids_spurious_comparisons() {
        let mut target_bib = BibDatabase::new();
        for i in 0..200 {
            let mut entry = BibEntry::new(&format!("key_{i}"), "article");
            entry.fields.insert(
                "title".to_string(),
                format!("Irrelevant Document Alpha Beta Gamma Delta Numeral {i}"),
            );
            target_bib.insert(entry);
        }

        let mut target_entry = BibEntry::new("target_real", "article");
        target_entry.fields.insert(
            "title".to_string(),
            "Optimizing Sublinear Algorithms for Streaming Data Verification".to_string(),
        );
        target_bib.insert(target_entry);

        let index = MergeIndex::build(&target_bib);

        // Query with minor typo (> 0.95 similarity)
        let mut query = BibEntry::new("query_1", "article");
        query.fields.insert(
            "title".to_string(),
            "Optimizing Sublinear Algoritms for Streaming Data Verification".to_string(),
        );

        let norm_query = Merger::normalize_title(
            "Optimizing Sublinear Algoritms for Streaming Data Verification",
        );
        let candidates = index.fuzzy_candidates(&norm_query);
        assert!(
            candidates.len() <= 2,
            "Trigram index candidate count should be blocked and tiny, got {}",
            candidates.len()
        );
        assert_eq!(index.find_match(&query), Some("target_real"));

        // Short title test (< 3 chars)
        let mut short_entry = BibEntry::new("short_target", "article");
        short_entry
            .fields
            .insert("title".to_string(), "AI".to_string());
        target_bib.insert(short_entry);

        let index_with_short = MergeIndex::build(&target_bib);
        let mut short_query = BibEntry::new("short_query", "article");
        short_query
            .fields
            .insert("title".to_string(), "AI".to_string());
        assert_eq!(
            index_with_short.find_match(&short_query),
            Some("short_target")
        );
    }

    #[test]
    fn test_merger_merge_headers_large_scale_uniqueness() {
        let mut target_bib = BibDatabase::new();
        target_bib
            .macros
            .push(("str1".to_string(), "Val 1".to_string()));
        target_bib.preambles.push("Preamble 1".to_string());
        target_bib.comments.push("Comment 1".to_string());

        let mut source_bib = BibDatabase::new();
        source_bib
            .macros
            .push(("str1".to_string(), "Different Val".to_string()));
        source_bib.preambles.push("Preamble 1".to_string());
        source_bib.comments.push("Comment 1".to_string());

        source_bib
            .macros
            .push(("str2".to_string(), "Val 2".to_string()));
        source_bib.preambles.push("Preamble 2".to_string());
        source_bib.comments.push("Comment 2".to_string());

        Merger::merge_headers(&source_bib, &mut target_bib);

        assert_eq!(target_bib.macros.len(), 2);
        assert_eq!(
            target_bib.macros[0],
            ("str1".to_string(), "Val 1".to_string())
        );
        assert_eq!(
            target_bib.macros[1],
            ("str2".to_string(), "Val 2".to_string())
        );

        assert_eq!(
            target_bib.preambles,
            vec!["Preamble 1".to_string(), "Preamble 2".to_string()]
        );
        // Comments merge as one block: the source's sequence is not in the
        // target, so it is appended whole, its repeated line included.
        assert_eq!(
            target_bib.comments,
            vec![
                "Comment 1".to_string(),
                "Comment 1".to_string(),
                "Comment 2".to_string()
            ]
        );
        Merger::merge_headers(&source_bib, &mut target_bib);
        assert_eq!(target_bib.comments.len(), 3, "second merge is a no-op");
    }

    #[test]
    fn test_merger_padded_macro_names_dedup_by_name_and_keep_text() {
        // Header merging is by name only: a padded target definition
        // suppresses the unpadded source one (and vice versa), while a
        // new name's padded value is carried over verbatim.
        let mut target_bib = BibDatabase::new();
        target_bib.macros.push((
            "SOCG".to_string(),
            "Proc. Annu. Sympos. Comput. Geom. ".to_string(),
        ));
        target_bib
            .macros
            .push(("X".to_string(), " Foo ".to_string()));

        let mut source_bib = BibDatabase::new();
        source_bib.macros.push((
            "socg".to_string(),
            "Proc. Annu. Sympos. Comput. Geom.".to_string(),
        ));
        source_bib.macros.push(("x".to_string(), "Foo".to_string()));
        source_bib.macros.push((
            "NEW".to_string(),
            "{Proc. Annu. Sympos. Comput. Geom. }".to_string(),
        ));

        Merger::merge_headers(&source_bib, &mut target_bib);
        assert_eq!(
            target_bib.macros,
            vec![
                (
                    "SOCG".to_string(),
                    "Proc. Annu. Sympos. Comput. Geom. ".to_string()
                ),
                ("X".to_string(), " Foo ".to_string()),
                (
                    "NEW".to_string(),
                    "{Proc. Annu. Sympos. Comput. Geom. }".to_string()
                ),
            ]
        );
        Merger::merge_headers(&source_bib, &mut target_bib);
        assert_eq!(target_bib.macros.len(), 3, "second merge is a no-op");
    }

    #[test]
    fn test_merger_fills_existing_entry_from_verified_imported_entry() {
        let mut target_bib = BibDatabase::new();
        let mut target_entry = BibEntry::new("rabin1976", "misc");
        target_entry
            .fields
            .insert("title".to_string(), "Probabilistic algorithms".to_string());
        target_entry
            .fields
            .insert("author".to_string(), "Rabin, M. O.".to_string());
        target_entry
            .fields
            .insert("year".to_string(), "1976".to_string());
        target_entry.fields.insert(
            "dider_note".to_string(),
            "Unverified reference: original cited text".to_string(),
        );
        target_bib.insert(target_entry);

        let mut source_bib = BibDatabase::new();
        let mut source_entry = BibEntry::new("rabin1976", "article");
        source_entry
            .fields
            .insert("title".to_string(), "Probabilistic algorithms".to_string());
        source_entry
            .fields
            .insert("author".to_string(), "Michael O. Rabin".to_string());
        source_entry
            .fields
            .insert("year".to_string(), "1976".to_string());
        source_entry.fields.insert(
            "journal".to_string(),
            "Algorithms and Complexity".to_string(),
        );
        source_entry
            .fields
            .insert("pages".to_string(), "21--39".to_string());
        source_entry
            .fields
            .insert("doi".to_string(), "10.1016/test".to_string());
        source_entry.fields.insert(
            "url".to_string(),
            "https://doi.org/10.1016/test".to_string(),
        );
        source_entry
            .fields
            .insert("dider_verified".to_string(), "true".to_string());
        source_entry
            .fields
            .insert("dider_en".to_string(), "2026-09-10".to_string());
        source_bib.insert(source_entry);

        let merged = Merger::merge(&source_bib, target_bib);
        assert_eq!(merged.len(), 1);

        let entry = merged.get("rabin1976").unwrap();
        assert_eq!(entry.entry_type, "article");
        assert_eq!(entry.fields.get("author").unwrap(), "Rabin, M. O.");
        assert_eq!(
            entry.fields.get("journal").unwrap(),
            "Algorithms and Complexity"
        );
        assert_eq!(entry.fields.get("pages").unwrap(), "21--39");
        assert_eq!(entry.fields.get("doi").unwrap(), "10.1016/test");
        assert_eq!(
            entry.fields.get("url").unwrap(),
            "https://doi.org/10.1016/test"
        );
        assert_eq!(entry.fields.get("dider_verified").unwrap(), "true");
        assert_eq!(entry.fields.get("dider_en").unwrap(), "2026-09-10");
        assert!(!entry.fields.contains_key("dider_note"));
    }

    #[test]
    fn test_merger_copies_macro_refs_and_records_provenance() {
        let mut target_bib = BibDatabase::new();
        let mut target_entry = BibEntry::new("k-lp-84", "article");
        target_entry.set_field("title", "Literate Programming");
        target_entry.set_field("author", "Knuth, D.");
        target_entry.set_field("journal", "");
        target_entry.add_former_key("ancient");
        target_bib.insert(target_entry);
        target_bib
            .macros
            .push(("IPL".to_string(), "Inform. Process. Lett.".to_string()));

        let mut source_bib = BibDatabase::new();
        let mut source_entry = BibEntry::new("knuth84", "article");
        source_entry.set_field("title", "Literate Programming");
        source_entry.set_macro_field("journal", "IPL");
        source_entry.set_macro_field("month", "jul # \"~1\"");
        source_entry.set_field("volume", "27");
        source_entry.set_field("dider_verified", "true");
        source_entry.add_former_key("knuth1984");
        source_entry.add_former_key("k-lp-84");
        source_bib.insert(source_entry);
        source_bib
            .macros
            .push(("ipl".to_string(), "Inform. Process. Lett.".to_string()));
        source_bib
            .macros
            .push(("DCG".to_string(), "Discrete Comput. Geom.".to_string()));

        let merged = Merger::merge(&source_bib, target_bib);
        assert_eq!(merged.len(), 1);
        let names: Vec<&str> = merged.macros.iter().map(|(k, _)| k.as_str()).collect();
        assert_eq!(names, vec!["IPL", "DCG"]);

        let entry = merged.get("k-lp-84").unwrap();
        assert_eq!(entry.fields["journal"], "IPL");
        assert!(entry.is_macro_reference("journal"));
        assert!(entry.is_macro_reference("month"));
        assert!(!entry.is_macro_reference("volume"));
        assert_eq!(entry.former_keys, vec!["ancient", "knuth84", "knuth1984"]);

        let formatted = crate::formatter::format_bibliography(&merged);
        assert!(formatted.contains("journal      = IPL"));
        assert!(formatted.contains("month        = jul # \"~1\""));
        assert!(formatted.contains("% former-key: knuth84"));
    }

    #[test]
    fn test_merger_unites_update_notices_of_verified_duplicate() {
        let doi = "10.1000/abc";
        let mut target_bib = BibDatabase::new();
        let mut target_entry = BibEntry::new("k1", "article");
        target_entry.set_field("title", "Title One");
        target_entry.set_field("doi", doi);
        target_bib.insert(target_entry);

        let retraction = "RETRACTION doi:10.1000/ret via:crossref; for:10.1000/abc";
        let mut source_bib = BibDatabase::new();
        let mut source_entry = BibEntry::new("k1", "article");
        source_entry.set_field("title", "Title One");
        source_entry.set_field("doi", doi);
        source_entry.set_field("dider_verified", "true");
        source_entry.set_field("dider_update", retraction);
        source_bib.insert(source_entry);

        let merged = Merger::merge(&source_bib, target_bib);
        let entry = merged.get("k1").unwrap();
        assert_eq!(entry.fields["dider_update"], retraction);
    }

    #[test]
    fn test_merger_skips_unverified_imported_duplicate() {
        let mut target_bib = BibDatabase::new();
        let mut target_entry = BibEntry::new("k1", "article");
        target_entry
            .fields
            .insert("title".to_string(), "Title One".to_string());
        target_bib.insert(target_entry);

        let mut source_bib = BibDatabase::new();
        let mut source_entry = BibEntry::new("k1", "article");
        source_entry
            .fields
            .insert("title".to_string(), "Title One".to_string());
        source_entry
            .fields
            .insert("journal".to_string(), "Should Not Be Copied".to_string());
        source_bib.insert(source_entry);

        let merged = Merger::merge(&source_bib, target_bib);
        let entry = merged.get("k1").unwrap();
        assert!(!entry.fields.contains_key("journal"));
        assert!(!entry.fields.contains_key("dider_verified"));
    }
}
