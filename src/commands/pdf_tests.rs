use super::*;

#[test]
fn test_candidate_classification_and_ranking() {
    let journal_cand = Candidate {
        journal: Some("Journal of the ACM".to_string()),
        title: Some("Title 1".to_string()),
        ..Default::default()
    };

    let conf_cand = Candidate {
        booktitle: Some("STOC '24".to_string()),
        title: Some("Title 1".to_string()),
        ..Default::default()
    };

    let arxiv_cand = Candidate {
        url: Some("https://arxiv.org/abs/2104.12345".to_string()),
        title: Some("Title 1".to_string()),
        ..Default::default()
    };

    let book_cand = Candidate {
        booktitle: Some("A Journey Through Discrete Mathematics".to_string()),
        entry_type: Some("book-chapter".to_string()),
        title: Some("Title 1".to_string()),
        ..Default::default()
    };

    assert_eq!(journal_cand.candidate_type(), CandidateType::Journal);
    assert_eq!(conf_cand.candidate_type(), CandidateType::Conference);
    assert_eq!(book_cand.candidate_type(), CandidateType::Book);
    assert_eq!(arxiv_cand.candidate_type(), CandidateType::Arxiv);

    let best =
        select_best_candidate(&[arxiv_cand.clone(), conf_cand.clone(), journal_cand.clone()])
            .expect("expected best candidate");
    assert_eq!(best.journal.as_deref(), Some("Journal of the ACM"));
}

#[test]
fn test_select_best_candidate_empty_returns_none() {
    assert!(select_best_candidate(&[]).is_none());
}

#[test]
fn test_filter_and_score_candidates() {
    let c1 = Candidate {
        title: Some("Attention Is All You Need".to_string()),
        ..Default::default()
    };

    let c2 = Candidate {
        title: Some("Completely Unrelated Paper".to_string()),
        ..Default::default()
    };

    let matched = filter_and_score_candidates(&[c1, c2], "Attention Is All You Need");
    assert_eq!(matched.len(), 1);
    assert_eq!(
        matched[0].title.as_deref(),
        Some("Attention Is All You Need")
    );
}

#[test]
fn test_append_to_output_and_duplicate_handling() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let temp_dir = tempfile::tempdir().unwrap();
    let target_bib = temp_dir.path().join("sub/references.bib");
    let target_str = target_bib.to_string_lossy().to_string();

    let mut entry = BibEntry::new("Vaswani2017", "inproceedings");
    entry
        .fields
        .insert("title".to_string(), "Attention Is All You Need".to_string());
    entry
        .fields
        .insert("file".to_string(), "papers/vaswani.pdf".to_string());

    assert!(!target_bib.exists());
    append_to_output(&entry, &target_str).unwrap();
    assert!(target_bib.exists());

    let content = std::fs::read_to_string(&target_bib).unwrap();
    assert!(content.contains("@inproceedings{Vaswani2017"));
    assert!(content.contains("file"));
    assert!(content.contains("papers/vaswani.pdf"));

    append_to_output(&entry, &target_str).unwrap();
    let content2 = std::fs::read_to_string(&target_bib).unwrap();
    assert_eq!(content, content2);
}

#[test]
fn test_output_appends_other_versions_despite_shared_title() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let temp = tempfile::tempdir().unwrap();
    let out = temp.path().join("refs.bib");
    let original = "@string{focs = {Proc. FOCS}}\n@article{Doe-Graphs-2020-arxiv,\n  title = {Graphs Are Fun},\n  journal = {CoRR},\n  eprint = {2001.00001},\n  archiveprefix = {arXiv}\n}\n";
    std::fs::write(&out, original).unwrap();

    let mut journal = BibEntry::new("Doe-Graphs-2021-journal", "article");
    journal
        .fields
        .insert("title".to_string(), "Graphs Are Fun".to_string());
    journal
        .fields
        .insert("journal".to_string(), "J. Graph Theory".to_string());
    let mut arxiv_dup = BibEntry::new("Doe-Graphs-2020-arxiv2", "article");
    arxiv_dup
        .fields
        .insert("title".to_string(), "Graphs Are Fun".to_string());
    arxiv_dup
        .fields
        .insert("journal".to_string(), "CoRR".to_string());
    arxiv_dup
        .fields
        .insert("eprint".to_string(), "2001.00001".to_string());

    let versions = vec![
        (CandidateType::Journal, journal),
        (CandidateType::Arxiv, arxiv_dup),
    ];
    output_versions(&versions, Some(out.to_str().unwrap())).unwrap();

    let content = std::fs::read_to_string(&out).unwrap();
    assert!(content.starts_with(original), "existing text must be kept");
    assert!(
        content.contains("Doe-Graphs-2021-journal"),
        "journal version must not be blocked by the arXiv entry's title: {content}"
    );
    assert!(
        !content.contains("Doe-Graphs-2020-arxiv2"),
        "a second arXiv version with the same title is a duplicate"
    );
}

#[test]
fn test_append_to_output_directory_fails_without_writing() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let temp = tempfile::tempdir().unwrap();
    let out_dir = temp.path().join("outdir.bib");
    std::fs::create_dir(&out_dir).unwrap();
    let mut entry = BibEntry::new("Vaswani2017", "inproceedings");
    entry
        .fields
        .insert("title".to_string(), "Attention Is All You Need".to_string());
    let res = append_to_output(&entry, out_dir.to_str().unwrap());
    assert!(res.is_err());
    assert!(out_dir.is_dir());
    assert!(!temp.path().join("outdir.bib.lock").exists());
    assert!(!temp.path().join("outdir.bib.bak").exists());
}

#[tokio::test]
async fn test_pdf_run_rejects_non_pdf_input() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let temp = tempfile::tempdir().unwrap();
    let fake = temp.path().join("landing.pdf");
    std::fs::write(&fake, b"<html>not a pdf</html>").unwrap();
    let out = temp.path().join("out.bib");
    let err = run(
        fake.to_str().unwrap(),
        Some(out.to_str().unwrap()),
        true,
        true,
        false,
        false,
    )
    .await
    .unwrap_err();
    assert!(err.to_string().contains("not a PDF"), "{err}");
    assert!(!out.exists(), "nothing may be written for a non-PDF input");
}

#[tokio::test]
async fn test_pdf_run_missing_file_fails() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let res = run(
        "nonexistent_path/missing.pdf",
        None,
        false,
        false,
        false,
        false,
    )
    .await;
    assert!(res.is_err());
    assert!(
        res.unwrap_err()
            .to_string()
            .contains("PDF paper file not found")
    );
}

#[tokio::test]
async fn test_build_entry_from_candidate_fields() {
    let _guard = crate::config::TEST_ENV_MUTEX.lock().await;
    let cand = Candidate {
        title: Some("Deep Residual Learning".to_string()),
        authors: vec!["Kaiming He".to_string(), "Xiangyu Zhang".to_string()],
        year: Some("2016".to_string()),
        booktitle: Some("CVPR".to_string()),
        ..Default::default()
    };

    let entry = build_entry_from_candidate(cand).await.unwrap();
    assert_eq!(entry.entry_type, "inproceedings");
    assert_eq!(
        entry.fields.get("title").map(|s| s.as_str()),
        Some("Deep Residual Learning")
    );
    assert_eq!(
        entry.fields.get("author").map(|s| s.as_str()),
        Some("Kaiming He and Xiangyu Zhang")
    );
    assert_eq!(entry.fields.get("year").map(|s| s.as_str()), Some("2016"));
    assert_eq!(
        entry.fields.get("booktitle").map(|s| s.as_str()),
        Some("CVPR")
    );
}

#[test]
fn test_candidate_version_classification_and_suffixes() {
    let cand_conf = Candidate {
        booktitle: Some("NeurIPS".to_string()),
        ..Default::default()
    };
    assert_eq!(cand_conf.candidate_type(), CandidateType::Conference);
    assert_eq!(cand_conf.candidate_type().suffix(), "-conf");

    let cand_journal = Candidate {
        journal: Some("Journal of Machine Learning Research".to_string()),
        ..Default::default()
    };
    assert_eq!(cand_journal.candidate_type(), CandidateType::Journal);
    assert_eq!(cand_journal.candidate_type().suffix(), "-journal");

    let cand_arxiv = Candidate {
        journal: Some("CoRR".to_string()),
        url: Some("https://arxiv.org/abs/1706.03762".to_string()),
        ..Default::default()
    };
    assert_eq!(cand_arxiv.candidate_type(), CandidateType::Arxiv);
    assert_eq!(cand_arxiv.candidate_type().suffix(), "-arxiv");

    let cand_book = Candidate {
        booktitle: Some("A Journey Through Discrete Mathematics".to_string()),
        entry_type: Some("book-chapter".to_string()),
        ..Default::default()
    };
    assert_eq!(cand_book.candidate_type(), CandidateType::Book);
    assert_eq!(cand_book.candidate_type().suffix(), "-book");
    assert_eq!(cand_book.candidate_type().label(), "Book Chapter");
}

#[test]
fn test_output_versions_batch_deduplication() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let temp = tempfile::tempdir().unwrap();
    let out_file = temp.path().join("versions.bib");
    let out_path = out_file.to_str().unwrap();

    let mut e1 = BibEntry::new("res-net-conf", "inproceedings");
    e1.fields.insert(
        "title".to_string(),
        "Deep Residual Learning for Image Recognition".to_string(),
    );
    e1.fields
        .insert("booktitle".to_string(), "CVPR".to_string());

    let mut e2 = BibEntry::new("res-net-arxiv", "article");
    e2.fields.insert(
        "title".to_string(),
        "Deep Residual Learning for Image Recognition (Preprint)".to_string(),
    );
    e2.fields.insert("journal".to_string(), "CoRR".to_string());

    let mut e1_dup = BibEntry::new("res-net-conf", "inproceedings");
    e1_dup.fields.insert(
        "title".to_string(),
        "Deep Residual Learning for Image Recognition".to_string(),
    );
    e1_dup
        .fields
        .insert("booktitle".to_string(), "CVPR".to_string());

    let versions = vec![
        (CandidateType::Conference, e1),
        (CandidateType::Arxiv, e2),
        (CandidateType::Conference, e1_dup),
    ];

    let res = output_versions(&versions, Some(out_path));
    assert!(res.is_ok());

    let content = std::fs::read_to_string(&out_file).unwrap();
    assert!(content.contains("res-net-conf"));
    assert!(content.contains("res-net-arxiv"));
    // Duplicate res-net-conf in batch should only appear once
    assert_eq!(content.matches("@inproceedings{res-net-conf,").count(), 1);

    let res2 = output_versions(&versions, Some(out_path));
    assert!(res2.is_ok());
    let content2 = std::fs::read_to_string(&out_file).unwrap();
    assert_eq!(content, content2);
}
