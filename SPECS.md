# Specification: `dider`

This file serves as the permanent, immutable reference for `dider` to prevent architectural drift. It documents the core philosophy, key generation grammar, field normalization rules, stop word lists, and macro conventions.

## 1. Core Philosophy
1. **Deterministic by Default**: Fast local operations (exact keys, AST parsing, style formatting) execute deterministically without external network overhead.
2. **Selective LLM Integration**: LLM calls (via Google Gemini 3.6 Flash) are triggered only for ambiguous reconciliation (fuzzy matches, discrepancy audits) and strictly adhere to rate limits.
3. **Non-Destructive Key Rewriting**: Standardizing BibTeX citation keys embeds provenance comments (`% former-key: <old_key>`) directly in the `.bib` file, allowing downstream LaTeX documents (`.tex`) to update their `\cite{...}` tags statelessly and reliably across repositories without auxiliary sidecar files.
4. **Strict Ruby Engineering Standards**:
   - **Method Length Limit**: No function/method should exceed **80 lines**.
   - **Gem Reuse Over Reinvention**: Prefer mature, standard Ruby gems (`bibtex-ruby`, `latex-decode`, `fuzzy-string-match`, `tty-prompt`, `colorize`, `rubocop`) rather than re-implementing solved problems.

## 2. Citation Key Format Specification

Citation keys are lowercase and follow the exact format:
```text
[AuthorInitials]-[TitleLetters]-[Year(2 digits)][CollisionSuffix][-TagSuffix]
```
Mathematically matching BibTool's formatting string: `{%-5.1n(author)-%-5.1W(title)-%2d(year)}`

### 2.1. Author Initials
- Lowercase initial of each author's last name, taking up to 5 authors:
  - **1 author**: 1 letter (e.g. `S. Arora` -> `a`)
  - **2 authors**: 2 letters (e.g. `T. H. Cormen and C. E. Leiserson` -> `cl`)
  - **3 to 5 authors**: 3 to 5 letters (e.g. `Afshani, Agarwal, Arge, Larsen, Phillips` -> `aaalp`)
  - **> 5 authors**: First 5 authors' initials (capped at 5).
- Name particles (`von`, `van`, `de`, `der`, `la`, ...) are part of the surname and supply its initial: `Mark de Berg` -> `d`, `Ludwig van Beethoven` -> `v`.
- If author is missing, fall back to `editor`, `organization`, or `key`.

### 2.2. Title Letters
- Lowercase initial character of the first 5 significant words in the title, ignoring standard stop words.
- **Stop Words (`ignored.word`)**: `of, and, for, on, in, to, from, via, the, with, a, an, at, by, or, into, during, including, until, against, among, throughout, despite, towards, upon, concerning, about, like, through, over, before, between, after, since, without, under, within, along, following, across, behind, beyond, plus, except, but, up, out, around, down, off, above, near`
- Strips LaTeX math, accents, braces, and non-alphanumeric punctuation.
- If fewer words remain, takes up to the available number of significant word initials (or word prefix if single word).

### 2.3. Year & Collision Suffix
- **Year**: 2-digit publication year (e.g. `2003` -> `03`, `1998` -> `98`).
- **Collision Suffix**: Disambiguation letters appended to the year (`a`, `b`, `c`, etc.) when collisions occur.
- **Tag Suffixes**: Preserves or supports optional trailing flags (e.g. `-arxiv`, `-conf`, `-old`).

## 3. Field Cleanup & Normalization
- Remove junk fields: `timestamp`, `bibsource`, `biburl`, `keyent`.
- Normalize en-dashes (`–` -> `-`).
- Canonical macro standardizations (e.g. `{Discret. Comput. Geom.}` -> `DCG`, `{Lecture Notes in Computer Science}` -> `LNCS`). These are resolved using `shortcuts.bib` aliases.
