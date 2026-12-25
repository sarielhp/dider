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

    let norm_query =
        Merger::normalize_title("Optimizing Sublinear Algoritms for Streaming Data Verification");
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
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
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

fn entry_with_key(key: &str, ty: &str, fields: &[(&str, &str)]) -> BibEntry {
    let mut e = BibEntry::new(key, ty);
    for (k, v) in fields {
        e.set_field(k, v);
    }
    e
}

#[test]
fn test_merger_empty_databases() {
    let merged = Merger::merge(&BibDatabase::new(), BibDatabase::new());
    assert!(merged.is_empty());
    let index = MergeIndex::build(&BibDatabase::new());
    assert_eq!(index.find_match(&BibEntry::new("x", "article")), None);
}

#[test]
fn test_doi_index_keeps_first_entry_for_a_shared_doi() {
    let mut target = BibDatabase::new();
    target.insert(entry_with_key(
        "first",
        "article",
        &[("doi", "10.1/x"), ("title", "One")],
    ));
    target.insert(entry_with_key(
        "second",
        "article",
        &[("doi", "10.1/x"), ("title", "Two")],
    ));
    let index = MergeIndex::build(&target);
    let query = entry_with_key("q", "article", &[("doi", "https://doi.org/10.1/X")]);
    assert_eq!(index.find_match(&query), Some("first"));
    assert_eq!(
        index.find_match(&entry_with_key("SECOND", "misc", &[])),
        Some("second")
    );
}

#[test]
fn test_index_learns_doi_filled_by_a_verified_merge() {
    let mut target = BibDatabase::new();
    target.insert(entry_with_key("k1", "article", &[("title", "Alpha Title")]));
    let mut source = BibDatabase::new();
    source.insert(entry_with_key(
        "k1",
        "article",
        &[
            ("title", "Alpha Title"),
            ("doi", "10.1/new"),
            ("dider_verified", "true"),
        ],
    ));
    source.insert(entry_with_key(
        "k2",
        "article",
        &[("doi", "10.1/new"), ("title", "Other")],
    ));
    let merged = Merger::merge(&source, target);
    assert_eq!(merged.len(), 1, "{merged:?}");
    assert!(merged.get("k1").is_some());
}

#[test]
fn test_index_learns_title_filled_by_a_verified_merge() {
    let mut target = BibDatabase::new();
    target.insert(entry_with_key("k1", "article", &[("year", "2020")]));
    let mut source = BibDatabase::new();
    source.insert(entry_with_key(
        "k1",
        "article",
        &[("title", "Filled Title Here"), ("dider_verified", "true")],
    ));
    source.insert(entry_with_key(
        "k2",
        "article",
        &[("title", "Filled Title Here")],
    ));
    let merged = Merger::merge(&source, target);
    assert_eq!(merged.len(), 1, "{merged:?}");
}

#[test]
fn test_fuzzy_match_picks_the_best_candidate() {
    let mut target = BibDatabase::new();
    target.insert(entry_with_key(
        "loose",
        "article",
        &[(
            "title",
            "Distributed Consensus Algorithms in Modern Cloud Networks",
        )],
    ));
    target.insert(entry_with_key(
        "close",
        "article",
        &[(
            "title",
            "Distributed Consensus Algorithms in Modern Cloud Network",
        )],
    ));
    let query = entry_with_key(
        "q",
        "article",
        &[(
            "title",
            "Distributed Consensus Algoritms in Modern Cloud Network",
        )],
    );
    assert_eq!(
        Merger::find_duplicate(&query, &target).unwrap().key,
        "close"
    );
}

#[test]
fn test_keywords_are_united_from_a_verified_duplicate() {
    let mut target = BibDatabase::new();
    target.insert(entry_with_key(
        "k1",
        "article",
        &[("title", "Title One"), ("keywords", "unverified, alpha")],
    ));
    let mut source = BibDatabase::new();
    source.insert(entry_with_key(
        "k1",
        "article",
        &[
            ("title", "Title One"),
            ("keywords", "Beta, alpha"),
            ("dider_verified", "true"),
        ],
    ));
    let merged = Merger::merge(&source, target);
    assert_eq!(merged.get("k1").unwrap().fields["keywords"], "alpha, Beta");
}

#[test]
fn test_foreign_update_notice_is_preserved_as_a_comment_on_merge() {
    let other = "RETRACTION doi:10.1000/ret; for:10.1000/other";
    let mut target = BibDatabase::new();
    target.insert(entry_with_key(
        "k1",
        "article",
        &[("title", "Title One"), ("doi", "10.1000/abc")],
    ));
    let mut source = BibDatabase::new();
    source.insert(entry_with_key(
        "src1",
        "article",
        &[
            ("title", "Title One"),
            ("doi", "10.1000/abc"),
            ("dider_verified", "true"),
            ("dider_update", other),
        ],
    ));
    let merged = Merger::merge(&source, target);
    let entry = merged.get("k1").unwrap();
    assert!(!entry.fields.contains_key("dider_update"));
    let line = format!("% dider: merged [src1] had dider_update = {{{other}}}");
    assert!(entry.leading_comments.contains(&line), "{entry:?}");
}

#[test]
fn test_macro_marker_is_taken_over_when_the_value_already_matches() {
    let mut target = entry_with_key("k1", "article", &[("title", "T"), ("journal", "IPL")]);
    let mut source = entry_with_key("src", "article", &[("title", "T")]);
    source.set_macro_field("journal", "IPL");
    Merger::fill_entry(&mut target, &source);
    assert!(target.is_macro_reference("journal"), "{target:?}");
}

#[test]
fn test_title_match_understands_latex_and_unicode() {
    let mut target = BibDatabase::new();
    target.insert(entry_with_key(
        "k1",
        "article",
        &[("title", "Cafe Lattices")],
    ));
    let query = entry_with_key("q", "article", &[("title", r"\textit{Café} Lattices")]);
    assert_eq!(Merger::find_duplicate(&query, &target).unwrap().key, "k1");
}

#[test]
fn test_fuzzy_match_on_a_repetitive_title() {
    let mut target = BibDatabase::new();
    target.insert(entry_with_key(
        "rep",
        "article",
        &[("title", "Aaa Bbb Aaa Bbb Aaa Bbb Aaa Bbb Aaa Bbb")],
    ));
    let query = entry_with_key(
        "q",
        "article",
        &[("title", "Aaa Bbb Aaa Bbb Aaa Bbb Aaa Bbb Aaa Bbx")],
    );
    assert_eq!(Merger::find_duplicate(&query, &target).unwrap().key, "rep");
}

#[test]
#[ignore = "design question: bibfile merge matches by title across entry types and years (conference vs journal, arXiv vs published), unlike the conservative dedup in bibfile fix; should title-only matches require the same type/year, or is filling a stub intended?"]
fn test_title_match_across_types_and_years_design_question() {
    let mut target = BibDatabase::new();
    target.insert(entry_with_key(
        "conf",
        "inproceedings",
        &[
            ("title", "Foo"),
            ("author", "A. Smith"),
            ("year", "2019"),
            ("booktitle", "CONF"),
        ],
    ));
    let mut source = BibDatabase::new();
    source.insert(entry_with_key(
        "jour",
        "article",
        &[
            ("title", "Foo"),
            ("author", "Smith, A."),
            ("year", "2021"),
            ("journal", "J. ACM"),
            ("dider_verified", "true"),
        ],
    ));
    let merged = Merger::merge(&source, target);
    assert_eq!(
        merged.len(),
        2,
        "conference and journal versions kept apart: {merged:?}"
    );
}

#[test]
fn test_fuzzy_title_match_rejects_conflicting_author_or_year() {
    let mut target = BibDatabase::new();
    target.insert(entry_with_key(
        "ver",
        "article",
        &[
            ("title", "Verified Paper"),
            ("author", "Alice Adams"),
            ("year", "2020"),
        ],
    ));
    target.insert(entry_with_key(
        "rg1",
        "article",
        &[
            ("title", "On Random Graphs I"),
            ("author", "Paul Erdos"),
            ("year", "1959"),
        ],
    ));

    let unv = entry_with_key(
        "unv",
        "article",
        &[
            ("title", "Unverified Paper"),
            ("author", "Carol Clark"),
            ("year", "2022"),
        ],
    );
    assert!(Merger::find_duplicate(&unv, &target).is_none());

    let rg2 = entry_with_key(
        "rg2",
        "article",
        &[
            ("title", "On Random Graphs II"),
            ("author", "Paul Erdos"),
            ("year", "1960"),
        ],
    );
    assert!(Merger::find_duplicate(&rg2, &target).is_none());

    // Matching author and year with a minor typo still matches.
    let typo_same = entry_with_key(
        "rg1_typo",
        "article",
        &[
            ("title", "On Randm Graphs I"),
            ("author", "P. Erdos"),
            ("year", "1959"),
        ],
    );
    assert_eq!(
        Merger::find_duplicate(&typo_same, &target).map(|e| e.key.as_str()),
        Some("rg1")
    );

    // Missing author and year still allows fuzzy title match.
    let typo_bare = entry_with_key("bare", "article", &[("title", "On Randm Graphs I")]);
    assert_eq!(
        Merger::find_duplicate(&typo_bare, &target).map(|e| e.key.as_str()),
        Some("rg1")
    );
}
