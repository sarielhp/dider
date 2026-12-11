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
//! - A field value whose outer braces were stripped (the legacy dider
//!   formatter emitted e.g. `title = {{PhantomNet}}: {{Research...}}` for
//!   the value `{PhantomNet}: {Research...}`) is re-wrapped in braces, so
//!   the value reads exactly as it did before its braces were lost.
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
    /// `(entry key, field)` whose value lost its outer braces and was
    /// re-wrapped.
    pub unwrapped_values: Vec<(String, String)>,
    pub stray_at_signs: usize,
}

impl SourceReport {
    pub fn total_changes(&self) -> usize {
        self.comments_hoisted
            + self.duplicate_fields_removed.len()
            + self.duplicate_fields_conflicting.len()
            + self.unwrapped_values.len()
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
        if !self.unwrapped_values.is_empty() {
            parts.push(format!(
                "re-wrapped {} value(s) missing their outer braces",
                self.unwrapped_values.len()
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
        // An `@` after a `%` on its line is inside a comment, exactly as
        // the parser's `next_item_start` treats it. An item-shaped `@`
        // there (`%@preamble{...}`, `% @book{...}`) is a commented-out
        // (or exemplified) item: copy it verbatim, never edit it into
        // a live entry, and never rewrite the `@`. A stray `@` there
        // (`me@example.com`) is read as text, as below. The line
        // segment is limited to the free text since `pos`, so a `%`
        // inside a preceding entry on the same line does not comment
        // out the next real entry.
        let seg_start = src[pos..at].rfind('\n').map_or(pos, |r| pos + r + 1);
        if src[seg_start..at].contains('%') {
            match classify_item(src, at) {
                Item::Entry { body } => match scan_entry(src, body) {
                    Some(scan) => {
                        out.push_str(&src[at..scan.end]);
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
            continue;
        }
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
    // `@string`/`@preamble` bodies are values: a quoted piece may contain
    // the closing delimiter (`@string(x = "a)b")`), which `block_end`
    // honours. `@comment` bodies are free text, where a quote is just a
    // quote character, so they keep the plain brace matching.
    let end = if kind.eq_ignore_ascii_case("comment") {
        matching_close(bytes, open + 1, close)
    } else {
        block_end(bytes, open + 1, close)
    };
    match end {
        Some(end) => Item::Block { end },
        None => Item::Unterminated,
    }
}

/// Byte just past the `close` delimiter ending a `@string`/`@preamble`
/// block opened before `start`, honouring nested braces and quoted
/// pieces (a delimiter inside quotes, at brace depth zero, is text).
fn block_end(bytes: &[u8], start: usize, close: u8) -> Option<usize> {
    let mut depth = 0usize;
    let mut in_quote = false;
    for (i, &b) in bytes.iter().enumerate().skip(start) {
        if in_quote {
            match b {
                b'{' => depth += 1,
                b'}' => depth = depth.checked_sub(1)?,
                b'"' if depth == 0 => in_quote = false,
                _ => {}
            }
            continue;
        }
        if depth == 0 && b == close {
            return Some(i + 1);
        }
        match b {
            b'{' => depth += 1,
            b'}' => depth = depth.checked_sub(1)?,
            b'"' if depth == 0 => in_quote = true,
            _ => {}
        }
    }
    None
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
    /// Byte range of a value missing its outer braces, to be re-wrapped.
    wrap: Option<(usize, usize)>,
}

struct EntryScan {
    key: String,
    fields: Vec<FieldSpan>,
    /// Byte ranges of `%` comments (up to, not including, the newline).
    comments: Vec<(usize, usize)>,
    /// Byte just past the closing delimiter.
    end: usize,
}

/// Finds the comma (or closing delimiter) ending the entry key at `body`,
/// recording `%` comments met on the way (a comment between the key and
/// its comma is inside the entry, and a comma inside such a comment does
/// not end the key). Returns that index and the comment-free key text.
fn scan_key_end(
    src: &str,
    body: usize,
    close: u8,
    comments: &mut Vec<(usize, usize)>,
) -> Option<(usize, String)> {
    let bytes = src.as_bytes();
    let mut key = String::new();
    let mut segment = body;
    let mut i = body;
    loop {
        match *bytes.get(i)? {
            b if b == close || b == b',' => {
                key.push_str(&src[segment..i]);
                break;
            }
            b'%' => {
                key.push_str(&src[segment..i]);
                i = take_comment(bytes, i, comments);
                segment = i;
            }
            _ => i += 1,
        }
    }
    Some((i, key))
}

/// Scans an entry body at field level. Returns `None` for anything that is
/// not a well-formed entry, so the caller leaves the source untouched.
fn scan_entry(src: &str, body: usize) -> Option<EntryScan> {
    let bytes = src.as_bytes();
    let close = if bytes[body - 1] == b'(' { b')' } else { b'}' };
    let mut scan = EntryScan {
        key: String::new(),
        fields: Vec::new(),
        comments: Vec::new(),
        end: 0,
    };
    let (key_end, key) = scan_key_end(src, body, close, &mut scan.comments)?;
    scan.key = key.trim().to_string();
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
    let end = comment_end(bytes, start);
    comments.push((start, end));
    end
}

fn comment_end(bytes: &[u8], start: usize) -> usize {
    bytes[start..]
        .iter()
        .position(|&b| b == b'\n')
        .map_or(bytes.len(), |n| start + n)
}

/// Skips whitespace and `%` comment lines without recording them
/// (lookahead only).
fn skip_ws_and_comment_lines(bytes: &[u8], mut i: usize) -> usize {
    loop {
        i = skip_ws(bytes, i);
        if bytes.get(i) != Some(&b'%') {
            return i;
        }
        i = comment_end(bytes, i);
    }
}

/// True when a field assignment (`name =`) starts at or after `pos`.
fn field_assignment_at(bytes: &[u8], pos: usize) -> bool {
    let mut i = skip_ws_and_comment_lines(bytes, pos);
    let start = i;
    while bytes.get(i).copied().is_some_and(is_name_byte) {
        i += 1;
    }
    if i == start {
        return false;
    }
    i = skip_ws_and_comment_lines(bytes, i);
    bytes.get(i) == Some(&b'=')
}

/// True when the text after a comma starts the next field or ends the
/// entry, as opposed to continuing a value that lost its outer braces.
fn is_field_boundary(bytes: &[u8], after_comma: usize, close: u8) -> bool {
    let i = skip_ws_and_comment_lines(bytes, after_comma);
    bytes.get(i) == Some(&close) || field_assignment_at(bytes, i)
}

fn trim_ws_end(bytes: &[u8], mut end: usize, start: usize) -> usize {
    while end > start && bytes[end - 1].is_ascii_whitespace() {
        end -= 1;
    }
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
    let mut value_start: Option<usize> = None;
    i += 1;
    loop {
        i = skip_ws_and_comments(bytes, i, &mut scan.comments);
        if value_start.is_none() {
            value_start = Some(i);
        }
        let piece_end = piece_end(bytes, i)?;
        pieces.push(&src[i..piece_end]);
        i = skip_ws_and_comments(bytes, piece_end, &mut scan.comments);
        if bytes.get(i) != Some(&b'#') {
            break;
        }
        i += 1;
    }
    let value_start = value_start?;
    let mut end = i;
    let mut wrap: Option<(usize, usize)> = None;
    if bytes.get(end) == Some(&b',') {
        end += 1;
    } else if bytes.get(end) != Some(&close) {
        let (raw_end, next) = unwrapped_value(src, value_start, i, close)?;
        if scan
            .comments
            .iter()
            .any(|&(s, _)| (value_start..raw_end).contains(&s))
        {
            return None;
        }
        wrap = Some((value_start, raw_end));
        end = next;
    }
    let value = match wrap {
        Some((s, e)) => src[s..e].to_string(),
        None => pieces.join(" # "),
    };
    scan.fields.push(FieldSpan {
        name,
        value,
        start,
        end,
        wrap,
    });
    Some(end)
}

/// Finds the end of a value that lost its outer braces, e.g.
/// `{{PhantomNet}}: {{Research Infrastructure}} for {{Mobile
/// Networking}}, {{Cloud Computing}}` followed by the next field.
/// The value starts with a braced piece and continues with bare text
/// and braced groups until a comma that starts the next field (or the
/// entry close); commas inside the continuation are part of the value.
/// Returns `(value end, index just past the boundary)`. The caller only
/// reaches this when the strict piece parse failed, and a following
/// field assignment at the failure point (a missing comma between
/// fields) is rejected so the parser still reports that instead.
fn unwrapped_value(
    src: &str,
    start: usize,
    after_pieces: usize,
    close: u8,
) -> Option<(usize, usize)> {
    let bytes = src.as_bytes();
    if bytes.get(start) != Some(&b'{') || field_assignment_at(bytes, after_pieces) {
        return None;
    }
    let mut depth = 0usize;
    let mut in_quote = false;
    let mut i = start;
    while let Some(&b) = bytes.get(i) {
        if in_quote {
            match b {
                b'"' if depth == 0 => in_quote = false,
                b'{' => depth += 1,
                b'}' => depth = depth.checked_sub(1)?,
                _ => {}
            }
        } else {
            match b {
                b'{' => depth += 1,
                b'}' if close == b'}' && depth == 0 => {
                    return Some((trim_ws_end(bytes, i, start), i));
                }
                b'}' => depth = depth.checked_sub(1)?,
                b')' if close == b')' && depth == 0 => {
                    return Some((trim_ws_end(bytes, i, start), i));
                }
                b'"' if depth == 0 => in_quote = true,
                b'%' if depth == 0 => return None,
                b',' if depth == 0 && is_field_boundary(bytes, i + 1, close) => {
                    return Some((trim_ws_end(bytes, i, start), i + 1));
                }
                _ => {}
            }
        }
        i += 1;
    }
    None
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
/// in [`clean`]).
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
fn write_entry(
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hoists_comments_inside_entries() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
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
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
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
    fn rewraps_value_missing_outer_braces() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        // The legacy formatter stripped the outer braces of values that
        // start and end with a brace but are not one braced group; the
        // internal comma after {{Mobile Networking}} is part of the title.
        let src = "@article{k,\n  title = {{PhantomNet}}: {{Research}} for {{Mobile Networking}}, {{Cloud Computing}},\n  year = 2015\n}\n";
        let (out, rep) = clean_source(src);
        assert_eq!(rep.unwrapped_values, vec![("k".into(), "title".into())]);
        assert!(out.contains(
            "title = {{{PhantomNet}}: {{Research}} for {{Mobile Networking}}, {{Cloud Computing}}},"
        ), "{out}");
        let db = crate::parser::parse_bib(&out).unwrap();
        assert_eq!(
            db.entries[0].fields["title"],
            "{{PhantomNet}}: {{Research}} for {{Mobile Networking}}, {{Cloud Computing}}"
        );
        assert_eq!(db.entries[0].fields["year"], "2015");
        let (twice, rep) = clean_source(&out);
        assert_eq!(twice, out);
        assert_eq!(rep.total_changes(), 0);
    }

    #[test]
    fn rewraps_unwrapped_last_field_without_comma() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let src = "@inproceedings{k,\n  year = 2015,\n  shorttitle = {{FIT IoT}}-{{LAB}}\n}\n";
        let (out, rep) = clean_source(src);
        assert_eq!(
            rep.unwrapped_values,
            vec![("k".into(), "shorttitle".into())]
        );
        assert!(
            out.contains("shorttitle = {{{FIT IoT}}-{{LAB}}}\n}"),
            "{out}"
        );
        let db = crate::parser::parse_bib(&out).unwrap();
        assert_eq!(db.entries[0].fields["shorttitle"], "{{FIT IoT}}-{{LAB}}");
    }

    #[test]
    fn missing_comma_between_fields_is_not_rewrapped() {
        // A following field assignment means the comma is missing, not
        // that the braces are: leave the source for the parser to report.
        let src = "@article{k,\n  title = {T} year = 2020\n}\n";
        let (out, rep) = clean_source(src);
        assert_eq!(out, src);
        assert_eq!(rep.total_changes(), 0);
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

#[cfg(test)]
#[path = "source_cleanup_bug_hunt_tests.rs"]
mod bug_hunt_tests;
