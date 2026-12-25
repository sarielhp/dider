# dider

`dider` (the nimble counterpart to `biber`) is a unified command-line tool written in Rust (with legacy Ruby implementation preserved) for formatting, key-standardizing, enriching, downloading PDFs, and LaTeX-synchronizing BibTeX bibliographies.

> **Comprehensive Documentation**: For a task-oriented walkthrough with real-world examples, see the **[User Guide (`docs/guide.md`)](docs/guide.md)**.

## Features

- **Logical 6-Pillar Subcommand Hierarchy + Interactive TUI (`dider tui`)**: Clean CLI organized by workflow domain (`bib`, `clean`, `pdf`, `latex`, `config`, `tui`, `undo`), with zero hidden aliases or parser magic. Run `dider tui` (or bare `dider` in a terminal) for a context-aware navigator pre-filled with local `.tex`, `.bib`, `.pdf`, and `.bak` files.
- **Uniform Safety Contract**: Every `.bib`-transforming command under `dider clean` (`fix`, `format`, `enrich`, `versions`, `audit`) defaults to a non-mutating stdout/preview mode. Pass `-i` (`--in-place`) to rewrite with an atomic `<file>.bak` backup (reversible via `dider undo`), or `-o <file>` to write elsewhere (`--no-backup` skips the backup).
- **Usage Examples on Every Command (`-E`)**: Instant copy-pasteable usage examples via `dider <command> <subcommand> -E` (or `dider <command> -E`).
- **ANSI Colorized Help**: High-contrast, styled usage screens with green headers, cyan commands, and yellow placeholders.
- **Indentation & Formatting (`dider clean format`)**: Aligns fields at column 15, sorts them canonically, and optionally re-keys entries (`--rekey`, `--key-style`).
- **Paper PDF Downloader (`dider pdf fetch`)**: Resolves and downloads full-text academic PDFs via arXiv, OpenAlex, Semantic Scholar, Unpaywall, and publisher pages.
- **3-Tier Progressive Enrichment (`dider clean enrich`)**:
  - **Tier 1 (Direct APIs)**: Queries DBLP, Crossref, arXiv DataCite, and OpenAlex concurrently in deterministic merge order.
  - **Tier 2 (Web Search)**: Discovers candidate DOIs via DuckDuckGo Lite without external API keys.
  - **Tier 3 (AI Reasoning)**: Uses Google Gemini Flash to resolve informal working titles and disambiguate variants, verified against `doi.org`.
  - **Unresolved Alternatives (`<field>_alt`)**: Keeps the existing value and records conflicting candidates as `doi_alt`, `pages_alt`, `year_alt`, ... for manual review.
- **LaTeX Integration (`dider latex`)**: Checks citations (`check`), extracts minimal `.bib` files with optional compilation (`extract --compile`), re-keys `.bib` and/or `\cite` tags (`rekey`, `rekey --tex-only`), and runs read-only pre-submission checks (`preflight`).
- **Bibliography Management (`dider bib`)**: Adds papers by DOI/arXiv/zbMATH/URL (`add`), copies keys and venue macros from `main_bib` (`pull`), imports/exports RIS & CSL-JSON (`import`/`export`), searches (`find`), reports coverage stats (`stats`), and safely merges files (`merge`).
- **Automatic Macro Healing & Syntax Normalization (`dider clean fix`)**: Resolves undefined venue macros, converts Unicode to LaTeX, protects title capitalization, deduplicates conservatively, and cleans syntax.
- **Manual Citation Attestation (`dider clean verify`)**: Marks un-indexable scholarship (personal communications, archival notes) as `dider_audit = {MANUAL}`.
- **PDF Ingestion & Multi-Version Discovery (`dider pdf cite` / `dider clean versions`)**: Extracts BibTeX from paper PDFs and discovers companion publication versions across Crossref and DBLP.
- **PDF Cited References & AI Hallucination Audit (`dider pdf refs` / `dider clean audit`)**: Extracts cited references from paper PDFs, resolves metadata against registries, and audits citation authenticity with Crossref/Retraction Watch update notices.
- **Linting (`dider clean lint`)**: Performs strict structural and semantic validation on BibTeX files.
- **JSON Reports (`--json`)**: `clean audit`, `clean lint`, `bib stats`, and `latex check` emit one machine-readable JSON document on stdout.
- **Undo In-Place Rewrites (`dider undo`)**: Atomically swaps a file with its `<file>.bak` backup; running it again switches back.

## Installation

Ensure you have Rust and Cargo installed:

```bash
git clone git@github.com:sarielhp/dider.git
cd dider
rtk proxy tools/build
# Or install directly to ~/bin:
rtk proxy tools/install
```

`tools/install` builds with the committed lockfile and installs the declared binary at `~/bin/dider`, verifying its bytes and permissions.

Use `rtk proxy tools/gate` for fast formatting, syntax, and structural checks (no compilation or tests).
`rtk proxy tools/gate --medium` adds Clippy and RuboCop with a deadline.
Use `rtk proxy tools/gate --full` for all Rust/workflow tests, dependency checks, clone review, and a release build.
`tools/commit "message"` creates a medium-gated local commit (`--full` requests complete validation).
`tools/bump` checks the updated version with the full gate, then atomically publishes and verifies its upstream commit and tag.
Workflow configuration lives in `tools/settings.rb`; scripts use repository-local helpers and the local Rust auditor.

### Legacy Ruby Gem
The original Ruby gem implementation is preserved under [`ruby/`](ruby/). See [`ruby/README.md`](ruby/README.md) for Ruby gem installation and usage.

## Command Hierarchy & Usage

`dider` has 6 top-level commands:

| Command | Subcommands | Description |
| :--- | :--- | :--- |
| **`bib`** | `add`, `pull`, `import`, `export`, `find`, `stats`, `merge` | Library and entry management |
| **`clean`** | `lint`, `fix`, `format`, `enrich`, `versions`, `audit`, `verify` | Lint, fix, format, enrich, audit, and verify `.bib` files (stdout/preview by default; `-i` to rewrite) |
| **`pdf`** | `cite`, `refs`, `fetch` | Extract BibTeX/references from PDFs and batch-download PDFs |
| **`latex`** | `check`, `extract`, `rekey`, `preflight` | LaTeX manuscript citation sync and pre-submission checks |
| **`config`** | `init`, `show`, `set`, `dblp` (`install`, `status`, `remove`), `cache` (`stats`, `clean`) | Configuration, local DBLP mirror, and query cache |
| **`tui`** | *(interactive)* | Launch the local-paper task & command navigator (also opened by bare `dider` in a TTY) |
| **`undo`** | *(file path)* | Swap a file with its `<file>.bak` backup (run again to switch back) |

Root policy flags (`--cache <on|off|refresh>`, `--offline`, `--no-ai`, `--nocfg`, `--parser <biblatex|nom>`) apply globally before the subcommand, e.g. `dider --offline --no-ai pdf refs paper.pdf`.

### Built-in Practical Examples

Every command and subcommand supports `-E` (`--examples`) to print copy-pasteable workflows:

```bash
# General overview across all commands:
dider -E

# Group-level examples:
dider bib -E
dider clean -E
dider pdf -E
dider latex -E
dider config -E
dider undo -E

# Subcommand-targeted examples:
dider bib add -E
dider bib pull -E
dider clean format -E
dider clean audit -E
dider pdf fetch -E
dider latex rekey -E
```

## Quick Start

### 1. Configuration
```bash
dider config init
dider config set main ~/papers/bib/geometry.bib
dider config set shortcuts ~/papers/bib/shortcuts.bib
```

### 2. Add & Pull Papers
```bash
# Import paper by DOI or arXiv ID:
dider bib add 10.1145/3372278.3390678
dider bib add 2106.09685

# Copy existing keys (and their venue macros) from main_bib into a target file:
dider bib pull apt-ltat-79 ss-fmctp-77 -f project.bib

# Import RIS or CSL-JSON exported by a publisher, Zotero, or Crossref:
dider bib import citations.ris -f project.bib

# Export a bibliography as CSL-JSON (pandoc, Zotero) or RIS (EndNote, Mendeley):
dider bib export project.bib --format csl-json -o project.json
dider bib export project.bib --format ris -o project.ris
```

### 3. Lint, Fix, Format, Enrich & Audit
All transforming commands under `dider clean` preview on stdout by default; pass `-i` to rewrite in place (with `<file>.bak` backup) or `-o <file>` to write elsewhere:

```bash
# Validate syntax, fields, duplicates, and venue macros:
dider clean lint paper.bib

# Repair syntax and resolve missing macros in place:
dider clean fix paper.bib -i

# Format layout and standardize citation keys in place:
dider clean format paper.bib --rekey -i

# Enrich missing metadata (Tier 1 APIs only):
dider clean enrich paper.bib --tiers 1 -i

# Preview audit report without modifying file:
dider clean audit paper.bib

# Audit in place (saves paper.bib.bak) and strip crawler junk fields:
dider clean audit paper.bib -i --strip-junk-fields

# Attest un-indexable citations (personal communications, manuscripts):
dider clean verify note-24 -f paper.bib --note "Personal communication"

# Find companion publication versions:
dider clean versions paper.bib
```

### 4. PDF Workflows
```bash
# Extract BibTeX from a paper PDF (and interactively pick a version):
dider pdf cite paper.pdf --versions -o references.bib

# Extract cited references and audit for AI hallucinations:
dider pdf refs paper.pdf --audit

# Parse offline without network or AI:
dider --offline --no-ai pdf refs paper.pdf -o -

# Download full-text PDFs for entries in a .bib file:
dider pdf fetch papers.bib ~/papers/pdf/ --threads 8
```

### 5. LaTeX Synchronization & Pre-Submission Checks
```bash
# Check \cite keys against the bibliography:
dider latex check paper.tex

# Extract cited entries to paper.bib (add --compile to run latexmk):
dider latex extract paper.tex --compile

# Re-key the paper's declared .bib files and rewrite every \cite atomically:
dider latex rekey paper.tex

# Preview the old -> new key mapping without modifying files:
dider latex rekey paper.tex -c

# Update only \cite keys from existing '% former-key:' comments:
dider latex rekey paper.tex --tex-only

# Pre-submission check: citations, minimal .bib, lint, registry audit:
dider latex preflight paper.tex -b refs.bib -o submit.bib

# Skip network registry audit:
dider latex preflight paper.tex -b refs.bib --no-audit
```

### Machine-Readable Reports (`--json`)
`dider clean audit`, `dider clean lint`, `dider bib stats`, and `dider latex check` accept `--json`: stdout holds a single JSON document (field reference in the [guide](docs/guide.md#machine-readable-json-output---json)) and exit codes are unchanged.

```bash
dider clean lint refs.bib --json | jq '.errors | length'
dider latex check paper.tex --json | jq -r '.missing[]'
dider clean audit refs.bib --json > audit.json
```

### 6. Undo an In-Place Rewrite
Every in-place rewrite saves the previous version to `<file>.bak`. `dider undo` exchanges the file and backup atomically, so running it again switches back:

```bash
dider undo paper.bib
```

## Documentation

- **[Task-Oriented User Guide](docs/guide.md)**: Common tasks, command recipes, and PDF workflows.
- **[Citation Key Specification (`SPECS.md`)](SPECS.md)**: Deterministic algorithm rules for key generation and disambiguation.
- **[Architecture & Review System (`AGENTS.md`)](AGENTS.md)**: Developer guidelines, 3-tier test architecture, and multi-lens review cycle instructions.

## Contributing

See [`AGENTS.md`](AGENTS.md) and [`SPECS.md`](SPECS.md) for architectural invariants and key formatting specifications.

## License

MIT License.
