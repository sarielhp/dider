use super::*;

#[tokio::test]
async fn test_enrich_metadata_missing_file_is_error() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let err = run_metadata_pipeline(MetadataPipelineArgs {
        file: "/nonexistent/nope.bib",
        destination: OutputMode::Stdout,
        no_backup: false,
        threads: 1,
        sources: None,
        overwrite: false,
        min_score: 0.82,
        tiers: None,
        force_enrich: false,
    })
    .await
    .unwrap_err()
    .to_string();
    assert!(
        err.contains("file not found: /nonexistent/nope.bib"),
        "{err}"
    );
}

#[tokio::test]
async fn test_build_companion_entry_synthetic_fallback() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let cand = crate::resolvers::Candidate {
        source: "crossref".to_string(),
        title: Some("Synthetic Companion".to_string()),
        authors: vec!["Jane Doe".to_string()],
        year: Some("2024".to_string()),
        ..Default::default()
    };

    let entry = build_companion_entry(cand, "doe2024companion")
        .await
        .unwrap();
    assert_eq!(entry.key, "doe2024companion");
    assert_eq!(
        entry.fields.get("title").map(|s| s.as_str()),
        Some("Synthetic Companion")
    );
    assert_eq!(
        entry.fields.get("author").map(|s| s.as_str()),
        Some("Jane Doe")
    );
}

#[tokio::test]
async fn test_build_companion_entry_fallback_on_unresolvable_url() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let cand = crate::resolvers::Candidate {
        source: "dblp".to_string(),
        title: Some("DBLP Fallback".to_string()),
        authors: vec!["John Smith".to_string()],
        url: Some("https://dblp.org/rec/journals/doesnotexist/12345".to_string()),
        ..Default::default()
    };

    // When external URL resolution fails or returns empty, falls back to synthesis gracefully
    let entry = build_companion_entry(cand, "smith2024").await.unwrap();
    assert_eq!(entry.key, "smith2024");
    assert_eq!(
        entry.fields.get("title").map(|s| s.as_str()),
        Some("DBLP Fallback")
    );
}

#[test]
fn test_enrich_metadata_and_versions_cli_in_place_conflicts() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    use clap::Parser;

    #[derive(Parser, Debug)]
    struct Wrapper {
        #[command(subcommand)]
        action: EnrichAction,
    }

    // Metadata conflicts
    let res_io = Wrapper::try_parse_from(["test", "metadata", "a.bib", "-i", "-o", "b.bib"]);
    assert!(res_io.is_err(), "metadata '-i' and '-o' should conflict");

    let res_ic = Wrapper::try_parse_from(["test", "metadata", "a.bib", "-i", "-c"]);
    assert!(res_ic.is_err(), "metadata '-i' and '-c' should conflict");

    // Versions conflicts
    let res_vio = Wrapper::try_parse_from(["test", "versions", "a.bib", "-i", "-o", "b.bib"]);
    assert!(res_vio.is_err(), "versions '-i' and '-o' should conflict");

    let res_vic = Wrapper::try_parse_from(["test", "versions", "a.bib", "-i", "-c"]);
    assert!(res_vic.is_err(), "versions '-i' and '-c' should conflict");

    // Dry run never writes anywhere, so -c and -o conflict too.
    assert!(
        Wrapper::try_parse_from(["test", "metadata", "a.bib", "-c", "-o", "x.bib"]).is_err(),
        "metadata '-c' and '-o' should conflict"
    );
    assert!(
        Wrapper::try_parse_from(["test", "versions", "a.bib", "-c", "-o", "x.bib"]).is_err(),
        "versions '-c' and '-o' should conflict"
    );
    assert!(Wrapper::try_parse_from(["test", "metadata", "a.bib", "-c"]).is_ok());
}

#[test]
fn test_output_mode_from_flags_prefers_dry_run() {
    assert_eq!(
        OutputMode::from_flags(true, false, Some("o.bib".into())),
        OutputMode::DryRun
    );
    assert_eq!(
        OutputMode::from_flags(false, true, None),
        OutputMode::InPlace
    );
    assert_eq!(
        OutputMode::from_flags(false, false, Some("o.bib".into())),
        OutputMode::File("o.bib".into())
    );
    assert_eq!(
        OutputMode::from_flags(false, false, None),
        OutputMode::Stdout
    );
}

#[test]
fn test_parse_tiers_trims_tokens_and_rejects_unknown() {
    let t = parse_tiers("1, 3").unwrap();
    assert!(t.contains(&1) && t.contains(&3) && !t.contains(&2));
    let only3 = parse_tiers("3").unwrap();
    assert!(
        !only3.contains(&1),
        "tier 1 must be excluded when not listed"
    );
    assert!(only3.contains(&3));
    assert!(parse_tiers("x").is_err());
    assert!(parse_tiers("1,4").is_err());
    assert!(parse_tiers("").is_err());
    assert_eq!(parse_tiers("1,2,3").unwrap().len(), 3);
}

#[tokio::test]
async fn test_metadata_dry_run_creates_no_files() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let temp = tempfile::tempdir().unwrap();
    let bib_path = temp.path().join("stamped.bib");
    let content = "@article{stamped,\n  title = {Already Stamped},\n  dider_en = {2026-01-01}\n}\n";
    std::fs::write(&bib_path, content).unwrap();

    run_metadata_pipeline(MetadataPipelineArgs {
        file: bib_path.to_str().unwrap(),
        destination: OutputMode::DryRun,
        no_backup: false,
        threads: 1,
        sources: Some("dblp".to_string()),
        overwrite: false,
        min_score: 0.82,
        tiers: Some("1".to_string()),
        force_enrich: false,
    })
    .await
    .unwrap();

    let names: Vec<String> = std::fs::read_dir(temp.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
        .collect();
    assert_eq!(
        names,
        vec!["stamped.bib".to_string()],
        "dry run wrote {names:?}"
    );
    assert_eq!(std::fs::read_to_string(&bib_path).unwrap(), content);
}

#[test]
fn test_save_or_print_versions_preserves_concurrent_writes() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let temp = tempfile::tempdir().unwrap();
    let bib_path = temp.path().join("test.bib");
    std::fs::write(&bib_path, "@article{initial, title={Initial}}\n").unwrap();

    // Simulate concurrent process adding an entry before save_or_print_versions runs
    std::fs::write(
        &bib_path,
        "@article{initial, title={Initial}}\n@article{concurrent, title={Concurrent}}\n",
    )
    .unwrap();

    let mut companion = crate::models::BibEntry::new("companion", "article");
    companion
        .fields
        .insert("title".to_string(), "Companion".to_string());

    let res = save_or_print_versions(
        &[companion],
        &bib_path,
        bib_path.to_str().unwrap(),
        &OutputMode::InPlace,
        true,
    );
    assert!(res.is_ok());

    let final_content = std::fs::read_to_string(&bib_path).unwrap();
    assert!(
        final_content.contains("concurrent"),
        "Concurrent updates must not be wiped out by stale in-memory snapshots"
    );
    assert!(
        final_content.contains("companion"),
        "New companion entry must be appended"
    );
}

fn companion(key: &str, fields: &[(&str, &str)]) -> crate::models::BibEntry {
    let mut e = crate::models::BibEntry::new(key, "article");
    for (k, v) in fields {
        e.fields.insert((*k).to_string(), (*v).to_string());
    }
    e
}

#[test]
fn test_versions_output_file_appends_and_preserves_target() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let temp = tempfile::tempdir().unwrap();
    let input = temp.path().join("in.bib");
    std::fs::write(&input, "@article{src, title={Src}}\n").unwrap();
    let out = temp.path().join("out.bib");
    let original = "% my notes\n@string{jacm = {Journal of the ACM}}\n@preamble{\"\\newcommand{\\x}{y}\"}\n@article{Keep-2020-journal, title={Keep}, journal=jacm}\n";
    std::fs::write(&out, original).unwrap();

    let entries = [
        companion("keep-2020-journal", &[("title", "Dup key")]),
        companion("Fresh-2021-conf", &[("title", "Fresh")]),
    ];
    let out_str = out.to_str().unwrap().to_string();
    save_or_print_versions(
        &entries,
        &input,
        input.to_str().unwrap(),
        &OutputMode::File(out_str),
        true,
    )
    .unwrap();

    let content = std::fs::read_to_string(&out).unwrap();
    assert!(
        content.starts_with(original),
        "-o must keep the target's macros, preambles and comments: {content}"
    );
    assert!(content.contains("Fresh-2021-conf"));
    assert!(
        !content.contains("Dup key"),
        "an entry whose key is already in the target must be skipped"
    );
    assert_eq!(
        std::fs::read_to_string(&input).unwrap(),
        "@article{src, title={Src}}\n"
    );
}

#[test]
fn test_versions_output_file_creates_missing_target() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let temp = tempfile::tempdir().unwrap();
    let input = temp.path().join("in.bib");
    std::fs::write(&input, "").unwrap();
    let out = temp.path().join("new.bib");
    save_or_print_versions(
        &[companion("A-2020-arxiv", &[("title", "A")])],
        &input,
        input.to_str().unwrap(),
        &OutputMode::File(out.to_str().unwrap().to_string()),
        true,
    )
    .unwrap();
    assert!(
        std::fs::read_to_string(&out)
            .unwrap()
            .contains("A-2020-arxiv")
    );
}

#[test]
fn test_versions_output_creates_missing_parent_directory() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let temp = tempfile::tempdir().unwrap();
    let input = temp.path().join("in.bib");
    std::fs::write(&input, "").unwrap();
    let out = temp.path().join("sub/dir/out.bib");
    save_or_print_versions(
        &[companion("A-2020-arxiv", &[("title", "A")])],
        &input,
        input.to_str().unwrap(),
        &OutputMode::File(out.to_str().unwrap().to_string()),
        true,
    )
    .unwrap();
    assert!(
        std::fs::read_to_string(&out)
            .unwrap()
            .contains("A-2020-arxiv")
    );
}

#[test]
fn test_versions_output_to_existing_directory_fails_without_writing() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let temp = tempfile::tempdir().unwrap();
    let input = temp.path().join("in.bib");
    std::fs::write(&input, "").unwrap();
    let out_dir = temp.path().join("outdir.bib");
    std::fs::create_dir(&out_dir).unwrap();
    let res = save_or_print_versions(
        &[companion("A-2020-arxiv", &[("title", "A")])],
        &input,
        input.to_str().unwrap(),
        &OutputMode::File(out_dir.to_str().unwrap().to_string()),
        true,
    );
    assert!(res.is_err());
    assert!(out_dir.is_dir());
    assert!(!temp.path().join("outdir.bib.lock").exists());
}

#[tokio::test]
async fn test_metadata_output_creates_missing_parent_directory() {
    let _lock = crate::config::TEST_ENV_MUTEX.lock().await;
    let cfg_dir = tempfile::tempdir().unwrap();
    let _env = crate::config::TestEnvGuard::set("DIDER_CONFIG_DIR", cfg_dir.path());
    let temp = tempfile::tempdir().unwrap();
    let bib_path = temp.path().join("stamped.bib");
    std::fs::write(
        &bib_path,
        "@article{stamped,\n  title = {Already Stamped},\n  dider_en = {2026-01-01}\n}\n",
    )
    .unwrap();
    let out = temp.path().join("sub/dir/out.bib");
    run_metadata_pipeline(MetadataPipelineArgs {
        file: bib_path.to_str().unwrap(),
        destination: OutputMode::File(out.to_str().unwrap().to_string()),
        no_backup: false,
        threads: 1,
        sources: Some("dblp".to_string()),
        overwrite: false,
        min_score: 0.82,
        tiers: Some("1".to_string()),
        force_enrich: false,
    })
    .await
    .unwrap();
    assert!(std::fs::read_to_string(&out).unwrap().contains("stamped"));
}

#[test]
fn test_candidate_already_present_by_doi_and_arxiv() {
    let mut bib = crate::models::BibDatabase::new();
    bib.insert(companion(
        "user-journal-key",
        &[("doi", "https://doi.org/10.1145/ABC.123")],
    ));
    bib.insert(companion("user-arxiv-key", &[("eprint", "2101.00001v3")]));

    let journal = crate::resolvers::Candidate {
        doi: Some("10.1145/abc.123".to_string()),
        journal: Some("J. ACM".to_string()),
        ..Default::default()
    };
    assert!(candidate_already_present(&journal, &bib, &[]));

    let arxiv = crate::resolvers::Candidate {
        url: Some("https://arxiv.org/abs/2101.00001v1".to_string()),
        ..Default::default()
    };
    assert!(candidate_already_present(&arxiv, &bib, &[]));

    let other = crate::resolvers::Candidate {
        doi: Some("10.1145/zzz.999".to_string()),
        ..Default::default()
    };
    assert!(!candidate_already_present(&other, &bib, &[]));
    let found = [companion("x-conf", &[("doi", "10.1145/ZZZ.999")])];
    assert!(
        candidate_already_present(&other, &bib, &found),
        "companions found earlier in the run count too"
    );
}

#[test]
fn test_companion_key_taken_is_case_insensitive() {
    let mut bib = crate::models::BibDatabase::new();
    bib.insert(companion("Smith-Graphs-2020-journal", &[]));
    assert!(companion_key_taken("smith-graphs-2020-journal", &bib, &[]));
    assert!(!companion_key_taken("Smith-Graphs-2020-conf", &bib, &[]));
    let found = [companion("Smith-Graphs-2020-conf", &[])];
    assert!(companion_key_taken("smith-graphs-2020-CONF", &bib, &found));
}

#[test]
fn test_arxiv_base_id_strips_version_and_prefix() {
    assert_eq!(arxiv_base_id("2101.00001v2"), "2101.00001");
    assert_eq!(arxiv_base_id("arXiv:2101.00001"), "2101.00001");
    assert_eq!(arxiv_base_id("math/0303109v1"), "math/0303109");
    assert_eq!(arxiv_base_id("solv-int/9901001"), "solv-int/9901001");
}

#[test]
fn test_versions_no_backup_requires_in_place() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    use clap::Parser;
    #[derive(Parser, Debug)]
    struct Wrapper {
        #[command(subcommand)]
        action: EnrichAction,
    }
    assert!(Wrapper::try_parse_from(["t", "versions", "a.bib", "--no-backup"]).is_err());
    assert!(Wrapper::try_parse_from(["t", "versions", "a.bib", "-i", "--no-backup"]).is_ok());
}
