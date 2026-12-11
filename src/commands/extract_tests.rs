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

#[tokio::test]
async fn test_prune_discards_uncited_and_writes_bak() {
    let _guard = TEST_MUTEX.lock().await;
    let temp_dir = tempfile::tempdir().unwrap();
    let target_bib = temp_dir.path().join("target.bib");
    let target_content = "@article{cited, author = {Author A}, title = {Cited}, year = {2020}}\n\n@article{uncited, author = {Author B}, title = {Uncited}, year = {2020}}\n";
    std::fs::write(&target_bib, target_content).unwrap();

    let tex_file = temp_dir.path().join("paper.tex");
    std::fs::write(
        &tex_file,
        "\\documentclass{article}\\begin{document}\\cite{cited}\\end{document}",
    )
    .unwrap();

    let (_main_bib, _cfg, _env_guard) = setup_test_config_and_bib(
        temp_dir.path(),
        "@article{cited, author = {Author A}, title = {Cited}, year = {2020}}\n",
    );

    let res = run_bibfile_extract(
        &tex_file.to_string_lossy(),
        &[],
        Some(&target_bib.to_string_lossy()),
        true,
        true,
        false,
        true,
    )
    .await;
    assert!(res.is_ok(), "Extraction failed: {:?}", res.err());

    assert!(
        !temp_dir.path().join("target.bak").exists(),
        "legacy <stem>.bak name must not be used"
    );
    let bak_file = temp_dir.path().join("target.bib.bak");
    assert!(bak_file.exists(), "target.bib.bak should exist");
    let bak_content = std::fs::read_to_string(&bak_file).unwrap();
    assert!(bak_content.contains("@article{uncited"));
    assert!(bak_content.contains("@article{cited"));

    let pruned_content = std::fs::read_to_string(&target_bib).unwrap();
    assert!(pruned_content.contains("@article{cited"));
    assert!(!pruned_content.contains("@article{uncited"));
}

#[tokio::test]
async fn test_prune_safety_guardrail_refuses_main_bib() {
    let _guard = TEST_MUTEX.lock().await;
    let temp_dir = tempfile::tempdir().unwrap();
    let main_content = "@article{key1, author = {Author A}, title = {Title}, year = {2020}}\n";
    let (main_bib, _cfg, _env_guard) = setup_test_config_and_bib(temp_dir.path(), main_content);

    let tex_file = temp_dir.path().join("paper.tex");
    std::fs::write(
        &tex_file,
        "\\documentclass{article}\\begin{document}\\cite{key1}\\end{document}",
    )
    .unwrap();

    // Refuse when explicit -o points to main_bib
    let res = run_bibfile_extract(
        &tex_file.to_string_lossy(),
        &[],
        Some(&main_bib.to_string_lossy()),
        true,
        true,
        false,
        true,
    )
    .await;
    assert!(res.is_err());
    assert!(
        res.unwrap_err()
            .to_string()
            .contains("Refusing to prune main bibliography")
    );

    // Refuse when --global is used with --prune
    let res_global = run_bibfile_extract(
        &tex_file.to_string_lossy(),
        &[],
        None,
        true,
        true,
        true,
        true,
    )
    .await;
    assert!(res_global.is_err());
    assert!(
        res_global
            .unwrap_err()
            .to_string()
            .contains("Refusing to prune main bibliography")
    );

    // Verify main_bib was not modified
    let content = std::fs::read_to_string(&main_bib).unwrap();
    assert_eq!(content, main_content);
}

#[tokio::test]
async fn test_default_non_prune_mode_preserves_existing_uncited_entries() {
    let _guard = TEST_MUTEX.lock().await;
    let temp_dir = tempfile::tempdir().unwrap();
    let target_bib = temp_dir.path().join("target.bib");
    let initial_target =
        "@article{existing_uncited, author = {Author A}, title = {Old Uncited}, year = {2019}}\n";
    std::fs::write(&target_bib, initial_target).unwrap();

    let (_main_bib, _cfg, _env_guard) = setup_test_config_and_bib(
        temp_dir.path(),
        "@article{newly_cited, author = {Author B}, title = {Newly Cited}, year = {2020}}\n",
    );

    let tex_file = temp_dir.path().join("paper.tex");
    std::fs::write(
        &tex_file,
        "\\documentclass{article}\\begin{document}\\cite{newly_cited}\\end{document}",
    )
    .unwrap();

    let res = run_bibfile_extract(
        &tex_file.to_string_lossy(),
        &[],
        Some(&target_bib.to_string_lossy()),
        false,
        true,
        false,
        true,
    )
    .await;
    assert!(res.is_ok(), "Extraction failed: {:?}", res.err());

    // Adding entries is an in-place rewrite too: the pre-run state is the
    // undo backup.
    let bak_file = temp_dir.path().join("target.bib.bak");
    assert_eq!(std::fs::read_to_string(&bak_file).unwrap(), initial_target);

    let content = std::fs::read_to_string(&target_bib).unwrap();
    assert!(content.contains("@article{existing_uncited"));
    assert!(content.contains("@article{newly_cited"));
}

#[tokio::test]
async fn test_no_compile_updates_bib_without_running_latexmk() {
    let _guard = TEST_MUTEX.lock().await;
    let temp_dir = tempfile::tempdir().unwrap();
    let (_main_bib, _cfg, _env_guard) = setup_test_config_and_bib(
        temp_dir.path(),
        "@article{key1, author = {Author A}, title = {Title}, year = {2020}}\n",
    );

    let tex_file = temp_dir.path().join("paper.tex");
    std::fs::write(
        &tex_file,
        "\\documentclass{article}\\begin{document}\\cite{key1}\\end{document}",
    )
    .unwrap();

    let res = run_bibfile_extract(
        &tex_file.to_string_lossy(),
        &[],
        None,
        false,
        true,
        false,
        true,
    )
    .await;
    assert!(res.is_ok(), "Extraction failed: {:?}", res.err());

    let target_bib = temp_dir.path().join("paper.bib");
    assert!(target_bib.exists());
    let content = std::fs::read_to_string(&target_bib).unwrap();
    assert!(content.contains("@article{key1"));

    assert!(!temp_dir.path().join("paper.pdf").exists());
    assert!(!temp_dir.path().join("paper.aux").exists());
    assert!(!temp_dir.path().join("paper.log").exists());
}

#[tokio::test]
async fn test_extract_auto_enrich_and_no_enrich() {
    let _guard = TEST_MUTEX.lock().await;
    let temp_dir = tempfile::tempdir().unwrap();
    let (_main_bib, _cfg, _env_guard) = setup_test_config_and_bib(
        temp_dir.path(),
        "@article{key1, author = {Author A}, title = {Title}, year = {2020}, doi = {10.1234/test}, url = {https://example.com}, pages = {1--2}, volume = {1}}\n",
    );

    let tex_file = temp_dir.path().join("doc.tex");
    std::fs::write(
        &tex_file,
        "\\documentclass{article}\\begin{document}\\cite{key1}\\end{document}",
    )
    .unwrap();

    let target_bib = temp_dir.path().join("doc.bib");

    // 1. With no_enrich = false -> auto-enrich runs, doesn't poison on empty changes
    let res = run_bibfile_extract(
        &tex_file.to_string_lossy(),
        &[],
        Some(&target_bib.to_string_lossy()),
        false,
        true,
        false,
        false,
    )
    .await;
    assert!(res.is_ok());
    let content = std::fs::read_to_string(&target_bib).unwrap();
    assert!(!content.contains(crate::enricher::ENRICHED_FIELD));

    // 2. With no_enrich = true on new target -> entry is not stamped
    let target_bib2 = temp_dir.path().join("doc2.bib");
    let res2 = run_bibfile_extract(
        &tex_file.to_string_lossy(),
        &[],
        Some(&target_bib2.to_string_lossy()),
        false,
        true,
        false,
        true,
    )
    .await;
    assert!(res2.is_ok());
    let content2 = std::fs::read_to_string(&target_bib2).unwrap();
    assert!(!content2.contains(crate::enricher::ENRICHED_FIELD));
}

#[test]
fn test_extract_rollback_restores_target_and_leaves_backup_alone() {
    let temp_dir = tempfile::tempdir().unwrap();
    let target_bib = temp_dir.path().join("out.bib");
    let bak_path = temp_dir.path().join("out.bib.bak");
    let original = "@article{keepme,\n  title = {Must Not Be Lost}\n}\n";
    std::fs::write(&target_bib, "partial").unwrap();
    std::fs::write(&bak_path, "previous undo state").unwrap();

    // A failed run restores the target; the backup was never touched by it.
    let note = rollback_target_bib(&target_bib, Some(original.as_bytes()));
    assert!(note.contains("restored to its previous state"), "{note}");
    assert_eq!(std::fs::read_to_string(&target_bib).unwrap(), original);
    assert_eq!(
        std::fs::read_to_string(&bak_path).unwrap(),
        "previous undo state"
    );

    // A target that did not exist before the run is removed again.
    let note = rollback_target_bib(&target_bib, None);
    assert!(note.contains("removed"), "{note}");
    assert!(!target_bib.exists());
    assert!(bak_path.exists());
}

#[test]
fn test_backup_run_original_records_pre_run_state_only_on_change() {
    let temp_dir = tempfile::tempdir().unwrap();
    let target = temp_dir.path().join("paper.bib");
    let bak = temp_dir.path().join("paper.bib.bak");

    // Unchanged target: an older undo state survives.
    std::fs::write(&target, "v1").unwrap();
    std::fs::write(&bak, "v0").unwrap();
    backup_run_original(&target, Some(b"v1")).unwrap();
    assert_eq!(std::fs::read_to_string(&bak).unwrap(), "v0");

    // Changed target: the backup becomes the state before this run.
    std::fs::write(&target, "v2").unwrap();
    backup_run_original(&target, Some(b"v1")).unwrap();
    assert_eq!(std::fs::read_to_string(&bak).unwrap(), "v1");

    // A target created by this run has nothing to back up.
    let fresh = temp_dir.path().join("fresh.bib");
    std::fs::write(&fresh, "new").unwrap();
    backup_run_original(&fresh, None).unwrap();
    assert!(!temp_dir.path().join("fresh.bib.bak").exists());
}

#[tokio::test]
async fn test_run_latexmk_once_async() {
    let _ = run_latexmk_once(Path::new("nonexistent_latexmk_test.tex")).await;
}

#[test]
fn test_extract_keys_from_sibling_aux_and_bcf() {
    let dir = tempfile::tempdir().unwrap();
    let tex = dir.path().join("doc.tex");
    std::fs::write(&tex, "").unwrap();
    std::fs::write(
        dir.path().join("doc.aux"),
        "\\citation{one}\n\\abx@aux@cite{0}{two}\n",
    )
    .unwrap();
    std::fs::write(
        dir.path().join("doc.bcf"),
        "<bcf:citekey>three</bcf:citekey>",
    )
    .unwrap();

    let mut keys: Vec<String> = extract_aux_and_bcf_keys(&tex).into_iter().collect();
    keys.sort();
    assert_eq!(keys, vec!["one", "three", "two"]);
}

#[test]
fn test_discover_key_files_from_recorder_in_output_dir() {
    let dir = tempfile::tempdir().unwrap();
    let tex = dir.path().join("paper.tex");
    std::fs::write(&tex, "").unwrap();

    let out_dir = dir.path().join("junk");
    std::fs::create_dir_all(&out_dir).unwrap();
    std::fs::write(out_dir.join("paper.aux"), "\\citation{alpha,beta}\n").unwrap();
    std::fs::write(
        out_dir.join("paper.bcf"),
        "<bcf:citekey>gamma</bcf:citekey>",
    )
    .unwrap();
    std::fs::write(
        out_dir.join("paper.fls"),
        format!(
            "PWD {}\nINPUT /usr/share/tex/iftex.sty\nOUTPUT junk/paper.aux\nOUTPUT junk/paper.bcf\n",
            dir.path().display()
        ),
    )
    .unwrap();

    let mut keys: Vec<String> = extract_aux_and_bcf_keys(&tex).into_iter().collect();
    keys.sort();
    assert_eq!(keys, vec!["alpha", "beta", "gamma"]);
}

#[test]
fn test_discover_key_files_falls_back_without_recorder() {
    let dir = tempfile::tempdir().unwrap();
    let tex = dir.path().join("nested.tex");
    std::fs::write(&tex, "").unwrap();

    // No .fls anywhere: discovery must still find a redirected output dir.
    let out_dir = dir.path().join("build");
    std::fs::create_dir_all(&out_dir).unwrap();
    std::fs::write(out_dir.join("nested.aux"), "\\citation{deep}\n").unwrap();

    let keys = extract_aux_and_bcf_keys(&tex);
    assert!(
        keys.contains("deep"),
        "expected to find nested .aux: {keys:?}"
    );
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

#[tokio::test]
async fn test_extract_embedded_thebibliography_offline() {
    let _guard = TEST_MUTEX.lock().await;
    let temp_dir = tempfile::tempdir().unwrap();
    let (_main_bib, _cfg, _env_guard) = setup_test_config_and_bib(temp_dir.path(), "");
    let _dblp_guard = crate::config::TestEnvGuard::set(
        "DIDER_DBLP_DB",
        temp_dir.path().join("nonexistent_dblp.db"),
    );
    let tex_path = temp_dir.path().join("sample_embedded.tex");
    std::fs::write(&tex_path, SAMPLE_EMBEDDED_TEX).unwrap();
    let target_bib = temp_dir.path().join("sample_embedded.bib");

    let res = run_extract(
        tex_path.to_str().unwrap(),
        &[],
        Some(target_bib.to_str().unwrap()),
        ExtractOptions {
            prune: false,
            no_compile: true,
            is_global: false,
            no_enrich: true,
            offline: true,
            no_ai: true,
        },
    )
    .await;

    assert!(res.is_ok(), "Embedded extract failed: {:?}", res.err());
    assert!(target_bib.exists());

    let db = crate::parser::load_bib_file(&target_bib).unwrap();
    assert_eq!(db.len(), 13, "Expected 13 entries in extracted bib file");

    let mut keys: Vec<String> = db.entries.iter().map(|e| e.key.clone()).collect();
    keys.sort();
    let expected = vec![
        "BBHS25", "BK22", "BP90", "Doe26", "EG61", "KP12", "KP14", "Mat02", "PT09", "PTar13",
        "Pach86", "Radon21", "Tuz89",
    ];
    assert_eq!(keys, expected);

    // Verify key fields on specific entries
    let bp90 = db.get("BP90").unwrap();
    assert_eq!(bp90.fields.get("year").map(|s| s.as_str()), Some("1990"));
    assert_eq!(bp90.fields.get("volume").map(|s| s.as_str()), Some("10"));
    assert_eq!(
        bp90.fields.get("pages").map(|s| s.as_str()),
        Some("185--194")
    );
    assert!(bp90.fields.get("title").unwrap().contains("Carath"));

    let bbhs = db.get("BBHS25").unwrap();
    assert_eq!(
        bbhs.fields.get("eprint").map(|s| s.as_str()),
        Some("2504.08377")
    );
    assert_eq!(bbhs.fields.get("year").map(|s| s.as_str()), Some("2025"));

    let mat = db.get("Mat02").unwrap();
    assert_eq!(mat.fields.get("year").map(|s| s.as_str()), Some("2002"));
    assert_eq!(mat.fields.get("volume").map(|s| s.as_str()), Some("212"));
    assert!(
        mat.fields
            .get("title")
            .unwrap()
            .contains("Lectures on Discrete Geometry")
    );
}

#[tokio::test]
async fn test_extract_embedded_thebibliography_prune() {
    let _guard = TEST_MUTEX.lock().await;
    let temp_dir = tempfile::tempdir().unwrap();
    let (_main_bib, _cfg, _env_guard) = setup_test_config_and_bib(temp_dir.path(), "");
    let _dblp_guard = crate::config::TestEnvGuard::set(
        "DIDER_DBLP_DB",
        temp_dir.path().join("nonexistent_dblp.db"),
    );
    let tex_path = temp_dir.path().join("sample_embedded.tex");
    std::fs::write(&tex_path, SAMPLE_EMBEDDED_TEX).unwrap();
    let target_bib = temp_dir.path().join("sample_embedded_pruned.bib");

    let res = run_extract(
        tex_path.to_str().unwrap(),
        &[],
        Some(target_bib.to_str().unwrap()),
        ExtractOptions {
            prune: true,
            no_compile: true,
            is_global: false,
            no_enrich: true,
            offline: true,
            no_ai: true,
        },
    )
    .await;

    assert!(
        res.is_ok(),
        "Embedded extract with prune failed: {:?}",
        res.err()
    );
    assert!(target_bib.exists());

    let db = crate::parser::load_bib_file(&target_bib).unwrap();
    assert_eq!(
        db.len(),
        2,
        "Expected exactly 2 cited entries in pruned bib file"
    );

    let mut keys: Vec<String> = db.entries.iter().map(|e| e.key.clone()).collect();
    keys.sort();
    assert_eq!(keys, vec!["BP90", "Doe26"]);
}

#[test]
fn test_effective_cited_keys_expands_nocite_star() {
    let source = crate::parser::parse_bib(THREE_ENTRY_BIB).unwrap();
    let explicit = crate::latex_parser::CitedKeys {
        keys: vec!["c".to_string(), "x".to_string()],
        all: false,
    };
    assert_eq!(effective_cited_keys(explicit.clone(), &source), ["c", "x"]);
    let all = crate::latex_parser::CitedKeys {
        all: true,
        ..explicit
    };
    assert_eq!(effective_cited_keys(all, &source), ["c", "x", "a", "b"]);
}

#[tokio::test]
async fn test_extract_honors_nocite_star() {
    let _guard = TEST_MUTEX.lock().await;
    let temp_dir = tempfile::tempdir().unwrap();
    let (_main_bib, _cfg, _env_guard) = setup_test_config_and_bib(temp_dir.path(), THREE_ENTRY_BIB);
    let tex = temp_dir.path().join("paper.tex");
    std::fs::write(&tex, r"\cite{b}\nocite{*}").unwrap();
    let out = temp_dir.path().join("out.bib");
    let opts = LatexExtractOptions {
        no_enrich: true,
        offline: true,
    };
    run(
        tex.to_str().unwrap(),
        Some(out.to_string_lossy().to_string()),
        opts,
    )
    .await
    .unwrap();
    let db = crate::parser::parse_bib(&std::fs::read_to_string(&out).unwrap()).unwrap();
    let keys: Vec<&str> = db.entries.iter().map(|e| e.key.as_str()).collect();
    assert_eq!(keys, ["b", "a", "c"]);
}

#[test]
fn test_has_thebibliography_detection() {
    let dir = tempfile::tempdir().unwrap();
    let tex_path = dir.path().join("sample_embedded.tex");
    std::fs::write(&tex_path, SAMPLE_EMBEDDED_TEX).unwrap();
    assert!(crate::latex_bib_extractor::has_thebibliography(&tex_path).unwrap());
}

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
async fn test_commented_thebibliography_does_not_trigger_embedded_mode() {
    let _guard = TEST_MUTEX.lock().await;
    let temp_dir = tempfile::tempdir().unwrap();
    let (_main_bib, _cfg, _env_guard) = setup_test_config_and_bib(temp_dir.path(), THREE_ENTRY_BIB);

    let tex_file = temp_dir.path().join("paper.tex");
    std::fs::write(
        &tex_file,
        concat!(
            "\\documentclass{article}\n\\begin{document}\n\\cite{a}\n",
            "% \\begin{thebibliography}{9}\n% \\bibitem{zzz} Old inline reference.\n",
            "% \\end{thebibliography}\n\\bibliography{paper}\n\\end{document}\n"
        ),
    )
    .unwrap();
    let target_bib = temp_dir.path().join("paper.bib");
    std::fs::write(&target_bib, THREE_ENTRY_BIB).unwrap();

    assert!(!crate::latex_bib_extractor::has_thebibliography(&tex_file).unwrap());

    let res = run_bibfile_extract(
        &tex_file.to_string_lossy(),
        &[],
        None,
        false,
        true,
        false,
        true,
    )
    .await;
    assert!(res.is_ok(), "Extraction failed: {:?}", res.err());

    let db = crate::parser::load_bib_file(&target_bib).unwrap();
    assert_eq!(db.len(), 3, "target keeps its entries: {db:?}");
    assert!(db.get("zzz").is_none());
}

#[tokio::test]
async fn test_embedded_mode_backs_up_existing_target() {
    let _guard = TEST_MUTEX.lock().await;
    let temp_dir = tempfile::tempdir().unwrap();
    let (_main_bib, _cfg, _env_guard) = setup_test_config_and_bib(temp_dir.path(), "");
    let _dblp_guard = crate::config::TestEnvGuard::set(
        "DIDER_DBLP_DB",
        temp_dir.path().join("nonexistent_dblp.db"),
    );

    let tex_file = temp_dir.path().join("inline.tex");
    std::fs::write(
        &tex_file,
        concat!(
            "\\documentclass{article}\n\\begin{document}\n\\cite{BP90}\n",
            "\\begin{thebibliography}{9}\n",
            "\\bibitem{BP90} I. B\\'ar\\'any and M. Perles, \\textit{The Carath\\'eodory number for the $k$-core}, Combinatorica \\textbf{10} (1990), no.~2, 185--194.\n",
            "\\end{thebibliography}\n\\end{document}\n"
        ),
    )
    .unwrap();
    let target_bib = temp_dir.path().join("inline.bib");
    std::fs::write(&target_bib, THREE_ENTRY_BIB).unwrap();

    let opts = ExtractOptions {
        no_compile: true,
        no_enrich: true,
        offline: true,
        no_ai: true,
        ..ExtractOptions::default()
    };
    let res = run_extract(&tex_file.to_string_lossy(), &[], None, opts).await;
    assert!(res.is_ok(), "Embedded extraction failed: {:?}", res.err());

    let bak = temp_dir.path().join("inline.bib.bak");
    assert!(bak.exists(), "previous target contents must be backed up");
    assert_eq!(std::fs::read_to_string(&bak).unwrap(), THREE_ENTRY_BIB);
    let db = crate::parser::load_bib_file(&target_bib).unwrap();
    assert!(db.get("BP90").is_some(), "{db:?}");
}

#[tokio::test]
async fn test_latex_extract_refuses_to_overwrite_main_bib() {
    let _guard = TEST_MUTEX.lock().await;
    let temp_dir = tempfile::tempdir().unwrap();
    let (main_bib, _cfg, _env_guard) = setup_test_config_and_bib(temp_dir.path(), THREE_ENTRY_BIB);

    let tex_file = temp_dir.path().join("paper.tex");
    std::fs::write(
        &tex_file,
        "\\documentclass{article}\\begin{document}\\cite{a}\\end{document}",
    )
    .unwrap();

    let res = run(
        &tex_file.to_string_lossy(),
        Some(main_bib.to_string_lossy().to_string()),
        LatexExtractOptions {
            no_enrich: true,
            offline: true,
        },
    )
    .await;
    assert!(res.is_err());
    assert!(
        res.unwrap_err()
            .to_string()
            .contains("Refusing to overwrite the configured main bibliography")
    );
    assert_eq!(std::fs::read_to_string(&main_bib).unwrap(), THREE_ENTRY_BIB);
    assert!(!temp_dir.path().join("main.bib.bak").exists());
}

#[tokio::test]
async fn test_latex_extract_backs_up_existing_output() {
    let _guard = TEST_MUTEX.lock().await;
    let temp_dir = tempfile::tempdir().unwrap();
    let (_main_bib, _cfg, _env_guard) = setup_test_config_and_bib(temp_dir.path(), THREE_ENTRY_BIB);

    let tex_file = temp_dir.path().join("paper.tex");
    std::fs::write(
        &tex_file,
        "\\documentclass{article}\\begin{document}\\cite{a}\\end{document}",
    )
    .unwrap();
    let out = temp_dir.path().join("subset.bib");
    std::fs::write(&out, "@misc{mine, title = {Precious}}\n").unwrap();

    let res = run(
        &tex_file.to_string_lossy(),
        Some(out.to_string_lossy().to_string()),
        LatexExtractOptions {
            no_enrich: true,
            offline: true,
        },
    )
    .await;
    assert!(res.is_ok(), "{:?}", res.err());
    let bak = temp_dir.path().join("subset.bib.bak");
    assert!(bak.exists());
    assert!(std::fs::read_to_string(&bak).unwrap().contains("Precious"));
    assert!(
        std::fs::read_to_string(&out)
            .unwrap()
            .contains("@article{a")
    );
}

#[test]
fn test_aux_keys_found_for_bare_relative_path() {
    let _guard = TEST_MUTEX.blocking_lock();
    let temp_dir = tempfile::tempdir().unwrap();
    std::fs::write(temp_dir.path().join("paper.tex"), "").unwrap();
    std::fs::write(
        temp_dir.path().join("paper.aux"),
        "\\citation{bare_one}\n\\citation{bare_two}\n",
    )
    .unwrap();

    let _cwd = CwdGuard::enter(temp_dir.path());
    let mut keys: Vec<String> = extract_aux_and_bcf_keys(Path::new("paper.tex"))
        .into_iter()
        .collect();
    keys.sort();
    assert_eq!(keys, vec!["bare_one", "bare_two"]);
}

#[test]
fn test_prune_guard_covers_global_main_bib() {
    let temp_dir = tempfile::tempdir().unwrap();
    let local = temp_dir.path().join("local.bib");
    let global = temp_dir.path().join("global.bib");
    let shortcuts = temp_dir.path().join("shortcuts.bib");
    let other = temp_dir.path().join("other.bib");
    for p in [&local, &global, &shortcuts, &other] {
        std::fs::write(p, "").unwrap();
    }
    let config = Config {
        main_bib: local.to_string_lossy().to_string(),
        global_main_bib: global.to_string_lossy().to_string(),
        shortcuts_bib: shortcuts.to_string_lossy().to_string(),
        ..Config::default()
    };

    assert!(is_protected_bib(&local, &config).unwrap());
    assert!(is_protected_bib(&global, &config).unwrap());
    assert!(is_protected_bib(&shortcuts, &config).unwrap());
    assert!(!is_protected_bib(&other, &config).unwrap());

    // Path spelled differently (via `..`) still resolves to the global bib.
    std::fs::create_dir_all(temp_dir.path().join("sub")).unwrap();
    let indirect = temp_dir.path().join("sub").join("..").join("global.bib");
    assert!(is_protected_bib(&indirect, &config).unwrap());

    // Non-existent paths are compared by absolute form.
    let missing = temp_dir.path().join("missing.bib");
    let cfg2 = Config {
        global_main_bib: missing.to_string_lossy().to_string(),
        ..Config::default()
    };
    assert!(is_protected_bib(&missing, &cfg2).unwrap());
    assert!(!is_protected_bib(&other, &cfg2).unwrap());
}

#[tokio::test]
async fn test_latex_extract_pulls_crossref_parent() {
    let _guard = TEST_MUTEX.lock().await;
    let temp_dir = tempfile::tempdir().unwrap();
    let main_content = concat!(
        "@inproceedings{child, author = {A}, title = {Child}, crossref = {parent}}\n\n",
        "@proceedings{parent, title = {Parent Proceedings}, year = {2020}}\n\n",
        "@article{unrelated, author = {B}, title = {Unrelated}, year = {2021}}\n",
    );
    let (_main_bib, _cfg, _env_guard) = setup_test_config_and_bib(temp_dir.path(), main_content);

    let tex_file = temp_dir.path().join("paper.tex");
    std::fs::write(
        &tex_file,
        "\\documentclass{article}\\begin{document}\\cite{child}\\end{document}",
    )
    .unwrap();
    let out = temp_dir.path().join("out.bib");

    let res = run(
        &tex_file.to_string_lossy(),
        Some(out.to_string_lossy().to_string()),
        LatexExtractOptions {
            no_enrich: true,
            offline: true,
        },
    )
    .await;
    assert!(res.is_ok(), "{:?}", res.err());
    let db = crate::parser::load_bib_file(&out).unwrap();
    let keys: Vec<&str> = db.entries.iter().map(|e| e.key.as_str()).collect();
    assert_eq!(keys, vec!["child", "parent"]);
}

#[tokio::test]
async fn test_latex_extract_embedded_default_output_is_extracted_bib() {
    let _guard = TEST_MUTEX.lock().await;
    let temp_dir = tempfile::tempdir().unwrap();
    let (_main_bib, _cfg, _env_guard) = setup_test_config_and_bib(temp_dir.path(), "");
    let _dblp_guard = crate::config::TestEnvGuard::set(
        "DIDER_DBLP_DB",
        temp_dir.path().join("nonexistent_dblp.db"),
    );

    let work = temp_dir.path().join("work");
    std::fs::create_dir_all(&work).unwrap();
    let tex_file = work.join("inline.tex");
    std::fs::write(
        &tex_file,
        concat!(
            "\\documentclass{article}\n\\begin{document}\n\\cite{BP90}\n",
            "\\begin{thebibliography}{9}\n",
            "\\bibitem{BP90} I. B\\'ar\\'any and M. Perles, \\textit{The Carath\\'eodory number for the $k$-core}, Combinatorica \\textbf{10} (1990), no.~2, 185--194.\n",
            "\\end{thebibliography}\n\\end{document}\n"
        ),
    )
    .unwrap();

    let _cwd = CwdGuard::enter(&work);
    let res = run("inline.tex", None, LatexExtractOptions::default()).await;
    assert!(res.is_ok(), "{:?}", res.err());

    assert!(
        work.join("extracted.bib").exists(),
        "default output must be extracted.bib"
    );
    assert!(
        !work.join("inline.bib").exists(),
        "embedded route must not write <tex>.bib"
    );
    let db = crate::parser::load_bib_file(work.join("extracted.bib")).unwrap();
    assert!(db.get("BP90").is_some(), "{db:?}");
}

#[tokio::test]
async fn test_prune_backup_uses_bib_bak_and_noop_prune_does_not_rewrite() {
    let _guard = TEST_MUTEX.lock().await;
    let temp_dir = tempfile::tempdir().unwrap();
    let (_main_bib, _cfg, _env_guard) = setup_test_config_and_bib(temp_dir.path(), THREE_ENTRY_BIB);

    let tex_file = temp_dir.path().join("paper.tex");
    std::fs::write(
        &tex_file,
        "\\documentclass{article}\\begin{document}\\cite{a}\\end{document}",
    )
    .unwrap();
    // Target already holds exactly the cited entry, in non-canonical formatting.
    let target = temp_dir.path().join("paper.bib");
    let unformatted = "@article{a,author={A},title={Alpha},year={2020}}\n";
    std::fs::write(&target, unformatted).unwrap();
    // A user file with the legacy backup name must never be clobbered.
    let user_bak = temp_dir.path().join("paper.bak");
    std::fs::write(&user_bak, "user data").unwrap();

    let prune = |target: Option<String>| {
        let tex = tex_file.to_string_lossy().to_string();
        async move { run_bibfile_extract(&tex, &[], target.as_deref(), true, true, false, true).await }
    };

    // No-op prune: nothing pruned, nothing added -> file untouched, no backup.
    prune(None).await.unwrap();
    assert_eq!(std::fs::read_to_string(&target).unwrap(), unformatted);
    assert!(!temp_dir.path().join("paper.bib.bak").exists());
    assert_eq!(std::fs::read_to_string(&user_bak).unwrap(), "user data");

    // Real prune: backup goes to paper.bib.bak and paper.bak is left alone.
    std::fs::write(&target, THREE_ENTRY_BIB).unwrap();
    prune(None).await.unwrap();
    let bak = temp_dir.path().join("paper.bib.bak");
    assert!(bak.exists());
    assert_eq!(std::fs::read_to_string(&bak).unwrap(), THREE_ENTRY_BIB);
    assert_eq!(std::fs::read_to_string(&user_bak).unwrap(), "user data");
    let db = crate::parser::load_bib_file(&target).unwrap();
    assert_eq!(db.len(), 1);
    assert!(db.get("a").is_some());
}

#[tokio::test]
async fn test_extract_embedded_fills_cited_keys_from_main_bib() {
    let _guard = TEST_MUTEX.lock().await;
    let temp_dir = tempfile::tempdir().unwrap();
    let main = "@string{DCG = {Discrete Comput. Geom.}}\n\
                @article{only-main, author = {A. Main}, title = {Main Only}, \
                journal = DCG, year = 2020}\n";
    let (_main_bib, _cfg, _env_guard) = setup_test_config_and_bib(temp_dir.path(), main);
    let _dblp_guard = crate::config::TestEnvGuard::set(
        "DIDER_DBLP_DB",
        temp_dir.path().join("nonexistent_dblp.db"),
    );
    let tex = temp_dir.path().join("paper.tex");
    std::fs::write(
        &tex,
        "\\cite{Tu,only-main}\n\\begin{thebibliography}{}\n\\bibitem{Tu}\nZ. Tuza,\n\
         Minimum number of elements representing a set system of given rank,\n\
         {\\it J. Combinat. Theory} Ser.~A 52 (1989), 84--89.\n\\end{thebibliography}\n",
    )
    .unwrap();
    let target = temp_dir.path().join("paper.bib");

    run_extract(
        tex.to_str().unwrap(),
        &[],
        Some(target.to_str().unwrap()),
        ExtractOptions {
            prune: false,
            no_compile: true,
            is_global: false,
            no_enrich: true,
            offline: true,
            no_ai: true,
        },
    )
    .await
    .unwrap();

    let db = crate::parser::load_bib_file(&target).unwrap();
    let tu = db.get("Tu").unwrap();
    assert_eq!(
        tu.fields.get("journal").map(String::as_str),
        Some("J. Combinat. Theory Ser.~A")
    );
    assert_eq!(tu.fields.get("volume").map(String::as_str), Some("52"));
    assert!(
        db.get("only-main").is_some(),
        "cited key missing from thebibliography"
    );
    assert!(db.macros.iter().any(|(name, _)| name == "DCG"));
}

#[tokio::test]
async fn test_prune_rolls_back_when_backup_cannot_be_written() {
    let _guard = TEST_MUTEX.lock().await;
    let temp_dir = tempfile::tempdir().unwrap();
    let (_main_bib, _cfg, _env_guard) = setup_test_config_and_bib(temp_dir.path(), THREE_ENTRY_BIB);

    let tex_file = temp_dir.path().join("paper.tex");
    std::fs::write(
        &tex_file,
        "\\documentclass{article}\\begin{document}\\cite{a}\\end{document}",
    )
    .unwrap();
    let target = temp_dir.path().join("paper.bib");
    std::fs::write(&target, THREE_ENTRY_BIB).unwrap();
    // A non-empty directory where the backup goes makes the backup fail.
    let bak_dir = temp_dir.path().join("paper.bib.bak");
    std::fs::create_dir(&bak_dir).unwrap();
    std::fs::write(bak_dir.join("keep"), "x").unwrap();

    let tex = tex_file.to_string_lossy().to_string();
    let res = run_bibfile_extract(&tex, &[], None, true, true, false, true).await;
    let err = res
        .expect_err("a failed backup must fail the run")
        .to_string();
    assert!(err.contains("restored to its previous state"), "{err}");
    // The pruned entries are not lost: the target is back to its original.
    assert_eq!(std::fs::read_to_string(&target).unwrap(), THREE_ENTRY_BIB);
    assert!(bak_dir.join("keep").exists());
}
