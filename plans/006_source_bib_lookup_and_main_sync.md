# Plan 006: Local Bibliography Lookup & Master Synchronization (`--source` & `--main`)

## 1. Problem Statement & Motivation

Currently, `dider bibfile refs <paper.pdf>` attempts to resolve every extracted reference against external network registries (Crossref, arXiv, Semantic Scholar, DBLP). This has three significant drawbacks:
1. **Redundant Network Calls & Latency**: In academic workflows, papers in the same field share 40–70% of citations. Repeatedly fetching metadata for foundational papers wastes bandwidth, risks API rate limits, and fails when offline.
2. **Ignoring User-Curated Ground Truth**: Users frequently curate custom keys (e.g. `snoeyink91views`), LaTeX math formatting in titles, or specific field overrides in their master bibliography. External queries ignore this local ground truth and generate synthetic canonical keys.
3. **Lack of Effortless Master Sync**: After extracting verified citations from a new PDF, users must manually copy/merge entries into their master bibliography or run multi-step CLI commands (`dider merge`).

---

## 2. Core Architectural Principles & Invariants

### A. Asymmetric Defaults (Safe Reads, Explicit Writes)
* **Read / Lookup (`-s, --source`)**: Defaults to the configured `main_bib` (if set) whenever `-s` is omitted. Reading is non-destructive, fast, and saves network quota.
* **Write / Target (`-o, --output`)**: Defaults to local file (`<pdf_stem>_refs.bib`). It **never** implicitly writes to `main_bib` without the explicit `--main` flag.

### B. The LaTeX Key Immutability Invariant
* **Existing keys in `main_bib` / source bibliographies are sacred**: They are cited in existing `.tex` documents across projects. 
* Reference extraction must **never** rename or mutate existing keys (e.g., no `OLD:xxx_SEE:yyy` or rewriting keys to comments).
* When a reference matches an existing entry in the source database, the **existing key is preserved** in the output bibliography.

### C. In-Place Field Enrichment
* If a matched entry in `main_bib` is incomplete or marked `unverified` (e.g. `keywords = {unverified}` or missing DOI/pages), and online resolution retrieves canonical publisher metadata:
  * Update its metadata fields (`doi`, `journal`, `volume`, `pages`).
  * Strip `unverified` from `keywords`.
  * **Keep its existing citation key intact**.

### D. Quarantine Unverified Entries from Master Database
* Unresolved references (`UNVERIFIED-...`) are emitted to the local output file (`<pdf_stem>_refs.bib`), but are **strictly excluded from being written to `main_bib`** during `--main` synchronization, preventing OCR noise from polluting the master database.

---

## 3. Detailed Workflow & Data Flow

```mermaid
flowchart TD
    Start[Extract & Parse References from PDF] --> LoadSources[Load Sources: -s files or config main_bib]
    
    LoadSources --> ForEachRef[For Each Parsed Reference]
    
    ForEachRef --> CheckLocal{Match in Source DB?<br/>by DOI or Fuzzy Title}
    
    CheckLocal -->|Yes: Verified & Complete| LocalHit[Reuse Existing Entry & Key<br/>Skip Network Query]
    
    CheckLocal -->|Yes: Unverified/Incomplete| CheckOnlineMode{Online Mode?}
    CheckOnlineMode -->|Yes| FetchCanonical[Query Registry for Canonical Record]
    CheckOnlineMode -->|No| LocalHit
    
    FetchCanonical -->|Success| EnrichInPlace[Update Fields, Clear Unverified<br/>Preserve Existing Key]
    FetchCanonical -->|Fail| LocalHit
    
    CheckLocal -->|No Match: Novel| OnlineOrOffline{Online or Offline?}
    OnlineOrOffline -->|Online| QueryRegistries[Resolve via Crossref / arXiv / etc.]
    OnlineOrOffline -->|Offline| OfflineSynthesize[Synthesize with UNVERIFIED- Key]
    
    QueryRegistries --> CheckResolved{Resolved?}
    CheckResolved -->|Yes| CanonicalEntry[Generate Canonical Key]
    CheckResolved -->|No| OfflineSynthesize
    
    LocalHit --> WriteLocal[Write to Local Target: -o or paper_refs.bib]
    EnrichInPlace --> WriteLocal
    CanonicalEntry --> WriteLocal
    OfflineSynthesize --> WriteLocal
    
    WriteLocal --> CheckMainFlag{--main Flag Set?}
    CheckMainFlag -->|No| Done[Done]
    CheckMainFlag -->|Yes| SyncMain[Sync to main_bib:<br/>1. Update enriched existing entries<br/>2. Append novel verified entries<br/>3. Exclude unverified entries]
    SyncMain --> Done
```

---

## 4. Implementation Steps

1. **CLI Flag Definitions ([`src/commands/bib.rs`](../src/commands/bib.rs))**:
   * Add `-s, --source <PATH>...`: Source `.bib` files for local reference matching.
   * Add `--main`: Sync novel verified entries and updates into configured `main_bib`.
   * Update `run_refs` example and help text keeping short help $\le 20$ lines.

2. **Source Database Loader & Indexer ([`src/commands/refs.rs`](../src/commands/refs.rs))**:
   * Load explicit `-s` sources if specified.
   * If `-s` is empty, check `Config::get("main_bib")`. If non-empty and file exists, load it as default `source_db`.
   * Pre-match parsed references against `source_db` using `Merger::find_duplicate` (DOI + exact/fuzzy title).
   * Short-circuit network calls for complete matching entries.

3. **Master Synchronization Logic ([`src/commands/refs.rs`](../src/commands/refs.rs))**:
   * When `--main` is passed:
     * Check if `main_bib` is configured; bail with clear instruction if not.
     * Acquire exclusive lock and load `main_bib`.
     * Update enriched entries (preserving keys).
     * Append novel verified entries.
     * Log count of added, updated, and quarantined entries.
     * Atomically write back to `main_bib`.

4. **Testing & Quality Gate**:
   * Add unit tests in `src/commands/refs.rs`:
     - Test source bib matching reuses existing key and fields.
     - Test `--main` adds novel verified entries but ignores unverified entries.
     - Test in-place enrichment preserves existing key.
   * Ensure `test_all_subcommand_short_help_line_counts_le_20` passes.
   * Verify all functions strictly $\le 80$ lines.
   * Run `./tools/gate` and reinstall with `./tools/install`.
   * Validate on `examples/pdfs/002.pdf`.
