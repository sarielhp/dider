use crate::config::Config;
use crate::latex_parser::LatexParser;

use std::path::Path;

pub async fn run(file: &str, bib_arg: Option<String>) -> anyhow::Result<()> {
    if file.is_empty() {
        anyhow::bail!("Usage: dider latex check <file.tex> [--bib local.bib]");
    }

    let tex_path = Path::new(file);
    if !tex_path.exists() {
        anyhow::bail!("LaTeX document not found: {}", tex_path.display());
    }

    let bib_path = match bib_arg {
        Some(b) => b,
        None => {
            if !Config::exists() {
                anyhow::bail!("Configuration file does not exist. Run \"dider config init\".");
            }
            let p = Config::get("main_bib").unwrap_or_default();
            if p.is_empty() {
                eprintln!(
                    "{}",
                    crate::ui::hint("Run \"dider config set main <path>\" or pass --bib.")
                );
                anyhow::bail!("main_bib not configured.");
            }
            p
        }
    };

    let keys = LatexParser::extract_keys(tex_path)?;
    if keys.is_empty() {
        eprintln!(
            "{}",
            crate::ui::warning(&format!("No citations found in {}", tex_path.display()))
        );
    }

    let bib = crate::parser::load_bib_file(&bib_path)
        .map_err(|e| anyhow::anyhow!("Failed to parse bib file: {:#}", e))?;

    let total_keys = keys.len();
    let existing_keys = bib.key_set();
    let missing: Vec<String> = keys
        .into_iter()
        .filter(|k| !existing_keys.contains(k.as_str()))
        .collect();

    if !missing.is_empty() {
        println!("Found {} missing citations:", missing.len());
        for m in &missing {
            println!("  - {}", m);
        }
        anyhow::bail!("{} citation(s) missing from {}", missing.len(), bib_path);
    }

    println!(
        "All {} citations are present in the bibliography.",
        total_keys
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_check_citations_missing_file_fails() {
        let result = run("nonexistent_manuscript.tex", Some("dummy.bib".to_string())).await;
        assert!(result.is_err());
        assert!(
            result
                .unwrap_err()
                .to_string()
                .contains("LaTeX document not found")
        );
    }
}
