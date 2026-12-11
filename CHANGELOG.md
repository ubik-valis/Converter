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
- Scanned pages are read by text recognition that ships inside the app
  (PP-OCRv6, with PP-OCRv5 readers for Cyrillic, Greek, Arabic, Korean,
  Devanagari and Thai) and runs on the device. Crooked pages are
  straightened first.
- Long lines of a scan are read in pieces, which the readers handle better;
  full stops in Arabic, which its reader leaves out, are taken from the
  page; stray marks above and below Thai and Hindi letters no longer break
  paragraphs; a large title is kept when the layout takes it for a running
  head.
- Charts and diagrams drawn with lines and curves in ordinary PDFs are
  kept as pictures, with the words that label them. Before, they were
  dropped and their labels ended up in the text. Drawings made only of
  straight horizontal and vertical lines (plain bar charts, block diagrams
  without arrows) are still not recognised as drawings.
- Formulas set on a line of their own in ordinary PDFs are kept as
  pictures, together with their number, where the bundled layout model is
  present (pages with signs of mathematics are drawn and looked at; this
  takes about a second per such page). Formulas inside a sentence stay
  text.
- While a scan is read, the app says which page it is at, and removing the
  book from the list stops it. For other programs: `convert_pdf_watched`
  and `Error::Cancelled`.
- A table on a scanned page is rebuilt as a real table when its cells form
  an even grid. Formulas and tables that stay pictures are saved as sharp
  black-on-white PNG.
- Pages whose text is there but cannot be decoded (it copies as scrambled
  letters or empty boxes) are drawn as pictures and read by the same text
  recognition. Scrambled text that looks like ordinary words in another
  alphabet is not noticed. A layout model (PP-DocLayoutV4) keeps
  pictures, formulas and tables of a scanned page as pictures and leaves
  out running heads and page numbers. On macOS the system's recognition is
  used as well. Pages the recognition is unsure about are flagged or left
  as pictures.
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
- Scans in scripts without a reader (Hebrew, Armenian, Georgian, Tamil and
  others) stay pictures on Windows and Linux.
  Formulas, and tables with merged or multi-line cells, on scanned pages
  are kept as pictures. Formulas are pictures, not real maths markup, and
  formulas inside a sentence may still read out of order.
  yet".
- The installers are not code-signed yet: macOS and Windows warn on first
  start.
