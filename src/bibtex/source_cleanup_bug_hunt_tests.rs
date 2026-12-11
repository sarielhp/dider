//! Adversarial tests for the pre-parse source cleanup: comments inside
//! entries (including between the key and its comma), repeated fields,
//! stray `@` signs, `@string`/`@preamble`/`@comment` blocks, values that
//! lost their outer braces, and malformed input that must be copied
//! verbatim. Anything whose intended support is unclear is an ignored
//! `design_question_*` test with the behaviour left unchanged.

use super::*;

fn unchanged(src: &str) {
    let (out, rep) = clean_source(src);
    assert_eq!(out, src, "clean_source changed input");
    assert_eq!(rep.total_changes(), 0, "clean_source reported {rep:?}");
    let (again, rep2) = clean_source(&out);
    assert_eq!(again, out);
    assert_eq!(rep2.total_changes(), 0);
}

#[test]
fn comment_between_key_and_comma_is_hoisted() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let src = "@article{k % note\n, title = {T}, title = {T}}\n";
    let (out, rep) = clean_source(src);
    assert_eq!(rep.comments_hoisted, 1);
    assert_eq!(
        rep.duplicate_fields_removed,
        vec![("k".to_string(), "title".to_string())]
    );
    assert_eq!(out, "% note\n@article{k \n, title = {T}, }\n");
    let db = crate::parser::parse_bib(&out).unwrap();
    assert_eq!(db.entries[0].key, "k");
    assert_eq!(db.entries[0].fields["title"], "T");
    let (twice, rep2) = clean_source(&out);
    assert_eq!(twice, out);
    assert_eq!(rep2.total_changes(), 0);
}

#[test]
fn comma_inside_key_comment_does_not_end_the_key() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let src = "@article{k % a,b, still comment\n, title = {T}}\n";
    let (out, rep) = clean_source(src);
    assert_eq!(rep.comments_hoisted, 1);
    assert!(
        out.starts_with("% a,b, still comment\n@article{k "),
        "{out}"
    );
    let db = crate::parser::parse_bib(&out).unwrap();
    assert_eq!(db.entries[0].key, "k");
}

#[test]
fn quoted_delimiters_do_not_end_string_or_preamble_blocks() {
    // A quoted piece may contain the block's closing delimiter and an
    // `@`; neither may end the block or be read as a stray `@`.
    unchanged("@string(x = \"a) @home\")\n@book{b, title={T}}\n");
    unchanged("@string{X = \"a } @home\"}\n@book{b, title={T}}\n");
    unchanged("@preamble{\"a ) b\"}\n@book{b, title={T}}\n");
    unchanged("@string{X = \"a {b} c\"}\n");
    // Padding inside the braces is significant and untouched.
    unchanged("@string{XP = {Proc. }}\n@book{b, journal = XP # \"x\"}\n");
    // A quote inside a braced piece is just a character.
    unchanged("@string{X = {a \" b}}\n");
}

#[test]
fn comment_with_unbalanced_quote_keeps_plain_block_end() {
    // `@comment` bodies are free text: the quote must not swallow the
    // following entry into the block.
    let src = "@comment{He said \"hi} @book{b, title={T}, title={T}}\n";
    let (out, rep) = clean_source(src);
    assert_eq!(rep.duplicate_fields_removed.len(), 1);
    assert_eq!(out, "@comment{He said \"hi} @book{b, title={T}, }\n");
}

#[test]
fn must_not_change_battery() {
    for src in [
        // `%`, `@` and `#` inside values are data, not syntax.
        "@book{b, title = \"50\\% @home\", year=2020}\n",
        "@book{b, title = {a # b @x %y}, year=2020}\n",
        "@book{b, url = {https://x/@user}, title={T}}\n",
        // Concatenation, bare macro names and nested braces.
        "@book{b, title = {T} # \" part\" # suffix, year=2020}\n",
        "@book{b, title = {{NASA} and {Shannon}}, year=2020}\n",
        // Special blocks verbatim.
        "@string{X = {a % b}}\n",
        "@preamble{\"pre\" # {amble}}\n",
        "@comment{x@y}\n",
        // Parenthesised entry with a quoted `)`: no edits, no changes
        // (the parser rejects this delimiter by design; cleanup alone
        // must still leave the text alone).
        "@article(k, title = \"a ) b\", year = 2020)\n",
        // CRLF without anything to repair.
        "@book{b,\r\n  title={T}}\r\n",
        // An entry with no fields and a trailing comma.
        "@book{k,}\n",
    ] {
        unchanged(src);
    }
}

#[test]
fn duplicate_field_battery() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    // Same value through concatenation: removed.
    let src = "@book{k, note={a} # b # {c}, note={a} # b # {c}}\n";
    let (out, rep) = clean_source(src);
    assert_eq!(
        rep.duplicate_fields_removed,
        vec![("k".into(), "note".into())]
    );
    assert_eq!(out, "@book{k, note={a} # b # {c}, }\n");

    // Different concatenation is a conflict, kept as a comment.
    let src = "@book{k, note={a} # b, note = {a#b}}\n";
    let (out, rep) = clean_source(src);
    assert_eq!(
        rep.duplicate_fields_conflicting,
        vec![("k".into(), "note".into())]
    );
    assert!(
        out.contains("% dider: dropped repeated field note = {a#b}"),
        "{out}"
    );

    // Field names compare case-insensitively.
    let src = "@book{k, title = {T}, TITLE = {U}}\n";
    let (_, rep) = clean_source(src);
    assert_eq!(
        rep.duplicate_fields_conflicting,
        vec![("k".into(), "title".into())]
    );

    // `{T }` repeats `{T}` (whitespace just inside the delimiters is
    // formatting for this comparison), and the *first* spelling, with
    // its significant padding, is the one kept verbatim.
    let src = "@book{k, title = {T }, title={T}}\n";
    let (out, rep) = clean_source(src);
    assert_eq!(rep.duplicate_fields_removed.len(), 1);
    assert!(out.contains("title = {T }"), "{out}");
    let db = crate::parser::parse_bib(&out).unwrap();
    assert_eq!(db.entries[0].fields["title"], "T");
}

#[test]
fn comment_between_concatenation_pieces_is_hoisted() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let src = "@book{k, title = {T} # % cmt\n \" part\", year=2020}\n";
    let (out, rep) = clean_source(src);
    assert_eq!(rep.comments_hoisted, 1);
    assert!(out.starts_with("% cmt\n@book{k,"), "{out}");
    let db = crate::parser::parse_bib(&out).unwrap();
    assert_eq!(db.entries[0].fields["title"], "T part");
}

#[test]
fn unwrapped_value_edges() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    // A continuation comma that does not start a field assignment is
    // part of the value.
    let src = "@article{k, title={{A}}: {{B}}, and {{C}},\n  year=2020}\n";
    let (out, rep) = clean_source(src);
    assert_eq!(rep.unwrapped_values, vec![("k".into(), "title".into())]);
    let db = crate::parser::parse_bib(&out).unwrap();
    assert_eq!(db.entries[0].fields["title"], "{{A}}: {{B}}, and {{C}}");
    assert_eq!(db.entries[0].fields["year"], "2020");

    // Parenthesised entries rewrap against `)` too.
    let src = "@inproceedings(k, shorttitle = {{FIT}}-{{LAB}})\n";
    let (out, rep) = clean_source(src);
    assert_eq!(
        rep.unwrapped_values,
        vec![("k".into(), "shorttitle".into())]
    );
    assert_eq!(out, "@inproceedings(k, shorttitle = {{{FIT}}-{{LAB}}})\n");

    // An unwrapped value carrying a comment is beyond the scan: the
    // source is left exactly as it was for the parser to report.
    unchanged("@article{k, title={{A}}: {{B}} % cmt\n, year=2020}\n");
}

#[test]
fn stray_at_sign_edges() {
    // `clean_entries` (the parse pre-pass) never rewrites a stray `@`.
    let src = "mail me@example.com, @@book{b,title={T}}, @123{x}\n";
    let (kept, rep) = clean_entries(src);
    assert_eq!(kept, src);
    assert_eq!(rep.total_changes(), 0);

    let (out, rep) = clean_source("@book{b,title={T}}\ntext @");
    assert_eq!(rep.stray_at_signs, 1);
    assert!(out.ends_with("text (at)"), "{out}");

    let (out, rep) = clean_source("@@book{b,title={T}}\n");
    assert_eq!(rep.stray_at_signs, 1);
    assert_eq!(out, "(at)@book{b,title={T}}\n");

    let (out, rep) = clean_source("@123{x}\n@book{b,title={T}}\n");
    assert_eq!(rep.stray_at_signs, 1);
    assert!(out.starts_with("(at)123{x}"), "{out}");
}

#[test]
fn malformed_input_is_copied_verbatim() {
    for src in [
        "@book{b, title={unclosed\n",
        "@string{X={unclosed\n",
        "@book{b, title = {T} # , year=2020}\n",
        "@book{b, title = 'single'}\n",
        "@book{key title={T}}\n",
    ] {
        unchanged(src);
    }
}

#[test]
fn crlf_comment_hoisting_is_idempotent() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let src = "@book{k,\r\n % cmt\r\n title={T}, title={U}}\r\n";
    let (once, rep) = clean_source(src);
    assert_eq!(rep.comments_hoisted, 1);
    assert_eq!(rep.duplicate_fields_conflicting.len(), 1);
    let (twice, rep2) = clean_source(&once);
    assert_eq!(twice, once);
    assert_eq!(rep2.total_changes(), 0);
    let db = crate::parser::parse_bib(&once).unwrap();
    assert_eq!(db.entries[0].fields["title"], "T");
}

#[test]
fn at_in_percent_comment_never_starts_an_entry() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    // A commented example entry stays a comment, verbatim: it must not
    // become a live entry (with its repeated field dropped) after
    // cleanup, and its `@` is not a stray to rewrite.
    let src = "% see @book{fake, title={T}, title={U}}\n@book{real, title={R}}\n";
    let (out, rep) = clean_source(src);
    assert_eq!(rep.stray_at_signs, 0);
    assert_eq!(out, src);
    let db = crate::parser::parse_bib(&out).unwrap();
    assert_eq!(db.entries.len(), 1);
    assert_eq!(db.entries[0].key, "real");
    let (twice, rep2) = clean_source(&out);
    assert_eq!(twice, out);
    assert_eq!(rep2.total_changes(), 0);

    // The same holds for commented-out definitions (`%@preamble{...}`,
    // `% @string{...}`), while a real one after them is untouched. A
    // stray `@` in a comment line still becomes `(at)`.
    let src = "%@preamble{\"x\"}\n%  @string{MATOUSEK = \"J.\"}\n% me@example.org\n@string{Y={b}}\n@book{real, title={R}}\n";
    let (out, rep) = clean_source(src);
    assert_eq!(rep.stray_at_signs, 1);
    assert!(
        out.starts_with(
            "%@preamble{\"x\"}\n%  @string{MATOUSEK = \"J.\"}\n% me(at)example.org\n@string{Y={b}}"
        ),
        "{out}"
    );
    let db = crate::parser::parse_bib(&out).unwrap();
    assert_eq!(db.macros, vec![("Y".to_string(), "b".to_string())]);
    assert_eq!(db.entries[0].key, "real");

    // `clean_entries` (the parse pre-pass) leaves the comment alone.
    let (kept, rep) = clean_entries(src);
    assert_eq!(kept, src);
    assert_eq!(rep.total_changes(), 0);
}

#[test]
fn at_in_hoisted_comment_is_replaced_on_the_first_pass() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let src = "@article{k,\n % mail me@example.com\n title={T}}\n";
    let (out, rep) = clean_source(src);
    assert_eq!(rep.comments_hoisted, 1);
    assert_eq!(rep.stray_at_signs, 1);
    assert!(
        out.starts_with("% mail me(at)example.com\n@article{k,"),
        "{out}"
    );
    let (twice, rep2) = clean_source(&out);
    assert_eq!(twice, out, "second pass must be a no-op");
    assert_eq!(rep2.total_changes(), 0);

    // A generated repeated-field comment whose value holds `@` is
    // likewise written with `(at)` at once.
    let src = "@book{k, note={a@b}, note={c@d}, title={T}}\n";
    let (out, rep) = clean_source(src);
    assert_eq!(
        rep.duplicate_fields_conflicting,
        vec![("k".into(), "note".into())]
    );
    assert!(
        out.contains("% dider: dropped repeated field note = {c(at)d}"),
        "{out}"
    );
    let (twice, rep2) = clean_source(&out);
    assert_eq!(twice, out);
    assert_eq!(rep2.total_changes(), 0);
}

#[test]
fn at_signs_in_values_are_never_stray() {
    for src in [
        "@book{b, url={https://x/@user}, title={T}}\n",
        "@book{b, url={mailto:me@example.com}, title={T}}\n",
        "@book{b, howpublished={\\url{https://x/@user}}, title={T}}\n",
        "@book{b, note={mail me@example.com}, title={T}}\n",
        "@book{b, title={a@b}, year=2020}\n",
        // A `%` inside a value on the same line does not comment out
        // the next real entry.
        "@book{a, note={50% off}} @book{b, title={T}}\n",
        // A real entry on the line after a `%` comment is a real entry.
        "% a comment\n@book{b, title={T}}\n",
    ] {
        unchanged(src);
    }
}

#[test]
#[ignore = "design question: the braceless line form `@comment ...` is valid \
     BibTeX, but the parser scanner only treats `@comment{...}` as a comment \
     item; decide whether to support the line form end to end"]
fn design_question_line_comment_form() {
    let src = "@comment see @foo{bar}\n@book{b, title={T}}\n";
    let (out, rep) = clean_source(src);
    assert_eq!(out, src);
    assert_eq!(rep.total_changes(), 0);
}

#[test]
#[ignore = "design question: a `%` comment between `@type` and `{` — the \
     cleanup classifies the item by the next delimiter after whitespace \
     only, and the parser scanner does the same; decide whether comments \
     are allowed in that gap at all"]
fn design_question_comment_between_type_and_brace() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let src = "@article % note\n{k, title = {T}}\n";
    let (out, _) = clean_source(src);
    assert!(out.starts_with("% note\n@article{k, title = {T}}"), "{out}");
    let db = crate::parser::parse_bib(&out).unwrap();
    assert_eq!(db.entries[0].key, "k");
}
