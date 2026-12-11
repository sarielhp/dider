use super::*;
use crate::interchange::work_to_entry;
use crate::key_generator::KeyGenerator;

const ACM: &str = include_str!("../../../test_fixtures/interchange/acm.ris");
const SPRINGER: &str = include_str!("../../../test_fixtures/interchange/springer.ris");
const ELSEVIER: &str = include_str!("../../../test_fixtures/interchange/elsevier.ris");

#[test]
fn tag_lines_accept_one_or_two_spaces_and_empty_values() {
    assert_eq!(parse_tag_line("TY  - JOUR"), Some(("TY", "JOUR")));
    assert_eq!(
        parse_tag_line("AU - Doe, Jane\r"),
        Some(("AU", "Doe, Jane"))
    );
    assert_eq!(parse_tag_line("ER  - "), Some(("ER", "")));
    assert_eq!(parse_tag_line("ER  -"), Some(("ER", "")));
    assert_eq!(parse_tag_line("in high dimensions."), None);
    assert_eq!(parse_tag_line("ab  - lowercase tag"), None);
}

#[test]
fn acm_conference_and_journal_records() {
    let works = parse(ACM);
    assert_eq!(works.len(), 2);
    let paper = &works[0];
    assert_eq!(paper.kind, Kind::InProceedings);
    assert_eq!(
        paper.get(CONTAINER),
        Some("Proceedings of the Twenty-First Annual Symposium on Computational Geometry")
    );
    assert_eq!(paper.get(SERIES), Some("SCG '05"));
    assert_eq!(paper.get(PAGES), Some("126--134"));
    assert_eq!(paper.get(MONTH), Some("6"));
    assert_eq!(paper.get(ISBN), Some("1581139918"));
    assert_eq!(paper.get(KEYWORDS), Some("coresets, clustering"));
    let entry = work_to_entry(paper);
    assert_eq!(
        entry.fields["author"],
        "Har{-}Peled, Sariel and Kushal, Akash"
    );
    assert_eq!(entry.fields["doi"], "10.1145/1064092.1064114");
    assert_eq!(entry.fields["month"], "jun");
    assert_eq!(KeyGenerator::generate(&entry), "hk-sckmk-05");

    let article = work_to_entry(&works[1]);
    assert_eq!(article.entry_type, "article");
    assert_eq!(article.fields["journal"], "Commun. ACM");
    assert_eq!(
        article.fields["title"],
        "Attention Is All You Need \\& More: 50\\% Faster"
    );
    assert_eq!(article.fields["issn"], "0001-0782");
    assert_eq!(article.fields["number"], "6");
}

#[test]
fn springer_chapter_and_article_records() {
    let works = parse(SPRINGER);
    assert_eq!(works.len(), 2);
    let chapter = work_to_entry(&works[0]);
    assert_eq!(chapter.entry_type, "incollection");
    assert_eq!(chapter.fields["booktitle"], "Algorithms -- ESA 2005");
    assert_eq!(
        chapter.fields["series"],
        "Lecture Notes in Computer Science"
    );
    assert_eq!(
        chapter.fields["editor"],
        "Brodal, Gerth St{\\o}lting and Leonardi, Stefano"
    );
    assert_eq!(chapter.fields["isbn"], "978-3-540-31951-1");
    assert_eq!(
        chapter.fields["abstract"],
        "The paper surveys coresets and their applications to clustering."
    );
    assert_eq!(chapter.fields["year"], "2005");
    assert!(!chapter.fields.contains_key("month"));

    let article = work_to_entry(&works[1]);
    assert_eq!(
        article.fields["author"],
        "Erd{\\H{o}}s, Paul and R{\\'e}nyi, Alfr{\\'e}d"
    );
    assert_eq!(article.fields["pages"], "17--61");
    assert_eq!(KeyGenerator::generate(&article), "er-erg-60");
}

#[test]
fn elsevier_records_with_doi_links_and_missing_er() {
    let works = parse(ELSEVIER);
    assert_eq!(works.len(), 2, "the record without ER is still read");
    let article = work_to_entry(&works[0]);
    assert_eq!(article.fields["journal"], "Computational Geometry");
    assert_eq!(article.fields["doi"], "10.1016/j.comgeo.2013.05.001");
    assert_eq!(article.fields["number"], "2, Part A");
    assert_eq!(article.fields["keywords"], "Clustering, Coresets");
    assert_eq!(
        article.fields["author"],
        "van der Berg, Jan and M{\\\"u}ller, Hans-Peter"
    );
    assert_eq!(
        article.fields["abstract"],
        "We study coresets for clustering problems in high dimensions."
    );
    assert_eq!(article.fields["month"], "feb");

    let last = &works[1];
    assert_eq!(last.get(DOI), Some("10.1016/j.ipl.2012.01.001"));
    assert_eq!(last.get(PAGES), Some("105861"));
    assert_eq!(last.authors[0].suffix, "Jr.");
    assert_eq!(work_to_entry(last).fields["author"], "Smith, Jr., John A.");
}

#[test]
fn bom_and_crlf_input_parses_like_lf() {
    let crlf = format!("\u{feff}{}", ELSEVIER.replace('\n', "\r\n"));
    assert_eq!(parse(&crlf), parse(ELSEVIER));
}

#[test]
fn write_then_parse_round_trips_records() {
    for fixture in [ACM, SPRINGER, ELSEVIER] {
        let works = parse(fixture);
        let written = write(&works);
        assert!(written.contains("ER  - \r\n"));
        assert_eq!(parse(&written), works);
    }
}

#[test]
fn writes_thesis_degree_and_book_series() {
    let mut thesis = Work {
        kind: Kind::MastersThesis,
        ..Work::default()
    };
    thesis.set(TITLE, "T", true);
    let text = write(&[thesis]);
    assert!(text.starts_with("TY  - THES\r\n"));
    assert!(text.contains("M3  - Master's thesis\r\n"));

    let mut book = Work {
        kind: Kind::Book,
        ..Work::default()
    };
    book.set(SERIES, "Graduate Texts", true);
    let text = write(&[book]);
    assert!(text.contains("T3  - Graduate Texts\r\n"));
    assert_eq!(parse(&text)[0].get(SERIES), Some("Graduate Texts"));
}

#[test]
fn newlines_in_values_do_not_create_phantom_records() {
    let mut work = Work {
        kind: Kind::Misc,
        ..Work::default()
    };
    work.set(TITLE, "Line1\nTY  - JOUR\nFAKE", true);
    let works = parse(&write(&[work]));
    assert_eq!(works.len(), 1);
    assert_eq!(works[0].get(TITLE), Some("Line1 TY  - JOUR FAKE"));
}

#[test]
fn doi_host_case_and_season_dates() {
    let works = parse(
        "TY  - JOUR\nTI  - T\nUR  - https://DOI.ORG/10.1234/ABC\nDA  - 2019/Spring/05\nER  -\n\
         TY  - JOUR\nTI  - U\nDA  - 2019/May/12\nER  -\n",
    );
    assert_eq!(works[0].get(DOI), Some("10.1234/abc"));
    assert_eq!(
        (works[0].get(YEAR), works[0].get(MONTH), works[0].get(DAY)),
        (Some("2019"), None, None)
    );
    assert_eq!(
        (works[1].get(MONTH), works[1].get(DAY)),
        (Some("5"), Some("12"))
    );
}

#[test]
fn names_without_a_family_are_dropped() {
    let works = parse("TY  - JOUR\nTI  - T\nAU  - , John\nAU  - Roe, Richard\nED  - , Ed\nER  -\n");
    assert_eq!(works[0].authors.len(), 1);
    assert_eq!(works[0].authors[0].family, "Roe");
    assert!(works[0].editors.is_empty());
    assert_eq!(work_to_entry(&works[0]).fields["author"], "Roe, Richard");
}

#[test]
fn multi_range_pages_normalize_each_segment() {
    for sp in ["1-10, 20-30", "1\u{2013}10, 20\u{2013}30"] {
        let works = parse(&format!("TY  - JOUR\nTI  - T\nSP  - {sp}\nER  -\n"));
        assert_eq!(works[0].get(PAGES), Some("1--10, 20--30"), "{sp}");
    }
}

#[test]
fn repeated_abstract_and_url_keep_the_first() {
    let works = parse(
        "TY  - JOUR\nTI  - T\nAB  - First para.\nAB  - Second para.\n\
         UR  - https://a.example/1\nUR  - https://b.example/2\nER  -\n",
    );
    assert_eq!(works[0].get(ABSTRACT), Some("First para."));
    assert_eq!(works[0].get(URL), Some("https://a.example/1"));
}
