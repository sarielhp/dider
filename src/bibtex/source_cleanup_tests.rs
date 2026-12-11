use super::*;

#[test]
fn hoists_comments_inside_entries() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let src = "@article{k,\n  % first note\n  title = {T}, % trailing\n  year = 2020\n}\n";
    let (out, rep) = clean_source(src);
    assert_eq!(rep.comments_hoisted, 2);
    assert!(
        out.starts_with("% first note\n% trailing\n@article{k,"),
        "{out}"
    );
    let body = &out[out.find('@').unwrap()..];
    assert!(!body.contains('%'), "{out}");
    let db = crate::parser::parse_bib(&out).unwrap();
    assert_eq!(db.entries[0].fields["year"], "2020");
}

#[test]
fn keeps_percent_inside_braced_values() {
    let src = "@article{k, title = {50\\% of {all %} cases}, year = 2020}\n";
    let (out, rep) = clean_source(src);
    assert_eq!(rep.total_changes(), 0);
    assert_eq!(out, src);
}

#[test]
fn drops_repeated_fields_and_keeps_conflicting_value_as_comment() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let src = "@article{k,\n  title = {T},\n  year = 2020,\n  title = {T},\n  year = {2021}\n}\n";
    let (out, rep) = clean_source(src);
    assert_eq!(
        rep.duplicate_fields_removed,
        vec![("k".into(), "title".into())]
    );
    assert_eq!(
        rep.duplicate_fields_conflicting,
        vec![("k".into(), "year".into())]
    );
    assert!(
        out.contains("% dider: dropped repeated field year = {2021}"),
        "{out}"
    );
    let db = crate::parser::parse_bib(&out).unwrap();
    assert_eq!(db.entries[0].fields["year"], "2020");
}

#[test]
fn replaces_stray_at_signs_and_leaves_blocks_alone() {
    let src = "% mail me@example.com\n@string{X = {a % b}}\n@comment{x@y}\n@book{b, title = {T}}\n";
    let (kept, _) = clean_entries(src);
    assert!(kept.starts_with("% mail me@example.com"), "{kept}");
    let (out, rep) = clean_source(src);
    assert_eq!(rep.stray_at_signs, 1);
    assert!(
        out.starts_with("% mail me(at)example.com\n@string{X = {a % b}}"),
        "{out}"
    );
    assert!(out.contains("@comment{x@y}"));
}

#[test]
fn malformed_input_is_copied_verbatim() {
    let src = "@article{k, title = {T}\n% c\n@article{j, title = {unclosed\n";
    let (out, _) = clean_source(src);
    assert_eq!(out, src);
}

#[test]
fn rewraps_value_missing_outer_braces() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    // The legacy formatter stripped the outer braces of values that
    // start and end with a brace but are not one braced group; the
    // internal comma after {{Mobile Networking}} is part of the title.
    let src = "@article{k,\n  title = {{PhantomNet}}: {{Research}} for {{Mobile Networking}}, {{Cloud Computing}},\n  year = 2015\n}\n";
    let (out, rep) = clean_source(src);
    assert_eq!(rep.unwrapped_values, vec![("k".into(), "title".into())]);
    assert!(
        out.contains(
            "title = {{{PhantomNet}}: {{Research}} for {{Mobile Networking}}, {{Cloud Computing}}},"
        ),
        "{out}"
    );
    let db = crate::parser::parse_bib(&out).unwrap();
    assert_eq!(
        db.entries[0].fields["title"],
        "{{PhantomNet}}: {{Research}} for {{Mobile Networking}}, {{Cloud Computing}}"
    );
    assert_eq!(db.entries[0].fields["year"], "2015");
    let (twice, rep) = clean_source(&out);
    assert_eq!(twice, out);
    assert_eq!(rep.total_changes(), 0);
}

#[test]
fn rewraps_unwrapped_last_field_without_comma() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let src = "@inproceedings{k,\n  year = 2015,\n  shorttitle = {{FIT IoT}}-{{LAB}}\n}\n";
    let (out, rep) = clean_source(src);
    assert_eq!(
        rep.unwrapped_values,
        vec![("k".into(), "shorttitle".into())]
    );
    assert!(
        out.contains("shorttitle = {{{FIT IoT}}-{{LAB}}}\n}"),
        "{out}"
    );
    let db = crate::parser::parse_bib(&out).unwrap();
    assert_eq!(db.entries[0].fields["shorttitle"], "{{FIT IoT}}-{{LAB}}");
}

#[test]
fn missing_comma_between_fields_is_not_rewrapped() {
    // A following field assignment means the comma is missing, not
    // that the braces are: leave the source for the parser to report.
    let src = "@article{k,\n  title = {T} year = 2020\n}\n";
    let (out, rep) = clean_source(src);
    assert_eq!(out, src);
    assert_eq!(rep.total_changes(), 0);
}

#[test]
fn idempotent() {
    let src = "@article{k,\n  % note\n  title = {T},\n  title = {U}\n}\n";
    let (once, _) = clean_source(src);
    let (twice, rep) = clean_source(&once);
    assert_eq!(once, twice);
    assert_eq!(rep.total_changes(), 0);
}
