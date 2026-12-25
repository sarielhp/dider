//! End-to-end checks of `--json`: the real binary must print exactly one
//! JSON document on stdout, keep its exit status, and (for `audit`) write
//! the same bibliography as a run without `--json`.
//!
//! No test touches the network: every run uses `--nocfg`, a private config
//! directory and HOME, proxies pointing at a closed local port, and audit
//! entries without DOI or eprint verified against no registry (`-s none`).

use std::path::Path;
use std::process::{Command, Output};

const BIB: &str = "@string{soda = {Proc. SODA}}\n\
% user comment\n\
@misc{a, title={Alpha Beta}, author={X Y}, year={2020}}\n\
@misc{b, title={Gamma}, year={2019}}\n\
@article{c, title={Delta}, author={Z}, journal={J}, year=2001, dider_audit={MANUAL}}\n";

fn dider(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_dider"))
        .arg("--nocfg")
        .args(args)
        .current_dir(dir)
        .env("HOME", dir)
        .env("DIDER_CONFIG_DIR", dir.join("cfg"))
        .env("XDG_CONFIG_HOME", dir.join("cfg"))
        .env("XDG_CACHE_HOME", dir.join("cache"))
        .env("HTTP_PROXY", "http://127.0.0.1:9")
        .env("HTTPS_PROXY", "http://127.0.0.1:9")
        .env("ALL_PROXY", "http://127.0.0.1:9")
        .env_remove("DIDER_PARSER")
        .env_remove("NO_PROXY")
        .output()
        .expect("run dider binary")
}

/// The whole of stdout must be one JSON value (plus the trailing newline).
fn stdout_json(out: &Output) -> serde_json::Value {
    let text = String::from_utf8(out.stdout.clone()).expect("utf-8 stdout");
    assert!(
        text.ends_with("}\n"),
        "stdout is not a lone JSON object: {text:?}"
    );
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("stdout is not JSON ({e}): {text}"))
}

fn workdir() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("refs.bib"), BIB).unwrap();
    std::fs::write(dir.path().join("doc.tex"), "\\cite{a,c}\n\\cite{missing}\n").unwrap();
    dir
}

#[test]
fn lint_json_reports_findings_and_keeps_exit_status() {
    let dir = workdir();
    let out = dider(dir.path(), &["clean", "lint", "refs.bib", "--json"]);
    assert_eq!(out.status.code(), Some(0));
    let v = stdout_json(&out);
    assert_eq!(v["file"], "refs.bib");
    assert_eq!(v["ok"], true);
    assert_eq!(v["errors"], serde_json::json!([]));
    let warnings = v["warnings"].as_array().unwrap();
    assert!(warnings.iter().any(|w| w == "[b] Missing author"), "{v}");

    std::fs::write(
        dir.path().join("bad.bib"),
        "@misc{x, title={T}, title={U}}\n",
    )
    .unwrap();
    let out = dider(dir.path(), &["clean", "lint", "bad.bib", "--json"]);
    assert_eq!(out.status.code(), Some(1), "errors keep exit status 1");
    let v = stdout_json(&out);
    assert_eq!(v["ok"], false);
    assert!(!v["errors"].as_array().unwrap().is_empty(), "{v}");
}

#[test]
fn stats_json_counts_entries_and_types() {
    let dir = workdir();
    let out = dider(dir.path(), &["bib", "stats", "-f", "refs.bib", "--json"]);
    assert_eq!(out.status.code(), Some(0));
    let v = stdout_json(&out);
    assert_eq!(v["total"], 3);
    assert_eq!(v["with_doi"], 0);
    assert_eq!(v["with_url"], 0);
    assert_eq!(v["types"], serde_json::json!({"article": 1, "misc": 2}));
    assert!(v["file"].as_str().unwrap().ends_with("refs.bib"));
}

#[test]
fn latex_check_json_lists_missing_keys_and_fails() {
    let dir = workdir();
    let out = dider(
        dir.path(),
        &["latex", "check", "doc.tex", "--bib", "refs.bib", "--json"],
    );
    assert_eq!(out.status.code(), Some(1), "missing citations still fail");
    let v = stdout_json(&out);
    assert_eq!(v["tex_file"], "doc.tex");
    assert_eq!(v["bib_file"], "refs.bib");
    assert_eq!(v["total_citations"], 3);
    assert_eq!(v["missing"], serde_json::json!(["missing"]));
    assert_eq!(v["ok"], false);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("1 citation(s) missing"), "{stderr}");

    std::fs::write(dir.path().join("ok.tex"), "\\cite{a}\n").unwrap();
    let out = dider(
        dir.path(),
        &["latex", "check", "ok.tex", "--bib", "refs.bib", "--json"],
    );
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(stdout_json(&out)["ok"], true);
}

#[test]
fn audit_json_writes_the_same_bib_as_text_mode() {
    let dir = workdir();
    std::fs::write(dir.path().join("text.bib"), BIB).unwrap();

    let out = dider(
        dir.path(),
        &[
            "clean",
            "audit",
            "refs.bib",
            "-i",
            "--providers",
            "none",
            "--json",
        ],
    );
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let v = stdout_json(&out);

    let text = dider(
        dir.path(),
        &["clean", "audit", "text.bib", "-i", "--providers", "none"],
    );
    assert_eq!(text.status.code(), Some(0));
    let json_bib = std::fs::read(dir.path().join("refs.bib")).unwrap();
    let text_bib = std::fs::read(dir.path().join("text.bib")).unwrap();
    assert_eq!(json_bib, text_bib, "--json must not change the written bib");
    assert!(
        String::from_utf8(json_bib)
            .unwrap()
            .contains("% user comment")
    );

    assert_eq!(v["file"], "refs.bib");
    assert_eq!(v["mode"], "in_place");
    assert_eq!(v["written_to"], "refs.bib");
    assert!(v["backup"].as_str().unwrap().ends_with("refs.bib.bak"));
    assert_eq!(v["summary"]["total"], 3);
    assert_eq!(v["summary"]["verified"], 1);
    assert_eq!(v["summary"]["modern_unverified"], 2);
    assert_eq!(v["summary"]["hallucinations"], 0);
    assert_eq!(v["summary"]["risk"], "MEDIUM");
    assert_eq!(v["duplicates"]["removed"], serde_json::json!([]));
    let entries = v["entries"].as_array().unwrap();
    let by_key = |k: &str| entries.iter().find(|e| e["key"] == k).unwrap().clone();
    assert_eq!(by_key("a")["status"], "unverified");
    assert_eq!(by_key("a")["reason"], "NOT_IN_REGISTRIES");
    assert_eq!(by_key("c")["status"], "verified");
    assert_eq!(by_key("c")["source"], "manual");
    assert_eq!(by_key("c")["entry_type"], "article");
}

#[test]
fn audit_dry_run_json_prints_no_bibtex_and_writes_nothing() {
    let dir = workdir();
    let out = dider(
        dir.path(),
        &[
            "clean",
            "audit",
            "refs.bib",
            "--providers",
            "none",
            "--json",
        ],
    );
    assert_eq!(out.status.code(), Some(0));
    let v = stdout_json(&out);
    assert_eq!(v["mode"], "dry_run");
    assert!(v["written_to"].is_null());
    assert!(v["backup"].is_null());
    assert_eq!(
        std::fs::read_to_string(dir.path().join("refs.bib")).unwrap(),
        BIB
    );
    assert!(!dir.path().join("refs.bib.bak").exists());
}

#[test]
fn audit_output_json_names_the_output_file() {
    let dir = workdir();
    let out = dider(
        dir.path(),
        &[
            "clean",
            "audit",
            "refs.bib",
            "-o",
            "out.bib",
            "--providers",
            "none",
            "--json",
        ],
    );
    assert_eq!(out.status.code(), Some(0));
    let v = stdout_json(&out);
    assert_eq!(v["mode"], "output");
    assert_eq!(v["written_to"], "out.bib");
    assert!(dir.path().join("out.bib").exists());
    assert_eq!(
        std::fs::read_to_string(dir.path().join("refs.bib")).unwrap(),
        BIB
    );
}
