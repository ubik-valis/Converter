# Changelog

All notable changes to Converter. Versions follow [Semantic Versioning](https://semver.org).

## 0.1.0 — unreleased

First public version.

### Converting
- PDF to reflowable EPUB 3: paragraphs joined across lines, columns and pages;
  hyphenated words put back together; running heads, footers and page numbers
  removed.
- Headings with levels and a nested table of contents (from the PDF's
  bookmarks when it has them), lists, code blocks, bold, italic and monospace.
- Tables (full grid, lines above and below only, or no lines), including
  tables that run over a page break.
- Footnotes linked to their markers, with pop-up support on readers that
  have it.
- Tagged PDFs: headings, paragraphs and picture descriptions are taken from
  the PDF's own structure when it covers the text.
- Pictures in place; page backgrounds and repeated ornaments dropped; a
  full-page first picture becomes the cover.
- Scanned pages are read by the operating system's text recognition on
  macOS, on the device.
- Every major writing system, including right-to-left scripts; about 60
  languages are recognised.

### App
- Drop PDFs or whole folders; folders are searched all the way down and the
  e-books are written to a separate folder laid out like the original.
- A verdict for every book (good, check, probably unusable) with reasons in
  plain words.
- Review and fix: title, author, language, cover and heading levels.
- English and German interface. Works offline; no accounts, no analytics.

### Command line
- `converter book.pdf` and `converter folder/`.

### Known limitations
- No text recognition for scans on Windows and Linux; formulas and line
  drawings are not reconstructed. The full list is in the README under "What it does not do
  yet".
- The installers are not code-signed yet: macOS and Windows warn on first
  start.
