# PDF & documents → e-reader converter in Rust: feasibility and plan

Date: 2026-12-09. Working title only ("the converter"); the real name is yours to pick after a trademark search.

## 1. Verdict

**It works, with a clear quality gradient.** No tool converts every PDF perfectly, because a PDF stores glyphs at coordinates, not paragraphs, headings or reading order. Everything structural has to be inferred. A realistic target:

| Input class | Achievable quality | How |
|---|---|---|
| DOCX, HTML, Markdown, TXT, FB2, EPUB | Near perfect | Structure already exists; this is mapping, not guessing |
| Born-digital, single-column PDFs (novels, reports) | Very good | Geometric heuristics are enough |
| Tagged PDFs (structure tree present) | Very good | Read the structure tree directly |
| Two-column papers, footnote-heavy non-fiction | Good | Column detection + ML layout model as arbiter |
| Textbooks (sidebars, figures, tables, math) | Mixed: text good, complex regions kept as images | Hybrid reflow with per-region fallback |
| Scans | Depends on OCR | OCR + layout model; always worse than born-digital |
| Magazines, comics, heavily designed pages | Do not reflow | Fixed-layout EPUB or page images |

"Ultimate" therefore means: **best-in-class on the top rows, and never producing garbage on the bottom rows.** The second half is what existing tools (Calibre's heuristics in particular) get wrong, and it is a design decision, not a research problem: every block carries a confidence score, and low-confidence regions degrade to a cropped image of the original instead of scrambled text.

No established Rust-native PDF→reflowable-EPUB converter turned up in the research. The closest are `bookforge-pdf` (Rust, but shells out to poppler's CLI) and `decant` (Go). The gap is real.

## 2. The difficulties and how to beat each

### Text reconstruction
| Problem | Approach |
|---|---|
| Reading order (columns, sidebars) | Recursive XY-cut on whitespace as baseline; ML layout regions as arbiter when geometry is ambiguous; structure tree when the PDF is tagged |
| Hard line breaks | Join lines into paragraphs using indent, line spacing, last-line shortness, terminal punctuation |
| End-of-line hyphenation | Rejoin only when the joined word is in a language dictionary and the hyphenated form is not; keep soft cases |
| Paragraphs split across pages/columns | Join when the previous block ends without terminal punctuation and the next starts lowercase / without indent |
| Running headers, footers, page numbers | Detect text repeating at the same position across pages (fuzzy match, numbers normalised); remove, but keep page numbers as EPUB `page-list` |
| Headings | PDF outline/bookmarks first; then font-size/weight clustering relative to body font; numbering patterns ("1.2.3", "Chapter") |
| Footnotes | Small text at page bottom + superscript marker matching; emit EPUB 3 pop-up footnotes (`epub:type="noteref"`) |
| Broken text encoding (missing/wrong ToUnicode, garbage glyphs) | Detect via dictionary hit-rate per font; OCR that page region instead |
| Ligatures, small caps, drop caps, spaced-out letters | Normalise (NFKC for ligatures), merge drop cap with its paragraph, collapse letter-spacing |
| Lists, code blocks | Bullet/number pattern + hanging indent; monospace font → `<pre>` |
| RTL, CJK, vertical text | Use PDFium's bidi-resolved order; phase 2, not MVP |

### Images and figures
- Extract raster images from their original streams (JPEG passthrough without re-encoding; convert JPEG2000, CMYK, and soft-masked images to PNG/JPEG).
- Vector figures are dozens of loose paths: cluster drawing operations into a figure region and rasterise that region at 2× device resolution (SVG is poorly supported on Kindle).
- Associate captions ("Figure 3.1 …") with the nearest figure and wrap both in `<figure>`.
- Device profiles downscale to screen resolution and optionally convert to greyscale for e-ink; this is also the main file-size lever.

### Tables
- Detect via ruling lines and column-aligned text. Simple grids → real `<table>`.
- Wide or complex tables (merged cells, >5 columns) → image by default, since e-ink readers handle wide tables badly. Offer both via a flag.

### Math
- The hardest content. Glyph-level reconstruction of equations from PDF is unreliable.
- Default: crop display equations as images (always correct, scales poorly).
- Optional ML path: formula recognition model → LaTeX → MathML with the image as fallback. MathML support on e-ink devices is inconsistent and poorly documented (one 2026 report has a Kindle Paperwhite locking a whole book to fixed layout over one `<menclose>`), so image fallback stays mandatory.

### Scans
- OCR + layout model, same pipeline afterwards. Deskew/dewarp first. Quality ceiling is the OCR.

### Output formats
- **EPUB 3** is the hub format. Kobo, PocketBook, Tolino, Apple Books, KOReader read it directly.
- **Kindle**: Kindle hardware still does not open EPUB natively, but Send to Kindle accepts EPUB and converts it; Amazon has been retiring MOBI from that service. Classic MOBI is a dead format. The modern sideload format is KF8/AZW3.
- **KEPUB** for Kobo (better engine than plain EPUB on Kobo) is a small transformation of EPUB.

## 3. Technology choices

| Layer | Recommendation | Notes |
|---|---|---|
| PDF engine | **PDFium via `pdfium-render`** (MIT/Apache crate; PDFium itself is BSD-style, to be verified in M0) | Most robust on malformed files; gives per-char boxes, fonts, images, rendering. Cost: ships a 10–20 MB native library per platform |
| Pure-Rust alternative | Evaluate `pdf_oxide` (MIT/Apache; claims structure-tree parsing and XY-cut reading order) and `hayro` (rendering; self-described as far from complete) | Benchmarks are self-published. Keep behind a backend trait; decide in M0 on our own corpus |
| Excluded | MuPDF (AGPL), Poppler (GPL) | Conflict with the permissive-only rule |
| EPUB writing | Own writer on `zip` + `quick-xml` | EPUB is simple; avoids dependency risk. `rbook` as reference/reader for EPUB input |
| KF8/AZW3 | **Decision needed** (see §6) | Only existing Rust writer, `boko`, is GPL-3.0 since 0.3.0 |
| ML runtime | `ort` (ONNX Runtime; MIT/Apache crate), optional cargo feature | CoreML on macOS, DirectML on Windows in prebuilt binaries |
| Layout model | Docling "Heron" (RT-DETRv2, Apache-2.0, ONNX available, 17 classes incl. Formula, Table, Picture, Footnote, PageHeader/Footer) | Fits exactly; permissive |
| OCR | PP-OCR models via `ort` (PaddleOCR is Apache-2.0; `oar-ocr` crate licence unverified) | `ocrs` is pure Rust but early-preview and its models are CC-BY-SA 4.0 |
| Formulas | PP-FormulaNet or UniMERNet (both Apache-2.0) → LaTeX → MathML via `math-core` or `pulldown-latex` | ONNX export availability to confirm |
| Excluded models | Marker/Surya weights (revenue-capped, non-compete licence), older MinerU models (AGPL) | |
| Other inputs | `pulldown-cmark` (Markdown), `html5ever` (HTML), `rdocx` or `docx-rust` (DOCX), own FB2/TXT parsers | RTF/DjVu/ODT: later, crates not yet researched |
| Hyphenation dictionaries | `hyphenation` crate or plain word lists | Check dictionary licences individually |

## 4. Architecture

Cargo workspace; everything funnels through one intermediate representation (IR).

```
inputs ──► IR (semantic document) ──► transforms ──► outputs
```

- `core-ir`: `Document { metadata, toc, blocks, assets }`. Blocks: Heading, Paragraph, List, Table, Figure, Formula, Code, Footnote, Aside, PageMarker. Every block keeps provenance (page, bounding box) and a confidence score.
- `input-pdf`: backend trait (PDFium / pure-Rust) → raw page model (chars with box, font, size, style; images; paths; outline; links; structure tree).
- `layout`: raw page model → IR. Rule-based passes in a fixed order, each independently testable: line building → block clustering → column/reading order → header/footer removal → paragraph joining → dehyphenation → headings → lists → footnotes → figures/captions → tables → fallback pass (low confidence → image crop).
- `ml` (optional feature): layout detection, OCR, formula recognition. Results feed the same passes as extra evidence; the tool must work fully without it.
- `input-docx`, `input-html`, `input-markdown`, `input-text`, `input-fb2`, `input-epub`.
- `transform`: image resize/greyscale, device profiles, chapter splitting, CSS generation, font handling.
- `output-epub`, `output-kepub`, `output-kindle` (pending decision), `output-fixed-layout`.
- `qa`: HTML report showing each source page next to the produced blocks, with low-confidence regions highlighted. This is the feature that makes the tool trustworthy and debuggable.
- `cli`: `convert in.pdf -o out.epub --profile kindle-paperwhite`. GUI comes last.

Cross-platform: pure Rust everywhere except PDFium and ONNX Runtime, both of which have prebuilt binaries for macOS, Windows and Linux. A later Apple app would wrap the core library via UniFFI/SwiftUI.

## 5. Milestones

| # | Goal | Done when |
|---|---|---|
| M0 | **Spike** (do first). Collect ~30 test PDFs across all classes in §1 (public-domain / openly licensed only, recorded in `ASSETS.md`). Compare PDFium vs `pdf_oxide` extraction. Verify licences flagged "unverified" here | Written decision on PDF backend; corpus in repo |
| M1 | **MVP**: born-digital single-column PDF → valid EPUB 3. Outline-based TOC, paragraph joining, dehyphenation, header/footer removal, images, cover, metadata, CLI | Novels and simple reports read cleanly; output passes EPUBCheck |
| M2 | Non-PDF inputs, KEPUB, device profiles | DOCX/HTML/Markdown/TXT/FB2 convert; Kobo output works |
| M3 | Complex layout: multi-column, footnotes, lists, tables, captions, confidence fallback, QA report | Two-column papers in correct order; textbooks degrade to images, never to scrambled text |
| M4 | Optional ML: layout model, OCR for scans, formulas | Scanned book converts; equations as MathML + image fallback |
| M5 | Kindle-native output (per decision), fixed-layout mode, GUI | |
| M6 | Hardening: fuzzing the parsers, resource limits (zip/decompression bombs, huge images), `cargo-deny` licence gate, `cargo-audit`, SBOM | |

Testing throughout: golden-file tests per layout pass, EPUBCheck in CI, reading-order accuracy measured against annotated pages (DocLayNet-style ground truth), regression corpus run on every change.

## 6. Decisions I need from you

1. **Kindle output and licence.** Options: (a) EPUB only, users use Send to Kindle, stays permissive, zero effort (recommended to start); (b) write our own KF8 writer from the public format documentation, permissive but weeks of work and must not copy Calibre/boko code; (c) depend on `boko` and make the project GPL-3.0.
2. **ML features.** OCR, layout and formula models are AI features under your rules. They would run fully on-device, as an optional feature. Models are either bundled (large download) or fetched on first use (a network call, needs disclosure). OK to plan for them from M4?
3. **PDFium native dependency** (robust, bundled binary) vs. pure Rust only (cleaner build, weaker on difficult PDFs). Recommendation: PDFium, with the pure-Rust backend kept as an option.
4. **Distribution**: open-source CLI, App Store app, or both? This changes sandboxing, bundling and the licence choice.
5. **Name**: yours, after a DPMAregister/EUIPO/App Store check.

## 7. Compliance notes

- **DRM**: the converter refuses DRM-protected input and contains no circumvention code (§ 95a UrhG; Apple 5.2).
- **Licences**: permissive only, enforced by `cargo-deny`. Model weights and dictionaries are assets with their own licences, recorded in `ASSETS.md`.
- **Privacy**: fully local, no telemetry, no accounts. The only possible network access is an opt-in model download.
- **Formats**: KF8/MOBI are Amazon formats documented by reverse engineering; "Kindle" and "Kobo" are third-party trademarks and may only be used descriptively ("for Kindle devices"), never in the name or icon.
- **Liability**: output can contain conversion errors; document known limitations (new ProdHaftG applies to software from today).
- Facts marked "unverified" or "self-reported" come from secondary sources and are re-checked in M0 before anything depends on them.
