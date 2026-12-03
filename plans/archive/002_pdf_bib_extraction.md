# Plan 002: PDF to BibTeX Extraction & Scanned Paper OCR

## 1. Executive Summary & Feasibility

**Feasibility Rating: 9.5/10 (Highly Feasible & Pragmatic)**

Extracting canonical BibTeX entries from PDF papers (both digital and scanned) is entirely feasible in `dider` because:
1. **Existing Infrastructure**: `dider` already contains the entire academic resolution backend (`fetcher.rs`, `importer.rs`, `matcher.rs`, `formatter.rs`, `key_generator.rs`, and deduplication in `add.rs`).
2. **System Tool Availability**: The necessary system binaries (`pdftotext`, `pdftoppm`, and `tesseract` 5.5.0 with AVX2) are **already installed** on the host environment.
3. **Multimodal AI Vision & Free-Tier Immunity**: For tough or degraded scans, Gemini Flash Vision extracts semantic layout, LaTeX math, and author metadata in $\sim 400\text{ms}$. Because $\approx 90\%$ of modern papers resolve via local text extraction in 10ms, the free tier limit (15 RPM / 1,500 RPD) is never exhausted. Tesseract serves as the unlimited offline fallback.

---

## 2. The 4-Stage Extraction Pipeline

```mermaid
graph TD
    PDF[Input PDF File] --> Probe{Check Text Layer}
    Probe -->|Digital: Text > 150 chars| FastPath[Fast Path: pdftotext Page 1-2]
    Probe -->|Scanned / Image Only| RenderPage[Render Page 1 to PNG via pdftoppm]
    
    RenderPage --> AICheck{GEMINI_API_KEY available?}
    AICheck -->|Yes| GeminiVision[Gemini Flash Vision OCR: Semantic Layout & JSON]
    AICheck -->|No / Rate Limited| TesseractOCR[Local Tesseract 5 OCR]
    
    FastPath --> IDCheck{DOI or arXiv ID found?}
    TesseractOCR --> IDCheck
    
    IDCheck -->|Yes| DirectResolve[Direct CrossRef / DataCite / arXiv API]
    IDCheck -->|No| TitleExtract[Extract Title + First Author]
    
    GeminiVision --> IDCheck
    TitleExtract --> AcademicSearch[Query CrossRef Works + DBLP + Semantic Scholar]
    AcademicSearch --> FuzzyMatch[src/matcher.rs Title Verification > 0.85]
    
    DirectResolve --> VersionSelector{Multiple Versions?}
    FuzzyMatch --> VersionSelector
    
    VersionSelector -->|Pick Formal/Journal| Format[Canonical Key + Field Formatting]
    Format --> AttachFile[Attach PDF Path to 'file' field]
    AttachFile --> Output[Write to stdout or merge into -o target.bib]
```

---

## 3. Detailed Stage Breakdown

### Stage 1: Document Ingestion & Dual-Path Text Extraction
- **Fast Path (Digital PDFs, $\sim 10\text{ms}$)**:
  - Run `pdftotext -f 1 -l 2 <file.pdf> -` (or extract via Poppler/Rust).
  - Inspect PDF metadata dictionary (`Title`, `Author`, XMP metadata).
- **Slow Path (Scanned / Legacy PDFs)**:
  - If text length on page 1 is $< 100$ characters:
    1. Render page 1 at 300 DPI: `pdftoppm -png -r 300 -f 1 -l 1 <file.pdf> /tmp/page1`
    2. **Vision LLM (Tier 1)**: If `GEMINI_API_KEY` is configured, send the PNG directly to Gemini Flash. The model outputs structured JSON (`title`, `authors`, `venue`, `year`, `doi`, `arxiv_id`) with full LaTeX math support in titles and proper accented surnames (e.g. Erdős, Poincaré).
    3. **Tesseract Fallback (Tier 2)**: If offline, rate-limited (`429`), or no API key, run `tesseract /tmp/page1-1.png stdout --oem 1 -l eng`.

### Stage 2: Identifier Detection & Search Fallback
1. **Identifier Regex Scan**:
   - DOI regex: `10\.\d{4,9}/[-._;()/:A-Za-z0-9]+`
   - arXiv regex: `(?i)arxiv:\s*([0-9]{4}\.[0-9]{4,5}(?:v[0-9]+)?|[a-z-]+/[0-9]{7})`
   - If found $\longrightarrow$ immediately fetch canonical entry via `src/importer.rs`.
2. **Metadata Fallback (Title & Author Discovery)**:
   - When no DOI or arXiv ID is printed:
   - Query academic databases:
     - **CrossRef Works API**: `https://api.crossref.org/works?query.bibliographic=<title>&rows=3`
     - **DBLP API**: `https://dblp.org/search/publ/api?q=<title>&format=json` (exceptionally fast for CS/math).
     - **Semantic Scholar API**: returns direct BibTeX and external IDs.
   - Verify candidate against paper text using `matcher::score_similarity(cand_title, doc_title) > 0.85`.

### Stage 3: Version Handling (Preprint vs Conference vs Journal)
Academic papers frequently exist as:
- **arXiv preprint** (earliest, unrefereed)
- **Conference proceedings** (e.g. STOC / NeurIPS / SODA)
- **Journal version** (e.g. J. ACM, IEEE Trans.)

**Policy**:
- **Automatic Preference Order**: Journal $\succ$ Conference $\succ$ arXiv $\succ$ TechReport.
- **Cross-Referencing**: Preserve arXiv ID and preprint URL in the `eprint` and `url` fields even when selecting the journal version.
- **Interactive Choice (`--versions`)**:
  If multiple distinct publication venues match, list candidate versions and allow user selection:
  ```text
  Found 2 matching publication versions:
    [1] (Formal) Journal of the ACM (2024), DOI: 10.1145/365...
    [2] (Preprint) arXiv:2104.12345 [cs.DS] (2021)
  Select version [1]:
  ```

### Stage 4: PDF Location Attachment & Formatting
1. **Recording PDF Location in BibTeX**:
   - Every generated entry records the source PDF file path in the standard **`file`** field:
     ```bibtex
     @article{Knuth1984,
       author    = {Donald E. Knuth},
       title     = {Literate Programming},
       journal   = {The Computer Journal},
       year      = {1984},
       doi       = {10.1093/comjnl/27.2.97},
       file      = {papers/Knuth1984.pdf}
     }
     ```
   - **Path Intelligence**:
     - If `-o target.bib` is specified: compute the **relative path** from `target.bib`'s directory to `paper.pdf` (e.g. `papers/Knuth1984.pdf` or `Knuth1984.pdf`). This ensures the `.bib` file remains portable across computers and git repos.
     - If `paper.pdf` is outside the project tree: use canonical absolute path (`/home/user/library/Knuth1984.pdf`).
     - Compatible with JabRef, Zotero, Mendeley, and Emacs `org-ref` / `helm-bibtex`.
2. **Formatting & Deduplication**:
   - Format entry fields with column-15 alignment and `@string` venue normalization (`src/formatter.rs`).
   - Standardize citation key (`src/key_generator.rs`).
   - If `-o <target.bib>` is provided: atomically append/merge into target `.bib` (skipping duplicates).
   - If `-o` is omitted: print formatted BibTeX directly to stdout.

---

## 4. CLI Interface Design

Under the `bibfile` hierarchy (supporting 1-letter prefixing):

```bash
# Extract BibTeX from a digital or scanned PDF to stdout (with 'file = {...}' attached)
dider bibfile pdf paper.pdf
# Or with 1-letter shortcuts:
dider b pdf paper.pdf

# Extract and append to a bibliography file (records relative PDF path)
dider bibfile pdf paper.pdf -o references.bib

# Interactive version selector when multiple editions exist
dider bibfile pdf paper.pdf --versions -o references.bib

# Force offline Tesseract OCR (bypassing AI even if API key is present)
dider bibfile pdf paper.pdf --no-ai -o references.bib
```

---

## 5. Implementation Milestones

1. **Milestone 1**: Implement `src/pdf_extractor.rs` for text and metadata extraction via `pdftotext` with `tesseract` fallback and `GeminiVision` integration in `src/ai.rs`.
2. **Milestone 2**: Implement title/author heuristic extraction and academic search resolution (`src/resolvers/pdf.rs`).
3. **Milestone 3**: Implement version ranking and selection logic.
4. **Milestone 4**: Implement `file` field attachment with relative path resolution.
5. **Milestone 5**: Wire CLI command `dider bibfile pdf <file.pdf> [-o <out.bib>]` into `src/commands/bib.rs`.
6. **Milestone 6**: Unit tests with synthetic and real PDF test fixtures (both digital and scanned).
