//! Adversarial round-trip tests for the Unicode <-> LaTeX tables.
//!
//! "Stable" here means a fixed point, in the right domain: for a Unicode
//! input `u`, applying unicode -> latex -> unicode twice changes nothing
//! the second time (`cycle_u` below); for a LaTeX input `l`, applying
//! latex -> unicode -> latex twice changes nothing the second time
//! (`cycle_l`). Entries whose reverse is exact are asserted exact;
//! entries that are many-to-one by design (micro sign and Greek mu both
//! write `\mu`, superscripts keep their TeX source
//! on the way back) are asserted to land on their documented canonical
//! form and then stay there. Anything whose intended behaviour is
//! genuinely unclear is an ignored `design_question_*` test instead.

use super::*;
use crate::bibtex::interchange::latex_text::{to_latex as lt_to_latex, to_unicode};
use unicode_normalization::UnicodeNormalization;

fn cv(s: &str) -> String {
    convert_value(s).0
}

/// Unicode -> LaTeX -> Unicode.
fn cycle_u(u: &str) -> String {
    to_unicode(&cv(u))
}

/// LaTeX -> Unicode -> LaTeX.
fn cycle_l(l: &str) -> String {
    cv(&to_unicode(l))
}

#[test]
fn text_table_braced_entries_roundtrip_exactly() {
    for (c, v) in TEXT.iter().filter(|(_, v)| v.starts_with('{')) {
        let u = c.to_string();
        let at = format!("U+{:04X} {v}", *c as u32);
        assert_eq!(to_latex(&u).0, *v, "{at}");
        assert_eq!(cv(&u), *v, "{at}");
        assert_eq!(special_to_unicode(v).as_deref(), Some(u.as_str()), "{at}");
        assert_eq!(to_unicode(v), u, "{at} (includes {{!`}} and {{?`}})");
        assert_eq!(cycle_l(v), *v, "{at}");
        assert_eq!(cycle_u(&u), u, "{at}");
    }
}

#[test]
fn text_table_unbraced_entries_convert_and_stabilize() {
    for (c, v) in TEXT.iter().filter(|(_, v)| !v.starts_with('{')) {
        let u = c.to_string();
        let at = format!("U+{:04X} {v:?}", *c as u32);
        assert_eq!(to_latex(&u).0, *v, "{at}");
        // Embedded between letters (a lone space-like char is trimmed by
        // the plain-text decoder): both cycles reach a fixed point.
        let ctx = format!("a{c}b");
        let u1 = cycle_u(&ctx);
        assert_eq!(cycle_u(&u1), u1, "{at} unicode cycle");
        let l1 = cv(&ctx);
        assert_eq!(cycle_l(&l1), cycle_l(&cycle_l(&l1)), "{at} latex cycle");
    }
    // The exact punctuation spellings.
    assert_eq!(to_unicode("--"), "–");
    assert_eq!(to_unicode("---"), "—");
    assert_eq!(to_unicode("`"), "‘");
    assert_eq!(to_unicode("``"), "“");
    assert_eq!(to_unicode("''"), "”");
    assert_eq!(to_unicode("a~b"), "a b");
    assert_eq!(to_unicode("a\\,b"), "a b");
}

#[test]
fn math_table_entries_convert_stabilize_and_reverse_canonically() {
    for (c, v) in MATH {
        let u = c.to_string();
        let at = format!("U+{:04X} {v}", *c as u32);
        assert_eq!(to_latex(&u).0, format!("${v}$"), "{at}");
        let ctx = format!("a{c}b");
        let u1 = cycle_u(&ctx);
        assert_eq!(cycle_u(&u1), u1, "{at} unicode cycle");
        let canonical = MATH.iter().find(|(_, mv)| mv == v).unwrap().0;
        if v.starts_with('\\') {
            assert_eq!(math_command_to_unicode(v), Some(canonical), "{at}");
            assert_eq!(cycle_u(&u), canonical.to_string(), "{at}");
        } else if v.starts_with('^') || v.starts_with('_') {
            // Scripts: the plain-text decoder keeps the TeX source
            // (documented there), and that form is a latex fixed point.
            assert_eq!(cycle_u(&u), format!("${v}$"), "{at}");
            assert_eq!(cycle_l(&format!("${v}$")), cv(&u), "{at}");
        } else {
            // Many-to-one by design of the table itself.
            let expected = match *c {
                'ο' => "o",
                '\u{2212}' => "-",
                '′' => "′",
                '″' => "″",
                other => panic!(
                    "unclassified non-command MATH entry U+{:04X} {other:?} = {v:?}; \
                     decide its canonical round-trip form",
                    other as u32
                ),
            };
            assert_eq!(cycle_u(&u), expected, "{at}");
        }
    }
}

#[test]
fn accents_single_marks_roundtrip_precomposed_and_decomposed() {
    for (mark, _cmd, _above) in ACCENTS {
        for base in ['a', 'C', 'e', 'i', 'j', 'o', 's', 'S'] {
            let decomposed = format!("{base}{mark}");
            let u: String = decomposed.nfc().collect();
            let at = format!("base={base} mark=U+{:04X}", *mark as u32);
            let fwd = to_latex(&u).0;
            assert_eq!(to_latex(&decomposed).0, fwd, "{at}");
            assert_eq!(cv(&u), fwd, "{at}");
            if fwd.starts_with('{') {
                assert_eq!(
                    special_to_unicode(&fwd).as_deref(),
                    Some(u.as_str()),
                    "{at}"
                );
            }
            assert_eq!(to_unicode(&fwd), u, "{at}");
        }
    }
}

#[test]
fn accents_stacked_pairs_roundtrip() {
    // Every pair of marks on several bases: `{\'{\^e}}` must come back
    // as ế, not lose its outer accent (or leak the accent letter).
    for (m1, _, _) in ACCENTS {
        for (m2, _, _) in ACCENTS {
            for base in ['a', 'c', 'e', 'i', 'o'] {
                let u: String = [base, *m1, *m2].iter().collect::<String>().nfc().collect();
                let fwd = to_latex(&u).0;
                let at = format!(
                    "base={base} U+{:04X} U+{:04X} -> {fwd}",
                    *m1 as u32, *m2 as u32
                );
                assert_eq!(
                    special_to_unicode(&fwd).as_deref(),
                    Some(u.as_str()),
                    "{at}"
                );
                assert_eq!(to_unicode(&fwd), u, "{at}");
                assert_eq!(cv(&fwd), fwd, "{at}");
            }
        }
    }
}

#[test]
fn dotless_ij_under_below_and_above_marks() {
    // The dotless form is required when *any* mark sits above the
    // letter, even when a below mark is innermost.
    assert_eq!(cv("i\u{0323}\u{0301}"), r"{\'{\d{\i}}}");
    assert_eq!(cv("\u{1ECB}\u{0301}"), r"{\'{\d{\i}}}");
    assert_eq!(cv("j\u{0323}\u{0301}"), r"{\'{\d{\j}}}");
    assert_eq!(to_unicode(r"{\'{\d{\i}}}"), "\u{1ECB}\u{0301}");
    // Below-only marks keep the dotted letter.
    assert_eq!(cv("ị"), r"{\d{i}}");
    assert_eq!(cv("į"), r"{\k{i}}");
}

#[test]
fn accent_spellings_normalize_to_braced_form() {
    let must_brace: &[(&str, &str)] = &[
        (r#"\"o"#, r#"{\"o}"#),
        (r#"\"{o}"#, r#"{\"{o}}"#),
        (r#"\"{O}"#, r#"{\"{O}}"#),
        (r"\'e", r"{\'e}"),
        (r"\'{e}", r"{\'{e}}"),
        (r"\`a", r"{\`a}"),
        (r"\~n", r"{\~n}"),
        (r"\c{c}", r"{\c{c}}"),
        (r"\v{s}", r"{\v{s}}"),
        (r"\v{C}", r"{\v{C}}"),
        (r"\H{o}", r"{\H{o}}"),
        (r"\k{a}", r"{\k{a}}"),
        (r"\r{a}", r"{\r{a}}"),
        (r"\d{a}", r"{\d{a}}"),
        (r"\b{a}", r"{\b{a}}"),
        (r"\={a}", r"{\={a}}"),
        (r"\v C ech", r"{\v C} ech"),
        (r"\H o", r"{\H o}"),
        (r"\'{\i}", r"{\'{\i}}"),
        (r"E\~gecio\~glu", r"E{\~g}ecio{\~g}lu"),
    ];
    for (input, expected) in must_brace {
        assert_eq!(cv(input), *expected, "{input}");
        assert_eq!(cv(expected), *expected, "idempotent {expected}");
    }
}

#[test]
fn accent_and_markup_spellings_that_must_not_change() {
    for s in [
        r#"{\"o}"#,
        r"{\'e}",
        r"{\'{\i}}",
        r"{\'{\^e}}",
        r"\aa",
        r"\o",
        r"\ss",
        r"\l",
        r"{\ss}",
        r"\o{}",
        r"\ssx",
        r"E{\~g}ecio{\~g}lu",
        r"\emph{x}",
        r"\textsc{x}",
        r"\emph{\'e}",
        r"\textsc{NASA}",
        "{NASA}",
        "{{NASA}}",
        "{Proc. }",
        r"\Huge x",
        r"\v{ab}",
        r"\cite{x}",
        r"\vec{v}",
        r"\bar{x}",
        r"\bigskip",
        r"\\",
        r"\%",
        r"\&",
        r"\$",
        "--",
        "---",
        "{a} # {b}",
        r"jan # {x}",
        "plain",
        "",
    ] {
        assert_eq!(cv(s), s, "{s}");
    }
    // Math content is untouched; only the BibTeX case-protecting braces
    // around it (the documented `brace_math` normalization) are added.
    assert_eq!(cv("$x^2$"), "{$x^2$}");
    assert_eq!(cv(r#"$\"o$"#), r#"{$\"o$}"#);
    assert_eq!(to_unicode(r#"{$\"o$}"#), to_unicode(r#"$\"o$"#));
    assert_eq!(cv("$$x$$"), "$$x$$");
    assert!(math_problem("$$x$$").is_some());
}

#[test]
fn url_and_href_arguments_are_verbatim() {
    for s in [
        r"\url{https://x.org/é}",
        r"\url{https://x.org/α}",
        r"\url {https://x.org/é}",
        r"\url{https://x/{é}}",
        r"\url{a\}é}",
        r"\\url{é}",
        r"\url{https://x.org/a_b-c~d}",
    ] {
        let (out, unknown) = convert_value(s);
        assert_eq!(out, s, "{s}");
        assert!(
            unknown.is_empty(),
            "{s}: verbatim span reported {unknown:?}"
        );
    }
    // The link text of `\href` is ordinary text and still converts.
    assert_eq!(
        cv(r"\href{https://x.org/é}{Lien é}"),
        r"\href{https://x.org/é}{Lien {\'e}}"
    );
    assert_eq!(cv(r"{\href{é}{é}}"), r"{\href{é}{{\'e}}}");
    // A `$` inside the URL does not open math for what follows.
    assert_eq!(cv(r"\url{a$} \'{e}"), r"\url{a$} {\'{e}}");
    assert_eq!(cv(r"\url{a$b} é"), r"\url{a$b} {\'e}");
    // Longer command names and unterminated spans are not verbatim.
    assert_eq!(cv(r"\urlx{é}"), r"\urlx{{\'e}}");
    assert_eq!(cv(r"\url{é"), r"\url{{\'e}");
}

#[test]
fn escaped_backslash_before_dollar_does_not_swallow_math() {
    // `\\` is a line break; the `$` after it opens math. Only `\$` (an
    // odd run of backslashes) is a literal dollar.
    assert_eq!(to_latex(r"\\$α$").0, r"\\$\alpha$");
    assert_eq!(cv(r"\\$α$"), r"\\{$\alpha$}");
    assert_eq!(cv(r"\$α"), r"\${$\alpha$}");
    assert_eq!(cv(r"\\\$α"), r"\\\${$\alpha$}");
    assert_eq!(cv(r"cost \$5 and α"), r"cost \$5 and {$\alpha$}");
    assert_eq!(cv(r"\\$x$"), r"\\{$x$}");
}

#[test]
fn verbatim_fields_macros_and_macro_refs_in_database() {
    let mut db = BibDatabase::new();
    let mut e = crate::models::BibEntry::new("k", "article");
    e.fields.insert("title".into(), "Été α".into());
    for field in ["url", "doi", "eprint", "file", "pdf", "URL", "doi_alt"] {
        e.fields.insert(field.into(), "https://x/é".into());
    }
    e.fields.insert("month".into(), "é".into());
    e.macro_refs.insert("month".into(), "é".into());
    e.fields.insert("note".into(), "é".into());
    e.macro_refs.insert("note".into(), "something else".into());
    db.entries.push(e);
    db.macros.push(("proc".into(), "{Proc. }".into()));
    db.macros.push(("jx".into(), "{Jürgen}".into()));

    let rep = convert_database(&mut db);
    let entry = &db.entries[0];
    assert_eq!(entry.fields["title"], r"{\'E}t{\'e} {$\alpha$}");
    for field in ["url", "doi", "eprint", "file", "pdf", "URL", "doi_alt"] {
        assert_eq!(entry.fields[field], "https://x/é", "{field}");
    }
    // A macro reference equal to the old value tracks the conversion;
    // an unrelated recorded representation is left alone.
    assert_eq!(entry.fields["month"], r"{\'e}");
    assert_eq!(entry.macro_refs["month"], r"{\'e}");
    assert_eq!(entry.fields["note"], r"{\'e}");
    assert_eq!(entry.macro_refs["note"], "something else");
    // `@string` padding is significant and untouched; text converts.
    assert_eq!(db.macros[0].1, "{Proc. }");
    assert_eq!(db.macros[1].1, r#"{J{\"u}rgen}"#);
    assert_eq!(rep.values_converted, 4);

    for (name, expected) in [
        ("url", true),
        ("doi", true),
        ("eprint", true),
        ("file", true),
        ("pdf", true),
        ("URL", true),
        ("doi_alt", true),
        ("title", false),
        ("author", false),
        ("urldate", false),
    ] {
        assert_eq!(is_verbatim_field(name), expected, "{name}");
    }
}

#[test]
fn normalization_and_unmapped_characters() {
    // Precomposed and decomposed spellings give identical LaTeX.
    assert_eq!(cv("é"), cv("e\u{0301}"));
    assert_eq!(cv("ế"), cv("e\u{0302}\u{0301}"));
    assert_eq!(cv("Å"), cv("A\u{030A}"));
    // NBSP and thin spaces become ties / thin spaces.
    assert_eq!(cv("A\u{00A0}B"), "A~B");
    assert_eq!(cv("a\u{2009}b"), r"a\,b");
    assert_eq!(cv("a\u{202F}b"), r"a\,b");
    // Zero-width space and BOM are dropped by design; ZWJ/ZWNJ stay.
    assert_eq!(cv("a\u{200B}b"), "ab");
    assert_eq!(cv("a\u{FEFF}b"), "ab");
    let (out, unknown) = convert_value("a\u{200D}b");
    assert_eq!(out, "a\u{200D}b");
    assert_eq!(unknown, vec!['\u{200D}']);
    // Emoji sequences (joined by ZWJ) survive byte-for-byte, listed.
    let family = "👨\u{200D}👩\u{200D}👧";
    let (out, unknown) = convert_value(family);
    assert_eq!(out, family);
    assert!(unknown.contains(&'👨') && unknown.contains(&'\u{200D}'));
    // CJK, a combining mark with no LaTeX form, and a letter whose
    // decomposition is not ASCII are kept and reported, not dropped.
    let (out, unknown) = convert_value("张");
    assert_eq!(out, "张");
    assert_eq!(unknown, vec!['张']);
    let (out, unknown) = convert_value("\u{0301}a");
    assert_eq!(out, "\u{0301}a");
    assert_eq!(unknown, vec!['\u{0301}']);
    let (out, unknown) = convert_value("ά");
    assert_eq!(out, "ά");
    assert_eq!(unknown, vec!['ά']);
}

#[test]
fn special_to_unicode_rejects_non_accents_and_deep_nesting() {
    for s in [
        r"{\emph{x}}",
        r"{\v{ab}}",
        r"{\Huge}",
        r"{\unknown{e}}",
        "{NASA}",
        r"{\'}",
        "{}",
        r"{\'e}x",
        r"{\ssx}",
        r"{\url{x}}",
        "plain",
    ] {
        assert_eq!(special_to_unicode(s), None, "{s}");
    }
    let mut deep = r"{\'e}".to_string();
    for _ in 0..20 {
        deep = format!(r"{{\'{}}}", deep);
    }
    assert_eq!(special_to_unicode(&deep), None);
}

#[test]
fn mixed_content_cycles_are_stable() {
    for u in [
        "Été α–β ²",
        "Gödel — “Zürich” …",
        "Łódź, ß ¡hola!",
        "ếề ẫ ḉ",
        "a\u{00A0}b\u{2009}c",
        "ﬀ ﬁ ﬂ",
    ] {
        let once = cycle_u(u);
        assert_eq!(cycle_u(&once), once, "unicode cycle {u:?}");
        assert_eq!(lt_to_latex(&once), lt_to_latex(u), "latex form {u:?}");
    }
    for l in [
        r#"G\"odel"#,
        r"{\'{\^e}} $x^2$ and {\c{c}}",
        r"\emph{x} -- {\ss} $\alpha$",
        "{NASA} and $x^2$",
    ] {
        let once = cycle_l(l);
        assert_eq!(cycle_l(&once), once, "latex cycle {l}");
    }
}

#[test]
fn figure_dash_and_horizontal_bar_convert() {
    // U+2012 FIGURE DASH is the digit-width dash used in numeric ranges
    // (`3‒4` in a number/volume field); U+2015 HORIZONTAL BAR is an
    // em-dash form. Both were previously left as raw Unicode.
    for (input, expected) in [
        ("3‒4", "3--4"),
        ("12–13", "12--13"),
        ("a‒b", "a--b"),
        ("a―b", "a---b"),
        ("word―word", "word---word"),
    ] {
        assert_eq!(cv(input), expected, "{input:?}");
        assert_eq!(cv(expected), expected, "idempotent {expected:?}");
    }
    // The already-mapped dash characters keep their forms in numbers:
    // en dash is a range dash, the Unicode hyphens are plain hyphens.
    assert_eq!(cv("12–13"), "12--13");
    assert_eq!(cv("12‐13"), "12-13");
    assert_eq!(cv("12‑13"), "12-13");
    assert_eq!(cv("12—13"), "12---13");
}

#[test]
#[ignore = "design question: U+2212 MINUS SIGN is a math symbol \
     everywhere (in math it must stay the ASCII minus, outside math it \
     becomes `$-$`, e.g. in a title). In a numeric-range field such as \
     volume (`12−13`) a range dash may be wanted instead; decide \
     whether numeric fields get their own dash handling"]
fn design_question_minus_sign_in_numeric_range() {
    assert_eq!(cv("12−13"), "12--13");
}

#[test]
#[ignore = "design question: the tie accent \\t{aa} (U+0361 between the letters) \
     is in neither table; adding it touches the accent-command guards that \
     keep longer commands like \\text... untouched"]
fn design_question_tie_accent() {
    assert_eq!(cv("a\u{0361}a"), r"\t{aa}");
    assert_eq!(to_unicode(r"\t{aa}"), "a\u{0361}a");
}

#[test]
#[ignore = "design question: a soft hyphen in plain-text export. The forward \
     table writes U+00AD as \\-, but the decoder drops \\- entirely; decide \
     whether plain text should carry U+00AD or nothing"]
fn design_question_soft_hyphen_in_plain_text() {
    assert_eq!(to_unicode(r"a\-b"), "a\u{00AD}b");
    assert_eq!(cv("a\u{00AD}b"), r"a\-b");
}

#[test]
#[ignore = "design question: \\doi{...} and \\path{...} arguments are literals \
     like \\url arguments, but only \\url/\\href are treated verbatim today"]
fn design_question_doi_and_path_commands_verbatim() {
    assert_eq!(cv(r"\doi{10.1/é}"), r"\doi{10.1/é}");
    assert_eq!(cv(r"\path{é}"), r"\path{é}");
}
