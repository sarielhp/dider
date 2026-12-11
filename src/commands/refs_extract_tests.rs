#[allow(unused_imports)]
use super::*;
#[allow(unused_imports)]
use crate::pdf_refs_parser::{self, ParsedReference};

#[tokio::test]
async fn test_selective_ai_escalation_offline_behavior() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let raw_items = vec![
        "1. Knuth, D. E. (1984). Literate Programming. Comput. J. 27, 97-111.".to_string(),
        "2. [~Math~]".to_string(),
    ];
    let parsed = parse_reference_items(&raw_items, true, true).await;
    assert_eq!(parsed.len(), 2);
    assert!(!pdf_refs_parser::is_suspicious_reference(&parsed[0]));
    assert!(pdf_refs_parser::is_suspicious_reference(&parsed[1]));
}
