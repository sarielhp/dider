use colored::Colorize;
use regex::Regex;
use std::fmt::Write as _;
use std::sync::LazyLock;

static PAREN_ENTRY_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\s*@([a-zA-Z]+)\s*\(").unwrap());

/// Scans raw BibTeX content when a parse fails to detect known legacy or malformed patterns.
pub fn diagnose_bib_syntax(content: &str, file_hint: Option<&str>) -> Option<String> {
    let mut legacy_parens = Vec::new();
    let mut total_legacy = 0;

    // `@comment(...)` counts too: nom-bibtex only reads `@comment{...}`.
    for (line_idx, line) in content.lines().enumerate() {
        if PAREN_ENTRY_RE.is_match(line) {
            total_legacy += 1;
            if legacy_parens.len() < 3 {
                legacy_parens.push((line_idx + 1, line.trim().to_string()));
            }
        }
    }

    if !legacy_parens.is_empty() {
        let mut msg = format!(
            "legacy delimiter '{}' requires '{}'\n",
            "@type(...)".yellow().bold(),
            "@type{...}".green().bold()
        );
        for (line_no, snippet) in &legacy_parens {
            let _ = writeln!(msg, "  {} {}", format!("Line {}:", line_no).cyan(), snippet);
        }
        if total_legacy > legacy_parens.len() {
            let remaining = total_legacy - legacy_parens.len();
            let _ = writeln!(
                msg,
                "  {}",
                format!("(... and {} more)", remaining).dimmed()
            );
        }
        let target = file_hint.unwrap_or("<file.bib>");
        let fix_cmd = if target.contains(' ') {
            format!("dider clean fix -i \"{}\"", target)
        } else {
            format!("dider clean fix -i {}", target)
        };
        let _ = write!(msg, "  {}: {}", "Fix".green().bold(), fix_cmd.cyan().bold());
        return Some(msg);
    }

    None
}

/// Normalizes legacy outer parentheses entry delimiters `@type(key, ...)` to `@type{key, ...}`.
/// Returns the converted content and the count of upgraded entries.
pub fn normalize_parenthesized_entries(content: &str) -> (String, usize) {
    let mut out = String::with_capacity(content.len());
    let chars: Vec<char> = content.chars().collect();
    let len = chars.len();
    let mut i = 0;
    let mut count = 0;

    while i < len {
        if chars[i] == '%' {
            while i < len && chars[i] != '\n' {
                out.push(chars[i]);
                i += 1;
            }
            continue;
        }
        if chars[i] == '@' {
            let mut j = i + 1;
            while j < len && chars[j].is_ascii_alphabetic() {
                j += 1;
            }
            let mut k = j;
            while k < len && chars[k].is_ascii_whitespace() {
                k += 1;
            }
            if j > i + 1 && k < len && chars[k] == '(' {
                count += 1;
                out.extend(&chars[i..k]);
                out.push('{');
                i = scan_entry_body(&chars, k + 1, len, &mut out);
                continue;
            }
            if j > i + 1 && k < len && chars[k] == '{' {
                out.extend(&chars[i..=k]);
                i = scan_braced_body(&chars, k + 1, len, &mut out);
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }

    (out, count)
}

/// Copies a braced `@type{...}` body verbatim so `@word(...)` inside field
/// values or `@comment{...}` is never mistaken for a legacy entry.
fn scan_braced_body(chars: &[char], mut i: usize, len: usize, out: &mut String) -> usize {
    let mut brace_depth = 1usize;
    let mut escaped = false;
    while i < len && brace_depth > 0 {
        let c = chars[i];
        out.push(c);
        i += 1;
        if escaped {
            escaped = false;
            continue;
        }
        match c {
            '\\' => escaped = true,
            '{' => brace_depth += 1,
            '}' => brace_depth -= 1,
            _ => {}
        }
    }
    i
}

/// Copies one `@type(...)` body, replacing the closing parenthesis with `}`.
/// Braces always nest; a `"` toggles quoting only at brace depth 0 (a quote
/// inside `{5" display}` is literal text); parentheses count only outside
/// both braces and quotes.
fn scan_entry_body(chars: &[char], mut i: usize, len: usize, out: &mut String) -> usize {
    let mut paren_depth = 1usize;
    let mut brace_depth = 0usize;
    let mut in_quotes = false;
    let mut escaped = false;

    while i < len && paren_depth > 0 {
        let c = chars[i];
        let mut emit = c;
        if escaped {
            escaped = false;
        } else if c == '\\' {
            escaped = true;
        } else if c == '{' {
            brace_depth += 1;
        } else if c == '}' {
            brace_depth = brace_depth.saturating_sub(1);
        } else if brace_depth == 0 {
            if c == '"' {
                in_quotes = !in_quotes;
            } else if !in_quotes && c == '(' {
                paren_depth += 1;
            } else if !in_quotes && c == ')' {
                paren_depth -= 1;
                if paren_depth == 0 {
                    emit = '}';
                }
            }
        }
        out.push(emit);
        i += 1;
    }
    i
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::BibParser;

    #[test]
    fn test_diagnose_bib_syntax() {
        let bib = "@article(foo,\n author = \"Bar\",\n year = 1999\n)\n";
        let diag = diagnose_bib_syntax(bib, Some("test.bib")).unwrap();
        assert!(diag.contains("Line 1:"));
        assert!(diag.contains("@article(foo,"));
        assert!(diag.contains("dider clean fix -i test.bib"));
    }

    #[test]
    fn test_normalize_parenthesized_entries() {
        let bib = "@article(foo,\n  author = {Bar (Jr.)},\n  title = \"Some (Nested) Math\",\n  year = 1999\n)\n";
        let (fixed, count) = normalize_parenthesized_entries(bib);
        assert_eq!(count, 1);
        assert!(fixed.starts_with("@article{foo,"));
        assert!(fixed.ends_with("}\n"));
        assert!(fixed.contains("author = {Bar (Jr.)}"));
        assert!(fixed.contains("title = \"Some (Nested) Math\""));
    }

    #[test]
    fn test_normalize_parenthesized_quote_inside_braces_does_not_swallow_file() {
        let bib = "@article(foo,\n  title = {5\" display},\n  year = 1999\n)\n\n@article(bar,\n  title = {Second},\n  year = 2000\n)\n";
        let (fixed, count) = normalize_parenthesized_entries(bib);
        assert_eq!(count, 2);
        assert!(fixed.contains("@article{foo,\n  title = {5\" display},\n  year = 1999\n}"));
        assert!(fixed.contains("@article{bar,\n  title = {Second},\n  year = 2000\n}"));
        assert!(!fixed.contains(')'));
        let db = crate::parser::NomAdapter::parse(&fixed).expect("fixed output must parse");
        assert_eq!(db.len(), 2);
        assert_eq!(db.get("foo").unwrap().fields["title"], "5\" display");
    }

    #[test]
    fn test_normalize_parenthesized_comment_is_converted() {
        let bib =
            "@comment(legacy note (with parens))\n@article(k,\n  title = {T},\n  year = 2000\n)\n";
        let (fixed, count) = normalize_parenthesized_entries(bib);
        assert_eq!(count, 2);
        assert!(fixed.starts_with("@comment{legacy note (with parens)}\n"));
        let db = crate::parser::NomAdapter::parse(&fixed).expect("fixed output must parse");
        assert_eq!(db.len(), 1);
        assert!(diagnose_bib_syntax("@comment(only)\n", None).is_some());
        assert!(diagnose_bib_syntax(&fixed, None).is_none());
    }

    #[test]
    fn test_normalize_parenthesized_ignores_comments_and_field_values() {
        let bib = "% Example: @article(commented, title={No})\n\
                   @article{real,\n  title = {Test @macro(arg) Inside Value},\n  year = 2020\n}\n";
        let (fixed, count) = normalize_parenthesized_entries(bib);
        assert_eq!(count, 0);
        assert_eq!(fixed, bib);
    }
}
