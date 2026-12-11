<div align="center">

<img src="app/icons/128x128@2x.png" width="112" height="112" alt="">

# Converter

**Turn PDFs into e-books that actually read like books.**

Drop a PDF in, get an EPUB whose text reflows to fit any e-reader screen.<br>
Offline · macOS, Windows, Linux · written in Rust

[![Tests](https://github.com/ubik-valis/Converter/actions/workflows/ci.yml/badge.svg)](https://github.com/ubik-valis/Converter/actions/workflows/ci.yml)
![Platforms](https://img.shields.io/badge/platforms-macOS%20%7C%20Windows%20%7C%20Linux-17666c)
![Status](https://img.shields.io/badge/status-pre--release-b4541a)

<img src="docs/images/app.png" width="720" alt="The Converter window after a folder was dropped: three of five books converted, one fine, one marked to check, one marked as probably not usable because it is a scan.">

</div>

## The problem

A PDF is a picture of a printed page. On a phone or e-reader that means
zooming, scrolling sideways and losing your place. The usual way out, a
converter, tends to give you this:

- a new paragraph every line, or one endless paragraph
- "Chapter 3 · 47" from the page header in the middle of a sentence
- two-column pages read straight across, left and right mixed together
- words still cut in half by hy- phens

Fixing that by hand takes longer than reading the book.

## What Converter does

It works out what the page *means*, not just where the letters sit.

<table>
<tr>
<th width="50%">Before: a PDF page</th>
<th width="50%">After: the same text on an e-reader</th>
</tr>
<tr>
<td><img src="docs/images/before.png" alt="An A4 page in two justified columns with a date and title in the page header and a page number in the footer."></td>
<td><img src="docs/images/after.png" alt="The same article as a single column of large text with its headings and bullet list, without the header and footer."></td>
</tr>
</table>

<sub>Both pictures are real: the page was printed to PDF by a browser, converted with this tool, and the result rendered at e-reader width.</sub>

| | |
|---|---|
| **Paragraphs** | Lines are joined back into paragraphs, across columns and page breaks. Words split at line ends are put back together; real compounds like *well-known* keep their hyphen. |
| **Reading order** | Two- and three-column pages are read column by column, including headings that span the full width. |
| **Clean pages** | Running headers, footers and page numbers are recognised by their repetition and removed. No settings to tune per file. |
| **Structure** | Headings by level, a nested table of contents (from the PDF's bookmarks when it has them), bullet and numbered lists, code blocks with their indentation. |
| **Tagged PDFs** | Many PDFs from word processors, layout programs and browsers say outright what is a heading, where a paragraph ends and what a picture shows. Converter follows those tags when they cover the text, and falls back to reading the page by its looks when they do not. |
| **Footnotes** | Notes at the foot of a page are taken out of the text and linked: tap the marker to read the note, tap the note's number to jump back. Readers that support it show the note in a pop-up. |
| **Tables** | Tables come out as real tables, whether they are drawn with a full grid, with lines above and below only, or with no lines at all. Cells that wrap over several lines stay one cell. |
| **Formatting** | Bold, italic and monospaced text survive. |
| **Pictures** | Images stay where they belong. Page backgrounds and logos repeated on every page are dropped; a full-page first image becomes the cover. |
| **Languages** | Every major writing system: Latin with all its accents, Cyrillic, Greek, Armenian, Georgian, Arabic, Hebrew, Persian and Urdu (right to left, put back into reading order), the scripts of India, Thai, Lao, Khmer, Burmese, Tibetan, Amharic, Korean, Japanese and Chinese. About 60 languages are recognised, so the reader hyphenates and reads aloud correctly. |
| **Scanned books** | Pages that are only pictures of text are read by text recognition that ships inside the app and runs on your computer: no setup, no download, no internet. A second model tells text from pictures, formulas, tables and running heads, so a scanned textbook keeps its figures and formulas (as pictures) and loses its page numbers. Latin-script languages, Chinese, Japanese, Korean, Cyrillic, Greek, Arabic, Hindi and Thai have readers; crooked pages are straightened first. On a Mac the system’s own recognition is asked when the models are unsure, and the surer reading wins. Books read this way are marked, and pages the recognition is unsure about are flagged or left as pictures instead of being passed off as text. |
| **Whole folders** | Drop a folder and every PDF in it and its subfolders is converted. The e-books go into a new folder beside it, laid out the same way. Your PDFs are only read, never changed or moved. |
| **Honest output** | Every book gets a verdict: good, worth checking, or probably unusable, with the reasons in plain words. Converter notices scans, undecodable or garbled text, words run together or broken into letters, lines that never became paragraphs, missing text, long books without headings, formulas, and pages with drawings it could not carry over. |

The result is a standard EPUB 3 file that also opens on older EPUB 2 readers.
For Kindle, send it with Amazon's *Send to Kindle*, which accepts EPUB.

## Install

> [!NOTE]
> Converter is pre-release. Installers appear on the
> [Releases page](https://github.com/ubik-valis/Converter/releases) with the
> first tagged version. Until then, [build it from source](#build-from-source).

| System | File | Then |
|---|---|---|
| **macOS** | `.dmg` (`aarch64` for Apple silicon, `x64` for Intel) | Open it and drag Converter to Applications |
| **Windows** | `-setup.exe` | Run it |
| **Linux** | `.AppImage`, `.deb` or `.rpm` | Make the AppImage executable and run it, or install the package |

## Use

**The app** — open it and drop PDFs or whole folders on the window, or use
*Choose a folder…*. Each e-book is saved next to its PDF, or in a folder you
choose. A folder's e-books go into a new folder beside it, named after it
with "(EPUB)" added and laid out like the original. Existing files are never
overwritten and your PDFs are never changed. The list shows how far the
batch is, marks the books that deserve a second look and can show only
those.

**The command line**

```bash
converter book.pdf
```

```bash
converter book.pdf -o out.epub --title "My Book" --author "A. Writer" --language de
```

```bash
converter ~/Documents/Papers
```

converts every PDF below the folder into `~/Documents/Papers (EPUB)`.

## Private by design

- No account, no analytics, no update checks, no network connections at all.
- Your files are read and written on your computer and nowhere else.
- PDFs that need a password, or whose publisher forbids copying, are refused.
  Converter does not remove copy protection.

## How it works

```mermaid
flowchart LR
    A[PDF] --> B[Glyphs and images<br>with positions]
    B --> C[Lines and columns<br>reading order]
    C --> D[Paragraphs, headings,<br>lists, code]
    D --> E[Neutral document]
    E --> F[EPUB 3]
```

1. **Read** — every glyph with its position, size and font, every image, the
   bookmarks and metadata (`src/pdf.rs`, the only file that knows the PDF
   engine).
2. **Find the reading order** — glyphs become lines, lines become columns by
   recursively cutting the page along its white space (`src/layout/geometry.rs`).
3. **Rebuild the text** — repeated headers and footers are dropped, lines are
   joined into paragraphs, and headings, lists and code are classified
   (`src/layout/`).
4. **Write** — a format-neutral document (`src/ir.rs`) is written as EPUB by
   `src/epub.rs`, byte-for-byte reproducibly.

There is no machine-learning model in this pipeline; it is all geometry and
rules, which keeps it fast, small and predictable.

## Tested against the awkward cases

No third-party documents are needed. A test-only PDF writer typesets the same
text in many physical forms, so the expected result is always known exactly.

| Suite | What it proves |
|---|---|
| **Round trip** | 24 ways of encoding a PDF × 9 page layouts = 216 files that must each give back the source text exactly, as a valid EPUB. Font types, text operators, compression, cross-reference styles, rotated pages, columns, headers and footers. |
| **Scenarios** | One test per feature: inline styles, heading levels and contents, bookmarks, lists, code, every image colour model, covers, metadata, language detection, non-Latin scripts, hyphenation. |
| **Tagged PDFs** | Headings that look like text and text that looks like a heading, heading levels, paragraphs without gaps or indents, picture descriptions, and tags that must *not* be believed (one per line, or on a fraction of the text). |
| **Footnotes** | Raised, dotted and plain markers, symbols such as * and †, numbering that restarts on every page, notes under one of two columns, a paragraph that runs on past the notes, and small print or exponents that must *not* become notes. |
| **Tables** | Grids, row lines only, no lines, wrapped and empty cells, tables inside a column, and things that must *not* become tables (framed pages, separator lines, prose in columns). |
| **Robustness** | Files that are not PDFs, truncated files, 240 randomly damaged files, pathological structures, protected files. Converter may refuse; it must never crash, hang or write a broken book. |
| **Languages** | 56 languages, at least one for every major writing system, must come back letter for letter and with the right language code; right-to-left text with numbers and brackets in it; a quoted Hebrew phrase inside English; accents stored as separate marks. |
| **Demanding books** | A picture book of 120 plates with captions, pictures in two columns, a report of 24 tables in three line styles, a table broken by the page at every possible row, and a science textbook with numbered sections, formulas, figures, tables, lists, running heads and references. |
| **Problem detection** | Each kind of trouble is produced on purpose and must be reported, and clean books must come out without a single remark. |
| **Folders** | Nested folders, hidden files, links, name clashes; the originals must be byte-for-byte untouched afterwards. |
| **Scanned pages** | Real recognition on real pictures: a clean page, a scanned textbook page (formula, chart, table rebuilt cell by cell, running head, page number), and worn pages (turned, blurred, grainy, JPEG) in German, Japanese, Russian, Greek, Korean, Hindi, Arabic and Thai. Each must come back as its title and paragraphs, in reading order, with few letters wrong (German 1 %, Russian 2 %, Greek 3 %, Korean and Thai 4 %, Japanese and Hindi 5 %, Arabic 6 %). A stand-in recogniser checks the rules for unsure pages and photographs on every system. |
| **Real software** | Pages printed to PDF by a Chromium browser in four layouts, with tables, footnotes, and eight languages in their real fonts (Arabic and Hebrew included). |

Every EPUB produced in the tests goes through an independent structural
validator (`tests/common/epubcheck.rs`).

```bash
cargo test --workspace --no-fail-fast
```

## What it does not do yet

- **Tables** with merged cells lose the merging, and a table without lines
  needs three columns to be recognised (two when lines are drawn above and
  below it). A table that runs over a page break is joined, but one or two
  rows left alone on a page come out as plain lines. A table without lines
  that shares a page with a second text column is missed.
- **Formulas** are not reconstructed; their text comes out as ordinary lines.
- **Scans** are read by models that ship with the app. Share of letters
  wrong on worn test pages (turned a little, blurred, grainy, JPEG), models
  alone: English, German, Russian, Chinese, Japanese 0 %, Thai 0.2 %,
  Greek 0.7 %, Korean 0.9 %, French 1.2 %, Hindi 1.4 %, Arabic 1.4 %. On a
  Mac the system's recognition is asked when the models are unsure. Scripts
  without a reader (Hebrew, Armenian, Georgian, Tamil and others) stay
  pictures unless the Mac's recognition knows them. These are pages made
  for the tests, not a library of real scans; expect more mistakes on real
  ones. Recognised text has no bold or italic. A table on a scanned page
  is rebuilt when its cells form an even grid (one line of text per cell);
  other tables, and all formulas, are kept as pictures. Pages turned by up
  to 4 degrees are straightened; handwriting, curved pages and two pages
  on one scan are not handled.
- **Right-to-left** text follows a simplified version of the Unicode rules:
  numbers and Latin words inside Arabic or Hebrew are handled, deeper
  nesting is not.
- **No test can cover every human language.** The suite has one sample for
  each major script and for the languages most books are printed in.
  Languages that share a script and most of their small words (Hindi,
  Marathi and Nepali; Bosnian and Croatian) get the code of the most
  widely printed one, and for some the language is left undetermined.
- **Korean, Thai and other text broken inside words** at line ends is joined
  with a space (Korean) or without one (Thai, Chinese, Japanese); where the
  PDF broke a Korean word in the middle, a space appears inside it.
- **Some Chinese and Japanese characters** in PDFs printed from a browser on
  a Mac are described by the font in a way the PDF library misreads. The
  book is then marked "check" with the note that characters are garbled.
- **Drawings** made of lines and shapes (charts, diagrams) are not carried
  over; the pages they are on are named in the book's notes.
- **Footnotes** are linked when the note stands at the foot of the page its
  marker is on. Notes collected at the end of a chapter or book stay
  ordinary text, a note that continues on the next page is cut in two, and
  markers inside tables are not linked.
- Pictures get alternative text only when the PDF's tags provide it.
- From a tagged PDF, headings, paragraphs, page furniture and picture
  descriptions are taken from the tags; reading order, lists and tables are
  still worked out from the page.
- A compound word broken at a real hyphen that appears only once in the
  document is joined without its hyphen.
- Notes about a converted book are in English only.

Always look over a converted book before relying on it.

<p align="center"><img src="docs/images/table.png" alt="A converted page with a four-column table between two paragraphs" width="420"></p>

## Review and fix

No converter guesses right every time, so the app lets you check. Press
**Review** next to a finished book to read it as an e-reader would show it.
Click any line to turn it into a heading or back into text, set the title,
author and language, pick a cover from the book's pictures, then save. The
contents list follows your headings.

<p align="center"><img src="docs/images/review.png" alt="The review screen: book details and contents on the left, the book text on the right with one heading selected" width="720"></p>

## Roadmap

What would make the biggest difference, roughly in order:

- [x] **Review and fix** — see the result in the app and correct the title,
      author, language, cover and heading levels
- [x] **Tables** — ruled and aligned tables become real table markup
- [x] **Linked footnotes** — tap a marker, read the note, jump back
- [x] **Tagged PDFs** — follow the PDF's own structure where it has one
- [x] **Whole folders** — drop a folder, get a folder of e-books back
- [x] **Problem detection** — a verdict and plain reasons for every book
- [x] **Right-to-left scripts and 60 languages**
- [ ] **Accessibility** — alternative text prompts, page markers and the
      accessibility metadata that EPUB Accessibility 1.1 asks for
- [x] **Scanned books** — text recognition and page layout with bundled
      models on every system, plus the system's recognition on macOS
- [x] **Pages whose text cannot be decoded** (fonts without a character
      mapping, text that copies as scrambled letters) are drawn and read
      like scans; needs the models or a Mac
- [ ] **Scanned books: more scripts** — Hebrew, Armenian, Georgian, Tamil
      and others
- [x] **Scanned tables** — rebuilt when their cells form an even grid
- [x] **Drawn charts and diagrams** in ordinary PDFs kept as pictures
- [x] **Progress and stop** for long scans
- [ ] **Scanned tables with merged or multi-line cells, scanned formulas**
      — rebuilt instead of kept as pictures
- [x] **Formulas on their own line** kept as crisp pictures
- [ ] **Formulas** — real maths markup; formulas inside sentences
- [ ] **More inputs** — DOCX, HTML, Markdown and plain text into the same
      pipeline
- [ ] **Kobo-flavoured EPUB** for better page turns and statistics on Kobo
- [ ] **Signed installers** so macOS and Windows open the app without warnings

`PLAN.md` has the research behind these.

## Build from source

You need [Rust](https://rustup.rs) 1.88 or newer.

```bash
cargo build --release
```

The command-line tool is then at `target/release/converter`.

For the desktop app, which uses [Tauri 2](https://tauri.app) (on Linux,
install its [system packages](https://tauri.app/start/prerequisites/) first):

```bash
cargo install tauri-cli --version "^2" --locked
```

```bash
cd app && cargo tauri build
```

Installers end up in `target/release/bundle`.

Text recognition for scanned pages needs the models (about 220 MB, not kept
in git) and a runtime for them:

```bash
python3 scripts/fetch_models.py --dev-runtime
```

Every file is pinned to one revision and checked against its SHA-256. The
runtime this fetches is Microsoft's official ONNX Runtime build, which
contains Microsoft's usage reporting; Converter switches it off before the
library is loaded. It is for development and tests only. Releases ship a
runtime built from source with the reporting code left out (see
`RELEASE.md`). Without the models everything else works, and the tests that
need them skip themselves.

## Project layout

```
src/pdf.rs        reading the PDF
src/layout/       page geometry, reading order, paragraphs, headings, lists
src/ir.rs         the format-neutral document in between
src/quality.rs    the check that says which books need a second look
src/batch.rs      finding PDFs in folders and placing the e-books
src/epub.rs       EPUB writer
src/main.rs       command-line tool
app/              desktop app (Rust backend, HTML/CSS interface in app/ui)
site/             website
tests/            test suites and the PDF generator they use
```

| File | Purpose |
|---|---|
| `PLAN.md` | Research and road map |
| `COMPLIANCE.md` | Legal and privacy decisions |
| `CHANGELOG.md` | What each version contains |
| `RELEASE.md` | Checklist and steps for a release |
| `SECURITY.md` | How to report a security problem |
| `ASSETS.md` | Artwork and where it comes from |
| `THIRD-PARTY-NOTICES.txt` | Every open-source component and its licence |

## Status

Pre-release. Still open before a first public version:

- [x] Name chosen ("Converter")
- [ ] Name and icon checked for trademark conflicts
- [x] Licence chosen: MIT (`LICENSE`)
- [ ] Publisher details filled in (`app/ui/publisher.js`, `site/impressum.html`,
      `site/privacy.html`)
- [ ] Code signing for macOS and Windows

`RELEASE.md` has the full checklist, `CHANGELOG.md` what each version
contains, and `SECURITY.md` how to report a security problem.
