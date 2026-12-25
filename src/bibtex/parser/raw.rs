//! Exact source scanner: tokenizes BibTeX source keeping the verbatim
//! text of every value piece, then builds the `ScanData` both engines use.

use super::former_keys::{Attached, clean_citation_key, push_comment_blob, with_ids};

use crate::models::{BibDatabase, BibEntry};

use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PieceKind {
    Braced,
    Quoted,
    Number,
    Name,
}

/// One `#`-separated piece of a BibTeX value: its exact source text without
/// delimiters, and the byte offset of its first (delimiter) character.
#[derive(Clone, Copy, Debug)]
struct Piece<'a> {
    kind: PieceKind,
    text: &'a str,
    start: usize,
}

impl Piece<'_> {
    fn is_name(&self) -> bool {
        self.kind == PieceKind::Name
    }

    /// The piece exactly as written in the source.
    fn source(&self) -> String {
        match self.kind {
            PieceKind::Braced => format!("{{{}}}", self.text),
            PieceKind::Quoted => format!("\"{}\"", self.text),
            PieceKind::Number | PieceKind::Name => self.text.to_string(),
        }
    }

    /// The literal text of a value made of this single piece; a braced value
    /// is trimmed like nom-bibtex does.
    fn literal(&self) -> &str {
        match self.kind {
            PieceKind::Braced => self.text.trim(),
            _ => self.text,
        }
    }
}

fn pieces_source(pieces: &[Piece]) -> String {
    pieces
        .iter()
        .map(Piece::source)
        .collect::<Vec<_>>()
        .join(" # ")
}

struct RawField<'a> {
    name: &'a str,
    pieces: Vec<Piece<'a>>,
}

enum RawItem<'a> {
    /// Free text between items; `tight` when no blank line separates it
    /// from the item that follows.
    Text {
        text: &'a str,
        tight: bool,
    },
    Comment(&'a str),
    Preamble(Vec<Piece<'a>>),
    Macro(RawField<'a>),
    Entry {
        entry_type: &'a str,
        key: &'a str,
        fields: Vec<RawField<'a>>,
    },
}

/// Depths beyond which the biblatex crate's own recursion (it expands
/// macros and copies inherited fields per level) becomes superlinear and
/// risks exhausting the stack, which aborts the whole process and cannot
/// be caught. Cyclic graphs are always a risk, at any depth.
const BIBLATEX_MAX_INHERITANCE_DEPTH: usize = 128;
const BIBLATEX_MAX_MACRO_DEPTH: usize = 512;

/// True when `edges` contains a cycle, or a chain longer than
/// `depth_limit` (counted in nodes). Iterative, so very deep graphs are
/// measured without recursing.
fn graph_has_cycle_or_too_deep(edges: &[Vec<usize>], depth_limit: usize) -> bool {
    // 0 = unvisited, 1 = on the current path, 2 = finished.
    let mut state = vec![0u8; edges.len()];
    for root in 0..edges.len() {
        if state[root] != 0 {
            continue;
        }
        state[root] = 1;
        let mut stack: Vec<(usize, usize, usize)> = vec![(root, 0, 1)];
        while let Some(&(node, child_idx, depth)) = stack.last() {
            if child_idx >= edges[node].len() {
                state[node] = 2;
                stack.pop();
                continue;
            }
            if let Some(frame) = stack.last_mut() {
                frame.1 += 1;
            }
            let child = edges[node][child_idx];
            match state[child] {
                1 => return true,
                0 => {
                    if depth + 1 > depth_limit {
                        return true;
                    }
                    state[child] = 1;
                    stack.push((child, 0, depth + 1));
                }
                _ => {}
            }
        }
    }
    false
}

/// `crossref`/`xdata` edges between scanned entries, by folded key.
fn inheritance_edges(entries: &[ScannedEntry]) -> Vec<Vec<usize>> {
    let mut by_key: HashMap<String, Vec<usize>> = HashMap::new();
    for (idx, entry) in entries.iter().enumerate() {
        by_key
            .entry(entry.raw_key.trim().to_lowercase())
            .or_default()
            .push(idx);
    }
    let mut edges: Vec<Vec<usize>> = vec![Vec::new(); entries.len()];
    for (idx, entry) in entries.iter().enumerate() {
        for field in ["crossref", "xdata"] {
            if let Some(value) = entry.fields.get(field) {
                push_value_edges(&mut edges, &by_key, idx, value);
            }
        }
    }
    edges
}

fn push_value_edges(
    edges: &mut [Vec<usize>],
    by_key: &HashMap<String, Vec<usize>>,
    idx: usize,
    value: &str,
) {
    for part in value.split(',') {
        let target = part.trim().trim_matches(|c| c == '{' || c == '"');
        if let Some(targets) = by_key.get(&target.trim().to_lowercase()) {
            for &target_idx in targets {
                if !edges[idx].contains(&target_idx) {
                    edges[idx].push(target_idx);
                }
            }
        }
    }
}

fn is_name_byte(b: u8) -> bool {
    !b.is_ascii_whitespace() && !b"{}()\",=#%@'".contains(&b)
}

/// Source spans parallel to the scanned items (`(0, 0)` for free text).
type ItemSpans = Vec<(usize, usize)>;

/// Byte-level scanner over BibTeX source following nom-bibtex's grammar,
/// but keeping the exact text (and position) of every value piece.
struct Scanner<'a> {
    src: &'a str,
    pos: usize,
    /// Offsets of `@` signs in free text after a `%` on their line: they
    /// are commented out (as biber reads them), not item starts.
    commented_ats: Vec<usize>,
}

impl<'a> Scanner<'a> {
    fn peek(&self) -> Option<u8> {
        self.src.as_bytes().get(self.pos).copied()
    }

    fn skip_ws(&mut self) {
        while self.peek().is_some_and(|b| b.is_ascii_whitespace()) {
            self.pos += 1;
        }
    }

    fn eat(&mut self, byte: u8) -> Option<()> {
        self.skip_ws();
        (self.peek()? == byte).then(|| self.pos += 1)
    }

    fn name(&mut self) -> Option<&'a str> {
        self.skip_ws();
        let start = self.pos;
        while self.peek().is_some_and(is_name_byte) {
            self.pos += 1;
        }
        (self.pos > start).then(|| &self.src[start..self.pos])
    }

    /// Text up to `close` at brace depth zero (the group was opened just
    /// before `pos`); consumes the closing delimiter.
    fn delimited(&mut self, close: u8) -> Option<&'a str> {
        let start = self.pos;
        let mut depth = 0usize;
        for (i, &b) in self.src.as_bytes()[start..].iter().enumerate() {
            if depth == 0 && b == close {
                self.pos = start + i + 1;
                return Some(&self.src[start..start + i]);
            }
            match b {
                b'{' => depth += 1,
                b'}' => depth = depth.checked_sub(1)?,
                _ => {}
            }
        }
        None
    }

    fn piece(&mut self) -> Option<Piece<'a>> {
        self.skip_ws();
        let start = self.pos;
        let (kind, close) = match self.peek()? {
            b'{' => (PieceKind::Braced, b'}'),
            b'"' => (PieceKind::Quoted, b'"'),
            _ => {
                let text = self.name()?;
                let kind = if text.bytes().all(|b| b.is_ascii_digit()) {
                    PieceKind::Number
                } else {
                    PieceKind::Name
                };
                return Some(Piece { kind, text, start });
            }
        };
        self.pos += 1;
        let text = self.delimited(close)?;
        Some(Piece { kind, text, start })
    }

    fn value(&mut self) -> Option<Vec<Piece<'a>>> {
        let mut pieces = vec![self.piece()?];
        loop {
            self.skip_ws();
            if self.peek() != Some(b'#') {
                return Some(pieces);
            }
            self.pos += 1;
            pieces.push(self.piece()?);
        }
    }

    fn field(&mut self) -> Option<RawField<'a>> {
        let name = self.name()?;
        self.eat(b'=')?;
        let pieces = self.value()?;
        Some(RawField { name, pieces })
    }

    fn items(&mut self) -> Option<(Vec<RawItem<'a>>, ItemSpans)> {
        let mut items = Vec::new();
        let mut spans = Vec::new();
        loop {
            let rest = &self.src[self.pos..];
            let Some(at) = self.next_item_start(rest) else {
                push_text_item(&mut items, rest);
                if spans.len() < items.len() {
                    spans.push((0, 0));
                }
                return Some((items, spans));
            };
            push_text_item(&mut items, &rest[..at]);
            if spans.len() < items.len() {
                spans.push((0, 0));
            }
            let item_start = self.pos + at;
            self.pos += at + 1;
            let item = self.item()?;
            spans.push((item_start, self.pos));
            items.push(item);
        }
    }

    /// Offset in `rest` (free text starting at `pos`) of the first `@` not
    /// preceded by a `%` on its line; the skipped ones are recorded.
    fn next_item_start(&mut self, rest: &str) -> Option<usize> {
        let mut from = 0;
        loop {
            let at = from + rest[from..].find('@')?;
            let line_start = rest[..at].rfind('\n').map_or(0, |i| i + 1);
            if !rest[line_start..at].contains('%') {
                return Some(at);
            }
            self.commented_ats.push(self.pos + at);
            from = at + 1;
        }
    }

    fn item(&mut self) -> Option<RawItem<'a>> {
        let kind = self.name()?;
        self.skip_ws();
        let close = match self.peek()? {
            b'{' => b'}',
            b'(' => b')',
            _ => return None,
        };
        self.pos += 1;
        if kind.eq_ignore_ascii_case("comment") {
            if close != b'}' {
                return None;
            }
            return self
                .delimited(b'}')
                .map(|body| RawItem::Comment(body.trim()));
        }
        let item = if kind.eq_ignore_ascii_case("string") {
            RawItem::Macro(self.field()?)
        } else if kind.eq_ignore_ascii_case("preamble") {
            RawItem::Preamble(self.value()?)
        } else {
            return self.entry(kind, close);
        };
        self.eat(close)?;
        Some(item)
    }

    fn entry(&mut self, entry_type: &'a str, close: u8) -> Option<RawItem<'a>> {
        self.skip_ws();
        let comma = self.src[self.pos..].find(',')?;
        let key = &self.src[self.pos..self.pos + comma];
        self.pos += comma + 1;
        let mut fields = Vec::new();
        loop {
            self.skip_ws();
            if self.peek()? == close {
                self.pos += 1;
                return Some(RawItem::Entry {
                    entry_type,
                    key,
                    fields,
                });
            }
            fields.push(self.field()?);
            self.skip_ws();
            match self.peek()? {
                b',' => self.pos += 1,
                b if b == close => {}
                _ => return None,
            }
        }
    }
}

fn push_text_item<'a>(items: &mut Vec<RawItem<'a>>, text: &'a str) {
    let trimmed = text.trim();
    if !trimmed.is_empty() {
        let gap = &text[text.trim_end().len()..];
        let tight = gap.matches('\n').count() <= 1;
        items.push(RawItem::Text {
            text: trimmed,
            tight,
        });
    }
}

/// True when `s` is one `{...}` group spanning the whole string.
fn is_one_braced_group(s: &str) -> bool {
    if !s.starts_with('{') || !s.ends_with('}') {
        return false;
    }
    let mut depth = 0usize;
    for (i, b) in s.bytes().enumerate() {
        match b {
            b'{' => depth += 1,
            b'}' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return i + 1 == s.len();
                }
            }
            _ => {}
        }
    }
    false
}

/// A macro's value in the form `formatter::macro_value_literal` expects.
/// A single literal that would otherwise be misread there (one that is
/// itself fully braced, contains `#`, or is wrapped in quotes) is braced so
/// its text, inner protective braces included, round-trips exactly.
fn macro_value(pieces: &[Piece]) -> String {
    let [piece] = pieces else {
        return pieces_source(pieces);
    };
    // A braced definition keeps its padding: `{Proc. }` concatenated with
    // `#` must still read `Proc. ...`, and the file must keep its text.
    let text = if piece.kind == PieceKind::Braced {
        piece.text
    } else {
        piece.literal()
    };
    let quoted = text.len() >= 2 && text.starts_with('"') && text.ends_with('"');
    if !piece.is_name() && (is_one_braced_group(text) || text.contains('#') || quoted) {
        format!("{{{text}}}")
    } else {
        text.to_string()
    }
}

/// A preamble's text: a single literal as is; a concatenation as source
/// pieces, padded with empty quoted strings so it starts and ends with a
/// quote and the formatter writes it back unchanged.
fn preamble_text(pieces: &[Piece]) -> String {
    let [piece] = pieces else {
        let mut text = pieces_source(pieces);
        if pieces.first().is_some_and(|p| p.kind != PieceKind::Quoted) {
            text.insert_str(0, "\"\" # ");
        }
        if pieces.last().is_some_and(|p| p.kind != PieceKind::Quoted) {
            text.push_str(" # \"\"");
        }
        return text;
    };
    piece.literal().trim().to_string()
}

/// True when the biblatex crate can validate this preamble as written: a
/// single quoted piece whose text has no quote character at all (its
/// preamble parser stops at the first quote, even inside braces).
fn preamble_biblatex_safe(pieces: &[Piece]) -> bool {
    matches!(pieces, [piece] if piece.kind == PieceKind::Quoted && !piece.text.contains('"'))
}

/// One entry occurrence as written in the source.
struct ScannedEntry {
    raw_key: String,
    entry_type: String,
    fields: HashMap<String, String>,
    macro_refs: HashMap<String, String>,
    former_keys: Vec<String>,
    leading_comments: Vec<String>,
}

impl ScannedEntry {
    fn new(entry_type: &str, key: &str, fields: &[RawField], former_keys: Vec<String>) -> Self {
        let mut entry = ScannedEntry {
            raw_key: key.to_string(),
            entry_type: entry_type.to_string(),
            fields: HashMap::new(),
            macro_refs: HashMap::new(),
            former_keys: Vec::new(),
            leading_comments: Vec::new(),
        };
        for field in fields {
            let name = field.name.trim().to_ascii_lowercase();
            if field.pieces.iter().any(Piece::is_name) {
                let raw = pieces_source(&field.pieces);
                entry.macro_refs.insert(name.clone(), raw.clone());
                entry.fields.insert(name, raw);
                continue;
            }
            let value = match field.pieces.as_slice() {
                [piece] => piece.literal().to_string(),
                pieces => pieces.iter().map(|p| p.text).collect(),
            };
            entry.macro_refs.remove(&name);
            entry.fields.insert(name, value);
        }
        entry.former_keys = with_ids(former_keys, &entry.fields);
        entry
    }
}

/// Everything a rewrite must preserve, recovered from the source text: the
/// definitions, preambles and comments in file order, and one record per
/// entry occurrence (so duplicate keys never share each other's data).
#[derive(Default)]
pub(super) struct ScanData {
    pub(super) macros: Vec<(String, String)>,
    pub(super) preambles: Vec<String>,
    /// Source spans of `@preamble` items the biblatex crate cannot
    /// validate as written (see `biblatex_input`).
    preamble_spans: Vec<(usize, usize)>,
    comments: Vec<String>,
    entries: Vec<ScannedEntry>,
    /// Every macro name referenced by an entry, macro or preamble.
    references: std::collections::BTreeSet<String>,
    /// Byte offsets of the opening and closing quote of the first piece of
    /// each `@string` concatenation that starts with a quoted literal.
    quoted_heads: Vec<(usize, usize)>,
    /// Offsets of commented-out `@` signs (see `Scanner::commented_ats`).
    commented_ats: Vec<usize>,
    /// Byte offsets masked to spaces in the validation-only copy passed to
    /// `biblatex`: unescaped `"` inside `{...}` within quoted values (biblatex
    /// does not track brace depth inside `"..."`), and unescaped `$` inside
    /// braced or quoted values (biblatex treats `$` inside `\url{...}` or
    /// prose as an unclosed math delimiter, unlike BibTeX 0.99e and nom).
    biblatex_masked_bytes: Vec<usize>,
}

pub(super) fn scan_source(content: &str) -> Option<ScanData> {
    let mut scanner = Scanner {
        src: content,
        pos: 0,
        commented_ats: Vec::new(),
    };
    let (items, spans) = scanner.items()?;
    let mut data = ScanData {
        commented_ats: scanner.commented_ats,
        ..ScanData::default()
    };
    let mut seen_definitions = std::collections::HashSet::new();
    let mut pending = Attached::default();
    for (i, item) in items.iter().enumerate() {
        match item {
            RawItem::Text { text, tight } => {
                let attach = matches!(items.get(i + 1), Some(RawItem::Entry { .. }));
                pending = push_comment_blob(&mut data.comments, text, attach, *tight);
            }
            RawItem::Comment(body) => {
                push_comment_blob(&mut data.comments, body, false, false);
            }
            RawItem::Preamble(pieces) => {
                if !preamble_biblatex_safe(pieces) {
                    data.preamble_spans.push(spans[i]);
                }
                data.note_references(pieces);
                let text = preamble_text(pieces);
                if !text.is_empty() {
                    data.preambles.push(text);
                }
            }
            RawItem::Macro(field) => data.push_macro(field, &mut seen_definitions),
            RawItem::Entry {
                entry_type,
                key,
                fields,
            } => {
                for field in fields {
                    data.note_references(&field.pieces);
                }
                let attached = std::mem::take(&mut pending);
                let mut entry = ScannedEntry::new(entry_type, key, fields, attached.former_keys);
                entry.leading_comments = attached.leading_comments;
                data.entries.push(entry);
            }
        }
    }
    Some(data)
}

fn odd_preceding_backslashes(bytes: &[u8], offset: usize) -> bool {
    let mut count = 0usize;
    let mut i = offset;
    while i > 0 && bytes[i - 1] == b'\\' {
        count += 1;
        i -= 1;
    }
    count % 2 == 1
}

impl ScanData {
    fn note_references(&mut self, pieces: &[Piece]) {
        for p in pieces {
            if p.is_name() {
                self.references.insert(p.text.to_string());
            } else if matches!(p.kind, PieceKind::Braced | PieceKind::Quoted)
                && (p.text.contains('$') || (p.kind == PieceKind::Quoted && p.text.contains('"')))
            {
                let bytes = p.text.as_bytes();
                for (offset, &b) in bytes.iter().enumerate() {
                    let mask_dquote = p.kind == PieceKind::Quoted && b == b'"';
                    let mask_dollar = b == b'$';
                    if (mask_dquote || mask_dollar) && !odd_preceding_backslashes(bytes, offset) {
                        self.biblatex_masked_bytes.push(p.start + 1 + offset);
                    }
                }
            }
        }
    }

    /// Records a definition; only exact repetitions (same name and same
    /// value) collapse, so differing redefinitions are never dropped.
    fn push_macro(
        &mut self,
        field: &RawField,
        seen: &mut std::collections::HashSet<(String, String)>,
    ) {
        self.note_references(&field.pieces);
        if let [head, _, ..] = field.pieces.as_slice()
            && head.kind == PieceKind::Quoted
        {
            self.quoted_heads
                .push((head.start, head.start + head.text.len() + 1));
        }
        let name = field.name.trim().to_string();
        let value = macro_value(&field.pieces);
        let literal = crate::formatter::macro_value_literal(&value);
        if seen.insert((name.clone(), literal)) {
            self.macros.push((name, value));
        }
    }

    /// The source as nom-bibtex can read it: nom rejects a `@string` value
    /// that starts with a quoted literal followed by `#`, so that first
    /// piece is re-delimited with braces (the data itself comes from the scan).
    /// nom would also start an item at an `@` on a `%` comment line, so
    /// those are blanked.
    pub(super) fn nom_input<'c>(&self, content: &'c str) -> std::borrow::Cow<'c, str> {
        if self.quoted_heads.is_empty() && self.commented_ats.is_empty() {
            return std::borrow::Cow::Borrowed(content);
        }
        let mut bytes = content.as_bytes().to_vec();
        for &(open, close) in &self.quoted_heads {
            bytes[open] = b'{';
            bytes[close] = b'}';
        }
        for &at in &self.commented_ats {
            bytes[at] = b' ';
        }
        // Only ASCII bytes were replaced by ASCII bytes.
        std::borrow::Cow::Owned(String::from_utf8(bytes).unwrap_or_else(|_| content.to_string()))
    }

    /// The source as biblatex can validate it: biblatex rejects references
    /// to undefined macros (and matches names case-sensitively), which BibTeX
    /// and nom accept, so a placeholder definition is appended for every
    /// referenced name without an exact definition. Placeholders exist only
    /// in this validation input and are never part of the parsed data.
    /// The biblatex crate also accepts only a single quoted `@preamble`
    /// piece, so other preamble forms (braced pieces, concatenations) are
    /// replaced by a quoted placeholder here; their syntax is already
    /// validated by the scan and the nom grammar.
    pub(super) fn biblatex_input<'c>(&self, content: &'c str) -> std::borrow::Cow<'c, str> {
        use std::fmt::Write as _;
        let defined: std::collections::HashSet<&str> =
            self.macros.iter().map(|(k, _)| k.as_str()).collect();
        let mut placeholders = String::new();
        for name in &self.references {
            if !defined.contains(name.as_str()) {
                let _ = write!(placeholders, "\n@string{{{name} = {{}}}}");
            }
        }
        if self.preamble_spans.is_empty()
            && placeholders.is_empty()
            && self.biblatex_masked_bytes.is_empty()
        {
            return std::borrow::Cow::Borrowed(content);
        }
        let mut masked_cow = std::borrow::Cow::Borrowed(content);
        if !self.biblatex_masked_bytes.is_empty() {
            let mut bytes = content.as_bytes().to_vec();
            for &at in &self.biblatex_masked_bytes {
                bytes[at] = b' ';
            }
            masked_cow = std::borrow::Cow::Owned(
                String::from_utf8(bytes).unwrap_or_else(|_| content.to_string()),
            );
        }
        let src = masked_cow.as_ref();
        if self.preamble_spans.is_empty() && placeholders.is_empty() {
            return masked_cow;
        }
        let mut text = String::with_capacity(src.len() + placeholders.len());
        let mut pos = 0;
        for &(start, end) in &self.preamble_spans {
            text.push_str(&src[pos..start]);
            text.push_str("@preamble{\"validated\"}");
            pos = end;
        }
        text.push_str(&src[pos..]);
        text.push_str(&placeholders);
        text.push('\n');
        std::borrow::Cow::Owned(text)
    }

    /// True when handing this source to the biblatex crate could recurse
    /// without bound (a cycle in `@string` uses, or in `crossref`/`xdata`
    /// inheritance) or unreasonably deep. The crate expands macros and
    /// inherits fields recursively, so a cycle overflows the stack and
    /// aborts the process; callers fall back to the scan validated by the
    /// nom grammar, which carries the same data.
    pub(super) fn biblatex_recursion_risk(&self) -> bool {
        self.macro_recursion_risk() || self.inheritance_recursion_risk()
    }

    fn macro_recursion_risk(&self) -> bool {
        let mut index_of: HashMap<String, usize> = HashMap::new();
        for (name, _) in &self.macros {
            let folded = name.trim().to_ascii_lowercase();
            if !index_of.contains_key(&folded) {
                let idx = index_of.len();
                index_of.insert(folded, idx);
            }
        }
        let mut edges: Vec<Vec<usize>> = vec![Vec::new(); index_of.len()];
        for (name, value) in &self.macros {
            let Some(&idx) = index_of.get(&name.trim().to_ascii_lowercase()) else {
                continue;
            };
            for dep in crate::models::macro_identifiers_in(value) {
                if let Some(&target) = index_of.get(&dep.to_ascii_lowercase())
                    && !edges[idx].contains(&target)
                {
                    edges[idx].push(target);
                }
            }
        }
        graph_has_cycle_or_too_deep(&edges, BIBLATEX_MAX_MACRO_DEPTH)
    }

    fn inheritance_recursion_risk(&self) -> bool {
        graph_has_cycle_or_too_deep(
            &inheritance_edges(&self.entries),
            BIBLATEX_MAX_INHERITANCE_DEPTH,
        )
    }

    pub(super) fn into_database(self) -> anyhow::Result<BibDatabase> {
        let mut db = BibDatabase::new();
        db.macros = self.macros;
        db.preambles = self.preambles;
        db.comments = self.comments;
        let mut used_keys = std::collections::HashSet::new();
        let mut duplicate_keys = Vec::new();
        for scanned in self.entries {
            let key = clean_citation_key(&scanned.raw_key)?;
            if !used_keys.insert(key.clone()) && !duplicate_keys.contains(&key) {
                duplicate_keys.push(key.clone());
            }
            db.insert(BibEntry {
                key,
                entry_type: scanned.entry_type,
                fields: scanned.fields,
                former_keys: scanned.former_keys,
                macro_refs: scanned.macro_refs,
                leading_comments: scanned.leading_comments,
            });
        }
        for key in duplicate_keys {
            eprintln!("Warning: duplicate citation key '{key}' detected in bibliography");
        }
        Ok(db)
    }
}

#[cfg(test)]
#[path = "raw_tests.rs"]
mod tests;
