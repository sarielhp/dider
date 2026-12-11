//! Entry emission for the pre-parse source cleanup: structs found by
//! the entry scanner plus the code that writes a scanned entry back
//! out with its `%` comments hoisted above it, repeated fields dropped,
//! stray `@` signs in hoisted lines read as text, and values missing
//! their outer braces re-wrapped.

use super::source_cleanup::{Item, SourceReport, classify_item, scan_entry};

pub(crate) struct FieldSpan {
    pub(crate) name: String,
    pub(crate) value: String,
    /// From the field name through its trailing comma (if any).
    pub(crate) start: usize,
    pub(crate) end: usize,
    /// Byte range of a value missing its outer braces, to be re-wrapped.
    pub(crate) wrap: Option<(usize, usize)>,
}

pub(crate) struct EntryScan {
    pub(crate) key: String,
    pub(crate) fields: Vec<FieldSpan>,
    /// Byte ranges of `%` comments (up to, not including, the newline).
    pub(crate) comments: Vec<(usize, usize)>,
    /// Byte just past the closing delimiter.
    pub(crate) end: usize,
}

fn normalized_value(value: &str) -> String {
    // Whitespace runs are formatting, including just inside the delimiters:
    // `{T }` and `{T}` are the same value repeated, not two different ones.
    let mut normalized = value.split_whitespace().collect::<Vec<_>>().join(" ");
    loop {
        let tightened = normalized
            .replace("{ ", "{")
            .replace(" }", "}")
            .replace("\" ", "\"")
            .replace(" \"", "\"");
        if tightened == normalized {
            return normalized;
        }
        normalized = tightened;
    }
}

/// `text` with every stray `@` written as `(at)`; item-shaped `@`s and
/// everything inside them are copied verbatim (see the `%`-comment rule
/// in the parent module's `clean`).
fn replace_stray_ats(text: &str, report: &mut SourceReport) -> String {
    let mut out = String::with_capacity(text.len());
    let mut pos = 0;
    while let Some(rel) = text[pos..].find('@') {
        let at = pos + rel;
        out.push_str(&text[pos..at]);
        match classify_item(text, at) {
            Item::Entry { body } => match scan_entry(text, body) {
                Some(scan) => {
                    out.push_str(&text[at..scan.end]);
                    pos = scan.end;
                }
                None => {
                    out.push_str(&text[at..]);
                    pos = text.len();
                }
            },
            Item::Block { end } => {
                out.push_str(&text[at..end]);
                pos = end;
            }
            Item::Stray => {
                out.push_str("(at)");
                report.stray_at_signs += 1;
                pos = at + 1;
            }
            Item::Unterminated => {
                out.push_str(&text[at..]);
                pos = text.len();
            }
        }
    }
    out.push_str(&text[pos..]);
    out
}

/// Writes the entry starting at `at`, with its comments and repeated fields
/// moved to `%` lines directly before it (no blank line in between, so the
/// parser keeps them with the entry), and values missing their outer
/// braces re-wrapped in place.
pub(crate) fn write_entry(
    src: &str,
    at: usize,
    scan: &EntryScan,
    out: &mut String,
    report: &mut SourceReport,
) {
    let mut edits: Vec<(usize, usize, String)> = scan
        .comments
        .iter()
        .map(|&(s, e)| (s, e, String::new()))
        .collect();
    let mut hoisted: Vec<String> = scan
        .comments
        .iter()
        .map(|&(s, e)| src[s..e].trim_end().to_string())
        .collect();
    report.comments_hoisted += hoisted.len();
    let mut first_values: Vec<(&str, String)> = Vec::new();
    for field in &scan.fields {
        let value = normalized_value(&field.value);
        let pair = (scan.key.clone(), field.name.clone());
        match first_values.iter().find(|(n, _)| *n == field.name) {
            Some((_, first)) if *first == value => {
                report.duplicate_fields_removed.push(pair);
                edits.push((field.start, field.end, String::new()));
            }
            Some(_) => {
                hoisted.push(format!(
                    "% dider: dropped repeated field {} = {}",
                    field.name, value
                ));
                report.duplicate_fields_conflicting.push(pair);
                edits.push((field.start, field.end, String::new()));
            }
            None => {
                first_values.push((&field.name, value));
                if let Some((s, e)) = field.wrap {
                    edits.push((s, e, format!("{{{}}}", &src[s..e])));
                    report.unwrapped_values.push(pair);
                }
            }
        }
    }
    // A hoisted comment is written above the entry; a stray `@` in it
    // would only be read as text on the next pass, so write `(at)` now
    // and a second pass is a no-op. This covers the generated
    // repeated-field lines too, whose values may hold `@`. An
    // item-shaped `@` stays: it is a commented example, kept verbatim
    // by the pass that scans free text.
    for line in &mut hoisted {
        let fixed = replace_stray_ats(line, report);
        *line = fixed;
    }
    if edits.is_empty() {
        out.push_str(&src[at..scan.end]);
        return;
    }
    if !hoisted.is_empty() {
        if !out.is_empty() && !out.ends_with('\n') {
            out.push('\n');
        }
        for line in &hoisted {
            out.push_str(line);
            out.push('\n');
        }
    }
    edits.sort_unstable_by_key(|edit| edit.0);
    let mut pos = at;
    for (s, e, replacement) in edits {
        if s >= pos {
            out.push_str(&src[pos..s]);
            out.push_str(&replacement);
            pos = e;
        }
    }
    out.push_str(&src[pos..scan.end]);
}
