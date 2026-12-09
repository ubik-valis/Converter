# Converter (working title)

Turns PDF documents into reflowable EPUB e-books. Written in Rust, runs on
macOS, Windows and Linux, and works entirely offline.

> **Status: pre-release.** The name, licence and publisher details are not
> final. See [Before the first public release](#before-the-first-public-release).

## What it does

A PDF stores where each letter sits on a page; an e-book needs to know what is
a paragraph, a heading or a list. The converter rebuilds that structure:

- joins lines back into paragraphs, across columns and pages, and undoes
  end-of-line hyphenation
- finds the reading order of multi-column pages
- removes running headers, footers and page numbers
- recognises headings (and builds a table of contents from them or from the
  PDF's bookmarks), bullet and numbered lists, code blocks, footnote markers
- keeps bold, italic and monospaced text
- carries pictures over (JPEG untouched, everything else as PNG), drops page
  backgrounds and repeated logos, uses a full-page first image as the cover
- writes a valid EPUB 3 file that also opens on EPUB 2 readers

Kindle: send the EPUB with Amazon's *Send to Kindle*; it accepts EPUB directly.

## Using it

**App** – open it, drop PDFs on the window. Each e-book is saved next to its
PDF (or in a folder you choose). Existing files are never overwritten.

**Command line**

```bash
converter book.pdf                 # writes book.epub
converter book.pdf -o out.epub --title "My Book" --author "A. Writer" --language de
```

## What it does not do (yet)

- Tables and mathematical formulas are not reconstructed.
- Scanned pages without a text layer are kept as pictures (no OCR).
- Right-to-left scripts are not reordered.
- Footnote markers raised with a text-rise operator in composite fonts may come
  out as plain digits.
- A compound word broken at a real hyphen that appears only once in the
  document is joined without its hyphen.
- Notes about a converted book are shown in English only.

The app tells you when it meets something it cannot handle. Always check a
converted book before relying on it.

## Protected PDFs

PDFs that need a password, or whose publisher forbids copying, are refused.
The converter does not remove copy protection.

## Privacy

No accounts, no analytics, no network connections. The only files written are
the e-books you ask for.

## Building from source

Needs [Rust](https://rustup.rs) 1.88 or newer.

```bash
cargo build --release                 # command-line tool: target/release/converter
cargo test --workspace --no-fail-fast # all tests
```

Desktop app (uses [Tauri 2](https://tauri.app); on Linux install its
[system packages](https://tauri.app/start/prerequisites/) first):

```bash
cargo install tauri-cli --version "^2" --locked
cd app && cargo tauri build           # installers in target/release/bundle
```

## How it is tested

No third-party documents are needed. A test-only PDF writer typesets the same
text in many physical forms, so the expected result is always known exactly:

| Suite | What it covers |
|---|---|
| `tests/roundtrip.rs` | 24 PDF encodings × 9 page layouts (216 combinations): font types, text operators, compression, cross-reference styles, rotation, columns, headers and footers. Each must give back the source text exactly, as a valid EPUB. |
| `tests/scenarios.rs` | One test per feature: inline styles, headings and contents, bookmarks, lists, code, images in every colour model, covers, metadata, languages, non-Latin scripts, hyphenation. |
| `tests/robustness.rs` | Files that are not PDFs, truncated and randomly damaged files, pathological structures, password- and permission-protected files. The converter may refuse; it must never crash, hang or write a broken book. |
| `tests/real_producers.rs` | Pages printed to PDF by a real Chromium-based browser, if one is installed. |
| `app/src/main.rs` | The app's file handling. |

Every EPUB produced in the tests is checked by an independent validator in
`tests/common/epubcheck.rs` (container layout, package metadata, manifest and
spine consistency, well-formed XHTML, links, images).

## Project layout

```
src/pdf.rs        reading the PDF (the only file that knows the PDF engine)
src/layout/       page geometry, reading order, paragraphs, headings, lists
src/ir.rs         the format-neutral document in between
src/epub.rs       EPUB writer
src/main.rs       command-line tool
app/              desktop app (Rust backend, HTML/CSS interface in app/ui)
site/             website
```

`PLAN.md` holds the research and the road map; `COMPLIANCE.md` records legal
and privacy decisions; `ASSETS.md` lists artwork; `THIRD-PARTY-NOTICES.txt`
lists every open-source component with its licence.

## Before the first public release

- [ ] Final name chosen and checked for trademark conflicts; bundle
      identifier in `app/tauri.conf.json` set
- [ ] Licence chosen and `LICENSE` file added
- [ ] Publisher details filled in (`app/ui/publisher.js`, `site/impressum.html`,
      `site/privacy.html`)
- [ ] Code-signing set up for macOS and Windows (see `.github/workflows/release.yml`)
