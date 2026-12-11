//! Adversarial tests for the field normalization `bibfile fix` applies in
//! `repair_entry`: page ranges, DOIs and URLs. Each battery checks the
//! documented change, the cases that must not change, and idempotence
//! (running the normalization a second time changes nothing). Cases whose
//! intent is genuinely unclear are `design_question_*` tests, ignored,
//! with the behaviour left unchanged.

use super::*;

fn pages(input: &str, expected: &str) {
    let (out, changed) = normalize_pages_field(input);
    assert_eq!(out, expected, "pages {input:?}");
    assert_eq!(changed, out != input, "pages {input:?}");
    let (twice, changed_twice) = normalize_pages_field(&out);
    assert_eq!(twice, out, "pages not idempotent: {input:?}");
    assert!(!changed_twice, "pages second pass changed: {input:?}");
}

#[test]
fn pages_ranges_must_become_double_hyphen() {
    for (input, expected) in [
        ("1-10", "1--10"),
        ("180 - 187", "180--187"),
        ("1 -10", "1--10"),
        ("1- 10", "1--10"),
        ("1 -- 10", "1--10"),
        ("1–10", "1--10"),
        ("1—10", "1--10"),
        ("1---10", "1--10"),
        ("913---917", "913--917"),
        ("1‐10", "1--10"),
        ("1‑10", "1--10"),
        ("1‒10", "1--10"),
        ("1−10", "1--10"),
        ("1―10", "1--10"),
        ("A1-A10", "A1--A10"),
        ("A1–A10", "A1--A10"),
        ("xi-xx", "xi--xx"),
        ("xi–xx", "xi--xx"),
        ("e123-e130", "e123--e130"),
        ("1a-10", "1a--10"),
        ("1-10a", "1--10a"),
        ("C387-C396, C484", "C387--C396, C484"),
        ("pp. 1-10", "pp. 1--10"),
        ("1-3, 5-7", "1--3, 5--7"),
        ("15:1-15:20", "15:1--15:20"),
        ("1 - 3, 5 - 7", "1--3, 5--7"),
    ] {
        pages(input, expected);
    }
}

#[test]
fn pages_that_must_not_change() {
    for input in [
        "1--10",       // already correct
        "15:1--15:20", // already correct, colon article numbers
        "e123",        // single article number
        "123",         // single page
        "123-",        // dangling hyphen: no end page, not a range
        "123–",        // dangling en dash: not a range (see the
        // design question below for the full pipeline)
        "–123",         // leading dash
        "-5-",          // signs, not a range
        "467--",        // already-correct (incomplete) range as found
        "to appear",    // words, no dash
        "(supplement)", // annotation
        "15--22; 97 (color plate)",
        "1–", // dangling dash alone after a page
    ] {
        pages(input, input);
    }
}

fn doi(input: &str, expected: &str) {
    let (out, changed) = normalize_doi_field(input);
    assert_eq!(out, expected, "doi {input:?}");
    assert_eq!(changed, out != input, "doi {input:?}");
    let (twice, changed_twice) = normalize_doi_field(&out);
    assert_eq!(twice, out, "doi not idempotent: {input:?}");
    assert!(!changed_twice, "doi second pass changed: {input:?}");
}

#[test]
fn doi_prefixes_must_be_stripped() {
    for (input, expected) in [
        ("https://doi.org/10.1000/abc", "10.1000/abc"),
        ("http://doi.org/10.1000/abc", "10.1000/abc"),
        ("https://dx.doi.org/10.1000/abc", "10.1000/abc"),
        ("http://dx.doi.org/10.1000/abc", "10.1000/abc"),
        ("https://www.doi.org/10.1000/abc", "10.1000/abc"),
        ("http://www.doi.org/10.1000/abc", "10.1000/abc"),
        ("doi.org/10.1000/abc", "10.1000/abc"),
        ("dx.doi.org/10.1000/abc", "10.1000/abc"),
        ("doi:10.1000/abc", "10.1000/abc"),
        ("doi: 10.1000/abc", "10.1000/abc"),
        ("doi:\t10.1000/abc", "10.1000/abc"),
        ("DOI: 10.1000/abc", "10.1000/abc"),
        ("DOI:10.1000/abc", "10.1000/abc"),
        ("HTTPS://DOI.ORG/10.1000/ABC", "10.1000/ABC"),
        ("Http://Dx.Doi.Org/10.1000/abc", "10.1000/abc"),
        (
            "https://doi.org/10.1007/3-540-45749-6\\_7",
            "10.1007/3-540-45749-6_7",
        ),
        ("  https://doi.org/10.1000/abc  ", "10.1000/abc"),
        // angle-bracket wrapping, as copied from HTML or mail
        ("<10.1000/abc>", "10.1000/abc"),
        ("<https://doi.org/10.1000/abc>", "10.1000/abc"),
        // two DOIs in one field: each prefix goes, the separator stays
        (
            "https://doi.org/10.1000/a, https://doi.org/10.2000/b",
            "10.1000/a, 10.2000/b",
        ),
        ("doi:10.1000/a; DOI: 10.2000/b", "10.1000/a; 10.2000/b"),
    ] {
        doi(input, expected);
    }
}

#[test]
fn doi_suffix_must_not_change() {
    for input in [
        "10.1000/abc",
        "10.1000/ABC",                  // suffix case is data; only the prefix folds
        "10.1016/0031-3203(84)90064-5", // parentheses are part of the DOI
        "10.1000/(abc)",
        "10.1000/abc)",
        "10.1000/a;b",          // semicolon inside the suffix
        "10.1000/a<b>c",        // angle brackets inside the suffix
        "10.1000/abc;",         // trailing semicolon is not stripped
        "10.1000/abc,",         // trailing comma is not stripped
        "10.1000/abc%2Fdef",    // encoded slash inside the suffix is data
        "10.1000/a; 10.2000/b", // two bare DOIs, nothing to strip
        "10.1000/a,10.2000/b",
        "10.1000/http2", // the letters h-t-t-p inside a suffix are data
    ] {
        doi(input, input);
    }
    // Escaped underscores and a trailing sentence period do change.
    doi("10.1000/a\\_b", "10.1000/a_b");
    doi("10.1000/abc.", "10.1000/abc");
    doi("10.1000/abc..", "10.1000/abc");
    doi("https://doi.org/10.1000/abc.", "10.1000/abc");
    doi("10.1000/a\\_b; 10.2000/c\\_d.", "10.1000/a_b; 10.2000/c_d");
}

fn url(input: &str, expected: &str) {
    let (out, changed) = normalize_url_field(input);
    assert_eq!(out, expected, "url {input:?}");
    assert_eq!(changed, out != input, "url {input:?}");
    let (twice, changed_twice) = normalize_url_field(&out);
    assert_eq!(twice, out, "url not idempotent: {input:?}");
    assert!(!changed_twice, "url second pass changed: {input:?}");
}

#[test]
fn url_escapes_must_be_unescaped() {
    for (input, expected) in [
        (r"http://x/a\%b", "http://x/a%b"),
        (r"http://x/a\_b", "http://x/a_b"),
        (r"http://x/a\&b", "http://x/a&b"),
        (r"http://x/a\#b", "http://x/a#b"),
        (r"http://x/a\%20b", "http://x/a%20b"),
        (r"http://x/a{\&}b", "http://x/a&b"),
        (r"http://x/a{\%}b", "http://x/a%b"),
        (r"http://x/a{\_}b", "http://x/a_b"),
        (r"http://x/\~{}user", "http://x/~user"),
        (r"http://x/\~{ }user", "http://x/~user"),
        (r"http://x/\~{\ }user", "http://x/~user"),
        (r"http://x/\~", "http://x/~"),
        (
            r"https://doi.org/10.1007/11602613\_7",
            "https://doi.org/10.1007/11602613_7",
        ),
        (
            r"http://www-sop.inria.fr/prisme/scg97/prog\_workshop.html",
            "http://www-sop.inria.fr/prisme/scg97/prog_workshop.html",
        ),
    ] {
        url(input, expected);
    }
}

#[test]
fn url_that_must_not_change() {
    for input in [
        "http://x/~user", // a bare tilde is already unescaped
        "http://x/a_b%c&d#e",
        "http://x/a%20b",
        r"http://x/\~n",   // tilde accent over a letter, not a tilde
        r"http://x/\~{n}", // braced tilde accent over a letter
        r"\url{http://x/a\_b\%c&d}",
        r"\url {http://x/~user}",
        r"\url{http://x/\~{}user}",
        r"\href{http://x/a\_b}{text\_x}",
        "https://doi.org/10.1007/11602613_7",
        "mailto:me@example.com",
    ] {
        url(input, input);
    }
    // An escaped fragment marker outside a `\url{}` does unescape.
    url(
        r"https://ui.adsabs.harvard.edu/\#abs/2017arXiv171202949H",
        "https://ui.adsabs.harvard.edu/#abs/2017arXiv171202949H",
    );
    // Unescaping resumes after a protected `\url{...}` span.
    url(
        r"pre \url{http://x/a\_b} post\_x",
        r"pre \url{http://x/a\_b} post_x",
    );
    // An unterminated `\url{` argument is not a protected span.
    url(r"\url{http://x/a\_b", r"\url{http://x/a_b");
}

#[test]
fn macro_valued_pages_doi_and_url_are_not_touched() {
    let shortcuts = crate::shortcut_registry::ShortcutRegistry::default();
    for (field, value) in [
        ("pages", "P1-10"),
        ("pages", "MY_PAGES"),
        ("doi", "MY_DOI"),
        ("doi", "MYDOI # {suffix}"),
        ("url", "MY\\%URL"),
        ("url", "MYURL"),
    ] {
        let mut entry = BibEntry::new("k", "article");
        entry.set_macro_field(field, value);
        let mut report = FixReport::default();
        repair_entry(&mut entry, false, &shortcuts, &mut report);
        assert_eq!(
            entry.fields.get(field).map(String::as_str),
            Some(value),
            "{field} macro {value:?}"
        );
        assert_eq!(report.pages_fixed, 0);
        assert_eq!(report.dois_fixed, 0);
        assert_eq!(report.urls_fixed, 0);
    }
    // The same values as literals do normalize.
    let mut entry = BibEntry::new("k", "article");
    entry.set_field("pages", "P1-10");
    entry.set_field("doi", "https://doi.org/10.1000/a\\_b");
    entry.set_field("url", r"http://x/a\%b");
    let mut report = FixReport::default();
    repair_entry(&mut entry, false, &shortcuts, &mut report);
    assert_eq!(entry.fields["pages"], "P1--10");
    assert_eq!(entry.fields["doi"], "10.1000/a_b");
    assert_eq!(entry.fields["url"], "http://x/a%b");
    assert_eq!(report.pages_fixed, 1);
    assert_eq!(report.dois_fixed, 1);
    assert_eq!(report.urls_fixed, 1);
}

#[test]
fn junk_field_stripping_leaves_other_fields_alone() {
    let shortcuts = crate::shortcut_registry::ShortcutRegistry::default();
    let mut entry = BibEntry::new("k", "article");
    for field in [
        "timestamp",
        "bibsource",
        "biburl",
        "keyent",
        "my_custom",
        "timestamp2",
        "bibs",
        "note",
        "title",
    ] {
        entry.set_field(field, "x");
    }
    // A residue of a parser that kept the source case: still junk.
    entry.fields.insert("TIMESTAMP".into(), "y".into());
    let mut report = FixReport::default();
    repair_entry(&mut entry, true, &shortcuts, &mut report);
    assert_eq!(report.junk_fields_removed, 5);
    let left: Vec<&str> = entry.fields.keys().map(String::as_str).collect();
    assert_eq!(left.len(), 5, "{left:?}");
    for kept in ["my_custom", "timestamp2", "bibs", "note", "title"] {
        assert!(entry.fields.contains_key(kept), "lost {kept}");
    }

    // Without the flag, everything stays.
    let mut kept_entry = BibEntry::new("k", "article");
    kept_entry.set_field("timestamp", "x");
    let mut report = FixReport::default();
    repair_entry(&mut kept_entry, false, &shortcuts, &mut report);
    assert_eq!(report.junk_fields_removed, 0);
    assert!(kept_entry.fields.contains_key("timestamp"));
}

#[test]
fn full_fix_pipeline_normalizes_once_and_is_idempotent() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let bib = "@book{k,\n\
        % mail me@example.com\n\
        author = {Jean-Pierre Har--Peled and J.-P. Serre},\n\
        title = {T},\n\
        year = {2020},\n\
        volume = {12–13},\n\
        number = {3‒4},\n\
        pages = {A1-A10},\n\
        doi = {https://dx.doi.org/10.1000/a\\_b.},\n\
        url = {http://x/\\~{ }u\\_v?a\\&b},\n\
        note = {},\n\
        month = {{}}\n\
        }\n";
    let run_pipeline = |src: &str| {
        let (mut db, mut report) = fix_and_parse(src, false).unwrap();
        clean_database(&mut db, &mut report, None);
        crate::formatter::format_bibliography_with_options(&db, false)
    };
    let once = run_pipeline(bib);
    for needle in [
        "% mail me(at)example.com",
        "Jean-Pierre Har{-}Peled and J.-P. Serre",
        "volume",
        "12--13",
        "3--4",
        "A1--A10",
        "10.1000/a_b",
        "http://x/~u_v?a&b",
    ] {
        assert!(once.contains(needle), "missing {needle:?}:\n{once}");
    }
    assert!(!once.contains("note"), "empty note kept:\n{once}");
    assert!(!once.contains("month"), "empty month kept:\n{once}");
    assert_eq!(
        run_pipeline(&once),
        once,
        "second full pass changed:\n{once}"
    );
}

#[test]
#[ignore = "design question: a dangling en dash in pages (`123–`) is not a \
     range, so normalize_pages_field leaves it; the Unicode conversion \
     that follows in `fix` still rewrites it to `--`. Decide whether an \
     incomplete range's dash should be dropped, kept as a hyphen, or \
     converted like any other en dash"]
fn design_question_dangling_unicode_dash_in_pages() {
    let (norm, _) = normalize_pages_field("123–");
    let (pipeline, _) = crate::unicode_latex::convert_value(&norm);
    assert_eq!(pipeline, "123–");
}

#[test]
#[ignore = "design question: `10.1000%2Fabc` has no literal slash, so \
     decoding the separator `%2F` would give a DOI; but `%2F` inside a \
     suffix (after a real slash) is data, and decoding there would \
     change which DOI it names. Decide whether the separator-only \
     decode is wanted"]
fn design_question_percent_encoded_doi_separator() {
    doi("10.1000%2Fabc", "10.1000/abc");
}
