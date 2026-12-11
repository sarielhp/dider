use super::*;
use crate::models::BibEntry;

#[test]
fn test_consensus_fixes_enrich_author_names() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let mut entry = BibEntry::new("knuth", "article");
    entry.set_field("author", "Donald Knuth");
    let candidate = Candidate {
        authors: vec!["Knuth, D. E.".to_string()],
        ..Default::default()
    };
    apply_consensus_fixes(&mut entry, &candidate);
    assert_eq!(entry.fields["author"], "Knuth, Donald E.");
}

#[test]
fn test_audit_title_similarity() {
    let s1 = "Considérations à l'appui de la découverte de Laplace sur la loi de probabilité dans la méthode des moindres carrés";
    let s2 = "Considérations à l'appui de la découverte de Laplace";
    let sim = audit_title_similarity(s1, s2);
    assert!(sim > 0.60);

    let s3 = "Randomized Algorithms";
    let s4 = "Randomized Algorithms";
    assert!((audit_title_similarity(s3, s4) - 1.0).abs() < 1e-6);
}

#[test]
fn test_check_author_mismatch() {
    assert!(!check_author_mismatch(
        Some("Irénée-Jules Bienaymé"),
        Some("I.-J. Bienaymé")
    ));
    assert!(check_author_mismatch(
        Some("Irénée-Jules Bienaymé"),
        Some("Albert Einstein")
    ));
    assert!(!check_author_mismatch(None, Some("Albert Einstein")));
}

#[test]
fn test_extract_archive_source() {
    assert_eq!(
        extract_archive_source("https://gallica.bnf.fr/ark:/12148/bpt6k29948/f309.item").as_deref(),
        Some("gallica")
    );
    assert_eq!(
        extract_archive_source("http://www.numdam.org/item/JMPA_1867_2_12__177_0/").as_deref(),
        Some("numdam")
    );
    assert_eq!(
        extract_archive_source("https://eudml.org/doc/219293").as_deref(),
        Some("eudml")
    );
    assert_eq!(
        extract_archive_source("https://example.com/paper.pdf"),
        None
    );
}

#[test]
fn test_is_candidate_match() {
    let mut entry = BibEntry::new("b-1853", "article");
    entry.fields.insert(
        "title".to_string(),
        "Considérations à l'appui de la découverte de Laplace sur la loi de probabilité"
            .to_string(),
    );
    entry
        .fields
        .insert("author".to_string(), "Bienaymé".to_string());
    entry.fields.insert("year".to_string(), "1853".to_string());

    let cand = Candidate {
        source: "crossref".to_string(),
        title: Some("Considérations à l'appui de la découverte de Laplace".to_string()),
        authors: vec!["I. J. Bienaymé".to_string()],
        year: Some("1853".to_string()),
        ..Default::default()
    };

    assert!(is_candidate_match(&cand, &entry, 0.65));

    let bad_cand = Candidate {
        source: "crossref".to_string(),
        title: Some("Something completely different".to_string()),
        authors: vec!["Smith".to_string()],
        year: Some("2020".to_string()),
        ..Default::default()
    };

    assert!(!is_candidate_match(&bad_cand, &entry, 0.65));
}

#[test]
fn test_do_candidates_agree() {
    let c1 = Candidate {
        source: "crossref".to_string(),
        title: Some("Time bounds for selection".to_string()),
        authors: vec!["Blum".to_string()],
        year: Some("1973".to_string()),
        ..Default::default()
    };
    let c2 = Candidate {
        source: "openalex".to_string(),
        title: Some("Time Bounds for Selection".to_string()),
        authors: vec!["Manuel Blum".to_string()],
        year: Some("1973".to_string()),
        ..Default::default()
    };

    assert!(do_candidates_agree(&c1, &c2));
}

#[test]
fn test_apply_consensus_fixes_never_overwrites_existing_venue() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let mut entry = BibEntry::new("k", "article");
    entry
        .fields
        .insert("title".to_string(), "Old Paper".to_string());
    entry
        .fields
        .insert("journal".to_string(), "Comptes Rendus".to_string());
    entry
        .fields
        .insert("booktitle".to_string(), "Some Proceedings".to_string());

    let cand = Candidate {
        source: "openalex".to_string(),
        title: Some("Old Paper".to_string()),
        journal: Some("Zeitschrift fuer irgendwas unregistriertes".to_string()),
        booktitle: Some("Another Unregistered Venue Name".to_string()),
        ..Default::default()
    };
    apply_consensus_fixes(&mut entry, &cand);
    assert_eq!(entry.fields.get("journal").unwrap(), "Comptes Rendus");
    assert_eq!(entry.fields.get("booktitle").unwrap(), "Some Proceedings");

    let mut empty = BibEntry::new("k2", "inproceedings");
    apply_consensus_fixes(&mut empty, &cand);
    assert_eq!(
        empty.fields.get("booktitle").unwrap(),
        "Another Unregistered Venue Name"
    );
}

fn consensus_fixture() -> (BibEntry, Candidate, Candidate) {
    let mut entry = BibEntry::new("knuth1984", "article");
    entry
        .fields
        .insert("title".to_string(), "Literate Programming".to_string());
    entry
        .fields
        .insert("author".to_string(), "Donald E. Knuth".to_string());
    entry.fields.insert("year".to_string(), "1984".to_string());

    let crossref = Candidate {
        source: "crossref".to_string(),
        title: Some("Literate Programming".to_string()),
        authors: vec!["Donald E. Knuth".to_string()],
        year: Some("1984".to_string()),
        doi: Some("10.1093/comjnl/27.2.97".to_string()),
        ..Default::default()
    };
    let openalex = Candidate {
        source: "openalex".to_string(),
        title: Some("Literate Programming Revisited Again".to_string()),
        authors: vec!["Donald E. Knuth".to_string()],
        year: Some("1984".to_string()),
        url: Some("https://openalex.org/W123".to_string()),
        ..Default::default()
    };
    (entry, crossref, openalex)
}

#[tokio::test]
async fn test_evaluate_consensus_picks_best_title_match_not_last_candidate() {
    let (entry, crossref, openalex) = consensus_fixture();
    let sim_exact = audit_title_similarity("Literate Programming", "Literate Programming");
    let sim_weak = audit_title_similarity(
        "Literate Programming Revisited Again",
        "Literate Programming",
    );
    assert!((sim_exact - 1.0).abs() < 1e-9);
    assert!((0.70..0.90).contains(&sim_weak), "fixture sim {sim_weak}");

    let client = reqwest::Client::new();
    for order in [
        vec![crossref.clone(), openalex.clone()],
        vec![openalex.clone(), crossref.clone()],
    ] {
        let (sources, best) = evaluate_consensus(&order, &entry, &client).await;
        assert_eq!(sources.len(), 2);
        let best = best.expect("a matching candidate");
        assert_eq!(
            best.source,
            "crossref",
            "order {:?}",
            order.iter().map(|c| &c.source).collect::<Vec<_>>()
        );
        assert_eq!(best.doi.as_deref(), Some("10.1093/comjnl/27.2.97"));
    }
}

#[test]
fn test_consensus_candidate_score_prefers_similarity_then_doi() {
    let (_, crossref, openalex) = consensus_fixture();
    let s_cross = consensus_candidate_score(&crossref, "Literate Programming");
    let s_open = consensus_candidate_score(&openalex, "Literate Programming");
    assert!(s_cross > s_open);

    let mut no_doi = crossref.clone();
    no_doi.doi = None;
    assert!(
        consensus_candidate_score(&crossref, "Literate Programming")
            > consensus_candidate_score(&no_doi, "Literate Programming")
    );
}

#[test]
fn test_apply_consensus_fixes() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let mut entry = BibEntry::new("b-1853", "article");
    entry
        .fields
        .insert("title".to_string(), "Old Paper".to_string());
    entry
        .fields
        .insert("pages".to_string(), "309-324".to_string());

    let cand = Candidate {
        source: "gemini_ai".to_string(),
        title: Some("Old Paper".to_string()),
        journal: Some("Comptes Rendus Hebdomadaires".to_string()),
        volume: Some("37".to_string()),
        year: Some("1853".to_string()),
        url: Some("https://gallica.bnf.fr/item".to_string()),
        ..Default::default()
    };

    apply_consensus_fixes(&mut entry, &cand);

    assert_eq!(
        entry.fields.get("journal").unwrap(),
        "Comptes Rendus Hebdomadaires"
    );
    assert_eq!(entry.fields.get("pages").unwrap(), "309--324");
    assert_eq!(entry.fields.get("volume").unwrap(), "37");
    assert_eq!(entry.fields.get("year").unwrap(), "1853");
    assert_eq!(
        entry.fields.get("url").unwrap(),
        "https://gallica.bnf.fr/item"
    );
}

#[test]
fn test_bienayme_candidate_match() {
    let mut entry = BibEntry::new("b-cadld-1853", "article");
    entry.fields.insert(
        "title".to_string(),
        r"Consid{\'e}rations {\`a} l'appui de la d{\'e}couverte de {Laplace} sur la loi de probabilit{\'e} dans la m{\'e}thode des moindres carr{\'e}s".to_string(),
    );
    entry.fields.insert(
        "author".to_string(),
        r"Ir{\'e}n{\'e}e-Jules Bienaym{\'e}".to_string(),
    );
    entry.fields.insert("year".to_string(), "1853".to_string());

    let cand = Candidate {
        source: "gemini_ai".to_string(),
        title: Some("Considérations à l'appui de la découverte de Laplace sur la loi de probabilité dans la méthode des moindres carrés".to_string()),
        authors: vec!["Irénée-Jules Bienaymé".to_string()],
        year: Some("1853".to_string()),
        url: Some("https://gallica.bnf.fr/ark:/12148/bpt6k29935/f309.image".to_string()),
        ..Default::default()
    };

    assert!(is_candidate_match(&cand, &entry, 0.70));
}

#[tokio::test]
async fn test_check_archive_url_live_rejects_ssrf_and_metadata_targets() {
    let client = reqwest::Client::new();
    let targets = [
        "http://169.254.169.254/latest/meta-data/?gallica.bnf.fr",
        "http://127.0.0.1:8080/gallica.bnf.fr",
        "http://10.0.0.1/item/gallica.bnf.fr",
        "http://192.168.1.1/item/numdam",
        "http://172.16.0.1/details/archive.org",
        "http://[::1]/details/archive.org",
        "http://[::ffff:127.0.0.1]/item",
        "file:///etc/passwd",
        "ftp://gallica.bnf.fr/item",
        "gopher://127.0.0.1:70",
    ];

    for target in targets {
        assert!(
            !check_archive_url_live(&client, target).await,
            "SSRF target should be rejected: {target}"
        );
    }
}

#[test]
fn test_audit_title_similarity_ignores_retraction_marker() {
    let cited = "Trust and conditionality";
    for resolved in [
        "RETRACTED ARTICLE: Trust and conditionality",
        "RETRACTED: Trust and conditionality",
        "Retracted: Trust and conditionality",
    ] {
        let sim = audit_title_similarity(resolved, cited);
        assert!((sim - 1.0).abs() < 1e-9, "{resolved}: {sim}");
    }
    assert_eq!(
        strip_retraction_marker("Retraction Theory"),
        "Retraction Theory"
    );
    assert_eq!(strip_retraction_marker("RETRACTED"), "RETRACTED");
}

#[test]
fn test_audit_title_similarity_expands_ligatures_and_sharp_s() {
    // Folding them to a single letter made these disagree with the expanded
    // registry spelling (Æther vs Aether scored below the 0.50 veto).
    for (a, b) in [
        ("Æther and Œuvres", "Aether and Oeuvres"),
        ("Die Maßzahl", "Die Masszahl"),
        ("Straße und Wege", "Strasse und Wege"),
    ] {
        let sim = audit_title_similarity(a, b);
        assert!((sim - 1.0).abs() < 1e-9, "{a} vs {b}: {sim}");
    }
}

#[test]
fn test_check_author_mismatch_handles_et_al() {
    assert!(!check_author_mismatch(
        Some("Doe et al."),
        Some("Doe, Jane and Smith, John")
    ));
    assert!(!check_author_mismatch(
        Some("Doe et al"),
        Some("Doe, Jane and Smith, John")
    ));
    assert!(!check_author_mismatch(
        Some("Doe, J. et al."),
        Some("Doe and Brown")
    ));
    assert!(!check_author_mismatch(
        Some("Doe and Smith et al."),
        Some("Smith, John and Doe, Jane")
    ));
    assert!(!check_author_mismatch(
        Some("Doe, Jane and Smith, John"),
        Some("Doe et al.")
    ));
    assert!(check_author_mismatch(
        Some("Doe et al."),
        Some("Smith, John and Brown, Bob")
    ));
}

#[test]
fn test_apply_consensus_fixes_never_replaces_existing_venue_with_registered_one() {
    let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
    let temp_dir = tempfile::tempdir().unwrap();
    let shortcuts_path = temp_dir.path().join("shortcuts.bib");
    std::fs::write(
        &shortcuts_path,
        "@string{CACM = {Communications of the ACM}}\n",
    )
    .unwrap();
    std::fs::write(
        temp_dir.path().join("config.toml"),
        format!("shortcuts_bib = \"{}\"\n", shortcuts_path.display()),
    )
    .unwrap();
    let _env = crate::config::TestEnvGuard::set("DIDER_CONFIG_DIR", temp_dir.path());

    let cand = Candidate {
        source: "crossref".to_string(),
        journal: Some("Communications of the ACM".to_string()),
        ..Default::default()
    };

    // A different existing venue is the user's record: never overwritten by
    // the candidate's (registered) venue.
    let mut entry = BibEntry::new("k", "article");
    entry.set_field("journal", "Nature");
    apply_consensus_fixes(&mut entry, &cand);
    assert_eq!(entry.fields.get("journal").unwrap(), "Nature");

    // The same venue spelled out canonicalizes to its macro.
    let mut entry = BibEntry::new("k", "article");
    entry.set_field("journal", "Communications of the ACM");
    apply_consensus_fixes(&mut entry, &cand);
    assert_eq!(entry.fields.get("journal").unwrap(), "CACM");

    // A macro reference is kept as a macro reference.
    let mut entry = BibEntry::new("k", "article");
    entry.set_macro_field("journal", "CACM");
    apply_consensus_fixes(&mut entry, &cand);
    assert_eq!(entry.fields.get("journal").unwrap(), "CACM");
    assert!(entry.is_macro_reference("journal"));
}

#[test]
#[ignore = "design_question: an exact title match currently overrides a total \
            author disagreement in is_candidate_match (veto only below sim \
            0.88). Should disjoint authors alone reject a candidate?"]
fn design_question_candidate_match_exact_title_disjoint_authors() {
    let mut entry = BibEntry::new("k", "article");
    entry.set_field("title", "Exact Same Title");
    entry.set_field("author", "Jane Doe");
    entry.set_field("year", "2020");
    let cand = Candidate {
        source: "crossref".to_string(),
        title: Some("Exact Same Title".to_string()),
        authors: vec!["John Smith".to_string()],
        year: Some("2020".to_string()),
        ..Default::default()
    };
    assert!(
        !is_candidate_match(&cand, &entry, 0.70),
        "desired: disjoint authors reject the candidate"
    );
}

#[tokio::test]
#[ignore = "design_question: evaluate_consensus counts the entry's own \
            shape-valid archive URL (e.g. a Gallica ark: link) as an \
            independent agreeing source, so one registry hit plus the user's \
            own URL verifies. Should self-supplied URLs corroborate?"]
async fn design_question_evaluate_consensus_entry_url_self_corroboration() {
    let mut entry = BibEntry::new("knuth1984", "article");
    entry.set_field("title", "Literate Programming");
    entry.set_field("author", "Donald E. Knuth");
    entry.set_field("year", "1984");
    entry.set_field(
        "url",
        "https://gallica.bnf.fr/ark:/12148/bpt6k29948/f309.item",
    );
    let cand = Candidate {
        source: "crossref".to_string(),
        title: Some("Literate Programming".to_string()),
        authors: vec!["Donald E. Knuth".to_string()],
        year: Some("1984".to_string()),
        ..Default::default()
    };
    let client = reqwest::Client::new();
    let (sources, _) = evaluate_consensus(&[cand], &entry, &client).await;
    assert_eq!(
        sources.len(),
        1,
        "desired: only the registry source agrees, got {sources:?}"
    );
}
