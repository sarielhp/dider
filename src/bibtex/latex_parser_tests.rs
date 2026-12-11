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
    let content = r"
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
    ";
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

#[test]
fn test_providecommand_macro_parameters_are_not_citation_keys() {
    let dir = tempfile::tempdir().unwrap();
    let main = dir.path().join("main.tex");
    std::fs::write(
        &main,
        "\\providecommand{\\citeY}[2]{\\cite[#1]{#2}}\n\
         \\providecommand{\\tciteY}[2]{\\tcite[#1]{#2}}\n\
         \\cite{realkey}\n",
    )
    .unwrap();
    assert_eq!(LatexParser::extract_keys(&main).unwrap(), vec!["realkey"]);
}

#[test]
fn test_def_macro_parameter_is_not_a_citation_key() {
    let dir = tempfile::tempdir().unwrap();
    let main = dir.path().join("main.tex");
    std::fs::write(
        &main,
        "\\def\\x#1{\\cite{#1}}\n\\def\\y#1#2{\\cite[#1]{#2}}\n\\cite{realkey}\n",
    )
    .unwrap();
    assert_eq!(LatexParser::extract_keys(&main).unwrap(), vec!["realkey"]);
}

#[test]
fn test_other_definition_commands_ignore_macro_parameters() {
    let dir = tempfile::tempdir().unwrap();
    let main = dir.path().join("main.tex");
    std::fs::write(
        &main,
        "\\renewcommand{\\citeY}[2]{\\cite[#1]{#2}}\n\
         \\DeclareRobustCommand{\\citeY}[2]{\\cite[#1]{#2}}\n\
         \\newcommand{\\citeY}[2]{\\cite[#1]{#2}}\n\
         \\newcommand*{\\citeZ}[1]{\\cite{#1}}\n\
         \\gdef\\y#1{\\cite{#1}}\n\
         \\edef\\z{\\cite{#1}}\n\
         \\newenvironment{citeenv}[1]{\\cite{#1}}{}\n\
         \\newcommand{\\outer}[1]{\\newcommand{\\inner}[1]{\\cite{##1}}}\n\
         \\newcommand{\\foo}[1]{\\cite{pre#1}}\n\
         \\cite{realkey}\n",
    )
    .unwrap();
    assert_eq!(LatexParser::extract_keys(&main).unwrap(), vec!["realkey"]);
}

#[test]
fn test_literal_citations_in_macro_bodies_are_kept() {
    let dir = tempfile::tempdir().unwrap();
    let main = dir.path().join("main.tex");
    std::fs::write(
        &main,
        "\\providecommand{\\citeY}[2]{\\cite[#1]{#2}}\n\
         \\newcommand{\\me}{\\cite{h-gaa-11}}\n\
         \\newcommand{\\foo}[1]{\\cite{literal_key}}\n\
         \\citeY{wrapperkey}\n\
         \\cite{realkey}\n",
    )
    .unwrap();
    assert_eq!(
        LatexParser::extract_keys(&main).unwrap(),
        vec!["h-gaa-11", "literal_key", "realkey", "wrapperkey"]
    );
}

#[test]
fn test_unbraced_definition_name_is_not_a_citation() {
    // Root cause of the bare `1` key: the defined name `\citeY` matches the
    // citation regex, its `[2]` argument count was consumed as a citation
    // optional argument, and the body `{1}` was misread as the key list
    // (likewise `{\cite[#1]{#2}}` yielded the composite `\cite[#1]{#2`).
    let dir = tempfile::tempdir().unwrap();
    let main = dir.path().join("main.tex");
    std::fs::write(
        &main,
        "\\newcommand\\citeY[2]{1}\n\
         \\newcommand\\citeY[2]{\\cite[#1]{#2}}\n\
         \\newcommand*\\tciteY[2]{\\tcite[#1]{#2}}\n\
         \\cite{realkey}\n",
    )
    .unwrap();
    assert_eq!(LatexParser::extract_keys(&main).unwrap(), vec!["realkey"]);
}
