# Next review of dider (after 0.2.26)

Context: 0.2.26 came out of one long session. Every feature was reviewed once,
findings were fixed, and tests grew from 517 to 648. About 70 files were
changed, mostly by agents working in parallel, each verifying its changes only
with tests it wrote itself. All verification ran offline or against local test
servers. This plan covers what that leaves unchecked, in priority order.

## 1. Independent regression review of the 0.2.26 diff (highest value)

Diff to review: `git diff fb17f90 v0.2.26` (fb17f90 is the 0.2.25 release).
Give it to a reviewer that has not seen any earlier conclusions. Look for
regressions the existing tests do not catch, and confirm each suspected bug by
reproducing it before reporting it.

Focus on interactions between changes made by different people:

- `src/bibtex/parser.rs` (macro_refs, field values taken from the raw pass,
  splitting of comment blobs, former keys tracked per occurrence) against
  `formatter.rs`, `merger.rs`, `key_generator.rs`, and `extract.rs`.
- `audit.rs` dropping comments it generated itself: could it also drop a
  user comment? `is_dider_generated_comment` matches `% ====` lines.
- Every place that writes a file: callers of `fs_utils::replace_atomically`
  and `ensure_backup_file`, and the `-i`/`-o`/`-c` handling in fix, format,
  enrich, audit, versions, pdf, refs, extract, latex extract, verify, add,
  and merge.
- New `bail!`/`?` paths that may now fail after a partial write has already
  happened.
- `src/resolvers/md5.rs` and the DBLP install flow; the OCR year rule in
  `src/pdf/refs_ocr_tables.rs`; `fonts_indicate_scan` in
  `src/pdf/extractor.rs`; `canonical_config_key` and `set_local` in
  `src/config.rs`.

Requirements that must never be violated:

- Rewriting a .bib file preserves every `@string` definition (used or not,
  including redefinitions), every `@preamble`, user comments, and bare macro
  references.
- Extract copies only the macros the extracted entries reference
  (transitively) and never removes macros already in the target.
- Formatting is idempotent, and `--parser nom` and `--parser biblatex` give
  byte-identical output.

### Section 1 results (done 2026-10-30)

An independent reviewer read `git diff fb17f90 v0.2.26` without seeing any earlier conclusions. It confirmed 9 findings by reproducing each one: four regressions introduced by 0.2.26 (R1–R4) and five older bugs that still broke the requirements above (R5–R9). Every finding is fixed, and each fix has a regression test. After the fixes, `cargo test` passes (661 tests, up from 648) and `tools/gate --medium` passes. On a copy of geometry.bib, both parsers give byte-identical output, formatting twice changes nothing, and all 713 distinct `@string` names, 1354 bare venue references and 2398 entries are kept.

| ID | Severity | Finding | Fix | Regression tests |
|----|----------|---------|-----|------------------|
| R1 | high, regression | Every `audit` run deleted user comments that began like generated lines (`% ====`, `% Action:`, `% Resolved`, `% Cited:`, `% !!!!`), because they were matched by prefix. | Every line audit writes now starts with `%% dider-audit:`, and only those lines are dropped. Older output is recognised only by exact match: the 77-`=` separator, `% N. <known block> (count)` headers, and complete old hallucination banners. | `test_audit_keeps_user_comments_resembling_generated_lines`, `test_reset_drops_exact_legacy_audit_output_only`, `test_is_dider_generated_comment_predicate` |
| R2 | high, regression | `bibfile merge` de-duplicated single comment lines, dropping repeated separators and lines already in the target. | Source comments are appended as one block unless that exact run of lines is already in the target. | `test_merge_keeps_repeated_source_comment_lines`, `test_merge_twice_does_not_duplicate_comments` |
| R3 | medium, regression | Entry headers inside `@comment{}` bodies threw off the per-occurrence former-key lists, so real entries lost their `% former-key:` lines. A former-key line before `@string` was deleted. | Former keys now come from real entry headers found by the raw scan. A former-key line that belongs to no entry is kept as a comment. | `test_former_keys_ignore_entry_headers_inside_comment_bodies`, `test_orphan_former_key_line_survives_as_comment` |
| R4 | medium, regression | The OCR year rule rewrote volume and page numbers, e.g. `vol. 1530` became `vol. 1930`. | `15xx` becomes `19xx` only in a year position, only when no other year is present, and never after vol./pp./no. | `test_ocr_year_rule_keeps_volume_and_page_numbers` |
| R5 | high | With duplicate keys, a macro field from one entry was applied to the other. | Raw fields are stored per entry occurrence. | `test_duplicate_keys_keep_their_own_macro_fields` |
| R6 | high | A trailing space inside a concatenation piece was lost: `{Proc. 7th } # SOCG` lost the space before the macro. | Concatenation pieces keep their exact text and original delimiters. | `test_concatenation_pieces_keep_their_exact_text` |
| R7 | high | When the raw pass failed (e.g. `@string{S1 = "A" # " B"}`), `--parser biblatex` wrote degraded data: expanded macros, decoded accents, `year` turned into `date`. | A new raw scanner reads these files, so both parsers succeed and give identical, exact output. Biblatex never writes engine-expanded data. | `test_literal_first_string_concatenation_is_read_by_both_engines` |
| R8 | low–medium | `bibfile extract` copied only the first definition of a redefined macro. | Every required definition whose name the target does not already define is copied, including redefinitions. Target macros are never overridden. | `test_extract_keeps_every_redefinition_of_a_required_macro` |
| R9 | low | `--parser biblatex` rejected undefined or mixed-case macro references that nom accepts. | Biblatex validates a copy with placeholder definitions added; the placeholders never reach the output. | `test_biblatex_accepts_undefined_and_mixed_case_macro_references` |
| nit | low | `@string{SIAM = "{SIAM}"}` lost its inner braces and was dropped as a duplicate of `{SIAM}`. | Inner protective braces are kept, so both distinct definitions survive. | `test_string_value_keeps_inner_protective_braces` |
| nit | low | `config set --local gemini_model` skipped the character validation that the global `set` applies. | Both now use the same validation. | `test_set_local_validates_gemini_model_like_global_set` |

Behaviour changes users may notice:

- Audit headers and banners now start with `%% dider-audit:`.
- Merge keeps a source comment block whole, even if that repeats a line already in the target.
- Braced concatenation pieces stay braced instead of being rewritten with quotes.
- Files with parenthesised `@type(...)` entries now fail under both parsers. `dider bibfile fix -i` still converts them, and the error message says so.

## 2. Live smoke tests with the network on

Run these on copies only, never on `~/papers/bib/geometry.bib` itself:

- `dider enrich metadata copy.bib -c` on about 20 entries: check that existing
  DOIs are never demoted and that venues stay as macros.
- `dider audit copy.bib -c`, then the same without `-c` on a copy, run twice:
  check the output is idempotent and that only a real 404 moves a DOI to
  `doi_wrong`.
- `dider bibfile refs paper.pdf --audit -o -` on a real paper with a few known
  DOIs.
- `dider enrich download copy.bib /tmp/pdfs/`: check that only real PDFs are
  saved.
- `dider config dblp install` in a scratch `DIDER_DBLP_DB`: check the MD5 is
  verified (or the warning appears if dblp publishes no `.md5`), then run
  `status` and `remove`.

## 3. Real-use trial before trusting it on the main bibliography

Use 0.2.26 on a copy of the main bibliography for a while, especially:

- `bibfile format keys -i`
- `audit`
- `bibfile fix`, which now previews by default and needs `-i` to write.

Behaviour changes in 0.2.26 that users will notice:

- `config set-main` and `reset-main` are gone; use `config set main <path>`.
- `enrich metadata --web-search` and `--ai` are gone; use `--tiers`.
- `refs --stdout` is gone; use `-o -`.
- `--enable-cache` is gone; use `--cache`. The cache flags must come before
  the subcommand.
- `-f` always means `--file`. Use `--overwrite` for enrich.
- `verify` and `latex check` now exit non-zero when keys are missing.

## Not worth repeating

Another sweep of every feature. Every command has been reviewed once, and a
second pass would mostly turn up style issues.

## Known open items (deliberate)

- Some OCR clean-up rules in `src/pdf/refs_ocr_tables.rs` are fitted to
  particular papers. They only fix text that cannot occur in correct input.
- Tier 1 enrichment providers run concurrently per entry (`src/resolvers/tier1.rs`),
  merged in a fixed order. Open Library stays a sequential fallback because it
  is asked only when nothing else matched. `resolve_by_search` keeps its
  sequential Crossref-then-DBLP order on purpose (DBLP is skipped when Crossref
  already matched). `enrich versions` still queries Crossref and DBLP one after
  the other; it is not part of the Tier 1 pipeline.
