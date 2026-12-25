use crate::latex_parser::{CITE_ARG_GROUP, CITE_CMD_START, is_multicite_command};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub fn replace_citation_keys(content: &str, fixes: &HashMap<String, String>) -> String {
    let mut output = String::with_capacity(content.len());
    let mut cursor = 0;
    for caps in CITE_CMD_START.captures_iter(content) {
        let Some(command) = caps.get(0) else {
            continue;
        };
        if command.start() < cursor || crate::latex_parser::is_non_citation_command(&caps[1]) {
            continue;
        }
        output.push_str(&content[cursor..command.end()]);
        cursor = command.end();
        let multiple = is_multicite_command(&caps[1]);
        while let Some(group) = CITE_ARG_GROUP.captures(&content[cursor..]) {
            output.push_str(&group[1]);
            output.push_str(&replace_in_cite_group(&group[2], fixes));
            output.push_str(&group[3]);
            let Some(whole) = group.get(0) else {
                break;
            };
            cursor += whole.end();
            if !multiple {
                break;
            }
        }
    }
    output.push_str(&content[cursor..]);
    output
}

fn replace_in_cite_group(keys_str: &str, fixes: &HashMap<String, String>) -> String {
    keys_str
        .split(',')
        .map(|raw| {
            let trimmed = raw.trim();
            if let Some(new_key) = fixes.get(trimmed) {
                if !crate::key_generator::KeyGenerator::is_valid_citation_key(new_key) {
                    eprintln!(
                        "{}",
                        crate::ui::warning(&format!("skipping unsafe replacement key '{new_key}'"))
                    );
                    return raw.to_string();
                }
                let leading: String = raw.chars().take_while(|c| c.is_whitespace()).collect();
                let trailing: String = raw
                    .chars()
                    .rev()
                    .take_while(|c| c.is_whitespace())
                    .collect();
                format!("{leading}{new_key}{trailing}")
            } else {
                raw.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join(",")
}

fn load_fixes_from_bib(path: &Path) -> anyhow::Result<HashMap<String, String>> {
    let db = crate::parser::load_bib_file(path)?;
    let mut fixes = HashMap::new();
    for entry in db.entries {
        for former in entry.former_keys {
            if former == entry.key {
                continue;
            }
            if crate::key_generator::KeyGenerator::is_valid_citation_key(&former)
                && crate::key_generator::KeyGenerator::is_valid_citation_key(&entry.key)
                && let Some(existing) = fixes.insert(former.clone(), entry.key.clone())
                && existing != entry.key
            {
                anyhow::bail!(
                    "Conflicting former-key mappings in {}: key '{}' is claimed by both '{}' and '{}'",
                    path.display(),
                    former,
                    existing,
                    entry.key
                );
            }
        }
    }
    let ambiguous: Vec<_> = fixes
        .iter()
        .filter(|(_, to)| fixes.contains_key(to.as_str()))
        .map(|(f, t)| format!("{f} -> {t}"))
        .collect();
    anyhow::ensure!(
        ambiguous.is_empty(),
        "former-key mappings are not idempotent (rename chain): {}. Re-run 'dider bibfile format keys' to regenerate clean former-key comments.",
        ambiguous.join(", ")
    );
    Ok(fixes)
}

/// Adds one bibliography file's `old -> new` mappings to `aggregated`,
/// failing when a key would map to two different new keys.
pub(crate) fn merge_fixes(
    aggregated: &mut HashMap<String, String>,
    fixes: HashMap<String, String>,
) -> anyhow::Result<()> {
    for (from, to) in fixes {
        if let Some(existing) = aggregated.insert(from.clone(), to.clone())
            && existing != to
        {
            anyhow::bail!(
                "Conflicting former-key mappings across bibliography files: key '{}' maps to both '{}' and '{}'",
                from,
                existing,
                to
            );
        }
    }
    Ok(())
}

fn resolve_fixes_source(
    tex_path: &Path,
    bib_arg: Option<&str>,
) -> anyhow::Result<HashMap<String, String>> {
    let tex_dir = tex_path.parent().unwrap_or(Path::new("."));

    // 1. Explicit bibliography passed
    if let Some(explicit_bib) = bib_arg {
        let p = Path::new(explicit_bib);
        anyhow::ensure!(
            p.exists(),
            "Specified bibliography file not found: {}",
            explicit_bib
        );
        return load_fixes_from_bib(p);
    }

    // 2. Discover from \bibliography or \addbibresource
    if let Ok(discovered) = crate::latex_parser::LatexParser::extract_bib_files(tex_path) {
        let mut aggregated = HashMap::new();
        for bib_file in discovered {
            if bib_file.exists() {
                merge_fixes(&mut aggregated, load_fixes_from_bib(&bib_file)?)?;
            }
        }
        if !aggregated.is_empty() {
            return Ok(aggregated);
        }
    }

    // 3. Matching <tex_stem>.bib in tex_dir
    if let Some(stem) = tex_path.file_stem().and_then(|s| s.to_str()) {
        let candidate = tex_dir.join(format!("{}.bib", stem));
        if candidate.exists() {
            let fixes = load_fixes_from_bib(&candidate)?;
            if !fixes.is_empty() {
                return Ok(fixes);
            }
        }
    }

    anyhow::bail!(
        "No former-key comments found in bibliography. Run 'dider clean format --rekey -i <file.bib>' first, or 'dider latex rekey <file.tex>' to re-key the bibliography and the paper together."
    );
}

#[cfg(test)]
pub fn run(file_path: &str, bib_arg: Option<&str>) -> anyhow::Result<()> {
    run_with_options(file_path, bib_arg, false, false)
}

pub fn run_with_options(
    file_path: &str,
    bib_arg: Option<&str>,
    dry_run: bool,
    no_backup: bool,
) -> anyhow::Result<()> {
    if file_path.is_empty() {
        anyhow::bail!("Usage: dider latex rekey --tex-only <file.tex> [-b <file.bib>]");
    }

    let raw_tex_path = Path::new(file_path);
    if !raw_tex_path.exists() {
        anyhow::bail!("file not found: {}", file_path);
    }
    let tex_path = crate::fs_utils::resolved_write_target(raw_tex_path)?;
    let fixes = resolve_fixes_source(&tex_path, bib_arg)?;

    if fixes.is_empty() {
        println!("No fixes to apply.");
        return Ok(());
    }

    let docs = crate::latex_parser::LatexParser::extract_document_files(&tex_path)
        .unwrap_or_else(|_| vec![tex_path.clone()]);

    // Lock and read every document before writing any of them: a document
    // that cannot be read (or locked) must fail the run with nothing
    // changed, not after its predecessors were already rewritten. A file
    // listed twice is locked once: a second exclusive flock from this
    // process would block against the first.
    let mut seen_docs = std::collections::HashSet::new();
    let docs: Vec<&PathBuf> = docs
        .iter()
        .filter(|doc| seen_docs.insert((*doc).clone()))
        .collect();
    let _locks = if dry_run {
        Vec::new()
    } else {
        docs.iter()
            .map(|doc| crate::fs_utils::lock_file_exclusive(doc))
            .collect::<anyhow::Result<Vec<_>>>()?
    };
    let mut pending: Vec<(PathBuf, String, String)> = Vec::new();
    for doc in &docs {
        let original = std::fs::read_to_string(doc)?;
        let updated = replace_citation_keys(&original, &fixes);
        if updated == original {
            println!("No keys to update in {}.", doc.display());
        } else {
            pending.push(((*doc).clone(), original, updated));
        }
    }

    if dry_run {
        println!("Dry run: no files modified.");
        for (old, new) in &fixes {
            println!("  {old} -> {new}");
        }
        for (doc, _, _) in &pending {
            println!("Would update {}", doc.display());
        }
        return Ok(());
    }

    let mut written: Vec<&(PathBuf, String, String)> = Vec::new();
    for item in &pending {
        let (doc, _original, updated) = item;
        if let Err(e) = apply_to_document_opt(doc, updated, no_backup) {
            let failed: Vec<String> = written
                .iter()
                .filter_map(|(path, orig, _)| {
                    crate::fs_utils::replace_atomically(path, orig.as_bytes())
                        .err()
                        .map(|re| format!("{}: {re}", path.display()))
                })
                .collect();
            return Err(if failed.is_empty() {
                e.context(format!(
                    "rekey --tex-only failed; the {} already-updated file(s) were restored, nothing was changed",
                    written.len()
                ))
            } else {
                e.context(format!(
                    "rekey --tex-only failed and could not restore: {}",
                    failed.join("; ")
                ))
            });
        }
        written.push(item);
    }

    Ok(())
}

#[cfg(test)]
fn apply_to_document(tex_path: &Path, updated: &str) -> anyhow::Result<()> {
    apply_to_document_opt(tex_path, updated, false)
}

fn apply_to_document_opt(tex_path: &Path, updated: &str, no_backup: bool) -> anyhow::Result<()> {
    if !no_backup {
        crate::fs_utils::backup_before_rewrite(tex_path, updated.as_bytes())?;
    }
    crate::fs_utils::replace_atomically(tex_path, updated.as_bytes())?;
    println!("Updated keys in {}.", tex_path.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_apply_to_document_backs_up_tex_only_when_changed() {
        let dir = tempfile::tempdir().unwrap();
        let tex = dir.path().join("paper.tex");
        let bak = dir.path().join("paper.tex.bak");
        std::fs::write(&tex, r"\cite{old}").unwrap();

        apply_to_document(&tex, r"\cite{new}").unwrap();
        assert_eq!(std::fs::read_to_string(&tex).unwrap(), r"\cite{new}");
        assert_eq!(std::fs::read_to_string(&bak).unwrap(), r"\cite{old}");

        // Writing the content already in place leaves the undo state alone.
        apply_to_document(&tex, r"\cite{new}").unwrap();
        assert_eq!(std::fs::read_to_string(&bak).unwrap(), r"\cite{old}");
    }

    #[test]
    fn test_fix_keys_one_unreadable_later_input_changes_nothing() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        // Regression: documents were rewritten one at a time, so a later
        // `\input` file that cannot be read left earlier files rewritten
        // while the command reported an error.
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("refs.bib"),
            "% former-key: oldkey\n@article{newkey, author={A}, title={T}, year={2020}}\n",
        )
        .unwrap();
        let main = dir.path().join("paper.tex");
        let main_text = "\\cite{oldkey}\n\\input{ch/a}\n\\input{ch/b}\n\\bibliography{refs}\n";
        std::fs::write(&main, main_text).unwrap();
        std::fs::create_dir_all(dir.path().join("ch")).unwrap();
        let a = dir.path().join("ch/a.tex");
        std::fs::write(&a, "A \\cite{oldkey}\n").unwrap();
        let b = dir.path().join("ch/b.tex");
        std::fs::write(&b, b"B \xff invalid utf8 \\cite{oldkey}\n").unwrap();

        let res = run(main.to_str().unwrap(), None);
        assert!(res.is_err());
        assert_eq!(std::fs::read_to_string(&main).unwrap(), main_text);
        assert_eq!(std::fs::read_to_string(&a).unwrap(), "A \\cite{oldkey}\n");
        assert!(!dir.path().join("paper.tex.bak").exists());
        assert!(!dir.path().join("ch/a.tex.bak").exists());
        assert!(!dir.path().join("paper.tex.lock").exists());
    }

    #[test]
    fn test_fix_keys_one_preserves_crlf_line_endings() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("refs.bib"),
            "% former-key: oldkey\n@article{newkey, author={A}, title={T}, year={2020}}\n",
        )
        .unwrap();
        let tex = dir.path().join("paper.tex");
        std::fs::write(
            &tex,
            "\\cite{oldkey}\r\nText \\cite{oldkey, other}\r\n\\bibliography{refs}\r\n",
        )
        .unwrap();
        run(tex.to_str().unwrap(), None).unwrap();
        assert_eq!(
            std::fs::read_to_string(&tex).unwrap(),
            "\\cite{newkey}\r\nText \\cite{newkey, other}\r\n\\bibliography{refs}\r\n"
        );
    }

    #[test]
    fn test_citetalias_does_not_rewrite_following_group() {
        let fixes = HashMap::from([
            ("old".to_string(), "new".to_string()),
            ("Not".to_string(), "Rewritten".to_string()),
            ("keys".to_string(), "Rewritten2".to_string()),
        ]);
        assert_eq!(
            replace_citation_keys(r"\citetalias{old} {Not, keys}", &fixes),
            r"\citetalias{new} {Not, keys}"
        );
        assert_eq!(
            replace_citation_keys(r"\citeauthors{old}{Not}", &fixes),
            r"\citeauthors{new}{Not}"
        );
        // Real multicite commands still consume every group.
        assert_eq!(
            replace_citation_keys(r"\footcites{old}{Not}", &fixes),
            r"\footcites{new}{Rewritten}"
        );
    }

    #[test]
    fn test_fix_keys_root_relative_nested_input() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let temp_dir = tempfile::tempdir().unwrap();
        std::fs::write(
            temp_dir.path().join("refs.bib"),
            "% former-key: oldkey\n@article{newkey, author={A}, title={T}, year={2020}}\n",
        )
        .unwrap();
        let chapters = temp_dir.path().join("chapters");
        std::fs::create_dir_all(&chapters).unwrap();
        // intro.tex includes `chapters/sub`, a path relative to the root document.
        std::fs::write(chapters.join("intro.tex"), "\\input{chapters/sub}\n").unwrap();
        let sub = chapters.join("sub.tex");
        std::fs::write(&sub, "Deep \\cite{oldkey}.\n").unwrap();
        let main = temp_dir.path().join("main.tex");
        std::fs::write(
            &main,
            "\\documentclass{book}\n\\begin{document}\n\\input{chapters/intro}\n\\bibliography{refs}\n\\end{document}\n",
        )
        .unwrap();

        run(main.to_str().unwrap(), None).unwrap();
        assert!(
            std::fs::read_to_string(&sub)
                .unwrap()
                .contains(r"\cite{newkey}")
        );
    }

    #[test]
    fn test_multicite_rewrites_every_group_preserving_options() {
        let fixes = HashMap::from([
            ("old1".to_string(), "new1".to_string()),
            ("old2".to_string(), "new2".to_string()),
        ]);
        let input = r"\parencites[see][p. 1]{old1}[p. 7]{old2} \cites*{old2}{old1, old2}";
        assert_eq!(
            replace_citation_keys(input, &fixes),
            r"\parencites[see][p. 1]{new1}[p. 7]{new2} \cites*{new2}{new1, new2}"
        );
        assert_eq!(
            replace_citation_keys(r"\cite{old1}{old2}", &fixes),
            r"\cite{new1}{old2}"
        );
    }

    #[test]
    fn test_changed_bib_reapplies_to_document() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let dir = tempfile::tempdir().unwrap();
        let bib = dir.path().join("paper.bib");
        let tex = dir.path().join("paper.tex");
        std::fs::write(
            &bib,
            "% former-key: old\n@article{middle,\n  author = {A},\n  title = {T},\n  year = {2020}\n}\n",
        )
        .unwrap();
        std::fs::write(
            &tex,
            "\\documentclass{article}\n\\begin{document}\n\\cite{old}\n\\bibliography{paper}\n\\end{document}",
        )
        .unwrap();
        run(tex.to_str().unwrap(), None).unwrap();
        assert!(
            std::fs::read_to_string(&tex)
                .unwrap()
                .contains(r"\cite{middle}")
        );

        std::fs::write(
            &bib,
            "% former-key: middle\n@article{final,\n  author = {A},\n  title = {T},\n  year = {2020}\n}\n",
        )
        .unwrap();
        run(tex.to_str().unwrap(), None).unwrap();
        assert!(
            std::fs::read_to_string(&tex)
                .unwrap()
                .contains(r"\cite{final}")
        );

        run(tex.to_str().unwrap(), None).unwrap();
        assert!(
            std::fs::read_to_string(&tex)
                .unwrap()
                .contains(r"\cite{final}")
        );
    }

    #[test]
    fn test_fix_keys_single_pass_no_chaining() {
        let mut fixes = HashMap::new();
        fixes.insert("A".to_string(), "B".to_string());
        fixes.insert("B".to_string(), "C".to_string());

        let latex = r"See \cite{A} and \cite{B} and \cite{A, B, D}.";
        let updated = replace_citation_keys(latex, &fixes);

        assert_eq!(updated, r"See \cite{B} and \cite{C} and \cite{B, C, D}.");
    }

    #[test]
    fn test_fix_keys_preserves_optional_args_and_commands() {
        let mut fixes = HashMap::new();
        fixes.insert("old_key".to_string(), "new_key".to_string());

        let latex = r"\citep[e.g.][p. 12]{old_key}";
        let updated = replace_citation_keys(latex, &fixes);
        assert_eq!(updated, r"\citep[e.g.][p. 12]{new_key}");
    }

    #[test]
    fn test_load_fixes_from_bib() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let temp_dir = tempfile::tempdir().unwrap();
        let bib_path = temp_dir.path().join("refs.bib");
        std::fs::write(
            &bib_path,
            "% former-key: A\n@article{B, author={A}, title={T}, year={2020}}\n% former-key: C\n@article{D, author={C}, title={T}, year={2020}}\n",
        ).unwrap();
        let fixes = load_fixes_from_bib(&bib_path).unwrap();
        assert_eq!(fixes.get("A"), Some(&"B".to_string()));
        assert_eq!(fixes.get("C"), Some(&"D".to_string()));
    }

    #[test]
    fn test_replace_citation_keys_rejects_tex_injection() {
        let mut fixes = HashMap::new();
        fixes.insert(
            "vuln_key".to_string(),
            "evil}\\immediate\\write18{curl attacker}%".to_string(),
        );
        fixes.insert("valid_key".to_string(), "safe_key_2026".to_string());

        let latex = r"\cite{vuln_key, valid_key}";
        let updated = replace_citation_keys(latex, &fixes);
        assert_eq!(updated, r"\cite{vuln_key, safe_key_2026}");
    }

    #[test]
    fn test_fix_keys_e2e_holds_lock_and_updates_manuscript() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let temp_dir = tempfile::tempdir().unwrap();
        let bib_path = temp_dir.path().join("paper.bib");
        std::fs::write(
            &bib_path,
            "% former-key: oldkey\n@article{newkey, author={A}, title={T}, year={2020}}\n",
        )
        .unwrap();

        let paper_path = temp_dir.path().join("paper.tex");
        std::fs::write(
            &paper_path,
            "\\documentclass{article}\n\\begin{document}\nWe cite \\cite{oldkey}.\n\\bibliography{paper}\n\\end{document}",
        )
        .unwrap();

        let result = run(paper_path.to_str().unwrap(), None);
        assert!(result.is_ok());

        let updated = std::fs::read_to_string(&paper_path).unwrap();
        assert!(updated.contains(r"We cite \cite{newkey}."));
    }

    #[test]
    fn test_fix_keys_matches_all_biblatex_citation_commands() {
        let mut fixes = HashMap::new();
        fixes.insert("old_k1".to_string(), "new_k1".to_string());
        fixes.insert("old_k2".to_string(), "new_k2".to_string());

        let latex = r"See \autocite{old_k1}, \parencite[p. 5]{old_k2}, \nocite{old_k1}, \footcite{old_k2}, \textcite{old_k1}. Also \citestyle{old_k1}.";
        let updated = replace_citation_keys(latex, &fixes);

        assert_eq!(
            updated,
            r"See \autocite{new_k1}, \parencite[p. 5]{new_k2}, \nocite{new_k1}, \footcite{new_k2}, \textcite{new_k1}. Also \citestyle{old_k1}."
        );
    }

    #[test]
    fn test_regression_issue_2_rejects_ambiguous_rename_chain() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let temp_dir = tempfile::tempdir().unwrap();
        let bib_path = temp_dir.path().join("paper.bib");
        std::fs::write(
            &bib_path,
            "% former-key: A\n@article{B, author={X}, title={T}, year={2020}}\n% former-key: B\n@article{C, author={Y}, title={T}, year={2020}}\n",
        )
        .unwrap();

        let paper_path = temp_dir.path().join("paper.tex");
        std::fs::write(
            &paper_path,
            "\\documentclass{article}\n\\begin{document}\n\\cite{A}\n\\bibliography{paper}\n\\end{document}",
        )
        .unwrap();

        let result = run(paper_path.to_str().unwrap(), None);
        assert!(result.is_err());
        let err_msg = result.unwrap_err().to_string();
        assert!(err_msg.contains("rename chain"));
    }

    #[test]
    fn test_regression_issue_2_idempotent_application_tracking() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let temp_dir = tempfile::tempdir().unwrap();
        let bib_path = temp_dir.path().join("paper.bib");
        std::fs::write(
            &bib_path,
            "% former-key: oldkey\n@article{newkey, author={A}, title={T}, year={2020}}\n",
        )
        .unwrap();

        let paper_path = temp_dir.path().join("paper.tex");
        std::fs::write(
            &paper_path,
            "\\documentclass{article}\n\\begin{document}\nWe cite \\cite{oldkey}.\n\\bibliography{paper}\n\\end{document}",
        )
        .unwrap();

        let res1 = run(paper_path.to_str().unwrap(), None);
        assert!(res1.is_ok());
        let updated1 = std::fs::read_to_string(&paper_path).unwrap();
        assert!(updated1.contains(r"We cite \cite{newkey}."));

        // Running a second time on the same file skips re-application cleanly
        let res2 = run(paper_path.to_str().unwrap(), None);
        assert!(res2.is_ok());
        let updated2 = std::fs::read_to_string(&paper_path).unwrap();
        assert_eq!(updated1, updated2);
    }

    #[test]
    fn test_fix_keys_from_bib_former_key_comments() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let temp_dir = tempfile::tempdir().unwrap();
        let bib_path = temp_dir.path().join("refs.bib");
        let bib_content = r"
% former-key: knuth1984
@article{k-lp-84,
  author = {Donald E. Knuth},
  title = {Literate Programming},
  year = {1984}
}
";
        std::fs::write(&bib_path, bib_content).unwrap();

        let paper_path = temp_dir.path().join("paper.tex");
        let paper_content = r"
\documentclass{article}
\begin{document}
See \cite{knuth1984} for details.
\bibliography{refs}
\end{document}
";
        std::fs::write(&paper_path, paper_content).unwrap();

        // No .fix_bibliography file exists in temp_dir
        assert!(!temp_dir.path().join(".fix_bibliography").exists());

        // Run fix-keys with auto-discovery from \bibliography{refs}
        let res = run(paper_path.to_str().unwrap(), None);
        assert!(res.is_ok(), "fix_keys failed: {:?}", res.err());

        let updated = std::fs::read_to_string(&paper_path).unwrap();
        assert!(updated.contains(r"\cite{k-lp-84}"));
        assert!(!updated.contains(r"\cite{knuth1984}"));
    }

    #[test]
    fn test_fix_keys_with_input_subdocuments() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let temp_dir = tempfile::tempdir().unwrap();
        let bib_path = temp_dir.path().join("refs.bib");
        let bib_content = r"
% former-key: lamport94
@book{l-ldps-94,
  author = {Leslie Lamport},
  title = {LaTeX},
  year = {1994}
}
";
        std::fs::write(&bib_path, bib_content).unwrap();

        let sub_dir = temp_dir.path().join("chapters");
        std::fs::create_dir_all(&sub_dir).unwrap();
        let chapter_path = sub_dir.join("intro.tex");
        std::fs::write(&chapter_path, r"Introduction citing \cite{lamport94}.").unwrap();

        let main_path = temp_dir.path().join("main.tex");
        let main_content = r"
\documentclass{book}
\begin{document}
\input{chapters/intro.tex}
\bibliography{refs}
\end{document}
";
        std::fs::write(&main_path, main_content).unwrap();

        let res = run(main_path.to_str().unwrap(), None);
        assert!(res.is_ok(), "fix_keys failed: {:?}", res.err());

        let updated_ch = std::fs::read_to_string(&chapter_path).unwrap();
        assert!(updated_ch.contains(r"\cite{l-ldps-94}"));
        assert!(!updated_ch.contains(r"\cite{lamport94}"));
    }

    #[test]
    fn test_load_fixes_rejects_conflicting_mappings() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let temp_dir = tempfile::tempdir().unwrap();
        let bib_path = temp_dir.path().join("conflict.bib");
        let bib_content = r"
% former-key: dupkey
@article{k1,
  author = {Author One},
  title = {Title One},
  year = {2020}
}

% former-key: dupkey
@article{k2,
  author = {Author Two},
  title = {Title Two},
  year = {2021}
}
";
        std::fs::write(&bib_path, bib_content).unwrap();
        let res = load_fixes_from_bib(&bib_path);
        assert!(res.is_err());
        let err = res.unwrap_err().to_string();
        assert!(err.contains("Conflicting former-key mappings"));
        assert!(err.contains("dupkey"));
    }

    #[test]
    fn test_load_fixes_ignores_self_mappings() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let temp_dir = tempfile::tempdir().unwrap();
        let bib_path = temp_dir.path().join("self.bib");
        let bib_content = r"
% former-key: knuth84
@article{knuth84,
  author = {Donald Knuth},
  title = {Literate Programming},
  year = {1984}
}
";
        std::fs::write(&bib_path, bib_content).unwrap();
        let fixes = load_fixes_from_bib(&bib_path).unwrap();
        assert!(fixes.is_empty());
    }
}
