use super::*;
use crate::resolvers::CandidateType;
use reqwest::Client;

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

#[test]
fn test_dblp_resolver_extracts_doi_from_ee_array() {
    let json = serde_json::json!({
        "title": "Literate Programming.",
        "authors": { "author": "Donald E. Knuth" },
        "year": "1984",
        "type": "Journal Articles",
        "venue": "Comput. J.",
        "ee": [
            "https://www.wikidata.org/entity/Q1",
            "https://doi.org/10.1093/comjnl/27.2.97"
        ]
    });

    let cand = DblpResolver::build_candidate(&json).expect("should build candidate");
    assert_eq!(cand.doi.as_deref(), Some("10.1093/comjnl/27.2.97"));
    assert_eq!(
        cand.url.as_deref(),
        Some("https://www.wikidata.org/entity/Q1")
    );
}
