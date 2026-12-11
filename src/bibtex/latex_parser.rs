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
    LazyLock::new(|| Regex::new(r"\\(?:input|include)\s*\{([^}]+)\}").unwrap());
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
            | "footfullcites"
    )
}

/// Strips LaTeX comments from every line of `raw` and joins the result, so
/// multi-line arguments can be matched by a single regex pass.
pub(crate) fn strip_latex_comments(raw: &str) -> String {
    raw.lines()
        .map(strip_latex_comment)
        .collect::<Vec<_>>()
        .join("\n")
}

/// Resolves a relative `\input`/`\include`/`\bibliography` argument the way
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

    /// The explicitly cited keys of `tex_path` (following `\input` and
    /// `\include`), plus whether `\nocite{*}` cites every entry.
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
                "\\input/\\include nesting exceeds {} levels at {}",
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

        let raw_content = std::fs::read_to_string(&canonical)
            .map_err(|e| anyhow::anyhow!("Failed to read LaTeX file {}: {e}", path.display()))?;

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
            } else if !trimmed.is_empty() {
                self.keys.insert(trimmed.to_string());
            }
        }
    }

    fn extract_citations_from_text(&mut self, content: &str) {
        for mat in CITE_CMD_START.find_iter(content) {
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
        if depth > Self::MAX_INCLUDE_DEPTH || !path.exists() {
            return Ok(());
        }
        let Ok(canonical) = path.canonicalize() else {
            return Ok(());
        };
        if !canonical.starts_with(&self.root_dir) || !self.visited.insert(canonical.clone()) {
            return Ok(());
        }
        docs.push(canonical.clone());

        let Ok(raw_content) = std::fs::read_to_string(&canonical) else {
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
            let Ok(raw_content) = std::fs::read_to_string(doc) else {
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
mod tests {
    use super::*;

    #[test]
    fn test_nocite_star_sets_cites_all() {
        let dir = tempfile::tempdir().unwrap();
        let main = dir.path().join("main.tex");
        std::fs::write(&main, "\\cite{a}\n\\input{sub}\n").unwrap();
        std::fs::write(dir.path().join("sub.tex"), "\\nocite{ b , * }\n").unwrap();
        let cited = LatexParser::extract_citations(&main).unwrap();
        assert_eq!(cited.keys, ["a", "b"]);
        assert!(cited.all);
        std::fs::write(dir.path().join("sub.tex"), "% \\nocite{*}\n").unwrap();
        assert!(!LatexParser::extract_citations(&main).unwrap().all);
    }

    #[test]
    fn test_following_brace_group_is_not_a_key() {
        let dir = tempfile::tempdir().unwrap();
        let main = dir.path().join("main.tex");
        std::fs::write(
            &main,
            concat!(
                "\\cite{a}{not_a_key} \\citetalias{b} {Not, keys}\n",
                "\\textcite[p. 1]{c}{also_not}\n",
                "\\cites{m1}{m2} \\Parencites*[pre][post]{m3}[x]{m4}\n",
                "\\nocite{n}{not_n}\n"
            ),
        )
        .unwrap();
        let keys = LatexParser::extract_keys(&main).unwrap();
        assert_eq!(keys, vec!["a", "b", "c", "m1", "m2", "m3", "m4", "n"]);
    }

    #[test]
    fn test_is_multicite_command_allowlist() {
        for cmd in [
            "cites",
            "Cites*",
            "parencites",
            "footfullcites",
            "Autocites",
        ] {
            assert!(is_multicite_command(cmd), "{cmd}");
        }
        for cmd in ["cite", "citetalias", "citeauthors", "nocite", "textcites_x"] {
            assert!(!is_multicite_command(cmd), "{cmd}");
        }
    }

    #[test]
    fn test_root_relative_nested_input_resolution() {
        let dir = tempfile::tempdir().unwrap();
        let chapters = dir.path().join("chapters");
        std::fs::create_dir_all(&chapters).unwrap();
        // LaTeX resolves `\input{chapters/sub}` against the root document's
        // directory, not against chapters/.
        std::fs::write(
            chapters.join("intro.tex"),
            "\\cite{intro_key}\\input{chapters/sub}",
        )
        .unwrap();
        std::fs::write(chapters.join("sub.tex"), "\\cite{deep_key}\\input{local}").unwrap();
        // Including-file-relative resolution is still honoured as a fallback.
        std::fs::write(chapters.join("local.tex"), "\\cite{local_key}").unwrap();
        let main = dir.path().join("main.tex");
        std::fs::write(&main, "\\input{chapters/intro}").unwrap();

        let keys = LatexParser::extract_keys(&main).unwrap();
        assert_eq!(keys, vec!["deep_key", "intro_key", "local_key"]);

        let docs = LatexParser::extract_document_files(&main).unwrap();
        assert_eq!(docs.len(), 4);
        assert!(docs.contains(&chapters.join("sub.tex").canonicalize().unwrap()));
    }

    #[test]
    fn test_extract_bib_files_multiline_argument() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a.bib");
        let b = dir.path().join("b.bib");
        std::fs::write(&a, "@misc{a, title={A}}\n").unwrap();
        std::fs::write(&b, "@misc{b, title={B}}\n").unwrap();
        let main = dir.path().join("main.tex");
        std::fs::write(
            &main,
            "\\bibliographystyle{plain}\n\\bibliography{a, % first\n  b}\n% \\bibliography{commented}\n",
        )
        .unwrap();
        let bibs = LatexParser::extract_bib_files(&main).unwrap();
        assert_eq!(
            bibs,
            vec![a.canonicalize().unwrap(), b.canonicalize().unwrap()]
        );
    }

    #[test]
    fn test_latex_parser_missing_file_bails() {
        let result = LatexParser::extract_keys(Path::new("/nonexistent/latex_doc.tex"));
        assert!(result.is_err());
        assert!(
            result
                .unwrap_err()
                .to_string()
                .contains("LaTeX document not found")
        );
    }

    #[test]
    fn test_latex_cyclic_include_termination() {
        let temp_dir = tempfile::tempdir().unwrap();
        let a_path = temp_dir.path().join("a.tex");
        let b_path = temp_dir.path().join("b.tex");

        std::fs::write(&a_path, r"\cite{keyA}\input{b.tex}").unwrap();
        std::fs::write(&b_path, r"\cite{keyB}\include{a.tex}").unwrap();

        let keys = LatexParser::extract_keys(&a_path).unwrap();
        assert_eq!(keys, vec!["keyA", "keyB"]);
    }

    #[test]
    fn test_latex_parser_rejects_directory_traversal_and_absolute_paths() {
        let root_dir = tempfile::tempdir().unwrap();
        let outside_dir = tempfile::tempdir().unwrap();

        let secret_file = outside_dir.path().join("secret.tex");
        std::fs::write(&secret_file, r"\cite{leaked_secret_key}").unwrap();

        let sub_dir = root_dir.path().join("sub");
        std::fs::create_dir_all(&sub_dir).unwrap();
        let sub_file = sub_dir.join("chapter.tex");
        std::fs::write(&sub_file, r"\cite{valid_sub_key}").unwrap();

        // Include absolute path, relative escape traversal, and valid internal include
        let secret_str = secret_file.to_string_lossy();
        let main_path = root_dir.path().join("main.tex");
        let content = format!(
            r"\cite{{valid_root_key}}\input{{{secret_str}}}\input{{../../secret.tex}}\include{{sub/chapter}}"
        );
        std::fs::write(&main_path, content).unwrap();

        let keys = LatexParser::extract_keys(&main_path).unwrap();
        assert_eq!(keys, vec!["valid_root_key", "valid_sub_key"]);
        assert!(!keys.contains(&"leaked_secret_key".to_string()));
    }

    #[test]
    fn test_latex_parser_all_standard_citation_commands() {
        let temp_dir = tempfile::tempdir().unwrap();
        let main_path = temp_dir.path().join("main.tex");
        let content = r#"
            \documentclass{article}
            \begin{document}
            Standard: \cite{key_cite} and \citep[p. 4]{key_citep}.
            Text: \citet[see][]{key_citet} and \nocite{key_nocite1, key_nocite2}.
            BibLaTeX: \autocite{key_autocite}, \textcite{key_textcite}, \parencite{key_parencite}.
            Footnote: \footcite{key_footcite} and capitalized \Autocite{key_Autocite}.
            Multi: \cites{key_cites1}{key_cites2}.
            Starred: \cite*{key_citestar} and \parencites[pre][post]{key_pcites1}[post]{key_pcites2}.
            Ignored command: \citestyle{plain}.
            Ignored wildcard: \nocite{*}.
            % \cite{commented_out_key}
            Escaped percent: 100\% \cite{after_escaped_percent}
            \end{document}
        "#;
        std::fs::write(&main_path, content).unwrap();

        let keys = LatexParser::extract_keys(&main_path).unwrap();
        assert!(keys.contains(&"key_cite".to_string()));
        assert!(keys.contains(&"key_citep".to_string()));
        assert!(keys.contains(&"key_citet".to_string()));
        assert!(keys.contains(&"key_nocite1".to_string()));
        assert!(keys.contains(&"key_nocite2".to_string()));
        assert!(keys.contains(&"key_autocite".to_string()));
        assert!(keys.contains(&"key_textcite".to_string()));
        assert!(keys.contains(&"key_parencite".to_string()));
        assert!(keys.contains(&"key_footcite".to_string()));
        assert!(keys.contains(&"key_Autocite".to_string()));
        assert!(keys.contains(&"key_cites1".to_string()));
        assert!(keys.contains(&"key_cites2".to_string()));
        assert!(keys.contains(&"key_citestar".to_string()));
        assert!(keys.contains(&"key_pcites1".to_string()));
        assert!(keys.contains(&"key_pcites2".to_string()));
        assert!(keys.contains(&"after_escaped_percent".to_string()));

        assert!(!keys.contains(&"commented_out_key".to_string()));
        assert!(!keys.contains(&"plain".to_string()));
        assert!(!keys.contains(&"*".to_string()));
    }

    #[test]
    fn test_latex_parser_recursion_depth_limit() {
        let temp_dir = tempfile::tempdir().unwrap();
        // Create a chain of 35 files: c0.tex -> c1.tex -> ... -> c35.tex
        for i in 0..35 {
            let file_path = temp_dir.path().join(format!("c{i}.tex"));
            let content = format!("\\input{{c{}.tex}}\n", i + 1);
            std::fs::write(&file_path, content).unwrap();
        }
        let leaf = temp_dir.path().join("c35.tex");
        std::fs::write(&leaf, "\\cite{deep_key}\n").unwrap();

        let root_file = temp_dir.path().join("c0.tex");
        let result = LatexParser::extract_keys(&root_file);
        assert!(result.is_err(), "Chain exceeding depth limit should fail");
        let err = result.unwrap_err().to_string();
        assert!(
            err.contains("nesting exceeds 32 levels"),
            "Error should report nesting limit exceeded: {err}"
        );
    }

    #[test]
    fn test_extract_bib_files_rejects_directory_traversal_and_absolute_paths() {
        let root_dir = tempfile::tempdir().unwrap();
        let outside_dir = tempfile::tempdir().unwrap();

        let secret_bib = outside_dir.path().join("secret.bib");
        std::fs::write(&secret_bib, "@article{outside, title={Secret}}\n").unwrap();

        let valid_bib = root_dir.path().join("valid.bib");
        std::fs::write(&valid_bib, "@article{inside, title={Inside}}\n").unwrap();

        let sub_dir = root_dir.path().join("sub");
        std::fs::create_dir_all(&sub_dir).unwrap();
        let sub_bib = sub_dir.join("chapter.bib");
        std::fs::write(&sub_bib, "@article{sub, title={Sub}}\n").unwrap();

        let secret_str = secret_bib.to_string_lossy();
        let main_path = root_dir.path().join("main.tex");
        let content = format!(
            "\\bibliography{{{secret_str}}}\n\\addbibresource{{../../secret.bib}}\n\\bibliography{{valid}}\n\\addbibresource{{sub/chapter.bib}}\n"
        );
        std::fs::write(&main_path, content).unwrap();

        let bibs = LatexParser::extract_bib_files(&main_path).unwrap();
        let valid_canon = valid_bib.canonicalize().unwrap();
        let sub_canon = sub_bib.canonicalize().unwrap();

        assert_eq!(bibs, vec![valid_canon, sub_canon]);
        assert!(!bibs.contains(&secret_bib));
    }
}
