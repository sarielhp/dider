//! Import and export of bibliographic interchange formats: RIS and
//! CSL-JSON. Both directions go through [`Work`], a format-neutral record
//! holding plain Unicode text, so each format only maps its own tags.

pub mod bridge;
pub mod csl;
pub mod latex_text;
pub mod names;
pub mod ris;

pub use bridge::{ExportContext, entry_to_work, work_to_entry};
pub use names::Person;

use std::collections::BTreeMap;

/// The kind of work, shared by the BibTeX, RIS and CSL type vocabularies.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    Article,
    InProceedings,
    Proceedings,
    Book,
    InCollection,
    PhdThesis,
    MastersThesis,
    TechReport,
    Unpublished,
    #[default]
    Misc,
}

impl Kind {
    pub fn from_bibtex(entry_type: &str) -> Self {
        match entry_type.to_ascii_lowercase().as_str() {
            "article" => Kind::Article,
            "inproceedings" | "conference" => Kind::InProceedings,
            "proceedings" | "mvproceedings" => Kind::Proceedings,
            "book" | "mvbook" | "booklet" => Kind::Book,
            "incollection" | "inbook" | "bookinbook" => Kind::InCollection,
            "phdthesis" | "thesis" => Kind::PhdThesis,
            "mastersthesis" => Kind::MastersThesis,
            "techreport" | "report" => Kind::TechReport,
            "unpublished" => Kind::Unpublished,
            _ => Kind::Misc,
        }
    }

    pub fn bibtex_type(self) -> &'static str {
        match self {
            Kind::Article => "article",
            Kind::InProceedings => "inproceedings",
            Kind::Proceedings => "proceedings",
            Kind::Book => "book",
            Kind::InCollection => "incollection",
            Kind::PhdThesis => "phdthesis",
            Kind::MastersThesis => "mastersthesis",
            Kind::TechReport => "techreport",
            Kind::Unpublished => "unpublished",
            Kind::Misc => "misc",
        }
    }
}

/// Field names of [`Work::fields`]. Values are plain Unicode text; on
/// import, balanced braces in a value mark case-protected text.
pub mod field {
    pub const TITLE: &str = "title";
    /// Journal (articles) or book/proceedings title (chapters, papers).
    pub const CONTAINER: &str = "container";
    pub const SERIES: &str = "series";
    pub const VOLUME: &str = "volume";
    /// Issue of a journal, or the number of a report.
    pub const NUMBER: &str = "number";
    pub const PAGES: &str = "pages";
    pub const YEAR: &str = "year";
    /// Month as a number `1`..`12`.
    pub const MONTH: &str = "month";
    pub const DAY: &str = "day";
    pub const DOI: &str = "doi";
    pub const URL: &str = "url";
    pub const ABSTRACT: &str = "abstract";
    /// Publisher, or the school or institution of a thesis or report.
    pub const PUBLISHER: &str = "publisher";
    pub const ADDRESS: &str = "address";
    pub const ISBN: &str = "isbn";
    pub const ISSN: &str = "issn";
    /// Comma-separated keywords.
    pub const KEYWORDS: &str = "keywords";
    pub const EDITION: &str = "edition";
    pub const NOTE: &str = "note";
}

/// A format-neutral bibliographic record.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Work {
    pub kind: Kind,
    /// Citation key on export; the source's record id on import (unused).
    pub id: String,
    pub authors: Vec<Person>,
    pub editors: Vec<Person>,
    pub fields: BTreeMap<&'static str, String>,
}

impl Work {
    pub fn get(&self, name: &str) -> Option<&str> {
        self.fields
            .get(name)
            .map(String::as_str)
            .filter(|v| !v.is_empty())
    }

    /// Stores a trimmed, non-empty value; an existing value is kept unless
    /// `replace` is set.
    pub fn set(&mut self, name: &'static str, value: &str, replace: bool) {
        let value = value.trim();
        if value.is_empty() || (!replace && self.get(name).is_some()) {
            return;
        }
        self.fields.insert(name, value.to_string());
    }
}

/// The interchange formats `bibfile import` reads and `bibfile export` writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum Format {
    Ris,
    CslJson,
}

impl Format {
    /// Recognizes the format from the content: CSL-JSON starts with `[` or
    /// `{`; RIS has a `TY  - ` record start.
    pub fn detect(content: &str) -> Option<Self> {
        let trimmed = content.trim_start_matches('\u{feff}').trim_start();
        if trimmed.starts_with('[') || trimmed.starts_with('{') {
            return Some(Format::CslJson);
        }
        let has_ty = trimmed
            .lines()
            .any(|line| ris::parse_tag_line(line).is_some_and(|(tag, _)| tag == "TY"));
        has_ty.then_some(Format::Ris)
    }

    pub fn parse(self, content: &str) -> anyhow::Result<Vec<Work>> {
        match self {
            Format::Ris => Ok(ris::parse(content)),
            Format::CslJson => csl::parse(content),
        }
    }

    pub fn write(self, works: &[Work]) -> anyhow::Result<String> {
        match self {
            Format::Ris => Ok(ris::write(works)),
            Format::CslJson => csl::write(works),
        }
    }
}

/// Splits a date such as `2019`, `2019/05/12/`, `2019-05` or
/// `2019/05/12/Spring` into year, month and day; parts that are not
/// numbers in range are skipped.
pub fn parse_date(value: &str) -> (Option<String>, Option<u8>, Option<u8>) {
    // Drop the time of an ISO datetime (`2019-05-12T10:30:00`). Splitting on
    // every `T` would break upper-case month names such as `OCT` or `AUGUST`.
    let value = value
        .split_once('T')
        .filter(|(date, _)| {
            date.len() == 10 && date.bytes().all(|b| b.is_ascii_digit() || b == b'-')
        })
        .map_or(value, |(date, _)| date);
    let mut parts = value
        .split(['/', '-', ' ', '.'])
        .map(str::trim)
        .filter(|p| !p.is_empty());
    let year = parts
        .next()
        .filter(|y| y.len() == 4 && y.chars().all(|c| c.is_ascii_digit()))
        .map(str::to_string);
    let month = parts.next().and_then(month_number);
    let day = parts
        .next()
        .and_then(|d| d.parse::<u8>().ok())
        .filter(|d| (1..=31).contains(d));
    (year, month, day)
}

const MONTHS: [&str; 12] = [
    "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
];

/// Month number of `3`, `03`, `mar`, `March`, `Mar.` or `Sept.`.
pub fn month_number(value: &str) -> Option<u8> {
    let v = value.trim().trim_end_matches('.').to_ascii_lowercase();
    if let Ok(n) = v.parse::<u8>() {
        return (1..=12).contains(&n).then_some(n);
    }
    const FULL_MONTHS: [&str; 12] = [
        "january",
        "february",
        "march",
        "april",
        "may",
        "june",
        "july",
        "august",
        "september",
        "october",
        "november",
        "december",
    ];
    if v == "sept" {
        return Some(9);
    }
    MONTHS
        .iter()
        .position(|m| *m == v)
        .map(|i| i as u8 + 1)
        .or_else(|| {
            FULL_MONTHS
                .iter()
                .position(|m| *m == v)
                .map(|i| i as u8 + 1)
        })
}

/// BibTeX month macro (`jan`..`dec`) of a month number.
pub fn month_macro(month: u8) -> Option<&'static str> {
    MONTHS.get(usize::from(month).checked_sub(1)?).copied()
}

/// Page range with BibTeX's double hyphen: `12-34`, `12–34` -> `12--34`.
/// Comma-separated ranges (`1-10, 20-30`) are normalized segment by segment.
pub fn normalize_pages(value: &str) -> String {
    if value.contains(',') {
        return value
            .split(',')
            .map(normalize_pages)
            .collect::<Vec<_>>()
            .join(", ");
    }
    let parts: Vec<&str> = value
        .split(['-', '\u{2013}', '\u{2014}', '\u{2212}'])
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .collect();
    match parts.as_slice() {
        [first, last] => format!("{first}--{last}"),
        _ => value.trim().to_string(),
    }
}

/// First and last page of a range; the whole value when it is no range.
pub fn split_pages(value: &str) -> (String, Option<String>) {
    match normalize_pages(value).split_once("--") {
        Some((first, last)) => (first.to_string(), Some(last.to_string())),
        None => (value.trim().to_string(), None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_formats_from_content() {
        assert_eq!(Format::detect("\u{feff}TY  - JOUR\r\n"), Some(Format::Ris));
        assert_eq!(
            Format::detect("  [{\"type\": \"book\"}]"),
            Some(Format::CslJson)
        );
        assert_eq!(
            Format::detect("{\"type\": \"book\"}"),
            Some(Format::CslJson)
        );
        assert_eq!(Format::detect("@article{x, title={T}}"), None);
    }

    #[test]
    fn parses_dates_months_and_pages() {
        assert_eq!(
            parse_date("2019/05/12/"),
            (Some("2019".into()), Some(5), Some(12))
        );
        assert_eq!(parse_date("2019///"), (Some("2019".into()), None, None));
        assert_eq!(parse_date("2020-13"), (Some("2020".into()), None, None));
        assert_eq!(
            parse_date("2019/May/12"),
            (Some("2019".into()), Some(5), Some(12))
        );
        assert_eq!(
            parse_date("2019-05-12T10:30:00"),
            (Some("2019".into()), Some(5), Some(12))
        );
        // Upper-case month names contain `T`; they must not be split.
        for (raw, month) in [
            ("2019/OCT/12", 10),
            ("2019 AUGUST 12", 8),
            ("2019/SEPT/12", 9),
        ] {
            assert_eq!(
                parse_date(raw),
                (Some("2019".into()), Some(month), Some(12)),
                "{raw}"
            );
        }
        assert_eq!(month_number("Sept."), Some(9));
        assert_eq!(month_number("September"), Some(9));
        assert_eq!(month_number("Marching"), None);
        assert_eq!(month_number("07"), Some(7));
        assert_eq!(month_number("13"), None);
        assert_eq!(month_macro(12), Some("dec"));
        assert_eq!(month_macro(0), None);
        assert_eq!(normalize_pages("12–34"), "12--34");
        assert_eq!(normalize_pages("1–10, 20-30"), "1--10, 20--30");
        assert_eq!(normalize_pages("e1234"), "e1234");
        assert_eq!(split_pages("5--9"), ("5".into(), Some("9".into())));
        assert_eq!(split_pages("101"), ("101".into(), None));
    }
}
