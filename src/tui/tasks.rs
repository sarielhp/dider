//! Curated task-first workflows for Tab 1 ("Local Paper & Tasks").

use crate::tui::model::{
    CommandSpec, FieldKind, FieldSpec, FieldValue, FileFilter, root_policy_fields,
};
use crate::tui::workspace::LocalWorkspace;

const KEY_STYLES: &[&str] = &["", "specs", "bbt", "alpha", "author_year", "emacs"];

/// Builds the ordered list of curated tasks pre-filled from `ws`.
pub fn build_tasks(ws: &LocalWorkspace) -> Vec<CommandSpec> {
    let mut tasks = Vec::new();
    tasks.extend(quick_action_tasks(ws));
    tasks.extend(local_paper_check_tasks(ws));
    tasks.extend(local_paper_transform_tasks(ws));
    tasks.extend(pdf_tasks(ws));
    tasks.extend(library_entry_tasks(ws));
    tasks.extend(library_exchange_tasks(ws));
    tasks.extend(recovery_and_setup_tasks(ws));
    tasks
}

fn task(
    group: &str,
    title: &str,
    path: &[&str],
    summary: &str,
    mut fields: Vec<FieldSpec>,
) -> CommandSpec {
    fields.extend(root_policy_fields());
    let path_vec: Vec<String> = path.iter().map(|s| (*s).to_string()).collect();
    let long_help = crate::tui::task_docs::command_guide(&path_vec)
        .unwrap_or(summary)
        .to_string();
    CommandSpec {
        group: group.to_string(),
        title: title.to_string(),
        path: path_vec,
        summary: summary.to_string(),
        long_help,
        fields,
    }
}

fn field_file(
    id: &str,
    label: &str,
    help: &str,
    flag: Option<&str>,
    required: bool,
    filter: FileFilter,
    default: Option<String>,
) -> FieldSpec {
    FieldSpec {
        id: id.to_string(),
        label: label.to_string(),
        help: help.to_string(),
        flag: flag.map(ToString::to_string),
        required,
        multi_word: false,
        is_root_policy: false,
        kind: FieldKind::FilePicker(filter),
        default_value: FieldValue::Text(default.unwrap_or_default()),
        empty_hint: None,
    }
}

fn field_bool(id: &str, label: &str, help: &str, flag: &str, default: bool) -> FieldSpec {
    FieldSpec {
        id: id.to_string(),
        label: label.to_string(),
        help: help.to_string(),
        flag: Some(flag.to_string()),
        required: false,
        multi_word: false,
        is_root_policy: false,
        kind: FieldKind::Bool,
        default_value: FieldValue::Bool(default),
        empty_hint: None,
    }
}

fn field_text(
    id: &str,
    label: &str,
    help: &str,
    flag: Option<&str>,
    required: bool,
    multi_word: bool,
    default: &str,
) -> FieldSpec {
    FieldSpec {
        id: id.to_string(),
        label: label.to_string(),
        help: help.to_string(),
        flag: flag.map(ToString::to_string),
        required,
        multi_word,
        is_root_policy: false,
        kind: FieldKind::Text,
        default_value: FieldValue::Text(default.to_string()),
        empty_hint: None,
    }
}

fn field_choice(
    id: &str,
    label: &str,
    help: &str,
    flag: &str,
    options: &[&str],
    default: &str,
) -> FieldSpec {
    FieldSpec {
        id: id.to_string(),
        label: label.to_string(),
        help: help.to_string(),
        flag: Some(flag.to_string()),
        required: false,
        multi_word: false,
        is_root_policy: false,
        kind: FieldKind::Choice(options.iter().map(|s| (*s).to_string()).collect()),
        default_value: FieldValue::Text(default.to_string()),
        empty_hint: None,
    }
}

fn bib_pos(ws: &LocalWorkspace, help: &str) -> FieldSpec {
    let d = ws.default_file(FileFilter::Bib);
    field_file("file", "Bibliography", help, None, true, FileFilter::Bib, d)
}

fn tex_pos(ws: &LocalWorkspace) -> FieldSpec {
    let d = ws.default_file(FileFilter::Tex);
    field_file(
        "file",
        "LaTeX file",
        "Manuscript .tex file",
        None,
        true,
        FileFilter::Tex,
        d,
    )
}

fn bib_opt(ws: &LocalWorkspace, flag: &str, required: bool, help: &str) -> FieldSpec {
    let d = ws.default_file(FileFilter::Bib);
    let label = format!("Bibliography ({flag})");
    field_file(
        "bib",
        &label,
        help,
        Some(flag),
        required,
        FileFilter::Bib,
        d,
    )
}

fn latex_bib_opt(ws: &LocalWorkspace, help: &str) -> FieldSpec {
    let (d, empty_hint) = if ws.primary_tex_has_declared_bib {
        (None, ws.declared_bib_hint())
    } else if let Some(local) = ws.default_file(FileFilter::Bib) {
        (Some(local), None)
    } else {
        (None, ws.main_bib_hint())
    };
    let mut spec = field_file(
        "bib",
        "Bibliography (-b)",
        help,
        Some("-b"),
        false,
        FileFilter::Bib,
        d,
    );
    spec.empty_hint = empty_hint;
    spec
}

fn pdf_pos(ws: &LocalWorkspace, help: &str) -> FieldSpec {
    let d = ws.default_file(FileFilter::Pdf);
    field_file("pdf", "PDF file", help, None, true, FileFilter::Pdf, d)
}

fn out_opt(help: &str) -> FieldSpec {
    field_text(
        "out",
        "Output file (-o)",
        help,
        Some("-o"),
        false,
        false,
        "",
    )
}

fn in_place_opt(label: &str) -> FieldSpec {
    field_bool(
        "in_place",
        label,
        "Rewrite the input file in place (creates an atomic <file>.bak backup reversible via Undo). Without -i or -o, output is previewed on stdout.",
        "-i",
        false,
    )
}

fn no_backup_opt() -> FieldSpec {
    field_bool(
        "no_backup",
        "No backup (--no-backup)",
        "Skip creating a <file>.bak backup when writing -i or -o. Undo will not be available for that write.",
        "--no-backup",
        false,
    )
}

fn strip_junk_opt() -> FieldSpec {
    field_bool(
        "strip_junk",
        "Strip junk fields",
        "Remove non-standard crawler metadata fields (timestamp, biburl, bibsource, owner, date-added, etc.).",
        "--strip-junk-fields",
        false,
    )
}

fn json_opt() -> FieldSpec {
    field_bool(
        "json",
        "JSON report (--json)",
        "Emit one machine-readable JSON report on stdout instead of formatted text (stdout carries JSON only).",
        "--json",
        false,
    )
}

fn no_enrich_opt() -> FieldSpec {
    field_bool(
        "no_enrich",
        "Skip auto-enrich",
        "Skip querying external APIs to fill missing metadata fields (faster, fully local when combined with --offline).",
        "--no-enrich",
        false,
    )
}

fn key_style_opt() -> FieldSpec {
    field_choice(
        "key_style",
        "Key style",
        "Override key style",
        "--key-style",
        KEY_STYLES,
        "",
    )
}

fn quick_action_tasks(ws: &LocalWorkspace) -> Vec<CommandSpec> {
    vec![
        task(
            "Quick Actions",
            "Audit paper bibliography",
            &["clean", "audit"],
            "Verify DOIs/arXiv IDs, hallucinations, and retractions (preview default).",
            vec![
                bib_pos(ws, "Path to .bib file to audit"),
                in_place_opt("Write in place (-i)"),
                out_opt("Write the triaged/audited bibliography to another file (clears -i)."),
                field_bool(
                    "reset",
                    "Reset & re-audit (-r)",
                    "Strip prior dider_audit stamps and re-audit all entries from scratch.",
                    "-r",
                    false,
                ),
                strip_junk_opt(),
                no_backup_opt(),
                json_opt(),
            ],
        ),
        task(
            "Quick Actions",
            "Re-key paper .bib & \\cite tags",
            &["latex", "rekey"],
            "Atomically re-key the paper's .bib and rewrite \\cite in .tex files.",
            vec![
                tex_pos(ws),
                latex_bib_opt(
                    ws,
                    "Explicit .bib override. Leave blank to auto-use declared bibliography files.",
                ),
                field_bool(
                    "tex_only",
                    "TeX only (--tex-only)",
                    "Only rewrite \\cite keys in .tex files to match an already re-keyed .bib (clears --key-style).",
                    "--tex-only",
                    false,
                ),
                field_bool(
                    "dry_run",
                    "Dry run (-c)",
                    "Preview old -> new key mappings without modifying any files.",
                    "-c",
                    false,
                ),
                key_style_opt(),
                no_backup_opt(),
            ],
        ),
    ]
}

fn local_paper_check_tasks(ws: &LocalWorkspace) -> Vec<CommandSpec> {
    vec![
        task(
            "Local Paper: Check",
            "Preflight paper (all-in-one check)",
            &["latex", "preflight"],
            "Citations, extract, lint, and registry audit (read-only PASS/FAIL).",
            vec![
                tex_pos(ws),
                latex_bib_opt(
                    ws,
                    "Explicit .bib override. Leave blank to auto-use all \\bibliography/\\addbibresource files declared in the .tex (or main_bib).",
                ),
                out_opt(
                    "Optional path to save the minimal extracted .bib (saves .bak). Leave blank for read-only check.",
                ),
                field_bool(
                    "no_audit",
                    "Skip audit (--no-audit)",
                    "Skip online registry audit (still checks citations, lint, and any previously recorded retractions).",
                    "--no-audit",
                    false,
                ),
            ],
        ),
        task(
            "Local Paper: Check",
            "Check LaTeX \\cite keys",
            &["latex", "check"],
            "Verify every \\cite key in the paper exists in the bibliography.",
            vec![
                tex_pos(ws),
                latex_bib_opt(
                    ws,
                    "Explicit .bib override. Leave blank to auto-use all \\bibliography/\\addbibresource files declared in the .tex.",
                ),
                json_opt(),
            ],
        ),
        task(
            "Local Paper: Check",
            "Extract minimal paper .bib",
            &["latex", "extract"],
            "Extract cited entries (plus \\nocite{*}, crossrefs, macros).",
            vec![
                tex_pos(ws),
                out_opt(
                    "Target .bib file (defaults to <tex>.bib; refuses to overwrite the .tex file).",
                ),
                field_bool(
                    "prune",
                    "Prune (--prune)",
                    "Remove uncited entries from the target .bib (refused on configured main_bib).",
                    "--prune",
                    false,
                ),
                field_bool(
                    "compile",
                    "Compile (--compile)",
                    "Run latexmk after extraction to verify the paper compiles cleanly.",
                    "--compile",
                    false,
                ),
                no_enrich_opt(),
            ],
        ),
        task(
            "Local Paper: Check",
            "Lint paper .bib",
            &["clean", "lint"],
            "Strict structural, syntactic, duplicate, macro, and venue validation.",
            vec![bib_pos(ws, "Path to .bib file to lint"), json_opt()],
        ),
    ]
}

fn local_paper_transform_tasks(ws: &LocalWorkspace) -> Vec<CommandSpec> {
    vec![
        task(
            "Local Paper: Clean",
            "Fix & heal paper .bib",
            &["clean", "fix"],
            "Repair syntax, resolve macros, convert Unicode, brace titles, dedup.",
            vec![
                bib_pos(ws, "Path to .bib file to fix"),
                in_place_opt("Write in place (-i)"),
                out_opt("Write repaired bibliography to another file (clears -i)."),
                strip_junk_opt(),
                no_backup_opt(),
            ],
        ),
        task(
            "Local Paper: Clean",
            "Enrich missing metadata",
            &["clean", "enrich"],
            "Query DBLP, Crossref, arXiv, OpenAlex, web search, and Gemini.",
            vec![
                bib_pos(ws, "Path to .bib file to enrich"),
                in_place_opt("Write in place (-i)"),
                out_opt("Write enriched bibliography to another file (clears -i)."),
                field_choice(
                    "tiers",
                    "Tiers (--tiers)",
                    "1=direct APIs, 2=web search DOI discovery, 3=Gemini AI disambiguation.",
                    "--tiers",
                    &["", "1", "1,2", "1,2,3"],
                    "",
                ),
                field_bool(
                    "overwrite",
                    "Overwrite (--overwrite)",
                    "Replace existing field values instead of only filling missing ones.",
                    "--overwrite",
                    false,
                ),
                no_backup_opt(),
            ],
        ),
        task(
            "Local Paper: Clean",
            "Format & standardize keys",
            &["clean", "format"],
            "Align fields at column 15, sort canonically, and optionally re-key.",
            vec![
                bib_pos(ws, "Path to .bib file to format"),
                in_place_opt("Write in place (-i)"),
                out_opt("Write formatted bibliography to another file (clears -i)."),
                field_bool(
                    "rekey",
                    "Re-key (--rekey)",
                    "Standardize citation keys according to key style (keeps former-key comments).",
                    "--rekey",
                    false,
                ),
                key_style_opt(),
                no_backup_opt(),
            ],
        ),
        task(
            "Local Paper: Clean",
            "Find companion versions",
            &["clean", "versions"],
            "Discover missing journal/conf/book/arXiv manifestations.",
            vec![
                bib_pos(ws, "Path to .bib file to scan"),
                in_place_opt("Append in place (-i)"),
                out_opt("Append companion versions to another file (clears -i)."),
                no_backup_opt(),
                no_enrich_opt(),
            ],
        ),
    ]
}

fn pdf_tasks(ws: &LocalWorkspace) -> Vec<CommandSpec> {
    vec![
        task(
            "PDF Tools",
            "Extract & audit PDF references",
            &["pdf", "refs"],
            "Extract cited references from a PDF paper and optionally audit them.",
            vec![
                pdf_pos(ws, "Paper PDF to extract references from"),
                field_bool(
                    "audit",
                    "Audit refs (--audit)",
                    "Audit authenticity",
                    "--audit",
                    true,
                ),
                out_opt("Output .bib path (or - for stdout)"),
                field_bool(
                    "main",
                    "Sync main_bib (--main)",
                    "Sync verified entries",
                    "--main",
                    false,
                ),
                field_bool(
                    "force_ocr",
                    "Force OCR (--force-ocr)",
                    "300 DPI OCR on tail pages",
                    "--force-ocr",
                    false,
                ),
            ],
        ),
        task(
            "PDF Tools",
            "Extract BibTeX from PDF",
            &["pdf", "cite"],
            "Extract BibTeX metadata from a digital or scanned PDF paper.",
            vec![
                pdf_pos(ws, "Paper PDF to cite"),
                field_bool(
                    "versions",
                    "Pick version (--versions)",
                    "Choose version interactively",
                    "--versions",
                    false,
                ),
                field_bool(
                    "single",
                    "Single best (--single)",
                    "Emit only the best version",
                    "--single",
                    false,
                ),
                out_opt("Append entry to .bib file"),
            ],
        ),
        task(
            "PDF Tools",
            "Download PDFs for .bib entries",
            &["pdf", "fetch"],
            "Download open-access PDFs for every entry into a target directory.",
            vec![
                bib_pos(ws, "Path to .bib file"),
                field_text(
                    "target",
                    "Target dir",
                    "Directory for downloaded PDFs",
                    None,
                    true,
                    false,
                    "pdfs",
                ),
                field_bool(
                    "overwrite",
                    "Overwrite (--overwrite)",
                    "Overwrite existing PDFs",
                    "--overwrite",
                    false,
                ),
            ],
        ),
    ]
}

fn library_entry_tasks(ws: &LocalWorkspace) -> Vec<CommandSpec> {
    vec![
        task(
            "Library & Exchange",
            "Add paper by DOI / arXiv / URL",
            &["bib", "add"],
            "Fetch canonical metadata by DOI, arXiv ID, zbMATH ID, or URL.",
            vec![
                field_text(
                    "source",
                    "DOI / arXiv / URL",
                    "Paper identifier or URL",
                    None,
                    true,
                    false,
                    "",
                ),
                bib_opt(ws, "-f", false, "Target .bib (defaults to main_bib)"),
                no_enrich_opt(),
            ],
        ),
        task(
            "Library & Exchange",
            "Pull keys from main_bib",
            &["bib", "pull"],
            "Copy citation keys and venue macros from main_bib into target .bib.",
            vec![
                field_text(
                    "keys",
                    "Citation keys",
                    "Space-separated keys from main_bib",
                    None,
                    true,
                    true,
                    "",
                ),
                bib_opt(ws, "-f", true, "Target .bib file"),
                no_enrich_opt(),
            ],
        ),
        task(
            "Library & Exchange",
            "Search bibliography",
            &["bib", "find"],
            "Search entries by key, author, title, or year.",
            vec![
                field_text(
                    "query",
                    "Query terms",
                    "Space-separated search terms",
                    None,
                    true,
                    true,
                    "",
                ),
                bib_opt(ws, "-f", false, "Search file (defaults to main_bib)"),
            ],
        ),
        task(
            "Library & Exchange",
            "Bibliography coverage stats",
            &["bib", "stats"],
            "Show entry counts, DOI/URL coverage, and entry-type breakdown.",
            vec![
                bib_opt(ws, "-f", false, "Analyze file (defaults to main_bib)"),
                json_opt(),
            ],
        ),
    ]
}

fn library_exchange_tasks(ws: &LocalWorkspace) -> Vec<CommandSpec> {
    vec![
        task(
            "Library & Exchange",
            "Merge bibliographies",
            &["bib", "merge"],
            "Merge entries from a source .bib into -f target or main_bib.",
            vec![
                bib_pos(ws, "Source .bib file to merge from"),
                field_file(
                    "file",
                    "Target bib (-f)",
                    "Target .bib (defaults to main_bib)",
                    Some("-f"),
                    false,
                    FileFilter::Bib,
                    None,
                ),
                field_bool(
                    "verified_only",
                    "Verified only",
                    "Only verified/manual entries",
                    "--verified-only",
                    false,
                ),
                no_enrich_opt(),
            ],
        ),
        task(
            "Library & Exchange",
            "Import RIS / CSL-JSON",
            &["bib", "import"],
            "Convert RIS or CSL-JSON exports into clean BibTeX entries.",
            vec![
                field_file(
                    "input",
                    "Input file",
                    "Path to .ris or .json file",
                    None,
                    true,
                    FileFilter::Any,
                    None,
                ),
                bib_opt(ws, "-f", false, "Target .bib (defaults to main_bib)"),
                no_enrich_opt(),
            ],
        ),
        task(
            "Library & Exchange",
            "Export RIS / CSL-JSON",
            &["bib", "export"],
            "Export a bibliography as CSL-JSON or RIS with macros expanded.",
            vec![
                bib_pos(ws, "Path to .bib file to export"),
                field_choice(
                    "format",
                    "Format (--format)",
                    "Output format",
                    "--format",
                    &["csl-json", "ris"],
                    "csl-json",
                ),
                out_opt("Write output to file (default: stdout)"),
            ],
        ),
        task(
            "Library & Exchange",
            "Manually attest citations",
            &["clean", "verify"],
            "Mark un-indexable citations as dider_audit = {MANUAL}.",
            vec![
                field_text(
                    "keys",
                    "Citation keys",
                    "Space-separated keys",
                    None,
                    true,
                    true,
                    "",
                ),
                bib_opt(ws, "-f", false, "Target .bib (defaults to main_bib)"),
                field_text(
                    "note",
                    "Note (--note)",
                    "Optional verification note",
                    Some("--note"),
                    false,
                    false,
                    "",
                ),
            ],
        ),
    ]
}

fn recovery_and_setup_tasks(ws: &LocalWorkspace) -> Vec<CommandSpec> {
    let bak = ws.default_file(FileFilter::BakTarget);
    vec![
        task(
            "Recovery & Setup",
            "Undo last rewrite (.bak)",
            &["undo"],
            "Atomically swap a file with its <file>.bak backup (reversible).",
            vec![field_file(
                "file",
                "File to restore",
                "Target file with a .bak backup",
                None,
                true,
                FileFilter::BakTarget,
                bak,
            )],
        ),
        task(
            "Recovery & Setup",
            "Show configuration",
            &["config", "show"],
            "Display active global and project-local configuration settings.",
            vec![],
        ),
        task(
            "Recovery & Setup",
            "Initialize configuration",
            &["config", "init"],
            "Create default config and inspect external tools.",
            vec![],
        ),
        task(
            "Recovery & Setup",
            "Cache statistics",
            &["config", "cache", "stats"],
            "Show persistent SQLite query and OCR cache counts and size.",
            vec![],
        ),
    ]
}
