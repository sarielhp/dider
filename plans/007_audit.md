# Plan 007: Comprehensive Bibliography Audit, In-Place Editing & Hallucination Quarantine (`dider audit`)

## 1. Problem Statement & Motivation

Bibliographies in the LLM era face two major crises:
1. **AI Hallucinations & Frankenstein Citations**:
   * LLMs frequently invent citations or fabricate DOIs.
   * Worse, they produce *semantic identifier mismatches*—attaching real DOIs or real arXiv numbers (e.g. `eprint = {1403.4565}`) to completely unrelated papers (e.g. attaching a quantum physics arXiv paper to a math paper by Athanase Papadopoulos in `001.bib`).
   * Currently, detecting these requires tedious, error-prone manual cross-referencing.
2. **CLI Friction ("The Missing `-i` Frustration")**:
   * Users run long, network-heavy commands (`dider enrich refs.bib`, `dider bib format file refs.bib`) only to realize they forgot `-i` (`--in-place`), leaving their file untouched and scrolling hundreds of lines of BibTeX into terminal history.
   * Conversely, silently mutating files without a safety net risks unrecoverable data loss for users not using Git (e.g. Dropbox/Overleaf workflows).

`dider audit <file.bib>` solves both problems by providing an all-in-one **sanitizer, verifier, enricher, and triage sorter**, paired with an **automatic `.bak` safety net** for in-place modifications across `dider`.

---

## 2. Core Architectural Principles & Invariants

### A. The 3-Tier Authenticity Taxonomy (Hard Proof vs. Absence of Evidence)
Never accuse an authentic historical or obscure paper (e.g. Erdős 1932 or Chebyshev 1878) of being a hallucination simply because it is missing from modern computer science registries.
* **`VERIFIED`**: Proven match in Crossref, DBLP, arXiv, Semantic Scholar, or OpenAlex with high title/author similarity ($\ge 0.70$).
* **`UNVERIFIED`**: Not indexed in standard public registries. Requires human review, but could be a valid book, PhD thesis, or pre-digital paper.
* **`HALLUCINATION` / `FABRICATED`**: Reserved strictly for **hard, forensic proof of falsehood**:
  1. **Semantic Mismatch**: The declared DOI or arXiv ID exists and resolves, but points to a completely different paper (title similarity $< 0.40$).
  2. **Fabricated DOI**: The declared DOI returns HTTP 404 on `doi.org`.
  3. **Frankenstein Citation**: Real author + fabricated title where registries confirm non-existence.

### B. The LaTeX Key Immutability Invariant
* **Never mutate citation keys**: Renaming `@article{p-cc-14, ...}` to `@article{HALLUCINATION_p-cc-14, ...}` breaks all `\cite{p-cc-14}` tags in `.tex` manuscripts and halts compilation.
* Quarantine warnings are placed in:
  1. **Loud `% !!!!!!!!!!!!!!!!!!!!!!!!!!!` comment banners** directly above the entry.
  2. A dedicated **`dider_audit`** field inside the entry (e.g. `dider_audit = {HALLUCINATION: SEMANTIC_MISMATCH}`).

### C. In-Place by Default with Automatic `.bak` Safety Net
* Running `dider audit refs.bib` edits `refs.bib` in-place by default.
* **The Consecutive Run Invariant**: `dider` atomically creates `<file>.bak` before modification. If `<file>.bak` already exists, `dider` preserves the existing backup so an accidental re-run does not overwrite the original pre-dider state.
* **Bypass Flags**:
  * `--dry-run` (or `-c, --check`): Emits preview report without modifying files.
  * `-o, --output <FILE>`: Writes to a separate file, leaving `<file>` untouched.
  * `--no-backup`: Disables `.bak` creation for CI environments.

---

## 3. The 5-Stage Unified `dider audit` Pipeline

```mermaid
flowchart TD
    Start[dider audit file.bib] --> Stage1[Stage 1: Syntax & Entity Normalization<br/>bib fix: parens, en-dashes, DOI/URL prefix strip, venue shortcuts, junk strip]
    
    Stage1 --> Stage2[Stage 2: Registry Verification & Hallucination Audit<br/>Crossref, DBLP, arXiv, Semantic Scholar, OpenAlex]
    
    Stage2 --> CheckStatus{Classify Status}
    CheckStatus -->|Title Sim >= 0.70| StVerified[VERIFIED]
    CheckStatus -->|No Match in APIs| StUnverified[UNVERIFIED]
    CheckStatus -->|DOI/arXiv Sim < 0.40 or 404| StHallucination[HALLUCINATION]
    
    StVerified --> Stage3[Stage 3: Metadata Enrichment<br/>Fill missing DOIs, URLs, volume, pages, venues<br/>Stamp dider_en and dider_audit = VERIFIED]
    StUnverified --> Stage3B[Stamp dider_audit = UNVERIFIED]
    StHallucination --> Stage3C[Stamp dider_audit = HALLUCINATION<br/>Generate Loud Comment Banner]
    
    Stage3 --> Stage4[Stage 4: Triage Partitioning & Formatting<br/>1. Verified Entries<br/>2. Unverified Entries<br/>3. Quarantined Hallucinations]
    Stage3B --> Stage4
    Stage3C --> Stage4
    
    Stage4 --> Stage5[Stage 5: Atomic In-Place Write & Backup<br/>1. Create file.bib.bak if not present<br/>2. Atomically replace file.bib<br/>3. Print Citation Integrity Report to Terminal]
    Stage5 --> End[Complete]
```

### Partitioned Output Layout Example
```bibtex
% =============================================================================
% 1. VERIFIED & CANONICAL ENTRIES (10)
% =============================================================================

@article{bfprt-tbs-73,
  author         = {Blum, Manuel and Floyd, Robert W. and Pratt, Vaughan and Rivest, Ronald L. and Tarjan, Robert Endre},
  title          = {Time bounds for selection},
  journal        = jcss,
  volume         = {7},
  number         = {4},
  pages          = {448--461},
  year           = {1973},
  doi            = {10.1016/s0022-0000(73)80033-9},
  dider_audit    = {VERIFIED},
  dider_en       = {2026-09-14}
}

% =============================================================================
% 2. UNVERIFIED / UNINDEXED ENTRIES (Needs manual review) (1)
% =============================================================================

@article{e-bbp-32,
  author         = {Erd{\H{o}}s, Paul},
  title          = {Beweis eines {Satzes} von {Tschebyschef}},
  journal        = {Acta Scientiarum Mathematicarum (Szeged)},
  volume         = {5},
  pages          = {194--198},
  year           = {1932},
  dider_audit    = {UNVERIFIED: NOT_IN_REGISTRIES}
}

% =============================================================================
% 3. SUSPECT / PROVEN HALLUCINATIONS (Action required) (1)
% =============================================================================

% !!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!
% [HALLUCINATION: SEMANTIC IDENTIFIER MISMATCH]
% Cited: "Chebyshev and the cutting of clothes" by Athanase Papadopoulos
% Resolved arXiv:1403.4565 -> "Coherent control of fluxonium qubits" by G. Zhu et al.
% Action: Remove or replace the bogus eprint field.
% !!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!
@article{p-cc-14,
  author         = {Papadopoulos, Athanase},
  title          = {Chebyshev and the cutting of clothes},
  journal        = {Bhavana},
  volume         = {4},
  number         = {2},
  pages          = {55--67},
  year           = {2020},
  eprint         = {1403.4565},
  archiveprefix  = {arXiv},
  primaryclass   = {math.HO},
  dider_audit    = {HALLUCINATION: SEMANTIC_MISMATCH (eprint 1403.4565 resolves to 'Coherent control of fluxonium qubits')}
}
```

---

## 4. In-Place Editing by Default: Command Scope

To end the "-i frustration" while protecting destructive commands, the following rollout applies:

### A. In-Place by Default (with Automatic `.bak`)
1. **`dider audit <file>`**: Full audit, cleaner, verifier, triage.
2. **`dider enrich <file>`**: Metadata enrichment.
3. **`dider bib format file <file>`**: Whitespace, alignment, field order.
4. **`dider bib fix <file>`**: Syntax repairs, entity normalization.
5. **`dider enrich versions <file>`**: Appends companion versions.

### B. Protected Commands (Explicit `--write` / `-i` Required)
* **`dider bib format keys <file>`**: Rewriting citation keys breaks external LaTeX `\cite{...}` calls across projects. Must remain explicit.
* **`dider bib fix --strip-junk-fields <file>`**: Deleting fields permanently requires explicit user intent.

### C. Strict Read-Only Commands (Never Mutate)
* `dider bib lint <file>`
* `dider bib stats <file>`
* `dider bib find <query>`
* `dider latex check <file.tex>`

---

## 5. Implementation Roadmap

1. **Safety Backup Utility ([`src/fs_utils.rs`](../src/fs_utils.rs))**:
   * Implement `ensure_backup_file(path: &Path) -> anyhow::Result<Option<PathBuf>>`.
   * Preserves existing `.bak` to prevent consecutive-run overwrites.
2. **Command Definition ([`src/main.rs`](../src/main.rs), [`src/commands/audit.rs`](../src/commands/audit.rs))**:
   * Add top-level `dider audit <file>` CLI command.
   * Flags: `--dry-run`, `-o, --output`, `--no-backup`, `--keep-junk-fields`, `-t, --threads`.
3. **Pipeline Orchestrator ([`src/commands/audit.rs`](../src/commands/audit.rs))**:
   * Integrate `fix` normalization pass.
   * Run parallel registry verification using `Transport` and `Matcher::score_similarity`.
   * Enrich verified entries via `Enricher`.
   * Partition database into 3 blocks (Verified, Unverified, Hallucination) with comment banners.
   * Atomically replace file and emit terminal report.
4. **Update Defaults for `enrich`, `format file`, and `fix`**:
   * Default to in-place write with auto-backup unless `--dry-run` or `-o` is given.
5. **Verification & Quality Gate**:
   * Run `tools/gate` (fmt, clippy, unit & integration tests).
   * Test against `examples/bib/in/001.bib`.
