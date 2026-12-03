# Plan 003: Global Auto-Enrichment on Write & Provenance Stamping

## 1. Executive Summary

This plan specifies the architecture for **Global Auto-Enrichment on Write** and **`btac`-style Provenance Stamping (`dider_enriched = {YYYY-MM-DD}`)**.

Whenever `dider` introduces a new BibTeX entry into a bibliography—whether through `add`, `pdf`, `merge`, or `extract`—the entry automatically passes through the progressive enrichment pipeline. Enriched entries are stamped with a date tag (`dider_enriched`), turning bibliographies into self-healing databases that never perform redundant network queries.

---

## 2. Configuration (`config.toml` & `config.json`)

`dider` supports both `~/.config/dider/config.toml` (default) and `~/.config/dider/config.json` (backward-compatible sync).

### Configuration Options
```toml
# Automatically route new entries through enrichment when added/merged/extracted
auto_enrich = true

# Stamp enriched entries with dider_enriched = {YYYY-MM-DD}
mark_enriched = true
```

And in JSON:
```json
{
  "auto_enrich": true,
  "mark_enriched": true
}
```

CLI Configuration Commands:
```bash
dider config set auto-enrich on
dider config set mark-enriched on
```

---

## 3. Scope: Universal Write Paths

Auto-enrichment applies to all commands that create or import bibliography entries:

1. **`dider bibfile add <source>`**:
   - Resolves identifier/URL $\to$ runs enrichment $\to$ writes stamped entry to target bibliography.
2. **`dider bibfile pdf <file.pdf>`**:
   - Extracts metadata from digital or scanned PDF $\to$ runs enrichment $\to$ attaches `file = {...}` $\to$ writes stamped entry.
3. **`dider bibfile merge <source.bib> [target.bib]`**:
   - Any newly incorporated or merged entries from `<source.bib>` are enriched before saving into `target.bib`.
4. **`dider bibfile extract <latex-file>`**:
   - Cited entries synced into `<latex-file>.bib` (or `-o <target.bib>`) are verified and enriched.

---

## 4. The Provenance Mark: `dider_enriched`

Inspired by `btac`'s `BTACqueried` flag, `dider` stamps completed entries with a date-based provenance field:

```bibtex
@article{Knuth1984,
  author         = {Donald E. Knuth},
  title          = {Literate Programming},
  journal        = jcomput,
  year           = 1984,
  volume         = 27,
  number         = 2,
  pages          = {97--111},
  doi            = {10.1093/comjnl/27.2.97},
  file           = {papers/Knuth1984.pdf},
  dider_enriched = {2026-09-04}
}
```

### Benefits of the Date Stamp:
1. **Idempotency & Zero Wasted Network Calls**:
   - When running batch enrichment (`dider enrich metadata <file.bib>`) or auto-enrichment on write, `dider` checks for `dider_enriched`.
   - If present, the entry is skipped. Scanning a 2,000-entry file takes **$< 50\text{ms}$**.
2. **Rate Limit Shield**:
   - Protects Gemini Free Tier (15 RPM) and CrossRef endpoints from redundant queries.
3. **Auditing**:
   - Users can instantly see when an entry was last verified against authoritative academic databases.

---

## 5. CLI Controls & Overrides

- **Default**: Respects `auto_enrich` in configuration.
- **`--no-enrich`**: One-off bypass for fast, offline imports without network calls.
- **`--force-enrich`** (or `--re-enrich`): Ignores the `dider_enriched` stamp and forces live re-querying to update stale records.

---

## 6. Implementation Milestones

1. **Milestone 1**: Update `Config` in `src/config.rs` to include `auto_enrich` and `mark_enriched` (with getter/setter support in `src/commands/config.rs`).
2. **Milestone 2**: Add `dider_enriched` stamp generation in `src/enricher.rs`.
3. **Milestone 3**: Update `Enricher::enrich` to skip entries already containing `dider_enriched` unless `--force-enrich` is passed.
4. **Milestone 4**: Integrate single-entry auto-enrichment helper into `src/commands/add.rs`, `src/commands/merge.rs`, and future `src/commands/pdf.rs`.
5. **Milestone 5**: Unit and integration tests in `src/commands/enrich.rs` and `src/commands/add.rs`.
