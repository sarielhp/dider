#[allow(unused_imports)]
use super::*;

pub(crate) fn make_test_entry(author: &str, title: &str, year: &str) -> BibEntry {
    let mut entry = BibEntry::new("dummy", "article");
    entry
        .fields
        .insert("author".to_string(), author.to_string());
    entry.fields.insert("title".to_string(), title.to_string());
    entry.fields.insert("year".to_string(), year.to_string());
    entry
}

#[test]
fn test_specs_style() {
    let entry = make_test_entry(
        "T. H. Cormen and C. E. Leiserson",
        "Fast Approximation Algorithms for Maximum Matching Problems",
        "1998",
    );
    assert_eq!(KeyGenerator::generate(&entry), "cl-faamm-98");
}

#[test]
fn test_author_year_style() {
    let entry = make_test_entry("Donald E. Knuth", "Literate Programming", "1984");
    assert_eq!(
        KeyGenerator::generate_with_style(&entry, "author_year"),
        "knuth1984"
    );
    assert_eq!(
        KeyGenerator::generate_with_style(&entry, "authoryear"),
        "knuth1984"
    );
}

#[test]
fn test_alpha_single_and_multi_author() {
    let single = make_test_entry("Donald E. Knuth", "Literate Programming", "1984");
    assert_eq!(KeyGenerator::generate_with_style(&single, "alpha"), "Knu84");

    let multi = make_test_entry(
        "Ronald L. Graham and Donald E. Knuth and Oren Patashnik",
        "Concrete Mathematics",
        "1989",
    );
    assert_eq!(KeyGenerator::generate_with_style(&multi, "alpha"), "GKP89");
}

#[test]
fn test_better_bibtex_style() {
    let entry = make_test_entry("Donald E. Knuth", "Literate Programming", "1984");
    assert_eq!(
        KeyGenerator::generate_with_style(&entry, "better_bibtex"),
        "knuth1984literate"
    );
    assert_eq!(
        KeyGenerator::generate_with_style(&entry, "bbt"),
        "knuth1984literate"
    );
}

#[test]
fn test_emacs_style() {
    let entry = make_test_entry("Donald E. Knuth", "Literate Programming", "1984");
    assert_eq!(
        KeyGenerator::generate_with_style(&entry, "emacs"),
        "knuth_1984_lp"
    );
}

#[test]
fn test_custom_pattern() {
    let entry = make_test_entry("Donald E. Knuth", "Literate Programming", "1984");
    assert_eq!(
        KeyGenerator::generate_with_style(&entry, "[Author]_[year:4]"),
        "Knuth_1984"
    );
    assert_eq!(
        KeyGenerator::generate_with_style(&entry, "[auth:lower]-[year:2]-[title]"),
        "k-84-lp"
    );
}

#[test]
fn test_generate_from_pattern_all_tokens_and_literals() {
    let mut entry = BibEntry::new("orig_key", "article");
    entry
        .fields
        .insert("author".to_string(), "Donald E. Knuth".to_string());
    entry.fields.insert(
        "title".to_string(),
        "Literate Programming in Practice".to_string(),
    );
    entry.fields.insert("year".to_string(), "1984".to_string());

    let pattern = "PREFIX_[auth:lower]_[auth:upper]_[author:lower]_[author:upper]_[Author]_[year:4]_[year:2]_[title]_[firstword]_[Firstword]_[veryshorttitle]_[unrecognized_token]_SUFFIX";
    let key = KeyGenerator::generate_from_pattern(&entry, pattern);

    assert!(key.starts_with("PREFIX_"));
    assert!(key.ends_with("_[unrecognized_token]_SUFFIX"));
    assert!(key.contains("k_K_knuth_KNUTH_Knuth_1984_84_"));
    assert!(key.contains("_literate_Literate_literate_"));

    let no_bracket = "plain-literal-key";
    assert_eq!(
        KeyGenerator::generate_from_pattern(&entry, no_bracket),
        "plain-literal-key"
    );

    assert_eq!(
        KeyGenerator::generate_from_pattern(&entry, "[author]_[year:4]"),
        "knuth_1984"
    );
}

#[test]
fn test_style_names_case_whitespace_and_unknown_fallback() {
    let entry = make_test_entry("Donald E. Knuth", "Literate Programming", "1984");
    assert_eq!(
        KeyGenerator::generate_with_style(&entry, " SPECS "),
        "k-lp-84"
    );
    assert_eq!(KeyGenerator::generate_with_style(&entry, "Alpha"), "Knu84");
    assert_eq!(
        KeyGenerator::generate_with_style(&entry, "AUTHOR_YEAR"),
        "knuth1984"
    );
    assert_eq!(
        KeyGenerator::generate_with_style(&entry, " BBT "),
        "knuth1984literate"
    );
    assert_eq!(
        KeyGenerator::generate_with_style(&entry, "nonsense-style"),
        "k-lp-84"
    );
}

#[test]
fn test_custom_pattern_missing_fields_and_unclosed_token() {
    let mut bare = BibEntry::new("dummy", "misc");
    bare.set_field("year", "");
    assert_eq!(
        KeyGenerator::generate_from_pattern(
            &bare,
            "[auth]-[author]-[title]-[firstword]-[year:2]-[year:4]"
        ),
        "key-key-notitle-notitle-00-2000"
    );

    let entry = make_test_entry("Donald E. Knuth", "Literate Programming", "1984");
    assert_eq!(
        KeyGenerator::generate_from_pattern(&entry, "[Author"),
        "[Author"
    );
    assert_eq!(
        KeyGenerator::generate_with_style(&entry, "[Author"),
        "k-lp-84"
    );
}

#[test]
fn test_other_styles_missing_creator_and_title() {
    let mut entry = BibEntry::new("dummy", "misc");
    entry.set_field("year", "1984");
    assert_eq!(KeyGenerator::generate(&entry), "key-notitle-84");
    assert_eq!(
        KeyGenerator::generate_with_style(&entry, "author_year"),
        "key1984"
    );
    assert_eq!(
        KeyGenerator::generate_with_style(&entry, "better_bibtex"),
        "key1984notitle"
    );
    assert_eq!(
        KeyGenerator::generate_with_style(&entry, "emacs"),
        "key_1984_notitle"
    );
}
