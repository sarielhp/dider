use super::*;

fn entry_with(fields: &[(&str, &str)]) -> BibEntry {
    let mut entry = BibEntry::new("k", "article");
    for (name, value) in fields {
        entry.set_field(name, value);
    }
    entry
}

#[test]
fn test_alt_base_parses_numbered_suffixes_only() {
    assert_eq!(alt_base("doi_alt"), Some(("doi", 1)));
    assert_eq!(alt_base("pages_alt2"), Some(("pages", 2)));
    assert_eq!(alt_base("my_field_alt3"), Some(("my_field", 3)));
    for plain in [
        "doi",
        "_alt",
        "doi_alt1",
        "doi_alt0",
        "doi_alt02",
        "doi_alternate",
        "salt",
        "dider_x_alt",
    ] {
        assert_eq!(alt_base(plain), None, "{plain}");
    }
    assert_eq!(alt_field_name("doi", 1), "doi_alt");
    assert_eq!(alt_field_name("doi", 3), "doi_alt3");
    assert_eq!(formatting_base("doi_alt2"), "doi");
    assert_eq!(formatting_base("journal"), "journal");
}

#[test]
fn test_same_value_normalizes_each_kind_of_field() {
    assert!(same_value(
        "doi",
        "https://doi.org/10.1145/ABC",
        "10.1145/abc"
    ));
    assert!(same_value("pages", "12-20", "12 -- 20"));
    assert!(same_value("pages", "12\u{2013}20", "12--20"));
    assert!(
        same_value("pages", "12", "12--20"),
        "first page only agrees"
    );
    assert!(!same_value("pages", "13", "12--20"));
    assert!(same_value("year", "2020", "{2020}"));
    assert!(same_value(
        "title",
        "{L}iterate Programming",
        "Literate programming."
    ));
    assert!(!same_value(
        "title",
        "Literate Programming",
        "Literate Programs"
    ));
    assert!(same_value("volume", "{12}", " 12 "));
    assert!(!same_value("volume", "12", "13"));
}

#[test]
fn test_book_add_dedups_caps_and_merges_sources() {
    let mut book = AltBook::default();
    assert!(book.add("doi", "10.1/a", Some("crossref")));
    assert!(book.add("doi", "10.1/A", Some("dblp")), "new source counts");
    assert!(!book.add("doi", "https://doi.org/10.1/a", Some("dblp")));
    assert!(book.add("doi", "10.1/b", None));
    assert!(book.add("doi", "10.1/c", None));
    assert!(!book.add("doi", "10.1/d", None), "capped");
    let alts = book.alternatives("doi");
    assert_eq!(alts.len(), MAX_ALTERNATIVES);
    assert_eq!(alts[0].value, "10.1/a");
    let sources: Vec<&str> = alts[0].sources.iter().map(String::as_str).collect();
    assert_eq!(sources, vec!["crossref", "dblp"]);
}

#[test]
fn test_write_numbers_fields_and_comments_and_read_round_trips() {
    let mut entry = entry_with(&[("doi", "10.1/own"), ("pages", "1--10")]);
    entry.leading_comments.push("% user note".to_string());
    let mut book = AltBook::default();
    book.add("doi", "10.1/b", Some("openalex"));
    book.add("doi", "10.1/c", Some("crossref"));
    book.add("pages", "1--11", None);
    book.write(&mut entry);
    assert_eq!(entry.fields["doi_alt"], "10.1/b");
    assert_eq!(entry.fields["doi_alt2"], "10.1/c");
    assert_eq!(entry.fields["pages_alt"], "1--11");
    assert_eq!(
        entry.leading_comments,
        vec![
            "% user note",
            "%% dider-enrich: doi_alt from openalex",
            "%% dider-enrich: doi_alt2 from crossref",
        ]
    );
    assert_eq!(AltBook::read(&entry), book);
    let before = entry.clone();
    AltBook::read(&entry).write(&mut entry);
    assert_eq!(entry.fields, before.fields);
    assert_eq!(entry.leading_comments, before.leading_comments);
}

#[test]
fn test_prune_drops_values_equal_to_base_or_wrong_and_renumbers() {
    let mut entry = entry_with(&[
        ("doi", "10.1/own"),
        ("doi_wrong", "10.1/dead"),
        ("doi_alt", "10.1/OWN"),
        ("doi_alt2", "10.1/dead"),
        ("doi_alt3", "10.1/other"),
        ("year", "2020"),
        ("year_alt", "2020"),
    ]);
    entry
        .leading_comments
        .push("%% dider-enrich: doi_alt3 from dblp".to_string());
    entry
        .leading_comments
        .push("%% dider-enrich: year_alt from crossref".to_string());
    let mut book = AltBook::read(&entry);
    book.prune(&entry);
    book.write(&mut entry);
    assert_eq!(unresolved_names(&entry), vec!["doi_alt"]);
    assert_eq!(entry.fields["doi_alt"], "10.1/other");
    assert_eq!(
        entry.leading_comments,
        vec!["%% dider-enrich: doi_alt from dblp"]
    );
}

#[test]
fn test_macro_alternative_stays_a_reference() {
    let mut entry = entry_with(&[("journal", "Foo")]);
    entry.set_macro_field("journal_alt", "DCG");
    let mut book = AltBook::read(&entry);
    book.prune(&entry);
    book.write(&mut entry);
    assert!(entry.is_macro_reference("journal_alt"));
}

#[test]
fn test_absorb_entry_unites_alternatives_of_duplicates() {
    let mut target = entry_with(&[("doi", "10.1/own"), ("doi_alt", "10.1/b")]);
    target
        .leading_comments
        .push("%% dider-enrich: doi_alt from crossref".to_string());
    let mut source = entry_with(&[
        ("doi", "10.1/b"),
        ("doi_alt", "10.1/c"),
        ("doi_alt2", "10.1/own"),
    ]);
    source
        .leading_comments
        .push("%% dider-enrich: doi_alt from dblp".to_string());
    assert!(absorb_entry(&mut target, &source));
    assert_eq!(target.fields["doi_alt"], "10.1/b");
    assert_eq!(target.fields["doi_alt2"], "10.1/c");
    assert!(!target.fields.contains_key("doi_alt3"));
    assert_eq!(
        target.leading_comments,
        vec![
            "%% dider-enrich: doi_alt from crossref",
            "%% dider-enrich: doi_alt2 from dblp",
        ]
    );
    assert!(!absorb_entry(&mut target, &source), "idempotent");
}

#[test]
fn test_lint_reports_alternatives_as_info_only() {
    let mut entry = entry_with(&[
        ("author", "A. Author"),
        ("title", "Title"),
        ("journal", "Journal of Things"),
        ("year", "2001"),
        ("doi", "10.1000/x"),
        ("doi_alt", "10.1000/y"),
        ("year_alt", "2000"),
    ]);
    entry.key = "a01".to_string();
    let mut db = crate::models::BibDatabase::new();
    db.insert(entry);
    let result = crate::linter::Linter::lint(&db, None);
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    assert!(
        result.warnings.iter().all(|w| !w.contains("_alt")),
        "{:?}",
        result.warnings
    );
    assert_eq!(result.infos.len(), 1);
    assert!(result.infos[0].contains("[a01] unresolved alternatives: doi_alt, year_alt"));
}

#[test]
fn test_formatter_places_alternatives_after_their_base_field() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let entry = entry_with(&[
        ("title", "T"),
        ("title_alt", "U"),
        ("year", "2001"),
        ("custom", "c"),
        ("custom_a", "d"),
        ("custom_alt", "e"),
        ("doi", "10.1000/x"),
        ("doi_alt2", "10.1000/z"),
        ("doi_alt", "10.1000/y"),
        ("url", "https://x.org"),
        ("dider_en", "2026-01-01"),
    ]);
    let text = crate::formatter::format_entry(&entry);
    let names: Vec<&str> = text
        .lines()
        .skip(1)
        .filter_map(|l| l.split_whitespace().next())
        .filter(|n| *n != "}")
        .collect();
    assert_eq!(
        names,
        vec![
            "title",
            "title_alt",
            "year",
            "doi",
            "doi_alt",
            "doi_alt2",
            "url",
            "custom",
            "custom_alt",
            "custom_a",
            "dider_en"
        ]
    );
}

#[test]
fn test_merger_fill_unites_alternatives_instead_of_copying() {
    let mut target = entry_with(&[("title", "T"), ("pages", "1--9"), ("pages_alt", "1--10")]);
    let source = entry_with(&[
        ("title", "T"),
        ("doi", "10.1000/x"),
        ("pages", "1--9"),
        ("pages_alt", "2--10"),
    ]);
    crate::merger::Merger::fill_entry(&mut target, &source);
    assert_eq!(target.fields["doi"], "10.1000/x");
    assert_eq!(target.fields["pages_alt"], "1--10");
    assert_eq!(target.fields["pages_alt2"], "2--10");
    let once = target.clone();
    crate::merger::Merger::fill_entry(&mut target, &source);
    assert_eq!(target.fields, once.fields);
}

/// `bibfile merge` skips an unverified duplicate, but still unites its
/// `*_alt` alternatives (and their sources) into the target entry.
#[test]
fn test_merge_keeps_alternatives_of_skipped_unverified_duplicate() {
    let fields = [
        ("title", "Literate Programming"),
        ("year", "1984"),
        ("pages", "97--111"),
    ];
    let mut target_entry = entry_with(&fields);
    target_entry.key = "knuth1984".to_string();
    target_entry.set_field("pages_alt", "97--112");
    target_entry
        .leading_comments
        .push("%% dider-enrich: pages_alt from crossref".to_string());
    let mut target = crate::models::BibDatabase::new();
    target.insert(target_entry);

    let mut dup = entry_with(&fields);
    dup.key = "knuth1984b".to_string();
    dup.set_field("pages_alt", "97-112");
    dup.set_field("year_alt", "1985");
    dup.set_field("note", "not copied from an unverified duplicate");
    dup.leading_comments = vec![
        "%% dider-enrich: pages_alt from dblp".to_string(),
        "%% dider-enrich: year_alt from openalex".to_string(),
    ];
    let mut source = crate::models::BibDatabase::new();
    source.insert(dup);

    let merged = crate::merger::Merger::merge(&source, target);
    assert!(merged.get("knuth1984b").is_none(), "duplicate is skipped");
    let entry = merged.get("knuth1984").unwrap().clone();
    assert_eq!(entry.fields["pages_alt"], "97--112");
    assert_eq!(entry.fields["year_alt"], "1985");
    assert!(!entry.fields.contains_key("pages_alt2"));
    assert!(!entry.fields.contains_key("note"), "only alternatives kept");
    assert!(
        entry
            .leading_comments
            .contains(&"%% dider-enrich: pages_alt from crossref, dblp".to_string()),
        "{:?}",
        entry.leading_comments
    );
    let again = crate::merger::Merger::merge(&source, merged);
    let entry_again = again.get("knuth1984").unwrap();
    assert_eq!(entry_again.fields, entry.fields, "idempotent");
    assert_eq!(entry_again.leading_comments, entry.leading_comments);

    // A duplicate marked as a hallucination contributes nothing.
    let mut bogus = entry_with(&fields);
    bogus.key = "knuth1984c".to_string();
    bogus.set_field("dider_audit", "HALLUCINATION");
    bogus.set_field("volume_alt", "99");
    let mut source = crate::models::BibDatabase::new();
    source.insert(bogus);
    let after = crate::merger::Merger::merge(&source, again.clone());
    assert_eq!(after.get("knuth1984").unwrap().fields, entry.fields);
}
