# The Practical Guide to `dider`

A comprehensive, task-oriented guide with real-world examples for managing BibTeX bibliographies and LaTeX manuscripts using `dider`.

---

## Table of Contents

1. [Introduction & Architectural Overview](#1-introduction--architectural-overview)
2. [Setup & Configuration](#2-setup--configuration)
   - [First-Time Initialization](#first-time-initialization)
   - [Configuring Primary & Shortcut Bibliographies](#configuring-primary--shortcut-bibliographies)
   - [AI & Web Search Configuration](#ai--web-search-configuration)
   - [Citation Key Generation Preferences](#citation-key-generation-preferences)
3. [Managing Bibliographies & Adding Papers](#3-managing-bibliographies--adding-papers)
   - [Importing by DOI, arXiv ID, or URL](#importing-by-doi-arxiv-id-or-url)
   - [Importing Keys from Master Bibliography (with Macro Resolution)](#importing-keys-from-master-bibliography-with-macro-resolution)
   - [Importing & Exporting RIS and CSL-JSON](#importing--exporting-ris-and-csl-json)
   - [Healing Undefined Macros & Normalizing Syntax (`fix`)](#healing-undefined-macros--normalizing-syntax-fix)
   - [Manual Citation Verification (`verify`)](#manual-citation-verification-verify)
   - [Merging Bibliographies with Deduplication & Hallucination Protection](#merging-bibliographies-with-deduplication--hallucination-protection)
   - [Searching Entries Across Bibliographies](#searching-entries-across-bibliographies)
   - [Inspecting Bibliography Health & Coverage](#inspecting-bibliography-health--coverage)
   - [Strict Structural & Syntax Validation (Linting)](#strict-structural--syntax-validation-linting)
4. [Formatting & Citation Key Standardization](#4-formatting--citation-key-standardization)
   - [Reformatting Entries to Canonical Layout](#reformatting-entries-to-canonical-layout)
   - [Standardizing Citation Keys (`SPECS.md`)](#standardizing-citation-keys-specsmd)
   - [Configuring Custom Key Formats](#configuring-custom-key-formats)
5. [3-Tier Metadata Enrichment & Asset Fetching](#5-3-tier-metadata-enrichment--asset-fetching)
   - [The 3-Tier Enrichment Architecture](#the-3-tier-enrichment-architecture)
   - [Enriching Missing Fields (DOIs, URLs, Pages)](#enriching-missing-fields-dois-urls-pages)
   - [Unresolved Alternatives (`<field>_alt`)](#unresolved-alternatives-field_alt)
   - [Selective & Offline Enrichment Tiers](#selective--offline-enrichment-tiers)
   - [Downloading Full-Text Paper PDFs](#downloading-full-text-paper-pdfs)
6. [LaTeX Manuscript Integration](#6-latex-manuscript-integration)
   - [Auditing LaTeX Citations (`check`)](#auditing-latex-citations-check)
   - [Extracting Minimal Manuscript Bibliographies (`extract`)](#extracting-minimal-manuscript-bibliographies-extract)
   - [Pruning Bibliographies to Cited Entries](#pruning-bibliographies-to-cited-entries)
   - [Re-keying a Paper and Its `\cite{}` Tags (`rekey`)](#re-keying-a-paper-and-its-cite-tags-rekey)
   - [Pre-Submission Check (`preflight`)](#pre-submission-check-preflight)
7. [PDF Metadata Extraction & Citation Auditing](#7-pdf-metadata-extraction--citation-auditing)
   - [Extracting BibTeX Directly from PDF Papers (`pdf`)](#extracting-bibtex-directly-from-pdf-papers-pdf)
   - [Extracting Cited References from a Paper PDF (`refs`)](#extracting-cited-references-from-a-paper-pdf-refs)
   - [Auditing Reference Authenticity & AI Hallucinations (`--audit`)](#auditing-reference-authenticity--ai-hallucinations---audit)
8. [CLI Ergonomics & Productivity Shortcuts](#8-cli-ergonomics--productivity-shortcuts)
   - [Interactive Usage Examples (`-E`)](#interactive-usage-examples--e)
   - [Undoing In-Place Rewrites (`undo`)](#undoing-in-place-rewrites-undo)
   - [Selecting the Parser Engine](#selecting-the-parser-engine)
   - [Machine-Readable JSON Output (`--json`)](#machine-readable-json-output---json)

---

## 1. Introduction & Architectural Overview

`dider` (the nimble companion to `biber`) is a unified, high-performance tool written in Rust designed to solve the everyday pain points of academic bibliography management:
- **Inconsistent formatting and field alignment** across collaborative `.bib` files.
- **Missing metadata** (unfilled DOIs, missing volume/issue numbers, blank page ranges).
- **Fragile citation keys** that collide or vary between co-authors.
- **LaTeX desynchronization** (cited keys missing from `.bib`, bloated shared libraries bundled with arXiv submissions).
- **Hallucinated or fabricated citations** in AI-assisted literature surveys and manuscripts.

`dider` groups its functionality into 6 top-level commands:

```
dider
├── bib      # Entry management: add, pull, import, export, find, stats, merge
├── clean    # Hygiene & triage: lint, fix, format, enrich, versions, audit, verify
├── pdf      # PDF workflows: cite, refs, fetch
├── latex    # LaTeX sync: check, extract, rekey, preflight
├── config   # Configuration, local DBLP mirror, and query cache
└── undo     # Swap a file with its <file>.bak backup
```

*(All commands live under the six top-level commands `bib`, `clean`, `pdf`, `latex`, `config`, and `undo`; there are no top-level shortcuts or aliases.)*

---

## 2. Setup & Configuration

### First-Time Initialization
Run `dider config init` to set up your local configuration directory (`~/.config/dider/config.toml`). This command automatically inspects your environment for external LaTeX and bibliography tooling (`bibtool`, `bibtex`, `biber`, `pandoc`, `latexmk`) and reports their availability:

```bash
dider config init
```

If the current directory (other than your home directory) has no project configuration and holds exactly one `.bib` file, `init` also creates `.config/dider/config.json` there with that file as the project-local `main_bib`.

To review your active configuration settings at any time:

```bash
dider config show
```

### Configuring Primary & Shortcut Bibliographies
Most researchers maintain a centralized, master `.bib` file containing their complete collection, as well as a `@string` shortcut dictionary for journal and conference names.

Set your default bibliography and shortcut dictionary:

```bash
# Set your master bibliography (tilde paths are automatically expanded):
dider config set main ~/papers/bib/master.bib

# Set your journal & conference @string shortcut definitions:
dider config set shortcuts ~/papers/bib/shortcuts.bib
```

Once configured, commands like `dider bib add`, `dider bib find`, and `dider latex check` operate on your master bibliography by default without requiring an explicit `-f` flag.

### AI & Web Search Configuration
`dider` features a 3-tier progressive enrichment engine. Tier 3 uses Google Gemini Flash to disambiguate difficult paper titles and informal preprints, while verifying every match against `doi.org`.

```bash
# Set your Gemini API key:
dider config set key AIzaSyD...

# Enable AI reasoning (default: on when key is present):
dider config set ai on

# Configure web search provider (duckduckgo, serper, or brave):
dider config set search-provider duckduckgo
dider config set web-search on
```

### Citation Key Generation Preferences
`dider` supports deterministic citation key generation conforming to [`SPECS.md`](../SPECS.md) (`Author-TitleWord-Year`), as well as popular academic conventions:

```bash
# Set default citation key style:
# Options: specs (default), bbt (Better BibTeX), alpha, author_year, emacs, custom
dider config set key-style specs

# Or define a custom key pattern template:
dider config set key-pattern "%-5.1n-%-5.1W-%2d"
```

---

## 3. Managing Bibliographies & Adding Papers

### Importing by DOI, arXiv ID, or URL
Instead of manually hunting down BibTeX snippets from publisher websites, import papers directly using standard academic identifiers. `dider` resolves the canonical metadata from Crossref, DataCite, or arXiv, formats the entry cleanly, and appends it.

```bash
# Import a published paper by DOI into your configured main bibliography:
dider bib add 10.1145/3372278.3390678

# Import an arXiv preprint (e.g., LoRA paper):
dider bib add 2106.09685

# Import using a full arXiv abstract URL:
dider bib add https://arxiv.org/abs/1706.03762

# Import into an explicit file instead of master.bib:
dider bib add 10.1038/s41586-020-2649-2 -f project_references.bib

# Print the formatted entry to stdout without writing to disk:
dider bib add 10.1145/3372278.3390678
```

### Searching Entries Across Bibliographies
Quickly locate citation keys, authors, or titles in your master collection or a specific file:

```bash
# Search your configured master bibliography for keywords:
dider bib find attention vaswani

# Search for a specific year or key fragment:
dider bib find knuth 1984

# Search in a specific project bibliography:
dider bib find transformer -f project.bib
```

Every query term must match somewhere in the key, author, title, or year (quote a phrase to keep it one term). Matching ignores case, LaTeX markup, and accents, so `godel` finds both `G{\"o}del` and `Gödel`. Results show highlighted keys, authors, titles, and years.

### Inspecting Bibliography Health & Coverage
Before submitting a manuscript or archiving a library, analyze its metadata coverage:

```bash
# Audit field coverage on your primary bibliography:
dider bib stats

# Audit an explicit file:
dider bib stats -f my_paper.bib

# The same figures as one JSON document (see "Machine-Readable JSON Output"):
dider bib stats -f my_paper.bib --json
```

Output includes:
- Total entry count.
- Percentage and absolute count of entries with a non-empty DOI.
- Percentage and absolute count of entries with a non-empty URL.
- Distribution breakdown by entry type, case-insensitive (`@article`, `@inproceedings`, `@book`, `@techreport`, etc.).

### Importing Keys from Master Bibliography (with Macro Resolution)
When drafting a paper or note, you often want to pull specific entries from your master library into a standalone, minimal `.bib` file. Using `dider bib pull` imports the requested citations and automatically resolves all referenced venue macros and `@preamble` commands from `shortcuts.bib`:

```bash
# Import citations directly from configured main_bib:
dider bib pull apt-ltat-79 ss-fmctp-77 -f paper.bib

# Import without auto-enrichment:
dider bib pull knuth1984 -f paper.bib --no-enrich
```

**Key Advantages**:
- **Zero Missing Macros**: Automatically scans imported entries for unquoted venue macros (e.g. `IPL`, `SICOMP`, `CACM`), finds their definitions in `shortcuts.bib`, and prepends `@string` definitions to the top of `paper.bib`.
- **Transitive Dependencies**: Recursively resolves and imports `crossref` parent entries if missing in the target file.
- **Idempotent**: Safe to run repeatedly; duplicate entries are cleanly reported and skipped.

### Importing & Exporting RIS and CSL-JSON
Publishers (ACM, Springer, ScienceDirect, IEEE), Zotero, Mendeley, EndNote, and Crossref all export citations as RIS (`.ris`) or CSL-JSON (`.json`). `dider bib import` converts every record to a BibTeX entry and appends it exactly the way `dider bib add` does:

```bash
# Import an RIS file into your configured main bibliography:
dider bib import citations.ris

# Import a Zotero or Crossref CSL-JSON file into a project bibliography:
dider bib import library.json -f paper.bib

# Skip network auto-enrichment of the imported entries:
dider bib import citations.ris -f paper.bib --no-enrich

# Preview the converted entries on stdout without any configuration:
dider --nocfg bib import citations.ris --no-enrich
```

- **Format detection**: The format is recognized from the content (`TY  - ` lines or a JSON array/object), not the file extension.
- **Clean BibTeX**: Keys follow `SPECS.md`; accents and symbols become LaTeX (`Erdős` -> `Erd{\H{o}}s`), `&`, `%`, `#`, `_` are escaped, `^`, `~` and a lone `\` become `\textasciicircum{}`, `\textasciitilde{}` and `\textbackslash{}`, balanced `$...$` is kept as math while an odd `$` becomes `\$`, RIS `N1` notes become `note`, months become `jan`..`dec`, page ranges use `--`, hyphenated surnames are written `Har{-}Peled`, and corporate authors stay braced (`{World Health Organization}`). Journal and booktitle names matching `shortcuts.bib` are written as their `@string` macros.
- **Safe appending**: The target's existing text, `@string` definitions, `@preamble`, and comments are left byte-for-byte untouched; new entries are appended. A record whose DOI or title is already present (in the target or earlier in the same file) is reported and skipped; a *different* work whose generated key is taken receives a collision suffix (`hk-sckmk-05a`). This deliberately differs from `bib add`, which skips an entry whose key alone is taken: a bulk import must not drop a distinct paper because two generated keys coincide.
- **Publisher quirks**: BOM and CRLF line ends, wrapped `AB` lines, missing final `ER`, `T1`/`A1`/`Y1` synonyms, `2019/05/12/` dates, DOIs given as `https://doi.org/...` links, journal in `JO` (ScienceDirect) or `T2` (Zotero), and CSL numbers given as strings or numbers are all accepted. In RIS, a name without a comma is one indivisible name, as Zotero reads it.

`dider bib export` goes the other way. The `.bib` file is only read; output goes to stdout or `-o`:

```bash
# CSL-JSON for pandoc --citeproc or Zotero:
dider bib export paper.bib --format csl-json -o paper.json

# RIS for EndNote, Mendeley, or Zotero:
dider bib export paper.bib --format ris -o paper.ris
```

- **Macros expanded**: `journal = DCG` and concatenations such as `LNCS # " 1234"` are written as their values, using the file's own `@string` definitions first, then `shortcuts.bib`, then the month names. Undefined macros are exported by name with a warning. Padding inside a definition is kept, so `@string{pre = {Proc. }}` concatenated as `pre # SODA` reads `Proc. ...`.
- **Unicode text**: LaTeX accents, dashes, quotes, escapes, and simple math (`$\alpha$`) become Unicode; formatting commands (`\emph`) are dropped. Math with sub- or superscripts (`$O(n^2)$`) keeps its TeX source, so importing it again restores the math.
- **Notes and preprints**: `note` is written as RIS `N1` / CSL `note`, `howpublished` as the container title (`T2` / `container-title`), and an arXiv `eprint` without a `url` as its `https://arxiv.org/abs/...` URL. Case-protected title text (`{NP}`) is kept in CSL-JSON as `<span class="nocase">NP</span>`, so importing the file again restores the braces.
- **Names and types**: Author and editor lists are split into family and given names (particles such as `van der` become CSL `non-dropping-particle`). Entry types map to their RIS/CSL equivalents (`article` <-> `JOUR`/`article-journal`, `inproceedings` <-> `CPAPER`/`paper-conference`, `incollection` <-> `CHAP`/`chapter`, theses, reports, books). CSL has no proceedings type, so `@proceedings` volumes are exported as books.
- **Crossref inheritance**: An entry with `crossref` inherits missing fields (booktitle, year, publisher, editors) from its parent.

### Cleaning Up, Healing Macros & Normalizing Syntax (`fix`)
When compiling with `biber` or `bibtex`, undefined venue macros generate warnings (e.g., `warning: undefined macro "IPL"`). `dider clean fix` inspects your `.bib` file, discovers referenced but undeclared macros, and imports their definitions from your configured `shortcuts.bib` or `main_bib`:

```bash
# Heal undefined macros and normalize syntax in place:
dider clean fix paper.bib -i

# Preview repairs to stdout without modifying file:
dider clean fix paper.bib

# Prune deprecated crawler metadata fields (biburl, bibsource, timestamp):
dider clean fix paper.bib -i --strip-junk-fields
```

**What `dider clean fix` does**:
- Moves `%` comments from inside entries to just above the entry (BibTeX has no comments inside entries). Comments directly above an entry stay with it.
- Drops a field repeated inside one entry; BibTeX uses the first value. A repeat with a different value is kept as a `% dider: dropped repeated field ...` comment and reported.
- Merges duplicate entries: identical entries, entries with the same DOI, and entries with the same title and type whose authors agree (both entries must name authors; entries without authors must both name the same editors and year). Merging is deliberately paranoid: nothing is merged when a core field disagrees: author or editor surnames in order, title, year, volume, number, pages, or the edition the venue names (a year or ordinal in the journal or booktitle, `@string` macros expanded, so `SODA_1999` and `SODA_2000` differ, and `SODA_1999` vs `Proc. 11th ...` cannot be compared). Such pairs are reported as suspected duplicates and both entries are kept. When a pair involves a DOI, its record is looked up (through dider's cache; only the DOIs of possible duplicates, typically a few dozen) and the pair merges only if the record fits both entries; otherwise the report says which entry the DOI belongs to, e.g. `DOI 10.1145/316188.316223 is "Routing with a clue": fits [bah-rwc-99], not [h-twpa-99-conf]`. Without network access the offline rules decide. Merging loses nothing: keywords are combined, and a value the kept entry overrides is kept as a comment above it (`% dider: merged [old-key] had note = {manuscript}`). Publisher update notices (`dider_update`, e.g. a retraction) of the removed entry are united with the kept entry's when recorded for its DOI, and otherwise kept as such a comment. Each merge lists the fields filled in and the differing fields where the kept entry's value won. Removed keys are kept as `% former-key:` lines, which `dider latex rekey --tex-only` uses to rewrite `\cite` commands.
- Keeps every `@string` definition, used or not, at the top, each after the macros its value uses. Conflicting redefinitions, cycles and undefined macros are reported.
- Moves `crossref` targets after the entries that cite them (BibTeX requires this) and reports targets missing from the file.
- Converts Unicode to standard LaTeX so the file works with classic BibTeX and pdfLaTeX: accented letters become braced accents (`ő` → `{\H{o}}`, `é` → `{\'e}`), dashes and quotes become `--`, `---`, ` `` ` and `''`, and Greek letters and math symbols become math (`α` → `$\alpha$`, or `\alpha` inside `$...$`). Existing accents not in braces (`Erd\H{o}s`) get braces (`Erd{\H{o}}s`) so BibTeX sorts them correctly and does not lowercase them in titles. Math not in braces gets braces too (`$\Delta$` → `{$\Delta$}`; `\(M\)` becomes `{$M$}`), because BibTeX lowercases titles without knowing about math and would print `$\delta$`; a value with an odd number of `$` or with `$$` (display math, usually two math parts written together) is left alone and reported. `url`, `doi`, `eprint` and `file` fields are left as they are; characters with no LaTeX form (e.g. CJK) are kept and reported.
- Braces names and acronyms in titles so bibliography styles that lowercase titles keep them: `Approximating Lipschitz Maps` → `Approximating {Lipschitz} Maps`, `NP-Hard` → `{NP}-Hard`.
  - Words with a capital after the first letter (`NP`, `LaTeX`, `McDonald`) are always braced.
  - In a sentence-case title, every capitalized word after the first is braced: the author's capital is the evidence.
  - In a Title Case title, a capitalized word is braced only if it is a name. A word's verdict comes from `title_names.tsv` in the config directory (`~/.config/dider/`), then the system word list (`/usr/share/dict/words`), then Wiktionary, whose page titles are case-sensitive (a capitalized page with no lowercase page means a name). Wiktionary is asked only about words not seen before, and both answers are saved in `title_names.tsv`. Words you already brace anywhere in your file or `main_bib` are recorded as names.
  - `title_names.tsv` is plain text (`WORD<TAB>name|common<TAB>source`); edit a line to change a verdict. Words that are both ordinary words and names (Green, Fisher) cannot be told apart and are left as written in Title Case titles. Wiktionary also misjudges a few names that have a rare lowercase meaning (Helly, Guth, Katz); brace such a word once (`{Helly}`) and dider treats it as a name from then on.
  - The first word, and the first word after a colon, are left alone (BibTeX keeps those capitals), as are text already in braces, math and LaTeX commands. Without network access, new words are left as written and listed; the next run checks them.
- Writes hyphenated surnames in authors and editors as `Har{-}Peled` (dblp's form), from `Har-Peled`, `{Har-Peled}` or `{Har{-}Peled}`. BibTeX otherwise reads a hyphen as separating two names, which gives alpha labels like `[HP01]` instead of `[Har01]`. Bracing only the hyphen keeps accents working: `{P{\'e}rez-Lantero}` breaks alpha labels, `P{\'e}rez{-}Lantero` gives `[Pér14]`. First names keep their hyphen (`Jean-Pierre` abbreviates to `J.-P.`), and a surname starting in lowercase keeps its braces (`{de-Silva}`), which stop BibTeX from reading it as a "von" particle.
- Removes empty fields, replaces stray `@` in comments with `(at)`, and reports keys that differ only in case.
- Resolves undeclared venue macros against `shortcuts.bib` and prepends `@string{...}` definitions.
- Syncs required LaTeX preambles (e.g. `\providecommand{\SortNoop}`).
- Standardizes single hyphens in page ranges to double hyphens (`121-123` -> `121--123`).
- Normalizes DOIs (stripping URL prefixes and unescaping underscores).
- Upgrades legacy parenthesized entry delimiters (`@article(...)` -> `@article{...}`).

### Manual Citation Verification (`verify`)
Not all valid scholarship is indexed on Crossref or DBLP. Personal communications, private notes, course materials, internal technical reports, and archival manuscripts cannot be verified by automated APIs. `dider clean verify` enables researchers to formally attest to these sources:

```bash
# Mark a citation key as manually verified:
dider clean verify sister-in-law-note -f paper.bib --note "Personal communication"

# Verify multiple keys in master bibliography:
dider clean verify lecture-notes-2024 memo-october
```

**Attestation Semantics**:
- Stamps the entry with `dider_audit = {MANUAL}` and `dider_en = {YYYY-MM-DD}`.
- Optionally records rationale in `dider_note = {...}`.
- Rewrites the file in canonical dider layout but keeps all content (`@string`, `@preamble`, comments, former-key lines, and every other field, including `biburl`/`timestamp`), saves the previous version to `<file>.bak` (for `dider undo`), and does not rewrite the file when nothing changed. Unknown keys are reported and make the command fail after the known keys are stamped.
- **Audit Integration**: `dider clean audit` honors `dider_audit = {MANUAL}` for unindexed sources, bypassing external API lookups and keeping the citation in Section 1 (Verified).
- **The Guardrail**: If an entry declared as manual also contains a DOI that is demonstrably fabricated (404), `dider clean audit` overrides the manual claim and flags it as a hallucination.

### Merging Bibliographies with Deduplication & Hallucination Protection
When integrating entries from collaborators or external drafts, merging can introduce duplicate keys, conflicting metadata, or AI-generated hallucinations. `dider bib merge` reconciles entries while guarding your master collection:

```bash
# Merge incoming entries into your master bibliography:
dider bib merge coauthor_refs.bib

# Merge incoming entries into an explicit target file:
dider bib merge coauthor_refs.bib -f project.bib

# Strict mode: Only merge entries verified by registry consensus or human attestation:
dider bib merge unvetted_notes.bib -f ~/papers/bib/geometry.bib --verified-only

# Override: Allow merging explicitly unverified entries:
dider bib merge scratch.bib -f project.bib --allow-unverified
```

**Merge & Safety Behavior**:
- **Hallucination Shield**: By default, `merge` automatically skips any entry explicitly flagged by audit as unverified or hallucinated (`dider_audit = {UNVERIFIED...}` or `dider_audit = {HALLUCINATION...}`).
- **Verified-Only Gate (`--verified-only`)**: Ingests only entries with `dider_audit = {VERIFIED}` or `dider_audit = {MANUAL}`. Unexamined or raw entries are safely skipped.
- **Duplicate Preservation**: If citation keys or DOIs match, richer records fill missing fields without downgrading verified target data.

### Strict Structural & Syntax Validation (Linting)
Run `dider clean lint` to enforce clean syntax and catch structural defects before passing files to LaTeX or Biber:

```bash
# Lint a bibliography file:
dider clean lint paper.bib

# Findings as JSON for CI; exit status 1 on errors, as without --json:
dider clean lint paper.bib --json
```

What `dider clean lint` checks:
- Balanced braces `{}` and quotes `""`.
- Presence of mandatory fields (`author`, `title`, `year`/`date`).
- Non-empty citation keys.
- Duplicate citation keys within the database (BibTeX ignores case, so `Smith20` and `smith20` collide).
- `%` comments inside entries, repeated fields, and stray `@` between entries, which BibTeX cannot read.
- Duplicate entries that `dider clean fix` would merge, and suspected duplicates it would only report.
- `@string` definitions that use macros defined further down, depend on each other in a cycle, or are redefined with a different value.
- `crossref` targets that are missing or placed before the entries citing them, and empty fields.
- Unbalanced `$` and `$$` in a field.
- Names and acronyms in titles that `dider clean fix` would brace. `lint` uses only the title-word cache and the system word list; it never goes online.
- Hyphenated surnames not yet written `Har{-}Peled`.
- `journal` or `booktitle` values with at most one letter (`J`): a placeholder or a cut-off value, not a venue name.
- Unicode characters, and accents or math not in braces, which `dider clean fix` converts to standard LaTeX, and characters with no LaTeX form.
- Identification of explicit journal/booktitle strings that should be normalized to `@string` shortcuts.

Every other command reads files with comments inside entries or repeated fields too (BibTeX keeps the first value of a repeated field) and prints a one-line note when it did.

---

## 4. Formatting & Citation Key Standardization

### Reformatting Entries to Canonical Layout
Messy indentation and arbitrary field ordering make Git diffs difficult to read. `dider clean format` applies canonical layout:
- 2-space indentation.
- Column-15 field-value alignment.
- Canonical field ordering (`author`, `title`, `year`, `booktitle`/`journal`, `volume`, `number`, `pages`, `doi`, `url`, `note`).

```bash
# Preview formatted BibTeX to stdout:
dider clean format paper.bib

# Reformat the file in place:
dider clean format paper.bib -i
```

### Standardizing Citation Keys (`SPECS.md`)
Collaborative bibliographies often end up with inconsistent key conventions (`vaswani2017`, `Vaswani_2017_Attention`, `DBLP:conf/nips/VaswaniSPUJGKP17`).

`dider clean format --rekey` standardizes every key deterministically:

```bash
# Standardize all citation keys in place according to SPECS.md:
dider clean format --rekey paper.bib -i

# Standardize keys using a specific convention:
dider clean format --rekey paper.bib -i --key-style bbt
```

**The Rename Mapping (`% former-key:` comments)**:
When rewriting keys in place, `dider` records each old key as a `% former-key: <old>` comment directly above the renamed entry. [`dider latex rekey --tex-only`](#re-keying-a-paper-and-its-cite-tags-rekey) reads these comments to update all `\cite{...}` commands across your LaTeX documents automatically. Every run that renames keys lists the renames (`old -> new`, up to ten) and points to `dider latex rekey --tex-only`; when the bibliography itself goes to standard output, that list goes to standard error.

### Configuring Custom Key Formats
If your team uses a custom citation key template, you can pass it via `-s`:

```bash
# Use author-year style:
dider clean format --rekey paper.bib -i --key-style author_year

# Use Alpha style (e.g., [VSP+17]):
dider clean format --rekey paper.bib -i --key-style alpha
```

---

## 5. 3-Tier Metadata Enrichment & Asset Fetching

### The 3-Tier Enrichment Architecture
Many BibTeX entries downloaded from Google Scholar or legacy sources lack DOIs, journal volumes, and page ranges. `dider` enriches them through a robust 3-tier pipeline:

1. **Tier 1: Direct Academic APIs**:
   Queries DBLP (the local database first, if installed), Crossref, arXiv DataCite, OpenAlex, and the other selected APIs concurrently for each entry. The results are merged in a fixed provider order (Crossref, DBLP, OpenAlex, Semantic Scholar, arXiv, Open Library, zbMATH), so the result never depends on which API answers first. An API that fails or times out only contributes no candidates; it does not hold back or cancel the others. Open Library is asked only when the other APIs found no match, unless the entry is a `@book` or `openlibrary` is listed in `--providers`. Per-host rate limits, the HTTP cache, offline mode, retries, and `--nocfg` apply as before. `--threads` sets how many entries are enriched at the same time.
2. **Tier 2: Web Search Discovery**:
   If direct APIs yield no exact match, `dider` runs web searches (via DuckDuckGo, Serper, or Brave) to find candidate publisher landing pages and extracts candidate DOIs.
3. **Tier 3: AI Reasoning & Ground-Truth Verification**:
   For informal preprints, working papers, or variant titles, Google Gemini Flash reasons over the bibliographic metadata to identify the canonical published record. **Every candidate match is cross-verified against `doi.org`** to prevent hallucinations.

### Enriching Missing Fields (DOIs, URLs, Pages)

`dider clean enrich <file.bib>` is a canonical shorthand for `dider clean enrich <file.bib>`. It queries academic APIs (DBLP, Crossref, arXiv, OpenAlex) to automatically discover and fill in missing DOIs, URLs, publication venues, page numbers, and volume/issue numbers:

```bash
# Enrich a bibliography in place using direct shorthand:
dider clean enrich paper.bib -i

# Inspect enriched bibliography on stdout (preview without modifying input file):
dider clean enrich paper.bib

# Enrich a bibliography in place using all available tiers:
dider clean enrich paper.bib -i

# Save enriched entries to a separate file:
dider clean enrich paper.bib -o paper_enriched.bib

# Allocate more concurrent worker threads for large bibliographies:
dider clean enrich paper.bib -i --threads 16
```

### Unresolved Alternatives (`<field>_alt`)
When enrichment is unsure, it keeps the entry's own value and records the other plausible values next to it instead of silently choosing one or dropping the rest:

```bibtex
%% dider-enrich: doi_alt from openalex
%% dider-enrich: pages_alt from crossref, doi2bib
@article{knuth1984,
  title        = {Literate Programming},
  pages        = {97--111},
  pages_alt    = {97--112},
  doi          = {10.1093/comjnl/27.2.97},
  doi_alt      = {10.1145/999.1000}
}
```

- **When**: a source disagrees with a value the entry already has, accepted sources disagree with each other, a candidate scored within 0.10 below `--min-score` (and shares an author surname), or the entry's DOI resolves to a record that nearly matches it. In that last case the DOI is kept (not moved to `doi_wrong`) and the record's differing values, such as its title, become alternatives. DOIs that do not resolve (HTTP 404), malformed DOIs, and records far below the threshold are still moved to `doi_wrong`. While a nearly matching DOI is kept, a match that does not carry the same DOI fills no missing fields (it may be another version of the work); its values only become alternatives. A discovered DOI that fails verification (HTTP 404 or a record of another work) is dropped together with its candidate, other candidates' DOIs that do not resolve are never recorded as `doi_alt`, and a candidate whose DOI cannot be checked (doi.org unreachable) is left for a later run. If doi.org cannot be reached to verify a discovered DOI, nothing is recorded, so a later run retries.
- **Fields**: `doi`, `title`, `year`, `volume`, `pages` (`title` and `year` only when the entry has one). Venue names are not compared, because sources spell the same venue in many ways. Fields holding an `@string` macro reference are never compared or replaced (not even with `--overwrite`).
- **Convention**: one value per field: `<field>_alt`, then `<field>_alt2` and `<field>_alt3` (at most three, numbered consecutively). One `%% dider-enrich: <name> from <sources>` comment line above the entry names the sources of each alternative.
- **Not conflicts**: values equal to the entry's own value, after normalizing DOI case, page dashes, a lone first page, and title case and markup. A preprint, conference paper, journal article, or book version of the same work is a different record, not a conflict; use `dider clean versions` for those. The record of the entry's own DOI is always compared, whatever its type or authors.
- **Stamping**: an entry that only gained alternatives is still stamped `dider_en`, like any enriched entry.
- **Idempotent**: rerunning (for example with `--force-enrich`) merges with existing alternatives without duplicating fields or comments, and drops alternatives that now equal the entry's value.
- **Resolving them**: there is no interactive step. Keep or replace the base value by hand, then delete the `*_alt` field; the stale comment line goes away the next time `dider` rewrites the alternatives. `dider clean lint` lists entries with alternatives as `[INFO]` lines (they are not errors). BibTeX ignores unknown fields, so the file compiles meanwhile. `clean format` places each `*_alt` field right after its base field; `latex extract`, `bib merge` and duplicate merging keep them, uniting the alternatives of merged entries (`bib merge` unites them even from an unverified duplicate whose other fields it skips, but not from one marked as a hallucination).

### Selective & Offline Enrichment Tiers
If working offline or in a restricted CI environment, restrict enrichment to specific tiers:

```bash
# Pure deterministic mode: Run Tier 1 (direct APIs) only:
dider clean enrich paper.bib -i --tiers 1

# Run Tiers 1 and 2 (APIs + Web Search), bypassing AI:
dider clean enrich paper.bib -i --tiers 1,2

# Force re-enrichment on entries previously stamped with dider_en:
dider clean enrich paper.bib -i --force-enrich
```

### Discovering Companion Publication Versions (arXiv, Conference, Journal)
It is common to cite a conference paper and later wish to cite its extended journal version, or to have an arXiv preprint entry and want to discover its peer-reviewed conference or journal publication.

`dider clean versions` scans entries in your `.bib` file, queries DBLP and Crossref for other published manifestations, and generates the companion entries:

```bash
# Preview discovered companion versions for entries in paper.bib:
dider clean versions paper.bib

# Append companion versions directly into paper.bib:
dider clean versions paper.bib -i

# Append companion versions to another file (created if missing; existing
# entries, @string macros and comments are kept):
dider clean versions paper.bib -o companions.bib
```

Versions already present in the target (same DOI or arXiv id) are not added again.

Discovered companion entries are assigned suffixed citation keys (`-journal`, `-conf`, `-book`, `-arxiv`) to cleanly distinguish them from the base record without key collisions.

### Downloading Full-Text Paper PDFs
Given a `.bib` file, `dider` can download the corresponding full-text PDFs for every entry:

```bash
# Download PDFs into a target directory:
dider pdf fetch paper.bib ~/papers/pdf/

# Increase concurrency and adjust network timeout:
dider pdf fetch paper.bib ~/papers/pdf/ --threads 8 --timeout 30

# Overwrite existing PDF files:
dider pdf fetch paper.bib ~/papers/pdf/ --overwrite
```

**Resolver Pipeline**:
`dider` tries, in order:
- A direct PDF link already in the entry (`url` ending in `.pdf`).
- The arXiv PDF for an `eprint` field, an arXiv DOI, or an arxiv.org URL.
- Open-access links from Unpaywall and OpenAlex for the entry's DOI.

A response is saved only if it really is a PDF (it starts with `%PDF-`); HTML landing pages and paywalls are discarded. Existing non-empty PDFs are kept unless `--overwrite` is given.

Downloaded files are automatically named using the entry's citation key (`<citation_key>.pdf`).

---

## 6. LaTeX Manuscript Integration

### Auditing LaTeX Citations (`check`)
Ensure that every citation cited in your manuscript is present in your bibliography before compiling:

```bash
# Check paper.tex against the .bib files it declares, else your configured master bibliography:
dider latex check paper.tex

# Check paper.tex against an explicit project bibliography:
dider latex check paper.tex -b references.bib

# Missing keys as JSON (same exit status):
dider latex check paper.tex -b references.bib --json
```

Without `-b`, `check` uses the existing `.bib` files the document declares in `\bibliography{...}` or `\addbibresource{...}` — all of them together — exactly as `preflight` does. If the document declares none, it falls back to the configured `main_bib` that `latex extract` reads (the global `main_bib`, else the project one).

If any `\cite{...}` key is missing, `dider` prints every missing key name, exiting with a non-zero exit code (ideal for CI pipelines).

### Extracting Minimal Manuscript Bibliographies (`extract`)
When preparing a camera-ready submission or arXiv upload, you should not bundle your entire 5,000-entry master bibliography. Extract only what is cited:

```bash
# Extract cited entries from master.bib into extracted.bib:
dider latex extract paper.tex

# Specify custom output path:
dider latex extract paper.tex -o minimal.bib
```

#### Compiling with `latex extract`
`dider bib extract` provides an all-in-one extraction and build workflow:

```bash
# Extracts cited entries to paper.bib and builds the PDF with latexmk:
dider latex extract paper.tex

# Pull from multiple source bibliographies into a target .bib:
dider latex extract paper.tex --source master.bib --source coauthor.bib -o final.bib

# Extract without triggering latexmk:
dider latex extract paper.tex
```

`latexmk` is invoked with your host configuration honored (its `latexmkrc` files
are read), so the engine, bibliography tool, and output directory are chosen
exactly as they would be for a direct `latexmk` invocation — e.g. a `latexmkrc`
that maps `$pdflatex` to `xelatex` will produce a XeLaTeX build. Citation keys
are then discovered from the generated `.aux`/`.bcf` files wherever latexmk
places them, including a redirected output directory.

### Pruning Bibliographies to Cited Entries
If you already have a project bibliography that has accumulated unused entries over multiple revisions:

```bash
# Prune paper.bib to retain ONLY entries cited in paper.tex:
dider latex extract paper.tex --prune
```

*(Safety Guardrail: `dider` refuses to prune your configured `main_bib` to protect your primary library from accidental data loss).*

### Re-keying a Paper and Its `\cite{}` Tags (`rekey`)
`dider latex rekey` standardizes a paper's citation keys in one step: it re-keys the paper's bibliography and rewrites the `\cite` commands to match.

```bash
# Re-key the .bib files of paper.tex and update every \cite in it and its \input files:
dider latex rekey paper.tex

# Preview the old -> new key mapping and the files that would change; write nothing:
dider latex rekey paper.tex -c

# Re-key explicit bibliography files with another key style:
dider latex rekey paper.tex -b refs.bib -b extra.bib --key-style bbt
```

- **Which `.bib` files:** the ones named by `\bibliography{...}` or `\addbibresource{...}` in the document or in the files it `\input`s, or those given with `-b` (repeatable). Discovery only looks inside the document's directory, and it never picks the globally configured main bibliography; pass that with `-b` to re-key it on purpose. If no bibliography is found, the command stops and asks for `-b`.
- **Re-keying:** each file is re-keyed exactly as `dider clean format --rekey -i` does, with the same key style (`-s` overrides the configured one). Old keys are kept as `% former-key:` comments; `@string` definitions (used or not, including redefinitions), `@preamble`s, comments, and bare macro references such as `journal = IPL` are kept.
- **Citations:** every citation command (`\cite`, `\citep`, `\parencite`, `\cites`, ...) in the document and its `\input` files is rewritten in one pass, so a key that moved from one entry to another in this run is handled correctly. Older `% former-key:` records still apply to stale citations, unless that key now belongs to another entry.
- **Several `.bib` files:** if two files would end up with the same key for different entries, or the same key in two files would get two different new keys, the command stops and changes nothing. It also stops when two entries of one file share a key, since no single `\cite` rewrite would be correct (BibTeX cites the first of them).
- **All or nothing:** every new file is computed and staged first, then swapped in together; if any step fails, no file is changed (backups included). Once all files are in place, each changed file's previous version is saved to `<file>.bak` (if that fails, the files stay rewritten and the error says so), so `dider undo <file>` reverts it; `--no-backup` skips this.
- **Idempotent:** running it again changes nothing.

A `.bib` file shared by several papers is re-keyed for all of them. The other papers can then pick up the new keys from the `% former-key:` comments with `latex rekey --tex-only`, which rewrites `\cite` commands only and never changes the bibliography. It is also the second step after `dider clean format --rekey -i`:

```bash
# Update the \cite commands of another paper that uses the re-keyed file:
dider latex rekey --tex-only other.tex -b ../shared/refs.bib

# Two-step variant: re-key a bibliography, then update one paper:
dider clean format --rekey refs.bib -i
dider latex rekey --tex-only paper.tex
```

Both commands handle multi-key citation tags (e.g. `\cite{knuth84,lamport94}`) cleanly, updating each key independently.

### Pre-Submission Check (`preflight`)
`dider latex preflight` runs the checks a paper needs before submission in one read-only pass and prints one sectioned report:

1. **Citations**: every `\cite` key across `\input`/`\include` files is looked up in the bibliography, as `dider latex check` does. With `-b`, that file is used. Without `-b`, the paper's own bibliography is used: the existing `.bib` files the document declares in `\bibliography{...}` or `\addbibresource{...}` (following `\input`), all of them together. Only when the document declares none does preflight fall back to the bibliography `dider latex extract` reads: the global `main_bib`, else the project `main_bib`. `\nocite{*}` cites every entry of the bibliography, as in BibTeX. With `-b` or the paper's own declared bibliography, entries that nothing cites (and that no cited entry needs as a crossref parent) are listed as unused.
2. **Extracted bibliography**: the minimal `.bib` of the cited entries, their crossref/xdata parents, every `@preamble`, and only the `@string` macros they reference (transitively, every redefinition kept), as `dider latex extract` builds it, without enrichment.
3. **Lint**: the `dider clean lint` rules applied to that extracted `.bib`.
4. **Registry audit**: the `dider clean audit` verification of the extracted entries against DBLP, Crossref, arXiv, OpenAlex, and the other registries. It needs the network; `--no-audit` skips it. Under `--nocfg`, AI verification and the local DBLP are not used. It also checks each verified DOI for publisher update notices, as `dider clean audit` does (one Crossref works lookup per DOI), and reports notices an earlier `dider clean audit` recorded in `dider_update` for the entry's current DOI (also when the audit is skipped). When registries cannot be reached, the affected entries are reported as unverified with a note, and the run does not fail.

```bash
# Check against the paper's own bibliography (the .bib files it declares); nothing is written:
dider latex preflight paper.tex

# Check against the paper's own bibliography and save the minimal .bib:
dider latex preflight paper.tex -b refs.bib -o submit.bib

# Offline: everything except the registry audit:
dider latex preflight paper.tex -b refs.bib --no-audit
```

The report ends with `Result: PASS` or `Result: FAIL (...)`. The exit status is non-zero on FAIL, which happens on missing citations, lint errors, or audit findings (a DOI that does not resolve, a DOI that belongs to another record, an identifier that resolves to a different work, or a retraction, withdrawal, or expression of concern, found now or recorded earlier). Unused entries, lint warnings, unverified entries, and corrections or errata (shown as notes) are reported but do not fail the check.

`preflight` never modifies the `.tex` files or the bibliography it reads. The extracted `.bib` is written only with `-o`: an existing file's previous version is first saved to `<file>.bak`, and `-o` naming the document, the bibliography being read, or a configured main bibliography is refused. A document with an embedded `\begin{thebibliography}` must first be converted with `dider latex extract`.

---

## 7. PDF Metadata Extraction & Citation Auditing

### Extracting BibTeX Directly from PDF Papers (`pdf`)
Drop a downloaded PDF paper into `dider` to generate formatted BibTeX entries:

```bash
# Extract BibTeX metadata from a digital PDF paper:
# By default, discovers and outputs ALL publication versions (arXiv, Conference, Journal):
dider pdf cite paper.pdf

# Append all discovered publication versions directly to a bibliography file:
dider pdf cite paper.pdf -o references.bib

# Emit only the single best publication version:
dider pdf cite paper.pdf --single

# Interactively choose which publication version to keep:
dider pdf cite paper.pdf --versions

# Run OCR for scanned PDFs without embedded text:
dider --no-ai pdf cite scan.pdf
```

**Multi-Version Publication Discovery (Default)**:
A single paper often exists in multiple manifestations:
- **arXiv preprint**: tagged with `-arxiv` (e.g. `Vaswani-Attention-2017-arxiv`)
- **Conference proceedings**: tagged with `-conf` (e.g. `Vaswani-Attention-2017-conf`)
- **Journal article**: tagged with `-journal` (e.g. `Vaswani-Attention-2017-journal`)
- **Book chapter**: tagged with `-book` (e.g. `HarPeled-Approximating-2017-book`)

When multiple versions exist, `dider` generates entries for each manifestation, suffixes their keys for clean disambiguation, and attaches the local PDF path `file = {paper.pdf}` to each entry.

Entries printed to the terminal are automatically styled with syntax highlighting (using `bat`/`batcat` if installed, or native high-contrast ANSI colors). When redirected to a file or pipe (`dider pdf cite paper.pdf > out.bib`), clean uncolored BibTeX is emitted.

### Extracting Cited References from a Paper PDF (`refs`)
Extract the entire bibliography of a published PDF paper:

```bash
# Extract references from paper.pdf into paper_refs.bib:
dider pdf refs paper.pdf

# Match citations against local source bibliography first (reusing existing keys & metadata):
dider pdf refs paper.pdf --source ~/texmf/bib/master.bib

# Sync novel verified references and updates into configured main_bib:
dider pdf refs paper.pdf --main

# Output entries directly to stdout:
dider pdf refs paper.pdf -o -

# Parse offline using local heuristics without querying external APIs:
dider --offline pdf refs paper.pdf
```

### Auditing Entire Bibliographies for AI Hallucinations (`audit`)
AI tools and large language models frequently invent believable-sounding but non-existent academic references ("citation hallucination"). You can audit any existing `.bib` file directly using `dider clean audit`:

```bash
# Audit a bibliography file in place (creates .bak safety copy):
dider clean audit manuscript.bib -i

# Preview audit report without modifying the file:
dider clean audit manuscript.bib

# Force fresh queries bypassing local network caches:
dider --cache refresh clean audit manuscript.bib

# Machine-readable report on stdout; the file is written exactly as without --json:
dider clean audit manuscript.bib -i --json
```

**4-Block Triage Output**:
`dider clean audit` validates each citation against Crossref, DBLP, arXiv, OpenAlex, Semantic Scholar, and Google Gemini AI, organizing entries into 4 canonical blocks:
1. **Section 1: Verified & Canonical Entries**: Authenticated by authoritative registry consensus or attested as human-verified (`dider_audit = {MANUAL}`).
2. **Section 2: Historical Works**: Pre-1950 scholarship lacking modern digital DOIs.
3. **Section 3: Unverified Entries**: Contemporary citations without registry matches (candidates for `dider clean verify` if legitimate personal/archival notes).
4. **Section 4: AI Hallucinations & Fabrications**: Dangerous citations with fabricated DOIs (HTTP 404 on doi.org) or severe semantic title/author mismatches, highlighted with safety warning banners.

**Retractions, Withdrawals & Corrections**:
For every verified entry with a DOI, `dider clean audit` reads the Crossref works record (`api.crossref.org/works/<doi>`), whose `updated-by` list also carries the Retraction Watch database. Notices are reported in a dedicated **Publisher Update Notices** section of the terminal report and annotated in the file:
- **Serious**: retraction, partial retraction, withdrawal, removal, expression of concern.
- **Informational**: correction, corrigendum, erratum, addendum, reinstatement, and DOIs that are themselves a notice (`update-to`).

The entry stays in its triage section; a `%% dider-audit:` banner is written above it and the notices are recorded in a `dider_update` field:

```bibtex
%% dider-audit: !!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!
%% dider-audit: [PUBLISHER NOTICE: RETRACTION]
%% dider-audit: RETRACTION notice 10.1016/s0140-6736(10)60175-4 (2010-02-06, via retraction-watch)
%% dider-audit: CORRECTION notice 10.1016/s0140-6736(04)15715-2 (2004-03-06, via retraction-watch)
%% dider-audit: Action: Do not cite as valid work; cite the notice or replace the reference.
%% dider-audit: !!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!
@article{wakefield1998,
  ...
  dider_audit  = {VERIFIED},
  dider_update = {RETRACTION doi:10.1016/s0140-6736(10)60175-4 date:2010-02-06
                  via:retraction-watch; CORRECTION
                  doi:10.1016/s0140-6736(04)15715-2 date:2004-03-06
                  via:retraction-watch; for:10.1016/s0140-6736(97)11096-0},
  ...
}
```

The final `for:` item names the DOI whose Crossref record the notices were read from. Re-running is idempotent: only lines starting with `%% dider-audit:` are regenerated, and a fresh Crossref answer rewrites or removes `dider_update`. When the entry still has the recorded DOI but no fresh answer arrives (offline, rate limited, `-s` without `crossref`, or the entry not verified this run), the recorded notices are kept and marked as carried over from an earlier audit. A `dider_update` recorded for a different DOI, or kept on an entry that no longer has a DOI, is stale and removed. Verified DOIs whose Crossref lookup failed are counted in the report ("not checked for publisher notices ... re-run the audit later"), so a failed check is never mistaken for a clean one. The lookup costs one request per distinct DOI; it is shared with the Crossref resolver (a record already returned by a Crossref search during the run is reused) and stored in the network cache (`dider --cache refresh clean audit ...` re-checks). DataCite DOIs (arXiv `10.48550/`, Zenodo `10.5281/`) are skipped. `dider clean audit --reset` removes all `dider_*` fields and banners.

### Auditing Reference Authenticity from PDFs (`refs --audit`)
You can also audit references extracted directly from a paper PDF:

```bash
dider pdf refs submitted_manuscript.pdf --audit
```

---

## 8. CLI Ergonomics & Productivity Shortcuts

### Interactive TUI (`dider tui`)
Run `dider tui` (or bare `dider` in an interactive terminal) to browse workflows and options without memorizing flags:

```bash
dider tui
```

- **Tab 1 — Local Paper & Tasks**: Scans the current directory for `.tex` (prioritizing `\documentclass` files), `.bib` (prioritizing declared `\bibliography`/`\addbibresource` files), `.pdf`, and `.bak` files, pre-filling local-paper tasks (preflight, audit, check, extract, fix, enrich, format, rekey, lint, versions, undo).
- **Tab 2 — All Commands**: Introspects `clap` definitions directly so every command and flag is discoverable with live `/` filtering.
- Always shows the exact shell-quoted `dider ...` command before running, suspends the TUI cleanly while it executes, and re-scans the directory when you return.

### Interactive Usage Examples (`-E`)
Every command and subcommand in `dider` provides copy-pasteable examples through the `-E` flag:

```bash
# Root-level overview:
dider -E

# Group-level examples:
dider bib -E
dider clean -E
dider latex -E

# Subcommand-targeted examples:
dider bib add -E
dider bib import -E
dider bib export -E
dider clean format --rekey -E
dider pdf fetch -E
dider latex check -E
```

### Undoing In-Place Rewrites (`undo`)
Every command that rewrites an existing file (in place, or as its `-o` output) first saves the previous version to `<file>.bak` beside it, replacing any older backup: `dider clean audit -i`, `bib add`, `bib pull`, `bib export -o`, `bib import`, `bib merge`, `clean fix -i`, `clean format -i`, `clean enrich -i`, `clean versions -i`, `clean verify`, `pdf cite`, `pdf refs` (existing output file and `--main` sync), `latex extract`, `latex rekey` (every changed `.bib` and `.tex` file), `latex rekey --tex-only` (the `.tex` file), and `latex preflight -o`. `dider undo` reverts that last write:

```bash
# Swap paper.bib with paper.bib.bak (the replaced version moves into paper.bib.bak):
dider undo paper.bib

# Run it again to switch back to the rewritten version:
dider undo paper.bib
```

- The two files are exchanged atomically (a single `renameat2(RENAME_EXCHANGE)` on Linux; a crash-safe staged swap elsewhere), so no version is ever lost and `undo` is itself reversible.
- Symlinks are followed: for `main.bib -> ~/papers/all.bib`, the backup `~/papers/all.bib.bak` is used and the link is left in place, matching where dider wrote the backup.
- If `<file>` is missing but `<file>.bak` exists, the backup is moved into place; no backup remains afterwards.
- If both hold the same bytes, `undo` says so and changes nothing.
- Without a backup, `undo` reports the expected `.bak` path and exits non-zero.
- Only one level is kept: `<file>.bak` holds the state before the most recent write (a rewrite that changes nothing keeps it). After an `undo`, the next write replaces the backup, so the undone version is no longer reachable.
- `latex extract` backs up once per run, after the run succeeds, so one `undo` reverts the whole run even though the pipeline may write the target several times.
- A run with `--no-backup` leaves `<file>.bak` untouched, so a later `undo` skips that run and reverts to the version before the earlier backed-up write.

### Selecting the Parser Engine
`dider` features dual parsing engines:
- `nom`: Custom nom-based parser optimized for sub-millisecond throughput and comment preservation.
- `biblatex`: Strict AST parser conforming to the BibLaTeX specification.

Switch engines on any command using `--parser` or via the `DIDER_PARSER` environment variable:

```bash
# Use nom parser engine:
dider --parser nom clean format paper.bib -i

# Use biblatex parser engine:
dider --parser biblatex clean lint paper.bib

# Or set globally:
export DIDER_PARSER=nom
```

### Machine-Readable JSON Output (`--json`)
Four reporting commands accept `--json`: `dider clean audit`, `dider clean lint`, `dider bib stats`, and `dider latex check`. With it the command prints exactly one pretty-printed JSON document on stdout; warnings and progress lines stay on stderr, and the human text report is not printed. The exit status is the same as without `--json`, so CI scripts can both test the status and parse the details:

```bash
dider clean lint refs.bib --json | jq '.errors | length'
dider bib stats -f refs.bib --json | jq .with_doi
dider latex check paper.tex --bib refs.bib --json | jq -r '.missing[]'
dider clean audit refs.bib --json > audit.json
```

When a command fails before it has a report (file not found, unparsable file, `main_bib` not configured), stdout stays empty and the error goes to stderr with a non-zero status. Field names below are stable; new fields may be added.

**`dider clean lint --json`** (exit status 1 when `errors` is non-empty):

| Field | Type | Meaning |
|-------|------|---------|
| `file` | string | The file as given on the command line |
| `ok` | bool | `true` when there are no errors (warnings allowed) |
| `errors` | array of strings | Each error, worded as in the text report |
| `warnings` | array of strings | Each warning, worded as in the text report |
| `infos` | array of strings | Entries with unresolved `*_alt` alternatives (the `[INFO]` lines); never affect `ok` |

**`dider bib stats --json`**:

| Field | Type | Meaning |
|-------|------|---------|
| `file` | string | Resolved bibliography path (`-f` or `main_bib`) |
| `total` | number | Number of entries |
| `with_doi` | number | Entries with a non-empty `doi` field |
| `with_url` | number | Entries with a non-empty `url` field |
| `types` | object | Entry count per lowercased entry type, keys sorted |

**`dider latex check --json`** (exit status 1 when `ok` is `false`):

| Field | Type | Meaning |
|-------|------|---------|
| `tex_file` | string | The LaTeX document as given |
| `bib_file` | string | Bibliography(ies) checked (`--bib`, the paper's declared files joined with ", ", or `main_bib`) |
| `total_citations` | number | Distinct cited keys |
| `missing` | array of strings | Cited keys absent from the bibliography, sorted |
| `ok` | bool | `true` when `missing` is empty |

**`dider clean audit --json`**: the audited bibliography is written exactly as without `--json` (in place with a `.bak`, to `-o <file>`, or not at all with `-i`); only the report changes. With `--dry-run --json` no BibTeX preview is printed.

| Field | Type | Meaning |
|-------|------|---------|
| `file` | string | The audited file as given |
| `mode` | string | `in_place`, `output`, or `dry_run` |
| `written_to` | string or null | Path written (the file itself or the `-o` path); `null` for a dry run |
| `backup` | string or null | Backup copy created by this run, if any |
| `summary` | object | `total`, `verified`, `historical_unverified`, `modern_unverified`, `hallucinations`, `serious_notices` (audited items with at least one serious publisher notice: retraction, withdrawal, expression of concern, ...) (numbers), `integrity_score` (percent verified, 0-100, unrounded), `risk` (`LOW`, `MEDIUM`, `HIGH`; at least `MEDIUM` when `serious_notices` is non-zero), `verdict` (string) |
| `duplicates` | object | `removed`: entries folded into an earlier copy (`removed`, `kept`, `reason`, `filled`, `differing`); `suspected`: likely duplicates left alone (`key`, `other`, `reason`, `conflicts`) |
| `updates_unavailable` | number | Verified DOIs whose Crossref update-notice lookup failed this run (re-run later) |
| `entries` | array | One object per audited entry after syntax repair and duplicate removal, in that order (see below) |

Each element of `entries` has `key`, `entry_type`, `title` (string or null) and a `status`:
- `"verified"` with `source` (`manual`, `doi`, `arxiv`, `consensus(...)`, a registry name, or `gemini_ai`), `resolved_title`, and `fixed_doi` (string or null).
- `"unverified"` with `reason` (for example `NOT_IN_REGISTRIES`, `INSUFFICIENT_CONSENSUS`, `DOI_UNREACHABLE` when doi.org could not be reached, or a reason starting with `HISTORICAL` for pre-1950 works).
- `"hallucination"` with `kind`: `"fabricated_doi"` adds `doi` and `status_code` (HTTP status from doi.org, or null); `"semantic_mismatch"` adds `identifier`, `cited_title`, `resolved_title`, and `resolved_venue` (string or null).

Each element also has `updates`, the publisher update notices from Crossref (including Retraction Watch): `check` is `checked` (Crossref answered this run), `carried` (recorded by an earlier audit, not re-checked), `unavailable` (the lookup failed; recorded notices, if any, are kept), or `not_checked`; `notices` is an array of objects with `kind` (`retraction`, `partial_retraction`, `withdrawal`, `removal`, `expression_of_concern`, `correction`, `corrigendum`, `erratum`, `addendum`, `reinstatement`), `serious` (bool), `relation` (`updated_by`, or `notice_for` when the cited DOI is itself a notice), `doi`, `date` (strings or null), and `sources`.
