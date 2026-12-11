//! End-to-end `dider latex extract` regression tests (in-process, temp
//! dirs, offline): case-different and former-key citation resolution,
//! crossref/xdata closure, macro/preamble selection and ordering,
//! missing-key reporting, output stability, and scale. The underlying
//! fixes live in `models`, `formatter` and the parser engines; the
//! command layer's own tests cover the guards and embedded mode.

use crate::commands::extract::{LatexExtractOptions, run};
use crate::config::TEST_ENV_MUTEX;
use crate::parser::{BibParser, BiblatexAdapter, NomAdapter};
use std::path::PathBuf;
use std::time::{Duration, Instant};

struct ExtractCase {
    _env: crate::config::TestEnvGuard,
    _dir: tempfile::TempDir,
    out: PathBuf,
    content: String,
    ok: bool,
}

async fn run_extract_case(
    main_bib: &str,
    tex: &str,
    extra_files: &[(&str, &str)],
    existing_out: Option<&str>,
) -> ExtractCase {
    let dir = tempfile::tempdir().unwrap();
    let config_dir = dir.path().join("config");
    std::fs::create_dir_all(&config_dir).unwrap();
    let main_path = dir.path().join("main.bib");
    std::fs::write(&main_path, main_bib).unwrap();
    std::fs::write(
        config_dir.join("config.toml"),
        format!("main_bib = {:?}\n", main_path.to_string_lossy()),
    )
    .unwrap();
    for (name, body) in extra_files {
        let path = dir.path().join(name);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(&path, body).unwrap();
    }
    // A "shortcuts.bib" extra file is also configured as the shortcuts
    // bibliography, mirroring a user's setup.
    let shortcuts_path = dir.path().join("shortcuts.bib");
    if shortcuts_path.exists() {
        use std::io::Write as _;
        let mut config = std::fs::OpenOptions::new()
            .append(true)
            .open(config_dir.join("config.toml"))
            .unwrap();
        writeln!(
            config,
            "shortcuts_bib = {:?}",
            shortcuts_path.to_string_lossy()
        )
        .unwrap();
    }
    let tex_path = dir.path().join("paper.tex");
    std::fs::write(&tex_path, tex).unwrap();
    let out = dir.path().join("out.bib");
    if let Some(existing) = existing_out {
        std::fs::write(&out, existing).unwrap();
    }
    let env = crate::config::TestEnvGuard::set("DIDER_CONFIG_DIR", &config_dir);
    let result = run(
        tex_path.to_str().unwrap(),
        Some(out.to_string_lossy().to_string()),
        LatexExtractOptions {
            no_enrich: true,
            offline: true,
        },
    )
    .await;
    let content = std::fs::read_to_string(&out).unwrap_or_default();
    ExtractCase {
        _env: env,
        _dir: dir,
        out,
        content,
        ok: result.is_ok(),
    }
}

fn output_keys(content: &str) -> Vec<String> {
    NomAdapter::parse(content)
        .unwrap()
        .entries
        .iter()
        .map(|e| e.key.clone())
        .collect()
}

#[tokio::test]
async fn test_latex_extract_resolves_case_former_nocite_and_parents() {
    let _guard = TEST_ENV_MUTEX.lock().await;
    let main_bib = concat!(
        "@string{FWD = LATER # \"!\"}\n",
        "@string{LATER = {Late Journal}}\n",
        "@string{UNUSED = {Never Used}}\n",
        "@preamble{\"pre \" # FWD}\n",
        "% former-key: oldkey\n",
        "@inproceedings{NewKey, author={A}, title={Child Paper}, booktitle=FWD, \
         crossref={PARENT}, year={2020}}\n",
        "@proceedings{parent, title={Conf Proc}, editor={E}, year={2019}, xdata={DSET}}\n",
        "@xdata{dset, publisher={Pub}}\n",
        "@article{other, author={B}, title={Other}, journal={Journal}, year={2021}}\n",
    );
    // Both spellings of the renamed entry, a case-different \nocite, and
    // a case-different cite in an \input file.
    let case = run_extract_case(
        main_bib,
        "\\cite{oldkey,NEWKEY}\n\\input{chap}\n\\nocite{PaReNt}\n",
        &[("chap.tex", "\\cite{OTHER}\n")],
        None,
    )
    .await;

    assert!(case.ok);
    let mut keys = output_keys(&case.content);
    keys.sort();
    assert_eq!(
        keys,
        ["NewKey", "dset", "other", "parent"],
        "{}",
        case.content
    );
    // Citing both spellings yields the renamed entry exactly once, and
    // the output itself says it was renamed.
    assert_eq!(case.content.matches("@inproceedings{NewKey,").count(), 1);
    assert!(
        case.content.contains("% former-key: oldkey"),
        "{}",
        case.content
    );
    // Only the used macros, dependencies ordered before use, and the
    // preamble (kept, after the macros it uses) present.
    assert!(!case.content.contains("UNUSED"), "{}", case.content);
    let at = |needle: &str| case.content.find(needle).unwrap_or(usize::MAX);
    assert!(at("@string{LATER") < at("@string{FWD"), "{}", case.content);
    assert!(at("@string{FWD") < at("@preamble{"), "{}", case.content);
    assert!(at("@preamble{") < at("@inproceedings{"), "{}", case.content);
}

#[tokio::test]
async fn test_latex_extract_reports_missing_keys_and_still_extracts_found() {
    let _guard = TEST_ENV_MUTEX.lock().await;
    let case = run_extract_case(
        "@article{a, author={A}, title={T}, journal={Journal}, year={2020}}\n",
        "\\cite{a,absent}\n",
        &[],
        None,
    )
    .await;
    // Current documented shape: the missing key is reported (on stderr
    // by the command) and simply absent from the output; whether the
    // exit status should also fail is a separate design question below.
    assert!(case.ok);
    assert_eq!(output_keys(&case.content), ["a"]);
}

#[tokio::test]
async fn test_latex_extract_twice_is_stable_and_both_engines_parse_it() {
    let _guard = TEST_ENV_MUTEX.lock().await;
    let main_bib = concat!(
        "@string{FWD = LATER # \"!\"}\n",
        "@string{LATER = {Journal}}\n",
        "@inproceedings{child, author={A}, title={Child Paper}, booktitle=FWD, \
         crossref={parent}, year={2020}}\n",
        "@proceedings{parent, title={Conf Proc}, editor={E}, year={2019}}\n",
    );
    let mut case = run_extract_case(main_bib, "\\cite{CHILD}\n", &[], None).await;
    assert!(case.ok);
    let first = case.content.clone();

    // Extracting again (over its own output, backed up) is byte-stable.
    let tex_path = case.out.parent().unwrap().join("paper.tex");
    run(
        tex_path.to_str().unwrap(),
        Some(case.out.to_string_lossy().to_string()),
        LatexExtractOptions {
            no_enrich: true,
            offline: true,
        },
    )
    .await
    .unwrap();
    case.content = std::fs::read_to_string(&case.out).unwrap();
    assert_eq!(case.content, first);

    // Both parser engines read it to the same entries/macros, it lints
    // without errors, and reformatting the parsed form is a no-op.
    let nom = NomAdapter::parse(&first).unwrap();
    let biblatex = BiblatexAdapter::parse(&first).unwrap();
    let nom_keys: Vec<&str> = nom.entries.iter().map(|e| e.key.as_str()).collect();
    let biblatex_keys: Vec<&str> = biblatex.entries.iter().map(|e| e.key.as_str()).collect();
    assert_eq!(nom_keys, ["child", "parent"]);
    assert_eq!(biblatex_keys, nom_keys);
    assert_eq!(nom.macros, biblatex.macros);
    assert_eq!(nom.macros.len(), 2);
    let lint = crate::linter::Linter::lint(&nom, None);
    assert!(lint.errors.is_empty(), "{:?}\n{first}", lint.errors);
    assert_eq!(crate::formatter::format_bibliography(&nom), first);
}

#[tokio::test]
async fn test_latex_extract_includes_shortcut_macro_definitions() {
    let _guard = TEST_ENV_MUTEX.lock().await;
    // Neither macro is defined in the main bibliography: one entry names
    // the venue in full (the formatter writes it as the shortcut macro),
    // the other references a shortcut macro that itself uses another.
    let case = run_extract_case(
        "@article{a, author={A}, title={T}, journal={Discrete Comput. Geom.}, year={2020}}\n\
         @article{b, author={B}, title={U}, journal=DCG, year={2021}}\n",
        "\\cite{a,b}\n",
        &[(
            "shortcuts.bib",
            "@string{DCGBASE = {Discrete Comput. Geom.}}\n\
             @string{DCG = DCGBASE # \" (extended)\"}\n",
        )],
        None,
    )
    .await;

    assert!(case.ok);
    assert!(case.content.contains("@string{DCGBASE"), "{}", case.content);
    assert!(case.content.contains("@string{DCG"), "{}", case.content);
    let at = |needle: &str| case.content.find(needle).unwrap_or(usize::MAX);
    assert!(
        at("@string{DCGBASE =") < at("@string{DCG ="),
        "{}",
        case.content
    );
    assert!(at("@string{DCG =") < at("@article{a,"), "{}", case.content);
}

#[tokio::test]
async fn test_latex_extract_large_bibliography() {
    let _guard = TEST_ENV_MUTEX.lock().await;
    let mut main_bib = String::new();
    for i in 0..20_000 {
        main_bib.push_str(&format!(
            "@article{{k{i}, author={{A{i}}}, title={{Title {i}}}, journal={{Journal}}, year={{2020}}}}\n"
        ));
    }
    let cited: Vec<String> = (0..2_000).map(|i| format!("k{i}")).collect();
    let tex = format!("\\cite{{{}}}\n", cited.join(","));

    let started = Instant::now();
    let case = run_extract_case(&main_bib, &tex, &[], None).await;
    let elapsed = started.elapsed();

    assert!(case.ok);
    let mut keys = output_keys(&case.content);
    assert_eq!(keys.len(), 2_000);
    keys.sort();
    assert_eq!(keys[0], "k0");
    assert_eq!(keys[1_999], "k999");
    assert!(
        elapsed < Duration::from_secs(30),
        "extracting 2,000 of 20,000 entries took {elapsed:?}"
    );
}

#[tokio::test]
#[ignore = "design question: `dider latex extract -H` says entries come from the configured main_bib \
only, but intuition (and `latex check`/`preflight`) suggests the .bib files the document declares \
in \\bibliography/\\addbibresource should also be searched; decide whether extract should union them"]
async fn design_question_latex_extract_uses_declared_bibliography_files() {
    let _guard = TEST_ENV_MUTEX.lock().await;
    let case = run_extract_case(
        "@article{inmain, author={A}, title={T}, journal={Journal}, year={2020}}\n",
        "\\cite{inmain,inrefs,inother}\n\\bibliography{refs, other}\n",
        &[
            (
                "refs.bib",
                "@article{inrefs, author={B}, title={R}, journal={Journal}, year={2020}}\n",
            ),
            (
                "other.bib",
                "@article{inother, author={C}, title={O}, journal={Journal}, year={2020}}\n",
            ),
        ],
        None,
    )
    .await;
    let mut keys = output_keys(&case.content);
    keys.sort();
    assert_eq!(keys, ["inmain", "inother", "inrefs"]);
}

#[tokio::test]
#[ignore = "design question: `dider latex extract -H` does not document an exit status for missing \
cited keys (missing keys are warned about on stderr and the run succeeds, exit 0); decide whether \
missing keys should fail the command as `latex check` does, after writing the partial output"]
async fn design_question_latex_extract_fails_on_missing_keys() {
    let _guard = TEST_ENV_MUTEX.lock().await;
    let case = run_extract_case(
        "@article{a, author={A}, title={T}, journal={Journal}, year={2020}}\n",
        "\\cite{a,absent}\n",
        &[],
        None,
    )
    .await;
    assert!(!case.ok, "a missing cited key should fail the run");
    assert_eq!(output_keys(&case.content), ["a"]);
}

#[tokio::test]
#[ignore = "design question: `dider latex extract -H` documents that an existing output file is \
backed up to '<output>.bak' and overwritten, unlike `bibfile extract`'s update mode which keeps \
existing target entries; decide whether latex extract should merge into an existing output \
(keeping manual edits in the file itself) instead of replacing it"]
async fn design_question_latex_extract_into_existing_output_keeps_manual_entries() {
    let _guard = TEST_ENV_MUTEX.lock().await;
    let manual = "@misc{manual, author={Me}, title={My manual edit}, year={2024}}\n";
    let case = run_extract_case(
        "@article{a, author={A}, title={T}, journal={Journal}, year={2020}}\n",
        "\\cite{a}\n",
        &[],
        Some(manual),
    )
    .await;
    assert!(case.ok);
    assert!(
        case.content.contains("My manual edit"),
        "manual entry kept in the output itself:\n{}",
        case.content
    );
}
