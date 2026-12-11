use regex::Regex;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

/// Matches a citation command; group 1 is the command name without the
/// leading backslash (e.g. `cite`, `parencites`, `Autocite*`).
pub(crate) static CITE_CMD_START: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\\([a-zA-Z]*[cC]ite[a-zA-Z*]*|nocite\*?)").unwrap());
/// Matches one citation argument group anchored at the current position:
/// group 1 = optional arguments plus the opening brace, group 2 = the key
/// list, group 3 = the closing brace.
pub(crate) static CITE_ARG_GROUP: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\A((?:\s*\[[^\]]*\])*\s*\{)([^}]+)(\})").unwrap());
pub(crate) static INCLUDE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\\(?:input|include|subfile)\s*\{([^}]+)\}").unwrap());
static BIBLIOGRAPHY_CMD_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\\(?:bibliography|addbibresource)\s*(?:\[[^\]]*\])?\s*\{([^}]+)\}").unwrap()
});

/// Returns `true` for the biblatex multicite commands, which take any number
/// of `[pre][post]{keys}` groups. Every other citation command takes exactly
/// one key-list group; a brace group following it is ordinary text.
pub(crate) fn is_multicite_command(cmd: &str) -> bool {
    matches!(
        cmd.trim_end_matches('*'),
        "cites"
            | "Cites"
            | "parencites"
            | "Parencites"
            | "footcites"
            | "footcitetexts"
            | "smartcites"
            | "Smartcites"
            | "textcites"
            | "Textcites"
            | "supercites"
            | "autocites"
            | "Autocites"
            | "fullcites"
            | "Fullcites"
            | "footfullcites"
            | "Footfullcites"
            | "Supercites"
            | "Footcites"
            | "Footcitetexts"
    )
}

/// Strips LaTeX comments from `raw`, so multi-line arguments can be matched
/// by a single regex pass. Literal/ignored regions are blanked to spaces
/// (newlines preserved) in the same pass: bodies of `verbatim`-family,
/// `lstlisting`, `minted`, `comment` and `filecontents` environments, which
/// LaTeX does not execute, and inline `\verb`/`\lstinline` spans. A `%`
/// inside such a region is not a comment, and a commented-out
/// `\begin{verbatim}` does not start a region.
pub(crate) fn strip_latex_comments(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut state = ScanState::Normal;
    let mut i = 0;
    while i < bytes.len() {
        i = scan_step(bytes, i, &mut state, &mut out);
    }
    String::from_utf8_lossy(&out).into_owned()
}

enum ScanState {
    Normal,
    Comment,
    IgnoredEnv(Vec<u8>),
    Inline(u8),
    BracedInline(u32),
}

fn blank_byte(b: u8) -> u8 {
    if matches!(b, b'\n' | b'\r') { b } else { b' ' }
}

fn push_blank_range(out: &mut Vec<u8>, range: &[u8]) {
    out.extend(range.iter().map(|&b| blank_byte(b)));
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

fn scan_step(bytes: &[u8], i: usize, state: &mut ScanState, out: &mut Vec<u8>) -> usize {
    match state {
        ScanState::Comment => {
            out.push(blank_byte(bytes[i]));
            if bytes[i] == b'\n' {
                *state = ScanState::Normal;
            }
            i + 1
        }
        ScanState::IgnoredEnv(marker) => {
            if bytes[i..].starts_with(marker.as_slice()) {
                let end = i + marker.len();
                push_blank_range(out, &bytes[i..end]);
                *state = ScanState::Normal;
                end
            } else {
                out.push(blank_byte(bytes[i]));
                i + 1
            }
        }
        ScanState::Inline(delim) => {
            let delim = *delim;
            out.push(blank_byte(bytes[i]));
            if bytes[i] == delim || bytes[i] == b'\n' {
                *state = ScanState::Normal;
            }
            i + 1
        }
        ScanState::BracedInline(depth) => {
            let (b, old) = (bytes[i], *depth);
            out.push(blank_byte(b));
            let new_depth = match b {
                b'{' => old + 1,
                b'}' => old.saturating_sub(1),
                _ => old,
            };
            if new_depth == 0 {
                *state = ScanState::Normal;
            } else if let ScanState::BracedInline(d) = state {
                *d = new_depth;
            }
            i + 1
        }
        ScanState::Normal => scan_normal_step(bytes, i, state, out),
    }
}

fn scan_normal_step(bytes: &[u8], i: usize, state: &mut ScanState, out: &mut Vec<u8>) -> usize {
    let b = bytes[i];
    if b == b'%' && !preceded_by_odd_backslashes(bytes, i) {
        *state = ScanState::Comment;
        out.push(b' ');
        return i + 1;
    }
    if b != b'\\' || preceded_by_odd_backslashes(bytes, i) {
        out.push(b);
        return i + 1;
    }
    if let Some((name, after)) = parse_ignored_begin(bytes, i) {
        let line_end = find_byte(bytes, after, b'\n').unwrap_or(bytes.len());
        push_blank_range(out, &bytes[i..line_end]);
        *state = ScanState::IgnoredEnv(format!("\\end{{{name}}}").into_bytes());
        return line_end;
    }
    if let Some((next_state, content_start)) = parse_inline_literal(bytes, i) {
        push_blank_range(out, &bytes[i..content_start]);
        *state = next_state;
        return content_start;
    }
    out.push(b);
    i + 1
}

fn find_byte(bytes: &[u8], from: usize, target: u8) -> Option<usize> {
    bytes[from..]
        .iter()
        .position(|&b| b == target)
        .map(|p| from + p)
}

fn skip_spaces_tabs(bytes: &[u8], mut j: usize) -> usize {
    while j < bytes.len() && matches!(bytes[j], b' ' | b'\t') {
        j += 1;
    }
    j
}

fn parse_ignored_begin(bytes: &[u8], i: usize) -> Option<(String, usize)> {
    if !bytes[i..].starts_with(b"\\begin") {
        return None;
    }
    let j = skip_ascii_whitespace(bytes, i + 6);
    if bytes.get(j) != Some(&b'{') {
        return None;
    }
    let start = j + 1;
    let mut k = start;
    while k < bytes.len() && !matches!(bytes[k], b'}' | b'\n') {
        k += 1;
    }
    if bytes.get(k) != Some(&b'}') {
        return None;
    }
    let name = std::str::from_utf8(&bytes[start..k]).ok()?.trim();
    is_ignored_environment(name).then(|| (name.to_string(), k + 1))
}

fn skip_ascii_whitespace(bytes: &[u8], mut j: usize) -> usize {
    while j < bytes.len() && bytes[j].is_ascii_whitespace() {
        j += 1;
    }
    j
}

fn is_ignored_environment(name: &str) -> bool {
    [
        "verbatim",
        "verbatim*",
        "Verbatim",
        "Verbatim*",
        "BVerbatim",
        "BVerbatim*",
        "LVerbatim",
        "LVerbatim*",
        "lstlisting",
        "lstlisting*",
        "minted",
        "comment",
        "filecontents",
        "filecontents*",
    ]
    .contains(&name)
}

fn parse_inline_literal(bytes: &[u8], i: usize) -> Option<(ScanState, usize)> {
    let name_start = i + 1;
    let mut j = name_start;
    while j < bytes.len() && bytes[j].is_ascii_alphabetic() {
        j += 1;
    }
    let name = std::str::from_utf8(bytes.get(name_start..j)?).ok()?;
    if !["verb", "Verb", "lstinline"].contains(&name) {
        return None;
    }
    if bytes.get(j) == Some(&b'*') {
        j += 1;
    }
    j = skip_spaces_tabs(bytes, j);
    if name == "lstinline" && bytes.get(j) == Some(&b'[') {
        j = skip_spaces_tabs(bytes, find_byte(bytes, j, b']')? + 1);
    }
    let opener = *bytes.get(j)?;
    if opener == b'\n' || opener == b'\\' {
        return None;
    }
    if opener == b'{' {
        Some((ScanState::BracedInline(1), j + 1))
    } else {
        Some((ScanState::Inline(opener), j + 1))
    }
}

/// Resolves a relative `\input`/`\include`/`\subfile`/`\bibliography` argument the way
/// LaTeX does: against the root document's directory first, then against the
/// directory of the including file. `ext` (e.g. `tex`) is appended when the
/// name does not already carry it. Returns the canonical path only when it
/// exists and stays inside `root_dir`.
pub(crate) fn resolve_tex_resource(
    root_dir: &Path,
    including_dir: &Path,
    name: &str,
    ext: &str,
) -> Option<PathBuf> {
    let name = name.trim();
    if name.is_empty() || Path::new(name).is_absolute() {
        return None;
    }
    let suffix = format!(".{ext}");
    let mut candidates = vec![name.to_string()];
    if !name.ends_with(&suffix) {
        candidates.insert(0, format!("{name}{suffix}"));
    }
    let mut dirs = vec![root_dir];
    if including_dir != root_dir {
        dirs.push(including_dir);
    }
    for dir in dirs {
        for candidate in &candidates {
            if let Ok(canonical) = dir.join(candidate).canonicalize()
                && canonical.is_file()
                && canonical.starts_with(root_dir)
            {
                return Some(canonical);
            }
        }
    }
    None
}

pub(crate) fn is_non_citation_command(cmd: &str) -> bool {
    matches!(
        cmd,
        "citestyle"
            | "citestyle*"
            | "setcitestyle"
            | "setcitestyle*"
            | "citereset"
            | "citereset*"
            | "citeresetracker"
            | "citeresetracker*"
    )
}

pub(crate) fn strip_latex_comment(line: &str) -> &str {
    let mut escaped = false;
    for (idx, ch) in line.char_indices() {
        if ch == '\\' {
            escaped = !escaped;
            continue;
        }
        if ch == '%' && !escaped {
            return &line[..idx];
        }
        escaped = false;
    }
    line
}

/// The citation keys of a document, and whether it cites the whole
/// bibliography (`\nocite{*}`).
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct CitedKeys {
    /// Explicitly cited keys, sorted.
    pub keys: Vec<String>,
    /// `true` when a `*` key (`\nocite{*}`) pulls in every bibliography entry.
    pub all: bool,
}

/// Reads a `.tex` source decoding invalid UTF-8 lossily: sources may be in
/// Latin-1 (`\usepackage[latin1]{inputenc}`), and the ASCII commands and
/// keys this parser extracts survive the replacement characters.
fn read_tex_file_lossy(path: &Path) -> anyhow::Result<String> {
    let bytes = std::fs::read(path)
        .map_err(|e| anyhow::anyhow!("Failed to read LaTeX file {}: {e}", path.display()))?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// True when a trimmed citation key is, or embeds, a TeX macro parameter
/// (`#1`..`#9`, `##1`..): inside a macro definition such a key is filled in
/// by the macro's caller (e.g. `\cite[#1]{#2}` in
/// `\providecommand{\citeY}[2]{...}`), never a literal bibliography key.
/// `##1` matches because its second `#` precedes the digit, and a key made
/// only of `#`s (a parameter sigil left behind when comment blanking ate
/// the rest) is not a key either.
fn is_macro_parameter_key(key: &str) -> bool {
    let bytes = key.as_bytes();
    !bytes.is_empty()
        && (bytes.iter().all(|&b| b == b'#')
            || bytes
                .windows(2)
                .any(|w| w[0] == b'#' && matches!(w[1], b'1'..=b'9')))
}

/// True for the definition commands that introduce a control-sequence
/// name a citation match must not be mistaken for. `\newenvironment`
/// names are plain text, never citation matches; parameter keys in its
/// bodies are dropped by [`is_macro_parameter_key`] like everywhere else.
fn is_macro_definition_command(name: &str) -> bool {
    matches!(
        name,
        "newcommand"
            | "renewcommand"
            | "providecommand"
            | "DeclareRobustCommand"
            | "def"
            | "gdef"
            | "edef"
            | "xdef"
    )
}

/// The command name after the backslash at `start`, when it is a control
/// word (letters only), with the offset just past it.
fn tex_command_name(bytes: &[u8], start: usize) -> Option<(&str, usize)> {
    let name_start = start.checked_add(1)?;
    let mut pos = name_start;
    while pos < bytes.len() && bytes[pos].is_ascii_alphabetic() {
        pos += 1;
    }
    let name = std::str::from_utf8(bytes.get(name_start..pos)?).ok()?;
    (!name.is_empty()).then_some((name, pos))
}

/// The offset just past the control sequence token at `start` (a control
/// word, or a single symbol such as `\%`).
fn consume_control_sequence(bytes: &[u8], start: usize) -> Option<usize> {
    if bytes.get(start) != Some(&b'\\') {
        return None;
    }
    let mut pos = start + 1;
    if !bytes.get(pos)?.is_ascii_alphabetic() {
        return Some(pos + 1);
    }
    while pos < bytes.len() && bytes[pos].is_ascii_alphabetic() {
        pos += 1;
    }
    Some(pos)
}

/// The offset just past the brace group opening at `start`, honouring
/// nesting and escaped braces.
fn braced_group_end(bytes: &[u8], start: usize) -> Option<usize> {
    let mut depth = 0usize;
    let mut pos = start;
    while pos < bytes.len() {
        if !preceded_by_odd_backslashes(bytes, pos) {
            match bytes[pos] {
                b'{' => depth += 1,
                b'}' => {
                    depth = depth.checked_sub(1)?;
                    if depth == 0 {
                        return Some(pos + 1);
                    }
                }
                _ => {}
            }
        }
        pos += 1;
    }
    None
}

/// The span of the control-sequence name a definition command introduces,
/// given the offset just past the definition command itself: braced
/// (`\newcommand{\citeY}...`) or bare (`\newcommand\citeY...`,
/// `\def\citeY#1...`), with an optional `*` and whitespace before it.
fn definition_name_span(bytes: &[u8], after_command: usize) -> Option<(usize, usize)> {
    let mut pos = skip_ascii_whitespace(bytes, after_command);
    if bytes.get(pos) == Some(&b'*') {
        pos = skip_ascii_whitespace(bytes, pos + 1);
    }
    match bytes.get(pos) {
        Some(b'\\') => consume_control_sequence(bytes, pos).map(|end| (pos, end)),
        Some(b'{') => {
            let group_end = braced_group_end(bytes, pos)?;
            let inner = skip_ascii_whitespace(bytes, pos + 1);
            let end = consume_control_sequence(bytes, inner)?;
            (end <= group_end).then_some((inner, end))
        }
        _ => None,
    }
}

/// Byte spans of the names introduced by macro definitions in `content`.
/// A citation match starting exactly at such a name is the definition
/// itself, not an invocation: for an unbraced name the citation regex
/// otherwise consumes the `[nargs]` bracket as a citation optional
/// argument and misreads the definition body as its key list (the body
/// `{1}` yielded the bare key `1`, and `{\cite[#1]{#2}}` yielded the
/// composite key `\cite[#1]{#2`). Usages of the defined macro elsewhere
/// keep their literal keys; parameter keys inside bodies are dropped by
/// [`is_macro_parameter_key`].
fn macro_definition_name_spans(content: &str) -> Vec<(usize, usize)> {
    let bytes = content.as_bytes();
    let mut spans = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] != b'\\' || preceded_by_odd_backslashes(bytes, i) {
            i += 1;
            continue;
        }
        let Some((name, after)) = tex_command_name(bytes, i) else {
            i += 1;
            continue;
        };
        if is_macro_definition_command(name)
            && let Some(span) = definition_name_span(bytes, after)
        {
            spans.push(span);
        }
        i = after;
    }
    spans
}

pub struct LatexParser {
    keys: HashSet<String>,
    cites_all: bool,
    visited: HashSet<PathBuf>,
    root_dir: PathBuf,
}

impl LatexParser {
    pub const MAX_INCLUDE_DEPTH: usize = 32;

    pub fn extract_keys(tex_path: &Path) -> anyhow::Result<Vec<String>> {
        Ok(Self::extract_citations(tex_path)?.keys)
    }

    /// The explicitly cited keys of `tex_path` (following `\input`,
    /// `\include` and `\subfile`), plus whether `\nocite{*}` cites every entry.
    pub fn extract_citations(tex_path: &Path) -> anyhow::Result<CitedKeys> {
        if !tex_path.exists() {
            anyhow::bail!("LaTeX document not found: {}", tex_path.display());
        }
        let canonical_tex = tex_path.canonicalize()?;
        let root_dir = canonical_tex
            .parent()
            .unwrap_or(Path::new("."))
            .to_path_buf();
        let mut parser = Self {
            keys: HashSet::new(),
            cites_all: false,
            visited: HashSet::new(),
            root_dir,
        };
        parser.parse_file(&canonical_tex, 0)?;
        let mut keys: Vec<String> = parser.keys.into_iter().collect();
        keys.sort();
        Ok(CitedKeys {
            keys,
            all: parser.cites_all,
        })
    }

    fn parse_file(&mut self, path: &Path, depth: usize) -> anyhow::Result<()> {
        if depth > Self::MAX_INCLUDE_DEPTH {
            anyhow::bail!(
                "\\input/\\include/\\subfile nesting exceeds {} levels at {}",
                Self::MAX_INCLUDE_DEPTH,
                path.display()
            );
        }
        if !path.exists() {
            return Ok(());
        }
        let Ok(canonical) = path.canonicalize() else {
            return Ok(());
        };
        if !canonical.starts_with(&self.root_dir) {
            return Ok(());
        }
        if !self.visited.insert(canonical.clone()) {
            return Ok(());
        }

        let raw_content = read_tex_file_lossy(path)?;

        let content = strip_latex_comments(&raw_content);
        drop(raw_content);

        self.extract_citations_from_text(&content);
        let includes = self.collect_includes(&canonical, &content);
        drop(content);

        for target in includes {
            self.parse_file(&target, depth + 1)?;
        }

        Ok(())
    }

    fn record_citation_keys(&mut self, keys_str: &str) {
        for k in keys_str.split(',') {
            let trimmed = k.trim();
            if trimmed == "*" {
                self.cites_all = true;
            } else if !trimmed.is_empty() && !is_macro_parameter_key(trimmed) {
                self.keys.insert(trimmed.to_string());
            }
        }
    }

    fn extract_citations_from_text(&mut self, content: &str) {
        let defined_names = macro_definition_name_spans(content);
        for mat in CITE_CMD_START.find_iter(content) {
            if preceded_by_odd_backslashes(content.as_bytes(), mat.start()) {
                continue;
            }
            // A match at a name a macro definition introduces is the
            // definition, not a citation invocation.
            if defined_names.iter().any(|&(start, _)| start == mat.start()) {
                continue;
            }
            let cmd_str = mat.as_str().trim_start_matches('\\');
            if is_non_citation_command(cmd_str) {
                continue;
            }
            let multiple = is_multicite_command(cmd_str);
            let mut curr = mat.end();
            while let Some(caps) = CITE_ARG_GROUP.captures(&content[curr..]) {
                if let Some(keys_match) = caps.get(2) {
                    self.record_citation_keys(keys_match.as_str());
                }
                let Some(whole) = caps.get(0) else {
                    break;
                };
                curr += whole.end();
                if !multiple {
                    break;
                }
            }
        }
    }

    fn collect_includes(&self, canonical: &Path, content: &str) -> Vec<PathBuf> {
        let including_dir = canonical.parent().unwrap_or(&self.root_dir);
        INCLUDE_RE
            .captures_iter(content)
            .filter(|cap| {
                !cap.get(0)
                    .is_some_and(|m| preceded_by_odd_backslashes(content.as_bytes(), m.start()))
            })
            .filter_map(|cap| resolve_tex_resource(&self.root_dir, including_dir, &cap[1], "tex"))
            .collect()
    }

    pub fn extract_document_files(tex_path: &Path) -> anyhow::Result<Vec<PathBuf>> {
        if !tex_path.exists() {
            anyhow::bail!("LaTeX document not found: {}", tex_path.display());
        }
        let canonical_tex = tex_path.canonicalize()?;
        let root_dir = canonical_tex
            .parent()
            .unwrap_or(Path::new("."))
            .to_path_buf();
        let mut parser = Self {
            keys: HashSet::new(),
            cites_all: false,
            visited: HashSet::new(),
            root_dir,
        };
        let mut docs = Vec::new();
        parser.collect_docs(&canonical_tex, 0, &mut docs)?;
        Ok(docs)
    }

    fn collect_docs(
        &mut self,
        path: &Path,
        depth: usize,
        docs: &mut Vec<PathBuf>,
    ) -> anyhow::Result<()> {
        if depth > Self::MAX_INCLUDE_DEPTH {
            anyhow::bail!(
                "\\input/\\include/\\subfile nesting exceeds {} levels at {}",
                Self::MAX_INCLUDE_DEPTH,
                path.display()
            );
        }
        if !path.exists() {
            return Ok(());
        }
        let Ok(canonical) = path.canonicalize() else {
            return Ok(());
        };
        if !canonical.starts_with(&self.root_dir) || !self.visited.insert(canonical.clone()) {
            return Ok(());
        }
        docs.push(canonical.clone());

        let Ok(raw_content) = read_tex_file_lossy(&canonical) else {
            return Ok(());
        };
        let content = strip_latex_comments(&raw_content);
        let includes = self.collect_includes(&canonical, &content);

        for target in includes {
            self.collect_docs(&target, depth + 1, docs)?;
        }
        Ok(())
    }

    /// Collects the bibliography files named by `\bibliography`/`\addbibresource`
    /// in `content` (comments already stripped; arguments may span lines).
    fn collect_bibs_from_content(
        content: &str,
        including_dir: &Path,
        root_dir: &Path,
        seen: &mut HashSet<PathBuf>,
        bibs: &mut Vec<PathBuf>,
    ) {
        for cap in BIBLIOGRAPHY_CMD_RE.captures_iter(content) {
            if cap
                .get(0)
                .is_some_and(|m| preceded_by_odd_backslashes(content.as_bytes(), m.start()))
            {
                continue;
            }
            let Some(arg) = cap.get(1) else { continue };
            for bib_name in arg.as_str().split(',') {
                if let Some(canonical) =
                    resolve_tex_resource(root_dir, including_dir, bib_name, "bib")
                    && seen.insert(canonical.clone())
                {
                    bibs.push(canonical);
                }
            }
        }
    }

    pub fn extract_bib_files(tex_path: &Path) -> anyhow::Result<Vec<PathBuf>> {
        let docs = Self::extract_document_files(tex_path)?;
        let canonical_tex = tex_path.canonicalize()?;
        let root_dir = canonical_tex
            .parent()
            .unwrap_or(Path::new("."))
            .to_path_buf();
        let mut bibs = Vec::new();
        let mut seen = HashSet::new();

        for doc in &docs {
            let Ok(raw_content) = read_tex_file_lossy(doc) else {
                continue;
            };
            let including_dir = doc.parent().unwrap_or(&root_dir);
            let content = strip_latex_comments(&raw_content);
            Self::collect_bibs_from_content(
                &content,
                including_dir,
                &root_dir,
                &mut seen,
                &mut bibs,
            );
        }
        Ok(bibs)
    }
}

#[cfg(test)]
#[path = "latex_parser_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "latex_parser_bug_hunt_tests.rs"]
mod bug_hunt_tests;
