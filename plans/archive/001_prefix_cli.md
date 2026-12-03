# Plan 001: Clean-Slate 1-Letter Prefix CLI & Command Unification

## 1. Executive Summary

Since the tool has no external production users yet, we can discard all legacy shims, cruft, and backward-compatibility overhead.

This enables a **pure, clean-slate 4-pillar command hierarchy** where:
1. Every top-level command maps to a **unique, single-character prefix** (`b`, `c`, `e`, `l`).
2. Every major subcommand maps to a **unique 1-letter or 2-letter action**.
3. Examples are strictly accessed via the global **`-E` / `--examples`** flag, completely removing `examples` as a subcommand and eliminating all `e` collisions.
4. All hidden legacy top-level variants (`add`, `find`, `stats`, `merge`, `download`, `format-keys`, `fix-keys`, `extract`, `check-citations`) are **permanently removed**.
5. `lint` is moved under `bibfile` (`dider bibfile lint` $\to$ `dider b l`).

---

## 2. The 4 Canonical Top-Level Pillars

| Prefix | Command | Canonical Domain |
| :---: | :--- | :--- |
| **`b`** | **`bibfile`** | Everything bibliography: `add`, `extract`, `find`, `format`, `lint`, `merge`, `stats` |
| **`c`** | **`config`** | User configuration: `init`, `show`, `set`, `set-main`, `set-key`, etc. |
| **`e`** | **`enrich`** | Academic enrichment & asset fetching: `metadata`, `download` |
| **`l`** | **`latex`** | LaTeX manuscript auditing: `check`, `fix-keys` |

*(Global Modalities: `-h/--help` for help, `-E/--examples` for workflows, `-V/--version` for version)*

---

## 3. Subcommand Map & 2-Letter Combinations

### `bibfile` (`b`)
- `dider b a <source>` $\longrightarrow$ `bibfile add`
- `dider b e <file.tex>` $\longrightarrow$ `bibfile extract`
- `dider b l <file.bib>` $\longrightarrow$ `bibfile lint`
- `dider b m <source.bib>` $\longrightarrow$ `bibfile merge`
- `dider b s` $\longrightarrow$ `bibfile stats`
- `dider b f <file.bib>` $\longrightarrow$ `bibfile format` (with subcommands `file` and `keys`)
- `dider b fi <query>` $\longrightarrow$ `bibfile find`

### `latex` (`l`)
- `dider l c <file.tex>` $\longrightarrow$ `latex check`
- `dider l f <file.tex>` $\longrightarrow$ `latex fix-keys`

### `config` (`c`)
- `dider c s` $\longrightarrow$ `config show`
- `dider c i` $\longrightarrow$ `config init`
- `dider c m <path>` $\longrightarrow$ `config set-main`

### `enrich` (`e`)
- `dider e m <file.bib>` $\longrightarrow$ `enrich metadata`
- `dider e d <file.bib>` $\longrightarrow$ `enrich download`

---

## 4. Execution Architecture

### 1. Prune Legacy Cruft & Shims
In `src/main.rs`:
- Delete hidden legacy variants from `enum Commands`: `Add`, `Find`, `Stats`, `Merge`, `FormatKeys`, `Download`, `FixKeys`, `Extract`, `CheckCitations`.
- Delete `dispatch_legacy_command`.
- This removes ~100 lines of dead code and permanently eliminates all top-level candidate collisions.

### 2. Remove `Examples` Subcommand Variants
- Remove `Examples` from `Commands`, `BibAction`, `LatexAction`, `ConfigAction`, `EnrichAction`, `FormatAction`.
- The existing global `-E / --examples` flag handles all example requests uniformly.

### 3. Move `Lint` to `BibAction`
- Move `Lint(commands::lint::LintArgs)` into `BibAction`.
- `dider bibfile lint <file.bib>` (shortcut: `dider b l <file.bib>`).

### 4. Deterministic Prefix & Alias Mechanics
- Add explicit aliases on top-level commands:
  - `bibfile`: `alias = "b"`, `alias = "bib"`
  - `config`: `alias = "c"`
  - `enrich`: `alias = "e"`
  - `latex`: `alias = "l"`
- Add explicit sub-aliases on action variants:
  - `add`: `alias = "a"`
  - `extract`: `alias = "e"`
  - `lint`: `alias = "l"`
  - `merge`: `alias = "m"`
  - `stats`: `alias = "s"`
  - `check`: `alias = "c"`
  - `metadata`: `alias = "m"`
  - `download`: `alias = "d"`
- Enable `infer_subcommands = true` across the hierarchy so partial abbreviations (`dider b ext`) also work naturally.
- Add an argv normalization pass in `main.rs` before `preprocess_args` so that abbreviated forms (`dider b f -i refs.bib`) expand before default subcommand rewriting.

### 5. Prerequisites Patched Along the Way
- In `src/ai.rs`: resolve `GEMINI_API_KEY` using `Config::gemini_api_key_resolved()` and use `config.gemini_model`.
- In `src/formatter.rs`: exempt `file`, `url`, `doi`, `eprint` from 78-column line wrapping.

---

## 5. Verification & Tests
- Unit test all 1-letter and 2-letter shortcuts in `src/main.rs`.
- Verify `-E` works across all contexts (`dider -E`, `dider b -E`, `dider b e -E`).
- Ensure `./tools/gate` passes cleanly with 0 warnings.
- Rebuild and install with `./tools/install`.
