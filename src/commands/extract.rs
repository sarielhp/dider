use crate::config::Config;
use std::path::{Path, PathBuf};

#[cfg(test)]
use crate::models::BibDatabase;

pub use super::extract_keys::extract_aux_and_bcf_keys;
/// Behavioural switches of `dider latex extract`.
#[derive(Debug, Clone, Copy, Default)]
pub struct ExtractOptions {
    pub prune: bool,
    pub no_compile: bool,
    pub is_global: bool,
    pub no_enrich: bool,
    pub offline: bool,
    pub no_ai: bool,
}

#[cfg(test)]
/// Behavioural switches of legacy `extract::run` (kept for internal unit tests).
#[derive(Debug, Clone, Copy, Default)]
pub struct LatexExtractOptions {
    pub no_enrich: bool,
    pub offline: bool,
}

#[cfg(test)]
pub async fn run_bibfile_extract(
    latex_file: &str,
    sources: &[String],
    target_bib: Option<&str>,
    prune: bool,
    no_compile: bool,
    is_global: bool,
    no_enrich: bool,
) -> anyhow::Result<()> {
    let opts = ExtractOptions {
        prune,
        no_compile,
        is_global,
        no_enrich,
        ..ExtractOptions::default()
    };
    run_extract(latex_file, sources, target_bib, opts).await
}

pub async fn run_extract(
    latex_file: &str,
    sources: &[String],
    target_bib: Option<&str>,
    opts: ExtractOptions,
) -> anyhow::Result<()> {
    if latex_file.is_empty() {
        anyhow::bail!(
            "Usage: dider latex extract <latex-file> [--source <source.bib>...] [-o <target.bib>] [--prune] [--compile] [--no-enrich]"
        );
    }

    let tex_path = Path::new(latex_file);
    if !tex_path.exists() {
        anyhow::bail!("LaTeX document not found: {}", tex_path.display());
    }

    let target_path = resolve_target_bib(tex_path, target_bib, opts.is_global)?;
    if same_path(&target_path, tex_path) {
        anyhow::bail!(
            "Refusing to overwrite the LaTeX file {} with -o; choose another file",
            tex_path.display()
        );
    }
    if opts.prune && is_target_main_bib(&target_path)? {
        anyhow::bail!(
            "Refusing to prune main bibliography: {}",
            target_path.display()
        );
    }

    let is_embedded_bib = crate::latex_bib_extractor::has_thebibliography(tex_path)?;

    if !is_embedded_bib && !opts.no_compile && !is_latexmk_installed() {
        anyhow::bail!("latexmk is not installed or not found in PATH");
    }

    let _lock = if is_embedded_bib {
        None
    } else {
        Some(crate::fs_utils::lock_file_exclusive(&target_path)?)
    };
    let original_content = if target_path.exists() {
        Some(std::fs::read(&target_path)?)
    } else {
        None
    };

    let sources_db = resolve_sources_db(
        tex_path,
        &target_path,
        is_embedded_bib,
        sources,
        opts.is_global,
    )?;

    let pipeline_res = if is_embedded_bib {
        execute_embedded_bib_pipeline(tex_path, &target_path, &sources_db, opts).await
    } else {
        let mut target_db = load_or_init_target_bib(&target_path, &sources_db)?;
        execute_extraction_pipeline(tex_path, &target_path, &sources_db, &mut target_db, opts).await
    };

    // The backup is recorded after the run; if that fails, the run is rolled
    // back so the previous contents are never left without a copy.
    let outcome =
        pipeline_res.and_then(|()| backup_run_original(&target_path, original_content.as_deref()));
    if let Err(e) = outcome {
        let note = rollback_target_bib(&target_path, original_content.as_deref());
        return Err(anyhow::anyhow!("{e:#}\n{note}"));
    }

    if !is_embedded_bib && target_bib.is_none() && !opts.is_global && original_content.is_none() {
        println!("Created: {}", target_path.display());
    }

    if opts.no_compile || is_embedded_bib {
        println!(
            "Target bibliography updated: {}",
            crate::fs_utils::format_display_path(&target_path)
        );
    } else {
        println!(
            "Extraction and LaTeX compilation completed for {}.",
            tex_path.display()
        );
    }
    Ok(())
}

#[cfg(test)]
pub async fn run(file: &str, out: Option<String>, opts: LatexExtractOptions) -> anyhow::Result<()> {
    run_legacy(file, out, opts).await
}

pub fn resolve_target_bib(
    tex_path: &Path,
    target_bib: Option<&str>,
    is_global: bool,
) -> anyhow::Result<PathBuf> {
    if let Some(f) = target_bib {
        Ok(PathBuf::from(f))
    } else if is_global {
        let main_bib = Config::get("main_bib").unwrap_or_default();
        if main_bib.is_empty() {
            if crate::config::is_nocfg() {
                anyhow::bail!(
                    "--nocfg ignores main_bib; pass the target with -o <file> or remove --nocfg."
                );
            }
            anyhow::bail!("main_bib is not configured. Run 'dider config set main <path>'");
        }
        Ok(PathBuf::from(main_bib))
    } else {
        Ok(tex_path.with_extension("bib"))
    }
}

#[cfg(test)]
pub(crate) const LEGACY_DEFAULT_OUTPUT: &str = "extracted.bib";

#[path = "extract_pipeline.rs"]
mod pipeline;
#[cfg(test)]
use pipeline::perform_extraction;
use pipeline::{
    backup_run_original, execute_embedded_bib_pipeline, execute_extraction_pipeline,
    resolve_sources_db, rollback_target_bib,
};

#[path = "extract_sources.rs"]
mod sources;
#[cfg(test)]
use sources::is_protected_bib;
pub(crate) use sources::{
    absolute_or_canonical, configured_source_bib, load_or_init_target_bib, same_path,
};
pub use sources::{is_target_main_bib, load_sources};

#[path = "extract_sync.rs"]
mod sync;
pub(crate) use sync::merge_all_headers;
pub(crate) use sync::{
    collect_cited_entries, dependency_keys, effective_cited_keys, sync_macros_and_preambles,
    sync_required_preambles,
};
#[cfg(test)]
use sync::{sync_keys_to_db, write_target_db};

#[path = "extract_latexmk.rs"]
mod latexmk;
pub use latexmk::is_latexmk_installed;
#[cfg(test)]
use latexmk::run_latexmk_once;

#[cfg(test)]
#[path = "extract_legacy.rs"]
mod legacy;
#[cfg(test)]
use legacy::run_legacy;

#[cfg(test)]
#[path = "extract_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "extract_guard_tests.rs"]
mod guard_tests;
