use super::*;
use crate::interchange::work_to_entry;

const CROSSREF: &str = include_str!("../../../test_fixtures/interchange/crossref.json");

#[test]
fn reads_crossref_style_items() {
    let works = parse(CROSSREF).unwrap();
    assert_eq!(works.len(), 3);
    let article = &works[0];
    assert_eq!(article.kind, Kind::Article);
    assert_eq!(
        article.get(TITLE),
        Some("On k-Sets and {NP}-Hardness in the Plane")
    );
    assert_eq!(
        article.get(CONTAINER),
        Some("Discrete & Computational Geometry")
    );
    assert_eq!(article.get(VOLUME), Some("33"));
    assert_eq!(article.get(ISSN), Some("0179-5376"));
    assert_eq!(
        (article.get(YEAR), article.get(MONTH), article.get(DAY)),
        (Some("2004"), Some("11"), Some("3"))
    );
    assert_eq!(article.authors[2].family, "de Berg");

    let entry = work_to_entry(article);
    assert_eq!(
        entry.fields["title"],
        "On k-Sets and {NP}-Hardness in the Plane"
    );
    assert_eq!(
        entry.fields["journal"],
        "Discrete \\& Computational Geometry"
    );
    assert_eq!(entry.fields["pages"], "249--274");
    assert_eq!(entry.fields["month"], "nov");
    assert_eq!(
        entry.fields["author"],
        "Har{-}Peled, Sariel and G{\\\"o}del, Kurt and de Berg, Mark"
    );
}

#[test]
fn reads_literal_names_string_dates_and_theses() {
    let works = parse(CROSSREF).unwrap();
    let paper = work_to_entry(&works[1]);
    assert_eq!(paper.entry_type, "inproceedings");
    assert_eq!(paper.fields["author"], "{World Health Organization}");
    assert_eq!(paper.fields["editor"], "Kosaraju, S. Rao");
    assert_eq!(paper.fields["address"], "Philadelphia");
    assert_eq!(paper.fields["year"], "2001");
    assert_eq!(paper.fields["month"], "jan");
    assert_eq!(paper.fields["pages"], "1--10");

    let thesis = work_to_entry(&works[2]);
    assert_eq!(thesis.entry_type, "mastersthesis");
    assert_eq!(thesis.fields["school"], "Tel Aviv University");
    assert_eq!(thesis.fields["year"], "1999");
    assert_eq!(thesis.fields["month"], "aug");
}

#[test]
fn accepts_a_single_item_and_rejects_malformed_input() {
    let one = parse(r#"{"type": "book", "title": "Solo", "issued": {"literal": "1984"}}"#).unwrap();
    assert_eq!(one.len(), 1);
    assert_eq!(one[0].kind, Kind::Book);
    assert_eq!(one[0].get(YEAR), Some("1984"));
    let crossref_types = parse(
        r#"[{"type": "journal-article"}, {"type": "proceedings-article"},
            {"type": "book-chapter"}, {"type": "dissertation"}, {"type": "posted-content"}]"#,
    )
    .unwrap();
    let kinds: Vec<Kind> = crossref_types.iter().map(|w| w.kind).collect();
    assert_eq!(
        kinds,
        [
            Kind::Article,
            Kind::InProceedings,
            Kind::InCollection,
            Kind::PhdThesis,
            Kind::Misc
        ]
    );
    assert!(parse("[{\"type\": ").is_err());
    assert!(parse("[1, 2]").is_err());
    assert!(parse("\"text\"").is_err());
}

#[test]
fn write_then_parse_round_trips_records() {
    let works = parse(CROSSREF).unwrap();
    let unbraced: Vec<Work> = works[1..].to_vec();
    let text = write(&unbraced).unwrap();
    assert_eq!(parse(&text).unwrap(), unbraced);
    assert!(text.contains("\"genre\": \"Master's thesis\""));
    assert!(text.contains("\"literal\": \"World Health Organization\""));
}

#[test]
fn writes_particles_issue_and_report_numbers() {
    let mut report = Work {
        kind: Kind::TechReport,
        authors: vec![crate::interchange::names::parse_ris_name(
            "van Gogh, Vincent",
        )],
        ..Work::default()
    };
    report.set(NUMBER, "TR-7", true);
    report.set(YEAR, "in press", true);
    let text = write(&[report]).unwrap();
    assert!(text.contains("\"non-dropping-particle\": \"van\""));
    assert!(text.contains("\"family\": \"Gogh\""));
    assert!(text.contains("\"number\": \"TR-7\""));
    assert!(text.contains("\"literal\": \"in press\""));
}
