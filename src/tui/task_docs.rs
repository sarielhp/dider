//! Detailed plain-English command and category guides for `dider tui`.

const COMMAND_GUIDES: &[(&[&str], &str)] = &[
    (
        &["latex", "preflight"],
        "Runs a read-only pre-submission check on a LaTeX paper by chaining four steps:\n\
         1. Citation check: follows \\input/\\include files and checks every \\cite key (and \\nocite{*}) against declared \\bibliography/\\addbibresource files (or -b, or main_bib). Missing keys fail; unused entries warn.\n\
         2. Minimal extract (in memory): collects cited entries, crossref/xdata parents, @string macros, and @preamble blocks.\n\
         3. Lint: checks syntax, duplicates, undefined macros, and venue rules. Errors fail.\n\
         4. Registry & retraction audit: verifies DOIs/arXiv IDs and Crossref/Retraction Watch notices. Fails on hallucinations, wrong DOIs, or retractions.\n\n\
         Files: never modifies .tex or source .bib files; writes only when -o is set (with .bak backup).\n\
         Network: queries registries unless --no-audit or --offline is set (still flags previously recorded retractions).\n\
         Exit: 0 on PASS, non-zero on FAIL.",
    ),
    (
        &["clean", "audit"],
        "Audits every entry in a .bib file for authenticity, mismatched metadata, and publisher notices:\n\
         - Normalizes syntax/entities and collapses exact duplicates before querying.\n\
         - Reuses prior dider_audit stamps (VERIFIED, UNVERIFIED, unfixed HALLUCINATION) without re-querying unless --reset (-r) is provided; transient unreachable failures and replaced identifiers are always re-checked.\n\
         - Checks declared DOIs and arXiv eprints against registries (including secondary eprints on DOI-verified and MANUAL entries). Flags missing/fabricated DOIs, mismatched titles, and disjoint authors.\n\
         - Checks Crossref / Retraction Watch for retractions, withdrawals, and corrections.\n\
         - Groups output into Verified, Historical (<1950), Unverified, and Hallucinations with %% dider-audit banners. Demotes bad DOIs/eprints to *_wrong without touching valid DOIs.\n\n\
         Files: preview on stdout by default. Use -i to rewrite in place (creates .bak) or -o <file>.\n\
         Network: queries APIs (and Gemini if enabled and --no-ai is off).\n\
         Exit: non-zero when hallucinations are detected (after printing the full report / --json).",
    ),
    (
        &["latex", "check"],
        "Checks that every citation key referenced by a LaTeX manuscript exists in its bibliography.\n\
         - Follows \\input and \\include files recursively and honors \\nocite{*}.\n\
         - Resolves declared \\bibliography/\\addbibresource files automatically unless -b overrides them (passing -b replaces all declared .bib files).\n\
         - Reports missing keys (error) and unused entries (warning when not checking shared main_bib).\n\n\
         Files: strictly read-only.\n\
         Network: none (fully offline).\n\
         Output/Exit: human report or --json; exits non-zero if any cited key is missing.",
    ),
    (
        &["latex", "extract"],
        "Extracts a self-contained minimal .bib containing only entries cited by a LaTeX manuscript (plus \\nocite{*}, transitive crossref/xdata parents, required @string macros, and @preamble blocks).\n\
         - Also converts embedded \\begin{thebibliography} blocks locally into standalone BibTeX.\n\
         - Refuses to overwrite the input .tex file or prune the configured main_bib.\n\
         - With --compile, runs latexmk afterward to verify the paper builds cleanly.\n\n\
         Files: writes to -o <file> (default: <tex>.bib), saving a .bak backup before overwriting.\n\
         Network: may auto-enrich missing fields unless --no-enrich or --offline is set.",
    ),
    (
        &["clean", "lint"],
        "Runs strict structural and semantic validation on a .bib file without modifying it:\n\
         - Dual-engine parse checks, unclosed delimiters, duplicate fields, and key collisions.\n\
         - Missing required fields (author, title, year, venue), undefined @string macros, and broken crossref/xdata links.\n\
         - Potential duplicate entries, malformed DOIs/arXiv IDs, and junk crawler metadata.\n\n\
         Files: strictly read-only.\n\
         Network: none (fully offline).\n\
         Output/Exit: grouped diagnostics or --json; exits non-zero on lint errors (warnings exit 0).",
    ),
    (
        &["clean", "fix"],
        "Repairs and normalizes a .bib file locally:\n\
         - Normalizes legacy entry syntax, parentheses, and HTML/Unicode entities to clean LaTeX.\n\
         - Resolves known venue macros against the shortcuts registry.\n\
         - Protects proper capitalization and hyphenated surnames in titles/authors.\n\
         - Removes empty fields, sorts @string/crossref dependencies safely, and deduplicates conservatively (rewriting crossref/xref/related pointers to the survivor).\n\n\
         Files: preview on stdout by default. Use -i (saves .bak) or -o <file>. Use --strip-junk-fields to remove fields like timestamp/biburl.\n\
         Network: none (fully offline).",
    ),
    (
        &["clean", "enrich"],
        "Fills missing bibliography metadata (DOI, pages, volume, venue, year, URL, ISBN) across three progressive tiers:\n\
         - Tier 1: direct APIs (DBLP, local DBLP mirror if installed, Crossref, arXiv DataCite, OpenAlex) in deterministic merge order.\n\
         - Tier 2: web search (DuckDuckGo Lite) to discover candidate DOIs without API keys.\n\
         - Tier 3: Gemini AI reasoning for informal titles/variants (verified against doi.org).\n\
         Conflicting candidate values are preserved as <field>_alt instead of silently overwriting.\n\n\
         Files: preview on stdout by default. Use -i (saves .bak) or -o <file>. --overwrite replaces existing fields.\n\
         Network: queries online APIs according to --tiers, --offline, and --no-ai.",
    ),
    (
        &["clean", "format"],
        "Reformats a .bib file into canonical dider style:\n\
         - Aligns field names at column 15, orders fields canonically, and sorts entries/macros/crossrefs cleanly.\n\
         - With --rekey (or --key-style), standardizes citation keys following SPECS.md (or bbt/alpha/author_year/emacs) while preserving former-key comments.\n\n\
         Files: preview on stdout by default. Use -i (saves .bak) or -o <file>.\n\
         Network: none (fully offline).",
    ),
    (
        &["latex", "rekey"],
        "Standardizes citation keys across both a paper's .bib file and all \\cite* commands in its .tex files atomically.\n\
         - Follows \\input and \\include files recursively.\n\
         - Use -c (dry run) first to preview every old -> new key mapping before touching files.\n\
         - Use --tex-only to rewrite \\cite tags to match keys already updated in the .bib file (e.g. via former-key comments).\n\n\
         Files: updates .bib and .tex files in place with .bak backups (unless --no-backup or -c).\n\
         Network: none (fully offline).",
    ),
    (
        &["clean", "versions"],
        "Searches Crossref and DBLP for companion publication versions of entries in a .bib file (e.g. finding the journal or conference counterpart of an arXiv preprint, or a book chapter/updated edition).\n\
         - Appends newly discovered manifestations without deleting existing entries.\n\n\
         Files: preview on stdout by default. Use -i (saves .bak) or -o <file>.\n\
         Network: queries Crossref/DBLP (and auto-enriches unless --no-enrich or --offline is set).",
    ),
    (
        &["pdf", "refs"],
        "Extracts the cited-references section from a paper PDF, parses each citation, resolves metadata against registries, and optionally audits authenticity (--audit, on by default).\n\
         - Uses digital text extraction first; falls back to 300 DPI OCR on tail pages (or force it with --force-ocr).\n\
         - Emits a structured BibTeX list plus a hallucination/integrity summary.\n\
         - With --main, syncs verified entries into the configured main_bib.\n\n\
         Files: writes to -o <file> (or stdout when omitted / '-').\n\
         Network: queries registries unless --offline is set.",
    ),
    (
        &["pdf", "cite"],
        "Extracts bibliographic metadata for a single PDF paper (from embedded text, DOI/arXiv IDs, or OCR for scans) and produces clean BibTeX.\n\
         - Resolves canonical venue/author/year fields from registries.\n\
         - --versions lists companion versions interactively; --single emits only the best match.\n\n\
         Files: prints BibTeX to stdout by default, or appends to -o <file> (with .bak backup).\n\
         Network: queries registries unless --offline is set.",
    ),
    (
        &["pdf", "fetch"],
        "Resolves and downloads open-access full-text PDFs for entries in a .bib file into the target directory.\n\
         - Tries arXiv, OpenAlex, Semantic Scholar, Unpaywall, and publisher links concurrently.\n\
         - Skips files that already exist unless --overwrite is set.\n\n\
         Files: writes PDF files into the chosen target directory (never edits the .bib).\n\
         Network: requires online access (rejected under --offline).",
    ),
    (
        &["bib", "add"],
        "Fetches canonical metadata for a paper given a DOI, arXiv ID, zbMATH ID, or URL, formats it with a SPECS.md key, and appends it.\n\
         - Checks for duplicates (same DOI or title) and handles key collisions with suffixes.\n\
         - Refuses to create invalid BibTeX.\n\n\
         Files: appends to -f <file> or configured main_bib (with .bak backup), or prints to stdout if neither is set.\n\
         Network: queries registries and optionally auto-enriches (skip with --no-enrich).",
    ),
    (
        &["bib", "pull"],
        "Copies selected citation keys from your configured main_bib into a target project .bib file.\n\
         - Automatically pulls transitive crossref/xdata parents in valid BibTeX order.\n\
         - Pulls required @string venue macros so the target file remains self-contained.\n\n\
         Files: appends to -f <target.bib> (saves .bak backup); main_bib is read-only.\n\
         Network: optional auto-enrich unless --no-enrich or --offline is set.",
    ),
    (
        &["bib", "find"],
        "Searches entries in a bibliography (or configured main_bib) by key, author, title, venue, or year.\n\
         - Normalizes LaTeX accents and markup (e.g. \\aa{} matches a) for forgiving search.\n\n\
         Files: strictly read-only.\n\
         Network: none (fully offline).",
    ),
    (
        &["bib", "stats"],
        "Prints summary statistics for a bibliography (or configured main_bib): total entry count, DOI/URL coverage, and counts per entry type.\n\n\
         Files: strictly read-only.\n\
         Network: none (fully offline).\n\
         Output: text summary or machine-readable --json.",
    ),
    (
        &["bib", "merge"],
        "Safely merges entries from a source .bib file into -f <target.bib> (or configured main_bib).\n\
         - Deduplicates against existing entries, resolves key collisions, pulls required macros, and orders crossref parents after children.\n\
         - Use --verified-only to skip unverified entries.\n\n\
         Files: appends to target with .bak backup; source .bib is read-only.\n\
         Network: optional auto-enrich unless --no-enrich or --offline is set.",
    ),
    (
        &["bib", "import"],
        "Imports RIS or CSL-JSON bibliography files (exported by publishers, Zotero, Crossref, or EndNote) and converts them into clean BibTeX with SPECS.md keys.\n\
         - Skips duplicates already present in the target and appends collision suffixes for distinct works sharing a key.\n\
         - Refuses to target its own input file (-f equal to input).\n\n\
         Files: appends to -f <file> or main_bib (with .bak backup), or stdout if neither is set.\n\
         Network: optional auto-enrich unless --no-enrich or --offline is set.",
    ),
    (
        &["bib", "export"],
        "Exports a BibTeX file to CSL-JSON (for pandoc/Zotero) or RIS (for EndNote/Mendeley).\n\
         - Resolves @string macros, inherits crossref fields, and preserves \\url{...} verbatim (no broken ~ escaping).\n\n\
         Files: writes to stdout by default, or to -o <file>.\n\
         Network: none (fully offline).",
    ),
    (
        &["clean", "verify"],
        "Records manual attestation (dider_audit = {MANUAL}) for un-indexable scholarship such as archival notes, personal communications, or historical manuscripts.\n\
         - Future audits still verify any declared DOI or arXiv eprint as a hallucination guardrail.\n\n\
         Files: updates -f <file> or configured main_bib in place (saves .bak backup).\n\
         Network: none (fully offline).",
    ),
    (
        &["undo"],
        "Atomically swaps a file with its <file>.bak backup created by the last in-place dider rewrite.\n\
         - Running undo a second time swaps them back, so you can toggle safely.\n\n\
         Files: swaps <file> and <file>.bak atomically.\n\
         Network: none (fully offline).",
    ),
    (
        &["config", "show"],
        "Displays the effective global and project-local configuration values (main_bib, shortcuts_bib, key_style, auto_enrich, enable_ai, cache mode, etc.) and where each file lives.\n\n\
         Files: strictly read-only.\n\
         Network: none (fully offline).",
    ),
    (
        &["config", "init"],
        "Creates a default dider configuration file (if missing) and checks availability of external helper tools (latexmk, bibtex, biber, pdftotext, tesseract, etc.).\n\n\
         Files: initializes config.toml under the dider config directory.\n\
         Network: none (fully offline).",
    ),
    (
        &["config", "set"],
        "Writes a configuration key/value pair into either the global config or the project-local config (--local).\n\n\
         Files: updates config.toml atomically.\n\
         Network: none (fully offline).",
    ),
    (
        &["config", "dblp", "install"],
        "Downloads the DBLP XML dump, verifies its MD5 checksum, and builds a local SQLite FTS5 mirror for fast offline title/author matching.\n\n\
         Files: writes to a staging DB and swaps atomically on success.\n\
         Network: downloads a large archive (rejected under --offline).",
    ),
    (
        &["config", "dblp", "status"],
        "Reports whether the local DBLP SQLite mirror is installed, its file path, size, and indexed record count.\n\n\
         Files: strictly read-only.\n\
         Network: none (fully offline).",
    ),
    (
        &["config", "dblp", "remove"],
        "Deletes the local DBLP SQLite mirror database to reclaim disk space.\n\n\
         Files: removes the local DBLP SQLite DB file.\n\
         Network: none (fully offline).",
    ),
    (
        &["config", "cache", "stats"],
        "Shows persistent SQLite query and OCR cache location, row counts, and disk usage.\n\n\
         Files: strictly read-only.\n\
         Network: none (fully offline).",
    ),
    (
        &["config", "cache", "clean"],
        "Clears cached HTTP/API and OCR entries from the persistent SQLite cache.\n\n\
         Files: empties cached entries in the SQLite cache DB.\n\
         Network: none (fully offline).",
    ),
];

const GROUP_GUIDES: &[(&str, &str)] = &[
    (
        "Quick Actions",
        "Everyday high-level commands for the paper in this directory.\n\n\
         Use 'Audit paper bibliography' to verify DOIs/arXiv IDs, detect hallucinations and retractions, and produce a triaged .bib (reuses prior dider_audit stamps unless --reset / -r is set). \
         Use 'Re-key paper .bib & \\cite tags' to standardize citation keys across both .bib and .tex files atomically (use -c first to preview).\n\n\
         Press Enter, →, or Space to expand.",
    ),
    (
        "Local Paper: Check",
        "Read-only checks and extraction for the paper in this directory.\n\n\
         Start with 'Preflight paper' for one combined PASS/FAIL report (citations, lint, and registry/retraction audit). \
         Use 'Check LaTeX \\cite keys' for fast offline verification, 'Extract minimal paper .bib' to build a self-contained submission .bib, \
         and 'Lint paper .bib' for strict structural checks.\n\n\
         Press Enter, →, or Space to expand.",
    ),
    (
        "Local Paper: Clean",
        "Transformations that repair, enrich, format, and find companion versions for the paper's bibliography.\n\n\
         Most commands preview on stdout by default; pass -i to rewrite in place (with an atomic .bak backup reversible via Undo) or -o to write elsewhere.\n\n\
         Press Enter, →, or Space to expand.",
    ),
    (
        "PDF Tools",
        "Extract BibTeX entries or cited references from PDFs (digital or scanned with OCR fallback), and batch-download open-access PDFs for every entry in a .bib file.\n\n\
         Press Enter, →, or Space to expand.",
    ),
    (
        "Library & Exchange",
        "Manage your bibliography collection: add papers by DOI/arXiv/URL, pull keys from main_bib, search, inspect coverage stats, merge files, import/export RIS & CSL-JSON, and manually attest un-indexable citations.\n\n\
         Press Enter, →, or Space to expand.",
    ),
    (
        "Recovery & Setup",
        "Reverse the last in-place rewrite with Undo (.bak swap), inspect or initialize dider configuration, and view persistent cache statistics.\n\n\
         Press Enter, →, or Space to expand.",
    ),
    (
        "bib",
        "Library and entry management: add, pull, find, stats, merge, import, and export.\n\nPress Enter, →, or Space to expand.",
    ),
    (
        "clean",
        "Lint, fix, format, enrich, audit, verify, and discover companion versions of .bib files. Preview on stdout by default; -i rewrites with .bak backup.\n\nPress Enter, →, or Space to expand.",
    ),
    (
        "pdf",
        "Extract BibTeX metadata or cited references from PDFs and batch-download open-access PDFs.\n\nPress Enter, →, or Space to expand.",
    ),
    (
        "latex",
        "LaTeX manuscript workflows: citation check, minimal .bib extraction, atomic re-keying, and read-only preflight.\n\nPress Enter, →, or Space to expand.",
    ),
    (
        "config",
        "Configuration, local DBLP SQLite mirror management, and persistent HTTP/OCR cache controls.\n\nPress Enter, →, or Space to expand.",
    ),
    (
        "undo",
        "Atomically swap a file with its <file>.bak backup created by the last in-place rewrite.\n\nPress Enter, →, or Space to expand.",
    ),
];

/// Returns the detailed multi-line guide for a command path, if defined.
pub fn command_guide(path: &[String]) -> Option<&'static str> {
    COMMAND_GUIDES
        .iter()
        .find(|(cmd, _)| {
            cmd.len() == path.len() && cmd.iter().zip(path.iter()).all(|(a, b)| *a == b.as_str())
        })
        .map(|(_, doc)| *doc)
}

/// Returns the overview text for a collapsible category header.
pub fn group_guide(group: &str) -> &'static str {
    GROUP_GUIDES
        .iter()
        .find(|(name, _)| *name == group)
        .map(|(_, doc)| *doc)
        .unwrap_or("Press Enter, →, or Space to expand this category.")
}
