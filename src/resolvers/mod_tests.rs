use super::*;

#[test]
fn test_clean_latex_ampersands() {
    assert_eq!(clean_latex_ampersands("A & B"), "A \\& B");
    assert_eq!(clean_latex_ampersands("A \\& B"), "A \\& B");
    assert_eq!(clean_latex_ampersands("&test"), "\\&test");
}

#[test]
fn test_strip_html_tags_and_ampersands() {
    assert_eq!(
        strip_html_tags("<i>Discrete</i> &amp; Computational Geometry"),
        "Discrete \\& Computational Geometry"
    );
    assert_eq!(
        strip_html_tags("Robotics: Science & Systems"),
        "Robotics: Science \\& Systems"
    );
}

#[test]
fn test_is_formula_only_and_plausible_title() {
    assert!(is_plausible_title("Attention is all you need"));
    assert!(is_plausible_title("Literate Programming"));
    assert!(!is_plausible_title("P(x) = \\sum_{i} x_i"));
    assert!(!is_plausible_title("x = y + z; a = b"));
    assert!(!is_plausible_title(""));
    assert!(!is_plausible_title("abc"));
    assert!(!is_plausible_title("12345"));
    assert!(is_formula_only("P(x) = \\sum P(x, y);"));
    assert!(is_formula_only("x = a + b = c;"));
    assert!(!is_formula_only("A Mathematical Theory of Communication"));
}

#[test]
fn test_should_short_circuit_dblp() {
    let title = "Attention is all you need";
    let cands = vec![Candidate {
        title: Some("Attention Is All You Need".to_string()),
        source: "crossref".to_string(),
        ..Default::default()
    }];
    assert!(should_short_circuit_dblp(&cands, title));

    let low_sim_cands = vec![Candidate {
        title: Some("Something Completely Different".to_string()),
        source: "crossref".to_string(),
        ..Default::default()
    }];
    assert!(!should_short_circuit_dblp(&low_sim_cands, title));
    assert!(!should_short_circuit_dblp(&[], title));
}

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

#[test]
fn test_dblp_resolver_build_candidate_book_and_isbn() {
    let json = serde_json::json!({
        "title": "The Design and Analysis of Computer Algorithms.",
        "authors": {
            "author": [
                { "text": "Alfred V. Aho" },
                { "text": "John E. Hopcroft" },
                { "text": "Jeffrey D. Ullman" }
            ]
        },
        "year": "1974",
        "type": "Books and Theses",
        "publisher": "Addison-Wesley",
        "isbn": "0-201-00029-6",
        "url": "https://dblp.org/rec/books/aw/AhoHU74"
    });

    let cand = DblpResolver::build_candidate(&json).expect("should build candidate");
    assert_eq!(
        cand.title.as_deref(),
        Some("The Design and Analysis of Computer Algorithms")
    );
    assert_eq!(cand.publisher.as_deref(), Some("Addison-Wesley"));
    assert_eq!(cand.isbn.as_deref(), Some("0-201-00029-6"));
    assert_eq!(
        cand.url.as_deref(),
        Some("https://dblp.org/rec/books/aw/AhoHU74")
    );
    assert_eq!(cand.candidate_type(), CandidateType::Book);
    assert!(cand.booktitle.is_none());
    assert!(cand.journal.is_none());
}

#[test]
fn test_dblp_circuit_breaker_resilience() {
    // Manipulates the process-global Dblp breaker: use the shared
    // TEST_ENV_MUTEX (not a private lock) so breaker tests in
    // transport cannot interleave.
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    reset_dblp_circuit_breaker();
    assert!(!is_dblp_circuit_open());

    // Single failure does NOT open circuit
    record_dblp_failure();
    assert!(!is_dblp_circuit_open());

    // Second failure does NOT open circuit
    record_dblp_failure();
    assert!(!is_dblp_circuit_open());

    // Third failure opens circuit
    record_dblp_failure();
    assert!(is_dblp_circuit_open());

    // Success resets circuit
    record_dblp_success();
    assert!(!is_dblp_circuit_open());
}

#[tokio::test]
async fn test_dblp_candidate_resolution_with_realistic_latency() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    reset_dblp_circuit_breaker();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut buf = [0u8; 1024];
        let _ = socket.read(&mut buf).await;

        // Simulate realistic cross-Atlantic network latency
        tokio::time::sleep(std::time::Duration::from_millis(35)).await;

        let body = serde_json::json!({
            "result": {
                "hits": {
                    "hit": [{
                        "info": {
                            "title": "The Design and Analysis of Computer Algorithms.",
                            "authors": {
                                "author": [
                                    { "text": "Alfred V. Aho" },
                                    { "text": "John E. Hopcroft" },
                                    { "text": "Jeffrey D. Ullman" }
                                ]
                            },
                            "year": "1974",
                            "type": "Books and Theses",
                            "publisher": "Addison-Wesley",
                            "url": "https://dblp.org/rec/books/aw/AhoHU74"
                        }
                    }]
                }
            }
        })
        .to_string();

        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
            body.len(),
            body
        );
        let _ = socket.write_all(response.as_bytes()).await;
    });

    let client = Client::new();
    let query_url = format!("http://{addr}/search/publ/api?format=json&h=10&q=aho");
    let cands = DblpResolver::resolve_publ_url(&client, &query_url).await;

    assert_eq!(cands.len(), 1);
    let cand = &cands[0];
    assert_eq!(
        cand.title.as_deref(),
        Some("The Design and Analysis of Computer Algorithms")
    );
    assert_eq!(cand.candidate_type(), CandidateType::Book);
    assert_eq!(cand.year.as_deref(), Some("1974"));
    assert_eq!(cand.authors.len(), 3);
    assert!(!is_dblp_circuit_open());
}
