# Specification & Plan: `dider`

`dider` is a unified command-line tool written in Ruby for managing, merging, key-standardizing, and LaTeX-synchronizing BibTeX bibliographies.

---

## 1. Overview & Core Philosophy

1. **Deterministic by Default**: Fast local operations (exact keys, AST parsing, style formatting) execute deterministically without external network overhead.
2. **Selective LLM Integration**: LLM calls (via Google Gemini 3.6 Flash) are triggered only for ambiguous reconciliation (fuzzy matches, discrepancy audits) and strictly adhere to rate limits (15 RPM client-side pacing).
3. **Non-Destructive Key Rewriting**: Standardizing BibTeX citation keys automatically generates a persistent mapping journal (`.fix_bibliography`) allowing downstream LaTeX documents (`.tex`) to update their `\cite{...}` tags safely.
4. **Strict Ruby Engineering Standards**:
   - **Method Length Limit**: No function/method should exceed **80 lines**. Complex routines must be broken down into modular helper methods and specialized service classes.
   - **Gem Reuse Over Reinvention**: Prefer mature, standard Ruby gems (`bibtex-ruby`, `latex-decode`, `fuzzy-string-match`, `tty-prompt`, `colorize`, `rubocop`) rather than re-implementing solved problems.
   - **Automated Quality Checks & Verification**: All code must pass standard automated linting/formatting checks after every significant modification. Automation scripts must reside in the `tools/` subdirectory (e.g. `tools/check.sh`, `tools/test.sh`).
   - **Specifications & Anti-Drift Contract**:
     - Maintain **`SPECS.md`** as the permanent, immutable reference for key generation grammar, field normalization rules, stop word lists, and macro conventions to prevent architectural drift over time.
   - **Long-Term Maintainability**: Generate and maintain an `AGENTS.md` file documenting architecture, invariants, and guidelines for future agentic/human maintainers.
   - **Project Tracking & Versioning**: 
     - Initial release version starts at **`0.1.0`** (managed in `lib/dider/version.rb`).
     - Maintain a clean `CHANGELOG.md` following standard Keep-a-Changelog conventions.
     - **Automated Version Bumper (`tools/bump`)**: A dedicated automation script `tools/bump [major|minor|patch]` that increments the version, updates `CHANGELOG.md`, runs verification checks, creates a Git commit, pushes to remote, and creates a Git release tag (`vX.Y.Z`).

---

## 2. Citation Key Format Specification (`--style` / `format-keys`)
 
Based on standard BibTool citation key rules, citation keys are lowercase and follow the exact format:
```text
[AuthorInitials]-[TitleLetters]-[Year(2 digits)][CollisionSuffix][-TagSuffix]
```

Mathematically matching BibTool's formatting string:
`{%-5.1n(author)-%-5.1W(title)-%2d(year)}`

### 2.1. Author Initials (`%-5.1n(author)`)
- Lowercase initial of each author's last name, taking up to 5 authors:
  - **1 author**: 1 letter (e.g. `S. Arora` $\rightarrow$ `a`)
  - **2 authors**: 2 letters (e.g. `T. H. Cormen and C. E. Leiserson` $\rightarrow$ `cl`)
  - **3 to 5 authors**: 3 to 5 letters (e.g. `Afshani, Agarwal, Arge, Larsen, Phillips` $\rightarrow$ `aaalp`)
  - **> 5 authors**: First 5 authors' initials (capped at 5).
- If author is missing, fall back to `editor`, `organization`, or `key`.

### 2.2. Title Letters (`%-5.1W(title)`)
- Lowercase initial character of the first 5 significant words in the title, ignoring standard stop words (`ignored.word`):
  `of, and, for, on, in, to, from, via, the, with, a, an, at, by, or, into, during, including, until, against, among, throughout, despite, towards, upon, concerning, about, like, through, over, before, between, after, since, without, under, within, along, following, across, behind, beyond, plus, except, but, up, out, around, down, off, above, near`
- Strips LaTeX math, accents, braces, and non-alphanumeric punctuation.
- If fewer words remain, takes up to the available number of significant word initials (or word prefix if single word).

### 2.3. Year & Collision Suffix (`%2d(year)`)
- **Year**: 2-digit publication year (e.g. `2003` $\rightarrow$ `03`, `1998` $\rightarrow$ `98`).
- **Collision Suffix**: Disambiguation letters appended to the year (`a`, `b`, `c`, etc.) when collisions occur.
- **Tag Suffixes**: Preserves or supports optional trailing flags (e.g. `-arxiv`, `-conf`, `-old`).

### 2.4. Field Cleanup & Normalization
Following canonical BibTool rules:

- Remove junk fields: `timestamp`, `bibsource`, `biburl`, `keyent`.
- Normalize en-dashes (`–` $\rightarrow$ `-`).
- Canonical macro standardizations (e.g. `{Discret. Comput. Geom.}` $\rightarrow$ `DCG`, `{Lecture Notes in Computer Science}` $\rightarrow$ `LNCS`).

---

## 3. Subcommands & Architecture

`dider` provides 3 primary subcommands:

```bash
dider <subcommand> [options]
```

### 3.1. `enrich` (Multi-Source Metadata Enrichment & Verification)
Enriches an existing `.bib` file by querying premier academic databases (DBLP API, CrossRef, `btac`), resolving missing DOIs/URLs, minting official arXiv DOIs, and verifying venue consistency across publication stages (workshop $\rightarrow$ conference $\rightarrow$ journal).

- **Usage**:
  ```bash
  dider enrich -i input.bib -o enriched.bib [--verify-venues] [--inplace]
  ```
- **Multi-Stage Workflow**:
  1. **Stage 1 (DBLP Direct API & `btac` Fetch)**:
     - Queries the **DBLP REST API** (`https://dblp.org/search/publ/api?q=...&format=json`) to fetch high-fidelity computer science BibTeX entries directly (`https://dblp.org/rec/...bib`). DBLP provides gold-standard peer-reviewed metadata.
     - Runs `btac` as an additional multi-source resolver (OpenAlex, CrossRef, arXiv, Semantic Scholar).
  2. **Stage 2 (arXiv Official DOI Resolution)**:
     - For any arXiv preprints (e.g. `arXiv:2401.12345` or URL `https://arxiv.org/abs/2401.12345`), automatically generates and validates the official DataCite arXiv DOI:
       $$\text{doi} = 10.48550/\text{arXiv}.2401.12345$$
  3. **Stage 3 (CrossRef Ground Truth via DOI Content Negotiation)**:
     - For entries with publisher DOIs, fetches canonical BibTeX via `https://doi.org/<DOI>` (with `Accept: application/x-bibtex`) to compare fields against local entries.
  4. **Stage 4 (LLM Web Search for Missing DOIs/URLs)**:
     - For entries still lacking DOIs/URLs, queries academic search engines / DBLP / author homepages and prompts Gemini Flash to find canonical paper URLs/DOIs.
  5. **Stage 5 (Publication Venue & Version Reconciliation)**:
     - Detects discrepancies between entry type (`@inproceedings` vs `@article`) and retrieved metadata.
     - Protects against accidental overwrites when a conference paper has a later journal version (or vice versa), tagging or prompting the user for approval.
  6. **Stage 6 (Venue Shortcut Application)**:
     - Converts enriched `journal` / `booktitle` strings to standard `@string` aliases (or creates new shortcuts in `shortcuts.bib`).

---

### 3.2. `merge` (Intelligent Merge with Verified Precedence)
Combines a verified/enriched bibliography (e.g. after `enrich`) into the main master bibliography.

- **Usage**:
  ```bash
  dider merge <incoming.bib>                     # Merges incoming.bib directly into configured main_bib
  dider merge -l master.bib -s incoming.bib      # Explicit master & incoming files
  dider merge incoming.bib -o merged.bib         # Merges into main_bib and writes to a separate output file
  ```
- **Workflow**:
  1. **Target Resolution**: Uses the configured `main_bib` by default (from `~/.config/dider/config.json`) if `-l / --target` is omitted.
  2. **Exact Key Matches**: Overwrites master fields with verified fields; preserves unique legacy fields (e.g., local comments, custom tags).
  3. **Normalized Title Matches**: Replaces metadata with verified version while preserving master's existing key.
  4. **Fuzzy Title Matches (> 65% similarity)**:
     - Prompts Gemini Flash to reconcile preprints vs journal versions and generate official URLs/DOIs.
     - Automatically throttled to 15 RPM with 429 exponential backoff.
  5. **New Entries**: Formats citation keys according to style and appends new entries to the main bibliography.

---

### 3.2. `format-keys` (Standardize Keys & Generate Mapping)
Scans a `.bib` file, reformats all citation keys to the standard style, resolves collisions, and writes the translation table to `.fix_bibliography`.

- **Usage**:
  ```bash
  dider format-keys -i input.bib -o formatted.bib [--map-file .fix_bibliography]
  ```
- **Mapping Journal Format (`.fix_bibliography`)**:
  Stores a clean key-value mapping (JSON or TSV):
  ```json
  {
    "generated_at": "2026-09-02T13:15:00Z",
    "mappings": {
      "harpeled2024sampling": "hcs24",
      "Chan05": "c05",
      "ams99": "ams99"
    }
  }
  ```

---

### 3.4. `fix-keys` (Update LaTeX Documents)
Reads `.fix_bibliography` and updates citation keys across `.tex` files.

- **Usage**:
  ```bash
  dider fix-keys paper.tex [chapter2.tex ...] [--map-file .fix_bibliography] [--dry-run]
  ```
- **Regex & AST Handling**:
  - Matches standard citation macros: `\cite{...}`, `\citep{...}`, `\citet{...}`, `\citeauthor{...}`, `\nocite{...}`, `\citeyear{...}`, `\citefield{...}{...}`.
  - Supports comma-separated multi-citations: `\cite{key1, key2, oldKey3}` $\rightarrow$ `\cite{newKey1, newKey2, newKey3}`.
  - Leaves whitespace and LaTeX formatting intact.
  - Provides a `--dry-run` diff output before modifying `.tex` files in place (with automatic `.bak` backups).

---

### 3.5. `lint` (Static Bibliography Diagnostics & Validation)
Performs deep structural and semantic linting on a `.bib` file to detect missing data, syntax anomalies, and formatting defects.

- **Usage**:
  ```bash
  dider lint [file.bib] [--fix] [--strict]
  ```
- **Diagnostics Checks**:
  1. **Required Field Audit**: Validates entry completeness according to type requirements (e.g. `@article` missing `journal` or `year`, `@inproceedings` missing `booktitle`).
  2. **Unresolved Macro Strings**: Detects unquoted `@string` tokens referenced without a corresponding `@string` definition.
  3. **Brace & Math Balance**: Detects unclosed `{...}` or unclosed math `$...$` inside fields.
  4. **Duplicate Keys & Titles**: Flags duplicate citation keys and identical normalized titles.
  5. **Page Range Formatting**: Identifies raw single hyphens (e.g., `12-34`) that should be standardized to double hyphens (`12--34`).
  6. **DOI & URL Health**: Validates DOI syntax format (`10.xxxx/...`) and flags malformed URLs.
  7. **External Linter Delegation** *(Optional backend via `--backend biber|bibclean`)*: Can run `biber --tool --validate-datamodel` or `bibclean` if installed.

### 3.6. `add` (Intelligent Single-Paper Importer)
Imports a new reference from a DOI, arXiv link/ID, DBLP key/URL, or generic webpage URL directly into `main_bib`.

- **Usage**:
  ```bash
  dider add "10.1145/3318464.3389700"
  dider add "https://arxiv.org/abs/2401.12345"
  dider add "journals/dcg/AronovEGS92"
  dider add "https://example.com/paper-webpage.html"
  ```
- **Workflow**:
  1. **Source Resolution**:
     - **DOI**: Fetches publisher BibTeX directly from CrossRef via HTTP content negotiation.
     - **arXiv**: Extracts arXiv ID, queries arXiv API, and automatically mints the official DOI (`10.48550/arXiv.YYMM.NNNNN`).
     - **DBLP**: Queries DBLP API (`https://dblp.org/rec/...bib`) for authoritative CS metadata.
     - **Generic Webpage**: Fetches webpage HTML/text, prompts Gemini Flash to determine if it describes an academic paper, and extracts candidate BibTeX fields.
  2. **Multi-Stage Verification**:
     - Cross-verifies against DBLP/CrossRef to verify publication stage (workshop vs conference vs journal).
  3. **Key Standardization & Venue Macros**:
     - Generates canonical key matching `%-5.1n-%-5.1W-%2d`.
     - Maps venue to `@string` shortcut (or synthesizes a new one in `shortcuts.bib`).
  4. **Direct Insertion**: Merges cleanly into configured `main_bib`.

---

### 3.7. `extract` (Self-Contained Bibliography for LaTeX Documents)
Extracts only the citations used by a LaTeX manuscript from `main_bib` to create a minimal, standalone `.bib` file suitable for submissions or arXiv.

- **Usage**:
  ```bash
  dider extract paper.tex -o paper.bib [--include-inputs]
  ```
- **Workflow**:
  1. Parses `paper.tex` (recursively following `\input{...}` and `\include{...}`).
  2. Extracts all cited keys (`\cite{...}`, `\citep{...}`, `\citet{...}`, etc.).
  3. Extracts corresponding `@entry` objects from `main_bib`.
  4. Scans entries for used `@string` macros and `@preamble` definitions in `shortcuts.bib`.
  5. Emits a clean, self-contained `paper.bib` containing only the needed strings and entries.

---

### 3.8. `find` / `cite` (Fast Interactive Citation Finder)
Instant interactive fuzzy search across authors, titles, and keys in `main_bib`.

- **Usage**:
  ```bash
  dider find "approximate nearest neighbor aronov"
  ```
- Displays matched entries with colored fields, allowing the user to copy keys or view full BibTeX blocks.

---

### 3.9. `check-citations` (LaTeX Citation Health Audit)
Audits LaTeX documents for broken, undefined, or unused citations.

- **Usage**:
  ```bash
  dider check-citations paper.tex [--bib local.bib]
  ```
- **Diagnostics**:
  - Flags citation keys in `paper.tex` missing from the bibliography.
  - Flags unused bibliography entries if inspecting a local `.bib` file.

---

### 3.10. `stats` (Bibliography Library Metrics)
Provides an overview of library health:
- Breakdown of entry types (`@article`, `@inproceedings`, `@book`, etc.).
- Percentage coverage of DOIs, URLs, and `@string` shortcut adoption.
- Suspected duplicate title clusters.

---

## 4. Configuration & Venue Aliases / Shortcuts

### 4.1. Configuration File (`~/.config/dider/config.json`)
`dider` maintains a user-wide JSON configuration file located at:
`~/.config/dider/config.json`

Supported configuration fields:
```json
{
  "main_bib": "~/papers/bib/geometry.bib",
  "shortcuts_bib": "~/papers/bib/shortcuts.bib",
  "gemini_api_key": ""
}
```

CLI commands to inspect and modify configuration:
- `dider config show`: Displays current configuration.
- `dider config set-main <path>`: Sets or updates the primary master `.bib` file.
- `dider config reset-main`: Clears the configured primary `.bib` file.
- `dider config set-shortcuts <path>`: Sets or updates the canonical shortcuts/strings file.
- `dider config set-key <api_key>`: Sets the Gemini API key.

---

### 4.2. Venue Aliases & Shortcut System (`@string`)
Entries often contain variations of venue names (journals and conference `booktitle` fields), e.g., `"Discrete & Computational Geometry"`, `"Discrete Comput. Geom."`, `"DCG"`.

1. **Shortcuts Registry**:
   - `dider` parses the configured `shortcuts_bib` (e.g. `shortcuts.bib`) to build an active dictionary of known `@string{KEY = "..."}` aliases for journals (e.g. `DCG`, `SICOMP`, `TALG`, `JACM`) and conferences (e.g. `SOCG_1991`, `SODA_2004`, `FOCS`).
2. **Venue Name Substitution**:
   - When formatting or merging entries, venue fields are checked against known aliases.
   - Matches are replaced with unquoted string macros (e.g. `journal = DCG` or `booktitle = SOCG_2020`).
3. **LLM-Powered Venue Matching & Shortcut Synthesis**:
   - When encountering a venue name without an exact alias match:
     - **Fuzzy Candidate Detection**: Finds suspected similar venues in `shortcuts_bib`.
     - **LLM Verification & Shortcut Generation**: Prompts Gemini 3.6 Flash to:
       1. Verify if the candidate string represents an already-defined venue in `shortcuts_bib`.
       2. If it is a new venue, generate a new canonical shortcut key and normalized definition following the existing abbreviation style of `shortcuts_bib` (e.g. `Proc. <N>th Annu. ACM Sympos. Theory of Comput. (STOC)` or standard journal ISO/short forms).
     - **Dynamic Registration**: Automatically appends the new `@string` definition to `shortcuts_bib` and applies the alias macro to the entry.

### 4.3. Tool Dependencies & `init` Command
`dider` relies on core Ruby gems and optional system CLI utilities:

- **Ruby Gems**:
  - `bibtex-ruby`: BibTeX AST parsing and macro preservation.
  - `latex-decode`: Stripping LaTeX accents/entities for clean key generation.
  - `fuzzy-string-match`: Fast Jaro-Winkler distance calculation.
  - `tty-prompt`, `tty-table`, `colorize`: Rich CLI interface and reporting.
- **System CLI Utilities**:
  - `bibtool`: Fast BibTeX validation and formatting.
  - `bibtex`, `biber`: Bibliography compilation and error diagnostics.
  - `pandoc`: Multi-format conversion.
  - `latexmk`: LaTeX document compilation.

#### `dider init` Subcommand:
Checks the environment for all required and optional tools. For any missing components, it reports exact installation instructions:
```bash
dider init
```
- Checks Ruby gems: offers automatic installation (`gem install <gem> --user-install`) or outputs commands.
- Checks system binaries: provides OS-appropriate package instructions (e.g., `sudo apt-get install bibtool texlive-extra-utils pandoc latexmk`).
- Initializes `~/.config/dider/config.json` with sensible defaults if missing.

---

## 5. Subcommands & Architecture Summary

- `dider init`: Verify environment, check tool dependencies, suggest installation steps, and initialize default config.
- `dider config`: Manage `main_bib`, `shortcuts_bib`, and API keys (`show`, `set-main`, `reset-main`, `set-shortcuts`, `set-key`).
- `dider add`: Single-paper importer from DOI, arXiv URL, or generic paper webpage using LLM scraping, verification, and shortcut mapping.
- `dider enrich`: Multi-source metadata enrichment via `btac`, CrossRef/`doi2bib`, LLM URL/DOI discovery, venue verification, and shortcut substitution.
- `dider merge`: Precedence-aware merge of a verified `.bib` into `main_bib` (or target `.bib`), using LLM reconciliation and venue shortcut unification.
- `dider format-keys`: Standardize keys (`%-5.1n-%-5.1W-%2d`), sanitize fields, normalize venues to `@string` aliases, and output `.fix_bibliography`.
- `dider fix-keys`: Rewrite `\cite{...}` tags across `.tex` documents using `.fix_bibliography`.
- `dider extract`: Extract a minimal, self-contained `.bib` (with required `@string` macros) for a specific `.tex` manuscript.
- `dider find`: Instant interactive fuzzy search across authors, titles, and keys in `main_bib`.
- `dider check-citations`: Audit LaTeX documents for missing or unused citations.
- `dider lint`: Deep structural diagnostics (missing fields, unresolved macros, broken braces/math, double hyphen pages, invalid DOIs) with optional `biber`/`bibclean` backends.
- `dider stats`: Library metrics, type distributions, DOI/URL coverage, and duplicate cluster detection.

---

## 6. Implementation Roadmap

| Phase | Milestone | Deliverable |
| :--- | :--- | :--- |
| **Phase 0** | **Repository Setup & Tooling** | Initialize Git repository, create `SPECS.md` (frozen specification contract), set initial version `0.1.0` in `version.rb`, configure `tools/check.sh`, `tools/test.sh`, and `tools/bump` (version bump, git commit, push, tagging), seed `CHANGELOG.md`. |
| **Phase 1** | **`init`, Config & Shortcut Registry** | Implement `dider init` (dependency checker & installer guide), `~/.config/dider/config.json` manager, and `shortcuts.bib` parser/resolver. |
| **Phase 2** | **Key Generator, Normalizer & `lint`** | Implement `format-keys` according to `{%-5.1n-%-5.1W-%2d}` specification, junk field stripper, en-dash normalizer, collision handler, and built-in `lint` diagnostics engine. |
| **Phase 3** | **Enrichment, Importer & Venue Synthesizer** | Implement `dider enrich` and `dider add` (`btac` + CrossRef/DOI content negotiation + LLM webpage scraper & verification + venue reconciliation). |
| **Phase 4** | **Merge Engine & LLM Reconciler** | Integrate Gemini 3.6 Flash (15 RPM rate-limited) for fuzzy venue unification, new `@string` synthesis, and `merge` command. |
| **Phase 5** | **LaTeX Tooling (`extract`, `fix-keys`, `check-citations`)** | Multi-file LaTeX parser for minimal `.bib` extraction, `\cite{...}` macro updating, and citation health checking. |
| **Phase 6** | **Search & Health (`find`, `stats`)** | Fast interactive terminal search, colorized output, and bibliography metrics dashboard. |
| **Phase 7** | **Documentation & Maintenance Guide** | Generate `AGENTS.md` (architecture invariants, extension guidelines for future agents), finalize `SPECS.md`, `README.md`, `CHANGELOG.md`, and archive `PLAN.md` into `doc/PLAN.md`. |

