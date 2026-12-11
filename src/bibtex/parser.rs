use crate::models::{BibDatabase, BibEntry};
use anyhow::Context;
use std::collections::HashMap;

pub trait BibParser {
    fn parse(content: &str) -> anyhow::Result<BibDatabase>;
}

pub struct BiblatexAdapter;

pub(crate) fn contains_ascii_case_insensitive(haystack: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() {
        return true;
    }
    if haystack.len() < needle.len() {
        return false;
    }
    haystack
        .windows(needle.len())
        .any(|w| w.eq_ignore_ascii_case(needle))
}

pub(crate) fn has_unquoted_tag_values(content: &str) -> bool {
    let mut parts = content.split('=');
    let _ = parts.next();
    for part in parts {
        let val_trimmed = part.trim_start();
        if let Some(&first) = val_trimmed.as_bytes().first()
            && first.is_ascii_alphabetic()
        {
            return true;
        }
    }
    false
}

pub(crate) fn has_macros_or_metadata(content: &str) -> bool {
    let bytes = content.as_bytes();
    content.contains('%')
        || contains_ascii_case_insensitive(bytes, b"@string")
        || contains_ascii_case_insensitive(bytes, b"@preamble")
        || contains_ascii_case_insensitive(bytes, b"@comment")
        || has_unquoted_tag_values(content)
}

static FORMER_KEY_RE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
    regex::Regex::new(
        r"(?i)^\s*%\s*(?:former[-_ ]keys?|old[-_ ]keys?|previous[-_ ]keys?)\s*:\s*(.+)$",
    )
    .unwrap()
});

static ENTRY_HEADER_RE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
    regex::Regex::new(r"(?i)^\s*@([a-zA-Z]+)\s*[\{\(]\s*([^,\s]+)").unwrap()
});

pub fn is_former_key_comment(line: &str) -> bool {
    FORMER_KEY_RE.is_match(line)
}

pub fn parse_former_keys_from_line(line: &str) -> Option<Vec<String>> {
    let caps = FORMER_KEY_RE.captures(line)?;
    let raw = caps.get(1)?.as_str();
    let keys: Vec<String> = raw
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect();
    if keys.is_empty() { None } else { Some(keys) }
}

/// Former keys per entry occurrence: for each citation key, one list per
/// header with that key, in file order, so duplicate keys do not share (and
/// duplicate) each other's `% former-key:` comments.
pub type FormerKeysMap = HashMap<String, std::collections::VecDeque<Vec<String>>>;

pub fn extract_former_keys_map(content: &str) -> FormerKeysMap {
    let mut map: FormerKeysMap = HashMap::new();
    let mut pending_keys: Vec<String> = Vec::new();
    let mut depth: i64 = 0;

    for line in content.lines() {
        let trimmed = line.trim();
        // Only lines starting at brace depth zero can hold a header or a
        // former-key comment; `@comment{...}` bodies and field values cannot.
        let inside = depth > 0;
        if inside || !trimmed.starts_with('%') {
            depth = (depth + brace_balance(trimmed)).max(0);
        }
        if inside {
            continue;
        }
        if let Some(keys) = parse_former_keys_from_line(trimmed) {
            for k in keys {
                if !pending_keys.contains(&k) {
                    pending_keys.push(k);
                }
            }
        } else if let Some(caps) = ENTRY_HEADER_RE.captures(trimmed) {
            attach_pending_keys_to_header(&caps, &mut pending_keys, &mut map);
        } else if !trimmed.is_empty() && !trimmed.starts_with('%') {
            pending_keys.clear();
        }
    }
    map
}

fn brace_balance(s: &str) -> i64 {
    s.bytes()
        .map(|b| match b {
            b'{' => 1,
            b'}' => -1,
            _ => 0,
        })
        .sum()
}

/// Line-based former keys realigned with the entries actually parsed: when
/// a key's queue length disagrees with its number of entries, every
/// occurrence gets the merged list instead of a shifted one.
fn aligned_former_keys_map<'k>(
    content: &str,
    keys: impl Iterator<Item = &'k str>,
) -> FormerKeysMap {
    let mut map = extract_former_keys_map(content);
    let mut counts: HashMap<&str, usize> = HashMap::new();
    for key in keys {
        *counts.entry(key).or_default() += 1;
    }
    for (key, queue) in &mut map {
        let count = counts.get(key.as_str()).copied().unwrap_or(0);
        if queue.len() == count {
            continue;
        }
        let mut merged: Vec<String> = Vec::new();
        for k in queue.iter().flatten() {
            if !merged.contains(k) {
                merged.push(k.clone());
            }
        }
        *queue = std::iter::repeat_n(merged, count).collect();
    }
    map
}

fn attach_pending_keys_to_header(
    caps: &regex::Captures,
    pending_keys: &mut Vec<String>,
    map: &mut FormerKeysMap,
) {
    let entry_type = caps.get(1).map(|m| m.as_str()).unwrap_or("");
    if entry_type.eq_ignore_ascii_case("comment")
        || entry_type.eq_ignore_ascii_case("string")
        || entry_type.eq_ignore_ascii_case("preamble")
    {
        pending_keys.clear();
        return;
    }
    let Some(entry_key) = caps.get(2) else { return };
    let key = entry_key.as_str().trim().to_string();
    // Record every occurrence, even without former keys, to keep the queue
    // aligned with the order in which entries are later consumed.
    map.entry(key)
        .or_default()
        .push_back(std::mem::take(pending_keys));
}

impl BibParser for BiblatexAdapter {
    /// biblatex only validates the syntax: it expands abbreviations, decodes
    /// accents, folds year/month into `date` and copies crossref parents into
    /// their children, so all data comes from the exact source scan that the
    /// nom engine uses too. Whenever that scan (or nom's grammar) rejects the
    /// input, the nom engine's own result is returned, so both engines always
    /// agree instead of biblatex writing degraded data.
    fn parse(content: &str) -> anyhow::Result<BibDatabase> {
        use biblatex::{Bibliography, ParseErrorKind};

        let Some(scan) = scan_source(content) else {
            return NomAdapter::parse(content);
        };
        let nom_input = scan.nom_input(content);
        if nom_bibtex::Bibtex::raw_parse(&nom_input).is_err() {
            return NomAdapter::parse(content);
        }
        if let Err(e) = Bibliography::parse(&scan.biblatex_input(content)) {
            // The nom fallback keeps every copy and reports each duplicate key.
            if let ParseErrorKind::DuplicateKey(_) = e.kind {
                return NomAdapter::parse(content);
            }
            return Err(anyhow::anyhow!("Biblatex Error: {}", e));
        }
        scan.into_database()
    }
}

/// Source-level metadata recovered from the raw (unexpanded) scan: every
/// `@string` definition in file order and every `@preamble` block.
#[derive(Default)]
pub(crate) struct RawMetadata {
    pub macros: Vec<(String, String)>,
    pub preambles: Vec<String>,
}

/// Merges biblatex `ids` aliases from `fields` into `former_keys`.
fn with_ids(mut former_keys: Vec<String>, fields: &HashMap<String, String>) -> Vec<String> {
    if let Some(ids) = fields.get("ids") {
        for id in ids.split(',') {
            let trimmed = id.trim().to_string();
            if !trimmed.is_empty() && !former_keys.contains(&trimmed) {
                former_keys.push(trimmed);
            }
        }
    }
    former_keys
}

/// Trims a citation key as nom-bibtex delivered it and rejects keys that
/// cannot be real: nom reads everything up to the first comma, so a
/// field-less `@misc{Key}` swallows the following entry's header.
fn clean_citation_key(raw: &str) -> anyhow::Result<String> {
    let key = raw.trim();
    if key.is_empty() {
        anyhow::bail!("NomBibtex Error: empty citation key");
    }
    if key.contains(['}', '@']) || key.chars().any(char::is_whitespace) {
        let shown = key.lines().next().unwrap_or(key);
        anyhow::bail!(
            "NomBibtex Error: malformed citation key '{}': a key cannot contain '}}', '@' or whitespace; \
             an entry without fields must be written as '@type{{key,}}'",
            shown
        );
    }
    if key != raw {
        eprintln!(
            "Warning: citation key '{}' had surrounding whitespace; using '{}'",
            raw, key
        );
    }
    Ok(key.to_string())
}

/// What a free-text blob hands to the entry right after it.
#[derive(Default)]
struct Attached {
    former_keys: Vec<String>,
    leading_comments: Vec<String>,
}

/// nom-bibtex returns all free text between two entries as one blob. A run
/// of `%` comment lines is split into one comment per line so that merges and
/// re-formatting see stable, line-granular items instead of growing blobs;
/// any other free text (or `@comment{...}` body) is kept whole.
///
/// With `attach`, the `% former-key:` lines after the blob's last free-text
/// line belong to the entry that follows: they are returned instead of kept.
/// Every other former-key line is an ordinary comment and survives. With
/// `tight` as well (no blank line before the entry), the final unbroken run
/// of `%` lines is returned as the entry's leading comments.
fn push_comment_blob(
    comments: &mut Vec<String>,
    blob: &str,
    attach: bool,
    tight: bool,
) -> Attached {
    let lines: Vec<&str> = blob.trim().lines().collect();
    let is_text = |l: &&str| !l.trim().is_empty() && !l.trim().starts_with('%');
    let tail_start = if attach {
        lines.iter().rposition(is_text).map_or(0, |i| i + 1)
    } else {
        lines.len()
    };
    let lead_start = if attach && tight {
        lines[tail_start..]
            .iter()
            .rposition(|l| l.trim().is_empty())
            .map_or(tail_start, |i| tail_start + i + 1)
    } else {
        lines.len()
    };
    let mut attached = Attached::default();
    let mut kept: Vec<&str> = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        match parse_former_keys_from_line(line.trim()) {
            Some(keys) if i >= tail_start => push_new_keys(&mut attached.former_keys, keys),
            _ if i >= lead_start => attached.leading_comments.push(line.trim().to_string()),
            _ => kept.push(line),
        }
    }
    if !kept.iter().any(is_text) {
        for line in kept.iter().map(|l| l.trim()).filter(|l| !l.is_empty()) {
            comments.push(shield_former_keys(line));
        }
    } else {
        comments.push(shield_former_keys(kept.join("\n").trim()));
    }
    attached
}

fn push_new_keys(list: &mut Vec<String>, keys: Vec<String>) {
    for k in keys {
        if !list.contains(&k) {
            list.push(k);
        }
    }
}

/// A comment holding a `% former-key:` line that belongs to no entry is
/// kept inside `@comment{...}`, so re-formatting can never place it right
/// before an entry and silently attach it there.
fn shield_former_keys(text: &str) -> String {
    let orphan = text.lines().any(|l| is_former_key_comment(l.trim()));
    if orphan && brace_balance(text) == 0 {
        format!("@comment{{{text}}}")
    } else {
        text.to_string()
    }
}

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
struct ScanData {
    macros: Vec<(String, String)>,
    preambles: Vec<String>,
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
}

fn scan_source(content: &str) -> Option<ScanData> {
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

impl ScanData {
    fn note_references(&mut self, pieces: &[Piece]) {
        for p in pieces.iter().filter(|p| p.is_name()) {
            self.references.insert(p.text.to_string());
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
    fn nom_input<'c>(&self, content: &'c str) -> std::borrow::Cow<'c, str> {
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
    fn biblatex_input<'c>(&self, content: &'c str) -> std::borrow::Cow<'c, str> {
        let defined: std::collections::HashSet<&str> =
            self.macros.iter().map(|(k, _)| k.as_str()).collect();
        let mut placeholders = String::new();
        for name in &self.references {
            if !defined.contains(name.as_str()) {
                placeholders.push_str(&format!("\n@string{{{name} = {{}}}}"));
            }
        }
        if self.preamble_spans.is_empty() && placeholders.is_empty() {
            return std::borrow::Cow::Borrowed(content);
        }
        let mut text = String::with_capacity(content.len() + placeholders.len());
        let mut pos = 0;
        for &(start, end) in &self.preamble_spans {
            text.push_str(&content[pos..start]);
            text.push_str("@preamble{\"validated\"}");
            pos = end;
        }
        text.push_str(&content[pos..]);
        text.push_str(&placeholders);
        text.push('\n');
        std::borrow::Cow::Owned(text)
    }

    fn into_database(self) -> anyhow::Result<BibDatabase> {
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

pub struct NomAdapter;

impl NomAdapter {
    /// Raw-scans `content` without expanding macros. Returns `None` when the
    /// scan rejects the input so callers can fall back to other data.
    /// Every `@string` definition is kept in file order; only exact
    /// repetitions (same name and same value) are collapsed, so differing
    /// redefinitions survive and no macro is ever silently dropped.
    pub(crate) fn extract_raw_metadata(
        content: &str,
        _variables: &HashMap<String, String>,
    ) -> Option<RawMetadata> {
        if !has_macros_or_metadata(content) {
            return Some(RawMetadata::default());
        }
        let scan = scan_source(content)?;
        Some(RawMetadata {
            macros: scan.macros,
            preambles: scan.preambles,
        })
    }

    /// Engine-only data for input nom accepts but the exact scan does not:
    /// macros are expanded and unordered, so a warning is printed.
    fn parse_engine_data(content: &str, bib: &nom_bibtex::Bibtex) -> anyhow::Result<BibDatabase> {
        eprintln!(
            "Warning: could not read the exact source structure; macro references may be expanded"
        );
        let mut db = BibDatabase::new();
        let mut vars: Vec<(String, String)> = bib
            .variables()
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        vars.sort();
        db.macros = vars;
        for p in bib.preambles() {
            let trimmed = p.trim();
            if !trimmed.is_empty() {
                db.preambles.push(trimmed.to_string());
            }
        }
        for c in bib.comments() {
            push_comment_blob(&mut db.comments, c, true, false);
        }
        let mut former_keys_map = aligned_former_keys_map(
            content,
            bib.bibliographies().iter().map(|e| e.citation_key().trim()),
        );
        for entry in bib.bibliographies() {
            let key = clean_citation_key(entry.citation_key())?;
            let fields: HashMap<String, String> = entry
                .tags()
                .iter()
                .map(|(k, v)| (k.trim().to_ascii_lowercase(), v.to_string()))
                .collect();
            let former = former_keys_map
                .get_mut(&key)
                .and_then(std::collections::VecDeque::pop_front)
                .unwrap_or_default();
            db.insert(BibEntry {
                former_keys: with_ids(former, &fields),
                key,
                entry_type: entry.entry_type().to_string(),
                fields,
                macro_refs: HashMap::new(),
                leading_comments: Vec::new(),
            });
        }
        Ok(db)
    }
}

impl BibParser for NomAdapter {
    /// nom-bibtex validates the syntax; the data comes from the exact source
    /// scan, which keeps every macro reference, concatenation piece and
    /// comment verbatim and per entry occurrence. With a successful scan
    /// the raw (unexpanded) grammar validates: the expanding parse would
    /// reject undefined or differently-cased macro references (e.g. in
    /// `@preamble` values) that the scan preserves verbatim.
    fn parse(content: &str) -> anyhow::Result<BibDatabase> {
        use nom_bibtex::Bibtex;
        let scan = scan_source(content);
        let nom_input = match &scan {
            Some(scan) => scan.nom_input(content),
            None => std::borrow::Cow::Borrowed(content),
        };
        if scan.is_some() {
            Bibtex::raw_parse(&nom_input).map_err(|e| anyhow::anyhow!("NomBibtex Error: {}", e))?;
        }
        match scan {
            Some(scan) => scan.into_database(),
            None => {
                let bib = Bibtex::parse(&nom_input)
                    .map_err(|e| anyhow::anyhow!("NomBibtex Error: {}", e))?;
                Self::parse_engine_data(content, &bib)
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Engine {
    Biblatex,
    #[default]
    Nom,
    Auto,
}

static CONFIGURED_ENGINE: std::sync::OnceLock<Engine> = std::sync::OnceLock::new();

pub fn set_engine(engine: Engine) {
    let _ = CONFIGURED_ENGINE.set(engine);
}

pub fn active_engine() -> Engine {
    if let Some(&engine) = CONFIGURED_ENGINE.get() {
        return engine;
    }
    match std::env::var("DIDER_PARSER") {
        Ok(val) if !val.trim().is_empty() => match Engine::from_str(&val) {
            Ok(e) => e,
            Err(e) => {
                eprintln!("Warning: {} Defaulting to nom engine.", e);
                Engine::default()
            }
        },
        _ => Engine::default(),
    }
}

impl std::str::FromStr for Engine {
    type Err = anyhow::Error;

    fn from_str(engine: &str) -> anyhow::Result<Self> {
        match engine.to_lowercase().trim() {
            "biblatex" => Ok(Engine::Biblatex),
            "nom" | "nom-bibtex" | "nom_bibtex" => Ok(Engine::Nom),
            "auto" | "dual" => Ok(Engine::Auto),
            _ => Err(anyhow::anyhow!(
                "Unknown parser engine '{}'. Use 'biblatex', 'nom', or 'auto'.",
                engine
            )),
        }
    }
}

impl Engine {
    #[allow(clippy::should_implement_trait)]
    pub fn from_str(engine: &str) -> anyhow::Result<Self> {
        <Self as std::str::FromStr>::from_str(engine)
    }

    pub fn parse(&self, content: &str) -> anyhow::Result<BibDatabase> {
        match self {
            Engine::Biblatex => BiblatexAdapter::parse(content),
            Engine::Nom => NomAdapter::parse(content),
            Engine::Auto => match BiblatexAdapter::parse(content) {
                Ok(db) => Ok(db),
                Err(_) => NomAdapter::parse(content),
            },
        }
    }
}

pub fn parse_bib(content: &str) -> anyhow::Result<BibDatabase> {
    parse_bib_with_hint(content, None)
}

/// Parses BibTeX source. The source is first passed through
/// [`crate::source_cleanup::clean_entries`], so comments inside entries,
/// repeated fields and values missing their outer braces never make a
/// file unreadable; a one-line note on stderr says when that changed
/// anything.
pub fn parse_bib_with_hint(content: &str, file_hint: Option<&str>) -> anyhow::Result<BibDatabase> {
    let (cleaned, report) = crate::source_cleanup::clean_entries(content);
    if let Some(note) = report.note() {
        eprintln!(
            "Note: {}{note}; run 'dider bibfile fix' for details",
            file_hint.map(|f| format!("{f}: ")).unwrap_or_default()
        );
    }
    match active_engine().parse(&cleaned) {
        Ok(db) => Ok(db),
        Err(e) => {
            if let Some(diag) = crate::diagnostics::diagnose_bib_syntax(content, file_hint) {
                Err(anyhow::anyhow!("{diag}"))
            } else {
                Err(e)
            }
        }
    }
}

/// Reads and parses a BibTeX file from disk, automatically propagating the path
/// as a diagnostic hint for syntax error reporting.
pub fn load_bib_file(path: impl AsRef<std::path::Path>) -> anyhow::Result<BibDatabase> {
    let path = path.as_ref();
    let content = std::fs::read_to_string(path)
        .with_context(|| format!("failed to read bib file '{}'", path.display()))?;
    let path_str = path.to_string_lossy();
    parse_bib_with_hint(&content, Some(&path_str))
}

#[cfg(test)]
#[path = "parser_tests.rs"]
mod tests;
