//! Source-level cleanup that must happen before parsing, because BibTeX (and
//! the parser) cannot read the input otherwise:
//!
//! - `%` comment lines inside an entry are moved to just before the entry;
//!   BibTeX has no comment syntax inside an entry.
//! - A field repeated inside one entry is dropped; BibTeX keeps the first
//!   occurrence. A repeat with a different value is kept as a comment before
//!   the entry, so nothing is lost.
//! - An `@` in free text that does not start an entry would make BibTeX read
//!   a bogus entry, so it is written as `(at)`.
//!
//! Anything the scan cannot understand is copied verbatim so the parser
//! reports it exactly as before.

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct SourceReport {
    pub comments_hoisted: usize,
    /// `(entry key, field)` for repeats with the same value.
    pub duplicate_fields_removed: Vec<(String, String)>,
    /// `(entry key, field)` for repeats with a different value.
    pub duplicate_fields_conflicting: Vec<(String, String)>,
    pub stray_at_signs: usize,
}

impl SourceReport {
    pub fn total_changes(&self) -> usize {
        self.comments_hoisted
            + self.duplicate_fields_removed.len()
            + self.duplicate_fields_conflicting.len()
            + self.stray_at_signs
    }

    /// A short description of the changes, or `None` when there are none.
    pub fn note(&self) -> Option<String> {
        let mut parts = Vec::new();
        if self.comments_hoisted > 0 {
            parts.push(format!(
                "moved {} comment line(s) out of entries",
                self.comments_hoisted
            ));
        }
        let repeated =
            self.duplicate_fields_removed.len() + self.duplicate_fields_conflicting.len();
        if repeated > 0 {
            parts.push(format!(
                "ignored {repeated} repeated field(s) (BibTeX keeps the first)"
            ));
        }
        if self.stray_at_signs > 0 {
            parts.push(format!(
                "read {} stray '@' in comments as text",
                self.stray_at_signs
            ));
        }
        (!parts.is_empty()).then(|| parts.join(", "))
    }
}

/// Returns the cleaned source and what was changed.
pub fn clean_source(src: &str) -> (String, SourceReport) {
    clean(src, true)
}

/// Like [`clean_source`] but only repairs the inside of entries; a stray
/// `@` is left alone, so text that is not BibTeX still fails to parse.
pub fn clean_entries(src: &str) -> (String, SourceReport) {
    clean(src, false)
}

fn clean(src: &str, fix_stray: bool) -> (String, SourceReport) {
    let mut out = String::with_capacity(src.len());
    let mut report = SourceReport::default();
    let mut pos = 0;
    while let Some(rel) = src[pos..].find('@') {
        let at = pos + rel;
        out.push_str(&src[pos..at]);
        match classify_item(src, at) {
            Item::Entry { body } => match scan_entry(src, body) {
                Some(scan) => {
                    write_entry(src, at, &scan, &mut out, &mut report);
                    pos = scan.end;
                }
                None => return finish(src, at, out, report),
            },
            Item::Block { end } => {
                out.push_str(&src[at..end]);
                pos = end;
            }
            Item::Stray => {
                if fix_stray {
                    out.push_str("(at)");
                    report.stray_at_signs += 1;
                } else {
                    out.push('@');
                }
                pos = at + 1;
            }
            Item::Unterminated => return finish(src, at, out, report),
        }
    }
    out.push_str(&src[pos..]);
    (out, report)
}

fn finish(src: &str, from: usize, mut out: String, report: SourceReport) -> (String, SourceReport) {
    out.push_str(&src[from..]);
    (out, report)
}

enum Item {
    /// A regular entry; `body` is the byte after its opening delimiter.
    Entry { body: usize },
    /// `@string`, `@preamble` or `@comment`, copied verbatim up to `end`.
    Block { end: usize },
    /// An `@` that does not start any item.
    Stray,
    /// An item whose delimiters never close; left for the parser to report.
    Unterminated,
}

fn is_ident_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b == b'-'
}

fn skip_ws(bytes: &[u8], mut i: usize) -> usize {
    while bytes.get(i).is_some_and(u8::is_ascii_whitespace) {
        i += 1;
    }
    i
}

fn classify_item(src: &str, at: usize) -> Item {
    let bytes = src.as_bytes();
    let mut i = at + 1;
    while bytes.get(i).copied().is_some_and(is_ident_byte) {
        i += 1;
    }
    let kind = &src[at + 1..i];
    let open = skip_ws(bytes, i);
    let close = match bytes.get(open) {
        Some(b'{') => b'}',
        Some(b'(') => b')',
        _ => return Item::Stray,
    };
    if kind.is_empty() || !kind.as_bytes()[0].is_ascii_alphabetic() {
        return Item::Stray;
    }
    let special = ["string", "preamble", "comment"]
        .iter()
        .any(|k| kind.eq_ignore_ascii_case(k));
    if !special {
        return Item::Entry { body: open + 1 };
    }
    match matching_close(bytes, open + 1, close) {
        Some(end) => Item::Block { end },
        None => Item::Unterminated,
    }
}

/// Byte just past the `close` delimiter that ends a group opened before
/// `start`, honouring nested braces.
fn matching_close(bytes: &[u8], start: usize, close: u8) -> Option<usize> {
    let mut depth = 0usize;
    for (i, &b) in bytes.iter().enumerate().skip(start) {
        if depth == 0 && b == close {
            return Some(i + 1);
        }
        match b {
            b'{' => depth += 1,
            b'}' => depth = depth.checked_sub(1)?,
            _ => {}
        }
    }
    None
}

struct FieldSpan {
    name: String,
    value: String,
    /// From the field name through its trailing comma (if any).
    start: usize,
    end: usize,
}

struct EntryScan {
    key: String,
    fields: Vec<FieldSpan>,
    /// Byte ranges of `%` comments (up to, not including, the newline).
    comments: Vec<(usize, usize)>,
    /// Byte just past the closing delimiter.
    end: usize,
}

/// Scans an entry body at field level. Returns `None` for anything that is
/// not a well-formed entry, so the caller leaves the source untouched.
fn scan_entry(src: &str, body: usize) -> Option<EntryScan> {
    let bytes = src.as_bytes();
    let close = if bytes[body - 1] == b'(' { b')' } else { b'}' };
    let key_end = body + src[body..].find([',', char::from(close)])?;
    let mut scan = EntryScan {
        key: src[body..key_end].trim().to_string(),
        fields: Vec::new(),
        comments: Vec::new(),
        end: 0,
    };
    let mut i = key_end;
    loop {
        i = skip_ws(bytes, i);
        match *bytes.get(i)? {
            b'%' => i = take_comment(bytes, i, &mut scan.comments),
            b',' => i += 1,
            b if b == close => {
                scan.end = i + 1;
                return Some(scan);
            }
            b if is_name_byte(b) => i = scan_field(src, i, close, &mut scan)?,
            _ => return None,
        }
    }
}

fn is_name_byte(b: u8) -> bool {
    !b.is_ascii_whitespace() && !b"{}()\",=#%@'".contains(&b)
}

fn take_comment(bytes: &[u8], start: usize, comments: &mut Vec<(usize, usize)>) -> usize {
    let end = bytes[start..]
        .iter()
        .position(|&b| b == b'\n')
        .map_or(bytes.len(), |n| start + n);
    comments.push((start, end));
    end
}

/// Skips whitespace and `%` comments, recording the comments.
fn skip_ws_and_comments(bytes: &[u8], mut i: usize, comments: &mut Vec<(usize, usize)>) -> usize {
    loop {
        i = skip_ws(bytes, i);
        if bytes.get(i) != Some(&b'%') {
            return i;
        }
        i = take_comment(bytes, i, comments);
    }
}

fn scan_field(src: &str, start: usize, close: u8, scan: &mut EntryScan) -> Option<usize> {
    let bytes = src.as_bytes();
    let mut i = start;
    while bytes.get(i).copied().is_some_and(is_name_byte) {
        i += 1;
    }
    let name = src[start..i].to_ascii_lowercase();
    i = skip_ws_and_comments(bytes, i, &mut scan.comments);
    if bytes.get(i) != Some(&b'=') {
        return None;
    }
    let mut pieces: Vec<&str> = Vec::new();
    i += 1;
    loop {
        i = skip_ws_and_comments(bytes, i, &mut scan.comments);
        let piece_end = piece_end(bytes, i)?;
        pieces.push(&src[i..piece_end]);
        i = skip_ws_and_comments(bytes, piece_end, &mut scan.comments);
        if bytes.get(i) != Some(&b'#') {
            break;
        }
        i += 1;
    }
    let mut end = i;
    if bytes.get(end) == Some(&b',') {
        end += 1;
    } else if bytes.get(end) != Some(&close) {
        return None;
    }
    scan.fields.push(FieldSpan {
        name,
        value: pieces.join(" # "),
        start,
        end,
    });
    Some(end)
}

fn piece_end(bytes: &[u8], i: usize) -> Option<usize> {
    match *bytes.get(i)? {
        b'{' => matching_close(bytes, i + 1, b'}'),
        b'"' => matching_close(bytes, i + 1, b'"'),
        b if is_name_byte(b) => {
            let mut j = i;
            while bytes.get(j).copied().is_some_and(is_name_byte) {
                j += 1;
            }
            Some(j)
        }
        _ => None,
    }
}

fn normalized_value(value: &str) -> String {
    value.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Writes the entry starting at `at`, with its comments and repeated fields
/// moved to `%` lines directly before it (no blank line in between, so the
/// parser keeps them with the entry).
fn write_entry(
    src: &str,
    at: usize,
    scan: &EntryScan,
    out: &mut String,
    report: &mut SourceReport,
) {
    let mut removals: Vec<(usize, usize)> = scan.comments.clone();
    let mut hoisted: Vec<String> = scan
        .comments
        .iter()
        .map(|&(s, e)| src[s..e].trim_end().to_string())
        .collect();
    report.comments_hoisted += hoisted.len();
    let mut first_values: Vec<(&str, String)> = Vec::new();
    for field in &scan.fields {
        let value = normalized_value(&field.value);
        let Some((_, first)) = first_values.iter().find(|(n, _)| *n == field.name) else {
            first_values.push((&field.name, value));
            continue;
        };
        let pair = (scan.key.clone(), field.name.clone());
        if *first == value {
            report.duplicate_fields_removed.push(pair);
        } else {
            hoisted.push(format!(
                "% dider: dropped repeated field {} = {}",
                field.name, value
            ));
            report.duplicate_fields_conflicting.push(pair);
        }
        removals.push((field.start, field.end));
    }
    if removals.is_empty() {
        out.push_str(&src[at..scan.end]);
        return;
    }
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    for line in &hoisted {
        out.push_str(line);
        out.push('\n');
    }
    removals.sort_unstable();
    let mut pos = at;
    for (s, e) in removals {
        if s >= pos {
            out.push_str(&src[pos..s]);
            pos = e;
        }
    }
    out.push_str(&src[pos..scan.end]);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hoists_comments_inside_entries() {
        let src = "@article{k,\n  % first note\n  title = {T}, % trailing\n  year = 2020\n}\n";
        let (out, rep) = clean_source(src);
        assert_eq!(rep.comments_hoisted, 2);
        assert!(
            out.starts_with("% first note\n% trailing\n@article{k,"),
            "{out}"
        );
        let body = &out[out.find('@').unwrap()..];
        assert!(!body.contains('%'), "{out}");
        let db = crate::parser::parse_bib(&out).unwrap();
        assert_eq!(db.entries[0].fields["year"], "2020");
    }

    #[test]
    fn keeps_percent_inside_braced_values() {
        let src = "@article{k, title = {50\\% of {all %} cases}, year = 2020}\n";
        let (out, rep) = clean_source(src);
        assert_eq!(rep.total_changes(), 0);
        assert_eq!(out, src);
    }

    #[test]
    fn drops_repeated_fields_and_keeps_conflicting_value_as_comment() {
        let src =
            "@article{k,\n  title = {T},\n  year = 2020,\n  title = {T},\n  year = {2021}\n}\n";
        let (out, rep) = clean_source(src);
        assert_eq!(
            rep.duplicate_fields_removed,
            vec![("k".into(), "title".into())]
        );
        assert_eq!(
            rep.duplicate_fields_conflicting,
            vec![("k".into(), "year".into())]
        );
        assert!(
            out.contains("% dider: dropped repeated field year = {2021}"),
            "{out}"
        );
        let db = crate::parser::parse_bib(&out).unwrap();
        assert_eq!(db.entries[0].fields["year"], "2020");
    }

    #[test]
    fn replaces_stray_at_signs_and_leaves_blocks_alone() {
        let src =
            "% mail me@example.com\n@string{X = {a % b}}\n@comment{x@y}\n@book{b, title = {T}}\n";
        let (kept, _) = clean_entries(src);
        assert!(kept.starts_with("% mail me@example.com"), "{kept}");
        let (out, rep) = clean_source(src);
        assert_eq!(rep.stray_at_signs, 1);
        assert!(
            out.starts_with("% mail me(at)example.com\n@string{X = {a % b}}"),
            "{out}"
        );
        assert!(out.contains("@comment{x@y}"));
    }

    #[test]
    fn malformed_input_is_copied_verbatim() {
        let src = "@article{k, title = {T}\n% c\n@article{j, title = {unclosed\n";
        let (out, _) = clean_source(src);
        assert_eq!(out, src);
    }

    #[test]
    fn idempotent() {
        let src = "@article{k,\n  % note\n  title = {T},\n  title = {U}\n}\n";
        let (once, _) = clean_source(src);
        let (twice, rep) = clean_source(&once);
        assert_eq!(once, twice);
        assert_eq!(rep.total_changes(), 0);
    }
}
