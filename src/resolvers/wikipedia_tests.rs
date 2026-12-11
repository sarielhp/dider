use super::*;
use serde_json::json;

#[test]
fn test_parse_wikipedia_mock_results() {
    let mock_json = json!({
        "query": {
            "search": [
                {
                    "title": "Variance",
                    "snippet": "12. Bienaymé, I.-J. (1853) &quot;Considérations à l'appui de la découverte de Laplace sur la loi de probabilité dans la méthode des moindres carrés&quot;, Comptes Rendus"
                }
            ]
        }
    });

    let cands = WikipediaResolver::parse_wikipedia_results(
        &mock_json,
        "Considérations à l'appui de la découverte de Laplace sur la loi de probabilité dans la méthode des moindres carrés",
        Some("Bienaymé"),
        Some("1853"),
        "en",
    );

    assert_eq!(cands.len(), 1);
    assert_eq!(cands[0].source, "wikipedia");
    assert_eq!(
        cands[0].url.as_deref(),
        Some("https://en.wikipedia.org/wiki/Variance")
    );
}

#[test]
fn test_parse_wikipedia_no_match() {
    let mock_json = json!({
        "query": {
            "search": [
                {
                    "title": "Unrelated Topic",
                    "snippet": "This article discusses something completely unrelated to quantum mechanics or physics."
                }
            ]
        }
    });

    let cands = WikipediaResolver::parse_wikipedia_results(
        &mock_json,
        "Considérations à l'appui de la découverte de Laplace",
        Some("Bienaymé"),
        Some("1853"),
        "en",
    );
    assert!(cands.is_empty());
}

#[tokio::test]
#[ignore = "network"]
async fn test_wikipedia_live_bienayme() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let client = reqwest::Client::new();
    let cands = WikipediaResolver::resolve_by_query(
        &client,
        "Consid{\\'e}rations {\\`a} l'appui de la d{\\'e}couverte de {Laplace} sur la loi de probabilit{\\'e} dans la m{\\'e}thode des moindres carr{\\'e}s",
        Some("Ir{\\'e}n{\\'e}e-Jules Bienaym{\\'e}"),
        Some("1853"),
    ).await;
    println!("Live cands: {cands:?}");
    assert!(!cands.is_empty());
}
