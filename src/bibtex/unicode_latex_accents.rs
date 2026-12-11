//! Stacked-accent parsing: the reverse of `unicode_latex`'s accent
//! writing. Parses BibTeX special characters such as `{\H{o}}` and
//! `{\'{\^e}}` back to the Unicode letter they stand for.

use crate::bibtex::unicode_latex_tables::{ACCENTS, TEXT};
use unicode_normalization::UnicodeNormalization;

/// Deepest accent nesting [`special_to_unicode`] accepts. Real stacked
/// accents nest two or three deep (`{\'{\^e}}`); the cap keeps a crafted
/// `{\'{\'...}}` from recursing without bound.
const MAX_ACCENT_NESTING: usize = 8;

fn accent_mark(cmd: &str) -> Option<char> {
    ACCENTS.iter().find(|a| a.1 == cmd).map(|a| a.0)
}

fn skip_ascii_ws(bytes: &[u8], mut i: usize) -> usize {
    while bytes.get(i).is_some_and(u8::is_ascii_whitespace) {
        i += 1;
    }
    i
}

/// Byte just past the `}` matching the `{` at `start` in `bytes`.
fn matching_brace_end(bytes: &[u8], start: usize) -> Option<usize> {
    let mut depth = 0usize;
    let mut i = start;
    while let Some(&b) = bytes.get(i) {
        match b {
            b'\\' => i += 1,
            b'{' => depth += 1,
            b'}' => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(i + 1);
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

/// The decomposed Unicode string (base letter, then its combining marks
/// innermost first) that the inside of an accent argument stands for: a
/// letter, `\i`/`\j`, an accent expression, or a braced group holding one.
fn accent_arg_value(content: &str, depth: usize) -> Option<String> {
    if depth > MAX_ACCENT_NESTING {
        return None;
    }
    let content = content.trim();
    if let Some(rest) = content.strip_prefix('{') {
        let end = matching_brace_end(content.as_bytes(), 0)?;
        if end != content.len() {
            return None;
        }
        return accent_arg_value(&rest[..end - 2], depth + 1);
    }
    if let Some((value, end)) = parse_accent_expr(content, depth) {
        return (end == content.len()).then_some(value);
    }
    let bytes = content.as_bytes();
    match bytes {
        [b'\\', b'i'] => Some("i".to_string()),
        [b'\\', b'j'] => Some("j".to_string()),
        [b] if b.is_ascii_alphabetic() => Some((*b as char).to_string()),
        _ => None,
    }
}

/// Parses one accent expression at the start of `s` (`\'e`, `\H{o}`,
/// `\v C`, `\'{\i}`, `\d{\i}`): the decomposed string it stands for and
/// the byte index just past it. The outer accent is applied last, so its
/// combining mark goes after the argument's marks (`{\'{\^e}}` is
/// `e` + circumflex + acute).
fn parse_accent_expr(s: &str, depth: usize) -> Option<(String, usize)> {
    if depth > MAX_ACCENT_NESTING {
        return None;
    }
    let bytes = s.as_bytes();
    if bytes.first() != Some(&b'\\') {
        return None;
    }
    let cmd = (*bytes.get(1)? as char).to_string();
    let mark = accent_mark(&cmd)?;
    let start = skip_ascii_ws(bytes, 2);
    let (mut value, end) = if bytes.get(start) == Some(&b'{') {
        let group_end = matching_brace_end(bytes, start)?;
        let inner = accent_arg_value(&s[start + 1..group_end - 1], depth + 1)?;
        (inner, group_end)
    } else if s[start..].starts_with("\\i") {
        ("i".to_string(), start + 2)
    } else if s[start..].starts_with("\\j") {
        ("j".to_string(), start + 2)
    } else if bytes.get(start).is_some_and(u8::is_ascii_alphabetic) {
        (((*bytes.get(start)?) as char).to_string(), start + 1)
    } else {
        return None;
    };
    value.push(mark);
    Some((value, end))
}

/// The Unicode letter a BibTeX special character such as `{\H{o}}`,
/// `{\'{\^e}}` (stacked accents) or `{\ss}` stands for; `None` for
/// anything more complex.
pub fn special_to_unicode(group: &str) -> Option<String> {
    if let Some((c, _)) = TEXT.iter().find(|(_, v)| *v == group) {
        return Some(c.to_string());
    }
    let inner = group.strip_prefix('{')?.strip_suffix('}')?;
    let (value, end) = parse_accent_expr(inner.trim(), 0)?;
    (skip_ascii_ws(inner.trim().as_bytes(), end) == inner.trim().len())
        .then(|| value.nfc().collect())
}
