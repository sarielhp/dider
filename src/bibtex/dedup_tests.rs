use super::*;

fn entry(key: &str, ty: &str, fields: &[(&str, &str)]) -> BibEntry {
    let mut e = BibEntry::new(key, ty);
    for (k, v) in fields {
        e.set_field(k, v);
    }
    e
}

fn db_of(entries: Vec<BibEntry>) -> BibDatabase {
    let mut db = BibDatabase::new();
    for e in entries {
        db.insert(e);
    }
    db
}

fn keys(db: &BibDatabase) -> Vec<&str> {
    db.iter().map(|e| e.key.as_str()).collect()
}

#[test]
fn removes_same_doi_and_fills_fields() {
    let mut db = db_of(vec![
        entry("a", "article", &[("title", "Foo"), ("doi", "10.1/X")]),
        entry(
            "b",
            "misc",
            &[("doi", "https://doi.org/10.1/x"), ("pages", "1--2")],
        ),
    ]);
    let report = remove_duplicates(&mut db);
    assert_eq!(keys(&db), vec!["a"]);
    let removed = &report.removed[0];
    assert_eq!(removed.removed, "b");
    assert_eq!(removed.reason, "same DOI");
    assert_eq!(removed.filled, vec!["pages"]);
    let kept = db.get("a").unwrap();
    assert_eq!(kept.fields.get("pages").map(String::as_str), Some("1--2"));
    assert_eq!(kept.entry_type, "article");
    assert!(kept.former_keys.contains(&"b".to_string()));
}

#[test]
fn same_doi_with_conflicting_title_is_only_suspected() {
    let mut db = db_of(vec![
        entry(
            "a",
            "article",
            &[("title", "Foo"), ("doi", "10.1/x"), ("year", "2001")],
        ),
        entry(
            "b",
            "article",
            &[("title", "Bar"), ("doi", "10.1/x"), ("year", "2003")],
        ),
    ]);
    let report = remove_duplicates(&mut db);
    assert_eq!(keys(&db), vec!["a", "b"]);
    assert!(report.removed.is_empty());
    let s = &report.suspected[0];
    assert_eq!((s.key.as_str(), s.other.as_str()), ("b", "a"));
    assert_eq!(s.conflicts, vec!["title", "year"]);
}

#[test]
fn title_match_requires_the_same_authors_in_the_same_order() {
    let mut db = db_of(vec![
        entry(
            "a",
            "article",
            &[
                ("title", "{On} Foo-Bar"),
                ("year", "2020"),
                ("author", "Ann Smith and Bo Lee"),
            ],
        ),
        entry(
            "same",
            "article",
            &[("title", "On Foo Bar"), ("author", "Smith, A. and Lee, B.")],
        ),
        entry(
            "year-only",
            "article",
            &[("title", "on foo bar"), ("year", "2020")],
        ),
        entry(
            "swapped",
            "article",
            &[("title", "On Foo Bar"), ("author", "Lee, B. and Smith, A.")],
        ),
        entry(
            "other",
            "article",
            &[("title", "On Foo Bar"), ("author", "Carl Jones")],
        ),
        entry("bare", "article", &[("title", "On Foo Bar")]),
    ]);
    let report = remove_duplicates(&mut db);
    assert_eq!(
        keys(&db),
        vec!["a", "year-only", "swapped", "other", "bare"]
    );
    assert_eq!(
        report.removed.len(),
        1,
        "only the same authors in order merge"
    );
    let suspects: Vec<_> = report
        .suspected
        .iter()
        .map(|s| (s.key.as_str(), s.conflicts.join(",")))
        .collect();
    let unconfirmed = "authors (or editors and year) not on both to confirm".to_string();
    assert_eq!(
        suspects,
        vec![
            ("year-only", unconfirmed.clone()),
            ("swapped", "author".to_string()),
            ("other", "author".to_string()),
            ("bare", unconfirmed),
        ]
    );
}

#[test]
fn different_editions_of_a_venue_block_a_merge() {
    let paper = |key: &str, booktitle: &str| {
        entry(
            key,
            "inproceedings",
            &[
                ("title", "Exact Algorithms for Shells"),
                ("author", "P. Agarwal and B. Aronov"),
                ("booktitle", booktitle),
            ],
        )
    };
    let mut db = db_of(vec![
        paper("old", "SODA_1999"),
        paper("new", "SODA_2000"),
        paper("spelled", "{Proc. 11th ACM-SIAM Sympos. Discrete Algs.}"),
    ]);
    db.macros.push((
        "SODA_2000".into(),
        "{Proc. 11th ACM-SIAM Sympos. Discrete Algs. 2000}".into(),
    ));
    let report = remove_duplicates(&mut db);
    assert_eq!(keys(&db), vec!["old", "new"], "{report:?}");
    assert_eq!(report.suspected[0].conflicts, vec!["venue edition"]);
    // The spelled-out venue agrees with SODA_2000 (11th) only.
    assert_eq!(report.removed[0].removed, "spelled");
    assert_eq!(report.removed[0].kept, "new");
}

#[test]
fn padded_macro_expansion_still_reads_its_edition() {
    // The edition check expands venue macros and reads digit runs,
    // so trailing padding in the definition changes nothing.
    let paper = |key: &str, booktitle: &str| {
        entry(
            key,
            "inproceedings",
            &[
                ("title", "Exact Algorithms for Shells"),
                ("author", "P. Agarwal and B. Aronov"),
                ("booktitle", booktitle),
            ],
        )
    };
    let mut db = db_of(vec![
        paper("old", "SODA_1999"),
        paper("new", "SODA_2000"),
        paper("spelled", "{Proc. 11th ACM-SIAM Sympos. Discrete Algs.}"),
    ]);
    db.macros.push((
        "SODA_2000".into(),
        "Proc. 11th ACM-SIAM Sympos. Discrete Algs. 2000 ".into(),
    ));
    let report = remove_duplicates(&mut db);
    assert_eq!(keys(&db), vec!["old", "new"], "{report:?}");
    assert_eq!(report.suspected[0].conflicts, vec!["venue edition"]);
    assert_eq!(report.removed[0].removed, "spelled");
    assert_eq!(report.removed[0].kept, "new");
}

#[test]
fn doi_records_can_veto_a_merge() {
    let paper = |key: &str, title: &str| {
        entry(
            key,
            "article",
            &[("title", title), ("author", "A. Smith"), ("doi", "10.1/x")],
        )
    };
    let mut wrong = paper("wrong", "Real Title");
    wrong.fields.insert("year".into(), "2001".into());
    let mut db = db_of(vec![paper("right", "Real Title"), wrong]);
    assert_eq!(
        candidate_dois(&db).into_iter().collect::<Vec<_>>(),
        vec!["10.1/x"]
    );
    let check = |a: &BibEntry, b: &BibEntry| {
        (a.key == "wrong" || b.key == "wrong").then(|| "DOI 10.1/x fits [right] only".to_string())
    };
    let report = remove_duplicates_checked(&mut db, Some(&check));
    assert!(report.removed.is_empty());
    assert_eq!(
        report.suspected[0].conflicts,
        vec!["DOI 10.1/x fits [right] only"]
    );
}

#[test]
fn merging_loses_nothing() {
    let mut db = db_of(vec![
        entry(
            "kept",
            "article",
            &[
                ("title", "Foo"),
                ("author", "A. Smith"),
                ("note", "In submission"),
                ("keywords", "spanners, nets"),
            ],
        ),
        entry(
            "gone",
            "article",
            &[
                ("title", "Foo"),
                ("author", "A. Smith"),
                ("note", "a\n     manuscript"),
                ("keywords", "Nets, well-separated\n   pairs"),
            ],
        ),
    ]);
    let report = remove_duplicates(&mut db);
    assert_eq!(report.removed.len(), 1);
    let kept = &db.entries[0];
    assert_eq!(
        kept.fields["keywords"],
        "spanners, nets, well-separated pairs"
    );
    assert_eq!(
        kept.leading_comments,
        vec!["% dider: merged [gone] had note = {a manuscript}"]
    );
    assert_eq!(kept.fields["note"], "In submission");
}

#[test]
fn edition_reading_handles_macro_names_and_ordinals() {
    let (years, ordinals) = years_and_ordinals("SODA_1999 7th FOCS '98, 1998 LNCS 4321 23rd");
    assert_eq!(years.into_iter().collect::<Vec<_>>(), vec!["1998", "1999"]);
    assert_eq!(ordinals.into_iter().collect::<Vec<_>>(), vec!["23", "7"]);
}

#[test]
fn unauthored_entries_need_editors_and_year() {
    let book = |key: &str, extra: &[(&str, &str)]| {
        let mut fields = vec![("title", "Handbook of Geometry")];
        fields.extend_from_slice(extra);
        entry(key, "book", &fields)
    };
    let mut db = db_of(vec![
        book(
            "a",
            &[("editor", "J. Goodman and J. O'Rourke"), ("year", "2004")],
        ),
        book(
            "b",
            &[("editor", "J. Goodman and J. O'Rourke"), ("year", "2004")],
        ),
        book("c", &[("year", "2004")]),
    ]);
    let report = remove_duplicates(&mut db);
    assert_eq!(keys(&db), vec!["a", "c"]);
    assert_eq!(report.suspected.len(), 1);
}

#[test]
fn conflicting_pages_block_merge_but_dash_style_does_not() {
    let base = [("title", "Foo"), ("author", "A. Smith"), ("year", "2020")];
    let with = |pages: &str, note: &str| {
        let mut fields = base.to_vec();
        fields.push(("pages", pages));
        fields.push(("note", note));
        fields
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect::<Vec<_>>()
    };
    let mk = |key: &str, f: Vec<(String, String)>| {
        let pairs: Vec<(&str, &str)> = f.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        entry(key, "article", &pairs)
    };
    let mut db = db_of(vec![
        mk("a", with("1--10", "x")),
        mk("b", with("1-10", "y")),
        mk("c", with("5--9", "x")),
    ]);
    let report = remove_duplicates(&mut db);
    assert_eq!(keys(&db), vec!["a", "c"]);
    assert_eq!(report.removed[0].differing, vec!["note"]);
    assert_eq!(report.suspected[0].conflicts, vec!["pages"]);
}

#[test]
fn identical_entries_with_same_key_merge_without_metadata() {
    let mut db = db_of(vec![
        entry("a", "misc", &[("note", "x")]),
        entry("a", "misc", &[("note", "x")]),
    ]);
    let report = remove_duplicates(&mut db);
    assert_eq!(keys(&db), vec!["a"]);
    assert_eq!(report.removed[0].reason, "identical entry");
    assert!(db.entries[0].former_keys.is_empty());
}

#[test]
fn keeps_conference_and_journal_versions() {
    let mut db = db_of(vec![
        entry(
            "conf",
            "inproceedings",
            &[("title", "Foo"), ("year", "2019")],
        ),
        entry("jour", "article", &[("title", "Foo"), ("year", "2021")]),
        entry("jour2", "article", &[("title", "Foo"), ("year", "2022")]),
        entry("doi1", "article", &[("title", "Bar"), ("doi", "10.1/a")]),
        entry("doi2", "article", &[("title", "Bar"), ("doi", "10.1/b")]),
    ]);
    let report = remove_duplicates(&mut db);
    assert!(report.removed.is_empty());
    assert_eq!(db.len(), 5);
    assert_eq!(
        report.suspected.len(),
        1,
        "same-type, different-year pair is flagged"
    );
}

#[test]
fn summarize_groups_repeated_keys_and_lists_suspects() {
    let dup = |removed: &str| RemovedDuplicate {
        removed: removed.to_string(),
        kept: "a".to_string(),
        reason: "same DOI",
        filled: vec!["pages".to_string()],
        differing: Vec::new(),
    };
    let report = DedupReport {
        removed: vec![dup("a"), dup("b"), dup("a")],
        suspected: vec![SuspectedDuplicate {
            key: "c".to_string(),
            other: "a".to_string(),
            reason: "same DOI",
            conflicts: vec!["title".to_string()],
        }],
    };
    assert_eq!(
        summarize(&report),
        vec![
            "removed 2 duplicates of [a] (kept [a]: same DOI); filled pages",
            "removed duplicate [b] (kept [a]: same DOI); filled pages",
            "suspected duplicate [c] of [a] (same DOI), not merged: title",
        ]
    );
}

#[test]
fn summarize_unions_filled_fields_across_repeated_removals() {
    let dup = |filled: &str| RemovedDuplicate {
        removed: "a".to_string(),
        kept: "k".to_string(),
        reason: "same DOI",
        filled: vec![filled.to_string()],
        differing: Vec::new(),
    };
    let report = DedupReport {
        removed: vec![dup("pages"), dup("doi")],
        suspected: Vec::new(),
    };
    assert_eq!(
        summarize(&report),
        vec!["removed 2 duplicates of [a] (kept [k]: same DOI); filled doi, pages"]
    );
}

#[test]
fn prefers_manually_verified_copy() {
    let mut db = db_of(vec![
        entry(
            "a",
            "article",
            &[("title", "Foo"), ("author", "X"), ("note", "x")],
        ),
        entry(
            "b",
            "article",
            &[("title", "Foo"), ("author", "X"), ("dider_audit", "MANUAL")],
        ),
    ]);
    let report = remove_duplicates(&mut db);
    assert_eq!(keys(&db), vec!["b"]);
    assert_eq!(report.removed[0].removed, "a");
    let kept = db.get("b").unwrap();
    assert_eq!(kept.fields.get("note").map(String::as_str), Some("x"));
    assert!(kept.former_keys.contains(&"a".to_string()));
}

const RETRACTION: &str = "RETRACTION doi:10.1000/ret via:crossref; for:10.1000/abc";

fn paper(key: &str, extra: &[(&str, &str)]) -> BibEntry {
    let mut fields = vec![("title", "Foo"), ("author", "X"), ("doi", "10.1000/abc")];
    fields.extend_from_slice(extra);
    entry(key, "article", &fields)
}

#[test]
fn removed_duplicate_keeps_its_retraction_notice() {
    let mut db = db_of(vec![
        paper("keep", &[]),
        paper("dupe", &[(UPDATE_FIELD, RETRACTION)]),
    ]);
    let report = remove_duplicates(&mut db);
    assert_eq!(keys(&db), vec!["keep"]);
    assert_eq!(report.removed[0].filled, vec![UPDATE_FIELD]);
    let kept = db.get("keep").unwrap();
    assert_eq!(
        kept.fields.get(UPDATE_FIELD).map(String::as_str),
        Some(RETRACTION)
    );
}

#[test]
fn duplicate_update_notices_are_united() {
    use crate::resolvers::crossref_updates::UpdateKind;
    let correction = "CORRECTION doi:10.1000/cor; for:10.1000/abc";
    let mut db = db_of(vec![
        paper("keep", &[(UPDATE_FIELD, correction)]),
        paper("dupe", &[(UPDATE_FIELD, RETRACTION)]),
    ]);
    remove_duplicates(&mut db);
    let value = &db.get("keep").unwrap().fields[UPDATE_FIELD];
    let kinds: Vec<_> = crate::resolvers::crossref_updates::decode_update_field(value)
        .into_iter()
        .map(|n| n.kind)
        .collect();
    assert_eq!(kinds, vec![UpdateKind::Correction, UpdateKind::Retraction]);
    assert!(update_field_is_for(value, "10.1000/abc"));
}

#[test]
fn update_notice_for_another_doi_stays_as_a_comment() {
    let other = "RETRACTION doi:10.1000/ret; for:10.1000/other";
    let mut db = db_of(vec![
        paper("keep", &[]),
        paper("dupe", &[(UPDATE_FIELD, other)]),
    ]);
    remove_duplicates(&mut db);
    let kept = db.get("keep").unwrap();
    assert!(!kept.fields.contains_key(UPDATE_FIELD));
    let line = format!("% dider: merged [dupe] had {UPDATE_FIELD} = {{{other}}}");
    assert!(kept.leading_comments.contains(&line), "{kept:?}");
}

#[test]
fn empty_database_is_a_no_op() {
    let mut db = BibDatabase::new();
    let report = remove_duplicates(&mut db);
    assert!(report.is_empty());
    assert!(db.is_empty());
    assert!(candidate_dois(&db).is_empty());
    assert!(summarize(&report).is_empty());
}

#[test]
fn latex_and_unicode_title_formatting_merges() {
    let pair = |key: &str, title: &str, author: &str| {
        entry(
            key,
            "article",
            &[("title", title), ("author", author), ("year", "2020")],
        )
    };
    let mut db = db_of(vec![
        pair("u1", "Café Lattices", "A. Smith"),
        pair("u2", "Cafe Lattices", "Smith, A."),
        pair("l1", r"Erd{\H{o}}s Graphs", "B. Jones"),
        pair("l2", "Erdos Graphs", "Jones, B."),
        pair("m1", r"\textit{Robust} Estimation", "C. Lee"),
        pair("m2", "Robust Estimation", "Lee, C."),
    ]);
    let report = remove_duplicates(&mut db);
    assert_eq!(keys(&db), vec!["u1", "l1", "m1"], "{report:?}");
    assert_eq!(report.removed.len(), 3);
}

#[test]
fn author_diacritics_do_not_block_a_merge() {
    let mut db = db_of(vec![
        entry(
            "a",
            "article",
            &[("title", "Foo"), ("author", "J. García"), ("year", "2020")],
        ),
        entry(
            "b",
            "article",
            &[
                ("title", "Foo"),
                ("author", "Garcia, Jose"),
                ("year", "2020"),
            ],
        ),
    ]);
    let report = remove_duplicates(&mut db);
    assert_eq!(keys(&db), vec!["a"], "{report:?}");
}

#[test]
fn page_and_volume_formatting_differences_do_not_block() {
    let mut db = db_of(vec![
        entry(
            "a",
            "article",
            &[
                ("title", "Foo"),
                ("author", "A. Smith"),
                ("year", "2020"),
                ("volume", "01"),
                ("number", "02"),
                ("pages", "{01--10}"),
            ],
        ),
        entry(
            "b",
            "article",
            &[
                ("title", "Foo"),
                ("author", "Smith, A."),
                ("year", "2020"),
                ("volume", "1"),
                ("number", "2"),
                ("pages", "1-10"),
            ],
        ),
    ]);
    let report = remove_duplicates(&mut db);
    assert_eq!(keys(&db), vec!["a"], "{report:?}");
    assert!(report.suspected.is_empty());
}

#[test]
fn nested_venue_macros_expand_for_edition() {
    let paper = |key: &str, booktitle: &str| {
        entry(
            key,
            "inproceedings",
            &[
                ("title", "Foo"),
                ("author", "A. Smith"),
                ("booktitle", booktitle),
            ],
        )
    };
    let mut db = db_of(vec![
        paper("a", "CONF_2020"),
        paper("b", "{Proc. 11th ACM Sympos. on Things}"),
    ]);
    db.macros
        .push(("CONF".into(), "Proc. 11th ACM Sympos. on Things".into()));
    db.macros
        .push(("CONF_2020".into(), "CONF # \", 2020\"".into()));
    let report = remove_duplicates(&mut db);
    assert_eq!(keys(&db), vec!["a"], "{report:?}");
}

#[test]
fn brace_only_differences_are_identical_entries() {
    let mut db = db_of(vec![
        entry("a", "book", &[("title", "{On} Foo"), ("note", "x")]),
        entry("b", "book", &[("title", "On Foo"), ("note", "x")]),
    ]);
    let report = remove_duplicates(&mut db);
    assert_eq!(keys(&db), vec!["a"], "{report:?}");
    assert_eq!(report.removed[0].reason, "identical entry");
}

#[test]
fn keywords_filled_from_duplicate_are_reported() {
    let mut db = db_of(vec![
        entry(
            "a",
            "article",
            &[("title", "Foo"), ("author", "A. Smith"), ("doi", "10.1/x")],
        ),
        entry(
            "b",
            "article",
            &[
                ("title", "Foo"),
                ("author", "Smith, A."),
                ("doi", "10.1/x"),
                ("keywords", "nets"),
            ],
        ),
    ]);
    let report = remove_duplicates(&mut db);
    assert_eq!(keys(&db), vec!["a"], "{report:?}");
    assert_eq!(report.removed[0].filled, vec!["keywords"]);
    assert_eq!(db.get("a").unwrap().fields["keywords"], "nets");
}

#[test]
fn differing_dider_note_of_a_duplicate_is_not_lost() {
    let mut db = db_of(vec![
        entry(
            "a",
            "article",
            &[("title", "Foo"), ("author", "A. Smith"), ("doi", "10.1/x")],
        ),
        entry(
            "b",
            "article",
            &[
                ("title", "Foo"),
                ("author", "Smith, A."),
                ("doi", "10.1/x"),
                ("dider_note", "Checked against the publisher version"),
                ("dider_audit", "VERIFIED by hand"),
            ],
        ),
    ]);
    let report = remove_duplicates(&mut db);
    assert_eq!(keys(&db), vec!["a"], "{report:?}");
    let kept = db.get("a").unwrap();
    assert!(
        kept.leading_comments
            .iter()
            .any(|c| c.contains("Checked against the publisher version")),
        "{kept:?}"
    );
    assert!(
        kept.leading_comments
            .iter()
            .any(|c| c.contains("dider_audit = {VERIFIED by hand}")),
        "{kept:?}"
    );
}

#[test]
fn arxiv_and_published_versions_are_kept_apart() {
    let mut db = db_of(vec![
        entry(
            "arxiv",
            "misc",
            &[
                ("title", "Foo"),
                ("author", "A. Smith"),
                ("year", "2020"),
                ("eprint", "2001.00001"),
                ("archivePrefix", "arXiv"),
            ],
        ),
        entry(
            "published",
            "article",
            &[
                ("title", "Foo"),
                ("author", "Smith, A."),
                ("year", "2022"),
                ("journal", "J. ACM"),
                ("volume", "69"),
                ("pages", "1--20"),
                ("doi", "10.1145/123"),
            ],
        ),
    ]);
    let report = remove_duplicates(&mut db);
    assert_eq!(keys(&db), vec!["arxiv", "published"]);
    assert!(report.removed.is_empty(), "{report:?}");
}

#[test]
fn crlf_in_values_merges_and_comment_stays_one_line() {
    let mut db = db_of(vec![
        entry(
            "a",
            "article",
            &[
                ("title", "Foo\r\nBar"),
                ("author", "A. Smith"),
                ("year", "2020"),
                ("note", "kept"),
                ("keywords", "alpha"),
            ],
        ),
        entry(
            "b",
            "article",
            &[
                ("title", "Foo Bar"),
                ("author", "Smith, A."),
                ("year", "2020"),
                ("note", "other\r\nnote"),
                ("keywords", "beta"),
            ],
        ),
    ]);
    let report = remove_duplicates(&mut db);
    assert_eq!(keys(&db), vec!["a"], "{report:?}");
    let kept = db.get("a").unwrap();
    assert_eq!(kept.fields["keywords"], "alpha, beta");
    assert!(
        kept.leading_comments.iter().all(|c| !c.contains('\r')),
        "{kept:?}"
    );
    assert!(
        kept.leading_comments
            .iter()
            .any(|c| c.contains("other note")),
        "{kept:?}"
    );
}

#[test]
fn conflicting_volume_is_only_suspected() {
    let base = |key: &str, volume: &str| {
        entry(
            key,
            "article",
            &[
                ("title", "Foo"),
                ("author", "A. Smith"),
                ("year", "2020"),
                ("volume", volume),
            ],
        )
    };
    let mut db = db_of(vec![base("a", "27"), base("b", "28")]);
    let report = remove_duplicates(&mut db);
    assert_eq!(keys(&db), vec!["a", "b"]);
    assert_eq!(report.suspected[0].conflicts, vec!["volume"]);
}

#[test]
fn cyclic_venue_macros_terminate_and_merge() {
    let paper = |key: &str| {
        let mut e = entry(
            key,
            "inproceedings",
            &[
                ("title", "Foo"),
                ("author", "A. Smith"),
                ("booktitle", "LOOP_A"),
            ],
        );
        e.set_macro_field("booktitle", "LOOP_A");
        e
    };
    let mut db = db_of(vec![paper("a"), paper("b")]);
    db.macros
        .push(("LOOP_A".into(), "LOOP_B # \", 2020\"".into()));
    db.macros
        .push(("LOOP_B".into(), "LOOP_A # \", 2020\"".into()));
    let report = remove_duplicates(&mut db);
    assert_eq!(keys(&db), vec!["a"], "{report:?}");
}

#[test]
fn identical_entries_under_a_case_variant_key_merge() {
    let fields = [("title", "Foo"), ("author", "A. Smith"), ("year", "2020")];
    let mut db = db_of(vec![
        entry("Smith2020", "article", &fields),
        entry("smith2020", "article", &fields),
    ]);
    let report = remove_duplicates(&mut db);
    assert_eq!(keys(&db), vec!["Smith2020"], "{report:?}");
    assert_eq!(db.entries[0].former_keys, vec!["smith2020"]);
}

#[test]
fn punctuation_only_titles_never_merge_by_title() {
    let mut db = db_of(vec![
        entry(
            "a",
            "article",
            &[("title", "---"), ("author", "A. Smith"), ("year", "2020")],
        ),
        entry(
            "b",
            "article",
            &[("title", "***"), ("author", "Smith, A."), ("year", "2020")],
        ),
    ]);
    let report = remove_duplicates(&mut db);
    assert_eq!(keys(&db), vec!["a", "b"]);
    assert!(report.is_empty(), "{report:?}");
}

#[test]
fn pages_dash_variants_compare_equal() {
    // Copy-pasted page ranges (figure dash, minus, Unicode hyphens,
    // letter and roman ranges) are the same range as the `--` form when
    // duplicates are compared core-field by core-field.
    for variant in [
        "1-10", "1--10", "1---10", "1–10", "1—10", "1‐10", "1‑10", "1‒10", "1−10", "1―10", "1 - 10",
    ] {
        assert_eq!(normalize_pages(variant), "1-10", "{variant:?}");
    }
    assert_eq!(normalize_pages("A1-A10"), normalize_pages("A1--A10"));
    assert_eq!(normalize_pages("xi-xx"), normalize_pages("xi--xx"));
    assert_eq!(normalize_pages("e123"), "e123");
}

#[test]
fn crossref_follows_merged_duplicate_survivor() {
    let mut db = db_of(vec![
        entry(
            "proc_a",
            "proceedings",
            &[("title", "Proc. 2020"), ("year", "2020")],
        ),
        entry(
            "proc_b",
            "proceedings",
            &[
                ("title", "Proc. 2020"),
                ("year", "2020"),
                ("dider_verified", "true"),
            ],
        ),
        entry(
            "paper",
            "inproceedings",
            &[
                ("title", "Paper"),
                ("author", "Smith, A."),
                ("crossref", "proc_a"),
            ],
        ),
    ]);
    let report = remove_duplicates(&mut db);
    assert_eq!(report.removed.len(), 1);
    assert_eq!(report.removed[0].removed, "proc_a");
    assert_eq!(report.removed[0].kept, "proc_b");
    let paper = db.get("paper").unwrap();
    assert_eq!(
        paper.fields.get("crossref").map(String::as_str),
        Some("proc_b")
    );
}
