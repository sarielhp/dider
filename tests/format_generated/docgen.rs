//! Document builder: assembles generated BibTeX documents from the
//! generator primitives and literal pools in `generator`.

use std::collections::HashSet;

use super::generator::{
    AUTHOR_LITERALS, DOI_LITERALS, EXTERNAL_MACROS, FieldKind, GENERIC_LITERALS, GenPiece,
    MACRO_BASES, MONTH_ABBR, MONTH_FULL, NOTE_LITERALS, PAGE_LITERALS, PREAMBLE_BRACED_POOL,
    PREAMBLE_QUOTED_SAFE, Rng, URL_LITERALS, VENUE_LITERALS, capitalize, case_variant, join_pieces,
};
use super::scan::normalized_string_value;

struct DocGen {
    rng: Rng,
    /// `@string` names as defined so far, in spelling and order.
    defined: Vec<String>,
    /// `(lowercased name, scanner-normalized value)` already emitted, so
    /// redefinitions always differ (exact duplicates collapse by design).
    used_defs: HashSet<(String, String)>,
    entry_counter: usize,
    unique_counter: usize,
}

impl DocGen {
    fn new(seed: u64) -> Self {
        Self {
            rng: Rng::new(seed),
            defined: Vec::new(),
            used_defs: HashSet::new(),
            entry_counter: 0,
            unique_counter: 0,
        }
    }

    fn lit<'a>(&mut self, pool: &'a [&str]) -> &'a str {
        self.rng.pick(pool)
    }

    fn joined(&mut self, pieces: Vec<GenPiece>) -> String {
        join_pieces(&mut self.rng, &pieces)
    }

    fn braced_lit(&mut self, pool: &[&str]) -> GenPiece {
        GenPiece::braced(self.lit(pool))
    }

    fn quoted_lit(&mut self, pool: &[&str]) -> GenPiece {
        GenPiece::quoted(self.lit(pool))
    }

    fn any_lit(&mut self, pool: &[&str]) -> GenPiece {
        if self.rng.chance(50) {
            self.braced_lit(pool)
        } else {
            self.quoted_lit(pool)
        }
    }

    /// A bare macro reference: usually a macro defined earlier in this
    /// document (in some casing), otherwise a deliberately undefined
    /// external name. Never the excluded name (no self-reference).
    fn macro_ref(&mut self, exclude_lower: Option<&str>) -> String {
        for _ in 0..16 {
            let candidate = if !self.defined.is_empty() && self.rng.chance(65) {
                self.rng.pick(&self.defined).clone()
            } else {
                (*self.rng.pick(EXTERNAL_MACROS)).to_string()
            };
            if exclude_lower.is_none_or(|ex| !candidate.eq_ignore_ascii_case(ex)) {
                return case_variant(&mut self.rng, &candidate);
            }
        }
        "EXTPROC".to_string()
    }

    fn macro_piece(&mut self, exclude_lower: Option<&str>) -> GenPiece {
        GenPiece::bare(self.macro_ref(exclude_lower))
    }

    /// A `#` concatenation of two or three pieces, always involving at
    /// least one bare macro reference.
    fn mixed_concat(&mut self, pool: &[&str], exclude_lower: Option<&str>) -> Vec<GenPiece> {
        match self.rng.below(6) {
            0 => vec![self.braced_lit(pool), self.macro_piece(exclude_lower)],
            1 => vec![self.quoted_lit(pool), self.macro_piece(exclude_lower)],
            2 => vec![self.macro_piece(exclude_lower), self.quoted_lit(pool)],
            3 => vec![
                self.braced_lit(pool),
                self.macro_piece(exclude_lower),
                self.quoted_lit(pool),
            ],
            4 => vec![
                self.quoted_lit(pool),
                self.macro_piece(exclude_lower),
                self.braced_lit(pool),
            ],
            _ => vec![self.macro_piece(exclude_lower), self.braced_lit(pool)],
        }
    }

    /// A `#` concatenation of literal pieces only.
    fn literal_concat(&mut self, pool: &[&str]) -> Vec<GenPiece> {
        let count = 2 + self.rng.below(2);
        (0..count).map(|_| self.any_lit(pool)).collect()
    }

    fn string_value_pieces(&mut self, current_lower: &str) -> Vec<GenPiece> {
        let pool: &[&str] = if self.rng.chance(70) {
            VENUE_LITERALS
        } else {
            GENERIC_LITERALS
        };
        match self.rng.below(100) {
            0..=29 => vec![self.braced_lit(pool)],
            30..=54 => vec![self.quoted_lit(pool)],
            55..=89 => self.mixed_concat(pool, Some(current_lower)),
            _ => vec![self.quoted_lit(pool), self.braced_lit(pool)],
        }
    }

    fn string_definition(&mut self) -> String {
        let base_lower = if !self.defined.is_empty() && self.rng.chance(30) {
            self.rng.pick(&self.defined).to_ascii_lowercase()
        } else {
            self.rng.pick(MACRO_BASES).to_ascii_lowercase()
        };
        let name = case_variant(&mut self.rng, &base_lower);
        let initial_pieces = self.string_value_pieces(&base_lower);
        let mut source = self.joined(initial_pieces);
        for _ in 0..6 {
            if !self
                .used_defs
                .contains(&(base_lower.clone(), normalized_string_value(&source)))
            {
                break;
            }
            let pieces = self.string_value_pieces(&base_lower);
            source = self.joined(pieces);
        }
        if self
            .used_defs
            .contains(&(base_lower.clone(), normalized_string_value(&source)))
        {
            self.unique_counter += 1;
            let unique = format!(
                "Generated {} rev{}",
                self.unique_counter,
                self.rng.below(100000)
            );
            source = GenPiece::braced(&unique).source();
        }
        self.used_defs
            .insert((base_lower.clone(), normalized_string_value(&source)));
        self.defined.push(name.clone());
        let keyword = case_variant(&mut self.rng, "string");
        let brace_gap = if self.rng.chance(10) { " " } else { "" };
        let eq = self.rng.pick(&[" = ", "=", " =", "= "]);
        format!("@{keyword}{brace_gap}{{{name}{eq}{source}}}")
    }

    fn preamble(&mut self) -> String {
        let pieces = match self.rng.below(100) {
            0..=24 => vec![self.braced_lit(PREAMBLE_BRACED_POOL)],
            25..=44 => vec![self.quoted_lit(PREAMBLE_QUOTED_SAFE)],
            45..=69 => self.mixed_concat(PREAMBLE_QUOTED_SAFE, None),
            70..=84 => vec![
                self.braced_lit(PREAMBLE_QUOTED_SAFE),
                self.macro_piece(None),
                self.quoted_lit(PREAMBLE_QUOTED_SAFE),
            ],
            _ => vec![
                self.quoted_lit(PREAMBLE_QUOTED_SAFE),
                self.braced_lit(PREAMBLE_QUOTED_SAFE),
            ],
        };
        let keyword = case_variant(&mut self.rng, "preamble");
        let source = join_pieces(&mut self.rng, &pieces);
        format!("@{keyword}{{{source}}}")
    }

    fn comment_block(&mut self) -> String {
        let n = self.rng.below(100000);
        match self.rng.below(4) {
            0 => format!("@comment{{generated comment {n}}}"),
            1 => format!("@comment{{{{nested}} note {n}}}"),
            2 => format!("@comment{{% generated percent note {n}}}"),
            _ => format!("@comment{{first line {n}\nsecond line}}"),
        }
    }

    fn percent_line(&mut self) -> String {
        format!("% generated note {}", self.rng.below(100000))
    }

    fn generic_pool(&mut self, field: &str) -> &'static [&'static str] {
        match field {
            "author" | "editor" => AUTHOR_LITERALS,
            "title" => GENERIC_LITERALS,
            _ => NOTE_LITERALS,
        }
    }

    fn url_literal(&mut self, field: &str) -> &'static str {
        if field == "doi" {
            self.lit(DOI_LITERALS)
        } else {
            self.lit(URL_LITERALS)
        }
    }

    fn field_value(&mut self, field: &str) -> String {
        if self.rng.chance(4) {
            return (*self.rng.pick(&["{}", "\"\"", "{ }"])).to_string();
        }
        match field_kind(field) {
            FieldKind::Month => self.month_value(),
            FieldKind::Numeric { lo, hi } => {
                let n = lo + u32::try_from(self.rng.below((hi - lo + 1) as usize)).unwrap_or(lo);
                match self.rng.below(100) {
                    0..=54 => n.to_string(),
                    55..=79 => format!("{{{n}}}"),
                    _ => format!("\"{n}\""),
                }
            }
            FieldKind::Venue => match self.rng.below(100) {
                0..=31 => self.macro_ref(None),
                32..=51 => self.braced_lit(VENUE_LITERALS).source(),
                52..=66 => self.quoted_lit(VENUE_LITERALS).source(),
                67..=91 => {
                    let pieces = self.mixed_concat(VENUE_LITERALS, None);
                    self.joined(pieces)
                }
                _ => {
                    if self.defined.is_empty() {
                        self.braced_lit(VENUE_LITERALS).source()
                    } else {
                        let name = self.rng.pick(&self.defined).clone();
                        format!("{{{name}}}")
                    }
                }
            },
            FieldKind::Url => match self.rng.below(100) {
                0..=34 => GenPiece::braced(self.url_literal(field)).source(),
                35..=54 => GenPiece::quoted(self.url_literal(field)).source(),
                55..=69 => self.macro_ref(None),
                70..=84 => {
                    let pieces = self.mixed_concat_url(field);
                    self.joined(pieces)
                }
                _ => {
                    let first = GenPiece::braced(self.url_literal(field));
                    let second = GenPiece::quoted(self.url_literal(field));
                    self.joined(vec![first, second])
                }
            },
            FieldKind::Pages => {
                if self.rng.chance(30) {
                    let pieces = self.literal_concat(PAGE_LITERALS);
                    self.joined(pieces)
                } else {
                    self.any_lit(PAGE_LITERALS).source()
                }
            }
            FieldKind::IsbnLike => {
                let text = format!(
                    "978-{}-{}-{}",
                    self.rng.below(10),
                    self.rng.below(10000),
                    self.rng.below(10)
                );
                if self.rng.chance(50) {
                    GenPiece::braced(&text).source()
                } else {
                    GenPiece::quoted(&text).source()
                }
            }
            FieldKind::Generic => {
                let pool = self.generic_pool(field);
                match self.rng.below(100) {
                    0..=29 => self.braced_lit(pool).source(),
                    30..=49 => self.quoted_lit(pool).source(),
                    50..=69 => {
                        let pieces = self.literal_concat(pool);
                        self.joined(pieces)
                    }
                    70..=89 => {
                        let pieces = self.mixed_concat(pool, None);
                        self.joined(pieces)
                    }
                    90..=96 => self.macro_ref(None),
                    _ => {
                        let lit = self.braced_lit(GENERIC_LITERALS);
                        let mac = self.macro_piece(None);
                        self.joined(vec![lit, mac, GenPiece::quoted(" (extended)")])
                    }
                }
            }
        }
    }

    fn mixed_concat_url(&mut self, field: &str) -> Vec<GenPiece> {
        match self.rng.below(3) {
            0 => vec![self.macro_piece(None), GenPiece::quoted("?generated=1")],
            1 => vec![
                GenPiece::braced(self.url_literal(field)),
                self.macro_piece(None),
            ],
            _ => vec![
                self.macro_piece(None),
                GenPiece::braced(self.url_literal(field)),
            ],
        }
    }

    fn month_value(&mut self) -> String {
        match self.rng.below(100) {
            0..=39 => {
                let abbr = self.lit(MONTH_ABBR).to_string();
                case_variant(&mut self.rng, &abbr)
            }
            40..=54 => self.macro_ref(None),
            55..=74 => {
                let name = if self.rng.chance(50) {
                    self.lit(MONTH_FULL)
                } else {
                    self.lit(MONTH_ABBR)
                };
                format!("{{{name}}}")
            }
            75..=89 => {
                let name = if self.rng.chance(50) {
                    self.lit(MONTH_FULL)
                } else {
                    self.lit(MONTH_ABBR)
                };
                format!("\"{name}\"")
            }
            _ => "{Summer}".to_string(),
        }
    }

    fn entry_key(&mut self) -> String {
        self.entry_counter += 1;
        let stem = self
            .rng
            .pick(&["gen", "doe", "harpeled", "knuth", "smith", "paper"]);
        let sep = self.rng.pick(&["", "_", "-"]);
        let key = format!("{stem}{sep}{}", self.entry_counter);
        if self.rng.chance(20) {
            capitalize(&key)
        } else {
            key
        }
    }

    fn entry(&mut self) -> String {
        let entry_type = *self.rng.pick(&["article", "inproceedings", "book", "misc"]);
        let optional: &[&str] = match entry_type {
            "article" => &[
                "journal", "year", "volume", "number", "pages", "month", "doi", "note",
            ],
            "inproceedings" => &[
                "booktitle",
                "year",
                "pages",
                "month",
                "publisher",
                "doi",
                "url",
                "note",
            ],
            "book" => &[
                "publisher",
                "year",
                "series",
                "edition",
                "isbn",
                "month",
                "url",
                "note",
            ],
            _ => &["year", "howpublished", "note", "url", "month", "doi"],
        };
        let mut fields: Vec<&str> = vec!["title"];
        if self.rng.chance(85) {
            fields.push("author");
        }
        for &field in optional {
            if self.rng.chance(45) && !fields.contains(&field) {
                fields.push(field);
            }
        }
        if fields.len() < 2 {
            fields.push("year");
        }
        self.rng.shuffle(&mut fields);
        let trailing_comma = self.rng.chance(50);
        let last = fields.len() - 1;
        let mut out = format!(
            "@{}{{{},",
            case_variant(&mut self.rng, entry_type),
            self.entry_key()
        );
        for (index, field) in fields.iter().enumerate() {
            let display = case_variant(&mut self.rng, field);
            let eq = self.rng.pick(&[" = ", "=", " ="]);
            let value = self.field_value(field);
            out.push('\n');
            out.push_str(&format!("  {display}{eq}{value}"));
            if index < last || trailing_comma {
                out.push(',');
            }
        }
        out.push_str("\n}");
        out
    }
}

fn field_kind(field: &str) -> FieldKind {
    match field {
        "month" => FieldKind::Month,
        "year" => FieldKind::Numeric { lo: 1950, hi: 2029 },
        "volume" => FieldKind::Numeric { lo: 1, hi: 40 },
        "number" => FieldKind::Numeric { lo: 1, hi: 12 },
        "journal" | "booktitle" | "publisher" | "series" | "school" | "institution"
        | "organization" => FieldKind::Venue,
        "url" | "doi" => FieldKind::Url,
        "pages" => FieldKind::Pages,
        "isbn" | "issn" => FieldKind::IsbnLike,
        _ => FieldKind::Generic,
    }
}

#[derive(Clone, Copy, PartialEq)]
enum ItemKind {
    StringDef,
    Preamble,
    CommentBlock,
    Percent,
    Entry,
}

struct GenItem {
    text: String,
    kind: ItemKind,
}

/// Builds one valid small BibTeX document from `seed`.
pub(super) fn generate_document(seed: u64) -> String {
    let mut generator = DocGen::new(seed);
    let mut items: Vec<GenItem> = Vec::new();
    for _ in 0..1 + generator.rng.below(4) {
        items.push(GenItem {
            text: generator.string_definition(),
            kind: ItemKind::StringDef,
        });
    }
    if generator.rng.chance(35) {
        items.push(GenItem {
            text: generator.preamble(),
            kind: ItemKind::Preamble,
        });
    }
    if generator.rng.chance(30) {
        items.push(GenItem {
            text: generator.comment_block(),
            kind: ItemKind::CommentBlock,
        });
    }
    if generator.rng.chance(40) {
        items.push(GenItem {
            text: generator.percent_line(),
            kind: ItemKind::Percent,
        });
    }
    let entries = 1 + generator.rng.below(4);
    for index in 0..entries {
        if index > 0 {
            match generator.rng.below(100) {
                0..=17 => items.push(GenItem {
                    text: generator.string_definition(),
                    kind: ItemKind::StringDef,
                }),
                18..=27 => items.push(GenItem {
                    text: generator.preamble(),
                    kind: ItemKind::Preamble,
                }),
                28..=42 => items.push(GenItem {
                    text: generator.comment_block(),
                    kind: ItemKind::CommentBlock,
                }),
                43..=62 => items.push(GenItem {
                    text: generator.percent_line(),
                    kind: ItemKind::Percent,
                }),
                _ => {}
            }
        }
        items.push(GenItem {
            text: generator.entry(),
            kind: ItemKind::Entry,
        });
    }
    let mut out = String::new();
    for (index, item) in items.iter().enumerate() {
        if index > 0 {
            let prev = &items[index - 1];
            let tight_percent = prev.kind == ItemKind::Percent
                && item.kind == ItemKind::Entry
                && generator.rng.chance(75);
            let sep = if tight_percent || generator.rng.chance(25) {
                "\n"
            } else {
                "\n\n"
            };
            out.push_str(sep);
        }
        out.push_str(&item.text);
    }
    out.push('\n');
    out
}
