use crate::config::Config;
use crate::formatter;
use crate::key_generator::KeyGenerator;
use clap::Args;
use std::path::Path;

#[derive(Args, Debug, Clone)]
pub struct FormatArgs {
    #[arg(help = "Path to .bib file to format")]
    pub file: String,
    #[arg(
        short = 'i',
        long = "in-place",
        conflicts_with = "output",
        help = "Overwrite the input file in place"
    )]
    pub in_place: bool,
    #[arg(short = 'o', long = "output", help = "Write output to specified file")]
    pub output: Option<String>,
    #[arg(long = "no-backup", help = "Skip creating .bak file")]
    pub no_backup: bool,
    #[arg(
        long = "rekey",
        help = "Rewrite keys (overrides config)",
        long_help = "Rewrite BibTeX entry keys (overrides config) and record '% former-key:' comments",
        conflicts_with = "no_rekey"
    )]
    pub rekey: bool,
    #[arg(
        long = "no-rekey",
        help = "Preserve keys (overrides config)",
        long_help = "Preserve BibTeX entry keys (overrides config)"
    )]
    pub no_rekey: bool,
    #[arg(
        long = "key-style",
        help = "Key style (specs, bbt, alpha, ...)",
        long_help = "Key style to use (specs, bbt, alpha, author_year, emacs, or custom pattern)"
    )]
    pub key_style: Option<String>,
}

#[derive(Debug, Clone)]
pub enum FormatDestination {
    InPlace { no_backup: bool },
    OutputFile { path: String, no_backup: bool },
    Stdout,
}

pub fn run(args: FormatArgs) -> anyhow::Result<()> {
    let FormatArgs {
        file,
        in_place,
        output,
        no_backup,
        rekey,
        no_rekey,
        key_style,
    } = args;
    let rewrite_opt = if rekey {
        Some(true)
    } else if no_rekey {
        Some(false)
    } else {
        None
    };

    let destination = if let Some(out) = output {
        FormatDestination::OutputFile {
            path: out,
            no_backup,
        }
    } else if in_place {
        FormatDestination::InPlace { no_backup }
    } else {
        FormatDestination::Stdout
    };

    run_format_file_dest(&file, destination, rewrite_opt, key_style)
}

#[cfg(test)]
pub fn run_format_file(
    file_path: &str,
    in_place: bool,
    rewrite_keys: Option<bool>,
    key_style: Option<String>,
) -> anyhow::Result<()> {
    let dest = if in_place {
        FormatDestination::InPlace { no_backup: false }
    } else {
        FormatDestination::Stdout
    };
    run_format_file_dest(file_path, dest, rewrite_keys, key_style)
}

pub fn run_format_file_dest(
    file_path: &str,
    destination: FormatDestination,
    rewrite_keys: Option<bool>,
    key_style: Option<String>,
) -> anyhow::Result<()> {
    let path = Path::new(file_path);
    if !path.exists() {
        anyhow::bail!("file not found: {}", file_path);
    }

    let resolved_path = crate::fs_utils::resolved_write_target(path)?;
    let is_in_place = matches!(destination, FormatDestination::InPlace { .. });
    let _lock = if is_in_place {
        Some(crate::fs_utils::lock_file_exclusive(&resolved_path)?)
    } else {
        None
    };

    let bib = crate::parser::load_bib_file(&resolved_path)
        .map_err(|e| anyhow::anyhow!("Failed to parse bib file: {:#}", e))?;

    let should_rewrite = rewrite_keys.unwrap_or_else(Config::rewrite_keys_enabled);
    let (output_bib, fix_log) = if should_rewrite {
        let style = key_style.unwrap_or_else(Config::key_style_resolved);
        KeyGenerator::rewrite_database(bib, &style)
    } else {
        (bib, Vec::new())
    };

    let formatted = formatter::format_bibliography(&output_bib);

    match destination {
        FormatDestination::InPlace { no_backup } => {
            if !no_backup {
                crate::fs_utils::backup_before_rewrite(&resolved_path, formatted.as_bytes())?;
            }
            write_in_place_formatted(file_path, &resolved_path, &formatted, &fix_log)?;
        }
        FormatDestination::OutputFile {
            path: out_file,
            no_backup,
        } => {
            let out_target = crate::fs_utils::prepare_output_target(Path::new(&out_file))?;
            if !no_backup {
                crate::fs_utils::backup_before_rewrite(&out_target, formatted.as_bytes())?;
            }
            crate::fs_utils::replace_atomically(&out_target, formatted.as_bytes())?;
            println!(
                "Formatted {} into {}.",
                crate::fs_utils::format_display_path(file_path),
                crate::fs_utils::format_display_path(out_file)
            );
            for l in &rename_lines(&fix_log) {
                println!("{l}");
            }
        }
        FormatDestination::Stdout => {
            formatter::print_bibtex(&formatted);
            for l in &rename_lines(&fix_log) {
                eprintln!("{l}");
            }
        }
    }

    Ok(())
}

fn write_in_place_formatted(
    file_path: &str,
    resolved_path: &Path,
    formatted: &str,
    fix_log: &[String],
) -> anyhow::Result<()> {
    crate::fs_utils::replace_atomically(resolved_path, formatted.as_bytes())?;
    println!("Formatted {} in place.", file_path);
    for l in &rename_lines(fix_log) {
        println!("{l}");
    }
    Ok(())
}

/// What renaming keys did ("old -> new" pairs), with the way to update
/// `\cite` commands; empty when no key changed.
pub(crate) fn rename_lines(fix_log: &[String]) -> Vec<String> {
    if fix_log.is_empty() {
        return Vec::new();
    }
    let mut lines = vec![format!(
        "Renamed {} citation key(s); old keys are kept as '% former-key:' lines. \
         Run 'dider latex rekey --tex-only <file.tex>' to update \\cite commands.",
        fix_log.len()
    )];
    lines.extend(fix_log.iter().take(10).map(|l| format!("  {l}")));
    if fix_log.len() > 10 {
        lines.push(format!("  ... and {} more", fix_log.len() - 10));
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_format_file_missing_is_error() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let err = run_format_file("/nonexistent/nope.bib", false, Some(false), None)
            .unwrap_err()
            .to_string();
        assert!(
            err.contains("file not found: /nonexistent/nope.bib"),
            "{err}"
        );
    }

    #[test]
    fn test_format_file_in_place_embeds_former_key_comments() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let temp_dir = tempfile::tempdir().unwrap();
        let bib_path = temp_dir.path().join("test.bib");
        let initial_content = "@article{oldkey,\n  title = {Literate Programming},\n  author = {Donald E. Knuth},\n  year = {1984}\n}\n";
        std::fs::write(&bib_path, initial_content).unwrap();

        let result = run_format_file(
            bib_path.to_str().unwrap(),
            true,
            Some(true),
            Some("specs".to_string()),
        );
        assert!(result.is_ok());

        let content = std::fs::read_to_string(&bib_path).unwrap();
        assert!(content.contains("% former-key: oldkey"));
        assert!(content.contains("@article{k-lp-84,"));

        assert!(
            !temp_dir.path().join(".fix_bibliography").exists(),
            ".fix_bibliography should not be created"
        );
        assert!(
            !temp_dir.path().join(".fix_bibliography.pending").exists(),
            ".fix_bibliography.pending should not be created"
        );
    }

    #[test]
    fn test_rename_lines_point_to_fix_keys() {
        assert!(rename_lines(&[]).is_empty());
        let log: Vec<String> = (0..12).map(|i| format!("k{i} -> n{i}")).collect();
        let lines = rename_lines(&log);
        assert!(lines[0].starts_with("Renamed 12 citation key(s)"));
        assert!(lines[0].contains("dider latex rekey --tex-only <file.tex>"));
        assert_eq!(lines[1], "  k0 -> n0");
        assert_eq!(lines.last().unwrap(), "  ... and 2 more");
    }

    #[test]
    fn test_format_cli_in_place_conflicts() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        use clap::Parser;

        #[derive(Parser, Debug)]
        struct Wrapper {
            #[command(flatten)]
            args: FormatArgs,
        }

        let res_io = Wrapper::try_parse_from(["test", "a.bib", "-i", "-o", "b.bib"]);
        assert!(res_io.is_err(), "'-i' and '-o' should conflict");
        assert!(Wrapper::try_parse_from(["test", "a.bib", "-i"]).is_ok());
        assert!(Wrapper::try_parse_from(["test", "a.bib", "-o", "b.bib"]).is_ok());
        assert!(Wrapper::try_parse_from(["test", "a.bib"]).is_ok());
    }

    #[test]
    fn test_format_file_default_stdout_preserves_file() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let temp_dir = tempfile::tempdir().unwrap();
        let bib_path = temp_dir.path().join("test.bib");
        let initial_content = "@article{oldkey,\n  title = {Unformatted},\n  year = {1984}\n}\n";
        std::fs::write(&bib_path, initial_content).unwrap();

        let res = run(FormatArgs {
            file: bib_path.to_str().unwrap().to_string(),
            in_place: false,
            output: None,
            no_backup: false,
            rekey: false,
            no_rekey: false,
            key_style: None,
        });
        assert!(res.is_ok());

        let content_after = std::fs::read_to_string(&bib_path).unwrap();
        assert_eq!(
            content_after, initial_content,
            "formatting without -i should not overwrite the file"
        );
    }

    /// `clean format <src> -o <out> [--no-backup] --no-rekey`.
    fn format_to_output(src: &Path, out: &Path, no_backup: bool) {
        run(FormatArgs {
            file: src.to_str().unwrap().to_string(),
            in_place: false,
            output: Some(out.to_str().unwrap().to_string()),
            no_backup,
            rekey: false,
            no_rekey: true,
            key_style: None,
        })
        .unwrap();
    }

    #[test]
    fn test_format_file_output_backup_respects_no_backup() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        let temp_dir = tempfile::tempdir().unwrap();
        let src = temp_dir.path().join("refs.bib");
        std::fs::write(&src, "@article{k,\n  title = {T},\n  year = {1984}\n}\n").unwrap();

        let out = temp_dir.path().join("out.bib");
        std::fs::write(&out, "old\n").unwrap();
        format_to_output(&src, &out, true);
        assert!(
            std::fs::read_to_string(&out)
                .unwrap()
                .contains("@article{k,")
        );
        assert!(!temp_dir.path().join("out.bib.bak").exists());

        let out2 = temp_dir.path().join("out2.bib");
        std::fs::write(&out2, "old\n").unwrap();
        format_to_output(&src, &out2, false);
        let bak = std::fs::read_to_string(temp_dir.path().join("out2.bib.bak")).unwrap();
        assert_eq!(bak, "old\n");
    }

    #[tokio::test]
    async fn test_format_file_output_creates_missing_parent_directory() {
        let _mutex = crate::config::TEST_ENV_MUTEX.lock().await;
        let temp_dir = tempfile::tempdir().unwrap();
        let _guard = crate::config::TestEnvGuard::set("DIDER_CONFIG_DIR", temp_dir.path());
        let src = temp_dir.path().join("refs.bib");
        std::fs::write(&src, "@article{k,\n  title = {T},\n  year = {1984}\n}\n").unwrap();
        let out = temp_dir.path().join("sub/dir/out.bib");
        run(FormatArgs {
            file: src.to_string_lossy().to_string(),
            in_place: false,
            output: Some(out.to_string_lossy().to_string()),
            no_backup: false,
            rekey: false,
            no_rekey: true,
            key_style: None,
        })
        .unwrap();
        assert!(
            std::fs::read_to_string(&out)
                .unwrap()
                .contains("@article{k,")
        );
    }

    #[tokio::test]
    async fn test_format_file_output_to_existing_directory_fails_without_writing() {
        let _mutex = crate::config::TEST_ENV_MUTEX.lock().await;
        let temp_dir = tempfile::tempdir().unwrap();
        let _guard = crate::config::TestEnvGuard::set("DIDER_CONFIG_DIR", temp_dir.path());
        let src = temp_dir.path().join("refs.bib");
        let original = "@article{k,\n  title = {T},\n  year = {1984}\n}\n";
        std::fs::write(&src, original).unwrap();
        let out_dir = temp_dir.path().join("outdir.bib");
        std::fs::create_dir(&out_dir).unwrap();
        for no_backup in [false, true] {
            let res = run(FormatArgs {
                file: src.to_string_lossy().to_string(),
                in_place: false,
                output: Some(out_dir.to_string_lossy().to_string()),
                no_backup,
                rekey: false,
                no_rekey: true,
                key_style: None,
            });
            assert!(res.is_err(), "no_backup={no_backup}");
            assert!(out_dir.is_dir());
            assert_eq!(std::fs::read_to_string(&src).unwrap(), original);
        }
    }

    #[test]
    fn test_format_cli_rekey_flags_conflict() {
        let _guard = crate::config::TEST_ENV_MUTEX.blocking_lock();
        use clap::Parser;
        #[derive(Parser, Debug)]
        struct Wrapper {
            #[command(flatten)]
            args: FormatArgs,
        }
        assert!(
            Wrapper::try_parse_from(["test", "a.bib", "--rekey", "--no-rekey"]).is_err(),
            "'--rekey' and '--no-rekey' are opposites and must conflict"
        );
    }
}
