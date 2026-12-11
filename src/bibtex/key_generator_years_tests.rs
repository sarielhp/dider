use super::styles_tests::make_test_entry;
#[allow(unused_imports)]
use super::*;

#[test]
fn test_iso_date_year_extraction() {
    let mut entry = BibEntry::new("dummy", "article");
    entry
        .fields
        .insert("author".to_string(), "Donald E. Knuth".to_string());
    entry
        .fields
        .insert("title".to_string(), "Literate Programming".to_string());
    entry
        .fields
        .insert("date".to_string(), "2024-05-01".to_string());

    assert_eq!(KeyGenerator::generate_year(&entry), "24");
    assert_eq!(KeyGenerator::generate_full_year(&entry), "2024");
    assert_eq!(KeyGenerator::generate(&entry), "k-lp-24");
}

#[test]
fn test_extract_years_day_first_and_text_prefixes() {
    let mut e1 = BibEntry::new("k1", "article");
    e1.fields.insert("year".to_string(), "May 2023".to_string());
    assert_eq!(
        KeyGenerator::extract_years(&e1),
        ("23".to_string(), "2023".to_string())
    );

    let mut e2 = BibEntry::new("k2", "article");
    e2.fields
        .insert("date".to_string(), "15-05-2023".to_string());
    assert_eq!(
        KeyGenerator::extract_years(&e2),
        ("23".to_string(), "2023".to_string())
    );

    let mut e3 = BibEntry::new("k3", "article");
    e3.fields
        .insert("year".to_string(), "Spring 2021".to_string());
    assert_eq!(
        KeyGenerator::extract_years(&e3),
        ("21".to_string(), "2021".to_string())
    );

    let mut e4 = BibEntry::new("k4", "article");
    e4.fields.insert("year".to_string(), "ca. 1998".to_string());
    assert_eq!(
        KeyGenerator::extract_years(&e4),
        ("98".to_string(), "1998".to_string())
    );

    let mut e5 = BibEntry::new("k5", "article");
    e5.fields.insert("year".to_string(), "98".to_string());
    assert_eq!(
        KeyGenerator::extract_years(&e5),
        ("98".to_string(), "1998".to_string())
    );

    let mut e6 = BibEntry::new("k6", "article");
    e6.fields.insert("year".to_string(), "03".to_string());
    assert_eq!(
        KeyGenerator::extract_years(&e6),
        ("03".to_string(), "2003".to_string())
    );
}

#[test]
fn test_regression_issue_12_extract_years_pivot_and_4d() {
    let mut e1 = BibEntry::new("k1", "article");
    e1.set_field("year", "'50");
    let (y2_1, y4_1) = KeyGenerator::extract_years(&e1);
    assert_eq!(y2_1, "50");
    assert_eq!(y4_1, "1950");

    let mut e2 = BibEntry::new("k2", "article");
    e2.set_field("date", "1000 BCE tablet, ed. 2019");
    let (y2_2, y4_2) = KeyGenerator::extract_years(&e2);
    assert_eq!(y2_2, "19");
    assert_eq!(y4_2, "2019");
}

#[test]
fn test_year_fallback_to_date_when_year_unusable() {
    for year in ["", "n.d."] {
        let mut entry = BibEntry::new("dummy", "article");
        entry.set_field("author", "Donald E. Knuth");
        entry.set_field("title", "Literate Programming");
        entry.set_field("year", year);
        entry.set_field("date", "2024-05-01");
        assert_eq!(
            KeyGenerator::extract_years(&entry),
            ("24".to_string(), "2024".to_string()),
            "year: {year:?}"
        );
        assert_eq!(KeyGenerator::generate(&entry), "k-lp-24");
    }

    let mut entry = BibEntry::new("dummy", "article");
    entry.set_field("year", "2020");
    entry.set_field("date", "1999-01-01");
    assert_eq!(
        KeyGenerator::extract_years(&entry),
        ("20".to_string(), "2020".to_string())
    );
}

#[test]
fn test_out_of_range_years_still_extract() {
    for (year, expected) in [
        ("1750", ("50", "1750")),
        ("1799", ("99", "1799")),
        ("2100", ("00", "2100")),
        ("9999", ("99", "9999")),
        ("1000", ("00", "1000")),
    ] {
        let mut entry = BibEntry::new("dummy", "article");
        entry.set_field("year", year);
        assert_eq!(
            KeyGenerator::extract_years(&entry),
            (expected.0.to_string(), expected.1.to_string()),
            "year: {year}"
        );
    }

    let entry = make_test_entry("Alice Smith", "Test Title", "1750");
    assert_eq!(KeyGenerator::generate(&entry), "s-tt-50");
}

#[test]
fn test_missing_year_defaults_to_00() {
    let mut entry = BibEntry::new("dummy", "article");
    entry.set_field("author", "Donald E. Knuth");
    entry.set_field("title", "Literate Programming");
    assert_eq!(
        KeyGenerator::extract_years(&entry),
        ("00".to_string(), "2000".to_string())
    );
    assert_eq!(KeyGenerator::generate(&entry), "k-lp-00");
}

#[test]
fn test_non_ascii_year_digits_do_not_panic() {
    for year in ["20\u{1d7d0}\u{1d7d2}", "٢٠٢٤"] {
        let mut entry = BibEntry::new("dummy", "article");
        entry.set_field("year", year);
        assert_eq!(
            KeyGenerator::extract_years(&entry),
            ("00".to_string(), "2000".to_string()),
            "year: {year:?}"
        );
    }
}
