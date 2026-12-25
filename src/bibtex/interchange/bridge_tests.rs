use super::*;
use crate::interchange::{Format, csl, ris};
use crate::parser::Engine;

const BIB: &str = r#"@string{DCG = "Discrete Comput. Geom."}
@string{LNCS = {Lecture Notes Comput. Sci.}}
@string{unused = {Never Referenced}}
@preamble{"\newcommand{\noopsort}[1]{}"}

% A user comment.
@article{he-nph-04,
  author =       {Har{-}Peled, Sariel and Erd{\H{o}}s, Paul and van der Berg, Jan},
  title =        {On {NP}-Hard Problems of Erd{\H{o}}s with {$\alpha$}-Shapes},
  journal =      DCG,
  volume =       33,
  number =       2,
  pages =        {249--274},
  year =         2004,
  month =        nov,
  doi =          {10.1007/s00454-004-1101-z},
}

@inproceedings{ak-esa-05,
  author =       {Agarwal, Pankaj K. and {World Health Organization}},
  title =        {Geometric Approximation via Coresets},
  series =       LNCS # " 3669",
  pages =        {1--12},
  crossref =     {esa-05},
  doi =          {10.1007/11561071_1},
}

@proceedings{esa-05,
  editor =       {Brodal, Gerth St{\o}lting},
  title =        {Algorithms -- {ESA} 2005},
  publisher =    {Springer},
  year =         2005,
}
"#;

fn db() -> BibDatabase {
    Engine::Nom.parse(BIB).expect("fixture parses")
}

fn export(db: &BibDatabase, nocase: bool) -> Vec<Work> {
    let shortcuts = ShortcutRegistry::default();
    let ctx = ExportContext::new(db, &shortcuts, nocase);
    db.iter().map(|e| entry_to_work(e, &ctx)).collect()
}

#[test]
fn export_expands_macros_and_decodes_latex() {
    let works = export(&db(), false);
    let article = &works[0];
    assert_eq!(article.kind, Kind::Article);
    assert_eq!(article.id, "he-nph-04");
    assert_eq!(
        article.get(TITLE),
        Some("On NP-Hard Problems of Erdős with α-Shapes")
    );
    assert_eq!(article.get(CONTAINER), Some("Discrete Comput. Geom."));
    assert_eq!(article.get(MONTH), Some("11"));
    assert_eq!(article.get(PAGES), Some("249-274"));
    assert_eq!(article.authors[0].family, "Har-Peled");
    assert_eq!(article.authors[1].family, "Erdős");
    assert_eq!(article.authors[2].family, "van der Berg");
    let paper = &works[1];
    assert_eq!(paper.get(SERIES), Some("Lecture Notes Comput. Sci. 3669"));
    assert!(paper.authors[1].literal);
}

#[test]
fn export_inherits_crossref_fields() {
    let works = export(&db(), false);
    let paper = &works[1];
    assert_eq!(paper.get(CONTAINER), Some("Algorithms – ESA 2005"));
    assert_eq!(paper.get(YEAR), Some("2005"));
    assert_eq!(paper.get(PUBLISHER), Some("Springer"));
    assert_eq!(paper.editors[0].family, "Brodal");
    assert_eq!(paper.editors[0].given, "Gerth Stølting");
    assert_eq!(paper.get(DOI), Some("10.1007/11561071_1"));
    assert_eq!(works[2].kind, Kind::Proceedings);
}

#[test]
fn export_resolves_shortcuts_and_reports_undefined_macros() {
    let src =
        "@article{k, title = {T}, journal = SICOMP, booktitle = NOPE, year = 2000, month = jul}";
    let db = Engine::Nom.parse(src).unwrap();
    let mut shortcuts = ShortcutRegistry::default();
    shortcuts.parse_content("@string{sicomp = {SIAM J. Comput.}}");
    let ctx = ExportContext::new(&db, &shortcuts, false);
    let work = entry_to_work(&db.entries[0], &ctx);
    assert_eq!(work.get(CONTAINER), Some("SIAM J. Comput."));
    assert_eq!(work.get(MONTH), Some("7"));
    assert_eq!(ctx.undefined_macros(), vec!["NOPE".to_string()]);
}

#[test]
fn csl_round_trip_preserves_author_title_year_doi() {
    let original = db();
    let json = Format::CslJson.write(&export(&original, true)).unwrap();
    assert!(json.contains(r#"<span class=\"nocase\">NP</span>"#));
    let back: Vec<BibEntry> = csl::parse(&json)
        .unwrap()
        .iter()
        .map(work_to_entry)
        .collect();
    for (before, after) in original.iter().zip(&back) {
        for field in ["author", "title", "doi"] {
            assert_eq!(
                before.fields.get(field),
                after.fields.get(field),
                "{field} of {}",
                before.key
            );
        }
    }
    // CSL has no proceedings type: a whole volume comes back as a book.
    let types: Vec<&str> = back.iter().map(|e| e.entry_type.as_str()).collect();
    assert_eq!(types, ["article", "inproceedings", "book"]);
    assert_eq!(back[0].fields["year"], "2004");
    assert_eq!(back[0].fields["journal"], "Discrete Comput. Geom.");
    assert_eq!(back[0].fields["month"], "nov");
    assert_eq!(back[1].fields["booktitle"], "Algorithms -- ESA 2005");
    assert_eq!(back[1].fields["year"], "2005");
    assert_eq!(back[2].fields["editor"], "Brodal, Gerth St{\\o}lting");
}

#[test]
fn ris_round_trip_preserves_author_year_doi_and_title_text() {
    let original = db();
    let text = Format::Ris.write(&export(&original, false)).unwrap();
    let back: Vec<BibEntry> = ris::parse(&text).iter().map(work_to_entry).collect();
    assert_eq!(back.len(), original.len());
    for (before, after) in original.iter().zip(&back) {
        assert_eq!(before.fields.get("author"), after.fields.get("author"));
        assert_eq!(before.fields.get("doi"), after.fields.get("doi"));
        // RIS has no case-protection markup: the text survives, braces do not.
        let title = |e: &BibEntry| to_unicode(&e.fields["title"]);
        assert_eq!(title(before), title(after), "{}", before.key);
        assert_eq!(before.entry_type, after.entry_type);
    }
    assert_eq!(back[0].fields["year"], "2004");
    assert_eq!(back[0].fields["pages"], "249--274");
}

#[test]
fn export_is_identical_under_both_parser_engines() {
    let shortcuts = ShortcutRegistry::default();
    let mut outputs = Vec::new();
    for engine in [Engine::Nom, Engine::Biblatex] {
        let db = engine.parse(BIB).expect("parses");
        let ctx = ExportContext::new(&db, &shortcuts, true);
        let works: Vec<Work> = db.iter().map(|e| entry_to_work(e, &ctx)).collect();
        outputs.push((
            Format::CslJson.write(&works).unwrap(),
            Format::Ris.write(&works).unwrap(),
        ));
    }
    assert_eq!(outputs[0], outputs[1]);
}

#[test]
fn import_maps_containers_publishers_and_months_by_kind() {
    let mut work = Work {
        kind: Kind::PhdThesis,
        ..Work::default()
    };
    work.set(PUBLISHER, "ETH Zürich", true);
    work.set(MONTH, "3", true);
    work.set(TITLE, "Smith & Sons", true);
    let entry = work_to_entry(&work);
    assert_eq!(entry.entry_type, "phdthesis");
    assert_eq!(entry.fields["school"], "ETH Z{\\\"u}rich");
    assert_eq!(entry.fields["month"], "mar");
    assert_eq!(entry.fields["title"], "Smith \\& Sons");
    work.kind = Kind::TechReport;
    assert_eq!(
        work_to_entry(&work).fields["institution"],
        "ETH Z{\\\"u}rich"
    );
}

#[test]
fn export_keeps_padding_of_concatenated_macros() {
    let src = "@string{pre = {Proc. }}\n@string{q = \"Quo \"}\n\
               @string{xx = pre # \"Foo \" # {Bar}}\n\
               @proceedings{soda01, title = {T}, booktitle = xx, series = q # {Bar}, year = 2001}";
    for engine in [Engine::Nom, Engine::Biblatex] {
        let db = engine.parse(src).unwrap();
        let works = export(&db, false);
        assert_eq!(works[0].get(CONTAINER), Some("Proc. Foo Bar"), "{engine:?}");
        assert_eq!(works[0].get(SERIES), Some("Quo Bar"), "{engine:?}");
    }
}

#[test]
fn export_trims_padding_at_the_whole_venue_value() {
    // Lookup is by macro name; a padded definition's text is kept for
    // concatenations (see the test above) but the exported field as a
    // whole is trimmed, whether the definition is local or a shortcut.
    let src = "@string{SOCG = {Proc. Annu. Sympos. Comput. Geom. }}\n\
               @article{local, title = {T}, journal = SOCG, year = 2000}\n\
               @article{ext, title = {T}, journal = EXT, year = 2000}";
    let db = Engine::Nom.parse(src).unwrap();
    let mut shortcuts = ShortcutRegistry::default();
    shortcuts.parse_content("@string{EXT = {External Venue }}");
    let ctx = ExportContext::new(&db, &shortcuts, false);
    let works: Vec<Work> = db.iter().map(|e| entry_to_work(e, &ctx)).collect();
    assert_eq!(
        works[0].get(CONTAINER),
        Some("Proc. Annu. Sympos. Comput. Geom.")
    );
    assert_eq!(works[1].get(CONTAINER), Some("External Venue"));
}

#[test]
fn export_keeps_howpublished_and_arxiv_eprints() {
    let src = "@misc{arx, author = {Doe, Jane}, title = {T}, year = 2020,\n\
               howpublished = {arXiv preprint arXiv:2001.00001},\n\
               eprint = {2001.00001}, archiveprefix = {arXiv}}";
    let db = Engine::Nom.parse(src).unwrap();
    let works = export(&db, false);
    assert_eq!(
        works[0].get(CONTAINER),
        Some("arXiv preprint arXiv:2001.00001")
    );
    assert_eq!(works[0].get(URL), Some("https://arxiv.org/abs/2001.00001"));
    for format in [Format::Ris, Format::CslJson] {
        let text = format.write(&works).unwrap();
        let back = work_to_entry(&format.parse(&text).unwrap()[0]);
        assert_eq!(
            back.fields["howpublished"], "arXiv preprint arXiv:2001.00001",
            "{format:?}"
        );
        assert_eq!(back.fields["url"], "https://arxiv.org/abs/2001.00001");
    }
}

#[test]
fn notes_survive_a_ris_round_trip() {
    let src = "@misc{c-d-99, author = {Doe, Um}, title = {T}, year = 1999,\n\
               note = {50\\% off \\& ~more---really}}";
    let db = Engine::Nom.parse(src).unwrap();
    let text = Format::Ris.write(&export(&db, false)).unwrap();
    assert!(text.contains("N1  - 50% off & more\u{2014}really"));
    let back = work_to_entry(&ris::parse(&text)[0]);
    assert_eq!(back.fields["note"], "50\\% off \\& more---really");
}

#[test]
fn math_with_scripts_survives_a_round_trip_as_latex() {
    let src = "@article{k, author = {Doe, Jane}, year = 2001,\n\
               title = {On $O(n^2)$ Triangulations in $\\mathbb{R}^d$}}";
    let db = Engine::Nom.parse(src).unwrap();
    let works = export(&db, false);
    assert_eq!(
        works[0].get(TITLE),
        Some("On $O(n^2)$ Triangulations in $\\mathbb{R}^d$")
    );
    let text = Format::Ris.write(&works).unwrap();
    let back = work_to_entry(&ris::parse(&text)[0]);
    assert_eq!(
        back.fields["title"],
        "On {$O(n^2)$} Triangulations in {$\\mathbb{R}^d$}"
    );
}

#[test]
fn crossref_inheritance_follows_the_parent_chain() {
    let src = "@book{mv, editor = {Grand, Ed}, title = {Grand Title}, year = 1999}\n\
               @book{mid, crossref = {mv}}\n\
               @incollection{ch, author = {Doe, Jane}, title = {Chap}, crossref = {mid}}";
    let db = Engine::Nom.parse(src).unwrap();
    let works = export(&db, false);
    let chapter = &works[2];
    assert_eq!(chapter.get(CONTAINER), Some("Grand Title"));
    assert_eq!(chapter.get(YEAR), Some("1999"));
    assert_eq!(chapter.editors.len(), 1);
    assert_eq!(chapter.editors[0].family, "Grand");
}

#[test]
fn crossref_cycle_terminates() {
    let src = "@book{a, crossref = {b}}\n@book{b, crossref = {a}}";
    let db = Engine::Nom.parse(src).unwrap();
    let works = export(&db, false);
    assert_eq!(works.len(), 2);
}

#[test]
fn url_escapes_and_wrapper_become_plain_text() {
    let src = r"@misc{u, author = {Doe, Jane}, title = {T},
        url = {https://example.com/a\_b\%20c--d~e}, year = 2020}
        @misc{v, author = {Doe, Jane}, title = {T},
        url = {\url{https://example.com/a_b}}, year = 2021}";
    let db = Engine::Nom.parse(src).unwrap();
    let works = export(&db, false);
    assert_eq!(works[0].get(URL), Some("https://example.com/a_b%20c--d~e"));
    assert_eq!(works[1].get(URL), Some("https://example.com/a_b"));
}

#[test]
fn multi_range_pages_survive_both_round_trips() {
    let src = "@article{k, author = {Doe, Jane}, title = {T}, journal = {J}, pages = {1--10, 20--30}, year = 2020}";
    let db = Engine::Nom.parse(src).unwrap();
    let works = export(&db, false);
    assert_eq!(works[0].get(PAGES), Some("1-10, 20-30"));
    for format in [Format::Ris, Format::CslJson] {
        let text = format.write(&works).unwrap();
        let back = work_to_entry(&format.parse(&text).unwrap()[0]);
        assert_eq!(back.fields["pages"], "1--10, 20--30", "{format:?}");
    }
}

#[test]
fn particles_corporate_editors_and_unicode_survive_round_trips() {
    let src = "@article{k, author = {van der Berg, Jan and {NASA} and Erd{\\H{o}}s, Paul}, \
               editor = {de la Cruz, Maria}, \
               title = {On {NP}-Hard Erd{\\H{o}}s Graphs}, journal = {J}, year = 2020}";
    let db = Engine::Nom.parse(src).unwrap();
    let works = export(&db, true);
    let json = Format::CslJson.write(&works).unwrap();
    let back = work_to_entry(&csl::parse(&json).unwrap()[0]);
    assert_eq!(back.fields["author"], db.entries[0].fields["author"]);
    assert_eq!(back.fields["editor"], "de la Cruz, Maria");
    assert_eq!(back.fields["title"], "On {NP}-Hard Erd{\\H{o}}s Graphs");
    // RIS export runs without nocase markup (as `bibfile export` does).
    let text = Format::Ris.write(&export(&db, false)).unwrap();
    let back = work_to_entry(&ris::parse(&text)[0]);
    assert_eq!(back.fields["author"], db.entries[0].fields["author"]);
    assert_eq!(back.fields["editor"], "de la Cruz, Maria");
    assert_eq!(
        to_unicode(&back.fields["title"]),
        to_unicode(&db.entries[0].fields["title"])
    );
}

#[test]
#[ignore = "design question: docs/guide.md documents @proceedings exported as CSL book (CSL proceedings type intentionally unused); should the type round-trip instead?"]
fn proceedings_type_survives_a_csl_round_trip() {
    let src = "@proceedings{p, editor = {Doe, Jane}, title = {Proc}, year = 2020}";
    let db = Engine::Nom.parse(src).unwrap();
    let json = Format::CslJson.write(&export(&db, true)).unwrap();
    let back = work_to_entry(&csl::parse(&json).unwrap()[0]);
    assert_eq!(back.entry_type, "proceedings");
}

#[test]
#[ignore = "design question: RIS A1 is the first author and AU lists all authors, so a record carrying both may duplicate the first author; is deduplication wanted?"]
fn ris_a1_is_not_duplicated_beside_au() {
    let works = ris::parse(
        "TY  - JOUR\nTI  - T\nA1  - Doe, Jane\nAU  - Doe, Jane\nAU  - Roe, Richard\nER  -\n",
    );
    let names: Vec<String> = works[0].authors.iter().map(|a| a.ris_name()).collect();
    assert_eq!(names, ["Doe, Jane", "Roe, Richard"]);
}

#[test]
#[ignore = "design question: a no-comma RIS name is one indivisible name (as Zotero reads it, per docs/guide.md), even given-first names with particles like Jan van der Berg; should particles be split?"]
fn ris_given_first_particle_name_is_split() {
    let works = ris::parse("TY  - JOUR\nTI  - T\nAU  - Jan van der Berg\nER  -\n");
    assert_eq!(works[0].authors[0].family, "van der Berg");
    assert_eq!(works[0].authors[0].given, "Jan");
}

#[test]
#[ignore = "design question: classic BibTeX has no day field, so an imported month+day becomes month only; should import emit a biblatex date instead?"]
fn imported_day_survives_to_bibtex() {
    let works = csl::parse(
        r#"[{"type": "article-journal", "title": "T", "issued": {"date-parts": [[2020, 5, 12]]}}]"#,
    )
    .unwrap();
    let entry = work_to_entry(&works[0]);
    assert!(
        entry.fields.values().any(|v| v.contains("2020-05-12")),
        "{:?}",
        entry.fields
    );
}

#[test]
fn nested_crossref_inherits_booktitle_from_proceedings() {
    let src = r#"
@proceedings{proc, title = {Proceedings of STOC 2020}, year = 2020}
@inproceedings{mid, author = {A, B}, title = {Mid Paper Title}, crossref = {proc}}
@inproceedings{leaf, author = {C, D}, title = {Leaf Paper Title}, crossref = {mid}}
"#;
    let db = Engine::Nom.parse(src).unwrap();
    let works = export(&db, false);
    let leaf = works.iter().find(|w| w.id == "leaf").unwrap();
    assert_eq!(leaf.get(CONTAINER), Some("Proceedings of STOC 2020"));
}

#[test]
fn plain_url_unwraps_escaped_braces() {
    assert_eq!(
        plain_url(r"\url{https://example.org/a\{b\}/~c}"),
        "https://example.org/a{b}/~c"
    );
}
