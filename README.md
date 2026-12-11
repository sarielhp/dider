# dider

`dider` (the nimble counterpart to `biber`) is a unified command-line tool written in Rust (with legacy Ruby implementation preserved) for formatting, key-standardizing, enriching, downloading PDFs, and LaTeX-synchronizing BibTeX bibliographies.

> 📖 **Comprehensive Documentation**: For a task-oriented walkthrough with real-world examples, see the **[User Guide (`docs/guide.md`)](docs/guide.md)**.

## Features

- **Logical Subcommand Hierarchy**: Clean, organized CLI with 6 core command groups (`audit`, `bibfile`, `config`, `enrich`, `latex`, `undo`).
- **Usage Examples on Every Command (`-E`)**: Instant copy-pasteable usage examples via `dider <command> <subcommand> -E` (or `dider <command> -E`).
- **ANSI Colorized Help**: High-contrast, styled usage screens with green headers, cyan commands, and yellow placeholders.
- **Indentation & Formatting (`dider bibfile format file`)**: Aligns fields at column 15 and sorts them canonically (`author`, `title`, `year`, `venue`, `pages`, `doi`, `url`).
- **Paper PDF Downloader (`dider enrich download`)**: Resolves and downloads full-text academic PDFs via arXiv, OpenAlex, Semantic Scholar, Unpaywall, and publisher pages.
- **Deterministic Key Formatting (`dider bibfile format keys`)**: Standardizes citation keys to `%-5.1n-%-5.1W-%2d` and syncs them across LaTeX documents.
- **Venue Normalization**: Maps venues to standard `@string` shortcuts.
- **3-Tier Progressive Enrichment (`dider enrich metadata`)**:
  - **Tier 1 (Direct APIs)**: Queries DBLP, Crossref, arXiv DataCite, and OpenAlex concurrently for each entry and merges the results in a fixed provider order, so the outcome does not depend on response timing.
  - **Tier 2 (Web Search)**: Discovers candidate DOIs via DuckDuckGo Lite without external API keys.
  - **Tier 3 (AI Reasoning)**: Uses Google Gemini Flash to resolve informal working titles and disambiguate variants, with 100% ground-truth verification through `doi.org`.
  - **Unresolved Alternatives (`<field>_alt` fields)**: When sources disagree or a match is uncertain, the entry keeps its value and the other plausible values are recorded as `doi_alt`, `pages_alt`, `year_alt`, ... (with a `%% dider-enrich:` comment naming the sources) for you to resolve by hand.
- **LaTeX Integration (`dider latex`)**: Extracts minimal `.bib` files for manuscripts and checks citation health.
- **One-Step LaTeX Re-keying (`dider latex fix-keys`)**: Re-keys the paper's declared `.bib` files and rewrites every `\cite` in the paper and its `\input` files, all-or-nothing (`-c` previews the old -> new keys).
- **Single-Paper LaTeX Re-keying (`dider latex fix-keys-one`)**: Updates one paper's `\cite` keys from `% former-key:` comments; the `.bib` itself is unchanged.
- **Pre-submission Check (`dider latex preflight`)**: One read-only pass over citations, the extracted `.bib`, lint, and the registry audit, ending with PASS/FAIL (`--no-audit` skips the network audit).
- **Bibliography Management (`dider bibfile` / `dider bibfile`)**: Imports papers by DOI/arXiv or keys from `main_bib`, searches entries, computes coverage stats, and merges files safely.
- **RIS & CSL-JSON Import (`dider bibfile import`)**: Imports publisher, Zotero, and Crossref exports as clean BibTeX (SPECS.md keys, LaTeX-safe text, venue macros, duplicates skipped).
- **RIS & CSL-JSON Export (`dider bibfile export`)**: Exports any bibliography as RIS or CSL-JSON with `@string` macros expanded and LaTeX converted to Unicode.
- **Automatic Macro Healing & Syntax Normalization (`dider bibfile fix`)**: Automatically detects undefined venue macros, resolves them from `shortcuts.bib` or `main_bib`, and prepends missing `@string` definitions, eliminating Biber `undefined macro` warnings.
- **Manual Citation Attestation (`dider bibfile verify`)**: Marks un-indexable scholarship (personal communications, archival notes) as `dider_audit = {MANUAL}`, recognized and preserved by audit pipelines.
- **Safe Merging Against AI Hallucinations (`dider bibfile merge`)**: Automatically skips explicitly unverified entries and hallucinations by default, with an optional `--verified-only` gate.
- **PDF Ingestion & Multi-Version Discovery (`dider bibfile pdf`)**: Ingests paper PDFs and automatically discovers companion publication versions (arXiv preprint, Conference, Journal) with disambiguated keys (`-conf`, `-journal`, `-arxiv`) and syntax-highlighted terminal output.
- **Companion Versions Discovery (`dider enrich versions`)**: Scans existing `.bib` files and resolves missing publication manifestations across Crossref and DBLP.
- **PDF Cited References & AI Hallucination Audit (`dider bibfile refs` / `dider audit`)**: Extracts cited references from paper PDFs, resolves metadata against registries, and audits citation authenticity with a 4-tier triage report.
- **Retraction & Correction Flags (`dider audit`)**: Reads Crossref update notices (including the Retraction Watch database) for every verified DOI; retracted, withdrawn, and expression-of-concern papers get a warning banner and a `dider_update` field with the notice DOI and date, while corrections and errata are reported as informational.
- **Linting (`dider bibfile lint`)**: Performs strict structural and semantic validation on BibTeX files.
- **JSON Reports (`--json`)**: `audit`, `bibfile lint`, `bibfile stats`, and `latex check` can print one machine-readable JSON document on stdout for scripts and CI.
- **Undo In-Place Rewrites (`dider undo`)**: Swaps a file with its `<file>.bak` backup atomically; running it again switches back.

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
`rtk proxy tools/gate --medium` adds Clippy and RuboCop with a ten-second deadline; a timeout fails the gate.
Use `rtk proxy tools/gate --full` for all Rust/workflow tests, dependency checks, clone review, and a release build.
Full has no time limit and also warms compiler caches when a cold medium run times out. All tiers show live output and timings.
The full gate requires cargo-audit, cargo-deny, cargo-machete, and Flay; missing required analyzers are fatal.
Cargo-geiger is optional: set `GEIGER_REVIEW = true` in `tools/settings.rb` to include its unsafe-usage inventory.
`tools/commit "message"` creates a medium-gated local commit (`--full` requests complete validation).
`tools/bump` checks the updated version with the full gate, then atomically
publishes and verifies its upstream commit and tag. Inspect failed release state before `tools/bump --resume`.
Workflow configuration lives in `tools/settings.rb`; scripts use repository-local helpers and the local Rust auditor.

### Legacy Ruby Gem
The original Ruby gem implementation is preserved under [`ruby/`](ruby/). See [`ruby/README.md`](ruby/README.md) for Ruby gem installation and usage.

## Command Hierarchy & Usage

`dider` has 6 top-level commands:

| Command | Subcommands | Description |
| :--- | :--- | :--- |
| **`audit`** | *(file path)* | Comprehensive registry integrity check and AI hallucination triage |
| **`bibfile`** | `add`, `import`, `export`, `find`, `stats`, `merge`, `format` (`file`, `keys`), `extract`, `lint`, `fix`, `pdf`, `refs`, `verify` | Bibliography, entry management, formatting, linting, macro healing, and verification |
| **`config`** | `init`, `show`, `set` <key> <value>, `guide-gemini`, `dblp` (`install`, `status`, `remove`), `cache` (`stats`, `clean`) | Configuration and user preferences |
| **`enrich`** | `metadata`, `download`, `versions` | 3-tier progressive enrichment, PDF downloading, and companion versions |
| **`latex`** | `check`, `extract`, `fix-keys`, `fix-keys-one`, `preflight` | LaTeX manuscript citation synchronization, auditing, and pre-submission checks |
| **`undo`** | *(file path)* | Swap a file with its `<file>.bak` backup (run again to switch back) |

Use the canonical command hierarchy below. `dider enrich paper.bib` is the documented default metadata workflow.

### Built-in Practical Examples

Every command and subcommand supports the `-E` flag that prints copy-pasteable commands and workflows:

```bash
# General overview across all commands:
dider -E

# Group-level examples:
dider audit -E
dider config -E
dider bibfile -E
dider bibfile format -E
dider enrich -E
dider latex -E
dider bibfile lint -E
dider undo -E

# Subcommand-targeted examples:
dider config init -E
dider bibfile add -E
dider bibfile format keys -E
dider enrich download -E
dider latex check -E
```

## Quick Start

### 1. Configuration
```bash
dider config init
dider config set main ~/papers/bib/geometry.bib
dider config set shortcuts ~/papers/bib/shortcuts.bib
```

### 2. Add Papers to Bibliography
```bash
# Import paper by DOI:
dider bibfile add 10.1145/3372278.3390678

# Import paper by arXiv ID:
dider bibfile add 2106.09685

# Import keys from master bibliography into a target file (pulls missing venue macros):
dider bibfile add key apt-ltat-79 ss-fmctp-77 -f project.bib

# Import RIS or CSL-JSON exported by a publisher, Zotero, or Crossref:
dider bibfile import citations.ris -f project.bib

# Export a bibliography as CSL-JSON (pandoc, Zotero) or RIS (EndNote, Mendeley):
dider bibfile export project.bib --format csl-json -o project.json
dider bibfile export project.bib --format ris -o project.ris
```

### 3. Heal Macros, Verify Citations & Safe Merge
```bash
# Auto-resolve undefined venue macros and normalize syntax in place:
dider bibfile fix paper.bib -i

# Attest un-indexable citations (personal communications, manuscripts):
dider bibfile verify note-24 -f paper.bib --note "Personal communication"

# Safely merge only verified entries into master bibliography:
dider bibfile merge draft.bib -f ~/papers/bib/geometry.bib --verified-only
```

### 4. Ingest Paper PDFs & Multi-Version Discovery
Automatically discovers conference, journal, book chapter, and arXiv versions with syntax-highlighted output:
```bash
# Ingest PDF and discover all publication versions:
dider bibfile pdf paper.pdf

# Pick one version interactively and append it to a bibliography:
dider bibfile pdf paper.pdf --versions -o references.bib

# Find companion versions for papers already in a .bib file:
dider enrich versions paper.bib
```

### 5. Format BibTeX Files
Format indentation (column-15 alignment) and canonical field ordering in place:
```bash
dider bibfile format file papers.bib -i
```

### 6. Download Paper PDFs
Download all paper PDFs for entries in a `.bib` file:
```bash
dider enrich download papers.bib ~/papers/pdf/ --threads 8
```

### 7. Enrich Missing Metadata (DOIs, URLs, Pages)
`dider enrich <file.bib>` is a direct shorthand for `dider enrich metadata <file.bib>` that queries academic databases (DBLP, Crossref, arXiv, OpenAlex) to discover missing fields:
```bash
# Enrich metadata in place using direct shorthand:
dider enrich paper.bib -i

# Inspect enriched output via stdout (safe preview):
dider enrich paper.bib

# Full progressive enrichment (APIs -> Web Search -> AI):
dider enrich metadata paper.bib -i

# Pure deterministic mode (Tier 1 APIs only):
dider enrich metadata paper.bib --tiers 1

# Specify output file:
dider enrich paper.bib -o enriched.bib
```

Existing values are never overwritten silently: when a source disagrees (or a candidate is a near miss), its value is written to `<field>_alt` (then `_alt2`, `_alt3`) right after the field, with a `%% dider-enrich: <field>_alt from <sources>` comment. Pick a value by hand and delete the `*_alt` field; `dider bibfile lint` lists unresolved alternatives as `[INFO]` lines. See [the guide](docs/guide.md#unresolved-alternatives-field_alt).

### 8. Standardize Citation Keys & Sync LaTeX
```bash
# One step: re-key the .bib files named by \bibliography / \addbibresource
# (as 'bibfile format keys -i' does) and rewrite every \cite in the paper
# and its \input files:
dider latex fix-keys paper.tex

# Preview the old -> new key mapping without writing anything:
dider latex fix-keys paper.tex -c

# Or in two steps, e.g. for a .bib file shared by several papers:
dider bibfile format keys paper.bib -i
dider latex fix-keys-one paper.tex
```

`latex fix-keys` writes all files together: if anything fails (a parse error, two `.bib` files
producing the same key, a write error), no file changes. Each changed file's previous version is saved
to `<file>.bak` (`--no-backup` skips this), and a second run changes nothing.

### 9. Audit LaTeX Manuscript Citations
```bash
dider latex check paper.tex

# Pre-submission check: citations, minimal .bib, lint, registry audit; ends with PASS/FAIL
dider latex preflight paper.tex -b refs.bib -o submit.bib

# Same without network access (skips the registry audit):
dider latex preflight paper.tex -b refs.bib --no-audit
```

### Machine-Readable Reports (`--json`)
`dider audit`, `dider bibfile lint`, `dider bibfile stats`, and `dider latex check` accept `--json`: stdout then holds a single JSON document (field reference in the [guide](docs/guide.md#machine-readable-json-output---json)), human-readable lines go to stderr or are dropped, and exit codes are unchanged. `audit --json` writes the same bibliography as plain `audit`.
```bash
dider bibfile lint refs.bib --json | jq '.errors | length'
dider latex check paper.tex --json | jq -r '.missing[]'
dider audit refs.bib --dry-run --json > audit.json
```

### 10. Extract Cited References from PDF & Audit Hallucinations
```bash
# Extract references to <paper>_refs.bib
dider bibfile refs paper.pdf

# Run citation authenticity & AI hallucination audit:
dider bibfile refs paper.pdf --audit
```

### 11. Undo an In-Place Rewrite
Every in-place rewrite (`audit`, `bibfile fix -i`, `bibfile format file -i`, `enrich -i`, `latex fix-keys`, ...) first saves the previous version to `<file>.bak`. `dider undo` reverts that last write by swapping the file with the backup atomically, so running it again switches back:
```bash
# Restore paper.bib from paper.bib.bak (the replaced version moves into paper.bib.bak):
dider undo paper.bib
```

## Documentation
 
- **[Task-Oriented User Guide](docs/guide.md)**: Systematic enumeration of common tasks, command recipes, PDF workflows.
- **[Citation Key Specification (`SPECS.md`)](SPECS.md)**: Deterministic algorithm rules for key generation and disambiguation.
- **[Architecture & Review System (`AGENTS.md`)](AGENTS.md)**: Developer guidelines, 3-tier test architecture, and multi-lens review cycle instructions.

## Contributing

See [`AGENTS.md`](AGENTS.md) and [`SPECS.md`](SPECS.md) for architectural invariants and key formatting specifications.

## License

MIT License.
