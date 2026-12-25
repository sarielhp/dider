use super::*;
use crate::models::BibEntry;

#[test]
fn hyphenated_surnames_are_braced_first_names_are_not() {
    let b = |s: &str| brace_surnames(s).0;
    assert_eq!(b("Sariel Har-Peled"), "Sariel Har{-}Peled");
    assert_eq!(
        b("S. {Har-Peled} and J.-P. Serre"),
        "S. Har{-}Peled and J.-P. Serre"
    );
    assert_eq!(b("S. {Har{-}Peled}"), "S. Har{-}Peled");
    assert_eq!(
        b("Har-Peled, Sariel and Jean-Pierre Serre"),
        "Har{-}Peled, Sariel and Jean-Pierre Serre"
    );
    assert_eq!(
        b("Pablo {P{\\'{e}}rez-Lantero}"),
        "Pablo P{\\'{e}}rez{-}Lantero"
    );
    assert_eq!(b("H. {{Gonz{\\'a}lez-Banos}}"), "H. Gonz{\\'a}lez{-}Banos");
    assert_eq!(
        b("J. Garc{\\'i}a-Lopez and P.~Ramos"),
        "J. Garc{\\'i}a{-}Lopez and P.~Ramos"
    );
    assert_eq!(
        b("Hans-Peter~Kriegel-Schmidt"),
        "Hans-Peter~Kriegel{-}Schmidt"
    );
    assert_eq!(
        b("Lévy-Leblond, J.-M. and Anand"),
        "Lévy{-}Leblond, J.-M. and Anand"
    );
    // Unchanged: dblp form, no hyphen, `\-` hints, lowercase starts,
    // groups with spaces.
    for s in [
        "S. Har{-}Peled",
        "Jean-Pierre Serre",
        "A. Ber\\-nard",
        "A. {de-Silva}",
        "{IEEE Computer-Society}",
        "Mary Brandeis",
    ] {
        assert_eq!(b(s), s, "{s}");
    }
    let mut db = BibDatabase::new();
    let mut e = BibEntry::new("g", "article");
    e.fields
        .insert("author".into(), "J. {Garc\\'ia-L\\'opez}".into());
    db.entries.push(e);
    brace_compound_surnames(&mut db);
    assert_eq!(
        db.entries[0].fields["author"],
        "J. Garc{\\'i}a{-}L{\\'o}pez"
    );
    assert!(brace_compound_surnames(&mut db).is_empty(), "idempotent");
    let once = b("Sariel Har-Peled and S. {Har-Peled}");
    assert_eq!(b(&once), once);
}

#[test]
fn one_letter_venues_are_reported_not_taken_for_macros() {
    let mut db = BibDatabase::new();
    let mut e = BibEntry::new("a", "article");
    e.fields.insert("journal".into(), "J".into());
    db.entries.push(e);
    let mut real = BibEntry::new("b", "article");
    real.set_macro_field("journal", "J");
    db.entries.push(real);
    let mut ok = BibEntry::new("c", "inproceedings");
    ok.fields.insert("booktitle".into(), "SODA".into());
    db.entries.push(ok);
    assert_eq!(
        short_venues(&db),
        vec![("a".to_string(), "journal".to_string(), "J".to_string())]
    );
    // The bare reference `journal = J` is still an undefined macro.
    assert_eq!(db.undefined_macros(None), vec!["J", "SODA"]);
}

fn macros(db: &BibDatabase) -> Vec<&str> {
    db.macros.iter().map(|(k, _)| k.as_str()).collect()
}

#[test]
fn macros_follow_their_dependencies_and_keep_unused_ones() {
    let mut db = BibDatabase::new();
    for (k, v) in [
        ("SOCG91", "\"Proc. 7th \" # SOCG"),
        ("UNUSED", "{nobody}"),
        ("SOCG", "SOCGNAME"),
        ("SOCGNAME", "{Sympos. Comput. Geom.}"),
    ] {
        db.macros.push((k.to_string(), v.to_string()));
    }
    assert!(order_macros(&mut db).is_empty());
    assert_eq!(macros(&db), vec!["UNUSED", "SOCGNAME", "SOCG", "SOCG91"]);
}

#[test]
fn macro_cycles_are_reported_and_left_in_place() {
    let mut db = BibDatabase::new();
    db.macros.push(("A".into(), "B # {x}".into()));
    db.macros.push(("B".into(), "A # {y}".into()));
    db.macros.push(("C".into(), "{c}".into()));
    assert_eq!(order_macros(&mut db), vec!["A", "B"]);
    assert_eq!(macros(&db), vec!["C", "A", "B"]);
}

#[test]
fn conflicting_macro_definitions_are_found_case_insensitively() {
    let mut db = BibDatabase::new();
    db.macros
        .push(("IPL".into(), "{Inform. Process. Lett.}".into()));
    db.macros
        .push(("ipl".into(), "\"Information Processing Letters\"".into()));
    db.macros
        .push(("DCG".into(), "{Discrete Comput. Geom.}".into()));
    db.macros
        .push(("DCG".into(), "\"Discrete Comput. Geom.\"".into()));
    assert_eq!(conflicting_macros(&db), vec!["IPL"]);
}

#[test]
fn macro_padding_is_a_conflict() {
    // Padding is part of a macro's value: macros are concatenated, so
    // `{Proc. }` and `{Proc.}` differ, and BibTeX would use the last
    // definition. Stored forms as the parser produces them (bare padded
    // text), plus fully braced/quoted manual forms.
    let mut db = BibDatabase::new();
    for (k, v) in [
        ("SOCG", "Proc. Annu. Sympos. Comput. Geom. "),
        ("socg", "Proc. Annu. Sympos. Comput. Geom."),
        ("X", " Foo "),
        ("X", "\"Foo\""),
        ("Y", "{ Foo }"),
        ("Y", "Foo"),
        // A delimiter-only difference still canonicalizes (via
        // `macro_value_literal`) and is not a conflict.
        ("DCG", "{Discrete Comput. Geom.}"),
        ("DCG", "\"Discrete Comput. Geom.\""),
    ] {
        db.macros.push((k.to_string(), v.to_string()));
    }
    assert_eq!(conflicting_macros(&db), vec!["SOCG", "X", "Y"]);

    // Padding inside a concatenation piece is likewise significant.
    let mut concat = BibDatabase::new();
    concat
        .macros
        .push(("prex".into(), "{Proc. } # SOCG".into()));
    concat.macros.push(("prex".into(), "{Proc.} # SOCG".into()));
    assert_eq!(conflicting_macros(&concat), vec!["prex"]);
    concat.macros[1] = ("prex".into(), "{Proc. } # SOCG".into());
    assert!(conflicting_macros(&concat).is_empty());
}

#[test]
fn crossref_targets_move_after_their_referrers() {
    let mut db = BibDatabase::new();
    db.insert(BibEntry::new("proc", "proceedings"));
    db.insert(BibEntry::new("x", "article"));
    let mut a = BibEntry::new("a", "inproceedings");
    a.set_field("crossref", "Proc");
    db.insert(a);
    let mut b = BibEntry::new("b", "inproceedings");
    b.set_field("crossref", "nowhere");
    db.insert(b);
    assert_eq!(order_crossrefs(&mut db), vec!["proc"]);
    let keys: Vec<&str> = db.iter().map(|e| e.key.as_str()).collect();
    assert_eq!(keys, vec!["x", "a", "b", "proc"]);
    assert!(order_crossrefs(&mut db).is_empty());
    assert_eq!(
        missing_crossrefs(&db),
        vec![("b".to_string(), "nowhere".to_string())]
    );
}

#[test]
fn chained_crossref_targets_sort_topologically() {
    let mut db = BibDatabase::new();
    db.insert(BibEntry::new("c", "proceedings"));
    let mut b = BibEntry::new("b", "proceedings");
    b.set_field("crossref", "c");
    db.insert(b);
    let mut a = BibEntry::new("a", "inproceedings");
    a.set_field("crossref", "b");
    db.insert(a);

    let moved = order_crossrefs(&mut db);
    assert_eq!(moved, vec!["c", "b"]);
    let keys: Vec<&str> = db.iter().map(|e| e.key.as_str()).collect();
    assert_eq!(keys, vec!["a", "b", "c"]);
    assert!(order_crossrefs(&mut db).is_empty());

    // Transitive case where grandparent sits between parent and a second referrer.
    let mut db2 = BibDatabase::new();
    let mut d = BibEntry::new("d", "inproceedings");
    d.set_field("crossref", "b");
    db2.insert(d);
    let mut b2 = BibEntry::new("b", "proceedings");
    b2.set_field("crossref", "c");
    db2.insert(b2);
    db2.insert(BibEntry::new("c", "proceedings"));
    let mut a2 = BibEntry::new("a", "inproceedings");
    a2.set_field("crossref", "b");
    db2.insert(a2);

    order_crossrefs(&mut db2);
    let keys2: Vec<&str> = db2.iter().map(|e| e.key.as_str()).collect();
    assert_eq!(keys2, vec!["d", "a", "b", "c"]);
    assert!(order_crossrefs(&mut db2).is_empty());
}

#[test]
fn key_collisions_ignore_case() {
    let mut db = BibDatabase::new();
    for k in ["Smith20", "jones", "smith20", "SMITH20"] {
        db.insert(BibEntry::new(k, "misc"));
    }
    assert_eq!(
        key_collisions(&db),
        vec![vec!["Smith20", "smith20", "SMITH20"]]
    );
}

#[test]
fn crossref_inherited_presence_follows_bibtex_mapping() {
    let mut db = BibDatabase::new();
    let mut child = BibEntry::new("paper", "inproceedings");
    child.set_field("crossref", "Proc");
    db.insert(child);
    let mut proc_entry = BibEntry::new("proc", "proceedings");
    proc_entry.set_field("title", "Proceedings of the Conference");
    proc_entry.set_field("year", "2020");
    db.insert(proc_entry);
    let child = &db.entries[0];
    // Case-insensitive parent lookup; the parent's title is the child's
    // booktitle, but never the child's title.
    assert_eq!(crossref_parent(&db, child).unwrap().key, "proc");
    assert!(has_field_or_inherited(&db, child, "booktitle"));
    assert!(has_field_or_inherited(&db, child, "year"));
    assert!(!has_field_or_inherited(&db, child, "title"));
    assert!(!has_field_or_inherited(&db, child, "publisher"));

    let mut orphan = BibEntry::new("orphan", "inproceedings");
    orphan.set_field("crossref", "nowhere");
    assert!(crossref_parent(&db, &orphan).is_none());
    assert!(!has_field_or_inherited(&db, &orphan, "booktitle"));
    assert!(!has_field_or_inherited(&db, &orphan, "year"));
}

#[test]
fn empty_fields_are_dropped() {
    let mut db = BibDatabase::new();
    let mut e = BibEntry::new("k", "misc");
    e.set_field("note", "");
    e.set_field("url", " {} ");
    e.set_field("title", "T");
    db.insert(e);
    assert_eq!(drop_empty_fields(&mut db), 2);
    assert_eq!(db.entries[0].fields.len(), 1);
}
