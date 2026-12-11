#[allow(unused_imports)]
use super::*;
#[allow(unused_imports)]
use crate::commands::refs::{CitationStatus, ResolvedCitation};
#[allow(unused_imports)]
use crate::commands::refs_matcher::resolve_candidate_entry;
#[allow(unused_imports)]
use crate::commands::refs_online::evaluate_doi_match;
#[allow(unused_imports)]
use crate::commands::refs_pipeline::count_cited_references;
#[allow(unused_imports)]
use crate::config::Config;
#[allow(unused_imports)]
use crate::models::BibEntry;
#[allow(unused_imports)]
use crate::pdf_refs_parser::{self, ParsedReference};
#[allow(unused_imports)]
use crate::resolvers::Candidate;
#[allow(unused_imports)]
use std::collections::HashSet;
#[allow(unused_imports)]
use std::path::{Path, PathBuf};

#[test]
fn test_default_output_path() {
    let pdf = Path::new("sub/paper.pdf");
    assert_eq!(
        default_output_path(pdf),
        PathBuf::from("sub/paper_refs.bib")
    );

    let pdf2 = Path::new("paper.pdf");
    assert_eq!(default_output_path(pdf2), PathBuf::from("paper_refs.bib"));
}

#[tokio::test]
async fn test_write_and_append_entries() {
    let temp = tempfile::tempdir().unwrap();
    let target = temp.path().join("out.bib");

    let entries = vec![
        "@article{K1,\n  author = {A},\n}\n".to_string(),
        "@article{K2,\n  author = {B},\n}\n".to_string(),
    ];

    overwrite_to_file(&target, &entries, true).unwrap();
    let read1 = std::fs::read_to_string(&target).unwrap();
    assert!(read1.contains("K1") && read1.contains("K2"));

    let more = vec!["@article{K3,\n  author = {C},\n}\n".to_string()];
    append_to_file(&target, &more, true).unwrap();
    let read2 = std::fs::read_to_string(&target).unwrap();
    assert!(read2.contains("K1") && read2.contains("K3"));
    // The append backed up the state just before it, for `dider undo`.
    let bak = temp.path().join("out.bib.bak");
    assert_eq!(std::fs::read_to_string(&bak).unwrap(), read1);

    // Without `backup`, the undo state is left alone.
    overwrite_to_file(&target, &entries, false).unwrap();
    assert_eq!(std::fs::read_to_string(&bak).unwrap(), read1);
}

#[test]
fn test_overwrite_and_append_create_missing_parent_directory() {
    let temp = tempfile::tempdir().unwrap();
    let entries = vec!["@article{K1,\n  author = {A},\n}\n".to_string()];

    let target = temp.path().join("sub/dir/out.bib");
    overwrite_to_file(&target, &entries, false).unwrap();
    assert!(std::fs::read_to_string(&target).unwrap().contains("K1"));

    let target2 = temp.path().join("other/dir/out.bib");
    append_to_file(&target2, &entries, false).unwrap();
    assert!(std::fs::read_to_string(&target2).unwrap().contains("K1"));
}

#[test]
fn test_overwrite_and_append_to_directory_fail_without_writing() {
    let temp = tempfile::tempdir().unwrap();
    let out_dir = temp.path().join("outdir.bib");
    std::fs::create_dir(&out_dir).unwrap();
    let entries = vec!["@article{K1,\n  author = {A},\n}\n".to_string()];

    assert!(overwrite_to_file(&out_dir, &entries, true).is_err());
    assert!(append_to_file(&out_dir, &entries, true).is_err());
    assert!(out_dir.is_dir());
    assert!(!temp.path().join("outdir.bib.lock").exists());
    assert!(!temp.path().join("outdir.bib.bak").exists());
}

#[tokio::test]
async fn test_format_single_resolved_citation_dblp_verified_no_doi_key() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let cand = Candidate {
        source: "dblp".to_string(),
        title: Some("The Design and Analysis of Computer Algorithms".to_string()),
        authors: vec![
            "Alfred V. Aho".to_string(),
            "John E. Hopcroft".to_string(),
            "Jeffrey D. Ullman".to_string(),
        ],
        year: Some("1974".to_string()),
        publisher: Some("Addison-Wesley".to_string()),
        isbn: Some("0-201-00029-6".to_string()),
        url: None,
        entry_type: Some("Books and Theses".to_string()),
        doi: None,
        ..Default::default()
    };
    let client = reqwest::Client::new();
    let entry = resolve_candidate_entry(&cand, &client).await.unwrap();

    let parsed = pdf_refs_parser::parse_reference(
        "Aho, Hopcroft, Ullman. The Design and Analysis of Computer Algorithms. 1974.",
    );
    let mut citation = ResolvedCitation {
        index: 1,
        parsed,
        status: CitationStatus::VerifiedCanonical {
            source: "dblp".to_string(),
            resolved_title: "The Design and Analysis of Computer Algorithms".to_string(),
            is_preprint: false,
            entry: Some(entry.clone()),
        },
        entry: entry.clone(),
    };

    let config = Config::default();
    let mut used_keys = HashSet::new();
    let (formatted, is_verified) =
        format_single_resolved_citation(&mut citation, &config, &mut used_keys, false, true, false)
            .await;

    assert!(is_verified);
    assert!(!formatted.contains("UNVERIFIED-"));
    assert!(!formatted.contains("unverified"));
    assert!(formatted.contains("@book{"));
    assert!(formatted.contains("Addison-Wesley"));

    let (total, verified) = count_cited_references(&[citation], false);
    assert_eq!(total, 1);
    assert_eq!(verified, 1);
}

#[tokio::test]
async fn test_techreport_matching_published_doi_receives_canonical_upgrade() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let raw = "A. C. Yao, A lower bound to finding convex hulls, Tech. Rep. STAN-CS-79-733, Stanford University, 1979.";
    let parsed = pdf_refs_parser::parse_reference(raw);
    assert!(parsed.is_informal);

    let mut canonical = BibEntry::new("y-lbfch-81", "article");
    canonical.fields.insert(
        "title".to_string(),
        "A Lower Bound to Finding Convex Hulls".to_string(),
    );
    canonical
        .fields
        .insert("author".to_string(), "Andrew Chi-Chih Yao".to_string());
    canonical
        .fields
        .insert("journal".to_string(), "Journal of the ACM".to_string());
    canonical
        .fields
        .insert("volume".to_string(), "28".to_string());
    canonical
        .fields
        .insert("number".to_string(), "4".to_string());
    canonical
        .fields
        .insert("pages".to_string(), "715-724".to_string());
    canonical
        .fields
        .insert("year".to_string(), "1981".to_string());
    canonical
        .fields
        .insert("doi".to_string(), "10.1145/322276.322289".to_string());

    let status = evaluate_doi_match("10.1145/322276.322289", canonical, &parsed);
    let upgraded_entry = match status {
        CitationStatus::VerifiedCanonical {
            ref entry,
            ref source,
            is_preprint,
            ..
        } => {
            assert_eq!(source, "doi");
            assert!(!is_preprint);
            entry.clone().unwrap()
        }
        _ => panic!("Expected VerifiedCanonical status"),
    };

    assert_eq!(upgraded_entry.entry_type, "article");
    assert_eq!(
        upgraded_entry.fields.get("journal").unwrap(),
        "Journal of the ACM"
    );
    assert_eq!(upgraded_entry.fields.get("year").unwrap(), "1981");
    assert!(!upgraded_entry.key.starts_with("UNVERIFIED-"));
    assert!(!upgraded_entry.fields.contains_key("keywords"));
    assert!(!upgraded_entry.fields.contains_key("note"));

    let dider_note = upgraded_entry.fields.get("dider_note").unwrap();
    assert!(dider_note.starts_with("Originally cited as:"));
    assert!(dider_note.contains("Upgraded to canonical publication via doi."));

    let mut citation = ResolvedCitation {
        index: 1,
        parsed,
        status,
        entry: upgraded_entry,
    };

    let config = Config::default();
    let mut used_keys = HashSet::new();
    let (formatted, is_verified) =
        format_single_resolved_citation(&mut citation, &config, &mut used_keys, true, true, false)
            .await;

    assert!(is_verified);
    assert!(!formatted.contains("UNVERIFIED-"));
    assert!(!formatted.contains("keywords = {unverified}"));
    assert!(!formatted.contains("UNVERIFIED REFERENCE"));
    assert!(formatted.contains("dider_note"));
    assert!(formatted.contains("Originally cited as:"));
    assert!(formatted.contains("Upgraded to canonical"));
    assert!(formatted.contains("@article{"));
}

#[tokio::test]
async fn test_unverified_entries_use_dider_note_and_no_keywords() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let raw = "[1] Smith, J. (2022). Quantum Graph Automata. Nature Physics.";
    let parsed = pdf_refs_parser::parse_reference(raw);
    let entry = parsed.synthesize_entry();

    assert_eq!(entry.key, "UNVERIFIED-Smith2022");
    assert!(!entry.fields.contains_key("keywords"));
    assert!(!entry.fields.contains_key("note"));
    assert_eq!(
        entry.fields.get("dider_note").unwrap(),
        &format!("Unverified reference: \"{}\"", raw)
    );

    let mut citation = ResolvedCitation {
        index: 1,
        parsed,
        status: CitationStatus::OfflineFallback,
        entry,
    };

    let config = Config::default();
    let mut used_keys = HashSet::new();
    let (formatted, is_verified) =
        format_single_resolved_citation(&mut citation, &config, &mut used_keys, true, true, false)
            .await;

    assert!(!is_verified);
    assert!(formatted.contains("UNVERIFIED-"));
    assert!(formatted.contains("dider_note"));
    assert!(
        formatted.contains("Unverified (offline)"),
        "offline runs must label the note as unchecked: {formatted}"
    );
    assert!(!formatted.contains("keywords"));
    assert!(!formatted.contains("note = {UNVERIFIED REFERENCE"));
}

#[tokio::test]
async fn test_format_single_resolved_citation_promotes_unverified_entry_on_enrichment() {
    let raw = "[1] Smith, J. (2022). Quantum Graph Automata.";
    let parsed = pdf_refs_parser::parse_reference(raw);
    let mut entry = parsed.synthesize_entry();

    let mut is_verified = false;
    entry
        .fields
        .insert("doi".to_string(), "10.1038/s41567-022-001".to_string());
    entry
        .fields
        .insert("journal".to_string(), "Nature Physics".to_string());

    promote_enriched_citation(&mut entry, &mut is_verified, true, &parsed);

    assert!(is_verified);
    let dider_note = entry.fields.get("dider_note").unwrap();
    assert!(dider_note.starts_with("Originally cited as:"));
    assert!(dider_note.contains("Upgraded to canonical publication via crossref."));

    let key = determine_key_candidate(&entry, &CitationStatus::OfflineFallback, is_verified);
    assert!(!key.starts_with("UNVERIFIED-"));
    assert!(!key.is_empty());
}

#[test]
fn test_promote_requires_actual_enrichment_not_just_a_doi() {
    let raw = "[1] Smith, J. (2022). Quantum Graph Automata.";
    let parsed = pdf_refs_parser::parse_reference(raw);
    let mut entry = parsed.synthesize_entry();
    entry
        .fields
        .insert("doi".to_string(), "10.1038/s41567-022-001".to_string());
    entry
        .fields
        .insert("url".to_string(), "https://dblp.org/rec/x".to_string());

    let mut is_verified = false;
    promote_enriched_citation(&mut entry, &mut is_verified, false, &parsed);
    assert!(
        !is_verified,
        "a DOI copied from the PDF text is not registry provenance"
    );
    assert!(
        !entry
            .fields
            .get("dider_note")
            .is_some_and(|n| n.contains("Upgraded to canonical"))
    );
}

#[tokio::test]
async fn test_format_single_resolved_citation_offline_is_not_promoted() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let raw = "[1] Smith, J. (2022). Quantum Graph Automata.";
    let parsed = pdf_refs_parser::parse_reference(raw);
    let mut entry = parsed.synthesize_entry();
    entry
        .fields
        .insert("doi".to_string(), "10.1038/s41567-022-001".to_string());

    let mut citation = ResolvedCitation {
        index: 1,
        parsed: parsed.clone(),
        status: CitationStatus::OfflineFallback,
        entry,
    };

    let config = Config::default();
    let mut used_keys = HashSet::new();
    let (formatted, verified_result) =
        format_single_resolved_citation(&mut citation, &config, &mut used_keys, true, true, false)
            .await;

    assert!(!verified_result);
    assert!(matches!(citation.status, CitationStatus::OfflineFallback));
    assert!(formatted.contains("UNVERIFIED-"));
    assert!(formatted.contains("Unverified (offline)"), "{formatted}");
    assert!(!formatted.contains("Upgraded to canonical publication"));
    assert_eq!(
        unverified_note(&parsed, true),
        format!("Unverified (offline): \"{raw}\" was not checked against any registry.")
    );
    assert_eq!(
        unverified_note(&parsed, false),
        format!("Unverified reference: \"{raw}\"")
    );
}

#[tokio::test]
async fn test_write_resolved_entries_offline_does_not_fabricate_verification() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let raw = "[1] Jaeschke, G. (1981). Reciprocal Hashing.";
    let parsed = pdf_refs_parser::parse_reference(raw);
    let mut entry = parsed.synthesize_entry();
    entry
        .fields
        .insert("doi".to_string(), "10.1145/358790.358797".to_string());

    let mut resolved = vec![ResolvedCitation {
        index: 1,
        parsed,
        status: CitationStatus::OfflineFallback,
        entry,
    }];

    let temp = tempfile::tempdir().unwrap();
    let pdf_path = temp.path().join("dummy.pdf");
    let out_path = temp.path().join("dummy_refs.bib");

    let opts = WriteResolvedOptions {
        append: false,
        stdout: false,
        no_enrich: true,
        offline: true,
        no_ai: true,
        backup: true,
    };
    write_resolved_entries(
        &mut resolved,
        Some(out_path.to_str().unwrap()),
        &pdf_path,
        opts,
    )
    .await
    .unwrap();

    let (total, verified) = count_cited_references(&resolved, false);
    assert_eq!(total, 1);
    assert_eq!(verified, 0, "offline runs cannot verify anything");
    assert!(matches!(
        resolved[0].status,
        CitationStatus::OfflineFallback
    ));
    let written = std::fs::read_to_string(&out_path).unwrap();
    assert!(written.contains("Unverified (offline)"), "{written}");
    assert!(!written.contains("Upgraded to canonical publication via crossref"));
}

fn hand_entry(key: &str, title: &str, author: &str, year: &str, doi: Option<&str>) -> BibEntry {
    let mut entry = BibEntry::new(key, "article");
    entry.set_field("author", author);
    entry.set_field("title", title);
    entry.set_field("year", year);
    if let Some(doi) = doi {
        entry.set_field("doi", doi);
    }
    entry
}

fn hand_verified(entry: &BibEntry) -> CitationStatus {
    CitationStatus::VerifiedCanonical {
        source: "crossref".to_string(),
        resolved_title: entry.fields.get("title").cloned().unwrap_or_default(),
        is_preprint: false,
        entry: Some(entry.clone()),
    }
}

fn hand_resolved(
    index: usize,
    parsed_key: Option<&str>,
    entry: BibEntry,
    status: CitationStatus,
) -> ResolvedCitation {
    let parsed = ParsedReference {
        raw: format!(
            "{}. {}.",
            entry.fields.get("author").cloned().unwrap_or_default(),
            entry.fields.get("title").cloned().unwrap_or_default()
        ),
        key: parsed_key.map(str::to_string),
        authors: entry.fields.get("author").cloned(),
        year: entry.fields.get("year").cloned(),
        title: entry.fields.get("title").cloned(),
        doi: entry.fields.get("doi").cloned(),
        ..Default::default()
    };
    ResolvedCitation {
        index,
        parsed,
        status,
        entry,
    }
}

fn formatted_key(formatted: &str) -> String {
    let open = formatted.find('{').expect("formatted entry header");
    let comma = formatted[open..]
        .find(',')
        .map(|p| open + p)
        .expect("key comma");
    formatted[open + 1..comma].to_string()
}

fn writer_opts(append: bool, stdout: bool) -> WriteResolvedOptions {
    WriteResolvedOptions {
        append,
        stdout,
        no_enrich: true,
        offline: true,
        no_ai: true,
        backup: true,
    }
}

#[tokio::test]
async fn explicit_keys_colliding_case_insensitively_get_suffixes() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let config = Config::default();
    let mut used_keys = HashSet::new();
    let mut keys = Vec::new();
    for (parsed_key, title) in [
        ("Smith2020", "Quantum Graphs"),
        ("smith2020", "Quantum Geometry"),
        ("SMITH2020", "Quantum Groups"),
    ] {
        let entry = hand_entry("placeholder", title, "John Smith", "2020", None);
        let mut citation = hand_resolved(1, Some(parsed_key), entry.clone(), hand_verified(&entry));
        let (formatted, verified) = format_single_resolved_citation(
            &mut citation,
            &config,
            &mut used_keys,
            true,
            true,
            false,
        )
        .await;
        assert!(verified);
        keys.push(formatted_key(&formatted));
    }
    assert_eq!(keys[0], "Smith2020");
    assert_eq!(keys[1].to_lowercase(), "smith2020a");
    assert_eq!(keys[2].to_lowercase(), "smith2020b");
}

#[tokio::test]
async fn generated_key_colliding_case_insensitively_with_used_key_gets_suffix() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let config = Config::default();
    let entry = hand_entry("placeholder", "Quantum Graphs", "John Smith", "2020", None);
    let mut used_keys: HashSet<String> = ["S-QG-20".to_string()].into_iter().collect();
    let mut citation = hand_resolved(1, None, entry.clone(), hand_verified(&entry));
    let (formatted, verified) =
        format_single_resolved_citation(&mut citation, &config, &mut used_keys, true, true, false)
            .await;
    assert!(verified);
    assert_eq!(formatted_key(&formatted).to_lowercase(), "s-qg-20a");
}

#[tokio::test]
async fn empty_or_invalid_explicit_key_falls_back_to_generated_key() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let config = Config::default();
    for explicit in ["", "  ", "bad key,2020"] {
        let entry = hand_entry("placeholder", "Quantum Graphs", "John Smith", "2020", None);
        let mut citation = hand_resolved(1, Some(explicit), entry.clone(), hand_verified(&entry));
        let mut used_keys = HashSet::new();
        let (formatted, _) = format_single_resolved_citation(
            &mut citation,
            &config,
            &mut used_keys,
            true,
            true,
            false,
        )
        .await;
        assert_eq!(
            formatted_key(&formatted).to_lowercase(),
            "s-qg-20",
            "explicit={explicit:?} formatted={formatted}"
        );
    }
}

#[tokio::test]
async fn write_append_skips_doi_duplicate_keeps_macros_and_is_idempotent() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let temp = tempfile::tempdir().unwrap();
    let target = temp.path().join("out.bib");
    let pdf_path = temp.path().join("paper.pdf");
    let original = "@string{IPL = {Inform. Process. Lett.}}\n\n\
        @article{existing2020,\n  author = {John Smith},\n  title = {Quantum Graphs},\n\
        \x20 doi = {10.1000/qg},\n  journal = IPL,\n}\n";
    std::fs::write(&target, original).unwrap();

    fn make_resolved() -> Vec<ResolvedCitation> {
        let dup = hand_entry(
            "dupkey2020",
            "Quantum Graphs",
            "John Smith",
            "2020",
            Some("10.1000/QG"),
        );
        let novel = hand_entry(
            "placeholder",
            "A Novel Topology Paper",
            "Ada Lovelace",
            "2021",
            Some("10.1000/novel"),
        );
        vec![
            hand_resolved(1, Some("dupkey2020"), dup.clone(), hand_verified(&dup)),
            hand_resolved(2, None, novel.clone(), hand_verified(&novel)),
        ]
    }

    let out_str = target.to_string_lossy().to_string();
    let mut first = make_resolved();
    write_resolved_entries(
        &mut first,
        Some(&out_str),
        &pdf_path,
        writer_opts(true, false),
    )
    .await
    .unwrap();
    let after_first = std::fs::read_to_string(&target).unwrap();
    assert_eq!(
        after_first.matches("@string{IPL").count(),
        1,
        "{after_first}"
    );
    assert_eq!(after_first.matches("Quantum Graphs").count(), 1);
    assert_eq!(after_first.matches("A Novel Topology Paper").count(), 1);
    assert_eq!(crate::parser::parse_bib(&after_first).unwrap().len(), 2);
    assert!(
        after_first.find("existing2020").unwrap()
            < after_first.find("Novel Topology").unwrap_or(usize::MAX),
        "existing entries keep their place, new ones append in order: {after_first}"
    );
    let bak = temp.path().join("out.bib.bak");
    assert_eq!(std::fs::read_to_string(&bak).unwrap(), original);

    let mut second = make_resolved();
    write_resolved_entries(
        &mut second,
        Some(&out_str),
        &pdf_path,
        writer_opts(true, false),
    )
    .await
    .unwrap();
    assert_eq!(std::fs::read_to_string(&target).unwrap(), after_first);
    assert_eq!(
        std::fs::read_to_string(&bak).unwrap(),
        original,
        "a second, no-op append must not overwrite the one backup"
    );
}

#[tokio::test]
async fn write_append_skips_title_author_duplicate_but_suffixes_distinct_key_collision() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let temp = tempfile::tempdir().unwrap();
    let target = temp.path().join("out.bib");
    let pdf_path = temp.path().join("paper.pdf");
    let original = "@article{S-QG-20,\n  author = {John Smith},\n  title = {Quantum Graphs},\n  year = {2020}\n}\n";
    std::fs::write(&target, original).unwrap();

    let dup = hand_entry("otherkey", "Quantum Graphs", "John Smith", "2020", None);
    // Same author/title-initials/year as the existing entry, hence the same
    // generated key, but a different work (different title words and DOI).
    let distinct = hand_entry(
        "placeholder",
        "Quilts Galore",
        "John Smith",
        "2020",
        Some("10.1000/gardens"),
    );
    let mut resolved = vec![
        hand_resolved(1, Some("otherkey"), dup.clone(), hand_verified(&dup)),
        hand_resolved(2, None, distinct.clone(), hand_verified(&distinct)),
    ];
    let out_str = target.to_string_lossy().to_string();
    write_resolved_entries(
        &mut resolved,
        Some(&out_str),
        &pdf_path,
        writer_opts(true, false),
    )
    .await
    .unwrap();

    let content = std::fs::read_to_string(&target).unwrap();
    let db = crate::parser::parse_bib(&content).unwrap();
    assert_eq!(db.len(), 2, "{content}");
    assert_eq!(content.matches("Quantum Graphs").count(), 1);
    assert!(db.get("S-QG-20").is_some(), "{content}");
    let suffixed = db
        .entries
        .iter()
        .find(|e| e.key.eq_ignore_ascii_case("s-qg-20a"))
        .unwrap_or_else(|| panic!("distinct work should be suffixed: {content}"));
    assert_eq!(
        suffixed.fields.get("title").map(String::as_str),
        Some("Quilts Galore")
    );
}

#[tokio::test]
async fn write_append_to_unparsable_target_fails_without_touching_it() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let temp = tempfile::tempdir().unwrap();
    let target = temp.path().join("out.bib");
    let pdf_path = temp.path().join("paper.pdf");
    let original = "@misc{Key}\n@article{foo,\n  title = {X},\n  year = 2000\n}\n";
    std::fs::write(&target, original).unwrap();
    let entry = hand_entry("k1", "New Paper", "Ada Lovelace", "2021", None);
    let mut resolved = vec![hand_resolved(1, None, entry.clone(), hand_verified(&entry))];
    let out_str = target.to_string_lossy().to_string();
    let err = write_resolved_entries(
        &mut resolved,
        Some(&out_str),
        &pdf_path,
        writer_opts(true, false),
    )
    .await
    .unwrap_err()
    .to_string();
    assert!(err.contains("malformed") || err.contains("Key"), "{err}");
    assert_eq!(std::fs::read_to_string(&target).unwrap(), original);
    assert!(!temp.path().join("out.bib.bak").exists());
}

#[tokio::test]
async fn write_overwrite_preserves_input_order_with_unicode_and_long_titles() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let temp = tempfile::tempdir().unwrap();
    let target = temp.path().join("nested/out.bib");
    let pdf_path = temp.path().join("paper.pdf");
    std::fs::create_dir_all(target.parent().unwrap()).unwrap();
    std::fs::write(&target, "@article{old2000,\n  title = {Old Entry}\n}\n").unwrap();
    let long_title = format!(
        "École {}",
        "Très Long Title About Quantum Graphs. ".repeat(20)
    );
    let titles = [
        "Zebra Crossing Paper",
        long_title.as_str(),
        "Alpha Final Paper",
    ];
    let mut resolved = Vec::new();
    for (i, title) in titles.iter().enumerate() {
        let entry = hand_entry(
            &format!("k{}", i + 1),
            title,
            "John Smith",
            "2020",
            Some(&format!("10.1000/t{}", i + 1)),
        );
        resolved.push(hand_resolved(
            i + 1,
            Some(&format!("k{}", i + 1)),
            entry.clone(),
            hand_verified(&entry),
        ));
    }
    let out_str = target.to_string_lossy().to_string();
    write_resolved_entries(
        &mut resolved,
        Some(&out_str),
        &pdf_path,
        writer_opts(false, false),
    )
    .await
    .unwrap();
    let content = std::fs::read_to_string(&target).unwrap();
    let db = crate::parser::parse_bib(&content).unwrap();
    assert_eq!(db.len(), 3, "{content}");
    assert!(
        !content.contains("old2000"),
        "overwrite replaces the old file: {content}"
    );
    assert_eq!(db.entries[0].key, "k1");
    assert_eq!(db.entries[1].key, "k2");
    assert_eq!(db.entries[2].key, "k3");
}

#[tokio::test]
async fn write_zero_references_does_not_panic() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let temp = tempfile::tempdir().unwrap();
    let pdf_path = temp.path().join("paper.pdf");
    let mut empty: Vec<ResolvedCitation> = Vec::new();
    let result = write_resolved_entries(&mut empty, None, &pdf_path, writer_opts(false, true))
        .await
        .unwrap();
    assert!(result.is_none());

    let target = temp.path().join("empty_refs.bib");
    let out_str = target.to_string_lossy().to_string();
    let mut empty: Vec<ResolvedCitation> = Vec::new();
    let written = write_resolved_entries(
        &mut empty,
        Some(&out_str),
        &pdf_path,
        writer_opts(false, false),
    )
    .await
    .unwrap();
    assert_eq!(written, Some(target.clone()));
    assert_eq!(std::fs::read_to_string(&target).unwrap(), "");
}
