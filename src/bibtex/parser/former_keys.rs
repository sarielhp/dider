//! Former-key (`% former-key:`) comments and the free-text comment
//! handling that attaches them (and leading comments) to entries.

use std::collections::HashMap;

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
pub(super) fn aligned_former_keys_map<'k>(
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
    let entry_type = caps.get(1).map_or("", |m| m.as_str());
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

/// Merges biblatex `ids` aliases from `fields` into `former_keys`.
pub(super) fn with_ids(
    mut former_keys: Vec<String>,
    fields: &HashMap<String, String>,
) -> Vec<String> {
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
pub(super) fn clean_citation_key(raw: &str) -> anyhow::Result<String> {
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
pub(super) struct Attached {
    pub(super) former_keys: Vec<String>,
    pub(super) leading_comments: Vec<String>,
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
pub(super) fn push_comment_blob(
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
    if kept.iter().any(is_text) {
        comments.push(shield_former_keys(kept.join("\n").trim()));
    } else {
        for line in kept.iter().map(|l| l.trim()).filter(|l| !l.is_empty()) {
            comments.push(shield_former_keys(line));
        }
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

#[cfg(test)]
#[path = "former_keys_tests.rs"]
mod tests;
