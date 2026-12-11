#[path = "ai_client.rs"]
mod client;

#[path = "ai_resolver.rs"]
mod resolver;

#[path = "ai_refs.rs"]
mod refs;

#[cfg(test)]
pub use client::reset_gemini_circuit_breaker;
pub use client::{
    hash_gemini_request, is_gemini_circuit_open, record_gemini_failure, record_gemini_success,
};
pub use refs::{GeminiRefsExtractor, GeminiRefsParser};
pub use resolver::{ExtractedMetadata, GeminiResolver};

#[cfg(test)]
pub(crate) use client::send_gemini_request_with_retry;
pub(crate) use client::{
    assert_google_endpoint, build_secure_ai_client, post_gemini_request, sanitize_free_text,
};

#[cfg(test)]
#[path = "ai_tests.rs"]
mod tests;
