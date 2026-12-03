# Plan 005: Robust PDF Cited References Extraction, Heuristic Restructuring & AI Batch Parsing

## 1. Problem Diagnosis & Root Cause Analysis

On older scanned, OCR'd, or legacy mathematical manuscripts (such as `examples/pdfs/002.pdf` - Agarwal & Sharir, 1993), `dider bibfile refs` performs poorly, emitting entries where the entire title, venue, and volume are collapsed into the `author` field, while the `title` field contains only page numbers (e.g., `title = {315-328}`). Almost all references fail registry resolution and are relegated to unparsed `@misc` entries.

### The 4 Core Failure Modes in `src/pdf_refs_parser.rs`

1. **The APA Year-Parenthesis Fallacy**:
   `YEAR_PAREN_RE` matches `(1990)`. The heuristic blindly assumes that everything preceding `(year)` is the author list, and everything following is the title:
   ```text
   K. Bowyer and C. Dyer, Aspect graphs: An introduction and survey of recent results, Internat. J. Imaoing Systems Technol. 2 (1990), 315-328.
   ```
   * Result:
     * `author`: `"K. Bowyer and C. Dyer, Aspect graphs: An introduction and survey of recent results, Internat. J. Imaoing Systems Technol. 2"`
     * `title`: `"315-328"` (the page numbers!)
   In Mathematics, Computer Science, and Engineering, citations almost universally follow the pattern:
   `[Authors], [Title], [Journal/Conf] [Vol] ([Year]), [Pages].`

2. **Inability to Recognize Comma-Separated Clauses**:
   `split_sentence_chunks` only splits on periods (`. `) that are not abbreviations. In citations formatted with commas (e.g. `M. de Berg, D. Halperin, M. Overmars, and M. van Kreveld, Sparse arrangements and the number of views of polyhedral scenes, Manuscript, 1991.`), no sentence-level periods exist. The parser treats the entire citation as a single chunk and falls back to putting the entire string into `title`.

3. **OCR Degradation & Noisy Numerals**:
   In legacy papers processed by OCR or pdftotext:
   * Labels like `11.` are extracted as `I 1.`, causing `strip_leading_label` to miss the label entirely and pollute the author name.
   * Words are corrupted: `"Syrup."` for `"Symp."`, `"Imaoing"` for `"Imaging"`, `"Macti. Intell."` for `"Mach. Intell."`, `"o f"` for `"of"`.
   These noise tokens prevent exact string matching unless corrected or parsed with semantic awareness.

4. **Lack of AI Semantic Parsing**:
   While `dider` has Google Gemini Flash integration for paper metadata and OCR (`src/ai.rs`), `dider bibfile refs` does not leverage AI for structuring raw reference strings. Pure regex parsing across the 50+ incompatible academic citation styles is fundamentally brittle.

---

## 2. Architecture & Design of the Solution

We adopt a **2-Tier Hybrid Architecture**:

```mermaid
graph TD
    PDF[Input PDF File] --> ExtractText[Extract References Section Text]
    ExtractText --> Segment[Segment into Raw Reference Strings R_1 .. R_N]
    
    Segment --> CheckMode{AI Available & Not --offline?}
    
    subgraph "Tier 1: AI Batch Semantic Parsing (Default)"
        CheckMode -->|Yes| BatchPrompt[Construct Batched JSON Prompt for all R_i]
        BatchPrompt --> GeminiCall[Single Gemini Flash Call with Structured Schema]
        GeminiCall --> JSONParse[Parse Structured Records: Author, Title, Venue, Year, Pages]
        JSONParse --> OCRFix[Automatic OCR Error Repair in Titles/Venues]
    end
    
    subgraph "Tier 2: Enhanced Deterministic Heuristics (Offline / Fallback)"
        CheckMode -->|No / --offline / --no-ai| HeuristicParse[Enhanced Reference Parser]
        HeuristicParse --> CleanLabel[Robust Label Stripping: handle 'I 1.', '[1]', etc.]
        HeuristicParse --> CommaSplit[Smart Author-Clause & Comma Separator]
        HeuristicParse --> PageDetect[Explicit Page Range Delineation]
        HeuristicParse --> VenueDelineate[Keyword-Assisted Venue Delineation]
    end
    
    OCRFix --> RegistryResolve[Query Crossref / DBLP with Clean Title & Authors]
    VenueDelineate --> RegistryResolve
    
    RegistryResolve --> Output[.bib Generation / Audit Report]
```

---

## 3. Detailed Component Plan

### Component A: Tier 1 — Batched AI Reference Parser (`src/ai.rs`)

Rather than sending 30 individual API requests, send all extracted reference strings in a **single batched call** using Gemini 3.8/2.5 Flash:

1. **Structured Prompt**:
   ```json
   {
     "task": "Parse and correct OCR errors in the following list of academic citation strings.",
     "citations": [
       {"id": 1, "raw": "1. M. de Berg, D. Halperin, M. Overmars, and M. van Kreveld, Sparse arrangements... Manuscript, 1991."},
       {"id": 2, "raw": "2. K. Bowyer and C. Dyer, Aspect graphs... Internat. J. Imaoing Systems Technol. 2 (1990), 315-328."}
     ]
   }
   ```
2. **Schema-Enforced Output**:
   Gemini returns a JSON array of parsed records:
   ```json
   [
     {
       "id": 2,
       "authors": ["K. Bowyer", "C. Dyer"],
       "title": "Aspect graphs: An introduction and survey of recent results",
       "venue": "International Journal of Imaging Systems and Technology",
       "volume": "2",
       "year": "1990",
       "pages": "315-328",
       "doi": null
     }
   ]
   ```
3. **Benefits**:
   * **Speed**: All 10–50 references parsed in **~1.2 seconds**.
   * **OCR Correction**: Automatically fixes `"Syrup."` $\to$ `"Symposium"`, `"Imaoing"` $\to$ `"Imaging"`, `"Macti. Intell."` $\to$ `"Machine Intelligence"`, `"o f"` $\to$ `"of"`.
   * **Cost**: ~1,500 tokens total (~$0.0002).

### Component B: Tier 2 — Enhanced Deterministic Heuristic Parser (`src/pdf_refs_parser.rs`)

For offline mode (`--offline`, `--no-ai`, or when no API key is configured), overhaul the deterministic parsing pipeline:

1. **Fix `YEAR_PAREN_RE` and Page Extraction**:
   * Check if `after_year` matches page patterns (`^\s*,?\s*(?:pp\.?\s*)?\d+([–-]\d+)?\s*\.?$`).
   * If yes, `after_year` is **pages**, NOT a title!
   * The text preceding `(year)` is then split into:
     * `Authors`: First clause matching author patterns (`Initial. Lastname` joined by commas/`and`).
     * `Title`: Middle clause up to the venue identifier.
     * `Venue`: Trailing clause before volume and `(year)`.

2. **Comma-Delimited Clause Segmentation**:
   * Add `split_comma_clauses(text: &str) -> Vec<String>` that handles author lists with commas without shattering author names (e.g. tracking `Initial.` prefixes and `and`/`&` conjunctions).

3. **Known Venue Keyword Anchors**:
   * Maintain a list of standard venue anchors:
     `["Proc.", "Proceedings", "Symp.", "Symposium", "Conf.", "Conference", "IEEE", "ACM", "SIAM", "J. ", "Journal", "Trans.", "Transactions", "Internat. J.", "Annals", "Review", "Manuscript", "Tech. Rep."]`
   * When a venue anchor is found, the text immediately preceding it is the title, and the text starting from the anchor is the venue.

4. **OCR-Tolerant Label Stripping**:
   * Update `LEADING_LABEL_RE` to match OCR Roman/digit misreads:
     `r"^\s*(?:\[(?P<lbl>[^\]]+)\]|(?P<num>(?:[I|l|1]\s*)?\d{1,3})\.\s+)"`
   * Cleans `"I 1. M. Sharir..."` $\to$ label: `"11"`, rest: `"M. Sharir..."`.

### Component C: CLI & Orchestration Updates (`src/commands/refs.rs`)

1. **Update `dider bibfile refs`**:
   * Add `--ai` (default when API key present) and `--no-ai` (force offline heuristics).
   * In `resolve_all_references`:
     * If `Config::gemini_api_key_resolved().is_some() && !offline && !no_ai`:
       Run `GeminiRefsParser::batch_parse(&raw_items).await`.
     * If AI fails or returns empty, seamlessly fall back to the deterministic parser.
   * Feed clean titles and authors into `CrossrefResolver` and `DblpResolver`.

2. **Method Length & Code Quality**:
   * Keep all functions $\le 80$ lines.
   * Run `tools/gate` to verify zero regression.

---

## 4. Expected Results on `examples/pdfs/002.pdf`

| Reference | Current Heuristic Extraction | Planned Hybrid / AI Extraction | Registry Match |
| :--- | :--- | :--- | :--- |
| **Ref 1** | Title: `"M. de Berg, D. Halperin... Manuscript, 1991"` | Author: `"M. de Berg and D. Halperin..."`<br>Title: `"Sparse arrangements and the number of views of polyhedral scenes"`<br>Venue: `"Manuscript"` (1991) | Resolved |
| **Ref 2** | Title: `"315-328"` | Author: `"K. Bowyer and C. Dyer"`<br>Title: `"Aspect graphs: An introduction and survey of recent results"`<br>Venue: `"Int. J. Imaging Syst. Technol."` (1990) | Verified DOI |
| **Ref 6** | Title: `"542-551"` | Author: `"Z. Gigus, J. Canny, and R. Seidel"`<br>Title: `"Efficiently computing and representing aspect graphs of polyhedral objects"`<br>Venue: `"IEEE Trans. Pattern Anal. Mach. Intell."` (1991) | Verified DOI |
| **Ref 7** | Title: `"9th A C M Syrup"` | Author: `"D. Halperin and M. Sharir"`<br>Title: `"New bounds for lower envelopes in three dimensions with applications to visibility in terrains"`<br>Venue: `"9th ACM Symp. on Computational Geometry"` (1993) | Verified DOI / DBLP |
| **Ref 11** | Label lost (`"I 1."`), Title: `"137-160"` | Label: `"11"`, Author: `"M. Sharir"`<br>Title: `"Almost tight upper bounds for lower envelopes in higher dimensions"`<br>Venue: `"34th IEEE Symp. on Foundations of Computer Science"` (1993) | Verified DOI / DBLP |
