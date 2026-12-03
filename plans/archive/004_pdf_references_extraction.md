# Plan 004: PDF Cited References Extraction, Bibliography Generation & AI Hallucination Audit

## 1. Executive Summary & Feasibility

**Feasibility Rating: 9.7/10 (High Value, Exceptional Synergy with Existing Architecture)**

Researchers, academics, and reviewers frequently read modern PDF papers and need to:
1. **Extract and cite works referenced within them**: Reconstruct clean BibTeX entries without tedious manual searching.
2. **Audit Citation Integrity & Detect AI-Generated Hallucinations**: Verify whether cited references are authentic, fabricated, or mismatched. Unlike brittle text-based detectors (perplexity/watermarking), **academic registries provide deterministic ground truth**—an AI cannot fabricate a valid CrossRef, DBLP, or arXiv registration.

This plan specifies the architecture for a dedicated command:
```bash
# Extract references to <paper>_refs.bib
dider bibfile refs <paper.pdf> [-o <target.bib>]

# Or 1-letter shortcut:
dider b r <paper.pdf> [-o <target.bib>]

# Run citation authenticity & AI hallucination audit:
dider bibfile refs <paper.pdf> --audit
```

---

## 2. The 5-Stage Extraction & Audit Pipeline

```mermaid
graph TD
    PDF[Input PDF File] --> Stage1[Stage 1: Locate References Boundary]
    Stage1 -->|Slice Section| RawText[Raw References Block]
    
    RawText --> Stage2{Stage 2: Segment Items}
    Stage2 -->|Bracketed [1], [Knu84]| ItemList[List of Reference Strings R_1 .. R_N]
    Stage2 -->|Numbered 1., 2.| ItemList
    Stage2 -->|Hanging Indent| ItemList
    
    ItemList --> Stage3[Stage 3: Async Concurrent Resolver (Semaphore N=5)]
    
    subgraph "Per-Reference Verification & Resolution"
        R_i[Raw String R_i] --> CheckID{DOI or arXiv ID in text?}
        CheckID -->|Yes| DirectAPI[Direct CrossRef / arXiv Query]
        CheckID -->|No| HeuristicParse[Heuristic Parse: Title, Author, Year]
        HeuristicParse --> SearchAPI[CrossRef / DBLP Query]
        
        DirectAPI --> SemanticCheck{DOI resolves & matches text?}
        SearchAPI --> FuzzyVerify{matcher::score > 0.80?}
        
        SemanticCheck -->|Matches| Verified[Status: Verified Canonical]
        SemanticCheck -->|HTTP 404| BogusDOI[Status: Fabricated / Dead DOI]
        SemanticCheck -->|Topic/Field Mismatch| MismatchedDOI[Status: Semantic DOI Mismatch]
        
        FuzzyVerify -->|Matches| Verified
        FuzzyVerify -->|No Match in Any Registry| Unindexed[Status: Unindexed / Hallucinated]
    end
    
    Stage3 --> BranchMode{Mode?}
    BranchMode -->|--audit| IntegrityReport[Display Citation Authenticity Audit]
    BranchMode -->|Standard Extract| Stage4[Stage 4: Key Gen & Write Target .bib]
    Stage4 --> Stage5[Stage 5: Auto-Enrichment & Provenance Stamping]
```

---

## 3. Detailed Stage Breakdown

### Stage 1: References Section Slicing & Boundary Detection
- **Fast Digital Scan (`pdftotext`)**:
  - Run `pdftotext <file.pdf> -` to obtain full text with layout preservation.
  - Modern papers typically place references in the final 15%–30% of pages. The scanner scans backwards or matches header anchors.
  - **Header Anchors**:
    ```regex
    (?im)^\s*(?:(?:\d+|[IVXLCDM]+)\.?\s*)?(?:references|bibliography|works cited|literature cited)\s*$
    ```
  - **Termination Anchors**:
    Stop reading when reaching an appendix or supplementary section:
    ```regex
    (?im)^\s*(?:appendix|appendices|(?:[A-Z]|\d+)\.\s+(?:proofs?|supplementary|additional))\s*$
    ```
- **Scanned Fallback**:
  - If the digital text layer is empty or unparseable, invoke `src/pdf_extractor.rs` to render tail pages at 300 DPI and run local `tesseract` OCR or Gemini Vision.

### Stage 2: Reference Item Segmentation
Academic papers use several distinct citation conventions:
1. **Bracketed Numeric or Alphanumeric**:
   - `[1] Donald E. Knuth...`
   - `[Knu84] D. E. Knuth...`
   - `[Vas+17] A. Vaswani et al....`
   - Detected when lines begin with `\[(?:\d+|[A-Za-z0-9+]+)\]\s+`.
2. **Numbered Dot**:
   - `1. Knuth, D.E. ...`
   - Detected when lines begin with `^\s*\d{1,3}\.\s+[A-Z]`.
3. **Author-Year Hanging Indentation**:
   - First line begins flush left with author surname (`Knuth, D. E. (1984)...`), and continuation lines are indented by $\ge 2$ spaces or tab.

**Unwrapping & Normalization**:
- Rejoin hyphenated line-breaks (e.g. `transfor-` + `mer` $\to$ `transformer`).
- Replace internal linebreaks and multiple spaces with a single space.
- Clean bracket prefixes into a candidate citation key suggestion.

### Stage 3: Hybrid Resolution & Verification Pipeline
For each segmented citation string $R_i$:
1. **Direct Identifier Scan**:
   - Regex scan for embedded DOI (`10\.\d{4,9}/[-._;()/:A-Za-z0-9]+`) or arXiv (`(?i)arxiv:\s*([0-9]{4}\.[0-9]{4,5})`).
   - If found $\to$ query `importer::import_entry(id)`.
   - **Integrity Verification**: Check if the returned title matches the citation text using `matcher::score_similarity`.
     - Score $\ge 0.70 \to$ `VerifiedCanonical`.
     - DOI returns HTTP 404 $\to$ `FabricatedDOI`.
     - Score $< 0.40 \to$ `SemanticMismatch` (e.g. CS paper citing a DOI that belongs to a medical journal).
2. **Heuristic Field Extraction**:
   - Extract publication year: `\b(19\d{2}|20\d{2})\b`.
   - Extract title: text between quotes `"..."`, `“...”`, or delimited between the author list and venue/year.
   - Extract first author surname: leading token before comma, initial, or "et al.".
3. **Academic Search Query**:
   - Query CrossRef bibliographic search:
     `https://api.crossref.org/works?query.bibliographic=<query>&rows=3`
   - Query DBLP search (fast for CS/math):
     `https://dblp.org/search/publ/api?q=<title>&format=json`
4. **Fuzzy Verification**:
   - Score the retrieved candidate against the extracted title using:
     ```rust
     matcher::score_similarity(&candidate_title, &extracted_title) >= 0.80
     ```
   - If verified, adopt canonical metadata $\to$ `VerifiedCanonical`.
   - If not found in any index $\to$ `UnindexedOrHallucinated`.
5. **Zero-Loss Fallback Synthesis (in standard extraction mode)**:
   - If online search fails or `--offline` is set:
     Synthesize a structured `@misc` or `@article` entry from the heuristic fields.
     Include raw citation in `note = {Unresolved reference: "..."}`.
     **Guarantee**: Total entries in output `.bib` exactly equals detected citation count.

### Stage 4: Concurrent Execution & Rate Limiting
- Modern papers contain 30–100 references.
- Use `tokio::sync::Semaphore` with 5 concurrent permits.
- Display a real-time progress indicator in terminal:
  ```text
  ==> Found 38 references in 'paper.pdf'
  [████████████████████                    ] (20/38) Resolving: Vaswani et al. 2017
  ```
- Respect HTTP 429 `Retry-After` with jittered exponential backoff.

### Stage 5: Key Generation, Formatting & Auto-Enrichment
- Standardize citation keys according to configured style (default `AuthorYear`, e.g. `Knuth1984`).
- Resolve key collisions by appending lowercase letters (`Knuth1984a`, `Knuth1984b`).
- Apply Plan 003's write-path auto-enrichment:
  - Enrich missing fields (abstract, DOI, URL).
  - Stamp `dider_enriched = {YYYY-MM-DD}`.
- Format entries with standard column-15 alignment (`src/formatter.rs`).
- Write atomically to `-o <target.bib>` or stdout.

---

## 4. Citation Integrity & AI Hallucination Audit (`--audit`)

When passed `--audit`, `dider` analyzes the citation profile and outputs an evidence-backed diagnostic report.

```bash
dider bibfile refs submission.pdf --audit
```

### Diagnostic Output Example:
```text
==> Auditing 36 citations in 'neural_reasoning_draft.pdf'...
[████████████████████████████████████████] 36/36 complete

--- Citation Integrity & AI Hallucination Report ---
Total Citations: 36
  ✓ Verified Canonical:   29 (80.6%)
  ⚠ Semantic DOI Mismatch: 2 ( 5.5%)
  ✗ Bogus / Hallucinated:  5 (13.9%)

Flagged Anomalies:
  [7]  "Efficient Gradient Inversion in Federated Learning", Smith & Chen, 2023.
       Issue: Not found in CrossRef, DBLP, Semantic Scholar, or arXiv.
  [15] "Quantum Approximate Optimization for SAT", Knuth et al., 2024.
       Cited DOI: 10.1109/TQC.2024.998234
       Issue: Mismatch! DOI resolves to:
              "Power Grid Resilience during Extreme Weather", IEEE Trans. Smart Grid (2018).
  [28] "Zero-Shot Theorem Proving with LLMs", Vaswani, 2022.
       Cited DOI: 10.1145/9999999.8888888
       Issue: Fabricated DOI (HTTP 404 on doi.org).

----------------------------------------------------
Integrity Score: 80.6%
Hallucination Risk: HIGH (19.4% unverified or invalid)
Verdict: Strong evidence of unvetted LLM reference generation.
```

### False Positive Protections:
- Preprints verified via arXiv are classified as `Verified Canonical (Preprint)`.
- Explicit "To appear", "Technical Report", or "Personal Communication" strings are categorized as `Informal / Working Paper` rather than `Bogus`.
- Only claims of formal DOIs/venues that 404, mismatch, or do not exist trigger hallucination flags.

---

## 5. CLI Interface Design

Under the `bibfile` hierarchy (with 1-letter shortcuts):

```bash
# Extract references from PDF to a generated .bib file (defaults to <paper>_refs.bib)
dider bibfile refs paper.pdf

# Short 1-letter prefix command:
dider b r paper.pdf

# Run AI citation authenticity & hallucination audit:
dider bibfile refs paper.pdf --audit

# Specify explicit output bibliography file:
dider bibfile refs paper.pdf -o references.bib

# Append to an existing bibliography rather than overwriting:
dider bibfile refs paper.pdf -o main.bib --append

# Print directly to stdout:
dider bibfile refs paper.pdf --stdout

# Pure offline extraction (regex and heuristics only, no network calls):
dider bibfile refs paper.pdf --offline

# Bypass auto-enrichment on write:
dider bibfile refs paper.pdf --no-enrich
```

### CLI Invariants Compliance
- Command name: `refs`
- Alias: `r`
- `about`: `"Extract & audit references from paper PDF"` (42 chars, $\le 45$)
- Arguments:
  - `pdf_file`: `"Path to PDF paper file"` (22 chars, $\le 45$)
  - `-o, --output, --out`: `"Output bibliography file"` (24 chars, $\le 45$)
  - `--audit`: `"Audit citation integrity for AI artifacts"` (42 chars, $\le 45$)
  - `--append`: `"Append to target bibliography"` (29 chars, $\le 45$)
  - `--stdout`: `"Print entries directly to stdout"` (31 chars, $\le 45$)
  - `--offline`: `"Parse locally without network queries"` (37 chars, $\le 45$)
  - `--no-enrich`: `"Skip auto-enrichment on write"` (29 chars, $\le 45$)
- Zero hidden commands or arguments (`hide = true` forbidden).

---

## 6. Implementation Milestones

1. **Milestone 1: References Boundary & Segmentation Engine (`src/pdf_refs_extractor.rs`)**:
   - Section header anchor search (backward text scan).
   - Multi-strategy reference segmentation (bracketed, numbered, hanging indent).
   - Text cleaning and line-unwrap normalizer.
2. **Milestone 2: Reference Parsing & Heuristic Extraction (`src/pdf_refs_parser.rs`)**:
   - Structured parsing: authors, year, title, venue extraction from raw text blocks.
   - Embedded DOI and arXiv regex extraction.
3. **Milestone 3: Concurrent Resolution & Integrity Engine**:
   - `tokio::sync::Semaphore` rate-limiting (5 concurrent tasks).
   - CrossRef & DBLP search integration with `matcher::score_similarity` verification.
   - Hallucination detection: 404 detection, title mismatch detection, and unindexed classification.
   - Zero-loss synthesized entry fallback for export mode.
4. **Milestone 4: CLI Command Handler (`src/commands/refs.rs`)**:
   - Wire `refs` (`r`) into `src/commands/bib.rs`.
   - Implement `--audit` reporting dashboard and formatting.
   - Output path resolution (default `<basename>_refs.bib`, `-o`, `--stdout`, `--append`).
   - Auto-enrichment and `dider_enriched` stamping on write.
5. **Milestone 5: Comprehensive Unit & Integration Test Suite**:
   - Test reference slicing on typical academic PDF text layouts.
   - Test item segmentation across bracketed `[1]`, alpha `[Knu84]`, and numbered `1.` styles.
   - Test DOI extraction, title extraction, and fallback synthesis.
   - Test `--audit` detection on synthetic hallucinated reference lists (404 DOIs, mismatched titles).
   - CLI parsing and invariants verification in `src/cli_tests.rs` and `src/cli_invariants_tests.rs`.
6. **Milestone 6: Verification & Release**:
   - 100% pass on `./tools/gate` (`cargo fmt --check`, `cargo clippy --all-targets`, `cargo test`).
   - Documentation update in `README.md` and `src/examples/bib.rs`.

---

## 7. Sizing & Code Quality Invariants

- **Function Length Limit**: Strictly $\le 80$ lines per function. Decompose in place into helpers.
- **File Sizing**: Comfort zone 300–700 lines. Break modules cleanly into `src/pdf_refs_extractor.rs` and `src/commands/refs.rs`.
- **Zero Hidden Aliases**: Strict adherence to `AGENTS.md` and invariant tests.
