# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.2.49] - 2026-12-25

## [0.2.48] - 2026-12-25

## [0.2.47] - 2026-12-25

## [0.2.46] - 2026-12-25

## [0.2.45] - 2026-12-25

## [0.2.44] - 2026-12-25

## [0.2.43] - 2026-12-25

## [0.2.42] - 2026-12-25

## [0.2.41] - 2026-12-24

## [0.2.40] - 2026-12-11

### Changed
- `dider latex preflight <paper.tex>` without `-b` now uses the paper's own bibliography — the existing `.bib` files named by `\bibliography` / `\addbibresource` (following `\input`) — and reports their unused entries, as with an explicit `-b`. Only when the document declares none does it fall back to the configured `main_bib` (the global one, else the project one), so `--nocfg` no longer fails when the paper names its bibliography.

### Fixed
- `bibfile lint` and `latex preflight` no longer report required fields an entry inherits through `crossref` (one level, BibTeX rules: parent title → booktitle).
- `audit` summary counts serious publisher notices (`serious_notices` in JSON); risk is at least MEDIUM and the all-clear verdict changes when a cited work is retracted or withdrawn.
- values that lost their outer braces (e.g. `title = {{X}}: {{Y}}`, written by the old Ruby formatter) are re-wrapped when reading a file; `lint` reports them as errors and `fix` lists them.
- `url`/`doi` fields that reference an @string macro are no longer braced into literal text.
- long concatenated values starting with a braced piece (e.g. `{Proc. } # SOCG`) are no longer corrupted by line wrapping.
- `@preamble` forms the raw scanner reads are no longer rejected by the nom or biblatex validation pass.
- writing through a dangling symlink creates the referent and keeps the link (was: replaced the link); symlink loops fail; backing up a FIFO/directory fails instead of hanging; a lock guard never deletes another process's lock file.
- RIS/CSL-JSON import and export: 14 bugs (name particle order, case-insensitive CSL types, HTML entities, dates with month names/ISO times/seasons, multi-range pages, RIS records split by embedded newlines, DOI URLs with upper-case hosts, corporate authors braced, \href/\cite in exported text, crossref chains, escaped URLs, `export -o` resolving to the input file).
- `-o` on fix/format/enrich/audit creates missing parent directories; `verify --note` rejects unbalanced braces; `format file --rewrite-keys --no-rewrite-keys` conflicts; `latex fix-keys` refuses case-colliding keys; `latex fix-keys-one` locks/reads all files first and rolls back on failure; `latex extract -o` guard handles `sub/../` and symlinked spellings.
- citation keys: `~` ties separate name words (U.~Feige → f), empty author falls back to editor, ð/þ/ı/ſ/ẞ fold, year field "n.d." falls back to date, pre-1800 years give their 2 digits (1644 → 44), a panic on non-ASCII digits in year, $$…$$/multiline math and \$ in titles, Unicode hyphens split title words, collision counters per base+tag, -journal/-book tags kept, tags lowercased.
- LaTeX scanning: `\\cite` after a line break is not a citation; citations inside verbatim/lstlisting/minted/comment environments and \verb are ignored; \setcitestyle options are not keys; \Supercites/\Footcites take every group; \subfile is followed; Latin-1 .tex files are read; deep \input chains report the nesting error.
- `latex check` no longer reports macro parameters (`#1`, `#2`, `1`) from `\newcommand{\citeY}[2]{\cite[#1]{#2}}`-style definitions as missing citations.
- dedup/merge: accents and LaTeX markup no longer stop title/author matches; leading zeros and braces in pages/volumes are not conflicts; nested venue macros expand; a duplicate's dider_note/audit and keywords are kept; merge picks the best fuzzy match and the first entry for a shared DOI.
- enrichment: generic titles / sole common surnames / far years / clear venue mismatches can no longer reach auto-accept; *_alt fields only from same-work candidates; proportional author agreement; accents folded when comparing.
- lint: xdata inheritance, Unicode case folding for key collisions, `{}`-style empty required fields, macro DOIs, `\$` in titles, undefined macros inside @string/@preamble, @conference requires booktitle, whitespace-only duplicate fields are warnings, linear-time checks (20k entries 3.6x faster), `--json` prints JSON on parse errors.
- config: global `config set` inside a project no longer copies local values into the global file; `--local` set keeps keys of an existing .dider/config.toml; local writes are locked; malformed config files are errors naming file and line (no silent defaults); invalid booleans rejected; TOML writes keep comments; `~` and whitespace in DIDER_* paths; `--nocfg` errors say to pass -f/--bib.
- Unicode/LaTeX: stacked accents ({\'{\^e}} → ế), \url and \href targets kept verbatim, escaped dollars before math, dotless i under any upper accent, a % comment after the entry key, quoted @string values containing ")" or "@".
- PDF reference parsing: authors with et al./&/particles/dotless initials no longer swallow the title; 2019a and pre-1900 years; arXiv refs become misc+eprint; ligatures and OCR l-for-1; journal volume(issue):pages split; DOIs/URLs broken across lines rejoined but stop at sentence ends.
- network cache: entries keyed by URL + service + Accept (doi.org JSON and BibTeX answers no longer collide; old entries are re-fetched once); offline mode no longer lets the Crossref title importer go online; an incompatible or read-only cache file falls back with one warning instead of failing silently; cache sidecar files are private (0600).
- `bibfile refs`: keys unique case-insensitively; `--append` skips entries already in the target (DOI/title) so re-running adds nothing; `--main` sync keeps macro references and no longer merges distinct papers that share a key up to case; `-o` refuses the input PDF or the main bib; `--audit -o -` keeps the report off stdout.
- title protection never inserts braces inside math; \url{…}/\cite{…} are not read as accented letters; title_names.tsv writes are locked and merged (concurrent runs and hand edits survive), malformed lines are skipped.
- audit: re-running gives the same verdicts; a missing title is "insufficient evidence", not a hallucination; unreachable arXiv is "unchecked"; arXiv ids with versions/old style/DOI form handled; æ/œ/ß fold; "et al." is not an author; a journal name is not replaced by a different venue; `-o` pointing at the input is locked.
- `bibfile fix` normalization: page ranges with spaces/triple dashes/letters/roman numerals/Unicode dashes become `--`; more DOI URL prefixes stripped (dx., www., DOI:, upper case); macro-valued pages/doi/url never touched; URL escapes (\_ \& \# \~{}) unescaped outside \url{}; Har--Peled braces once; initials J.-P. untouched; whitespace/zero-width-only fields dropped; `@` inside % comments stays a comment.
- `latex check`/`preflight` find the paper's bibliographies like BibTeX (paper dir, BIBINPUTS, kpsewhich, matching main_bib); names in unused \if branches only warn; a named bib that exists nowhere is an error instead of a silent fallback; `\nocite{*}` counted; `-o` cannot overwrite the paper/bibs through missing-dir `..` paths; keys defined differently in two of the paper's bibs get one grouped warning.
- `latex extract`: case-insensitive and former-key citations resolve to the entry once; @string definitions ordered before use; macros used only in @preamble and shortcut venue macros are included; cyclic crossref/xdata no longer crashes the biblatex engine.

- `dider latex fix-keys` no longer suggests `fix-keys-one` for a bibliography where a key moved to another entry; it now says those `\cite` commands must be updated by hand.

### Internal
- Large modules split into submodules and companion test files; pedantic Clippy lints fixed; parameter structs replace long argument lists; commands return errors instead of exiting; dead code removed.
- New test suites: corpus invariants (idempotence, nom/biblatex parity, preservation), generated-input invariants, a BibTeX .bbl differential test, and serialized environment-mutating tests.

## [0.2.39] - 2026-12-11

### Added
- `dider latex fix-keys <paper.tex>` now re-keys the paper's bibliography and rewrites its `\cite` keys in one
  step. It finds the `.bib` files from `\bibliography` / `\addbibresource` (following `\input`), or takes them
  from `-b` (repeatable), re-keys each as `dider bibfile format keys -i` does (`-s/--key-style` accepted), then
  updates `\cite` commands in the document and its `\input` files. All files are written together or not at
  all; changed files are backed up to `<file>.bak` (`--no-backup` skips this); `-c/--dry-run` prints the
  old -> new mapping and writes nothing. Key collisions across `.bib` files and keys shared by two entries of one file
  stop the run, and the globally
  configured main bibliography is never re-keyed through discovery.
- `dider latex preflight <paper.tex> [-b refs.bib] [-o out.bib] [--no-audit]`: one read-only pre-submission check. It reports missing citations (across `\input` files) and, with `-b`, unused entries, builds the minimal extracted `.bib` (cited entries, crossref parents, and only the referenced `@string` macros), lints it, and runs the registry audit of the extracted entries, including its check for publisher update notices. The report ends with a PASS/FAIL line, and the exit status is non-zero on missing citations, lint errors, or audit findings (fabricated or wrong DOIs, identifiers resolving to a different work, a retraction, withdrawal or expression of concern, also one recorded in `dider_update` by an earlier `dider audit`; corrections and errata are shown as notes). The `.tex` files and the source bibliography are never modified. The extracted `.bib` is written only with `-o`. The audit is skipped with `--no-audit` or when network requests are disabled, and reported as inconclusive when registries are unreachable. Without `-b` it reads the same bibliography as `dider latex extract` (the global `main_bib`, else the project one).
- `dider audit` flags publisher update notices from Crossref (which includes the Retraction Watch database):
  retractions, withdrawals and expressions of concern are serious; corrections and errata are informational.
  Each flagged entry gets a `%% dider-audit:` banner and a `dider_update` field with the notice DOI and date,
  and the terminal report has a "Publisher Update Notices" section. One Crossref works lookup is made per
  verified DOI; the record is shared with the Crossref resolver and cached. The field ends with a
  `for:<doi>` item naming the DOI it was read for: when the entry keeps that DOI but Crossref gives no
  answer (offline, rate limited, or `-s` without `crossref`), the recorded notices are kept; when the DOI
  changed or was removed, the stale field is dropped. DOIs whose Crossref lookup failed are counted in the
  report so an unchecked entry is not mistaken for a clean one.
- `enrich metadata` records unresolved alternatives instead of silently choosing or dropping them: when sources disagree with the entry or with each other, or a candidate of the same kind (preprint, conference, journal, book) scores within 0.10 below `--min-score`, the differing `doi`, `title`, `year`, `volume` or `pages` values are written to `<field>_alt` (`_alt2`, `_alt3`) with a `%% dider-enrich: <field>_alt from <sources>` comment. Reruns merge without duplicates.
- `bibfile lint` lists entries with `*_alt` fields as `[INFO]` lines (not errors).
- `--json` on `dider audit`, `dider bibfile lint`, `dider bibfile stats`, and `dider latex check`: prints one JSON document on stdout (fields documented in docs/guide.md, "Machine-Readable JSON Output"); human-readable output goes to stderr or is suppressed, and exit codes are unchanged. `audit --json` writes the same bibliography as without `--json`; with `--dry-run` it prints no BibTeX preview. The audit document lists each entry's publisher update notices (`updates`) and the count of failed notice lookups (`updates_unavailable`); the lint document includes the `infos` lines about unresolved `*_alt` alternatives.
- `dider undo <file>`: restores a file from the `<file>.bak` backup that in-place rewrites keep. The file and backup are swapped atomically (`renameat2(RENAME_EXCHANGE)` on Linux, crash-safe staged swap otherwise), so running `undo` again switches back. Symlinks are followed to the file dider actually wrote, a missing file is restored from its backup, an identical backup is reported without changes, and a missing backup fails with a non-zero exit.
- `dider bibfile import <file.ris|file.json>`: converts RIS and CSL-JSON records (publisher, Zotero, Mendeley, Crossref exports) to BibTeX with SPECS.md keys, LaTeX-safe text, month macros, and venue shortcuts, and appends them like `bibfile add` (to `-f`, `main_bib`, or stdout). Records already in the target (same DOI or title) are skipped; a distinct work with a taken key gets a collision suffix. The format is detected from the content.
- `dider bibfile export <file.bib> --format ris|csl-json [-o FILE]`: writes a bibliography as RIS or CSL-JSON with `@string` macros expanded (file, then shortcuts, then month names), crossref fields inherited, LaTeX converted to Unicode, names split into family/given, and case-protected title text kept as CSL `nocase` spans.

### Changed
- The previous `dider latex fix-keys` behavior (rewrite `\cite` keys from existing `% former-key:` comments
  without changing the bibliography) is now `dider latex fix-keys-one`. Rename hints printed by
  `bibfile format`, `bibfile format keys`, and merges now point to `fix-keys-one`.
- `dider latex check` without `--bib` under `--nocfg` now says to pass `--bib`, instead of suggesting `dider config init`.
- `bibfile format` places `*_alt` fields right after their base field, and writes `doi_alt`/`url_alt` verbatim like `doi`/`url`.
- Merging duplicates (`bibfile merge`, `bibfile fix`, `latex extract`) unites their `*_alt` alternatives; `bibfile merge` keeps them even from an unverified duplicate it otherwise skips (not from one marked as a hallucination).
- A DOI whose record nearly matches the entry (within 0.10 below `--min-score`) is kept and its differing values recorded as alternatives, instead of being moved to `doi_wrong`. While such a DOI is kept, a match that does not carry the same DOI fills no missing fields (it may be another version of the work); its values are only recorded as alternatives. DOIs that fail verification or do not resolve (HTTP 404) are never recorded as `doi_alt`.
- `<file>.bak` now holds the version before the most recent in-place rewrite, so `dider undo` reverts exactly the last write. Previously it was written once and kept the pre-dider original, which made `undo` restore the oldest version. A rewrite that changes nothing keeps the existing backup.
- In-place writes that kept no backup now save one too: `bibfile add <doi>`, `bibfile merge`, `bibfile pdf`, `bibfile refs` (existing output file and `--main` sync), `bibfile format keys -i`, and `latex fix-keys-one` (for the `.tex` file); `latex fix-keys`, `latex preflight -o`, `bibfile import`, and `bibfile export -o` follow the same rule. Overwriting an existing `-o` output (`audit`, `bibfile fix`, `bibfile format file`, `enrich`, `enrich versions`) backs it up as well, unless `--no-backup` is given.
- `bibfile extract` fails and rolls the target back if its backup cannot be written.
- `bibfile extract` backs up the target once per successful run (also when it only adds entries), instead of only when pruning; a failed run no longer touches the backup.
- `dider bibfile import` writes LaTeX-safe text: `^`, `~` and a lone `\` become text commands, an unpaired `$` is escaped, and RIS `N1` notes are imported. `dider bibfile export` keeps `howpublished`, turns an arXiv `eprint` into its URL, and keeps math with sub- or superscripts as TeX so a round trip restores it.
- `dider bibfile -h` omits the one-line description (still shown by `dider -h` and `dider bibfile -H`) to keep the short help within 21 lines with thirteen subcommands.
- `dider enrich metadata` (and automatic enrichment) now queries the Tier 1 APIs for an entry concurrently instead of one after another, so an entry takes about as long as its slowest API. Results are still merged in a fixed provider order, so the output is identical to the sequential version. A failing or slow API no longer delays the others. Local DBLP lookups run on a blocking thread so they do not stall the network requests.

### Fixed
- Merging duplicates keeps the removed entry's publisher update notices. `bibfile fix` and `dider audit` unite a `dider_update` recorded for the kept entry's DOI with the kept entry's own notices (the report lists it as filled) and keep one recorded for another DOI as a `% dider: merged [key] had dider_update = {...}` comment; `bibfile merge` unites the notices of a verified duplicate recorded for the same DOI. Before, a retraction flag on the removed duplicate was dropped.
- `latex fix-keys` writes its `<file>.bak` backups only after every file is in place, so a failed run no longer replaces the backups of an earlier write.
- `bibfile format file -o <out> --no-backup` no longer backs up an existing `<out>`.
- `dider -h` fits in 21 lines again: the tagline sits directly above the usage line.
- `dider latex extract` honors `\nocite{*}`: every entry of the source bibliography is extracted, as BibTeX would print it. `dider latex preflight` treats such entries as cited (none are reported unused).
- Audit title comparison ignores the `RETRACTED:` / `RETRACTED ARTICLE:` prefix that registries add to
  retracted works, so they are no longer misclassified as semantic mismatches.
- `enrich metadata --overwrite` no longer replaces an `@string` macro reference (such as `journal = CJ`) with expanded text.
- `@string` definitions keep the padding inside their braces (`@string{pre = {Proc. }}` was rewritten as `{Proc.}` by every command that rewrites the file), so concatenations such as `pre # SODA` keep their space, in the file and in exports.

## [0.2.38] - 2026-12-02

## [0.2.37] - 2026-11-19

## [0.2.36] - 2026-11-10

## [0.2.35] - 2026-11-06

## [0.2.34] - 2026-11-06

## [0.2.33] - 2026-11-06

## [0.2.32] - 2026-11-06

## [0.2.31] - 2026-11-06

## [0.2.30] - 2026-11-05

## [0.2.29] - 2026-11-05

## [0.2.28] - 2026-11-05

## [0.2.27] - 2026-10-30

## [0.2.26] - 2026-10-30

## [0.2.25] - 2026-10-15

### Fixed
- `bibfile extract` now honors the host `latexmkrc` instead of isolating from it, so a configured engine (e.g. XeLaTeX) and output directory are respected; citation keys are discovered from the generated `.aux`/`.bcf` files wherever latexmk places them.

### Security
- Update `rustls` to 0.23.46 and `quinn-proto` to 0.11.18 to resolve seven transitive dependency advisories.

## [0.2.24] - 2026-10-11

### Changed
- Adopt repository-local standards workflow: locked offline builds/tests, required release analyzers, verified atomic publication and resumable releases, and declared installation targets with content/permission verification.
- Remove unadvertised CLI aliases and abbreviations; examples use canonical commands and `-E`.
- Make cargo-geiger an optional unsafe-usage inventory, disabled by default; retain strict failures when explicitly enabled.

### Fixed
- Upgrade quick-xml and rustls to resolve three security advisories, retaining XML entity references during DBLP ingestion.

## [0.2.23] - 2026-10-11

## [0.2.22] - 2026-09-22

## [0.2.21] - 2026-09-22

## [0.2.20] - 2026-09-20

## [0.2.19] - 2026-09-17

### Added
- Local project configuration discovery (`.config/dider/config.json`) with relative path resolution.
- Automatic discovery of single `.bib` file in current directory during `dider config init`.
- Clean path display formatting across all commands (`min.bib` for local, `~/...` for home files).

### Changed
- Fast immediate `doi2bib` resolution for DOI URLs, bypassing web search and AI fallbacks.

## [0.2.18] - 2026-09-17

## [0.2.17] - 2026-09-16

## [0.2.16] - 2026-09-16

## [0.2.15] - 2026-09-15

## [0.2.14] - 2026-09-12

## [0.2.13] - 2026-09-12

## [0.2.12] - 2026-09-09

## [0.2.11] - 2026-09-07

## [0.2.10] - 2026-09-06

## [0.2.9] - 2026-09-05

## [0.2.8] - 2026-09-05

## [0.2.7] - 2026-09-05

## [0.2.6] - 2026-09-05

## [0.2.5] - 2026-09-04

## [0.2.4] - 2026-09-03
### Changed
- Promoted active Rust implementation to repository root (`src/`, `Cargo.toml`).
- Archived legacy Ruby implementation to `ruby/`.
- Updated all development workflow scripts (`tools/gate`, `tools/install`, `tools/bump`, `tools/benchmark`, `tools/test.sh`, `tools/check.sh`).

### Added
- `tools/audit_openai`: Adversarial AI systems and soundness auditor with dual-backend support (Codex CLI / direct OpenAI API).

### Fixed
- Slice indexing panic hazard in `src/ai.rs`.

## [0.2.2] - 2026-09-03

## [0.2.1] - 2026-09-03

## [0.2.0] - 2026-09-02
### Added
- **3-Tier Progressive Enrichment Engine** (`BibManager::Enricher`):
  - **Tier 1 (Direct APIs)**: Concurrent querying of DBLP, Crossref, arXiv, and OpenAlex with multi-candidate field aggregation.
  - **Tier 2 (Web Search Fallback)**: Zero-dependency DuckDuckGo Lite candidate DOI and publisher link discovery (`BibManager::WebSearch`).
  - **Tier 3 (AI Fallback)**: Google Gemini 3.5 Flash integration (`BibManager::GeminiClient`) with automatic rate pacing (15 RPM) to translate informal/working titles to published archival papers.
- **Ground-Truth DOI Negotiation**: Automatic publisher verification and canonical pagination retrieval via `doi.org` content negotiation (`BibManager::Fetcher.fetch_doi`).
- **CLI Options for `enrich`**: Added `--[no-]web-search`, `--[no-]ai`, and `--tiers LIST` flags.
- **In-Terminal Gemini Onboarding**: Added `bib_manager config guide-gemini` and key source inspection in `config show`.
- **Developer Acceleration & Testing Tooling**:
  - `tools/gate`: Sub-second developer quality gate integrating `rubocop-daemon` and RSpec.
  - `tools/test_light` and `tools/test_long`: Tiered testing suite separating fast unit checks from deep live benchmarks.
  - `tools/benchmark --ruby-only`: Fast mode evaluating native performance in ~25s without external `btac` timeout cycles.
  - Automated 5-bump milestone guard in `tools/bump`.
- Global PATH and `$GEMINI_API_KEY` configuration across Bash (`~/.bashrc`) and Fish (`~/.config/fish/config.fish`).

## [0.1.2] - 2026-09-02
### Added
- Native parallel metadata resolution engine replacing external `btac` dependency.
- Resolvers for DBLP (`BibManager::Resolvers::Dblp`), Crossref (`BibManager::Resolvers::Crossref`), arXiv (`BibManager::Resolvers::Arxiv`), and OpenAlex (`BibManager::Resolvers::OpenAlex`).
- Multi-field scoring and fuzzy matching via `BibManager::Matcher`.
- Multi-threaded worker queue in `BibManager::Enricher`.
- CLI options for `enrich`: `--threads`, `--sources`, `--overwrite`, and `-o`.
- RSpec test suite in `spec/` for matcher, resolvers, and enricher.

### Changed
- Enhanced `bib_manager add` with fallback title search using native resolvers.
- Configured `.rubocop.yml` to maintain 100% compliance across all 41 project files.

## [0.1.1] - 2026-09-02
### Added
- `tools/install` script for automated gem building and installation.

### Changed
- Updated `README.md` with `tools/install` instructions.
- Refined `.gitignore` to avoid ignoring repository documentation in `doc/` and added runtime/test ignores.

## [0.1.0] - 2026-09-02
### Added
- Initial project setup and directory structure.
- Implementation of `SPECS.md` and `AGENTS.md` guidelines.
- Basic tooling (`tools/check.sh`, `tools/test.sh`, `tools/bump`).
