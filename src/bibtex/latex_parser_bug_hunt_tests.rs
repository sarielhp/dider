use super::*;

fn write_file(dir: &Path, name: &str, content: &str) -> PathBuf {
    let path = dir.join(name);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(&path, content).unwrap();
    path
}

fn write_bytes(dir: &Path, name: &str, content: &[u8]) -> PathBuf {
    let path = dir.join(name);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(&path, content).unwrap();
    path
}

#[test]
fn test_double_backslash_does_not_start_cite_input_or_bibliography() {
    let dir = tempfile::tempdir().unwrap();
    write_file(dir.path(), "fakeinc.tex", r"\cite{fakeinc_key}");
    write_file(dir.path(), "realinc.tex", r"\cite{realinc_key}");
    write_file(dir.path(), "fakebib.bib", "@misc{fake, title={F}}\n");
    write_file(dir.path(), "realbib.bib", "@misc{real, title={R}}\n");
    let main = write_file(
        dir.path(),
        "main.tex",
        r"\\cite{fake_cite}
\\\% \cite{real_after_escaped_percent}
\\% \cite{commented_after_newline}
\\\cite{real_after_newline_cmd}
\\ \cite{after_newline_space}
\\input{fakeinc}
\\\input{realinc}
\\bibliography{fakebib}
\\\bibliography{realbib}
\cite{plain_real}
",
    );
    let keys = LatexParser::extract_keys(&main).unwrap();
    assert_eq!(
        keys,
        vec![
            "after_newline_space",
            "plain_real",
            "real_after_escaped_percent",
            "real_after_newline_cmd",
            "realinc_key"
        ]
    );
    let bibs = LatexParser::extract_bib_files(&main).unwrap();
    assert_eq!(
        bibs,
        vec![dir.path().join("realbib.bib").canonicalize().unwrap()]
    );
}

#[test]
fn test_verbatim_lstlisting_minted_comment_and_inline_verb_are_literal() {
    let dir = tempfile::tempdir().unwrap();
    write_file(dir.path(), "fakeinc.tex", r"\cite{fake_input_key}");
    write_file(dir.path(), "fakebib.bib", "@misc{fake, title={F}}\n");
    let main = write_file(
        dir.path(),
        "main.tex",
        r"\cite{before}
\begin{verbatim}
\cite{fake_verbatim}
\input{fakeinc}
\bibliography{fakebib}
% \cite{fake_verbatim_comment}
\end{verbatim} trailing % \cite{fake_trailing}
\begin{Verbatim}[frame=single]
\cite{fake_big_verbatim}
\end{Verbatim}
\begin{lstlisting}[language=Python,caption={\cite{fake_caption}}]
\cite{fake_lstlisting}
\end{lstlisting}
\begin{minted}[linenos]{python}
\cite{fake_minted}
\end{minted}
\begin{comment}
\cite{fake_comment_env}
\end{comment}
\verb|\cite{fake_inline}| \cite{after_verb}
\verb|100%|\cite{after_verb_percent}
\lstinline|\cite{fake_lstinline}| \cite{after_lstinline}
\cite{after}
",
    );
    let keys = LatexParser::extract_keys(&main).unwrap();
    assert_eq!(
        keys,
        vec![
            "after",
            "after_lstinline",
            "after_verb",
            "after_verb_percent",
            "before"
        ]
    );
    assert!(LatexParser::extract_bib_files(&main).unwrap().is_empty());
    assert_eq!(
        LatexParser::extract_document_files(&main).unwrap(),
        vec![main.canonicalize().unwrap()]
    );
}

#[test]
fn test_commented_verbatim_begin_and_unterminated_verbatim() {
    let dir = tempfile::tempdir().unwrap();
    let commented = write_file(
        dir.path(),
        "a.tex",
        "% \\begin{verbatim}\n\\cite{real_after_commented_begin}\n% \\begin{lstlisting}\n\\cite{real_after_commented_lst}\n",
    );
    assert_eq!(
        LatexParser::extract_keys(&commented).unwrap(),
        vec!["real_after_commented_begin", "real_after_commented_lst"]
    );
    let unterminated = write_file(
        dir.path(),
        "b.tex",
        "\\cite{before_unterminated}\n\\begin{verbatim}\n\\cite{fake_unterminated}\n",
    );
    assert_eq!(
        LatexParser::extract_keys(&unterminated).unwrap(),
        vec!["before_unterminated"]
    );
}

#[test]
fn test_setcitestyle_is_not_a_citation() {
    let dir = tempfile::tempdir().unwrap();
    let main = write_file(
        dir.path(),
        "main.tex",
        "\\setcitestyle{round,comma}\n\\setcitestyle{authoryear,square}\n\\citestyle{plain}\n\\cite{real}\n",
    );
    assert_eq!(LatexParser::extract_keys(&main).unwrap(), vec!["real"]);
}

#[test]
fn test_capitalized_multicite_commands_consume_every_group() {
    for cmd in [
        "Supercites",
        "Footcites",
        "Footcitetexts",
        "Fullcites",
        "Footfullcites",
        "Supercites*",
    ] {
        assert!(is_multicite_command(cmd), "{cmd}");
    }
    assert!(is_non_citation_command("setcitestyle*"));
    let dir = tempfile::tempdir().unwrap();
    let main = write_file(
        dir.path(),
        "main.tex",
        r"\Supercites{s1}{s2} \Footcites{f1}{f2} \Fullcites{u1}{u2} \Footfullcites{ff_one}{ff_two} \Footcitetexts{ft1}{ft2} \cite{single}{not_a_key}",
    );
    assert_eq!(
        LatexParser::extract_keys(&main).unwrap(),
        vec![
            "f1", "f2", "ff_one", "ff_two", "ft1", "ft2", "s1", "s2", "single", "u1", "u2"
        ]
    );
}

#[test]
fn test_subfile_is_followed_like_input() {
    let dir = tempfile::tempdir().unwrap();
    write_file(dir.path(), "chapters/deep.tex", r"\cite{deep_key}");
    write_file(
        dir.path(),
        "chapters/intro.tex",
        "\\cite{sub_key}\\input{deep}",
    );
    let main = write_file(
        dir.path(),
        "main.tex",
        "\\subfile{chapters/intro}\n\\cite{root}\n",
    );
    assert_eq!(
        LatexParser::extract_keys(&main).unwrap(),
        vec!["deep_key", "root", "sub_key"]
    );
    let docs = LatexParser::extract_document_files(&main).unwrap();
    assert_eq!(docs.len(), 3);
    assert!(
        docs.contains(
            &dir.path()
                .join("chapters/intro.tex")
                .canonicalize()
                .unwrap()
        )
    );
}

#[test]
fn test_unicode_duplicate_case_and_punctuation_keys_and_empty_groups() {
    let dir = tempfile::tempdir().unwrap();
    let main = write_file(
        dir.path(),
        "main.tex",
        "\\cite{caf\u{e9}2020, Key, key, Key, doe:2020_x-y.z, a/b, a=b}\n\\cite{}\n\\cite{ , }\n\\nocite{}\n",
    );
    assert_eq!(
        LatexParser::extract_keys(&main).unwrap(),
        vec![
            "Key",
            "a/b",
            "a=b",
            "caf\u{e9}2020",
            "doe:2020_x-y.z",
            "key"
        ]
    );
}

#[test]
fn test_cite_star_also_cites_all_like_nocite_star() {
    let dir = tempfile::tempdir().unwrap();
    let main = write_file(dir.path(), "main.tex", "\\cite{*}\n");
    let cited = LatexParser::extract_citations(&main).unwrap();
    assert!(cited.all);
    assert!(cited.keys.is_empty());
}

#[test]
fn test_multiline_citation_arguments_and_citefield_second_group() {
    let dir = tempfile::tempdir().unwrap();
    let main = write_file(
        dir.path(),
        "main.tex",
        "\\cite\n  [see]\n  [chap.~3]\n  {multi_a}\n\\citet[see][p. 3]{multi_b}\n\\parencite[p.~3]{multi_c, multi_d}\n\\citep*{multi_e}\n\\autocite{multi_f}\n\\textcite{multi_g}\n\\citeauthor{multi_h}\n\\citeyear{multi_i}\n\\citefield{multi_j}{author}\n\\citefield[pre][post]{multi_k}{year}\n",
    );
    assert_eq!(
        LatexParser::extract_keys(&main).unwrap(),
        vec![
            "multi_a", "multi_b", "multi_c", "multi_d", "multi_e", "multi_f", "multi_g", "multi_h",
            "multi_i", "multi_j", "multi_k"
        ]
    );
}

#[test]
fn test_crlf_line_endings_everywhere() {
    let dir = tempfile::tempdir().unwrap();
    write_bytes(dir.path(), "sub.tex", b"\\cite{crlf_sub}\r\n");
    write_file(dir.path(), "refs.bib", "@misc{r, title={R}}\n");
    write_file(dir.path(), "other.bib", "@misc{o, title={O}}\n");
    let main = write_bytes(
        dir.path(),
        "main.tex",
        b"\\cite{crlf_a}\r\n\\input{sub}\r\n\\bibliography{refs, % comment\r\n\tother}\r\n",
    );
    assert_eq!(
        LatexParser::extract_keys(&main).unwrap(),
        vec!["crlf_a", "crlf_sub"]
    );
    assert_eq!(
        LatexParser::extract_bib_files(&main).unwrap(),
        vec![
            dir.path().join("refs.bib").canonicalize().unwrap(),
            dir.path().join("other.bib").canonicalize().unwrap()
        ]
    );
}

#[test]
fn test_input_without_extension_with_spaces_missing_and_directory() {
    let dir = tempfile::tempdir().unwrap();
    write_file(dir.path(), "fragment", r"\cite{frag_key}");
    write_file(dir.path(), "my chapter.tex", r"\cite{space_key}");
    std::fs::create_dir_all(dir.path().join("somedir.tex")).unwrap();
    let main = write_file(
        dir.path(),
        "main.tex",
        "\\input{fragment}\n\\input{my chapter}\n\\input{somedir}\n\\input{missing}\n\\input{missing.tex}\n\\cite{root}\n",
    );
    assert_eq!(
        LatexParser::extract_keys(&main).unwrap(),
        vec!["frag_key", "root", "space_key"]
    );
}

#[test]
fn test_diamond_and_self_input_inclusion_terminates_and_dedups_docs() {
    let dir = tempfile::tempdir().unwrap();
    write_file(dir.path(), "shared.tex", r"\cite{shared_key}");
    write_file(
        dir.path(),
        "a.tex",
        "\\cite{a_key}\\input{shared}\\input{main}",
    );
    write_file(
        dir.path(),
        "b.tex",
        "\\cite{b_key}\\input{shared}\\input{a}",
    );
    let main = write_file(
        dir.path(),
        "main.tex",
        "\\cite{root}\\input{a}\\input{b}\\input{main}",
    );
    assert_eq!(
        LatexParser::extract_keys(&main).unwrap(),
        vec!["a_key", "b_key", "root", "shared_key"]
    );
    assert_eq!(LatexParser::extract_document_files(&main).unwrap().len(), 4);
}

#[test]
fn test_bibliography_multiple_space_separated_args_duplicates_and_include_resolution() {
    let dir = tempfile::tempdir().unwrap();
    for name in ["a.bib", "b.bib", "c.bib", "chapters/local.bib"] {
        write_file(dir.path(), name, "@misc{x, title={X}}\n");
    }
    write_file(
        dir.path(),
        "chapters/intro.tex",
        "\\cite{intro_key}\\bibliography{local}",
    );
    let main = write_file(
        dir.path(),
        "main.tex",
        "\\input{chapters/intro}\n\\bibliography{ a ,, ./a.bib , b ,}\n\\addbibresource[labelprefix=X]{c.bib}\n\\addbibresource{c}\n",
    );
    assert_eq!(
        LatexParser::extract_bib_files(&main).unwrap(),
        vec![
            dir.path().join("a.bib").canonicalize().unwrap(),
            dir.path().join("b.bib").canonicalize().unwrap(),
            dir.path().join("c.bib").canonicalize().unwrap(),
            dir.path()
                .join("chapters/local.bib")
                .canonicalize()
                .unwrap(),
        ]
    );
}

#[cfg(unix)]
#[test]
fn test_symlink_inputs_inside_root_followed_outside_rejected_and_cycle_terminates() {
    let dir = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let secret = write_file(outside.path(), "secret.tex", r"\cite{leaked_key}");
    let real = write_file(dir.path(), "real.tex", r"\cite{inside_key}");
    std::os::unix::fs::symlink(&real, dir.path().join("link.tex")).unwrap();
    std::os::unix::fs::symlink(&secret, dir.path().join("escape.tex")).unwrap();
    let main = write_file(
        dir.path(),
        "main.tex",
        "\\cite{root_key}\\input{link}\\input{escape}\\input{cycle}",
    );
    std::os::unix::fs::symlink(&main, dir.path().join("cycle.tex")).unwrap();
    assert_eq!(
        LatexParser::extract_keys(&main).unwrap(),
        vec!["inside_key", "root_key"]
    );
}

#[cfg(unix)]
#[test]
fn test_read_only_tex_is_extracted_without_modification() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let main = write_file(dir.path(), "main.tex", "\\cite{readonly_key}\n");
    std::fs::set_permissions(&main, std::fs::Permissions::from_mode(0o444)).unwrap();
    let keys = LatexParser::extract_keys(&main).unwrap();
    std::fs::set_permissions(&main, std::fs::Permissions::from_mode(0o644)).unwrap();
    assert_eq!(keys, vec!["readonly_key"]);
    assert_eq!(
        std::fs::read_to_string(&main).unwrap(),
        "\\cite{readonly_key}\n"
    );
}

#[test]
fn test_latin1_invalid_utf8_tex_still_extracts_ascii_commands() {
    let dir = tempfile::tempdir().unwrap();
    write_bytes(dir.path(), "refs.bib", b"@misc{r, title={R}}\n");
    write_bytes(dir.path(), "local.bib", b"@misc{l, title={L}}\n");
    write_bytes(
        dir.path(),
        "sub.tex",
        b"\xe9t\xe9 \\cite{sub_key}\n\\bibliography{local}\n",
    );
    let main = write_bytes(
        dir.path(),
        "main.tex",
        b"Caf\xe9 \\cite{latin1_key} % caf\xe9\n\\input{sub}\n\\bibliography{refs}\n",
    );
    assert_eq!(
        LatexParser::extract_keys(&main).unwrap(),
        vec!["latin1_key", "sub_key"]
    );
    assert_eq!(
        LatexParser::extract_bib_files(&main).unwrap(),
        vec![
            dir.path().join("refs.bib").canonicalize().unwrap(),
            dir.path().join("local.bib").canonicalize().unwrap()
        ]
    );
}

#[test]
fn test_deep_chain_document_and_bib_extraction_error_like_citation_extraction() {
    let dir = tempfile::tempdir().unwrap();
    for i in 0..35 {
        write_file(
            dir.path(),
            &format!("c{i}.tex"),
            &format!("\\input{{c{}.tex}}\n", i + 1),
        );
    }
    write_file(
        dir.path(),
        "c35.tex",
        "\\cite{deep_key}\n\\bibliography{refs}\n",
    );
    write_file(dir.path(), "refs.bib", "@misc{r, title={R}}\n");
    let root = dir.path().join("c0.tex");
    for result in [
        LatexParser::extract_document_files(&root).map(|_| ()),
        LatexParser::extract_bib_files(&root).map(|_| ()),
    ] {
        assert!(result.is_err(), "deep chain should fail");
        assert!(
            result
                .unwrap_err()
                .to_string()
                .contains("nesting exceeds 32 levels"),
            "error should report nesting limit"
        );
    }
}

#[test]
fn test_very_long_key_and_long_non_citation_command() {
    let dir = tempfile::tempdir().unwrap();
    let long_key = "k".repeat(10_000);
    let mut content = format!(r"\cite{{{long_key}}}");
    content.push('\\');
    content.push_str(&"a".repeat(10_000));
    content.push_str("{not_a_key} \\cite{short}");
    let main = write_file(dir.path(), "main.tex", &content);
    assert_eq!(
        LatexParser::extract_keys(&main).unwrap(),
        vec![long_key, "short".to_string()]
    );
}

#[test]
fn test_empty_and_comment_only_files_have_no_keys_or_bibs() {
    let dir = tempfile::tempdir().unwrap();
    let empty = write_file(dir.path(), "empty.tex", "");
    let cited = LatexParser::extract_citations(&empty).unwrap();
    assert!(cited.keys.is_empty());
    assert!(!cited.all);
    assert_eq!(
        LatexParser::extract_document_files(&empty).unwrap(),
        vec![empty.canonicalize().unwrap()]
    );
    assert!(LatexParser::extract_bib_files(&empty).unwrap().is_empty());

    let comments = write_file(
        dir.path(),
        "comments.tex",
        "% \\cite{ghost}\n% \\input{nowhere}\n% \\bibliography{ghostbib}\n",
    );
    assert!(LatexParser::extract_keys(&comments).unwrap().is_empty());
    assert!(
        LatexParser::extract_bib_files(&comments)
            .unwrap()
            .is_empty()
    );
}

#[test]
#[ignore = "design question: should \\includeonly exclude other \\include files from source extraction, or are all chapters always gathered?"]
fn test_design_includeonly_excluded_include_is_not_followed() {
    let dir = tempfile::tempdir().unwrap();
    write_file(dir.path(), "chap1.tex", r"\cite{chap1_key}");
    write_file(dir.path(), "chap2.tex", r"\cite{chap2_key}");
    let main = write_file(
        dir.path(),
        "main.tex",
        "\\includeonly{chap1}\n\\include{chap1}\n\\include{chap2}\n",
    );
    assert_eq!(LatexParser::extract_keys(&main).unwrap(), vec!["chap1_key"]);
}

#[test]
#[ignore = "design question: absolute \\input/\\bibliography paths inside the root are rejected for security; should they be allowed when they stay inside the document tree?"]
fn test_design_absolute_input_inside_root_is_followed() {
    let dir = tempfile::tempdir().unwrap();
    let inside = write_file(dir.path(), "sub/inside.tex", r"\cite{abs_key}");
    let abs = inside.to_string_lossy();
    let main = write_file(dir.path(), "main.tex", &format!("\\input{{{abs}}}\n"));
    assert_eq!(LatexParser::extract_keys(&main).unwrap(), vec!["abs_key"]);
}

#[test]
#[ignore = "design question: balanced nested brackets inside citation optional arguments need a hand-written argument parser (also used by fix-keys-one), not the current single regex"]
fn test_design_cite_optional_argument_with_nested_brackets() {
    let dir = tempfile::tempdir().unwrap();
    let main = write_file(dir.path(), "main.tex", "\\citep[see [p. 3]]{nested_key}\n");
    assert_eq!(
        LatexParser::extract_keys(&main).unwrap(),
        vec!["nested_key"]
    );
}

#[test]
#[ignore = "design question: two-argument \\import/\\subimport/\\inputfrom inclusion forms are not followed; only one-argument \\input/\\include/\\subfile are"]
fn test_design_import_two_argument_inclusion() {
    let dir = tempfile::tempdir().unwrap();
    write_file(dir.path(), "chapters/intro.tex", r"\cite{import_key}");
    write_file(dir.path(), "chapters/sub.tex", r"\cite{subimport_key}");
    let main = write_file(
        dir.path(),
        "main.tex",
        "\\import{chapters}{intro}\n\\subimport{chapters}{sub}\n",
    );
    assert_eq!(
        LatexParser::extract_keys(&main).unwrap(),
        vec!["import_key", "subimport_key"]
    );
}

#[test]
#[ignore = "design question: TeX \\iffalse...\\fi conditional branches are not evaluated; dead-branch citations are currently counted"]
fn test_design_iffalse_branch_citations_are_ignored() {
    let dir = tempfile::tempdir().unwrap();
    let main = write_file(
        dir.path(),
        "main.tex",
        "\\iffalse\n\\cite{dead_key}\n\\fi\n\\cite{live_key}\n",
    );
    assert_eq!(LatexParser::extract_keys(&main).unwrap(), vec!["live_key"]);
}
