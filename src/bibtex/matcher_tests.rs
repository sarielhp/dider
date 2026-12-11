use super::*;
use std::collections::HashMap;

#[test]
fn lastnames_agree_across_name_formats() {
    let both = |a: &str, b: &str| {
        assert_eq!(
            Matcher::extract_lastnames(a),
            Matcher::extract_lastnames(b),
            "{a} / {b}"
        );
    };
    both("S. {Har{-}Peled}", "Har-Peled, Sariel");
    both(
        "Sariel Har-Peled and Jim Ruppert",
        "Har-Peled, S. and Ruppert, J.",
    );
    both("A. F. van der Stappen", "van der Stappen, A. F.");
    both("Peter van {Emde Boas}", "Emde Boas, P. van");
    both("U.~Feige", "U. Feige");
    both("Yong-Yeol~Ahn and Sue Moon", "Y.Y. Ahn and S. Moon");
    assert_eq!(
        Matcher::extract_lastnames("S. Har-Peled"),
        vec!["har peled"]
    );
}

#[test]
fn test_clean_doi() {
    assert_eq!(
        Matcher::clean_doi("https://doi.org/10.1145/299649.299783"),
        "10.1145/299649.299783"
    );
    assert_eq!(
        Matcher::clean_doi("doi:10.1109/dac.1988.14808"),
        "10.1109/dac.1988.14808"
    );
}

#[test]
fn test_is_doi_link_and_extract_doi() {
    assert!(Matcher::is_doi_link(
        "https://doi.org/10.1145/299649.299783"
    ));
    assert!(Matcher::is_doi_link("http://dx.doi.org/10.1000/182"));
    assert!(Matcher::is_doi_link("https://doi.org/10.1234/bad_doi"));
    assert!(Matcher::is_doi_link("doi:10.1000/182"));
    assert!(Matcher::is_doi_link("10.1000/182"));

    assert_eq!(
        Matcher::extract_doi_from_url("https://doi.org/10.1145/299649.299783"),
        Some("10.1145/299649.299783".to_string())
    );
    assert_eq!(
        Matcher::extract_doi_from_url("http://dx.doi.org/10.1000/182"),
        Some("10.1000/182".to_string())
    );
    assert_eq!(
        Matcher::extract_doi_from_url("https://doi.org/10.1007/BFb0023820"),
        Some("10.1007/BFb0023820".to_string())
    );

    assert!(!Matcher::is_doi_link("https://arxiv.org/abs/2104.12345"));
    assert!(!Matcher::is_doi_link("https://example.com/paper.pdf"));
    assert!(!Matcher::is_doi_link("https://doi.org/"));
    assert_eq!(
        Matcher::extract_doi_from_url("https://example.com/foo"),
        None
    );
}

#[test]
fn test_doi_trailing_dot_and_glued_http_url_stripped() {
    // A DOI never ends with "." (sentence punctuation after the DOI).
    assert_eq!(
        Matcher::extract_doi_from_url("https://doi.org/10.1145/1008731.1008736."),
        Some("10.1145/1008731.1008736".to_string())
    );
    assert_eq!(
        Matcher::clean_doi("10.1145/1008731.1008736."),
        "10.1145/1008731.1008736"
    );
    // A DOI extracted from a URL never contains a nested "http" URL.
    assert_eq!(
        Matcher::extract_doi_from_url(
            "https://doi.org/10.4230/LIPIcs.ICDT.2017.11.https://doi.org/10.4230/LIPIcs.ICDT.2017.11"
        ),
        Some("10.4230/LIPIcs.ICDT.2017.11".to_string())
    );
    assert_eq!(
        Matcher::clean_doi("10.4230/LIPIcs.SEA.2017.7.https://drops.dagstuhl.de/opus/7632/"),
        "10.4230/lipics.sea.2017.7"
    );
}

#[test]
fn test_matcher_score() {
    let mut fields = HashMap::new();
    fields.insert(
        "title".to_string(),
        "Theory of Reproducing Kernels".to_string(),
    );
    fields.insert("author".to_string(), "N. Aronszajn".to_string());
    fields.insert("year".to_string(), "1950".to_string());
    let entry = BibEntry {
        key: "Aronszajn1950".to_string(),
        entry_type: "article".to_string(),
        fields,
        former_keys: Vec::new(),
        macro_refs: std::collections::HashMap::new(),
        leading_comments: Vec::new(),
    };

    let candidate = Candidate {
        source: "crossref".to_string(),
        title: Some("Theory of reproducing kernels".to_string()),
        authors: vec!["N Aronszajn".to_string()],
        year: Some("1950".to_string()),
        doi: Some("10.1090/S0002-9947-1950-0051437-7".to_string()),
        ..Default::default()
    };

    let score = Matcher::score(&entry, &candidate);
    assert!(score >= 0.85);
}

#[test]
fn test_matcher_regexes_and_empty_title() {
    // 1. Unicode letters preserved
    let norm = Matcher::normalize_text("École Normale");
    assert!(norm.contains("école"), "Expected accents preserved: {norm}");

    // 2. Empty title similarity scores 0.0
    let mut e1 = BibEntry::new("article", "k1");
    e1.fields.insert("title".to_string(), "!!!".to_string());
    let c1 = Candidate {
        title: Some("???".to_string()),
        ..Default::default()
    };
    assert_eq!(Matcher::compute_title_similarity(&e1, &c1), 0.0);

    // 3. Comma-separated authors & LaTeX accents
    let authors = r"Knuth, Donald E. and Leslie Lamport and Ir{\'e}n{\'e}e-Jules Bienaym{\'e}";
    let lastnames = Matcher::extract_lastnames(authors);
    assert_eq!(lastnames, vec!["knuth", "lamport", "bienayme"]);

    // 4. YEAR_RE matches 4 digits
    assert!(YEAR_RE.is_match("Published in 2021"));
    assert!(!YEAR_RE.is_match("dddd"));
}

#[test]
fn test_strip_latex_handles_urls_font_switches_and_letter_accents() {
    assert_eq!(Matcher::strip_latex(r"\underline{Foo} Bar"), "Foo Bar");
    assert_eq!(
        Matcher::strip_latex(r"\url{http://x.org} Url Title").trim(),
        "Url Title"
    );
    assert_eq!(
        Matcher::strip_latex(r"{\em Emphasized} Title").trim(),
        "Emphasized Title"
    );
    assert_eq!(
        Matcher::strip_latex(r"\href{u}{Linked} Title"),
        "Linked Title"
    );
    assert_eq!(Matcher::strip_latex(r"\emph{Kept} Words"), "Kept Words");
    assert_eq!(
        Matcher::strip_latex(r"Erd{\H o}s and \v{C}apek"),
        "Erdos and Capek"
    );
    assert_eq!(
        Matcher::strip_latex(r#"\"{U}ber {\"O}sterlund"#),
        "Uber Osterlund"
    );
}

#[test]
fn test_matcher_normalize_text_zero_regex_equivalence() {
    assert_eq!(
        Matcher::normalize_text("   -- Hello, World! --   "),
        "hello world"
    );
    assert_eq!(
        Matcher::normalize_text("Hélène & François: L'été (2024)"),
        "hélène françois l été 2024"
    );
    assert_eq!(Matcher::normalize_text("!!!???"), "");
    assert_eq!(Matcher::normalize_text("word"), "word");
}

#[test]
fn test_matcher_prepared_entry_equivalence() {
    let mut fields = HashMap::new();
    fields.insert(
        "title".to_string(),
        "Fast Matrix Multiplication Revisited".to_string(),
    );
    fields.insert("author".to_string(), "V. Williams and R. Xu".to_string());
    fields.insert("year".to_string(), "2023".to_string());
    fields.insert("doi".to_string(), "10.1145/3618260.3649767".to_string());
    let entry = BibEntry {
        key: "Williams2023".to_string(),
        entry_type: "inproceedings".to_string(),
        fields,
        former_keys: Vec::new(),
        macro_refs: std::collections::HashMap::new(),
        leading_comments: Vec::new(),
    };

    let prepared = Matcher::prepare_entry(&entry);

    let cand_exact = Candidate {
        source: "crossref".to_string(),
        title: Some("Fast Matrix Multiplication Revisited".to_string()),
        authors: vec!["Virginia Williams".to_string(), "Renfei Xu".to_string()],
        year: Some("2023".to_string()),
        doi: Some("10.1145/3618260.3649767".to_string()),
        ..Default::default()
    };

    assert_eq!(
        Matcher::score(&entry, &cand_exact),
        Matcher::score_prepared(&prepared, &cand_exact)
    );

    let cand_fuzzy = Candidate {
        source: "dblp".to_string(),
        title: Some("Fast Matrix Multiplication Revisited".to_string()),
        authors: vec!["Virginia Vassilevska Williams".to_string()],
        year: Some("2023".to_string()),
        doi: None,
        ..Default::default()
    };

    let score_orig = Matcher::score(&entry, &cand_fuzzy);
    let score_prep = Matcher::score_prepared(&prepared, &cand_fuzzy);
    assert_eq!(score_orig, score_prep);
    assert!(score_orig > 0.8);
}

#[test]
fn test_matcher_score_similarity() {
    assert_eq!(Matcher::score_similarity("", "foo"), 0.0);
    assert_eq!(
        Matcher::score_similarity(
            "Fast Matrix Multiplication Revisited",
            "fast matrix multiplication revisited"
        ),
        1.0
    );
    let sim = Matcher::score_similarity(
        "Fast Matrix Multiplication Revisited.",
        "Fast Matrix Multiplication Revisited",
    );
    assert!(sim > 0.99);
}

fn score_entry(title: &str, author: &str, year: &str, journal: Option<&str>) -> BibEntry {
    let mut entry = BibEntry::new("k", "article");
    entry.set_field("title", title);
    entry.set_field("author", author);
    entry.set_field("year", year);
    if let Some(journal) = journal {
        entry.set_field("journal", journal);
    }
    entry
}

fn score_cand(title: &str, authors: &[&str], year: &str, journal: Option<&str>) -> Candidate {
    Candidate {
        source: "crossref".to_string(),
        title: Some(title.to_string()),
        authors: authors.iter().map(|a| a.to_string()).collect(),
        year: Some(year.to_string()),
        journal: journal.map(str::to_string),
        ..Default::default()
    }
}

#[test]
fn bogus_generic_title_and_common_surname_do_not_auto_accept() {
    // The observed import: Doe + "Test Title Words" + 2019 must not
    // score 100% from an exact generic title and a surname overlap.
    for title in [
        "Test Title Words",
        "Introduction",
        "Preface",
        "Editorial",
        "Untitled",
    ] {
        let entry = score_entry(title, "Jane Doe", "2019", Some("Journal"));
        let cand = score_cand(title, &["John Doe"], "2019", Some("Journal of Examples"));
        let score = Matcher::score(&entry, &cand);
        assert!(score < 0.82, "{title}: score {score} must not auto-accept");
    }
}

#[test]
fn common_sole_surname_and_weak_title_each_need_corroboration() {
    let title = "Planar Separators and Parallel Polygon Triangulation";
    let entry = score_entry(title, "John Smith", "2020", None);
    let cand = score_cand(title, &["J. Smith"], "2020", None);
    assert!(
        Matcher::score(&entry, &cand) < 0.82,
        "a sole very common surname is not enough on title+author alone"
    );

    let entry = score_entry("Introduction", "Donald E. Knuth", "1984", None);
    let cand = score_cand("Introduction", &["D. E. Knuth"], "1984", None);
    assert!(
        Matcher::score(&entry, &cand) < 0.82,
        "a one-word generic title is not enough on title+author alone"
    );
}

#[test]
fn weak_title_rescued_by_matching_venue() {
    let entry = score_entry("Introduction", "John Smith", "2020", Some("Nature"));
    let cand = score_cand("Introduction", &["J. Smith"], "2020", Some("Nature"));
    assert_eq!(Matcher::score(&entry, &cand), 1.0);
}

#[test]
fn year_gap_over_two_years_blocks_auto_accept() {
    let title = "Fast Matrix Multiplication Revisited";
    let entry = score_entry(title, "V. Williams and R. Xu", "2019", None);
    let far = score_cand(title, &["Virginia Williams", "Renfei Xu"], "2024", None);
    assert!(
        Matcher::score(&entry, &far) < 0.82,
        "a five-year gap must veto title+author agreement"
    );
    let near = score_cand(title, &["Virginia Williams", "Renfei Xu"], "2020", None);
    assert!(
        Matcher::score(&entry, &near) >= 0.82,
        "a one-year (online/print) gap stays acceptable"
    );
}

#[test]
fn author_count_mismatch_lowers_score() {
    let title = "Fast Matrix Multiplication Revisited";
    let entry = score_entry(title, "V. Williams and R. Xu", "2023", None);
    let full = score_cand(title, &["Virginia Williams", "Renfei Xu"], "2023", None);
    let partial = score_cand(title, &["Virginia Williams"], "2023", None);
    let full_score = Matcher::score(&entry, &full);
    let partial_score = Matcher::score(&entry, &partial);
    assert_eq!(full_score, 1.0);
    assert!(
        partial_score < full_score,
        "one of two authors matched: {partial_score} must be below {full_score}"
    );
}

#[test]
fn venue_mismatch_lowers_score() {
    let title = "Fast Matrix Multiplication Revisited";
    let entry = score_entry(title, "V. Williams and R. Xu", "2023", Some("Nature"));
    let cand = score_cand(
        title,
        &["Virginia Williams", "Renfei Xu"],
        "2023",
        Some("Science"),
    );
    assert!(
        Matcher::score(&entry, &cand) < 0.82,
        "completely different venues must not auto-accept"
    );
}

#[test]
fn venue_acronym_is_not_a_mismatch() {
    let title = "Fast Matrix Multiplication Revisited";
    let entry = score_entry(title, "V. Williams and R. Xu", "2023", Some("LNCS"));
    let cand = score_cand(
        title,
        &["Virginia Williams", "Renfei Xu"],
        "2023",
        Some("Lecture Notes in Computer Science"),
    );
    assert_eq!(
        Matcher::score(&entry, &cand),
        1.0,
        "an acronym venue is an abbreviation, not a different venue"
    );
}

#[test]
fn genuine_match_case_punctuation_latex_and_initials_scores_one() {
    let cand = score_cand(
        "Fast Matrix Multiplication Revisited",
        &["Virginia Williams", "Renfei Xu"],
        "2023",
        Some("Proceedings of STOC"),
    );
    for entry_title in [
        "{Fast Matrix Multiplication}: Revisited!",
        r"{\em Fast Matrix Multiplication} Revisited",
        "FAST MATRIX MULTIPLICATION REVISITED",
    ] {
        let entry = score_entry(
            entry_title,
            "V. Williams and R. Xu",
            "2023",
            Some("Proceedings of STOC"),
        );
        assert_eq!(
            Matcher::score(&entry, &cand),
            1.0,
            "entry title {entry_title:?}"
        );
    }
}

#[test]
fn test_repair_glued_and_in_authors() {
    assert_eq!(
        Matcher::repair_glued_and("PREPARATAAND S.J. HONG"),
        "PREPARATA AND S.J. HONG"
    );
    assert_eq!(
        Matcher::repair_glued_and("BENTLEYAND M.I. SHAMOS"),
        "BENTLEY AND M.I. SHAMOS"
    );
    assert_eq!(
        Matcher::repair_glued_and("SHAMOSAND D. HOEY"),
        "SHAMOS AND D. HOEY"
    );
    assert_eq!(
        Matcher::repair_glued_and("ANDJ.L. BENTLEY"),
        "AND J.L. BENTLEY"
    );
    assert_eq!(Matcher::repair_glued_and("HOLLAND, 1980"), "HOLLAND, 1980");

    let lasts = Matcher::extract_lastnames("PREPARATAAND S.J. HONG");
    assert_eq!(lasts, vec!["preparata", "hong"]);
}

#[test]
fn accents_do_not_lower_author_or_title_agreement() {
    // Real case: Crossref spells Krivošija, the bib Krivosija; the published
    // SODA record lost to an unaccented arXiv copy before folding.
    let mut e = BibEntry::new("inproceedings", "dks-ctsfd-16");
    for (k, v) in [
        (
            "author",
            "Anne Driemel and Amer Krivosija and Christian Sohler",
        ),
        (
            "title",
            "Clustering time series under the {Fr{\\'{e}}chet} distance",
        ),
        ("year", "2016"),
        ("booktitle", "SODA_2016"),
        ("pages", "766--785"),
        ("publisher", "SIAM"),
    ] {
        e.fields.insert(k.into(), v.into());
    }
    let c = Candidate {
        source: "crossref".into(),
        title: Some("Clustering time series under the Fréchet distance".into()),
        authors: vec![
            "Anne Driemel".into(),
            "Amer Krivošija".into(),
            "Christian Sohler".into(),
        ],
        year: Some("2016".into()),
        pages: Some("766-785".into()),
        booktitle: Some(
            "Proceedings of the Twenty-Seventh Annual ACM-SIAM Symposium on Discrete Algorithms"
                .into(),
        ),
        publisher: Some("Society for Industrial and Applied Mathematics".into()),
        entry_type: Some("inproceedings".into()),
        doi: Some("10.1137/1.9781611974331.ch55".into()),
        ..Default::default()
    };
    assert_eq!(Matcher::score(&e, &c), 1.0);
}
