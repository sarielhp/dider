use super::*;

fn conv(s: &str) -> String {
    to_latex(s).0
}

#[test]
fn accented_letters() {
    assert_eq!(conv("Erdős"), "Erd{\\H{o}}s");
    assert_eq!(conv("Gödel"), "G{\\\"o}del");
    assert_eq!(conv("Café"), "Caf{\\'e}");
    assert_eq!(conv("Čech"), "{\\v{C}}ech");
    assert_eq!(conv("Ç"), "{\\c{C}}");
    assert_eq!(conv("Łukasz Kowalik"), "{\\L}ukasz Kowalik");
    assert_eq!(conv("Håstad"), "H{\\aa}stad");
    assert_eq!(conv("Paß"), "Pa{\\ss}");
    assert_eq!(conv("Ñ"), "{\\~N}");
    assert_eq!(conv("ą"), "{\\k{a}}");
}

#[test]
fn dotless_i_and_stacked_accents() {
    assert_eq!(conv("í"), "{\\'{\\i}}");
    assert_eq!(conv("ï"), "{\\\"{\\i}}");
    assert_eq!(conv("į"), "{\\k{i}}");
    assert_eq!(conv("ế"), "{\\'{\\^e}}");
    // Decomposed input (e + combining acute) is handled the same way.
    assert_eq!(conv("e\u{0301}"), "{\\'e}");
}

#[test]
fn punctuation_and_spaces() {
    assert_eq!(conv("1–10"), "1--10");
    assert_eq!(conv("a — b"), "a --- b");
    assert_eq!(conv("“quoted” ‘x’"), "``quoted'' `x'");
    assert_eq!(conv("A.\u{00A0}B"), "A.~B");
    assert_eq!(conv("e\u{FB03}cient"), "efficient");
}

#[test]
fn math_symbols_outside_and_inside_math() {
    assert_eq!(conv("α-approximation"), "$\\alpha$-approximation");
    assert_eq!(conv("O(n²)"), "O(n$^{2}$)");
    assert_eq!(conv("εδ"), "$\\varepsilon\\delta$");
    assert_eq!(conv("$α$"), "$\\alpha$");
    assert_eq!(conv("$αn$"), "$\\alpha n$");
    assert_eq!(conv("$x ≤ y$"), "$x \\le y$");
    assert_eq!(conv("cost \\$5 and α"), "cost \\$5 and $\\alpha$");
}

#[test]
fn unknown_characters_are_kept_and_listed() {
    let (out, unknown) = to_latex("Zhang 张 and ș");
    assert_eq!(out, "Zhang 张 and ș");
    assert_eq!(unknown, vec!['张', 'ș']);
}

#[test]
fn conversion_is_idempotent_and_ascii_untouched() {
    for s in ["Erdős–Rényi", "α ≤ β", "{\\\"o}", "plain"] {
        let once = conv(s);
        assert_eq!(conv(&once), once);
    }
}

#[test]
fn database_skips_urls_and_converts_strings() {
    let mut db = BibDatabase::new();
    let mut e = crate::models::BibEntry::new("k", "article");
    e.fields.insert("author".into(), "Pál Erdős".into());
    e.fields.insert("url".into(), "https://x.org/é".into());
    db.entries.push(e);
    db.macros.push(("jx".into(), "{Jürgen}".into()));
    let rep = convert_database(&mut db);
    assert_eq!(rep.values_converted, 2);
    assert_eq!(db.entries[0].fields["author"], "P{\\'a}l Erd{\\H{o}}s");
    assert_eq!(db.entries[0].fields["url"], "https://x.org/é");
    assert_eq!(db.macros[0].1, "{J{\\\"u}rgen}");
}

#[test]
fn math_gets_braces_so_bibtex_keeps_its_case() {
    let b = |s: &str| convert_value(s).0;
    assert_eq!(b("On $\\Delta$-Graphs"), "On {$\\Delta$}-Graphs");
    assert_eq!(b("$N$ and \\(M\\)"), "{$N$} and {$M$}");
    assert_eq!(b("Δ-graphs"), "{$\\Delta$}-graphs");
    assert_eq!(b("$x \\$ y$ costs \\$5"), "{$x \\$ y$} costs \\$5");
    assert_eq!(b("$\\{a\\}$"), "{$\\{a\\}$}");
    // Already braced, odd `$`, display math: unchanged.
    for s in [
        "{$N^2$}",
        "{On $N$ Points}",
        "${N}$x$",
        "$$x$$",
        "cost \\$5",
    ] {
        assert_eq!(b(s), s, "{s}");
    }
    assert!(math_problem("$a$$b$").is_some());
    assert!(math_problem("${N}$x$").is_some());
    assert!(math_problem("$a$ costs \\$5").is_none());
    let once = b("Erdős on $\\Delta$ and α");
    assert_eq!(b(&once), once);
}

#[test]
fn special_characters_map_back_to_unicode() {
    assert_eq!(special_to_unicode("{\\H{o}}").as_deref(), Some("ő"));
    assert_eq!(special_to_unicode("{\\\"o}").as_deref(), Some("ö"));
    assert_eq!(special_to_unicode("{\\'e}").as_deref(), Some("é"));
    assert_eq!(special_to_unicode("{\\v C}").as_deref(), Some("Č"));
    assert_eq!(special_to_unicode("{\\'\\i}").as_deref(), Some("í"));
    assert_eq!(special_to_unicode("{\\ss}").as_deref(), Some("ß"));
    assert_eq!(special_to_unicode("{\\emph{x}}"), None);
    // Every letter `to_latex` writes as a special character maps back.
    for c in "őöéČíßŁåçñûǎęż".chars() {
        let latex = to_latex(&c.to_string()).0;
        assert_eq!(special_to_unicode(&latex), Some(c.to_string()), "{latex}");
    }
}

#[test]
fn bare_accents_get_braces() {
    let b = |s: &str| convert_value(s).0;
    assert_eq!(b("Erd\\H{o}s"), "Erd{\\H{o}}s");
    assert_eq!(b("G\\\"odel"), "G{\\\"o}del");
    assert_eq!(b("\\v C ech"), "{\\v C} ech");
    assert_eq!(b("\\'\\i"), "{\\'\\i}");
    assert_eq!(b("\\c{c}\\c{s}"), "{\\c{c}}{\\c{s}}");
    // Already braced, inside braces, in math, longer commands, `\\`.
    for s in [
        "{\\\"o}",
        "{\\H{o}}",
        "{Erd\\H{o}s}",
        "{$\\v{x}$}",
        "\\Huge x",
        "\\url{x}",
        "\\v{ab}",
        "a\\\\H x",
        "\\def x",
    ] {
        assert_eq!(b(s), s, "{s}");
    }
    let once = b("Erd\\H{o}s and Erdős");
    assert_eq!(b(&once), once);
}
