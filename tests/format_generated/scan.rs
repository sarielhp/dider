//! Independent source scan (adapted from `tests/format_invariants.rs`):
//! extracts `@string` definitions, `@preamble` bodies, entry keys, and
//! bare macro references without using the parser under test.

// ----- Independent source scan (adapted from format_invariants.rs) -----

#[derive(Default)]
pub(super) struct SourceScan {
    pub(super) strings: Vec<(String, String)>,
    pub(super) preambles: Vec<String>,
    pub(super) entry_keys: Vec<String>,
    /// Lowercased bare macro names referenced by `@string` values,
    /// `@preamble` bodies, and entry fields (numeric bare words excluded).
    pub(super) bare_refs: Vec<String>,
}

fn is_name_byte(b: u8) -> bool {
    !b.is_ascii_whitespace() && !b"{}()\",=#%@'".contains(&b)
}

fn commented_out(text: &str, at: usize) -> bool {
    let start = text[..at].rfind('\n').map_or(0, |i| i + 1);
    text[start..at].contains('%')
}

fn item_end(bytes: &[u8], open: usize, close: u8) -> Option<usize> {
    let mut depth = 0usize;
    for (i, &b) in bytes.iter().enumerate().skip(open + 1) {
        match b {
            b'{' => depth += 1,
            b'}' => {
                if close == b'}' && depth == 0 {
                    return Some(i);
                }
                depth = depth.saturating_sub(1);
            }
            b')' if close == b')' && depth == 0 => return Some(i),
            _ => {}
        }
    }
    None
}

fn matching_brace(bytes: &[u8], open: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (i, &b) in bytes.iter().enumerate().skip(open) {
        match b {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
    }
    None
}

#[derive(Clone, Copy, PartialEq)]
enum PieceKind {
    Braced,
    Quoted,
    Bare,
}

fn skip_ws(bytes: &[u8], mut pos: usize) -> usize {
    while bytes.get(pos).is_some_and(u8::is_ascii_whitespace) {
        pos += 1;
    }
    pos
}

fn parse_pieces(value: &str) -> Vec<(PieceKind, String)> {
    let bytes = value.as_bytes();
    let mut pieces = Vec::new();
    let mut pos = 0usize;
    loop {
        pos = skip_ws(bytes, pos);
        let Some(piece) = read_piece(bytes, value, pos) else {
            return pieces;
        };
        let (next, kind_text) = piece;
        pieces.push(kind_text);
        pos = skip_ws(bytes, next);
        if bytes.get(pos) != Some(&b'#') {
            return pieces;
        }
        pos += 1;
    }
}

fn read_piece(bytes: &[u8], value: &str, pos: usize) -> Option<(usize, (PieceKind, String))> {
    match *bytes.get(pos)? {
        b'{' => {
            let close = matching_brace(bytes, pos)?;
            Some((
                close + 1,
                (PieceKind::Braced, value[pos + 1..close].to_string()),
            ))
        }
        b'"' => {
            let close = quoted_end(bytes, pos)?;
            Some((
                close + 1,
                (PieceKind::Quoted, value[pos + 1..close].to_string()),
            ))
        }
        _ => {
            let mut end = pos;
            while bytes
                .get(end)
                .is_some_and(|&b| !b.is_ascii_whitespace() && b != b'#')
            {
                end += 1;
            }
            (end > pos).then(|| (end, (PieceKind::Bare, value[pos..end].to_string())))
        }
    }
}

fn quoted_end(bytes: &[u8], open: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (i, &b) in bytes.iter().enumerate().skip(open + 1) {
        match b {
            b'{' => depth += 1,
            b'}' => depth = depth.saturating_sub(1),
            b'"' if depth == 0 => return Some(i),
            _ => {}
        }
    }
    None
}

pub(super) fn normalized_string_value(value: &str) -> String {
    let pieces = parse_pieces(value);
    if pieces.len() == 1 {
        return pieces[0].1.trim().to_string();
    }
    pieces
        .iter()
        .map(|(kind, text)| match kind {
            PieceKind::Braced => format!("{{{}}}", text.trim()),
            PieceKind::Quoted => format!("\"{text}\""),
            PieceKind::Bare => text.clone(),
        })
        .collect::<Vec<_>>()
        .join("#")
}

fn preamble_core(body: &str) -> String {
    parse_pieces(body)
        .iter()
        .map(|(kind, text)| match kind {
            PieceKind::Braced => text.trim().to_string(),
            _ => text.clone(),
        })
        .collect()
}

fn string_definition(body: &str) -> Option<(String, String)> {
    let value = string_value_slice(body)?;
    let eq = body.len() - value.len() - 1;
    let name = body[..eq].trim().to_string();
    (!name.is_empty()).then(|| (name.to_ascii_lowercase(), normalized_string_value(value)))
}

fn string_value_slice(body: &str) -> Option<&str> {
    let bytes = body.as_bytes();
    let mut depth = 0usize;
    for (i, &b) in bytes.iter().enumerate() {
        match b {
            b'{' => depth += 1,
            b'}' => depth = depth.saturating_sub(1),
            b'=' if depth == 0 => return Some(&body[i + 1..]),
            _ => {}
        }
    }
    None
}

/// Bare (non-numeric) macro names in a `#`-separated value, lowercased.
fn bare_refs_in_value(value: &str) -> Vec<String> {
    parse_pieces(value)
        .into_iter()
        .filter_map(|(kind, text)| match kind {
            PieceKind::Bare if !text.bytes().all(|b| b.is_ascii_digit()) => {
                Some(text.to_ascii_lowercase())
            }
            _ => None,
        })
        .collect()
}

/// Bare macro names in one entry field value starting at `pos` in the
/// entry body; advances `pos` past the value.
fn value_bare_refs(bytes: &[u8], value: &str, pos: &mut usize) -> Vec<String> {
    let mut refs = Vec::new();
    loop {
        *pos = skip_ws(bytes, *pos);
        match bytes.get(*pos) {
            Some(b'{') => match matching_brace(bytes, *pos) {
                Some(close) => *pos = close + 1,
                None => return refs,
            },
            Some(b'"') => match quoted_end(bytes, *pos) {
                Some(close) => *pos = close + 1,
                None => return refs,
            },
            Some(_) => {
                let start = *pos;
                while bytes
                    .get(*pos)
                    .is_some_and(|&b| !b.is_ascii_whitespace() && b != b'#' && b != b',')
                {
                    *pos += 1;
                }
                if *pos > start {
                    let token = &value[start..*pos];
                    if !token.bytes().all(|b| b.is_ascii_digit()) {
                        refs.push(token.to_ascii_lowercase());
                    }
                }
            }
            None => return refs,
        }
        *pos = skip_ws(bytes, *pos);
        if bytes.get(*pos) == Some(&b'#') {
            *pos += 1;
        } else {
            return refs;
        }
    }
}

/// Bare macro names in every field of an entry body (`key, f = v, ...`).
fn entry_bare_refs(body: &str) -> Vec<String> {
    let bytes = body.as_bytes();
    let Some(comma) = body.find(',') else {
        return Vec::new();
    };
    let mut pos = comma + 1;
    let mut refs = Vec::new();
    while pos < bytes.len() {
        pos = skip_ws(bytes, pos);
        if bytes.get(pos) == Some(&b',') {
            pos += 1;
            continue;
        }
        let name_start = pos;
        while bytes.get(pos).is_some_and(|&b| is_name_byte(b)) {
            pos += 1;
        }
        if pos == name_start {
            break;
        }
        pos = skip_ws(bytes, pos);
        if bytes.get(pos) != Some(&b'=') {
            break;
        }
        pos += 1;
        refs.extend(value_bare_refs(bytes, body, &mut pos));
    }
    refs
}

fn record_item(scan: &mut SourceScan, kind: &str, body: &str, close: u8) {
    match kind {
        "string" => {
            if let Some(def) = string_definition(body) {
                scan.strings.push(def);
            }
            if let Some(value) = string_value_slice(body) {
                scan.bare_refs.extend(bare_refs_in_value(value));
            }
        }
        "preamble" => {
            let core = preamble_core(body).trim().to_string();
            if !core.is_empty() {
                scan.preambles.push(core);
            }
            scan.bare_refs.extend(bare_refs_in_value(body));
        }
        "comment" => {}
        _ => {
            let key = body
                .split(|c| c == ',' || c == char::from(close))
                .next()
                .unwrap_or("")
                .trim();
            if !key.is_empty() {
                scan.entry_keys.push(key.to_string());
            }
            scan.bare_refs.extend(entry_bare_refs(body));
        }
    }
}

pub(super) fn scan_source(text: &str) -> SourceScan {
    let bytes = text.as_bytes();
    let mut scan = SourceScan::default();
    let mut pos = 0usize;
    while let Some(rel) = text[pos..].find('@') {
        let at = pos + rel;
        pos = at + 1;
        if commented_out(text, at) {
            continue;
        }
        let Some((kind, open, close)) = item_header(bytes, at) else {
            continue;
        };
        let Some(end) = item_end(bytes, open, close) else {
            break;
        };
        record_item(&mut scan, &kind, &text[open + 1..end], close);
        pos = end + 1;
    }
    scan
}

fn item_header(bytes: &[u8], at: usize) -> Option<(String, usize, u8)> {
    let mut pos = at + 1;
    let start = pos;
    while bytes.get(pos).is_some_and(|&b| is_name_byte(b)) {
        pos += 1;
    }
    if pos == start {
        return None;
    }
    let kind = std::str::from_utf8(&bytes[start..pos])
        .ok()?
        .to_ascii_lowercase();
    let open = skip_ws(bytes, pos);
    let close = match bytes.get(open) {
        Some(b'{') => b'}',
        Some(b'(') => b')',
        _ => return None,
    };
    Some((kind, open, close))
}
