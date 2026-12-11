use super::*;

#[test]
fn test_normalize_zbl_id_formats() {
    assert_eq!(
        ZbMathResolver::normalize_id("0101.16301"),
        Some("0101.16301".to_string())
    );
    assert_eq!(
        ZbMathResolver::normalize_id("101.16301"),
        Some("101.16301".to_string())
    );
    assert_eq!(
        ZbMathResolver::normalize_id("Zbl 0101.16301"),
        Some("0101.16301".to_string())
    );
    assert_eq!(
        ZbMathResolver::normalize_id("Zbl. 0101.16301"),
        Some("0101.16301".to_string())
    );
    assert_eq!(
        ZbMathResolver::normalize_id("zbl:0101.16301"),
        Some("0101.16301".to_string())
    );
    assert_eq!(
        ZbMathResolver::normalize_id("zbl: 0101.16301"),
        Some("0101.16301".to_string())
    );
    assert_eq!(
        ZbMathResolver::normalize_id("zbmath:0101.16301"),
        Some("0101.16301".to_string())
    );
    assert_eq!(
        ZbMathResolver::normalize_id("zbmath: 0101.16301"),
        Some("0101.16301".to_string())
    );
    assert_eq!(
        ZbMathResolver::normalize_id("zbmath:3165174"),
        Some("3165174".to_string())
    );
    assert_eq!(
        ZbMathResolver::normalize_id("https://zbmath.org/0101.16301"),
        Some("0101.16301".to_string())
    );
    assert_eq!(
        ZbMathResolver::normalize_id("https://zbmath.org/bibtex/0101.16301.bib"),
        Some("0101.16301".to_string())
    );
    assert_eq!(
        ZbMathResolver::normalize_id("https://zbmath.org/?q=an:0101.16301"),
        Some("0101.16301".to_string())
    );
}

#[test]
fn test_normalize_zbl_id_rejects_non_zbl() {
    assert_eq!(ZbMathResolver::normalize_id(""), None);
    assert_eq!(ZbMathResolver::normalize_id("10.1007/BF01187408"), None);
    assert_eq!(ZbMathResolver::normalize_id("arxiv:2101.12345"), None);
    assert_eq!(ZbMathResolver::normalize_id("Some Title Here"), None);
}

#[test]
fn test_doc_to_bib_entry_article() {
    let json_str = r#"{
        "contributors": {
            "authors": [
                {"name": "Weier, Joseph"}
            ]
        },
        "document_type": {
            "code": "j",
            "description": "journal article"
        },
        "identifier": "0101.16301",
        "links": [
            {
                "identifier": "10.1007/BF01187408",
                "type": "doi",
                "url": "https://doi.org/10.1007/BF01187408"
            }
        ],
        "source": {
            "pages": "271-279",
            "series": [
                {
                    "publisher": "Springer, Berlin/Heidelberg",
                    "title": "Mathematische Zeitschrift",
                    "volume": "69",
                    "issue": "1",
                    "year": "1958"
                }
            ]
        },
        "title": {
            "title": "Über Transformationen von Mannigfaltigkeiten der Dimensionsdifferenz 2"
        },
        "year": "1958"
    }"#;

    let doc: serde_json::Value = serde_json::from_str(json_str).unwrap();
    let entry = ZbMathResolver::doc_to_bib_entry(&doc).unwrap();

    assert_eq!(entry.entry_type, "article");
    assert_eq!(entry.fields.get("author").unwrap(), "Weier, Joseph");
    assert_eq!(
        entry.fields.get("title").unwrap(),
        "Über Transformationen von Mannigfaltigkeiten der Dimensionsdifferenz 2"
    );
    assert_eq!(entry.fields.get("year").unwrap(), "1958");
    assert_eq!(
        entry.fields.get("journal").unwrap(),
        "Mathematische Zeitschrift"
    );
    assert_eq!(entry.fields.get("volume").unwrap(), "69");
    assert_eq!(entry.fields.get("number").unwrap(), "1");
    assert_eq!(entry.fields.get("pages").unwrap(), "271-279");
    assert_eq!(entry.fields.get("doi").unwrap(), "10.1007/bf01187408");
    assert_eq!(entry.fields.get("zbl").unwrap(), "0101.16301");
    assert_eq!(
        entry.fields.get("url").unwrap(),
        "https://zbmath.org/0101.16301"
    );
    assert_eq!(
        entry.fields.get("publisher").unwrap(),
        "Springer, Berlin/Heidelberg"
    );
    assert!(!entry.key.is_empty());
}

#[test]
fn test_doc_to_bib_entry_book() {
    let json_str = r#"{
        "contributors": {
            "authors": [
                {"name": "Cormen, Thomas H."},
                {"name": "Leiserson, Charles E."},
                {"name": "Rivest, Ronald L."}
            ]
        },
        "document_type": {
            "code": "b",
            "description": "book"
        },
        "identifier": "0745.68001",
        "source": {
            "book": [
                {
                    "publisher": "MIT Press",
                    "isbn": [
                        {"number": "0-262-03141-8"}
                    ]
                }
            ]
        },
        "title": {
            "title": "Introduction to Algorithms"
        },
        "year": "1990"
    }"#;

    let doc: serde_json::Value = serde_json::from_str(json_str).unwrap();
    let entry = ZbMathResolver::doc_to_bib_entry(&doc).unwrap();

    assert_eq!(entry.entry_type, "book");
    assert_eq!(
        entry.fields.get("author").unwrap(),
        "Cormen, Thomas H. and Leiserson, Charles E. and Rivest, Ronald L."
    );
    assert_eq!(
        entry.fields.get("title").unwrap(),
        "Introduction to Algorithms"
    );
    assert_eq!(entry.fields.get("publisher").unwrap(), "MIT Press");
    assert_eq!(entry.fields.get("isbn").unwrap(), "0-262-03141-8");
    assert_eq!(entry.fields.get("year").unwrap(), "1990");
    assert_eq!(entry.fields.get("zbl").unwrap(), "0745.68001");
}

#[tokio::test]
async fn test_rate_pacer_does_not_panic() {
    ZbMathResolver::pace_request().await;
}

#[tokio::test]
#[ignore = "network"]
async fn test_zbmath_live_network() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let client = reqwest::Client::new();
    let res = ZbMathResolver::resolve_by_id(&client, "0101.16301")
        .await
        .unwrap();
    assert!(res.is_some());
    let entry = res.unwrap();
    assert_eq!(entry.fields.get("zbl").unwrap(), "0101.16301");
}
