# Plan: BibTeX Indentation and Canonical Field Ordering

This document details the architectural plan for implementing `geometry.bib`-style formatting, indentation, and field ordering in `dider`.

---

## 1. Motivation & Style Specification

Inspection of `~/papers/bib/geometry.bib` reveals a consistent, human-readable BibTeX formatting style:

```bibtex
@article{ABP90,
  author       = {Alevizos and J. D. Boissonnat and F. P. Preparata},
  title        = {An optimal algorithm for the boundary of a cell in a
                  union of rays},
  year         = 1990,
  journal      = {Algorithmica},
  volume       = 5,
  pages        = {573--590}
}

@inproceedings{BB91,
  author       = {A. Balog and I. B{\'a}r{\'a}ny},
  title        = {On the convex hull of the integer points in a disc},
  booktitle    = SOCG_1991,
  year         = 1991,
  pages        = {162--165}
}
```

### Style Rules Identified

1. **Two-Space Base Indent**: Every field starts with 2 leading spaces (`"  "`).
2. **Column-15 Equal Sign Alignment**:
   - Field names are left-justified and padded to 12 characters: `field_name.ljust(12)`.
   - This places the `=` operator consistently at **column 15 (0-indexed)**:
     ```text
     01234567890123456
       author       = {Value}
       title        = {Value}
       journal      = {Value}
       year         = 1990
     ```
   - For rare fields longer than 12 characters (e.g. `archiveprefix`), one space precedes `=`.
3. **Continuation Line Indentation (Column 18)**:
   - When a field value (such as a long title or author list) exceeds 78 characters, subsequent lines wrap at word boundaries and are indented with **18 spaces**, aligning with the first character after `{`.
4. **Value Types**:
   - **Strings**: Enclosed in braces `{...}`.
   - **Integers**: Bare numbers for fields like `year = 1990`, `volume = 5`, `number = 3`.
   - **Macros / Abbreviations**: Bare identifiers for `@string` references like `journal = DCG,`, `booktitle = SOCG_1991,`, `series = LNCS,`.
5. **Trailing Commas**: Every field except the last field within an entry has a trailing comma `,`.
6. **Entry Separation**: Each entry closes with `}` on a line by itself, followed by a blank line.

---

## 2. Field Ordering Hierarchy

The fields will be written in the specified canonical order:

1. `author` (or `editor` if `author` is absent)
2. `title`
3. `year`
4. **Venue**:
   - `journal` (for `@article`)
   - `booktitle` (for `@inproceedings` / `@conference` / `@incollection`)
   - `school` (for `@phdthesis` / `@mastersthesis`)
   - `publisher` (for `@book` / `@proceedings`)
   - `howpublished` (for `@misc` / `@online`)
5. `volume`
6. `number`
7. `pages`
8. `doi`
9. `url`
10. **Secondary Bibliographic Metadata**:
    - `publisher` (when not primary venue)
    - `editor` (when not primary author)
    - `series`
    - `volume` (book series)
    - `edition`
    - `chapter`
    - `address`
    - `month`
    - `note`
    - `isbn` / `issn`
    - `archivePrefix` / `eprint` / `primaryClass`
11. **Remaining / Custom Fields**: Alphabetized at the end.

---

## 3. Architecture & Components

```
                     +---------------------------------+
                     |      Dider::Normalizer     |
                     |  (strips junk, en-dashes, etc.) |
                     +----------------+----------------+
                                      |
                                      v
                     +---------------------------------+
                     |      Dider::Formatter      |
                     | - Canonical field sorting       |
                     | - Column-15 '=' alignment       |
                     | - Column-18 word wrap           |
                     | - Bare macro / number formatting|
                     +----------------+----------------+
                                      |
         +----------------------------+----------------------------+
         |                            |                            |
         v                            v                            v
+------------------+         +------------------+         +------------------+
|  format command  |         |   format-keys    |         |  enrich / merge  |
| (standalone CLI) |         | (key + style)    |         | (output writers) |
+------------------+         +------------------+         +------------------+
```

### New Core Class: `Dider::Formatter` (`lib/dider/formatter.rb`)
- **`format_entry(entry)`**: Takes a `BibTeX::Entry` and returns the formatted string block.
- **`format_bibliography(bib)`**: Iterates over `@string` macros and `data.grep(BibTeX::Entry)`, formatting each entry with double newline delimiters.
- **`order_fields(fields, entry_type)`**: Sorts the entry's field symbols according to the hierarchy.
- **`format_value(name, value)`**: Handles bare numbers, bare macros, and braced text with wrapping at column 18.
- **Method length invariant**: Split into concise helper methods (`wrap_value`, `format_field_line`, `format_value`), each strictly under 40 lines (well under the 80-line ceiling).

---

## 4. CLI & Command Integration

1. **New Command: `dider format`**:
   - `dider format <file.bib> [--inplace] [-o output.bib]`
   - Formats indentation, field ordering, and standardizes spacing across any `.bib` file without altering citation keys.
2. **Update `dider format-keys`**:
   - Currently renames keys and saves raw BibTeX.
   - Will now use `Dider::Formatter` when saving inplace or writing to stdout.
3. **Update `dider enrich`**:
   - Format entries with `Dider::Formatter` when saving `-o <outfile>`.

---

## 5. Implementation Phases

### Phase 1: Core Formatter (`lib/dider/formatter.rb`)
- Implement `Dider::Formatter` with:
  - Canonical field sorting table.
  - Column 15 `=` padding (`"  %-12s = %s"`).
  - Word wrapping for multiline fields with 18-space left margin.
  - Macro and integer detection.
- Add comprehensive RSpec suite in `spec/formatter_spec.rb` testing:
  - Exact column positions (col 15 for `=`, col 18 for continuation lines).
  - Canonical field ordering (`author`, `title`, `year`, `journal`/`booktitle`, `volume`, `pages`, `doi`, `url`).
  - Bare numbers (`year = 1990`) vs bare macros (`journal = DCG`).

### Phase 2: CLI Integration
- Register `format` in `Dider::CLI::COMMANDS`.
- Create `lib/dider/cli/format_command.rb` supporting `--inplace` and `-o`.
- Update `lib/dider/cli/format_keys_command.rb` and `lib/dider/enricher.rb` to route serialization through `Dider::Formatter`.

### Phase 3: Verification on Test Datasets
- Run `dider format` on `data/test_1.bib` .. `data/test_5.bib`.
- Verify formatting against sample entries from `~/papers/bib/geometry.bib`.
- Verify round-trip parsing (`BibTeX.parse(formatted)` produces equivalent AST).

### Phase 4: Quality Gate & Release
- Run `./tools/test_light` / `tools/gate` (verify 0 RuboCop offenses, 100% RSpec passing).
- Update `CHANGELOG.md` and bump patch version via `tools/bump patch`.
