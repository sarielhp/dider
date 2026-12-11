//! Adversarial tests for surname bracing and empty-field removal in
//! `cleanup` (both applied by `bibfile fix`): hyphenated surnames become
//! `Har{-}Peled`, first names and initials keep their hyphens, and every
//! empty form is dropped. Idempotence is checked for every case.

use super::*;

fn braced(input: &str, expected: &str) {
    let (out, _changed) = brace_surnames(input);
    assert_eq!(out, expected, "surnames {input:?}");
    let (twice, changed_twice) = brace_surnames(&out);
    assert_eq!(twice, out, "surnames not idempotent: {input:?}");
    assert!(changed_twice.is_empty(), "surnames second pass: {input:?}");
}

#[test]
fn hyphenated_surnames_must_be_braced() {
    for (input, expected) in [
        ("Sariel Har-Peled", "Sariel Har{-}Peled"),
        ("Har-Peled, Sariel", "Har{-}Peled, Sariel"),
        ("A. {Har-Peled}", "A. Har{-}Peled"),
        ("A. {{Har-Peled}}", "A. Har{-}Peled"),
        ("A. Har{-}Peled", "A. Har{-}Peled"),
        ("A. Har-Peled-Sanchez", "A. Har{-}Peled{-}Sanchez"),
        // Three-part names: only the last word (or the pre-comma part)
        // is the surname.
        ("Jean-Pierre Har-Peled", "Jean-Pierre Har{-}Peled"),
        ("Hans-Peter~Kriegel-Schmidt", "Hans-Peter~Kriegel{-}Schmidt"),
        ("Smith-Jones, Jr., John", "Smith{-}Jones, Jr., John"),
        // Particles before a comma belong to the surname part.
        ("de Har-Peled, Jean", "de Har{-}Peled, Jean"),
        ("van Har-Peled, Jean", "van Har{-}Peled, Jean"),
        ("Jean de Har-Peled", "Jean de Har{-}Peled"),
        // Ties around `and` separate names too.
        ("Har-Peled~and~Smith-Jones", "Har{-}Peled~and~Smith{-}Jones"),
        ("Har-Peled and Smith-Jones", "Har{-}Peled and Smith{-}Jones"),
        // A dash run (from an en/em dash, or written `--`) is one sep.
        ("Har--Peled, Jean", "Har{-}Peled, Jean"),
        ("A. Smith---Jones", "A. Smith{-}Jones"),
        // Unicode dashes in a surname, before any conversion.
        ("Har–Peled, Jean", "Har{-}Peled, Jean"),
        ("Har‐Peled, Jean", "Har{-}Peled, Jean"),
        ("Har‒Peled, Jean", "Har{-}Peled, Jean"),
        // The `fix` pipeline order (Unicode conversion first, then
        // bracing) lands on the same form.
        ("Har—Peled, Jean", "Har{-}Peled, Jean"),
    ] {
        braced(input, expected);
    }
    let (converted, _) = crate::unicode_latex::convert_value("Har—Peled, Jean");
    let (out, _) = brace_surnames(&converted);
    assert_eq!(out, "Har{-}Peled, Jean", "pipeline conversion then bracing");
}

#[test]
fn names_that_must_not_be_braced() {
    for input in [
        "Jean-Pierre Serre",       // hyphenated first name
        "Doe, Jean-Pierre",        // first name after the comma
        "Jean-Pierre~Serre",       // first name tied to the surname
        "J.-P. Serre",             // hyphenated initials, first names
        "Serre, J.-P.",            // initials after the comma
        "J.-P.",                   // a lone initials token
        "Mary Har-Peled Smith",    // hyphenated middle name, surname Smith
        "Charles de Gaulle",       // particles, no hyphen
        "Ludwig van Beethoven",    // particle name, no hyphen
        "Mary Brandeis",           // no hyphen at all
        "A. Ber\\-nard",           // explicit discretionary hyphen hint
        "A. {de-Silva}",           // lowercase (von) start keeps braces
        "{IEEE Computer-Society}", // corporate name with a space
        "A. Har- Peled",           // hyphen at a word end (before a space)
        "A. -Peled",               // leading hyphen
        "A. Har-",                 // trailing hyphen
        // Already in dblp form:
        "S. Har{-}Peled",
    ] {
        braced(input, input);
    }
}

#[test]
fn empty_value_forms_are_all_empty() {
    for value in [
        "", " ", "\t\n", "{}", "{ }", "{{}}", "{{ }}", "\"\"", "\" \"", "{}{}", "{} {}",
        "{\"{}\"}", "{\\ }", "\u{00A0}", "\u{200B}", "\u{FEFF}", " {} ",
    ] {
        assert!(is_empty_value(value), "empty {value:?}");
    }
    for value in ["T", "0", "{T}", "x y", "\\alpha", "{NASA}", "a{}b"] {
        assert!(!is_empty_value(value), "not empty {value:?}");
    }
}

#[test]
fn drop_empty_fields_removes_every_empty_form() {
    let mut db = BibDatabase::new();
    let mut entry = BibEntry::new("k", "article");
    for (field, value) in [
        ("note", ""),
        ("url", "{}"),
        ("title", "{ }"),
        ("month", "{{}}"),
        ("doi", "\"\""),
        ("pages", "{}{}"),
        ("author", "Smith"),
        ("year", "2020"),
        ("number", "0"),
    ] {
        entry.set_field(field, value);
    }
    db.insert(entry);
    assert_eq!(drop_empty_fields(&mut db), 6);
    let left: Vec<&str> = db.entries[0].fields.keys().map(String::as_str).collect();
    assert_eq!(left.len(), 3, "{left:?}");
    for kept in ["author", "year", "number"] {
        assert!(db.entries[0].fields.contains_key(kept), "lost {kept}");
    }
    // Idempotent: a second pass removes nothing.
    assert_eq!(drop_empty_fields(&mut db), 0);
}

#[test]
#[ignore = "design question: a lone hyphenated token (`Jean-Pierre` with \
     no other name) is parsed by BibTeX as a last name, so bracing it \
     follows BibTeX; but it might have been meant as a first name \
     fragment. Decide whether a single-token author value should be \
     treated as a surname at all"]
fn design_question_single_hyphenated_token() {
    braced("Jean-Pierre", "Jean-Pierre");
}
