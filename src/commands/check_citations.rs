use crate::commands::extract;
use crate::config::Config;
use crate::latex_parser::LatexParser;
use crate::models::{BibDatabase, BibEntry};

use regex::Regex;
use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::LazyLock;
use std::time::{Duration, Instant};

/// How long a single `kpsewhich` lookup may run before the declared name
/// counts as not found through it (BibTeX inherits no such bound, but a
/// hung helper must not hang the check).
const KPSEWHICH_TIMEOUT: Duration = Duration::from_secs(2);

/// The `\bibliography`/`\addbibresource` commands, as in the LaTeX parser:
/// an optional `[...]` argument, then the brace group naming the files.
static BIBLIOGRAPHY_CMD_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\\(?:bibliography|addbibresource)\s*(?:\[[^\]]*\])?\s*\{([^}]+)\}").unwrap()
});

/// How a missing citation key resembles keys defined in the bibliography.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum KeySuggestion {
    CaseOnly(Vec<String>),
    Close(Vec<String>),
}

/// Outcome of `dider latex check`: which cited keys the bibliography lacks.
/// The text report and the `--json` document are both rendered from it.
#[derive(Debug, PartialEq, Eq, serde::Serialize)]
pub(crate) struct CitationCheck {
    pub tex_file: String,
    pub bib_file: String,
    /// Number of distinct cited keys (including those that are missing).
    pub total_citations: usize,
    /// Cited keys absent from the bibliography, sorted.
    pub missing: Vec<String>,
    /// True exactly when `missing` is empty (exit status 0).
    pub ok: bool,
    /// Human-readable typo/case hints for missing keys (excluded from JSON).
    #[serde(skip)]
    pub suggestions: Vec<(String, KeySuggestion)>,
}

pub fn run(file: &str, bib_arg: Option<String>, json: bool) -> anyhow::Result<()> {
    if file.is_empty() {
        anyhow::bail!("Usage: dider latex check <file.tex> [--bib local.bib]");
    }

    let tex_path = Path::new(file);
    if !tex_path.exists() {
        anyhow::bail!("LaTeX document not found: {}", tex_path.display());
    }
    if !tex_path.is_file() {
        anyhow::bail!(
            "LaTeX document is not a regular file: {}",
            tex_path.display()
        );
    }

    let (bib_paths, _) = resolve_bib_files(tex_path, bib_arg)?;
    let check = check_citations(tex_path, &bib_paths)?;
    let hint_lines = format_suggestion_lines(&check);
    crate::report_cache::save_latex_check_report(
        tex_path,
        &bib_paths,
        check.total_citations,
        &check.missing,
        hint_lines,
    );

    if json {
        crate::ui::print_json(&check)?;
    } else {
        print_check_report(&check);
    }
    if !check.ok {
        anyhow::bail!(
            "{} citation(s) missing from {}",
            check.missing.len(),
            check.bib_file
        );
    }
    Ok(())
}

pub(crate) fn check_citations(
    tex_path: &Path,
    bib_paths: &[PathBuf],
) -> anyhow::Result<CitationCheck> {
    let bib = load_source_bibs(bib_paths)?;
    // `\nocite{*}`/`\cite{*}` cite every entry, as in BibTeX and as
    // preflight counts them; the explicit keys alone would report 0.
    let keys = extract::effective_cited_keys(LatexParser::extract_citations(tex_path)?, &bib);
    if keys.is_empty() {
        eprintln!(
            "{}",
            crate::ui::warning(&format!("No citations found in {}", tex_path.display()))
        );
    }

    let total_citations = keys.len();
    let missing = missing_keys(&keys, &bib);
    let suggestions = collect_suggestions(&missing, &bib);

    Ok(CitationCheck {
        tex_file: tex_path.display().to_string(),
        bib_file: bib_paths
            .iter()
            .map(|p| p.display().to_string())
            .collect::<Vec<_>>()
            .join(", "),
        total_citations,
        ok: missing.is_empty(),
        missing,
        suggestions,
    })
}

fn format_suggestion_lines(check: &CitationCheck) -> Vec<String> {
    let hints: HashMap<&str, &KeySuggestion> = check
        .suggestions
        .iter()
        .map(|(k, s)| (k.as_str(), s))
        .collect();
    check
        .missing
        .iter()
        .map(|m| match hints.get(m.as_str()).copied() {
            Some(KeySuggestion::CaseOnly(cands)) => {
                format!("  - {m} (differs only in case from: {})", cands.join(", "))
            }
            Some(KeySuggestion::Close(cands)) => {
                format!("  - {m} (did you mean: {}?)", cands.join(", "))
            }
            None => format!("  - {m}"),
        })
        .collect()
}

fn print_check_report(check: &CitationCheck) {
    if check.ok {
        println!(
            "All {} citations are present in the bibliography.",
            check.total_citations
        );
        return;
    }
    println!("Found {} missing citations:", check.missing.len());
    for line in format_suggestion_lines(check) {
        println!("{line}");
    }
}

/// The bibliography files the `latex` checks (`check` and `preflight`) check
/// against, in priority order: an explicit `-b` file, else the `.bib` files
/// the document declares in `\bibliography` / `\addbibresource`, else the
/// configured `main_bib` that `latex extract` reads. The bool marks a
/// paper's own bibliography (explicit or declared), whose unused entries
/// preflight reports; `latex check` ignores it.
///
/// Declared names resolve the way BibTeX resolves them (see
/// [`declared_bibliographies_with`]): next to the paper, through
/// `BIBINPUTS`, through `kpsewhich`, or by basename against the configured
/// `main_bib`. Papers routinely declare several bibliographies in
/// alternative `\if` branches (an arXiv build's file and the journal's),
/// one of which may legitimately not exist, so an unresolved name is only
/// a warning when at least one declared file resolved; when none resolves
/// there is nothing the paper's citations can be checked against and the
/// miss is an error naming it, never the plain `main_bib` fallback:
/// checking against a different file than the paper names could pass a
/// paper whose bibliography is absent.
pub(crate) fn resolve_bib_files(
    tex_path: &Path,
    bib: Option<String>,
) -> anyhow::Result<(Vec<PathBuf>, bool)> {
    if let Some(bib) = bib {
        let path = PathBuf::from(bib);
        ensure_bib_file(&path)?;
        return Ok((vec![path], true));
    }
    let (declared, unresolved) = declared_bibliographies(tex_path)?;
    if !declared.is_empty() {
        if !unresolved.is_empty() {
            eprintln!(
                "{}",
                crate::ui::warning(&format!(
                    "bibliography file(s) named by the paper were not found and \
                     will be ignored (checking against the resolved file(s)): {}",
                    unresolved.join(", ")
                ))
            );
        }
        return Ok((declared, true));
    }
    if !unresolved.is_empty() {
        anyhow::bail!(
            "Bibliography file(s) named by the paper could not be found: {}. \
             Place them next to the paper, set BIBINPUTS, pass --bib <file> to \
             check against a bibliography elsewhere, or remove --nocfg so the \
             configured main_bib can be matched by name.",
            unresolved.join(", ")
        );
    }
    let bib_path = resolve_bib_path(None)?;
    Ok((vec![PathBuf::from(bib_path)], false))
}

/// Whether `path` is a readable-as-a-file bibliography: it exists and is a
/// regular file (a directory or FIFO named as a bibliography is reported,
/// not parsed).
fn ensure_bib_file(path: &Path) -> anyhow::Result<()> {
    if !path.exists() {
        anyhow::bail!("Bibliography file not found: {}", path.display());
    }
    if !path.is_file() {
        anyhow::bail!(
            "Bibliography file is not a regular file: {}",
            path.display()
        );
    }
    Ok(())
}

/// One directory of the `BIBINPUTS` search path.
#[derive(Debug, Clone)]
struct BibInputDir {
    dir: PathBuf,
    recursive: bool,
}

/// The `.bib` files the document (and the files it `\input`s) declares,
/// resolved for [`resolve_bib_files`] — [`declared_bibliographies_with`]
/// with the process's `BIBINPUTS`, the configured `main_bib`, and the
/// `kpsewhich` on `PATH`. Unresolved names are kept (formatted with the
/// file declaring them), unlike [`LatexParser::extract_bib_files`], so
/// the caller can warn about or report them instead of dropping them.
pub(crate) fn declared_bibliographies(
    tex_path: &Path,
) -> anyhow::Result<(Vec<PathBuf>, Vec<String>)> {
    let main_bib = configured_main_bib_path();
    declared_bibliographies_with(
        tex_path,
        &bibinputs_from_env(),
        main_bib.as_deref(),
        Path::new("kpsewhich"),
        KPSEWHICH_TIMEOUT,
    )
}

/// The configured `main_bib` a declared name may match by basename: the
/// global `main_bib`, else the effective one — unavailable under
/// `--nocfg`, which ignores `main_bib` — when it is an existing file.
fn configured_main_bib_path() -> Option<PathBuf> {
    if crate::config::is_nocfg() {
        return None;
    }
    let configured = extract::configured_source_bib();
    let configured = configured.trim();
    if configured.is_empty() {
        return None;
    }
    let path = PathBuf::from(crate::config::expand_tilde(configured));
    path.is_file().then_some(path)
}

/// Resolves every declared bibliography name of the document (and the
/// files it `\input`s), in order, deduplicated: first as the parser
/// resolves relative names — against the root document's directory,
/// then the declaring file's, staying inside the document tree — then
/// in each `BIBINPUTS` directory, then through `kpsewhich`, and finally
/// to `main_bib` when the name's basename is `main_bib`'s. The lookup
/// inputs are parameters so tests need neither the machine's TeX
/// installation nor its configuration.
fn declared_bibliographies_with(
    tex_path: &Path,
    bibinputs: &[BibInputDir],
    main_bib: Option<&Path>,
    kpsewhich_program: &Path,
    kpsewhich_timeout: Duration,
) -> anyhow::Result<(Vec<PathBuf>, Vec<String>)> {
    let docs = LatexParser::extract_document_files(tex_path)?;
    let canonical_tex = tex_path.canonicalize()?;
    let root_dir = canonical_tex
        .parent()
        .unwrap_or(Path::new("."))
        .to_path_buf();
    let mut resolved: Vec<PathBuf> = Vec::new();
    let mut seen: HashSet<PathBuf> = HashSet::new();
    let mut unresolved: Vec<String> = Vec::new();
    let mut unresolved_seen: HashSet<String> = HashSet::new();
    let mut search = DeclaredBibSearch {
        bibinputs,
        main_bib,
        kpsewhich_program,
        kpsewhich_timeout,
        kpsewhich_cache: HashMap::new(),
    };
    for doc in &docs {
        let including_dir = doc.parent().unwrap_or(&root_dir);
        for name in declared_bib_names_in(doc)? {
            let found = search.resolve(&name, &root_dir, including_dir);
            match found {
                Some(path) if seen.insert(path.clone()) => resolved.push(path),
                Some(_) => {}
                None => {
                    let entry = format!("'{name}' declared in {}", doc.display());
                    if unresolved_seen.insert(entry.clone()) {
                        unresolved.push(entry);
                    }
                }
            }
        }
    }
    Ok((resolved, unresolved))
}

/// The fallback search behind [`declared_bibliographies_with`]: the
/// `BIBINPUTS` directories, the `kpsewhich` program (with its timeout
/// and a per-file-name cache — alternative branches repeat names), and
/// the `main_bib` a name may match by basename.
struct DeclaredBibSearch<'a> {
    bibinputs: &'a [BibInputDir],
    main_bib: Option<&'a Path>,
    kpsewhich_program: &'a Path,
    kpsewhich_timeout: Duration,
    kpsewhich_cache: HashMap<String, Option<PathBuf>>,
}

impl DeclaredBibSearch<'_> {
    /// One declared bibliography name through the whole search: the
    /// document tree, then each `BIBINPUTS` directory, then
    /// `kpsewhich`, then `main_bib` by basename.
    fn resolve(&mut self, name: &str, root_dir: &Path, including_dir: &Path) -> Option<PathBuf> {
        if let Some(path) =
            crate::latex_parser::resolve_tex_resource(root_dir, including_dir, name, "bib")
        {
            return Some(path);
        }
        for input in self.bibinputs {
            if let Some(path) = find_in_bibinput_dir(&input.dir, name, input.recursive) {
                return Some(path);
            }
        }
        if let Some(path) = self.kpsewhich(&bib_file_name(name)) {
            return Some(path);
        }
        self.main_bib
            .and_then(|main| resolves_to_main_bib(name, main))
    }

    /// The cached `kpsewhich` answer for one file name.
    fn kpsewhich(&mut self, file_name: &str) -> Option<PathBuf> {
        if let Some(found) = self.kpsewhich_cache.get(file_name) {
            return found.clone();
        }
        let found = kpsewhich_lookup(self.kpsewhich_program, file_name, self.kpsewhich_timeout);
        self.kpsewhich_cache
            .insert(file_name.to_string(), found.clone());
        found
    }
}

/// `BIBINPUTS` from the environment: split on `:`, an empty element is
/// the default (the current directory, as in kpathsea), a trailing `//`
/// marks the directory recursive, and `~` expands to the home directory.
fn bibinputs_from_env() -> Vec<BibInputDir> {
    match std::env::var_os("BIBINPUTS") {
        Some(raw) => parse_bibinputs(&raw.to_string_lossy()),
        None => Vec::new(),
    }
}

/// Parses one `BIBINPUTS` value (see [`bibinputs_from_env`]).
fn parse_bibinputs(raw: &str) -> Vec<BibInputDir> {
    raw.split(':').map(parse_bibinput_element).collect()
}

/// Parses one `:`-separated `BIBINPUTS` element.
fn parse_bibinput_element(element: &str) -> BibInputDir {
    if element.is_empty() {
        return BibInputDir {
            dir: PathBuf::from("."),
            recursive: false,
        };
    }
    let recursive = element.ends_with("//");
    let trimmed = if recursive {
        let trimmed = element.trim_end_matches('/');
        if trimmed.is_empty() { "/" } else { trimmed }
    } else {
        element
    };
    BibInputDir {
        dir: PathBuf::from(crate::config::expand_tilde(trimmed)),
        recursive,
    }
}

/// The file names a declared `name` may carry on disk, as
/// [`crate::latex_parser::resolve_tex_resource`] tries them: with the
/// `.bib` suffix completed first, then the name as written.
fn bib_candidates(name: &str) -> Vec<String> {
    let name = name.trim();
    if name.ends_with(".bib") {
        vec![name.to_string()]
    } else {
        vec![format!("{name}.bib"), name.to_string()]
    }
}

/// `name` as a file name for `kpsewhich`: the `.bib` suffix completed.
fn bib_file_name(name: &str) -> String {
    let name = name.trim();
    if name.ends_with(".bib") {
        name.to_string()
    } else {
        format!("{name}.bib")
    }
}

/// Finds `name` in one `BIBINPUTS` directory, recursively below it when
/// the element carried the `//` suffix.
fn find_in_bibinput_dir(dir: &Path, name: &str, recursive: bool) -> Option<PathBuf> {
    // The hit must stay inside the searched directory: a declared name
    // carrying `..` (or an absolute path) must not walk out of the
    // `BIBINPUTS` directory it is looked up in, any more than the
    // relative lookup may walk out of the document tree.
    let dir_canonical = dir.canonicalize().ok();
    for candidate in bib_candidates(name) {
        if let Some(path) = canonical_file(&dir.join(&candidate))
            && dir_canonical
                .as_deref()
                .is_some_and(|root| path.starts_with(root))
        {
            return Some(path);
        }
    }
    if recursive {
        find_bib_recursively(dir, name)
    } else {
        None
    }
}

/// Finds `name` below `dir`, at most eight directory levels down,
/// without following symlinked directories.
fn find_bib_recursively(dir: &Path, name: &str) -> Option<PathBuf> {
    let candidates = bib_candidates(name);
    let mut stack = vec![(dir.to_path_buf(), 0usize)];
    while let Some((current, depth)) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&current) else {
            continue;
        };
        let mut paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
        paths.sort();
        for path in &paths {
            let is_candidate = path
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| candidates.iter().any(|c| c == n));
            if is_candidate && let Some(found) = canonical_file(path) {
                return Some(found);
            }
        }
        if depth < 8 {
            for path in paths.into_iter().rev() {
                if path.is_dir() && !path.is_symlink() {
                    stack.push((path, depth + 1));
                }
            }
        }
    }
    None
}

/// `kpsewhich <file_name>` (no shell): the printed path when the program
/// is on `PATH`, exits successfully, and finishes within `timeout`;
/// every failure — absent program, timeout, non-zero exit, empty or
/// non-file output — is simply "not found".
fn kpsewhich_lookup(program: &Path, file_name: &str, timeout: Duration) -> Option<PathBuf> {
    let mut child = Command::new(program)
        .arg(file_name)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let deadline = Instant::now().checked_add(timeout)?;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(10)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    };
    if !status.success() {
        return None;
    }
    let mut output = String::new();
    child.stdout.take()?.read_to_string(&mut output).ok()?;
    let found = output.lines().next()?.trim();
    if found.is_empty() {
        return None;
    }
    canonical_file(&PathBuf::from(found))
}

/// Resolves `name` to `main` when both share a basename (the `.bib`
/// suffix aside): the paper says `\bibliography{geometry}` and the
/// configured `main_bib` is `~/papers/bib/geometry.bib`.
fn resolves_to_main_bib(name: &str, main: &Path) -> Option<PathBuf> {
    let declared = bib_stem(Path::new(name))?;
    (declared == bib_stem(main)?)
        .then(|| canonical_file(main).unwrap_or_else(|| main.to_path_buf()))
}

/// The basename of `path` without a `.bib` suffix, for
/// [`resolves_to_main_bib`].
fn bib_stem(path: &Path) -> Option<String> {
    let stem = path.file_stem()?.to_str()?;
    let stem = stem.strip_suffix(".bib").unwrap_or(stem);
    (!stem.is_empty()).then(|| stem.to_string())
}

/// The canonical path of `path` when it is a regular file.
fn canonical_file(path: &Path) -> Option<PathBuf> {
    let canonical = path.canonicalize().ok()?;
    canonical.is_file().then_some(canonical)
}

/// The bibliography names declared in one `.tex` file, in order, comments
/// and literal (verbatim) regions stripped as the parser strips them.
fn declared_bib_names_in(doc: &Path) -> anyhow::Result<Vec<String>> {
    let raw = read_tex_lossy(doc)?;
    let content = crate::latex_parser::strip_latex_comments(&raw);
    let mut names = Vec::new();
    for cap in BIBLIOGRAPHY_CMD_RE.captures_iter(&content) {
        if cap
            .get(0)
            .is_some_and(|m| preceded_by_odd_backslashes(content.as_bytes(), m.start()))
        {
            continue;
        }
        let Some(arg) = cap.get(1) else { continue };
        for name in arg.as_str().split(',') {
            let name = name.trim();
            if !name.is_empty() {
                names.push(name.to_string());
            }
        }
    }
    Ok(names)
}

/// Reads a `.tex` source decoding invalid UTF-8 lossily, as the parser
/// does; a read failure (unreadable file) is reported, not swallowed.
fn read_tex_lossy(path: &Path) -> anyhow::Result<String> {
    let bytes = std::fs::read(path)
        .map_err(|e| anyhow::anyhow!("Failed to read LaTeX file {}: {e}", path.display()))?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

fn preceded_by_odd_backslashes(bytes: &[u8], idx: usize) -> bool {
    let mut count = 0usize;
    let mut j = idx;
    while j > 0 && bytes[j - 1] == b'\\' {
        count += 1;
        j -= 1;
    }
    count % 2 == 1
}

/// Loads the source bibliography: a single file exactly as
/// `crate::parser::load_bib_file` loads it, several files stacked in order
/// with the first key winning and headers merged (as
/// `extract::load_sources` stacks them) — never through the
/// duplicate-merging `Merger`, which would drop or fold entries. A key
/// repeated across files is reported on stderr (within one file the
/// parser already warns); stacking keeps the first entry, as BibTeX
/// keeps the first definition it reads.
pub(crate) fn load_source_bibs(paths: &[PathBuf]) -> anyhow::Result<BibDatabase> {
    anyhow::ensure!(!paths.is_empty(), "no bibliography file to check against");
    for path in paths {
        ensure_bib_file(path)?;
    }
    if paths.len() == 1 {
        return crate::parser::load_bib_file(&paths[0])
            .map_err(|e| anyhow::anyhow!("Failed to parse bib file: {:#}", e));
    }
    stack_source_bibs(paths)
}

/// Whether two entries say the same thing (type and fields, ignoring case of
/// the type and runs of whitespace), so identical copies of one entry in a
/// paper bib and the main bib are not reported as conflicts.
fn same_entry(a: &BibEntry, b: &BibEntry) -> bool {
    let squash = |v: &str| v.split_whitespace().collect::<Vec<_>>().join(" ");
    a.entry_type.eq_ignore_ascii_case(&b.entry_type)
        && a.fields.len() == b.fields.len()
        && a.fields.iter().all(|(name, value)| {
            b.fields
                .get(name)
                .is_some_and(|other| squash(value) == squash(other))
        })
}

/// Stacks several bibliography files in order (see [`load_source_bibs`]),
/// warning about each key that two of them define differently.
fn stack_source_bibs(paths: &[PathBuf]) -> anyhow::Result<BibDatabase> {
    let mut combined = BibDatabase::new();
    let mut first_file: HashMap<String, (usize, usize)> = HashMap::new();
    let mut conflicts: std::collections::BTreeMap<(usize, usize), Vec<String>> =
        std::collections::BTreeMap::new();
    for (index, path) in paths.iter().enumerate() {
        let db = crate::parser::load_bib_file(path)
            .map_err(|e| anyhow::anyhow!("Failed to parse bib file {}: {:#}", path.display(), e))?;
        extract::merge_all_headers(&db, &mut combined);
        for entry in db.entries {
            match first_file.entry(entry.key.clone()) {
                Entry::Vacant(slot) => {
                    slot.insert((index, combined.entries.len()));
                    combined.entries.push(entry);
                }
                Entry::Occupied(slot) => {
                    let (first, position) = *slot.get();
                    if first != index && !same_entry(&combined.entries[position], &entry) {
                        conflicts.entry((first, index)).or_default().push(entry.key);
                    }
                }
            }
        }
    }
    for ((first, later), keys) in &conflicts {
        warn_conflicting_keys(&paths[*first], &paths[*later], keys);
    }
    Ok(combined)
}

/// One warning per pair of files that define some keys differently; the
/// entry from the earlier file is the one used.
fn warn_conflicting_keys(first: &Path, later: &Path, keys: &[String]) {
    const SHOWN: usize = 5;
    let mut list = keys
        .iter()
        .take(SHOWN)
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join(", ");
    if keys.len() > SHOWN {
        list.push_str(&format!(", ... ({} more)", keys.len() - SHOWN));
    }
    eprintln!(
        "Warning: {} key(s) defined differently in {} and {} (using the entry from {}): {}",
        keys.len(),
        first.display(),
        later.display(),
        first.display(),
        list
    );
}

/// The configured bibliography the `latex` checks fall back to: the explicit
/// `--bib` file, else the configured `main_bib` that `latex extract` reads
/// (the global `main_bib`, else the effective one; unavailable under
/// `--nocfg`).
pub(crate) fn resolve_bib_path(bib_arg: Option<String>) -> anyhow::Result<String> {
    resolve_bib_path_with(bib_arg, extract::configured_source_bib)
}

/// [`resolve_bib_path`] with the configured default bibliography taken from
/// `configured` (empty when unset).
pub(crate) fn resolve_bib_path_with(
    bib_arg: Option<String>,
    configured: impl FnOnce() -> String,
) -> anyhow::Result<String> {
    if let Some(b) = bib_arg {
        return Ok(b);
    }
    if crate::config::is_nocfg() {
        anyhow::bail!("--nocfg ignores main_bib; pass the bibliography with --bib.");
    }
    // The configured value first: a project-local main_bib is valid even
    // when no global configuration file exists.
    let p = configured();
    if p.is_empty() {
        if !Config::exists() && Config::find_local_config_file().is_none() {
            anyhow::bail!("Configuration file does not exist. Run \"dider config init\".");
        }
        eprintln!(
            "{}",
            crate::ui::hint("Run \"dider config set main <path>\" or pass --bib.")
        );
        anyhow::bail!("main_bib not configured.");
    }
    Ok(p)
}

/// The cited `keys` that `bib` does not define, in the order given.
pub(crate) fn missing_keys(keys: &[String], bib: &BibDatabase) -> Vec<String> {
    let existing = bib.key_set();
    keys.iter()
        .filter(|k| !existing.contains(k.as_str()))
        .cloned()
        .collect()
}

pub(crate) fn collect_suggestions(
    missing: &[String],
    bib: &BibDatabase,
) -> Vec<(String, KeySuggestion)> {
    missing
        .iter()
        .filter_map(|key| suggest_similar_key(key, bib).map(|s| (key.clone(), s)))
        .collect()
}

fn normalize_key(key: &str) -> String {
    key.chars()
        .map(|c| match c {
            ':' | '_' | '-' | '.' | '/' => '_',
            other => other,
        })
        .collect::<String>()
        .to_lowercase()
}

fn sep_signature(key: &str) -> String {
    key.chars()
        .filter(|c| matches!(c, ':' | '_' | '-' | '.' | '/'))
        .collect()
}

fn allowed_key_edits(norm_len: usize) -> usize {
    if norm_len <= 3 {
        0
    } else if norm_len <= 7 {
        1
    } else {
        2
    }
}

pub(crate) fn suggest_similar_key(missing: &str, bib: &BibDatabase) -> Option<KeySuggestion> {
    let mut candidates: Vec<&str> = bib.entries.iter().map(|e| e.key.as_str()).collect();
    candidates.sort_unstable();
    candidates.dedup();

    let case_matches: Vec<String> = candidates
        .iter()
        .filter(|&&c| c.eq_ignore_ascii_case(missing) && c != missing)
        .take(3)
        .map(|&c| c.to_string())
        .collect();
    if !case_matches.is_empty() {
        return Some(KeySuggestion::CaseOnly(case_matches));
    }

    let norm_m = normalize_key(missing);
    let len_m = norm_m.chars().count();
    let allowed = allowed_key_edits(len_m);
    let sep_m = sep_signature(missing);
    let mut best_score = usize::MAX;
    let mut best: Vec<String> = Vec::new();
    for cand in candidates {
        let Some(score) = close_key_score(missing, cand, &norm_m, len_m, allowed, &sep_m) else {
            continue;
        };
        if score < best_score {
            best_score = score;
            best.clear();
            best.push(cand.to_string());
        } else if score == best_score && best.len() < 3 {
            best.push(cand.to_string());
        }
    }
    (!best.is_empty()).then_some(KeySuggestion::Close(best))
}

fn close_key_score(
    missing: &str,
    cand: &str,
    norm_m: &str,
    len_m: usize,
    allowed: usize,
    sep_m: &str,
) -> Option<usize> {
    if cand == missing {
        return None;
    }
    let norm_c = normalize_key(cand);
    if len_m.abs_diff(norm_c.chars().count()) > allowed {
        return None;
    }
    let edits = strsim::osa_distance(norm_m, &norm_c);
    if edits > allowed {
        return None;
    }
    let sep_penalty = usize::from(sep_m != sep_signature(cand));
    let case_penalty = usize::from(norm_m == norm_c);
    Some(edits * 10 + sep_penalty + case_penalty)
}

#[cfg(test)]
#[path = "check_citations_tests.rs"]
mod tests;
