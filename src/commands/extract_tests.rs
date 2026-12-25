#[allow(unused_imports)]
use super::*;

#[test]
fn test_dependency_sync_handles_cycles_lists_and_target_precedence() {
    let mut source = BibDatabase::new();
    let mut child = crate::models::BibEntry::new("child", "article");
    child.set_field("crossref", "wrong");
    source.insert(child.clone());
    child.set_field("crossref", "parent");
    let mut target = BibDatabase::new();
    target.insert(child);
    let mut parent = crate::models::BibEntry::new("parent", "book");
    parent.set_field("xdata", "data1, data2");
    source.insert(parent);
    for key in ["data1", "data2"] {
        let mut entry = crate::models::BibEntry::new(key, "xdata");
        entry.set_field("related", "child");
        source.insert(entry);
    }
    assert_eq!(sync_keys_to_db(&["child".into()], &source, &mut target), 3);
    assert_eq!(target.len(), 4);
    assert!(target.get("wrong").is_none());
    assert_eq!(sync_keys_to_db(&["child".into()], &source, &mut target), 0);
}

#[test]
fn test_extract_keeps_every_redefinition_of_a_required_macro() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let source = crate::parser::parse_bib(
        "@string{DCG = {A}}\n@string{DCG = {B}}\n@string{UNUSED = {U}}\n\
         @article{k, author = {X}, title = {T}, journal = DCG, year = {2000}}\n",
    )
    .unwrap();
    let mut target = BibDatabase::new();
    assert_eq!(sync_keys_to_db(&["k".into()], &source, &mut target), 1);
    let dcg: Vec<&str> = target
        .macros
        .iter()
        .filter(|(n, _)| n == "DCG")
        .map(|(_, v)| v.as_str())
        .collect();
    assert_eq!(dcg.len(), 2, "{:?}", target.macros);
    assert!(dcg[0].contains('A') && dcg[1].contains('B'), "{dcg:?}");
    assert!(!target.macros.iter().any(|(n, _)| n == "UNUSED"));
    assert_eq!(sync_keys_to_db(&["k".into()], &source, &mut target), 0);
    assert_eq!(target.macros.len(), 2, "re-extracting adds nothing");

    let mut own = BibDatabase::new();
    own.macros.push(("dcg".to_string(), "Mine".to_string()));
    sync_keys_to_db(&["k".into()], &source, &mut own);
    assert_eq!(own.macros, vec![("dcg".to_string(), "Mine".to_string())]);

    let mut combined = BibDatabase::new();
    merge_all_headers(&source, &mut combined);
    assert_eq!(combined.macros.len(), 3, "{:?}", combined.macros);
}

#[test]
fn test_extract_target_padded_definition_wins_by_name() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    // Whether the target's definition is padded and the source's is not
    // (or vice versa) does not matter: the target already defines the
    // name, so it is kept verbatim and nothing is appended.
    let source = crate::parser::parse_bib(
        "@string{SOCG = {Proc. Annu. Sympos. Comput. Geom.}}\n\
         @inproceedings{k, author = {X}, title = {T}, booktitle = SOCG, year = {2000}}\n",
    )
    .unwrap();
    let mut target = BibDatabase::new();
    target.macros.push((
        "socg".to_string(),
        "Proc. Annu. Sympos. Comput. Geom. ".to_string(),
    ));
    assert_eq!(sync_keys_to_db(&["k".into()], &source, &mut target), 1);
    assert_eq!(
        target.macros,
        vec![(
            "socg".to_string(),
            "Proc. Annu. Sympos. Comput. Geom. ".to_string()
        )]
    );
    assert_eq!(sync_keys_to_db(&["k".into()], &source, &mut target), 0);
    assert_eq!(target.macros.len(), 1, "re-extracting adds nothing");
}

#[tokio::test]
async fn test_extract_and_prune_preserve_transitive_parents() {
    let _guard = TEST_MUTEX.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (_main_bib, _cfg, _env_guard) = setup_test_config_and_bib(&dir.path().join("cfg"), "");
    let tex = dir.path().join("paper.tex");
    std::fs::write(&tex, r"\cite{child}").unwrap();
    let mut source = BibDatabase::new();
    for (key, parent) in [("child", "parent"), ("parent", "grandparent")] {
        let mut entry = crate::models::BibEntry::new(key, "book");
        entry.set_field("crossref", parent);
        source.insert(entry);
    }
    source.insert(crate::models::BibEntry::new("grandparent", "book"));
    source.insert(crate::models::BibEntry::new("unused", "book"));
    let path = dir.path().join("out.bib");
    let mut target = BibDatabase::new();
    perform_extraction(&tex, &path, &source, &mut target, false, true)
        .await
        .unwrap();
    assert_eq!(target.len(), 3);
    assert!(target.get("grandparent").is_some());
    assert_eq!(
        target
            .entries
            .iter()
            .map(|e| e.key.as_str())
            .collect::<Vec<_>>(),
        vec!["child", "parent", "grandparent"]
    );
    target.insert(source.get("unused").unwrap().clone());
    write_target_db(&path, &target).unwrap();
    perform_extraction(&tex, &path, &source, &mut target, true, true)
        .await
        .unwrap();
    assert_eq!(target.len(), 3);
    assert!(target.get("parent").is_some());
    assert!(target.get("grandparent").is_some());
    assert!(target.get("unused").is_none());
    let saved = crate::parser::parse_bib(&std::fs::read_to_string(path).unwrap()).unwrap();
    assert_eq!(saved.len(), 3);
}
use crate::config::TEST_ENV_MUTEX as TEST_MUTEX;

fn setup_test_config_and_bib(
    dir: &Path,
    bib_content: &str,
) -> (PathBuf, PathBuf, crate::config::TestEnvGuard) {
    let config_dir = dir.join("config");
    std::fs::create_dir_all(&config_dir).unwrap();

    let bib_path = dir.join("main.bib");
    std::fs::write(&bib_path, bib_content).unwrap();

    let config_toml = config_dir.join("config.toml");
    let toml_content = format!("main_bib = {:?}\n", bib_path.to_string_lossy());
    std::fs::write(&config_toml, toml_content).unwrap();

    let env_guard = crate::config::TestEnvGuard::set("DIDER_CONFIG_DIR", config_dir);

    (bib_path, config_toml, env_guard)
}

const SAMPLE_EMBEDDED_TEX: &str = r#"\documentclass[12pt]{article}
\title{Sample Embedded Bibliography}
\author{Test Author}
\begin{document}
See \cite{BP90} and \cite{Doe26}.

\begin{thebibliography}{99}

\bibitem{Doe26} J. Doe, \textit{Working draft on geometric data structures},
work in progress, preprint, February 2026.

\bibitem{BBHS25}
M.-F. Balcan, A. Blum, S. Hanneke, and P. Sharma, \textit{Reliable and robust learning}, arXiv:2504.08377, 2025.

\bibitem{BP90}
I. B\'ar\'any and M. Perles, \textit{The Carath\'eodory number for the $k$-core}, Combinatorica \textbf{10} (1990), no.~2, 185--194.

\bibitem{BK22}
I. B\'ar\'any and G. Kalai, \textit{Helly-type problems}, Bull. Amer. Math. Soc. \textbf{59} (2022), 471--502.

\bibitem{EG61}
P. Erd\H{o}s and T. Gallai, \textit{On the minimal number of vertices representing the edges of a graph}, Magyar Tud. Akad. Mat. Kut. Int. K\"ozl. \textbf{6} (1961), 181--203.

\bibitem{KP12}
B. Keszegh and D. P\'alv\"olgyi, \textit{Octants are cover-decomposable}, Discrete Comput. Geom. \textbf{47} (2012), no.~3, 598--609.

\bibitem{KP14}
B. Keszegh and D. P\'alv\"olgyi, \textit{Convex polygons are self-coverable}, Discrete Comput. Geom. \textbf{51} (2014), no.~4, 885--895.

\bibitem{Mat02}
J. Matou{\v{s}}ek, \textit{Lectures on Discrete Geometry}, Graduate Texts in Mathematics, vol. 212, Springer-Verlag, New York, 2002.

\bibitem{Pach86}
J. Pach, \textit{Covering the plane with convex polygons}, Discrete Comput. Geom. \textbf{1} (1986), no.~1, 73--81.

\bibitem{PTar13}
J. Pach and G. Tardos, \textit{Tight lower bounds for the size of epsilon-nets}, J. Amer. Math. Soc. \textbf{26} (2013), no.~3, 645--658.

\bibitem{PT09}
J. Pach and G. T\'oth, \textit{Decomposition of multiple covering into many parts}, Comput. Geom. \textbf{42} (2009), 127--133.

\bibitem{Radon21}
J. Radon, \textit{Mengen konvexer K\"orper, die einen gemeinsamen Punkt enthalten}, Math. Ann. \textbf{83} (1921), no.~1--2, 113--115.

\bibitem{Tuz89}
Z. Tuza, \textit{Minimum number of elements representing a set system of given rank}, J. Combin. Theory Ser. A \textbf{52} (1989), 84--89.

\end{thebibliography}
\end{document}
"#;

/// Changes the process working directory for the lifetime of the guard.
/// Only used under `TEST_MUTEX`, since the working directory is process-wide.
struct CwdGuard(PathBuf);

impl CwdGuard {
    fn enter(dir: &Path) -> Self {
        let original = std::env::current_dir().unwrap();
        std::env::set_current_dir(dir).unwrap();
        Self(original)
    }
}

impl Drop for CwdGuard {
    fn drop(&mut self) {
        let _ = std::env::set_current_dir(&self.0);
    }
}

const THREE_ENTRY_BIB: &str = concat!(
    "@article{a, author = {A}, title = {Alpha}, year = {2020}}\n\n",
    "@article{b, author = {B}, title = {Beta}, year = {2021}}\n\n",
    "@article{c, author = {C}, title = {Gamma}, year = {2022}}\n",
);

#[tokio::test]
async fn test_extract_missing_tex_fails() {
    let _guard = TEST_MUTEX.lock().await;
    let temp_dir = tempfile::tempdir().unwrap();
    let (_main_bib, _cfg, _env_guard) = setup_test_config_and_bib(temp_dir.path(), "");
    let result =
        run_bibfile_extract("missing_doc.tex", &[], None, false, false, false, false).await;
    assert!(result.is_err());
    assert!(
        result
            .unwrap_err()
            .to_string()
            .contains("LaTeX document not found")
    );
}

#[tokio::test]
#[ignore = "tier3"]
async fn test_extract_bibtex_integration_valid_pdf() {
    let _guard = TEST_MUTEX.lock().await;
    let temp_dir = tempfile::tempdir().unwrap();
    let main_bib_content = r"
@article{Knuth1984,
  author = {Donald E. Knuth},
  title = {Literate Programming},
  journal = {The Computer Journal},
  year = {1984},
  volume = {27},
  number = {2},
  pages = {97--111}
}
";
    let (_main_bib, _cfg, _env_guard) =
        setup_test_config_and_bib(temp_dir.path(), main_bib_content);

    let tex_file = temp_dir.path().join("paper.tex");
    let tex_content = r"
\documentclass{article}
\begin{document}
Hello \cite{Knuth1984}
\bibliographystyle{plain}
\bibliography{paper}
\end{document}
";
    std::fs::write(&tex_file, tex_content).unwrap();

    let res = run_bibfile_extract(
        &tex_file.to_string_lossy(),
        &[],
        None,
        false,
        false,
        false,
        false,
    )
    .await;
    assert!(res.is_ok(), "Extraction failed: {:?}", res.err());

    let target_bib = temp_dir.path().join("paper.bib");
    assert!(target_bib.exists(), "Target bib file was not created");
    let bib_str = std::fs::read_to_string(&target_bib).unwrap();
    assert!(bib_str.contains("@article{Knuth1984"));

    let pdf_file = temp_dir.path().join("paper.pdf");
    assert!(pdf_file.exists(), "PDF file was not produced");
    assert!(std::fs::metadata(&pdf_file).unwrap().len() > 0);
}

#[tokio::test]
#[ignore = "tier3"]
async fn test_extract_biber_biblatex_integration_valid_pdf() {
    let _guard = TEST_MUTEX.lock().await;
    let temp_dir = tempfile::tempdir().unwrap();
    let main_bib_content = r"
@book{Lamport1994,
  author = {Leslie Lamport},
  title = {LaTeX: A Document Preparation System},
  year = {1994},
  publisher = {Addison-Wesley}
}
";
    let (_main_bib, _cfg, _env_guard) =
        setup_test_config_and_bib(temp_dir.path(), main_bib_content);

    let tex_file = temp_dir.path().join("manuscript.tex");
    let tex_content = r"
\documentclass{article}
\usepackage[backend=biber]{biblatex}
\addbibresource{manuscript.bib}
\begin{document}
Citing \autocite{Lamport1994}
\printbibliography
\end{document}
";
    std::fs::write(&tex_file, tex_content).unwrap();

    let res = run_bibfile_extract(
        &tex_file.to_string_lossy(),
        &[],
        None,
        false,
        false,
        false,
        false,
    )
    .await;
    assert!(res.is_ok(), "Biber extraction failed: {:?}", res.err());

    let target_bib = temp_dir.path().join("manuscript.bib");
    assert!(target_bib.exists(), "Target bib file was not created");
    let bib_str = std::fs::read_to_string(&target_bib).unwrap();
    assert!(bib_str.contains("@book{Lamport1994"));

    let pdf_file = temp_dir.path().join("manuscript.pdf");
    assert!(
        pdf_file.exists(),
        "PDF file was not produced by latexmk+biber"
    );
    assert!(std::fs::metadata(&pdf_file).unwrap().len() > 0);
}

#[tokio::test]
#[ignore = "tier3"]
async fn test_extract_syntax_error_fails_and_bails_out() {
    let _guard = TEST_MUTEX.lock().await;
    let temp_dir = tempfile::tempdir().unwrap();
    let (_main_bib, _cfg, _env_guard) = setup_test_config_and_bib(temp_dir.path(), "");

    let tex_file = temp_dir.path().join("broken.tex");
    let broken_content = r"
\documentclass{article}
\begin{document}
\invalidlatexcommandXYZDoesNotExist
\end{document}
";
    std::fs::write(&tex_file, broken_content).unwrap();

    let res = run_bibfile_extract(
        &tex_file.to_string_lossy(),
        &[],
        None,
        false,
        false,
        false,
        false,
    )
    .await;
    assert!(res.is_err(), "Expected syntax error to fail compilation");
    let err_msg = res.unwrap_err().to_string();
    assert!(
        err_msg.contains("latexmk compilation failed")
            || err_msg.contains("invalidlatexcommandXYZDoesNotExist"),
        "Error message should contain diagnostic output: {}",
        err_msg
    );
}

#[test]
fn test_extract_flags_target_resolution() {
    let tex_path = Path::new("sub/my_doc.tex");

    // 1. Default -> replaces extension with .bib
    let def = resolve_target_bib(tex_path, None, false).unwrap();
    assert_eq!(def, PathBuf::from("sub/my_doc.bib"));

    // 2. Custom -f <file>
    let custom = resolve_target_bib(tex_path, Some("custom/target.bib"), false).unwrap();
    assert_eq!(custom, PathBuf::from("custom/target.bib"));

    // 3. --global -> uses configured main_bib
    let _guard = TEST_MUTEX.blocking_lock();
    let temp_dir = tempfile::tempdir().unwrap();
    let (main_bib, _cfg, _env_guard) = setup_test_config_and_bib(temp_dir.path(), "");
    let global = resolve_target_bib(tex_path, None, true).unwrap();
    assert_eq!(global, main_bib);
}

#[tokio::test]
#[ignore = "tier3"]
async fn test_extract_keys_discovered_from_aux_second_pass() {
    let _guard = TEST_MUTEX.lock().await;
    let temp_dir = tempfile::tempdir().unwrap();
    let main_bib_content = r"
@article{Knuth1984,
  author = {Donald E. Knuth},
  title = {Literate Programming},
  journal = {The Computer Journal},
  year = {1984},
  volume = {27},
  number = {2},
  pages = {97--111}
}
";
    let (_main_bib, _cfg, _env_guard) =
        setup_test_config_and_bib(temp_dir.path(), main_bib_content);

    let tex_file = temp_dir.path().join("indirect.tex");
    // Use an indirect TeX macro \def\citevia{\csname cite\endcsname} so static parser does not match \citevia
    let tex_content = r"
\documentclass{article}
\def\citevia#1{\csname cite\endcsname{#1}}
\begin{document}
Indirect: \citevia{Knuth1984}
\bibliographystyle{plain}
\bibliography{indirect}
\end{document}
";
    std::fs::write(&tex_file, tex_content).unwrap();

    let res = run_bibfile_extract(
        &tex_file.to_string_lossy(),
        &[],
        None,
        false,
        false,
        false,
        false,
    )
    .await;
    assert!(
        res.is_ok(),
        "Second pass extraction failed: {:?}",
        res.err()
    );

    let target_bib = temp_dir.path().join("indirect.bib");
    assert!(target_bib.exists());
    let bib_content = std::fs::read_to_string(&target_bib).unwrap();
    assert!(bib_content.contains("@article{Knuth1984"));

    let pdf_file = temp_dir.path().join("indirect.pdf");
    assert!(pdf_file.exists());
    assert!(std::fs::metadata(&pdf_file).unwrap().len() > 0);
}

#[tokio::test]
async fn test_multiple_source_bibliographies_and_precedence() {
    let _guard = TEST_MUTEX.lock().await;
    let temp_dir = tempfile::tempdir().unwrap();
    let (_main_bib, _cfg, _env_guard) = setup_test_config_and_bib(temp_dir.path(), "");
    let s1_path = temp_dir.path().join("s1.bib");
    let s2_path = temp_dir.path().join("s2.bib");
    let s1_content = "@string{venue = {Venue S1}}\n@article{common, author = {Author A}, title = {Title S1}, year = {2021}}\n@article{only_s1, author = {Author B}, title = {Title Only S1}, journal = venue, year = {2022}}\n";
    let s2_content = "@string{venue = {Venue S2}}\n@string{extra = {Extra Venue}}\n@article{common, author = {Author C}, title = {Title S2}, year = {2023}}\n@article{only_s2, author = {Author D}, title = {Title Only S2}, journal = extra, year = {2024}}\n";
    std::fs::write(&s1_path, s1_content).unwrap();
    std::fs::write(&s2_path, s2_content).unwrap();

    let tex_file = temp_dir.path().join("doc.tex");
    std::fs::write(
        &tex_file,
        "\\documentclass{article}\\begin{document}\\cite{common, only_s1, only_s2}\\end{document}",
    )
    .unwrap();

    let sources = vec![
        s1_path.to_string_lossy().to_string(),
        s2_path.to_string_lossy().to_string(),
    ];
    let res = run_bibfile_extract(
        &tex_file.to_string_lossy(),
        &sources,
        None,
        false,
        true,
        false,
        true,
    )
    .await;
    assert!(res.is_ok(), "Extraction failed: {:?}", res.err());

    let target_bib = temp_dir.path().join("doc.bib");
    assert!(target_bib.exists());
    let content = std::fs::read_to_string(&target_bib).unwrap();
    assert!(content.contains("Title S1"));
    assert!(!content.contains("Title S2"));
    assert!(content.contains("Title Only S1"));
    assert!(content.contains("Title Only S2"));
    assert!(content.contains("Venue S1"), "first source defines `venue`");
    assert!(
        !content.contains("Venue S2"),
        "shadowed definition is not copied"
    );
    assert!(
        content.contains("Extra Venue"),
        "`extra` is referenced by only_s2"
    );
    assert!(content.contains("journal      = venue"));
    assert!(content.contains("journal      = extra"));
}

#[tokio::test]
async fn test_extract_copies_only_referenced_macros_and_keeps_target_macros() {
    let _guard = TEST_MUTEX.lock().await;
    let temp_dir = tempfile::tempdir().unwrap();
    let (_main_bib, _cfg, _env_guard) = setup_test_config_and_bib(temp_dir.path(), "");
    let source_path = temp_dir.path().join("source.bib");
    let source_content = concat!(
        "@string{SOCG = {Proc. Sympos. Comput. Geom.}}\n",
        "@string{SOCG_1991 = SOCG # \", 1991\"}\n",
        "@string{IPL = {Inform. Process. Lett.}}\n",
        "@string{UNUSED = {Nobody cites this}}\n",
        "@inproceedings{cited, author = {Author A}, title = {Cited}, booktitle = SOCG_1991, year = 1991}\n",
        "@article{uncited, author = {Author B}, title = {Uncited}, journal = IPL, year = 2000}\n",
    );
    std::fs::write(&source_path, source_content).unwrap();

    let tex_file = temp_dir.path().join("doc.tex");
    std::fs::write(
        &tex_file,
        "\\documentclass{article}\\begin{document}\\cite{cited}\\end{document}",
    )
    .unwrap();

    // Pre-existing target with its own (unrelated) macro that must survive.
    let target_path = temp_dir.path().join("doc.bib");
    std::fs::write(&target_path, "@string{MINE = {Kept by the user}}\n").unwrap();

    let sources = vec![source_path.to_string_lossy().to_string()];
    let res = run_bibfile_extract(
        &tex_file.to_string_lossy(),
        &sources,
        None,
        false,
        true,
        false,
        true,
    )
    .await;
    assert!(res.is_ok(), "Extraction failed: {:?}", res.err());

    let content = std::fs::read_to_string(&target_path).unwrap();
    assert!(content.contains("@string{MINE = {Kept by the user}}"));
    assert!(content.contains("@string{SOCG = {Proc. Sympos. Comput. Geom.}}"));
    assert!(content.contains("@string{SOCG_1991 = SOCG # \", 1991\"}"));
    assert!(
        !content.contains("IPL"),
        "macro of an uncited entry is not copied"
    );
    assert!(
        !content.contains("UNUSED"),
        "unreferenced macro is not copied"
    );
    assert!(content.contains("booktitle    = SOCG_1991"));
    assert_eq!(content.matches("@string{").count(), 3);
}

#[tokio::test]
async fn test_extract_keeps_alternatives_without_duplicating_them() {
    let _guard = TEST_MUTEX.lock().await;
    let temp_dir = tempfile::tempdir().unwrap();
    let (_main_bib, _cfg, _env_guard) = setup_test_config_and_bib(temp_dir.path(), "");
    let source_path = temp_dir.path().join("source.bib");
    std::fs::write(
        &source_path,
        concat!(
            "%% dider-enrich: doi_alt from crossref\n",
            "@article{cited, author = {Author A}, title = {Cited}, year = 1991,\n",
            "  doi = {10.1000/own}, doi_alt = {10.1000/other}, pages = {1--9}, pages_alt = {1--10}}\n",
        ),
    )
    .unwrap();
    let tex_file = temp_dir.path().join("doc.tex");
    std::fs::write(
        &tex_file,
        "\\documentclass{article}\\begin{document}\\cite{cited}\\end{document}",
    )
    .unwrap();
    let target_path = temp_dir.path().join("doc.bib");
    let sources = vec![source_path.to_string_lossy().to_string()];
    for _ in 0..2 {
        let res = run_bibfile_extract(
            &tex_file.to_string_lossy(),
            &sources,
            None,
            false,
            true,
            false,
            true,
        )
        .await;
        assert!(res.is_ok(), "Extraction failed: {:?}", res.err());
    }

    let content = std::fs::read_to_string(&target_path).unwrap();
    assert_eq!(content.matches("doi_alt      = {10.1000/other}").count(), 1);
    assert_eq!(content.matches("pages_alt    = {1--10}").count(), 1);
    assert_eq!(
        content
            .matches("%% dider-enrich: doi_alt from crossref")
            .count(),
        1
    );
    assert!(!content.contains("doi_alt2") && !content.contains("pages_alt2"));
}

#[tokio::test]
async fn test_output_target_bib_destination() {
    let _guard = TEST_MUTEX.lock().await;
    let temp_dir = tempfile::tempdir().unwrap();
    let (_main_bib, _cfg, _env_guard) = setup_test_config_and_bib(
        temp_dir.path(),
        "@article{key1, author = {Author A}, title = {Title 1}, year = {2021}}\n",
    );
    let tex_file = temp_dir.path().join("doc.tex");
    std::fs::write(
        &tex_file,
        "\\documentclass{article}\\begin{document}\\cite{key1}\\end{document}",
    )
    .unwrap();

    let custom_target = temp_dir.path().join("custom").join("target.bib");
    let res = run_bibfile_extract(
        &tex_file.to_string_lossy(),
        &[],
        Some(&custom_target.to_string_lossy()),
        false,
        true,
        false,
        true,
    )
    .await;
    assert!(res.is_ok(), "Extraction failed: {:?}", res.err());
    assert!(custom_target.exists());
    assert!(!temp_dir.path().join("doc.bib").exists());
    let content = std::fs::read_to_string(&custom_target).unwrap();
    assert!(content.contains("@article{key1"));
}

#[test]
fn test_sync_required_preambles_filters_unused_and_keeps_transitive_and_global() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let source = crate::parser::parse_bib(concat!(
        "@string{PMAC = \"GlobalText\"}\n",
        "@string{V = \"\\mymacro{Venue}\"}\n",
        "@string{UNUSED_M = \"\\unusedm{Nope}\"}\n",
        "@preamble{\"\\providecommand{\\usedentry}[1]{#1}\"}\n",
        "@preamble{\"\\providecommand{\\helper}[1]{#1}\"}\n",
        "@preamble{\"\\providecommand{\\mymacro}[1]{\\helper{#1}}\"}\n",
        "@preamble{\"\\providecommand{\\unusedcmd}[1]{}\"}\n",
        "@preamble{\"\\providecommand{\\unusedm}[1]{}\"}\n",
        "@preamble{\"\\hyphenation{op-tical net-works}\"}\n",
        "@preamble{\"pre \" # PMAC # \"\"}\n",
        "@article{k, author={A}, title={\\usedentry{T}}, journal=V, year={2020}}\n",
    ))
    .unwrap();
    let mut target = BibDatabase::new();
    sync_keys_to_db(&["k".into()], &source, &mut target);
    let joined = target.preambles.join("\n");
    assert!(joined.contains("\\usedentry"), "{joined}");
    assert!(joined.contains("\\mymacro"), "{joined}");
    assert!(joined.contains("\\helper"), "{joined}");
    assert!(joined.contains("\\hyphenation"), "{joined}");
    assert!(joined.contains("PMAC"), "{joined}");
    assert!(!joined.contains("\\unusedcmd"), "{joined}");
    assert!(!joined.contains("\\unusedm"), "{joined}");
    assert!(
        target.macros.iter().any(|(n, _)| n == "PMAC"),
        "macro referenced by kept global preamble must be pulled: {:?}",
        target.macros
    );
    assert!(!target.macros.iter().any(|(n, _)| n == "UNUSED_M"));
}

#[path = "extract_pipeline_tests.rs"]
mod pipeline_tests;

#[path = "extract_latex_tests.rs"]
mod latex_tests;
