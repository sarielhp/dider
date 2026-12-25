use super::*;
use crate::parser::Engine;

fn knuth_entry() -> BibEntry {
    let mut entry = BibEntry::new("knuth1984", "article");
    entry.set_field("author", "Donald E. Knuth");
    entry.set_field("title", "Literate Programming");
    entry.set_field("journal", "The Computer Journal");
    entry.set_field("year", "1984");
    entry.set_field("volume", "27");
    entry.set_field("pages", "97--111");
    entry.set_field("doi", "10.1093/comjnl/27.2.97");
    entry
}

fn cand(source: &str) -> Candidate {
    Candidate {
        source: source.to_string(),
        title: Some("Literate programming".to_string()),
        authors: vec!["Knuth, Donald E.".to_string()],
        year: Some("1984".to_string()),
        doi: Some("10.1093/COMJNL/27.2.97".to_string()),
        pages: Some("97-111".to_string()),
        volume: Some("27".to_string()),
        ..Default::default()
    }
}

#[test]
fn test_agreeing_candidates_record_nothing() {
    let mut entry = knuth_entry();
    let before = entry.clone();
    let considered = vec![(cand("crossref"), 0.97), (cand("dblp"), 0.95)];
    assert!(record_alternatives(&mut entry, &considered, 0.82).is_empty());
    assert_eq!(entry.fields, before.fields);
    assert!(entry.leading_comments.is_empty());
}

#[test]
fn test_conflicting_values_become_alternatives_and_base_is_kept() {
    let mut entry = knuth_entry();
    let mut other = cand("openalex");
    other.doi = Some("https://doi.org/10.1145/999.1000".to_string());
    other.pages = Some("97\u{2013}112".to_string());
    other.year = Some("1983".to_string());
    let mut third = cand("crossref");
    third.pages = Some("97--112".to_string());
    let considered = vec![(cand("dblp"), 0.99), (other, 0.90), (third, 0.88)];

    let changed = record_alternatives(&mut entry, &considered, 0.82);
    assert_eq!(changed, vec!["doi_alt", "pages_alt", "year_alt"]);
    assert_eq!(entry.fields["doi"], "10.1093/comjnl/27.2.97");
    assert_eq!(entry.fields["doi_alt"], "10.1145/999.1000");
    assert_eq!(entry.fields["pages"], "97--111");
    assert_eq!(entry.fields["pages_alt"], "97--112");
    assert_eq!(entry.fields["year_alt"], "1983");
    assert!(
        entry
            .leading_comments
            .contains(&"%% dider-enrich: pages_alt from crossref, openalex".to_string())
    );

    let snapshot = (entry.fields.clone(), entry.leading_comments.clone());
    assert!(record_alternatives(&mut entry, &considered, 0.82).is_empty());
    assert_eq!(
        (entry.fields.clone(), entry.leading_comments.clone()),
        snapshot
    );
}

#[test]
fn test_missing_value_from_near_miss_is_an_alternative() {
    let mut entry = knuth_entry();
    entry.fields.remove("doi");
    let near = cand("crossref");
    let considered = vec![(near.clone(), 0.75)];
    assert_eq!(
        record_alternatives(&mut entry, &considered, 0.82),
        vec!["doi_alt"]
    );
    assert_eq!(entry.fields["doi_alt"], "10.1093/COMJNL/27.2.97");
    assert!(
        !entry.fields.contains_key("doi"),
        "never written as the value"
    );

    let mut far = entry.clone();
    far.fields.remove("doi_alt");
    far.leading_comments.clear();
    assert!(record_alternatives(&mut far, &[(near, 0.70)], 0.82).is_empty());
}

#[test]
fn test_near_miss_with_other_authors_is_ignored() {
    let mut entry = knuth_entry();
    let mut stranger = cand("crossref");
    stranger.authors = vec!["Alan Turing".to_string()];
    stranger.doi = Some("10.1000/other".to_string());
    assert!(record_alternatives(&mut entry, &[(stranger.clone(), 0.78)], 0.82).is_empty());
    assert!(
        record_alternatives(&mut entry, &[(stranger, 0.85)], 0.82).is_empty(),
        "a candidate whose authors disagree is not the same work, \
         however its score was produced"
    );
}

#[test]
fn test_preprint_and_published_versions_do_not_conflict() {
    let mut entry = knuth_entry();
    let mut preprint = cand("arxiv");
    preprint.doi = Some("10.48550/arXiv.1234.5678".to_string());
    preprint.year = Some("1983".to_string());
    assert!(record_alternatives(&mut entry, &[(preprint, 0.95)], 0.82).is_empty());

    let mut arxiv_entry = knuth_entry();
    arxiv_entry.set_field("doi", "10.48550/arXiv.1234.5678");
    assert!(record_alternatives(&mut arxiv_entry, &[(cand("crossref"), 0.95)], 0.82).is_empty());
}

#[test]
fn test_conference_sibling_of_journal_entry_is_another_version() {
    let mut entry = knuth_entry();
    let mut conference = cand("dblp");
    conference.entry_type = Some("inproceedings".to_string());
    conference.booktitle = Some("Proc. Symposium".to_string());
    conference.doi = Some("10.1000/conf".to_string());
    conference.year = Some("1983".to_string());
    assert!(record_alternatives(&mut entry, &[(conference.clone(), 0.97)], 0.82).is_empty());

    conference.source = OWN_DOI_SOURCE.to_string();
    assert_eq!(
        record_alternatives(&mut entry, &[(conference, 0.97)], 0.82),
        vec!["doi_alt", "year_alt"],
        "the entry's own DOI record is always compared"
    );
}

#[test]
fn test_year_and_title_need_a_base_value() {
    let mut entry = knuth_entry();
    entry.fields.remove("year");
    let mut other = cand("crossref");
    other.year = Some("1983".to_string());
    assert!(record_alternatives(&mut entry, &[(other, 0.95)], 0.82).is_empty());
    assert!(!entry.fields.contains_key("year_alt"));
}

#[test]
fn test_macro_reference_fields_are_never_compared() {
    let mut entry = knuth_entry();
    entry.set_macro_field("volume", "VOLMACRO");
    assert!(record_alternatives(&mut entry, &[(cand("crossref"), 0.95)], 0.82).is_empty());
    assert!(entry.is_macro_reference("volume"));
}

#[test]
fn test_title_alternative_ignores_case_and_markup() {
    let mut entry = knuth_entry();
    let mut longer = cand("crossref");
    longer.title = Some("Literate Programming: A Retrospective".to_string());
    assert_eq!(
        record_alternatives(&mut entry, &[(longer, 0.90)], 0.82),
        vec!["title_alt"]
    );
    assert_eq!(
        entry.fields["title_alt"],
        "Literate Programming: A Retrospective"
    );
}

/// The written file is identical under both parsers, formats idempotently,
/// keeps `@string` definitions, and a rerun adds nothing.
#[test]
fn test_alternatives_survive_format_round_trip_with_both_parsers() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let mut entry = knuth_entry();
    entry.set_macro_field("journal", "CJ");
    entry
        .leading_comments
        .push("% checked against the printed copy".to_string());
    let mut other = cand("openalex");
    other.doi = Some("10.1002/(SICI)1097-0258(19980430)17:8<857::AID-SIM777>3.0.CO;2-E".into());
    other.pages = Some("97--112".to_string());
    record_alternatives(&mut entry, &[(other.clone(), 0.9)], 0.82);

    let mut db = crate::models::BibDatabase::new();
    db.macros
        .push(("CJ".to_string(), "The Computer Journal".to_string()));
    db.macros
        .push(("UNUSED".to_string(), "Never cited".to_string()));
    db.insert(entry);
    let text = crate::formatter::format_bibliography(&db);
    assert!(text.contains("@string{UNUSED"), "{text}");
    let doi_pos = text.find("  doi ").unwrap();
    let alt_pos = text.find("  doi_alt ").unwrap();
    let pages_alt_pos = text.find("  pages_alt ").unwrap();
    assert!(text.find("  pages ").unwrap() < pages_alt_pos && pages_alt_pos < doi_pos);
    assert!(doi_pos < alt_pos && alt_pos < text.find("  url").unwrap_or(usize::MAX));

    for engine in [Engine::Nom, Engine::Biblatex] {
        let mut parsed = engine.parse(&text).unwrap();
        assert_eq!(
            crate::formatter::format_bibliography(&parsed),
            text,
            "{engine:?}"
        );
        let rerun = record_alternatives(&mut parsed.entries[0], &[(other.clone(), 0.9)], 0.82);
        assert!(rerun.is_empty(), "{engine:?}: {rerun:?}");
        assert_eq!(
            crate::formatter::format_bibliography(&parsed),
            text,
            "{engine:?}"
        );
    }
}

#[test]
fn test_venue_mismatch_candidate_contributes_no_alternatives() {
    let mut entry = knuth_entry();
    let mut other = cand("crossref");
    other.journal = Some("Nature".to_string());
    other.pages = Some("1--2".to_string());
    other.doi = Some("10.1000/elsewhere".to_string());
    assert!(
        record_alternatives(&mut entry, &[(other, 0.95)], 0.82).is_empty(),
        "a clearly different venue is another work, not an alternative"
    );
}

#[test]
fn test_unrelated_candidates_contribute_no_alternatives() {
    // The observed import: a made-up Doe entry gained year alternatives
    // 2016/2020/2024 from unrelated hits. Scores are the real Matcher
    // scores for these hand-built candidates, as the enricher computes.
    let mut entry = BibEntry::new("d-ttw-19", "article");
    entry.set_field("author", "Jane Doe");
    entry.set_field("title", "Test Title Words");
    entry.set_field("journal", "Journal");
    entry.set_field("year", "2019");
    let before = entry.fields.clone();
    let mut considered = Vec::new();
    for year in ["2016", "2020", "2024"] {
        let cand = Candidate {
            source: "crossref".to_string(),
            title: Some("Test Title Words".to_string()),
            authors: vec!["John Doe".to_string()],
            year: Some(year.to_string()),
            doi: Some(format!("10.1000/example-{year}")),
            journal: Some("Journal of Examples".to_string()),
            volume: Some("7".to_string()),
            pages: Some("1--10".to_string()),
            ..Default::default()
        };
        let score = crate::matcher::Matcher::score(&entry, &cand);
        considered.push((cand, score));
    }
    assert!(record_alternatives(&mut entry, &considered, 0.82).is_empty());
    assert_eq!(entry.fields, before, "no *_alt field from unrelated hits");
}

#[test]
fn test_far_year_candidate_contributes_no_alternatives() {
    let mut entry = knuth_entry();
    let mut other = cand("crossref");
    other.year = Some("1979".to_string());
    other.doi = Some("10.1000/elsewhere".to_string());
    assert!(
        record_alternatives(&mut entry, &[(other.clone(), 0.95)], 0.82).is_empty(),
        "a five-year gap is another work, not a year alternative"
    );
    let mut near = other;
    near.year = Some("1983".to_string());
    assert_eq!(
        record_alternatives(&mut entry, &[(near, 0.95)], 0.82),
        vec!["doi_alt", "year_alt"],
        "a one-year gap on the same title and author stays an alternative"
    );
}

/// A candidate whose DOI doi.org could not check (unreachable) is left for a
/// later run; a DOI doi.org does not resolve is stripped, the rest kept.
#[test]
fn test_apply_doi_status_drops_unchecked_and_strips_dead() {
    let cand = |source: &str, doi: Option<&str>| {
        let c = Candidate {
            source: source.to_string(),
            pages: Some("1--2".to_string()),
            doi: doi.map(str::to_string),
            ..Default::default()
        };
        (c, 0.9)
    };
    let mut considered = vec![
        cand("crossref", Some("https://doi.org/10.1000/LIVE")),
        cand("dblp", Some("10.1000/dead")),
        cand("arxiv", Some("10.1000/unchecked")),
        cand("zbmath", None),
    ];
    let status: HashMap<String, Option<bool>> = [
        ("10.1000/live".to_string(), Some(true)),
        ("10.1000/dead".to_string(), Some(false)),
        ("10.1000/unchecked".to_string(), None),
    ]
    .into_iter()
    .collect();
    apply_doi_status(&mut considered, &status);
    let summary: Vec<(&str, Option<&str>)> = considered
        .iter()
        .map(|(c, _)| (c.source.as_str(), c.doi.as_deref()))
        .collect();
    assert_eq!(
        summary,
        vec![
            ("crossref", Some("https://doi.org/10.1000/LIVE")),
            ("dblp", None),
            ("zbmath", None),
        ]
    );
}

#[test]
fn test_authors_disagree_checks_all_candidate_authors() {
    let mut entry = BibEntry::new("jones2020", "article");
    entry
        .fields
        .insert("title".to_string(), "Shared Paper Title".to_string());
    entry
        .fields
        .insert("author".to_string(), "Bob Jones".to_string());
    entry.fields.insert("year".to_string(), "2020".to_string());
    entry
        .fields
        .insert("journal".to_string(), "J. Test".to_string());

    let mut multi_author_cand = Candidate {
        source: "crossref".to_string(),
        title: Some("Shared Paper Title".to_string()),
        authors: vec!["Alice Smith".to_string(), "Bob Jones".to_string()],
        year: Some("2020".to_string()),
        journal: Some("J. Test".to_string()),
        doi: Some("10.1000/shared".to_string()),
        ..Default::default()
    };
    assert_eq!(
        record_alternatives(&mut entry, &[(multi_author_cand.clone(), 0.92)], 0.82),
        vec!["doi_alt"]
    );

    multi_author_cand.authors = vec!["Carol Clark".to_string(), "Dan Davis".to_string()];
    let mut entry2 = BibEntry::new("jones2020", "article");
    entry2.fields = entry.fields.clone();
    entry2.fields.remove("doi_alt");
    assert!(record_alternatives(&mut entry2, &[(multi_author_cand, 0.92)], 0.82).is_empty());
}
