pub(crate) use super::fix_report::FixReport;
use crate::models::{BibDatabase, BibEntry};
use anyhow::Context;
use clap::Args;
use regex::Regex;
use std::path::Path;
use std::sync::LazyLock;

/// A DOI resolver/scheme prefix at the start of the value or right after
/// a separator (`'`, `';'` or whitespace, as in a field holding two DOIs).
/// Case-insensitive; the matched prefix is dropped, never the suffix,
/// whose case is preserved.
static DOI_PREFIX_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)(^|[\s;,])(?:https?://(?:www\.)?(?:dx\.)?doi\.org/|(?:www\.)?(?:dx\.)?doi\.org/|doi:)[ \t]*",
    )
    .unwrap()
});

#[derive(Args, Debug, Clone)]
pub struct FixArgs {
    #[arg(help = "Path to .bib file to fix")]
    pub file: String,

    #[arg(
        short = 'c',
        long = "dry-run",
        conflicts_with_all = ["output", "in_place"],
        help = "Preview on stdout; modify nothing"
    )]
    pub dry_run: bool,

    #[arg(
        short = 'i',
        long = "in-place",
        conflicts_with = "output",
        help = "Overwrite the input file in place"
    )]
    pub in_place: bool,

    #[arg(short = 'o', long = "output", help = "Write output to specified file")]
    pub output: Option<String>,

    #[arg(long = "no-backup", help = "Skip creating .bak file")]
    pub no_backup: bool,

    #[arg(
        long = "strip-junk-fields",
        help = "Prune non-standard crawler metadata fields"
    )]
    pub strip_junk_fields: bool,
}

pub async fn run(args: FixArgs) -> anyhow::Result<()> {
    let raw_path = Path::new(&args.file);
    if !raw_path.exists() {
        anyhow::bail!("file not found: {}", args.file);
    }
    let target_path = crate::fs_utils::resolved_write_target(raw_path)?;
    let should_in_place = args.in_place;

    let _lock = if should_in_place {
        Some(crate::fs_utils::lock_file_exclusive(&target_path)?)
    } else {
        None
    };

    let content = std::fs::read_to_string(&target_path)
        .with_context(|| format!("failed to read '{}'", target_path.display()))?;

    let (mut db, mut report) = fix_and_parse(&content, args.strip_junk_fields)?;
    let records = super::fix_doi::DoiRecords::fetch(&db).await;
    report.notes.dois_unchecked = records.unchecked.clone();
    clean_database(&mut db, &mut report, Some(&records));
    let main_db = load_main_bib_opt();
    report.titles = crate::title_names::protect_titles(&mut db, main_db.as_ref()).await;
    let formatted = crate::formatter::format_bibliography_with_options(&db, args.strip_junk_fields);

    emit_result(&args, &target_path, &formatted, &report)
}

pub(crate) fn fix_and_parse(
    content: &str,
    strip_junk: bool,
) -> anyhow::Result<(BibDatabase, FixReport)> {
    let mut report = FixReport::default();
    let (content, source_report) = crate::source_cleanup::clean_source(content);
    report.source = source_report;
    let (normalized_content, parens_count) =
        crate::diagnostics::normalize_parenthesized_entries(&content);
    report.parens_upgraded = parens_count;

    let shortcuts = crate::shortcut_registry::ShortcutRegistry::load(None);
    let mut db = crate::parser::parse_bib(&normalized_content)?;
    for entry in &mut db.entries {
        repair_entry(entry, strip_junk, &shortcuts, &mut report);
    }

    let main_db = load_main_bib_opt();
    let resolved = db.resolve_macros_from_shortcuts(&shortcuts, main_db.as_ref());
    db.sync_matching_preambles(&shortcuts);
    report.macros_resolved = resolved;
    report.notes.undefined_macros = db.undefined_macros(Some(&shortcuts));

    Ok((db, report))
}

/// Whole-file cleanup: merges duplicates, drops empty fields, puts crossref
/// targets after their referrers and `@string` definitions after the macros
/// they use, and records what needs the user's judgement.
fn clean_database(
    db: &mut BibDatabase,
    report: &mut FixReport,
    records: Option<&super::fix_doi::DoiRecords>,
) {
    use crate::cleanup;
    report.unicode = crate::unicode_latex::convert_database(db);
    report.surnames_braced = cleanup::brace_compound_surnames(db);
    let check = |a: &BibEntry, b: &BibEntry| records.and_then(|r| r.check(a, b));
    report.dedup = crate::dedup::remove_duplicates_checked(db, Some(&check));
    report.empty_fields_removed = cleanup::drop_empty_fields(db);
    report.crossrefs_moved = cleanup::order_crossrefs(db);
    let before = db.macros.clone();
    report.notes.macro_cycles = cleanup::order_macros(db);
    report.macros_reordered = before != db.macros;
    report.notes.conflicting_macros = cleanup::conflicting_macros(db);
    report.notes.missing_crossrefs = cleanup::missing_crossrefs(db);
    report.notes.short_venues = cleanup::short_venues(db);
    report.notes.key_collisions = cleanup::key_collisions(db);
}

fn load_main_bib_opt() -> Option<BibDatabase> {
    let main_bib_str = crate::config::Config::get("main_bib").unwrap_or_default();
    if main_bib_str.is_empty() {
        return None;
    }
    let p = Path::new(&main_bib_str);
    if !p.exists() {
        return None;
    }
    crate::parser::load_bib_file(p).ok()
}

pub(crate) fn repair_entry(
    entry: &mut BibEntry,
    strip_junk: bool,
    shortcuts: &crate::shortcut_registry::ShortcutRegistry,
    report: &mut FixReport,
) {
    // A macro reference (`doi = MYDOI`, `pages = P1-10`) is not a literal:
    // normalizing it would corrupt the macro name, so it is left alone.
    if !entry.is_macro_reference("pages")
        && let Some(pages) = entry.fields.get_mut("pages")
    {
        let (fixed_pages, changed) = normalize_pages_field(pages);
        if changed {
            *pages = fixed_pages;
            report.pages_fixed += 1;
        }
    }

    if !entry.is_macro_reference("doi")
        && let Some(doi) = entry.fields.get_mut("doi")
    {
        let (fixed_doi, changed) = normalize_doi_field(doi);
        if changed {
            *doi = fixed_doi;
            report.dois_fixed += 1;
        }
    }

    if !entry.is_macro_reference("url")
        && let Some(url) = entry.fields.get_mut("url")
    {
        let (fixed_url, changed) = normalize_url_field(url);
        if changed {
            *url = fixed_url;
            report.urls_fixed += 1;
        }
    }

    for venue_field in &["journal", "journaltitle", "booktitle"] {
        if let Some(val) = entry.fields.get_mut(*venue_field)
            && let Some(canonical) = shortcuts.normalize_venue_field(val)
            && *val != canonical
        {
            *val = canonical;
            report.shortcuts_unbraced += 1;
        }
    }

    if strip_junk {
        const JUNK: &[&str] = &["keyent", "timestamp", "bibsource", "biburl"];
        let junk_keys: Vec<String> = entry
            .fields
            .keys()
            .filter(|k| JUNK.iter().any(|j| k.eq_ignore_ascii_case(j)))
            .cloned()
            .collect();
        for k in junk_keys {
            entry.fields.remove(&k);
            entry.macro_refs.remove(&k);
            report.junk_fields_removed += 1;
        }
    }
}

/// Dash characters that can separate two pages: the ASCII hyphen plus
/// the Unicode dashes and minus sign a copied page range may carry.
fn is_page_dash(c: char) -> bool {
    matches!(
        c,
        '-' | '\u{2010}'
            | '\u{2011}'
            | '\u{2012}'
            | '\u{2013}'
            | '\u{2014}'
            | '\u{2015}'
            | '\u{2212}'
    )
}

fn prev_page_token(chars: &[char], before: usize) -> Option<char> {
    chars[..before]
        .iter()
        .rev()
        .find(|c| !c.is_whitespace())
        .copied()
}

fn next_page_token(chars: &[char], from: usize) -> Option<char> {
    chars[from..].iter().find(|c| !c.is_whitespace()).copied()
}

/// Upgrades a page-range dash to `--`: a run of dash characters (one
/// hyphen, `--`, `---`, or a Unicode dash) flanked by page tokens on
/// both sides becomes `--` with no surrounding spaces, so `1-10`,
/// `A1-A10`, `xi-xx`, `1–10` and `15:1-15:20` all normalize, while a
/// lone page (`e123`), an already-correct range and a dangling dash
/// (`123-`, no end page to be a range) are left alone.
pub(crate) fn normalize_pages_field(val: &str) -> (String, bool) {
    let chars: Vec<char> = val.chars().collect();
    let mut out = String::with_capacity(val.len());
    let mut i = 0;
    while i < chars.len() {
        if !is_page_dash(chars[i]) {
            out.push(chars[i]);
            i += 1;
            continue;
        }
        let mut j = i;
        while j < chars.len() && is_page_dash(chars[j]) {
            j += 1;
        }
        let left = prev_page_token(&chars, i);
        let right = next_page_token(&chars, j);
        let converts = left.is_some_and(|c| c.is_alphanumeric() || c == '}')
            && right.is_some_and(|c| c.is_alphanumeric() || c == '{');
        if !converts {
            out.extend(&chars[i..j]);
            i = j;
            continue;
        }
        while out.ends_with([' ', '\t', '\n', '\r']) {
            out.pop();
        }
        out.push_str("--");
        i = j;
        while i < chars.len() && chars[i].is_whitespace() {
            i += 1;
        }
    }
    let changed = out != val;
    (out, changed)
}

pub(crate) fn normalize_doi_field(val: &str) -> (String, bool) {
    let trimmed = val.trim();
    // A DOI copied as `<10.1000/...>` (or inside such brackets as a URL)
    // loses the pair of brackets; `<`/`>` inside the suffix are data.
    let unwrapped = trimmed
        .strip_prefix('<')
        .and_then(|s| s.strip_suffix('>'))
        .unwrap_or(trimmed);
    let stripped = DOI_PREFIX_RE.replace_all(unwrapped, "$1");
    // A trailing `.` is sentence punctuation after the DOI, never part
    // of it (the same rule `Matcher::clean_doi_suffix` applies when
    // matching); a `.` inside the suffix is data and stays.
    let trimmed = stripped.trim_end_matches('.');
    let unescaped = trimmed.replace(r"\_", "_");
    let changed = unescaped != val;
    (unescaped.to_string(), changed)
}

/// Byte index just past the `}` closing the brace group opened at
/// `chars[open]` (`'{'`), honouring backslash escapes.
fn url_brace_end(chars: &[char], open: usize) -> Option<usize> {
    let mut depth = 0usize;
    let mut i = open;
    while i < chars.len() {
        match chars[i] {
            '\\' => i += 1,
            '{' => depth += 1,
            '}' => {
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

/// If a `\url{...}` or `\href{...}{...}` starts at `chars[i]` (a
/// backslash), the index just past the span. Its arguments are already
/// literal LaTeX, so URL unescaping must never reach inside them.
fn verbatim_url_span_end(chars: &[char], i: usize) -> Option<usize> {
    let mut j = i + 1;
    while chars.get(j).is_some_and(|c| c.is_ascii_alphabetic()) {
        j += 1;
    }
    let name: String = chars[i + 1..j].iter().collect();
    if name != "url" && name != "href" {
        return None;
    }
    while chars.get(j).is_some_and(|c| c.is_whitespace()) {
        j += 1;
    }
    if chars.get(j) != Some(&'{') {
        return None;
    }
    let mut end = url_brace_end(chars, j)?;
    if name == "href" {
        let mut k = end;
        while chars.get(k).is_some_and(|c| c.is_whitespace()) {
            k += 1;
        }
        if chars.get(k) == Some(&'{') {
            end = url_brace_end(chars, k)?;
        }
    }
    Some(end)
}

/// The character a backslash escape at `chars[i]` unescapes to in a bare
/// URL, and how many chars it consumes. `\%`, `\_`, `\&`, `\#` lose the
/// backslash; a tilde accent with an empty (or space-only) argument
/// (`\~{}`, `\~{ }`, `\~{\ }`) is the escaped form of a bare `~`, as is
/// a bare `\~` not followed by a letter. `\~n` is an accent over a
/// letter, not a tilde, and stays.
fn url_unescape_at(chars: &[char], i: usize) -> Option<(char, usize)> {
    match chars.get(i + 1) {
        Some(c @ ('%' | '_' | '&' | '#')) => Some((*c, 2)),
        Some('~') => {
            let rest = &chars[i + 2..];
            if rest.starts_with(&['{', '}']) {
                Some(('~', 4))
            } else if rest.starts_with(&['{', ' ', '}']) {
                Some(('~', 5))
            } else if rest.starts_with(&['{', '\\', ' ', '}']) {
                Some(('~', 6))
            } else if rest.first().is_some_and(|c| c.is_alphabetic())
                || (rest.first() == Some(&'{') && rest.get(1).is_some_and(|c| c.is_alphabetic()))
            {
                // `\~n` / `\~{n}`: a tilde accent over a letter, not a
                // bare tilde.
                None
            } else {
                Some(('~', 2))
            }
        }
        _ => None,
    }
}

/// Unescapes `\%`, `\_`, `\&`, `\#` and the `\~{}` tilde forms in a bare
/// URL (the escapes are for BibTeX/LaTeX text mode; a URL wants the
/// literal characters), including the braced spellings `{\&}`. A plain
/// `~` is already bare and stays. Nothing inside a `\url{...}` (or
/// `\href{...}{...}`) argument is touched.
pub(crate) fn normalize_url_field(val: &str) -> (String, bool) {
    let chars: Vec<char> = val.chars().collect();
    let mut out = String::with_capacity(val.len());
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '\\'
            && let Some(end) = verbatim_url_span_end(&chars, i)
        {
            out.extend(&chars[i..end]);
            i = end;
            continue;
        }
        if chars[i] == '{'
            && matches!(chars.get(i + 2), Some('%' | '_' | '&' | '#'))
            && chars.get(i + 1) == Some(&'\\')
            && chars.get(i + 3) == Some(&'}')
        {
            out.push(chars[i + 2]);
            i += 4;
            continue;
        }
        if chars[i] == '\\'
            && let Some((c, consumed)) = url_unescape_at(&chars, i)
        {
            out.push(c);
            i += consumed;
            continue;
        }
        out.push(chars[i]);
        i += 1;
    }
    let changed = out != val;
    (out, changed)
}

fn emit_result(
    args: &FixArgs,
    target_path: &Path,
    formatted: &str,
    report: &FixReport,
) -> anyhow::Result<()> {
    // Default is a stdout preview; only `-i` or `-o` write anything.
    if let Some(out_path) = &args.output {
        let out_target = crate::fs_utils::prepare_output_target(Path::new(out_path))?;
        if !args.no_backup {
            crate::fs_utils::backup_before_rewrite(&out_target, formatted.as_bytes())?;
        }
        crate::fs_utils::replace_atomically(&out_target, formatted.as_bytes())?;
        print_summary(report, &args.file, args.strip_junk_fields, false);
        println!("Wrote repaired bibliography to {}.", out_path);
    } else if args.in_place {
        if !args.no_backup {
            crate::fs_utils::backup_before_rewrite(target_path, formatted.as_bytes())
                .with_context(|| format!("failed to create backup of '{}'", args.file))?;
        }
        crate::fs_utils::replace_atomically(target_path, formatted.as_bytes())?;
        print_summary(report, &args.file, args.strip_junk_fields, false);
    } else {
        crate::formatter::print_bibtex(formatted);
        eprintln!();
        print_summary(report, &args.file, args.strip_junk_fields, true);
    }
    Ok(())
}

fn print_summary(report: &FixReport, file: &str, junk_stripped: bool, to_stderr: bool) {
    for line in report.summary_lines(file, junk_stripped) {
        if to_stderr {
            eprintln!("{line}");
        } else {
            println!("{line}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_fix_missing_file_is_error() {
        let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
        let err = run(FixArgs {
            file: "/nonexistent/nope.bib".to_string(),
            dry_run: false,
            in_place: false,
            output: None,
            no_backup: false,
            strip_junk_fields: false,
        })
        .await
        .unwrap_err()
        .to_string();
        assert!(
            err.contains("file not found: /nonexistent/nope.bib"),
            "{err}"
        );
    }

    #[test]
    fn test_normalize_pages_field() {
        let (res, chg) = normalize_pages_field("180 - 187");
        assert!(chg);
        assert_eq!(res, "180--187");

        let (res2, chg2) = normalize_pages_field("10--20");
        assert!(!chg2);
        assert_eq!(res2, "10--20");
    }

    #[test]
    fn test_normalize_doi_field() {
        let (res, chg) = normalize_doi_field("https://doi.org/10.1007/3-540-45749-6\\_7");
        assert!(chg);
        assert_eq!(res, "10.1007/3-540-45749-6_7");
    }

    #[test]
    fn test_fix_preserves_custom_fields_by_default() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let bib = "@article(test,\n  author = {Smith},\n  title = {Paper},\n  year = {2020},\n  pages = {1-10},\n  my_custom = {keep_me},\n  timestamp = {2020-01-01}\n)\n";
        let (db, rep) = fix_and_parse(bib, false).unwrap();
        assert_eq!(rep.parens_upgraded, 1);
        assert_eq!(rep.pages_fixed, 1);
        assert_eq!(rep.junk_fields_removed, 0);
        let entry = db.entries.first().unwrap();
        assert_eq!(entry.fields.get("my_custom").unwrap(), "keep_me");
        assert_eq!(entry.fields.get("timestamp").unwrap(), "2020-01-01");
    }

    #[test]
    fn test_fix_strips_junk_fields_when_flag_enabled() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let bib = "@article{test,\n  author = {Smith},\n  title = {Paper},\n  year = {2020},\n  my_custom = {keep_me},\n  timestamp = {2020-01-01}\n}\n";
        let (db, rep) = fix_and_parse(bib, true).unwrap();
        assert_eq!(rep.junk_fields_removed, 1);
        let entry = db.entries.first().unwrap();
        assert_eq!(entry.fields.get("my_custom").unwrap(), "keep_me");
        assert!(!entry.fields.contains_key("timestamp"));
    }

    #[test]
    fn test_repair_entry_unbraces_shortcuts() {
        let mut entry = BibEntry::new("key", "article");
        entry.set_field("journal", "{ALGORITHMICA}");
        entry.set_field("booktitle", "{Discrete & Computational Geometry}");

        let mut shortcuts = crate::shortcut_registry::ShortcutRegistry::default();
        shortcuts.parse_content(
            r#"
@string{ALGORITHMICA = "Algorithmica"}
@string{DCG = "Discrete & Computational Geometry"}
"#,
        );

        let mut report = FixReport::default();
        repair_entry(&mut entry, false, &shortcuts, &mut report);

        assert_eq!(entry.fields.get("journal").unwrap(), "ALGORITHMICA");
        assert_eq!(entry.fields.get("booktitle").unwrap(), "DCG");
        assert_eq!(report.shortcuts_unbraced, 2);
    }

    #[test]
    fn test_fix_and_parse_resolves_undefined_macros() {
        let _mutex = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let temp_dir = tempfile::tempdir().unwrap();
        let shortcuts_path = temp_dir.path().join("shortcuts.bib");
        std::fs::write(
            &shortcuts_path,
            "@string{IPL = \"Inform. Process. Lett.\"}\n@string{CACM = \"Commun. ACM\"}\n",
        )
        .unwrap();

        let config_toml = format!("shortcuts_bib = \"{}\"\n", shortcuts_path.display());
        std::fs::write(temp_dir.path().join("config.toml"), config_toml).unwrap();

        let _guard = crate::config::TestEnvGuard::set("DIDER_CONFIG_DIR", temp_dir.path());

        let bib =
            "@article{test, author = {Author}, title = {Title}, journal = IPL, year = 1980}\n";
        let (db, rep) = fix_and_parse(bib, false).unwrap();
        assert!(rep.macros_resolved.contains(&"IPL".to_string()));
        assert!(db.macros.iter().any(|(k, _)| k == "IPL"));
    }

    #[test]
    fn test_fix_padded_shortcut_heals_and_padded_redefinitions_conflict() {
        let _mutex = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let temp_dir = tempfile::tempdir().unwrap();
        let shortcuts_path = temp_dir.path().join("shortcuts.bib");
        std::fs::write(
            &shortcuts_path,
            "@string{IPL = {Inform. Process. Lett. }}\n",
        )
        .unwrap();
        let config_toml = format!("shortcuts_bib = \"{}\"\n", shortcuts_path.display());
        std::fs::write(temp_dir.path().join("config.toml"), config_toml).unwrap();
        let _guard = crate::config::TestEnvGuard::set("DIDER_CONFIG_DIR", temp_dir.path());

        let bib = "@string{SOCG = {Proc. Annu. Sympos. Comput. Geom. }}\n\
                   @string{SOCG = \"Proc. Annu. Sympos. Comput. Geom.\"}\n\
                   @string{X = { Foo }}\n\
                   @string{X = \"Foo\"}\n\
                   @article{k, author = {A}, title = {T}, journal = IPL,\n\
                   booktitle = SOCG, year = 2000}\n";
        let (mut db, mut report) = fix_and_parse(bib, false).unwrap();
        assert!(report.macros_resolved.contains(&"IPL".to_string()));
        // The healed definition keeps the shortcuts file's padding.
        assert!(
            db.macros
                .iter()
                .any(|(k, v)| k == "IPL" && v == "Inform. Process. Lett. "),
            "{:?}",
            db.macros
        );
        // Padding is significant (macros are concatenated and BibTeX uses
        // the last definition), so both padded redefinitions survive parsing.
        assert_eq!(
            db.macros
                .iter()
                .filter(|(k, _)| k == "SOCG")
                .cloned()
                .collect::<Vec<_>>(),
            vec![
                (
                    "SOCG".to_string(),
                    "Proc. Annu. Sympos. Comput. Geom. ".to_string()
                ),
                (
                    "SOCG".to_string(),
                    "Proc. Annu. Sympos. Comput. Geom.".to_string()
                ),
            ],
            "{:?}",
            db.macros
        );
        assert_eq!(
            db.macros
                .iter()
                .filter(|(k, _)| k == "X")
                .cloned()
                .collect::<Vec<_>>(),
            vec![
                ("X".to_string(), " Foo ".to_string()),
                ("X".to_string(), "Foo".to_string()),
            ],
            "{:?}",
            db.macros
        );
        // ...and whole-file cleanup reports them as conflicting.
        clean_database(&mut db, &mut report, None);
        assert_eq!(
            report.notes.conflicting_macros,
            vec!["SOCG".to_string(), "X".to_string()]
        );
    }

    #[test]
    fn test_fix_args_no_visible_check_alias() {
        use clap::CommandFactory;

        #[derive(clap::Parser, Debug)]
        struct FixWrapper {
            #[command(flatten)]
            args: FixArgs,
        }

        let mut cmd = FixWrapper::command();
        let help = cmd.render_help().to_string();
        assert!(help.contains("--dry-run"), "help must contain --dry-run");
        // visible_alias would render '--check' in the options list
        assert!(
            !help.contains("--check"),
            "help must not advertise --check as a visible alias"
        );
    }

    #[test]
    fn test_fix_args_dry_run_and_in_place_conflict_with_output() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        #[derive(clap::Parser, Debug)]
        struct FixWrapper {
            #[command(flatten)]
            args: FixArgs,
        }
        use clap::Parser;
        assert!(FixWrapper::try_parse_from(["fix", "a.bib", "-c", "-o", "b.bib"]).is_err());
        assert!(FixWrapper::try_parse_from(["fix", "a.bib", "-c", "-i"]).is_err());
        assert!(FixWrapper::try_parse_from(["fix", "a.bib", "-i", "-o", "b.bib"]).is_err());
        assert!(FixWrapper::try_parse_from(["fix", "a.bib", "-i"]).is_ok());
    }

    #[tokio::test]
    async fn test_fix_default_is_preview_and_in_place_writes_backup() {
        // `run` loads the shortcuts registry and configured main bib.
        let _mutex = crate::config::TEST_ENV_MUTEX.lock().await;
        let temp_dir = tempfile::tempdir().unwrap();
        let bib = temp_dir.path().join("legacy.bib");
        let original = "@article(k2000,\n  author = {A},\n  title = {T},\n  year = {2000},\n  pages = {1-5}\n)\n";
        std::fs::write(&bib, original).unwrap();
        let base = FixArgs {
            file: bib.to_string_lossy().to_string(),
            dry_run: false,
            in_place: false,
            output: None,
            no_backup: false,
            strip_junk_fields: false,
        };

        run(base.clone()).await.unwrap();
        assert_eq!(
            std::fs::read_to_string(&bib).unwrap(),
            original,
            "default must not write"
        );
        assert!(!temp_dir.path().join("legacy.bib.bak").exists());

        run(FixArgs {
            in_place: true,
            ..base
        })
        .await
        .unwrap();
        let fixed = std::fs::read_to_string(&bib).unwrap();
        assert!(fixed.contains("@article{k2000,"), "{fixed}");
        assert!(fixed.contains("1--5"), "{fixed}");
        assert_eq!(
            std::fs::read_to_string(temp_dir.path().join("legacy.bib.bak")).unwrap(),
            original
        );
    }

    const MESSY_BIB: &str = r#"% My bibliography -- contact me@example.org

@book{vol93, title = {Volume 93}, year = 1993, editor = {Ed Itor}, publisher = {Pub}}
@string{SOCG91 = "Proc. 7th " # SOCG}
@inproceedings{a91,
  % checked against the proceedings
  author = {Ann Smith and Bo Lee},
  title = {On Foo Bar},
  booktitle = SOCG91,
  year = 1991,
  pages = {1-10},
  note = {},
  year = {1992}
}
@string{SOCG = {Sympos. Comput. Geom.}}
@string{UNUSED = {Nobody uses this}}
@article{j93, author = {Smith, A.}, title = {On Foo Bar}, journal = {J}, year = 1993, crossref = {vol93}}
@inproceedings{SL91, author = {Smith, A. and Lee, B.}, title = {On {Foo}-Bar}, year = {1991}, pages = {1--10}, url = {http://x.org}}
@article{wrongdoi, author = {Carl Jones}, title = {Something Else}, journal = {J}, year = 2000, doi = {10.1/abc}}
@article{rightdoi, author = {Dee Kay}, title = {Real Title}, journal = {J}, year = 2005, doi = {https://doi.org/10.1/ABC}}
@article{uni, author = {Paul Erdős and Kurt G\"odel}, title = {α-approximations — a “survey”}, journal = {J}, year = 2010, url = {http://x.org/é}}
"#;

    /// Runs `fix` on a file that BibTeX rejects, checks every cleanup step,
    /// that a second run changes nothing, and (when `bibtex` is installed)
    /// that BibTeX reads the result without errors.
    #[tokio::test]
    async fn test_fix_cleans_messy_file_idempotently() {
        let _mutex = crate::config::TEST_ENV_MUTEX.lock().await;
        let temp_dir = tempfile::tempdir().unwrap();
        let _guard = crate::config::TestEnvGuard::set("DIDER_CONFIG_DIR", temp_dir.path());
        let messy = temp_dir.path().join("messy.bib");
        let clean = temp_dir.path().join("clean.bib");
        let again = temp_dir.path().join("again.bib");
        std::fs::write(&messy, MESSY_BIB).unwrap();
        let args = |file: &Path, out: &Path| FixArgs {
            file: file.to_string_lossy().to_string(),
            dry_run: false,
            in_place: false,
            output: Some(out.to_string_lossy().to_string()),
            no_backup: false,
            strip_junk_fields: false,
        };
        run(args(&messy, &clean)).await.unwrap();
        let out = std::fs::read_to_string(&clean).unwrap();

        assert!(
            out.starts_with("% My bibliography -- contact me(at)example.org"),
            "{out}"
        );
        let pos = |needle: &str| {
            out.find(needle)
                .unwrap_or_else(|| panic!("{needle}\n{out}"))
        };
        assert!(pos("@string{SOCG =") < pos("@string{SOCG91 ="));
        assert!(out.contains("@string{UNUSED ="), "unused macros are kept");
        assert!(out.contains(
            "% checked against the proceedings\n% dider: dropped repeated field year = {1992}\n% former-key: SL91\n@inproceedings{a91,"
        ));
        assert!(!out.contains("@inproceedings{SL91"), "duplicate merged");
        assert!(
            out.contains("Paul Erd{\\H{o}}s and Kurt G{\\\"o}del"),
            "{out}"
        );
        assert!(
            out.contains("{$\\alpha$}-approximations --- a ``survey''"),
            "{out}"
        );
        assert!(out.contains("http://x.org/é"), "URLs are left as they are");
        assert!(out.contains("http://x.org"), "merge filled the url");
        assert!(!out.contains("note"), "empty field removed");
        assert!(
            pos("@article{j93") < pos("@book{vol93"),
            "crossref target moved last"
        );
        assert!(out.contains("@article{wrongdoi") && out.contains("@article{rightdoi"));

        run(args(&clean, &again)).await.unwrap();
        assert_eq!(out, std::fs::read_to_string(&again).unwrap(), "idempotent");
        assert_bibtex_reads(temp_dir.path(), "clean");
    }

    #[tokio::test]
    async fn test_fix_output_creates_missing_parent_directory() {
        let _mutex = crate::config::TEST_ENV_MUTEX.lock().await;
        let temp_dir = tempfile::tempdir().unwrap();
        let _guard = crate::config::TestEnvGuard::set("DIDER_CONFIG_DIR", temp_dir.path());
        let bib = temp_dir.path().join("in.bib");
        let original =
            "@article{k,\n  author = {A},\n  title = {T},\n  year = {2020},\n  pages = {1-5}\n}\n";
        std::fs::write(&bib, original).unwrap();
        let out = temp_dir.path().join("sub/dir/out.bib");
        run(FixArgs {
            file: bib.to_string_lossy().to_string(),
            dry_run: false,
            in_place: false,
            output: Some(out.to_string_lossy().to_string()),
            no_backup: false,
            strip_junk_fields: false,
        })
        .await
        .unwrap();
        let written = std::fs::read_to_string(&out).unwrap();
        assert!(written.contains("1--5"), "{written}");
        assert_eq!(std::fs::read_to_string(&bib).unwrap(), original);
    }

    #[tokio::test]
    async fn test_fix_output_to_existing_directory_fails_without_writing() {
        let _mutex = crate::config::TEST_ENV_MUTEX.lock().await;
        let temp_dir = tempfile::tempdir().unwrap();
        let _guard = crate::config::TestEnvGuard::set("DIDER_CONFIG_DIR", temp_dir.path());
        let bib = temp_dir.path().join("in.bib");
        let original = "@article{k, author = {A}, title = {T}, year = {2020}}\n";
        std::fs::write(&bib, original).unwrap();
        let out_dir = temp_dir.path().join("outdir.bib");
        std::fs::create_dir(&out_dir).unwrap();
        for no_backup in [false, true] {
            let res = run(FixArgs {
                file: bib.to_string_lossy().to_string(),
                dry_run: false,
                in_place: false,
                output: Some(out_dir.to_string_lossy().to_string()),
                no_backup,
                strip_junk_fields: false,
            })
            .await;
            assert!(res.is_err(), "no_backup={no_backup}");
            assert!(out_dir.is_dir());
            assert_eq!(std::fs::read_to_string(&bib).unwrap(), original);
            assert!(!temp_dir.path().join("outdir.bib.bak").exists());
        }
    }

    #[tokio::test]
    async fn test_fix_output_naming_the_input_file_rewrites_it_with_backup() {
        let _mutex = crate::config::TEST_ENV_MUTEX.lock().await;
        let temp_dir = tempfile::tempdir().unwrap();
        let _guard = crate::config::TestEnvGuard::set("DIDER_CONFIG_DIR", temp_dir.path());
        let bib = temp_dir.path().join("in.bib");
        let original = "@article{k, author = {A}, title = {T}, year = {2020}, pages = {1-5}}\n";
        std::fs::write(&bib, original).unwrap();
        run(FixArgs {
            file: bib.to_string_lossy().to_string(),
            dry_run: false,
            in_place: false,
            output: Some(bib.to_string_lossy().to_string()),
            no_backup: false,
            strip_junk_fields: false,
        })
        .await
        .unwrap();
        let written = std::fs::read_to_string(&bib).unwrap();
        assert!(written.contains("1--5"), "{written}");
        assert_eq!(
            std::fs::read_to_string(temp_dir.path().join("in.bib.bak")).unwrap(),
            original
        );
    }

    #[tokio::test]
    async fn test_fix_in_place_normalizes_crlf_and_backs_up_original_bytes() {
        let _mutex = crate::config::TEST_ENV_MUTEX.lock().await;
        let temp_dir = tempfile::tempdir().unwrap();
        let _guard = crate::config::TestEnvGuard::set("DIDER_CONFIG_DIR", temp_dir.path());
        let bib = temp_dir.path().join("crlf.bib");
        let original =
            "@article{k,\r\n  author = {A},\r\n  title = {T},\r\n  year = {2020}\r\n}\r\n";
        std::fs::write(&bib, original).unwrap();
        run(FixArgs {
            file: bib.to_string_lossy().to_string(),
            dry_run: false,
            in_place: true,
            output: None,
            no_backup: false,
            strip_junk_fields: false,
        })
        .await
        .unwrap();
        let fixed = std::fs::read_to_string(&bib).unwrap();
        assert!(!fixed.contains('\r'), "{fixed}");
        assert!(crate::parser::parse_bib(&fixed).unwrap().get("k").is_some());
        assert_eq!(
            std::fs::read(temp_dir.path().join("crlf.bib.bak")).unwrap(),
            original.as_bytes()
        );
    }

    #[tokio::test]
    async fn test_fix_in_place_empty_file_stays_empty_without_backup() {
        let _mutex = crate::config::TEST_ENV_MUTEX.lock().await;
        let temp_dir = tempfile::tempdir().unwrap();
        let _guard = crate::config::TestEnvGuard::set("DIDER_CONFIG_DIR", temp_dir.path());
        let bib = temp_dir.path().join("empty.bib");
        std::fs::write(&bib, "").unwrap();
        run(FixArgs {
            file: bib.to_string_lossy().to_string(),
            dry_run: false,
            in_place: true,
            output: None,
            no_backup: false,
            strip_junk_fields: false,
        })
        .await
        .unwrap();
        assert_eq!(std::fs::read_to_string(&bib).unwrap(), "");
        assert!(!temp_dir.path().join("empty.bib.bak").exists());
    }

    #[test]
    #[ignore = "design question: a leading UTF-8 BOM parses as a @comment holding the BOM and is re-emitted by fix/format; stripping it belongs to the shared parser (outside src/commands/), so decide there whether BOMs are dropped or kept"]
    fn test_fix_strips_leading_bom_instead_of_emitting_comment() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let (db, _report) = fix_and_parse(
            "\u{feff}@article{k, author = {A}, title = {T}, year = {2020}}\n",
            false,
        )
        .unwrap();
        let formatted = crate::formatter::format_bibliography(&db);
        assert!(!formatted.contains('\u{feff}'), "{formatted}");
        assert!(formatted.contains("@article{k,"));
    }

    fn assert_bibtex_reads(dir: &Path, stem: &str) {
        let aux = format!("\\relax\n\\citation{{*}}\n\\bibstyle{{plain}}\n\\bibdata{{{stem}}}\n");
        std::fs::write(dir.join("t.aux"), aux).unwrap();
        let Ok(status) = std::process::Command::new("bibtex")
            .arg("t")
            .current_dir(dir)
            .stdout(std::process::Stdio::null())
            .status()
        else {
            return; // bibtex is not installed
        };
        let log = std::fs::read_to_string(dir.join("t.blg")).unwrap_or_default();
        assert!(!log.contains("error message"), "bibtex errors:\n{log}");
        assert!(
            status.code().is_some_and(|c| c < 2),
            "bibtex failed:\n{log}"
        );
    }
}

#[cfg(test)]
#[path = "fix_bug_hunt_tests.rs"]
mod bug_hunt_tests;
