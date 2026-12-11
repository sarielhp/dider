use crate::models::{BibDatabase, BibEntry};

const INDENT: &str = "  ";
const FIELD_WIDTH: usize = 12;
const WRAP_COLUMN: usize = 78;

const PREFERRED_ORDER: &[&str] = &[
    "author",
    "title",
    "year",
    "journal",
    "booktitle",
    "school",
    "howpublished",
    "type",
    "volume",
    "number",
    "pages",
    "doi",
    "url",
    "publisher",
    "editor",
    "series",
    "edition",
    "chapter",
    "address",
    "month",
    "note",
    "key",
    "isbn",
    "issn",
    "archiveprefix",
    "eprint",
    "primaryclass",
    "zbl",
    "mrnumber",
];

const DIDER_ORDER: &[&str] = &[
    "dider_note",
    "dider_verified",
    "dider_audit",
    "dider_update",
    "dider_en",
    "dider_enriched",
];

const NUMERIC_FIELDS: &[&str] = &["year", "volume", "number"];

fn braces_balanced(s: &str) -> bool {
    let mut d = 0i32;
    for c in s.chars() {
        match c {
            '{' => d += 1,
            '}' => {
                d -= 1;
                if d < 0 {
                    return false;
                }
            }
            _ => {}
        }
    }
    d == 0
}

pub fn format_bibliography(bib: &BibDatabase) -> String {
    format_bibliography_with_options(bib, true)
}

pub fn format_bibliography_with_options(bib: &BibDatabase, prune_junk_fields: bool) -> String {
    let mut parts = Vec::new();
    format_comments(&bib.comments, &mut parts);
    format_preambles(&bib.preambles, &mut parts);
    format_macros(&bib.macros, &mut parts);

    let shortcuts = crate::shortcut_registry::ShortcutRegistry::load(None);

    for entry in bib.iter() {
        parts.push(format_entry_internal(
            entry,
            &bib.macros,
            &shortcuts,
            prune_junk_fields,
        ));
    }

    if parts.is_empty() {
        String::new()
    } else {
        parts.join("\n\n") + "\n"
    }
}

pub(crate) fn format_comments(comments: &[String], parts: &mut Vec<String>) {
    for comment in comments {
        let comment = comment.trim();
        if comment.is_empty() {
            continue;
        }
        if comment.starts_with('%')
            || comment.get(..9).is_some_and(|p| {
                p.eq_ignore_ascii_case("@comment{") || p.eq_ignore_ascii_case("@comment(")
            })
        {
            parts.push(comment.to_string());
        } else if braces_balanced(comment) {
            parts.push(format!("@comment{{{}}}", comment));
        } else {
            for l in comment.lines() {
                parts.push(format!("% {}", l));
            }
        }
    }
}

/// Writes preambles in the standard quoted form `@preamble{"..."}`, which
/// every engine (including biblatex) can read back. A text that itself
/// contains a double quote, or that is already a braced block or a `#`
/// concatenation of quoted pieces, is emitted in a form that stays valid.
pub(crate) fn format_preambles(preambles: &[String], parts: &mut Vec<String>) {
    for p in preambles {
        let p = p.trim();
        if p.is_empty() {
            continue;
        }
        let body = if is_fully_braced(p) || (p.starts_with('"') && p.ends_with('"')) {
            p.to_string()
        } else if has_top_level_quote(p) {
            format!("{{{}}}", p)
        } else {
            format!("\"{}\"", p)
        };
        parts.push(format!("@preamble{{{}}}", body));
    }
}

/// True when `s` contains a `"` outside of any `{...}` group; such a text
/// cannot be written as a quoted BibTeX string (quotes inside braces are fine).
fn has_top_level_quote(s: &str) -> bool {
    let mut depth = 0i32;
    for c in s.chars() {
        match c {
            '{' => depth += 1,
            '}' => depth = (depth - 1).max(0),
            '"' if depth == 0 => return true,
            _ => {}
        }
    }
    false
}

/// Canonical textual form of a `@string` value as it is written out; the
/// parser also uses it to recognise repeated definitions that differ only
/// in delimiters (`{X}` vs `"X"`), keeping formatting idempotent.
pub(crate) fn macro_value_literal(v: &str) -> String {
    if is_fully_braced(v) || v.contains('#') {
        v.to_string()
    } else if v.len() >= 2 && v.starts_with('"') && v.ends_with('"') {
        format!("{{{}}}", &v[1..v.len() - 1])
    } else {
        format!("{{{}}}", v)
    }
}

pub(crate) fn format_macros(macros: &[(String, String)], parts: &mut Vec<String>) {
    for (k, v) in macros {
        parts.push(format!("@string{{{} = {}}}", k, macro_value_literal(v)));
    }
}

pub fn format_entry(entry: &BibEntry) -> String {
    let shortcuts = crate::shortcut_registry::ShortcutRegistry::load(None);
    format_entry_internal(entry, &[], &shortcuts, true)
}

pub fn print_bibtex(s: &str) {
    use std::io::IsTerminal;
    if std::io::stdout().is_terminal() {
        if try_print_tool(s, "bat").is_ok() || try_print_tool(s, "batcat").is_ok() {
            return;
        }
        println!("{}", colorize_bibtex(s));
    } else {
        print!("{}", s);
        if !s.ends_with('\n') {
            println!();
        }
    }
}

fn try_print_tool(text: &str, tool: &str) -> anyhow::Result<()> {
    let mut child = std::process::Command::new(tool)
        .arg("-l")
        .arg("bibtex")
        .arg("--color=always")
        .arg("--style=plain")
        .arg("--paging=never")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::inherit())
        .stderr(std::process::Stdio::null())
        .spawn()?;
    if let Some(mut stdin) = child.stdin.take() {
        use std::io::Write;
        let _ = stdin.write_all(text.as_bytes());
    }
    let status = child.wait()?;
    if status.success() {
        Ok(())
    } else {
        anyhow::bail!("tool failed")
    }
}

pub fn colorize_bibtex(raw: &str) -> String {
    let mut out = Vec::new();
    for line in raw.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with('%') || trimmed.starts_with("@comment") {
            out.push(format!("\x1b[2;37m{}\x1b[0m", line));
        } else if trimmed.starts_with('@') && trimmed.contains('{') {
            out.push(colorize_entry_header(line));
        } else if line.contains(" = ") {
            out.push(colorize_field_line(line));
        } else if trimmed == "}" {
            let indent = &line[..line.len() - trimmed.len()];
            out.push(format!("{}\x1b[1;33m}}\x1b[0m", indent));
        } else {
            out.push(line.to_string());
        }
    }
    out.join("\n")
}

fn colorize_entry_header(line: &str) -> String {
    let trimmed = line.trim_start();
    let indent = &line[..line.len() - trimmed.len()];
    if let Some(brace_pos) = trimmed.find('{') {
        let entry_type = &trimmed[..brace_pos];
        let rest = &trimmed[brace_pos + 1..];
        let (key, trailing) = if let Some(comma_pos) = rest.find(',') {
            (&rest[..comma_pos], &rest[comma_pos..])
        } else {
            (rest, "")
        };
        format!(
            "{}\x1b[1;35m{}\x1b[0m\x1b[1;33m{{\x1b[0m\x1b[1;32m{}\x1b[0m{}",
            indent, entry_type, key, trailing
        )
    } else {
        line.to_string()
    }
}

fn colorize_field_line(line: &str) -> String {
    if let Some(eq_pos) = line.find(" = ") {
        let field_part = &line[..eq_pos];
        let val_part = &line[eq_pos + 3..];
        let trimmed_field = field_part.trim_start();
        let indent = &field_part[..field_part.len() - trimmed_field.len()];
        let (val_colored, trailing_comma) = if let Some(stripped) = val_part.strip_suffix(',') {
            (stripped, ",")
        } else {
            (val_part, "")
        };
        let val_display = if val_colored.starts_with('{') && val_colored.ends_with('}') {
            let inner = &val_colored[1..val_colored.len() - 1];
            format!(
                "\x1b[1;33m{{\x1b[0m\x1b[37m{}\x1b[0m\x1b[1;33m}}\x1b[0m",
                inner
            )
        } else if val_colored.starts_with('"') && val_colored.ends_with('"') {
            format!("\x1b[32m{}\x1b[0m", val_colored)
        } else {
            format!("\x1b[1;34m{}\x1b[0m", val_colored)
        };
        format!(
            "{}\x1b[1;36m{}\x1b[0m \x1b[33m=\x1b[0m {}{}",
            indent, trimmed_field, val_display, trailing_comma
        )
    } else {
        line.to_string()
    }
}

pub fn format_entry_internal(
    entry: &BibEntry,
    macros: &[(String, String)],
    shortcuts: &crate::shortcut_registry::ShortcutRegistry,
    prune_junk_fields: bool,
) -> String {
    let mut lines: Vec<String> = entry.leading_comments.clone();
    for fk in &entry.former_keys {
        if fk != &entry.key {
            lines.push(format!("% former-key: {}", fk));
        }
    }
    lines.push(format!(
        "@{}{{{},",
        entry.entry_type.to_ascii_lowercase(),
        entry.key
    ));

    let ordered_fields = sort_fields(entry, prune_junk_fields);
    for (idx, field_name) in ordered_fields.iter().enumerate() {
        let Some(val) = entry.fields.get(*field_name) else {
            continue;
        };
        let is_macro_ref = entry.is_macro_reference(field_name);
        let val_str = format_field_value_opts(field_name, val, macros, shortcuts, is_macro_ref);
        let is_last = idx == ordered_fields.len() - 1;
        lines.push(format_field_line(field_name, &val_str, is_last));
    }

    lines.push("}".to_string());
    lines.join("\n")
}

fn is_excluded_field(name: &str) -> bool {
    const EXCLUDED: &[&str] = &["keyent", "timestamp", "bibsource", "biburl"];
    EXCLUDED.iter().any(|&x| name.eq_ignore_ascii_case(x))
}

fn field_sort_key(name: &str) -> (u8, usize, &str, usize) {
    // `<field>_alt`, `<field>_alt2`, ... sort right after their base field.
    let (base, alt_index) = crate::alt_fields::alt_base(name).unwrap_or((name, 0));
    let lower = base.to_ascii_lowercase();
    if lower.starts_with("dider_") {
        let dider_idx = DIDER_ORDER
            .iter()
            .position(|&d| lower == d)
            .unwrap_or(usize::MAX);
        (2, dider_idx, base, alt_index)
    } else if let Some(pos) = PREFERRED_ORDER
        .iter()
        .position(|&candidate| lower == candidate)
    {
        (0, pos, base, alt_index)
    } else {
        (1, 0, base, alt_index)
    }
}

fn sort_fields(entry: &BibEntry, prune_junk_fields: bool) -> Vec<&String> {
    let mut fields: Vec<&String> = entry
        .fields
        .keys()
        .filter(|name| !prune_junk_fields || !is_excluded_field(name))
        .collect();

    fields.sort_by_key(|name| field_sort_key(name));
    fields
}

fn is_fully_braced(s: &str) -> bool {
    if !s.starts_with('{') || !s.ends_with('}') {
        return false;
    }
    let mut depth = 0;
    for (byte_idx, c) in s.char_indices() {
        match c {
            '{' => depth += 1,
            '}' => {
                if depth == 0 {
                    return false;
                }
                depth -= 1;
                if depth == 0 && byte_idx + c.len_utf8() < s.len() {
                    return false;
                }
            }
            _ => {}
        }
    }
    depth == 0
}

const BUILTIN_MACROS: &[&str] = &[
    "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
];

use crate::models::MACRO_ELIGIBLE_FIELDS;

const FULL_MONTH_NAMES: &[&str] = &[
    "january",
    "february",
    "march",
    "april",
    "may",
    "june",
    "july",
    "august",
    "september",
    "october",
    "november",
    "december",
];

/// Maps a month literal to its builtin BibTeX macro: the three-letter
/// abbreviation in any case (`Jul`, `JUL`) or the full English name
/// (`July`). Anything else (`Summer`, `7--8`) is not a month macro.
fn builtin_month(s: &str) -> Option<&'static str> {
    let lower = s.trim().trim_end_matches('.').to_ascii_lowercase();
    BUILTIN_MACROS
        .iter()
        .position(|m| *m == lower)
        .or_else(|| FULL_MONTH_NAMES.iter().position(|m| *m == lower))
        .map(|idx| BUILTIN_MACROS[idx])
}

fn strip_field_delimiters(s: &str) -> &str {
    let trimmed = s.trim();
    if trimmed.len() >= 2
        && ((trimmed.starts_with('{') && trimmed.ends_with('}'))
            || (trimmed.starts_with('"') && trimmed.ends_with('"')))
    {
        trimmed[1..trimmed.len() - 1].trim()
    } else {
        trimmed
    }
}

fn resolve_macro_field(
    field_name: &str,
    raw: &str,
    macros: &[(String, String)],
    shortcuts: &crate::shortcut_registry::ShortcutRegistry,
) -> Option<String> {
    let is_macro_eligible = MACRO_ELIGIBLE_FIELDS
        .iter()
        .any(|&f| field_name.eq_ignore_ascii_case(f));

    let inner = strip_field_delimiters(raw);

    // 1. Month field builtins (`jul`, `Jul`, `July` -> `jul`); any other
    //    literal stays a braced literal rather than becoming an undefined macro.
    if field_name.eq_ignore_ascii_case("month")
        && let Some(m) = builtin_month(inner)
    {
        return Some(m.to_string());
    }

    // 2. Venue fields (journal, booktitle): normalize via shortcuts
    if matches!(
        field_name.to_ascii_lowercase().as_str(),
        "journal" | "journaltitle" | "booktitle"
    ) && let Some(canonical) = shortcuts.normalize_venue_field(raw)
    {
        return Some(canonical);
    }

    // 3. Known shortcut key in any macro-eligible field
    if is_macro_eligible && let Some(canonical) = shortcuts.get_canonical_key(inner) {
        return Some(canonical);
    }

    // 4. Local @string macros in the bib database, only for fields that may
    //    legitimately hold a macro (a `note = {ipl}` literal must stay text;
    //    genuine references in other fields are covered by `macro_refs`).
    if is_macro_eligible
        && let Some((k, _)) = macros.iter().find(|(k, _)| k.eq_ignore_ascii_case(inner))
    {
        return Some(k.clone());
    }

    None
}

#[cfg(test)]
fn format_field_value(
    field_name: &str,
    raw: &str,
    macros: &[(String, String)],
    shortcuts: &crate::shortcut_registry::ShortcutRegistry,
) -> String {
    format_field_value_opts(field_name, raw, macros, shortcuts, false)
}

/// Formats one field value. `is_macro_ref` marks a value that was a bare
/// macro reference (or `#` concatenation) in the source; such values are
/// emitted verbatim even when the macro is not defined locally, because
/// bracing them would silently turn a reference into a literal string.
fn format_field_value_opts(
    field_name: &str,
    raw: &str,
    macros: &[(String, String)],
    shortcuts: &crate::shortcut_registry::ShortcutRegistry,
    is_macro_ref: bool,
) -> String {
    let raw = raw.trim();
    if raw.is_empty() {
        "{}".to_string()
    } else if matches!(
        crate::alt_fields::formatting_base(&field_name.to_ascii_lowercase()),
        "url" | "doi"
    ) && !is_macro_ref
    {
        if raw.len() >= 2 && raw.starts_with('"') && raw.ends_with('"') {
            format!("{{{}}}", &raw[1..raw.len() - 1])
        } else if raw.starts_with('{') && raw.ends_with('}') {
            raw.to_string()
        } else {
            format!("{{{}}}", raw)
        }
    } else if let Some(resolved) = resolve_macro_field(field_name, raw, macros, shortcuts) {
        resolved
    } else if is_macro_ref
        || (NUMERIC_FIELDS
            .iter()
            .any(|&x| field_name.eq_ignore_ascii_case(x))
            && raw.chars().all(|c| c.is_ascii_digit()))
    {
        // A literal containing ` # ` (e.g. "C # Programming") is ordinary
        // text; only values parsed as macro concatenations stay bare.
        raw.to_string()
    } else if raw.len() >= 2 && raw.starts_with('"') && raw.ends_with('"') {
        format!("{{{}}}", &raw[1..raw.len() - 1])
    } else {
        format!("{{{}}}", raw)
    }
}

fn format_field_line(field_name: &str, val_str: &str, is_last: bool) -> String {
    let prefix = if field_name.len() <= FIELD_WIDTH {
        format!("{}{:width$} = ", INDENT, field_name, width = FIELD_WIDTH)
    } else {
        format!("{}{} = ", INDENT, field_name)
    };

    let comma = if is_last { "" } else { "," };
    wrap_field_value(field_name, &prefix, val_str, comma)
}

fn wrap_field_value(field_name: &str, prefix: &str, val_str: &str, comma: &str) -> String {
    let initial_line = format!("{}{}{}", prefix, val_str, comma);
    let lower_field = field_name.to_ascii_lowercase();
    // Only a single braced literal may be rewrapped; a concatenation whose
    // first piece is braced is not fully braced and must stay verbatim.
    if matches!(
        crate::alt_fields::formatting_base(&lower_field),
        "file" | "url" | "doi" | "eprint"
    ) || initial_line.len() <= WRAP_COLUMN
        || !is_fully_braced(val_str)
    {
        return initial_line;
    }

    let inner = &val_str[1..val_str.len() - 1];
    let mut words: Vec<&str> = inner.split_whitespace().collect();
    if words.len() <= 1 {
        return initial_line;
    }

    let mut lines = Vec::new();
    let mut current_line = format!("{}{{{}", prefix, words.remove(0));
    let continuation_indent = " ".repeat(18);

    for word in words {
        if format!("{} {}", current_line, word).len() > WRAP_COLUMN {
            lines.push(current_line);
            current_line = format!("{}{}", continuation_indent, word);
        } else {
            current_line.push(' ');
            current_line.push_str(word);
        }
    }

    lines.push(format!("{}}}{}", current_line, comma));
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_format_field_value_single_quote_no_panic() {
        let shortcuts = crate::shortcut_registry::ShortcutRegistry::default();
        // Issue 1: Lone double quote character must not panic
        let formatted = format_field_value("note", "\"", &[], &shortcuts);
        assert_eq!(formatted, "{\"}");

        let formatted_empty = format_field_value("note", "", &[], &shortcuts);
        assert_eq!(formatted_empty, "{}");

        let formatted_paired = format_field_value("title", "\"Sample Title\"", &[], &shortcuts);
        assert_eq!(formatted_paired, "{Sample Title}");
    }

    #[test]
    fn test_resolve_macro_field_ignores_venue_padding() {
        // Shortcut definitions may be padded, and venue literals may be
        // padded inside their delimiters; canonicalization trims both.
        let mut shortcuts = crate::shortcut_registry::ShortcutRegistry::default();
        shortcuts.parse_content("@string{SOCG = {Proc. Annu. Sympos. Comput. Geom. }}");
        let macros = vec![("LOCAL".to_string(), "Local Venue ".to_string())];
        assert_eq!(
            resolve_macro_field(
                "journal",
                "{ Proc. Annu. Sympos. Comput. Geom. }",
                &macros,
                &shortcuts
            )
            .as_deref(),
            Some("SOCG")
        );
        assert_eq!(
            resolve_macro_field(
                "journal",
                " Proc. Annu. Sympos. Comput. Geom. ",
                &macros,
                &shortcuts
            )
            .as_deref(),
            Some("SOCG")
        );
        assert_eq!(
            resolve_macro_field("publisher", "{ local }", &macros, &shortcuts).as_deref(),
            Some("LOCAL")
        );
    }

    #[test]
    fn test_format_bibliography_macros_and_preamble_and_comments() {
        let mut db = BibDatabase::new();
        db.macros
            .push(("ieee".to_string(), "IEEE Trans.".to_string()));
        db.preambles.push("\\newcommand{\\noop}[1]{}".to_string());
        db.comments.push("% maintainer notes".to_string());

        let mut entry = BibEntry::new("test_key", "article");
        entry
            .fields
            .insert("journal".to_string(), "ieee".to_string());
        entry
            .fields
            .insert("title".to_string(), "Test Article".to_string());
        db.insert(entry);

        let out = format_bibliography(&db);
        assert!(out.contains("% maintainer notes"));
        assert!(out.contains("@preamble{\"\\newcommand{\\noop}[1]{}\"}"));
        assert!(out.contains("@string{ieee = {IEEE Trans.}}"));
        assert!(out.contains("journal      = ieee"));
    }

    #[test]
    fn test_format_preserves_standard_type_and_key_and_strips_junk_fields() {
        let mut entry = BibEntry::new("ietf-quic", "techreport");
        entry
            .fields
            .insert("title".to_string(), "QUIC Protocol".to_string());
        entry.fields.insert("type".to_string(), "RFC".to_string());
        entry.fields.insert("key".to_string(), "IETF".to_string());
        entry
            .fields
            .insert("timestamp".to_string(), "2021-05-01".to_string());
        entry
            .fields
            .insert("bibsource".to_string(), "dblp".to_string());
        entry
            .fields
            .insert("biburl".to_string(), "https://dblp.org".to_string());
        entry
            .fields
            .insert("keyent".to_string(), "junk".to_string());

        let formatted = format_entry(&entry);
        assert!(formatted.contains("type         = {RFC}"));
        assert!(formatted.contains("key          = {IETF}"));
        assert!(!formatted.contains("timestamp"));
        assert!(!formatted.contains("bibsource"));
        assert!(!formatted.contains("biburl"));
        assert!(!formatted.contains("keyent"));
    }

    #[test]
    fn test_format_field_value_multiple_brace_groups() {
        let shortcuts = crate::shortcut_registry::ShortcutRegistry::default();
        // Multiple brace groups separated by unbraced text must be wrapped
        let f1 = format_field_value("title", "{Analysis}: {Part 1}", &[], &shortcuts);
        assert_eq!(f1, "{{Analysis}: {Part 1}}");

        let f2 = format_field_value("title", "{DNA} Computing", &[], &shortcuts);
        assert_eq!(f2, "{{DNA} Computing}");

        // Case-protected fully braced values must be enclosed in field braces
        let f3 = format_field_value("title", "{Fully Enclosed {Nested}}", &[], &shortcuts);
        assert_eq!(f3, "{{Fully Enclosed {Nested}}}");

        // Multibyte unicode UTF-8 safe brace check
        assert!(is_fully_braced("{Über: {Automata}}"));
        assert!(!is_fully_braced("{Über}: {Automata}"));
    }

    #[test]
    fn test_wrap_field_value_exemptions() {
        let long_path =
            "{/Users/username/Very Long Folder Path/Another Long Directory/paper with spaces.pdf}";
        let formatted = format_field_line("file", long_path, false);
        assert!(!formatted.contains('\n'), "file field must not be wrapped");
        assert_eq!(formatted, format!("  file         = {},", long_path));

        // Split so the structural audit's comment stripper does not read `//`
        // inside the literal as a line comment.
        let long_url = [
            "{https:/",
            "/example.com/very/long/url/path/that/exceeds/the/standard/seventy/eight/column/limit/without/doubt}",
        ]
        .concat();
        let formatted_url = format_field_line("url", &long_url, true);
        assert!(
            !formatted_url.contains('\n'),
            "url field must not be wrapped"
        );
    }

    #[test]
    fn test_sort_fields_order_and_custom_fields() {
        let mut entry = BibEntry::new("test_entry", "article");
        entry.fields.insert("year".to_string(), "2024".to_string());
        entry
            .fields
            .insert("author".to_string(), "Ada Lovelace".to_string());
        entry
            .fields
            .insert("title".to_string(), "Computing Engines".to_string());
        entry
            .fields
            .insert("custom_z".to_string(), "Zeta".to_string());
        entry
            .fields
            .insert("custom_a".to_string(), "Alpha".to_string());
        entry
            .fields
            .insert("biburl".to_string(), "ignored".to_string());
        entry
            .fields
            .insert("keyent".to_string(), "ignored".to_string());

        let sorted = sort_fields(&entry, true);
        let names: Vec<&str> = sorted.iter().map(|s| s.as_str()).collect();

        assert_eq!(names[0], "author");
        assert_eq!(names[1], "title");
        assert_eq!(names[2], "year");
        assert_eq!(names[3], "custom_a");
        assert_eq!(names[4], "custom_z");
        assert_eq!(names.len(), 5);
        assert!(!names.contains(&"biburl"));

        let preserved = sort_fields(&entry, false);
        let preserved_names: Vec<&str> = preserved.iter().map(|s| s.as_str()).collect();
        assert!(preserved_names.contains(&"biburl"));
        assert!(preserved_names.contains(&"keyent"));
        assert!(!names.contains(&"keyent"));
    }

    #[test]
    fn test_dider_fields_always_at_end() {
        let mut entry = BibEntry::new("dider_test", "article");
        entry.fields.insert("year".to_string(), "2024".to_string());
        entry
            .fields
            .insert("dider_en".to_string(), "2026-09-16".to_string());
        entry
            .fields
            .insert("dider_note".to_string(), "verified note".to_string());
        entry
            .fields
            .insert("dider_verified".to_string(), "true".to_string());
        entry
            .fields
            .insert("author".to_string(), "Alice".to_string());
        entry
            .fields
            .insert("custom_field".to_string(), "Custom".to_string());
        entry
            .fields
            .insert("isbn".to_string(), "123-456".to_string());

        let sorted = sort_fields(&entry, true);
        let names: Vec<&str> = sorted.iter().map(|s| s.as_str()).collect();

        assert_eq!(names[0], "author");
        assert_eq!(names[1], "year");
        assert_eq!(names[2], "isbn");
        assert_eq!(names[3], "custom_field");
        assert_eq!(names[4], "dider_note");
        assert_eq!(names[5], "dider_verified");
        assert_eq!(names[6], "dider_en");
        assert_eq!(names.len(), 7);
    }

    #[test]
    fn test_regression_issue_1_commented_entry_wrapped_as_comment() {
        let mut db = BibDatabase::new();
        db.comments
            .push("@article{ghost, author = {X}, title = {Retracted}, year = {1999}}".to_string());
        let formatted = format_bibliography(&db);
        assert!(formatted.contains(
            "@comment{@article{ghost, author = {X}, title = {Retracted}, year = {1999}}}"
        ));
    }

    #[test]
    fn test_regression_issue_7_format_string_concatenation() {
        let mut db = BibDatabase::new();
        db.macros
            .push(("jacmx".to_string(), "jacm # \" (extended)\"".to_string()));
        let formatted = format_bibliography(&db);
        assert!(formatted.contains("@string{jacmx = jacm # \" (extended)\"}"));
    }

    #[test]
    fn test_regression_issue_10_case_protection_double_braces() {
        let mut db = BibDatabase::new();
        let mut entry = BibEntry::new("dna2001", "article");
        entry.set_field("title", "{Nash Equilibria in DNA Computing}");
        entry.set_field("year", "2001");
        db.insert(entry);
        let formatted = format_bibliography(&db);
        assert!(formatted.contains("title        = {{Nash Equilibria in DNA Computing}}"));
    }

    #[test]
    fn test_regression_issue_11_builtin_month_macros() {
        let mut db = BibDatabase::new();
        let mut entry = BibEntry::new("k", "article");
        entry.set_field("month", "jul");
        entry.set_field("year", "2020");
        db.insert(entry);
        let formatted = format_bibliography(&db);
        assert!(formatted.contains("month        = jul"));
        assert!(!formatted.contains("month        = {jul}"));
    }

    #[test]
    fn test_format_venue_shortcuts_never_wrapped_in_braces() {
        let mut shortcuts = crate::shortcut_registry::ShortcutRegistry::default();
        shortcuts.parse_content(
            r#"
@string{ALGORITHMICA = "Algorithmica"}
@string{DCG = "Discrete & Computational Geometry"}
"#,
        );

        // 1. Bare ALGORITHMICA in journal stays bare
        let f1 = format_field_value("journal", "ALGORITHMICA", &[], &shortcuts);
        assert_eq!(f1, "ALGORITHMICA");

        // 2. Braced {ALGORITHMICA} in journal is unbraced
        let f2 = format_field_value("journal", "{ALGORITHMICA}", &[], &shortcuts);
        assert_eq!(f2, "ALGORITHMICA");

        // 3. Lowercase {algorithmica} in journal is unbraced and canonicalized
        let f3 = format_field_value("journal", "{algorithmica}", &[], &shortcuts);
        assert_eq!(f3, "ALGORITHMICA");

        // 4. Full venue name {Discrete & Computational Geometry} is canonicalized to DCG
        let f4 = format_field_value(
            "journal",
            "{Discrete & Computational Geometry}",
            &[],
            &shortcuts,
        );
        assert_eq!(f4, "DCG");

        // 5. Unregistered identifier in macro-eligible field is wrapped in braces
        let f5 = format_field_value("journal", "CCCG_2026", &[], &shortcuts);
        assert_eq!(f5, "{CCCG_2026}");

        let f5_bhavana = format_field_value("journal", "Bhavana", &[], &shortcuts);
        assert_eq!(f5_bhavana, "{Bhavana}");

        // If defined in local @string macros, it stays bare
        let local_macros = vec![("CCCG_2026".to_string(), "Canad. Conf.".to_string())];
        let f5_macro = format_field_value("journal", "CCCG_2026", &local_macros, &shortcuts);
        assert_eq!(f5_macro, "CCCG_2026");

        // A value parsed as a macro reference stays a reference even when the
        // macro is undefined everywhere: bracing it would corrupt the data.
        let f5_ref = format_field_value_opts("journal", "CCCG_2026", &[], &shortcuts, true);
        assert_eq!(f5_ref, "CCCG_2026");
        let f5_ref_title = format_field_value_opts("title", "SOMEMACRO", &[], &shortcuts, true);
        assert_eq!(f5_ref_title, "SOMEMACRO");

        // 6. Non-macro field like title with {ALGORITHMICA} remains braced
        let f6 = format_field_value("title", "ALGORITHMICA", &[], &shortcuts);
        assert_eq!(f6, "{ALGORITHMICA}");

        let f7 = format_field_value("title", "{ALGORITHMICA}", &[], &shortcuts);
        assert_eq!(f7, "{{ALGORITHMICA}}");
    }

    #[test]
    fn test_literal_hash_in_field_value_is_braced() {
        let shortcuts = crate::shortcut_registry::ShortcutRegistry::default();
        assert_eq!(
            format_field_value("title", "C # Programming", &[], &shortcuts),
            "{C # Programming}"
        );
        // A parsed macro concatenation stays bare.
        assert_eq!(
            format_field_value_opts("journal", "jacm # \", vol. 3\"", &[], &shortcuts, true),
            "jacm # \", vol. 3\""
        );
        let mut db = BibDatabase::new();
        let mut entry = BibEntry::new("k", "article");
        entry.set_field("title", "C # Programming");
        db.insert(entry);
        let formatted = format_bibliography(&db);
        let reparsed = crate::parser::parse_bib(&formatted).expect("output must parse");
        assert_eq!(
            reparsed.get("k").unwrap().fields["title"],
            "C # Programming"
        );
    }

    #[test]
    fn test_month_literals_never_become_undefined_macros() {
        let shortcuts = crate::shortcut_registry::ShortcutRegistry::default();
        assert_eq!(format_field_value("month", "July", &[], &shortcuts), "jul");
        assert_eq!(
            format_field_value("month", "{July}", &[], &shortcuts),
            "jul"
        );
        assert_eq!(format_field_value("month", "Jul", &[], &shortcuts), "jul");
        assert_eq!(format_field_value("month", "JUL", &[], &shortcuts), "jul");
        assert_eq!(
            format_field_value("month", "Summer", &[], &shortcuts),
            "{Summer}"
        );
        // A braced literal keeps its case-protection braces like any field.
        assert_eq!(
            format_field_value("month", "{Summer}", &[], &shortcuts),
            "{{Summer}}"
        );
        assert_eq!(format_field_value("month", "7", &[], &shortcuts), "{7}");
        // A genuine macro reference to a non-builtin month macro stays bare.
        assert_eq!(
            format_field_value_opts("month", "sept", &[], &shortcuts, true),
            "sept"
        );
    }

    #[test]
    fn test_local_macro_name_only_bare_in_macro_eligible_fields() {
        let shortcuts = crate::shortcut_registry::ShortcutRegistry::default();
        let macros = vec![("ipl".to_string(), "Inform. Process. Lett.".to_string())];
        assert_eq!(
            format_field_value("note", "{ipl}", &macros, &shortcuts),
            "{{ipl}}"
        );
        assert_eq!(
            format_field_value("note", "ipl", &macros, &shortcuts),
            "{ipl}"
        );
        assert_eq!(
            format_field_value("title", "ipl", &macros, &shortcuts),
            "{ipl}"
        );
        assert_eq!(
            format_field_value("journal", "{ipl}", &macros, &shortcuts),
            "ipl"
        );
        assert_eq!(
            format_field_value("journal", "IPL", &macros, &shortcuts),
            "ipl"
        );
        // A real reference in a non-eligible field is still honoured.
        assert_eq!(
            format_field_value_opts("note", "ipl", &macros, &shortcuts, true),
            "ipl"
        );
    }

    #[test]
    fn test_entry_type_emitted_lowercase() {
        let mut entry = BibEntry::new("k", "Article");
        entry.set_field("title", "T");
        let header = format_entry(&entry).lines().next().unwrap().to_string();
        assert!(header.starts_with("@article"), "{header}");
        assert!(header.ends_with("k,"), "{header}");
    }

    #[test]
    fn test_format_entry_ignores_former_key_matching_current_key() {
        let mut entry = BibEntry::new("knuth84", "article");
        entry.set_field("title", "Test");
        entry.add_former_key("old_key");
        entry.add_former_key("knuth84");
        let formatted = format_entry(&entry);
        assert!(formatted.contains("% former-key: old_key"));
        assert!(!formatted.contains("% former-key: knuth84"));
    }
}
