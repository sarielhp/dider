//! Legacy `dider latex extract`: pulls the cited entries (with their
//! parents and required macros) out of the configured main bibliography
//! into a standalone file. Child module of `commands::extract`.

use super::pipeline::auto_enrich_missing_entries;
use super::sources::{is_target_main_bib, load_main_bib};
use super::sync::{collect_cited_entries, effective_cited_keys, sync_macros_and_preambles};
use super::{ExtractOptions, LEGACY_DEFAULT_OUTPUT, LatexExtractOptions, run_extract};
use crate::config::Config;
use crate::formatter;
use crate::latex_parser::LatexParser;
use std::path::{Path, PathBuf};

pub(crate) async fn run_legacy(
    file: &str,
    out: Option<String>,
    opts: LatexExtractOptions,
) -> anyhow::Result<()> {
    if file.is_empty() {
        anyhow::bail!("Usage: dider latex extract <file.tex> [-o <out.bib>]");
    }

    let tex_path = Path::new(file);
    if !tex_path.exists() {
        anyhow::bail!("LaTeX document not found: {}", tex_path.display());
    }

    let out_path = PathBuf::from(out.as_deref().unwrap_or(LEGACY_DEFAULT_OUTPUT));
    if super::sources::same_path(&out_path, tex_path) {
        anyhow::bail!(
            "Refusing to overwrite the LaTeX file {} with -o; choose another file",
            tex_path.display()
        );
    }
    if is_target_main_bib(&out_path)? {
        anyhow::bail!(
            "Refusing to overwrite the configured main bibliography: {}",
            out_path.display()
        );
    }

    if crate::latex_bib_extractor::has_thebibliography(tex_path)? {
        // An embedded bibliography is converted locally: no resolver or
        // enrichment traffic unless requested through `bibfile extract`.
        let embedded_opts = ExtractOptions {
            no_compile: true,
            no_enrich: true,
            offline: true,
            no_ai: true,
            ..ExtractOptions::default()
        };
        let out_str = out_path.to_str().ok_or_else(|| {
            anyhow::anyhow!("Output path is not valid UTF-8: {}", out_path.display())
        })?;
        run_extract(file, &[], Some(out_str), embedded_opts).await?;
        println!(
            "Verify the converted entries against registries with: dider clean audit {out_str}"
        );
        return Ok(());
    }

    let (_main_path, main_bib) = load_main_bib()?;
    let keys = effective_cited_keys(LatexParser::extract_citations(tex_path)?, &main_bib);

    let (mut extracted_bib, missing) = collect_cited_entries(&keys, &main_bib);
    // Say when a cited key only resolved through a former-key comment or
    // a case difference, so the rename does not pass unnoticed.
    let main_map = main_bib.key_map();
    for key in &keys {
        if let Some(&entry) = main_map.get(key.as_str())
            && entry.key != *key
        {
            let via_former = entry
                .former_keys
                .iter()
                .any(|former| former.trim().to_lowercase() == key.trim().to_lowercase());
            let note = if via_former {
                format!(
                    "Citation key '{key}' resolved via former-key comment to '{}.'",
                    entry.key
                )
            } else {
                format!(
                    "Citation key '{key}' matches entry '{}' (keys are case-insensitive).",
                    entry.key
                )
            };
            eprintln!("{}", crate::ui::warning(&note));
        }
    }
    for key in &missing {
        eprintln!(
            "{}",
            crate::ui::warning(&format!("Key {} not found in main bibliography.", key))
        );
    }
    let count = extracted_bib.entries.len();

    let config = Config::load();
    if !opts.no_enrich && !opts.offline && config.auto_enrich {
        auto_enrich_missing_entries(&mut extracted_bib, &config).await;
    }
    extracted_bib.macros = extracted_bib.required_macros(&main_bib.macros);
    // The formatter writes venue literals matching the shortcuts registry
    // as bare macro names; pull those definitions (transitively) in too,
    // so the extracted file stays self-contained.
    let shortcuts = crate::shortcut_registry::ShortcutRegistry::load(None);
    extracted_bib.resolve_macros_from_shortcuts(&shortcuts, Some(&main_bib));
    sync_macros_and_preambles(&main_bib, &mut extracted_bib);

    let formatted = formatter::format_bibliography(&extracted_bib);
    crate::fs_utils::backup_before_rewrite(&out_path, formatted.as_bytes())?;
    crate::fs_utils::replace_atomically(&out_path, formatted.as_bytes())?;
    println!(
        "Extracted {} entries to {}.",
        count,
        crate::fs_utils::format_display_path(&out_path)
    );
    Ok(())
}
