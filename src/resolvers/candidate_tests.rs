use super::*;

#[test]
fn test_candidate_synthesize_entry_book_and_metadata() {
    let cand = Candidate {
        source: "dblp".to_string(),
        title: Some("The Design and Analysis of Computer Algorithms".to_string()),
        authors: vec![
            "Alfred V. Aho".to_string(),
            "John E. Hopcroft".to_string(),
            "Jeffrey D. Ullman".to_string(),
        ],
        year: Some("1974".to_string()),
        publisher: Some("Addison-Wesley".to_string()),
        isbn: Some("0-201-00029-6".to_string()),
        url: Some("https://dblp.org/rec/books/aw/AhoHU74".to_string()),
        entry_type: Some("Books and Theses".to_string()),
        ..Default::default()
    };

    let entry = cand.synthesize_entry();
    assert_eq!(entry.entry_type, "book");
    assert_eq!(
        entry.fields.get("title").map(|s| s.as_str()),
        Some("The Design and Analysis of Computer Algorithms")
    );
    assert_eq!(
        entry.fields.get("author").map(|s| s.as_str()),
        Some("Alfred V. Aho and John E. Hopcroft and Jeffrey D. Ullman")
    );
    assert_eq!(entry.fields.get("year").map(|s| s.as_str()), Some("1974"));
    assert_eq!(
        entry.fields.get("publisher").map(|s| s.as_str()),
        Some("Addison-Wesley")
    );
    assert_eq!(
        entry.fields.get("isbn").map(|s| s.as_str()),
        Some("0-201-00029-6")
    );
    assert_eq!(
        entry.fields.get("url").map(|s| s.as_str()),
        Some("https://dblp.org/rec/books/aw/AhoHU74")
    );
    assert!(!entry.key.is_empty() && entry.key != "temp");
}

#[test]
fn test_candidate_synthesize_entry_types() {
    let conf_cand = Candidate {
        title: Some("Theorem Proving".to_string()),
        booktitle: Some("STOC".to_string()),
        entry_type: Some("Conference and Workshop Papers".to_string()),
        ..Default::default()
    };
    assert_eq!(conf_cand.synthesize_entry().entry_type, "inproceedings");

    let chapter_cand = Candidate {
        title: Some("Chapter 1".to_string()),
        booktitle: Some("Handbook of Theoretical CS".to_string()),
        entry_type: Some("incollection".to_string()),
        ..Default::default()
    };
    assert_eq!(chapter_cand.synthesize_entry().entry_type, "incollection");
}
