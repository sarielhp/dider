use super::*;

const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/test_fixtures/interchange");

fn fixture(name: &str) -> std::path::PathBuf {
    Path::new(FIXTURES).join(name)
}

#[test]
fn reads_publisher_fixtures_with_specs_keys() {
    let keys = |name: &str| -> Vec<String> {
        read_entries(&fixture(name))
            .unwrap()
            .into_iter()
            .map(|e| e.key)
            .collect()
    };
    assert_eq!(keys("acm.ris"), ["hk-sckmk-05", "dr-aiayn-20"]);
    assert_eq!(keys("springer.ris"), ["ahv-gac-05", "er-erg-60"]);
    assert_eq!(keys("elsevier.ris")[0], "vm-ckmkm-14");
    assert_eq!(keys("crossref.json").len(), 3);
}

#[test]
fn rejects_unknown_and_empty_inputs() {
    let dir = tempfile::tempdir().unwrap();
    let bib = dir.path().join("x.bib");
    std::fs::write(&bib, "@article{k, title = {T}}\n").unwrap();
    let err = read_entries(&bib).unwrap_err().to_string();
    assert!(err.contains("neither RIS"), "{err}");
    let empty = dir.path().join("empty.json");
    std::fs::write(&empty, "[]").unwrap();
    assert!(
        read_entries(&empty)
            .unwrap_err()
            .to_string()
            .contains("no records")
    );
    let broken = dir.path().join("broken.json");
    std::fs::write(&broken, "[{").unwrap();
    assert!(read_entries(&broken).is_err());
}

#[test]
fn plan_skips_duplicates_and_suffixes_key_collisions() {
    let existing = crate::parser::parse_bib(
        "@article{hk-sckmk-05, title = {Something Else Entirely}, year = 2005}\n\
         @article{old, title = {T}, doi = {10.1145/3386247}}\n",
    )
    .unwrap();
    let mut entries = read_entries(&fixture("acm.ris")).unwrap();
    entries.push(entries[0].clone());
    let plan = plan(entries, &existing, &ShortcutRegistry::default());
    assert_eq!(plan.added, ["hk-sckmk-05a"]);
    assert_eq!(
        plan.renamed,
        [("hk-sckmk-05".to_string(), "hk-sckmk-05a".to_string())]
    );
    assert_eq!(
        plan.skipped,
        [
            ("dr-aiayn-20".to_string(), "old".to_string()),
            ("hk-sckmk-05".to_string(), "hk-sckmk-05a".to_string()),
        ]
    );
    assert!(plan.formatted[0].starts_with("@inproceedings{hk-sckmk-05a,"));
}

#[tokio::test]
async fn import_appends_to_target_and_preserves_existing_content() {
    let dir = tempfile::tempdir().unwrap();
    let _mutex = crate::config::TEST_ENV_MUTEX.lock().await;
    let _env = crate::config::TestEnvGuard::set("DIDER_CONFIG_DIR", dir.path());
    let target = dir.path().join("refs.bib");
    let original = "@string{DCG = {Discrete Comput. Geom.}}\n\
        @string{DCG = {Discrete & Computational Geometry}}\n\
        @string{unused = {Unused}}\n\
        @preamble{\"\\newcommand{\\noopsort}[1]{}\"}\n\
        % keep this comment\n\
        @article{x-y-99, author = {X, Y}, title = {Y}, journal = DCG, year = 1999}\n";
    std::fs::write(&target, original).unwrap();
    let target_str = target.to_str().unwrap();

    let springer = fixture("springer.ris");
    run(springer.to_str().unwrap(), Some(target_str), true)
        .await
        .unwrap();
    let after = std::fs::read_to_string(&target).unwrap();
    assert!(
        after.starts_with(original),
        "existing text is kept verbatim"
    );
    assert!(after.contains("@incollection{ahv-gac-05,"));
    assert!(after.contains("@article{er-erg-60,"));
    let db = crate::parser::parse_bib(&after).unwrap();
    assert_eq!(db.len(), 3);
    assert_eq!(db.macros.len(), 3);
    assert_eq!(db.preambles.len(), 1);
    let bak = dir.path().join("refs.bib.bak");
    assert_eq!(std::fs::read_to_string(&bak).unwrap(), original);

    // A second import finds every record and leaves the file untouched.
    run(springer.to_str().unwrap(), Some(target_str), true)
        .await
        .unwrap();
    assert_eq!(std::fs::read_to_string(&target).unwrap(), after);
    assert_eq!(std::fs::read_to_string(&bak).unwrap(), original);
    assert!(!dir.path().join("refs.bib.lock").exists());
}

#[tokio::test]
async fn import_without_target_or_main_bib_prints_and_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let _mutex = crate::config::TEST_ENV_MUTEX.lock().await;
    let _env = crate::config::TestEnvGuard::set("DIDER_CONFIG_DIR", dir.path());
    assert!(
        crate::commands::add::append_target(None).is_empty(),
        "no main_bib may be configured here, or the test would append to it"
    );
    let csl = fixture("crossref.json");
    run(csl.to_str().unwrap(), None, true).await.unwrap();
    let written: Vec<_> = std::fs::read_dir(dir.path()).unwrap().collect();
    assert!(written.is_empty());
}

#[tokio::test]
async fn import_into_configured_main_bib() {
    let dir = tempfile::tempdir().unwrap();
    let main_bib = dir.path().join("main.bib");
    std::fs::write(
        dir.path().join("config.toml"),
        format!(
            "main_bib = \"{}\"\nauto_enrich = false\n",
            main_bib.display()
        ),
    )
    .unwrap();
    let _mutex = crate::config::TEST_ENV_MUTEX.lock().await;
    let _env = crate::config::TestEnvGuard::set("DIDER_CONFIG_DIR", dir.path());
    let csl = fixture("crossref.json");
    run(csl.to_str().unwrap(), None, false).await.unwrap();
    let db = crate::parser::load_bib_file(&main_bib).unwrap();
    assert_eq!(db.len(), 3);
    let thesis = db.iter().find(|e| e.entry_type == "mastersthesis").unwrap();
    assert_eq!(thesis.fields["school"], "Tel Aviv University");
}
