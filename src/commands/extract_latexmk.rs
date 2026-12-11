//! latexmk compilation flow for `dider bibfile extract`: running latexmk,
//! harvesting citation keys from its aux/bcf output and re-running it.
//! Child module of `commands::extract`.

use super::extract_aux_and_bcf_keys;
use super::pipeline::auto_enrich_missing_entries;
use super::sync::{sync_keys_to_db, write_target_db};
use crate::config::Config;
use crate::models::BibDatabase;
use std::path::Path;

pub fn is_latexmk_installed() -> bool {
    std::process::Command::new("latexmk")
        .arg("-v")
        .output()
        .is_ok_and(|o| o.status.success())
}

pub(crate) async fn run_latexmk_once(tex_path: &Path) -> std::io::Result<std::process::Output> {
    tokio::process::Command::new("latexmk")
        // Honor the host's latexmkrc so the engine, biber, and output directory
        // are chosen exactly as they would be for a direct invocation. Only
        // default the PDF route to pdflatex when no rc file selected one.
        .arg("-e")
        .arg("$pdf_mode ||= 1;")
        .arg("-recorder")
        .arg("-interaction=nonstopmode")
        .arg("-cd")
        .arg(tex_path)
        .output()
        .await
}

pub(crate) async fn execute_latexmk_flow(
    tex_path: &Path,
    target_path: &Path,
    source_db: &BibDatabase,
    target_db: &mut BibDatabase,
    no_enrich: bool,
) -> anyhow::Result<()> {
    let mut lmk_spinner = crate::Spinner::new(format!(
        "Compiling '{}' with latexmk to discover citations...",
        tex_path.display()
    ));

    let first_out = run_latexmk_once(tex_path)
        .await
        .map_err(|e| anyhow::anyhow!("Failed to execute latexmk: {e}"))?;

    let aux_keys = extract_aux_and_bcf_keys(tex_path);
    let mut keys_vec: Vec<String> = aux_keys.into_iter().collect();
    keys_vec.sort();
    let added_from_aux = sync_keys_to_db(&keys_vec, source_db, target_db);

    if added_from_aux > 0 {
        lmk_spinner.set_message(format!(
            "Discovered {} citation(s) from aux/bcf; running second latexmk pass...",
            added_from_aux
        ));
        let config = Config::load();
        if !no_enrich && config.auto_enrich {
            auto_enrich_missing_entries(target_db, &config).await;
        }
        write_target_db(target_path, target_db)?;
        let second_out = run_latexmk_once(tex_path)
            .await
            .map_err(|e| anyhow::anyhow!("Failed to execute latexmk second pass: {e}"))?;
        lmk_spinner.success("LaTeX compilation and key sync completed");
        check_latexmk_status(&second_out)?;
    } else {
        lmk_spinner.success("LaTeX compilation completed");
        check_latexmk_status(&first_out)?;
    }

    Ok(())
}

fn check_latexmk_status(output: &std::process::Output) -> anyhow::Result<()> {
    if !output.status.success() {
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        anyhow::bail!(
            "latexmk compilation failed with exit status {:?}:\n--- stdout ---\n{}\n--- stderr ---\n{}",
            output.status.code(),
            stdout,
            stderr
        );
    }
    Ok(())
}
