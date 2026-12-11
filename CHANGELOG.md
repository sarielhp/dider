# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- `dider bibfile import <file.ris|file.json>`: converts RIS and CSL-JSON records (publisher, Zotero, Mendeley, Crossref exports) to BibTeX with SPECS.md keys, LaTeX-safe text, month macros, and venue shortcuts, and appends them like `bibfile add` (to `-f`, `main_bib`, or stdout). Records already in the target (same DOI or title) are skipped; a distinct work with a taken key gets a collision suffix. The format is detected from the content.
- `dider bibfile export <file.bib> --format ris|csl-json [-o FILE]`: writes a bibliography as RIS or CSL-JSON with `@string` macros expanded (file, then shortcuts, then month names), crossref fields inherited, LaTeX converted to Unicode, names split into family/given, and case-protected title text kept as CSL `nocase` spans.

### Fixed

- `@string` definitions keep the padding inside their braces (`@string{pre = {Proc. }}` was rewritten as `{Proc.}` by every command that rewrites the file), so concatenations such as `pre # SODA` keep their space, in the file and in exports.

### Changed

- `dider bibfile import` writes LaTeX-safe text: `^`, `~` and a lone `\` become text commands, an unpaired `$` is escaped, and RIS `N1` notes are imported. `dider bibfile export` keeps `howpublished`, turns an arXiv `eprint` into its URL, and keeps math with sub- or superscripts as TeX so a round trip restores it.
- `dider bibfile -h` omits the one-line description (still shown by `dider -h` and `dider bibfile -H`) to keep the short help within 21 lines with thirteen subcommands.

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
