use crate::config::Config;
use crate::pdf_refs_extractor;
use crate::pdf_refs_parser::{self, ParsedReference};
use std::path::Path;

pub(crate) async fn extract_and_parse_references(
    pdf_path: &Path,
    offline: bool,
    no_ai: bool,
    force_ocr: bool,
    stdout: bool,
) -> anyhow::Result<Vec<ParsedReference>> {
    let mut spinner = if stdout {
        None
    } else {
        Some(crate::Spinner::new(format!(
            "Extracting references from '{}'...",
            pdf_path.display()
        )))
    };

    let raw_items =
        pdf_refs_extractor::extract_references(pdf_path, offline || no_ai, force_ocr).await?;
    if raw_items.is_empty() {
        if let Some(ref mut s) = spinner {
            s.warn("No references section detected in PDF");
        }
        return Ok(Vec::new());
    }

    if let Some(ref s) = spinner {
        s.set_message(format!(
            "Parsing {} extracted reference items...",
            raw_items.len()
        ));
    }

    let parsed_refs = parse_reference_items(&raw_items, offline, no_ai).await;
    if let Some(ref mut s) = spinner {
        s.success(format!(
            "Found {} references in '{}'",
            parsed_refs.len(),
            pdf_path.display()
        ));
    }
    Ok(parsed_refs)
}

pub(crate) async fn parse_reference_items(
    raw_items: &[String],
    offline: bool,
    no_ai: bool,
) -> Vec<ParsedReference> {
    let mut parsed: Vec<ParsedReference> = raw_items
        .iter()
        .map(|s| pdf_refs_parser::parse_reference(s))
        .collect();

    escalate_suspicious_references(&mut parsed, offline, no_ai).await;
    parsed
}

async fn escalate_suspicious_references(
    parsed: &mut [ParsedReference],
    offline: bool,
    no_ai: bool,
) {
    if offline || no_ai || !Config::ai_enabled() || Config::gemini_api_key_resolved().is_none() {
        return;
    }

    let mut suspicious_indices = Vec::new();
    let mut suspicious_raw = Vec::new();
    for (idx, p) in parsed.iter().enumerate() {
        if pdf_refs_parser::is_suspicious_reference(p) {
            suspicious_indices.push(idx);
            // Required copy: `batch_parse` takes `&[String]`, so the raw
            // strings must be collected into owned values.
            suspicious_raw.push(p.raw.clone());
        }
    }

    if suspicious_raw.is_empty() {
        return;
    }

    if let Some(ai_parsed) = crate::ai::GeminiRefsParser::batch_parse(&suspicious_raw).await {
        for (target_idx, fixed) in suspicious_indices.into_iter().zip(ai_parsed) {
            if let Some(item) = parsed.get_mut(target_idx) {
                *item = fixed;
            }
        }
    }
}

#[cfg(test)]
#[path = "refs_extract_tests.rs"]
mod tests;
