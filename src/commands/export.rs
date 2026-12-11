//! `dider bibfile export`: writes a bibliography as RIS or CSL-JSON, with
//! `@string` macros expanded and LaTeX converted to Unicode. The `.bib`
//! file itself is only read.

use crate::interchange::{ExportContext, Format, Work, entry_to_work};
use crate::models::BibDatabase;
use crate::shortcut_registry::ShortcutRegistry;
use std::path::Path;

pub fn run(bib_file: &str, format: Format, output: Option<&str>) -> anyhow::Result<()> {
    let db = crate::parser::load_bib_file(bib_file)?;
    let text = export_text(&db, format)?;
    let Some(output) = output else {
        print!("{text}");
        return Ok(());
    };
    // Resolve the output first (creating its directory), then compare
    // against the input: canonicalizing the raw output path would fail
    // for a not-yet-existing directory component such as
    // `newsub/../refs.bib`, letting the rewrite land on the input itself.
    let target = crate::commands::add::prepare_append_target(output)?;
    let input = crate::fs_utils::resolved_write_target(Path::new(bib_file))?;
    anyhow::ensure!(
        target != input,
        "output '{output}' is the bibliography being exported; choose another file"
    );
    crate::fs_utils::rewrite_with_backup(&target, text.as_bytes(), true)?;
    println!(
        "Exported {} entr{} to {}",
        db.len(),
        if db.len() == 1 { "y" } else { "ies" },
        crate::fs_utils::format_display_path(output)
    );
    Ok(())
}

/// The bibliography in `format`. Macros missing from both the file and the
/// configured shortcuts are exported as their names, with a warning.
pub fn export_text(db: &BibDatabase, format: Format) -> anyhow::Result<String> {
    let shortcuts = ShortcutRegistry::load(None);
    let ctx = ExportContext::new(db, &shortcuts, format == Format::CslJson);
    let works: Vec<Work> = db.iter().map(|e| entry_to_work(e, &ctx)).collect();
    let undefined = ctx.undefined_macros();
    if !undefined.is_empty() {
        eprintln!(
            "{}",
            crate::ui::warning(&format!(
                "undefined @string macro(s) exported by name: {}",
                undefined.join(", ")
            ))
        );
    }
    format.write(&works)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn export_writes_file_and_refuses_to_overwrite_the_input() {
        let dir = tempfile::tempdir().unwrap();
        let _mutex = crate::config::TEST_ENV_MUTEX.lock().await;
        let _env = crate::config::TestEnvGuard::set("DIDER_CONFIG_DIR", dir.path());
        let bib = dir.path().join("refs.bib");
        let original = "@string{IPL = {Inform. Process. Lett.}}\n\
            @article{a-t-20, author = {Doe, Jane}, title = {T}, journal = IPL, year = 2020}\n";
        std::fs::write(&bib, original).unwrap();
        let bib_str = bib.to_str().unwrap();

        let out = dir.path().join("sub/refs.json");
        run(bib_str, Format::CslJson, Some(out.to_str().unwrap())).unwrap();
        let json = std::fs::read_to_string(&out).unwrap();
        assert!(json.contains("\"container-title\": \"Inform. Process. Lett.\""));
        assert!(json.contains("\"id\": \"a-t-20\""));

        let ris = dir.path().join("refs.ris");
        run(bib_str, Format::Ris, Some(ris.to_str().unwrap())).unwrap();
        let text = std::fs::read_to_string(&ris).unwrap();
        assert!(text.starts_with("TY  - JOUR\r\nID  - a-t-20\r\nAU  - Doe, Jane\r\n"));

        assert!(run(bib_str, Format::Ris, Some(bib_str)).is_err());
        assert_eq!(std::fs::read_to_string(&bib).unwrap(), original);
    }

    #[tokio::test]
    async fn export_refuses_output_resolving_to_input_via_new_subdir() {
        let dir = tempfile::tempdir().unwrap();
        let _mutex = crate::config::TEST_ENV_MUTEX.lock().await;
        let _env = crate::config::TestEnvGuard::set("DIDER_CONFIG_DIR", dir.path());
        let bib = dir.path().join("refs.bib");
        let original = "@article{a, author = {Doe, Jane}, title = {T}, year = 2020}\n";
        std::fs::write(&bib, original).unwrap();
        // `newsub` does not exist yet, so the raw output path cannot be
        // canonicalized; it still resolves onto the input file.
        let out = dir.path().join("newsub/../refs.bib");
        let err = run(
            bib.to_str().unwrap(),
            Format::Ris,
            Some(out.to_str().unwrap()),
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("bibliography being exported"), "{err}");
        assert_eq!(std::fs::read_to_string(&bib).unwrap(), original);
    }

    #[tokio::test]
    async fn export_of_an_empty_bibliography() {
        let dir = tempfile::tempdir().unwrap();
        let _mutex = crate::config::TEST_ENV_MUTEX.lock().await;
        let _env = crate::config::TestEnvGuard::set("DIDER_CONFIG_DIR", dir.path());
        let bib = dir.path().join("empty.bib");
        std::fs::write(&bib, "@string{unused = {Never Referenced}}\n").unwrap();
        let bib_str = bib.to_str().unwrap();
        let json_out = dir.path().join("empty.json");
        run(bib_str, Format::CslJson, Some(json_out.to_str().unwrap())).unwrap();
        assert_eq!(std::fs::read_to_string(&json_out).unwrap(), "[]\n");
        let ris_out = dir.path().join("empty.ris");
        run(bib_str, Format::Ris, Some(ris_out.to_str().unwrap())).unwrap();
        assert_eq!(std::fs::read_to_string(&ris_out).unwrap(), "");
    }
}
