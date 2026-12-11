//! Converts documents into e-reader formats.
//!
//! The pipeline is `input -> ir::Document -> output`. Today the only input is
//! PDF and the only output is EPUB 3.

pub mod batch;
pub mod edit;
pub mod epub;
pub mod error;
pub mod ir;
pub mod layout;
pub mod ocr;
pub mod pdf;
pub mod quality;
mod zip;

pub use error::Error;

/// Conversion settings. Everything is optional.
#[derive(Clone, Debug, Default)]
pub struct Options {
    /// Overrides the title found in the file.
    pub title: Option<String>,
    /// Overrides the author found in the file.
    pub author: Option<String>,
    /// BCP 47 language tag; detected when not given.
    pub language: Option<String>,
    /// Used when the file itself offers no title (typically the file name).
    pub fallback_title: Option<String>,
    /// Timestamp written into the EPUB (`YYYY-MM-DDThh:mm:ssZ`). Defaults to
    /// now; set it for byte-identical output across runs.
    pub modified: Option<String>,
    /// Leave scanned pages as pictures instead of reading their text.
    pub no_text_recognition: bool,
}

/// Result of a conversion.
pub struct Conversion {
    pub epub: Vec<u8>,
    pub document: ir::Document,
    /// Human-readable notes about anything that could not be converted
    /// cleanly: the messages of `issues`.
    pub warnings: Vec<String>,
    /// The same notes with their kind and weight.
    pub issues: Vec<quality::Issue>,
    /// Overall verdict: fine, worth checking, or probably unusable.
    pub quality: quality::Quality,
}

/// Analyse a PDF into the document model without writing an output file.
pub fn pdf_to_document(
    bytes: Vec<u8>,
    opts: &Options,
) -> Result<(ir::Document, Vec<quality::Issue>), Error> {
    let recognizer = if opts.no_text_recognition {
        None
    } else {
        ocr::system()
    };
    pdf_to_document_with(bytes, opts, recognizer.as_deref())
}

/// Like [`pdf_to_document`], reading scanned pages with the given
/// recogniser (or not at all).
pub fn pdf_to_document_with(
    bytes: Vec<u8>,
    opts: &Options,
    recognizer: Option<&dyn ocr::Recognizer>,
) -> Result<(ir::Document, Vec<quality::Issue>), Error> {
    document_watched(bytes, opts, recognizer, &mut |_| true)
}

/// How far a conversion has come. Only reading pictures of pages takes
/// long, so that is what is reported: the page about to be read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Progress {
    /// The page being read, counted from 1.
    pub page: usize,
    /// How many pages the PDF has.
    pub pages: usize,
}

fn document_watched(
    bytes: Vec<u8>,
    opts: &Options,
    recognizer: Option<&dyn ocr::Recognizer>,
    go_on: &mut dyn FnMut(Progress) -> bool,
) -> Result<(ir::Document, Vec<quality::Issue>), Error> {
    let mut raw = pdf::load_with(bytes, recognizer.is_some())?;
    if let Some(rec) = recognizer {
        let mut step = |page, pages| go_on(Progress { page, pages });
        ocr::apply_watched(&mut raw, rec, &mut step).ok_or(Error::Cancelled)?;
    }
    Ok(layout::analyze(raw, opts))
}

/// Convert a PDF into an EPUB.
pub fn convert_pdf(bytes: Vec<u8>, opts: &Options) -> Result<Conversion, Error> {
    let recognizer = if opts.no_text_recognition {
        None
    } else {
        ocr::system()
    };
    convert_pdf_with(bytes, opts, recognizer.as_deref())
}

/// Like [`convert_pdf`], reading scanned pages with the given recogniser
/// (or not at all).
pub fn convert_pdf_with(
    bytes: Vec<u8>,
    opts: &Options,
    recognizer: Option<&dyn ocr::Recognizer>,
) -> Result<Conversion, Error> {
    convert_pdf_watched(bytes, opts, recognizer, &mut |_| true)
}

/// Like [`convert_pdf_with`], for long books: `go_on` is called before
/// each page that text recognition reads. When it answers no, the
/// conversion stops with [`Error::Cancelled`].
pub fn convert_pdf_watched(
    bytes: Vec<u8>,
    opts: &Options,
    recognizer: Option<&dyn ocr::Recognizer>,
    go_on: &mut dyn FnMut(Progress) -> bool,
) -> Result<Conversion, Error> {
    let (document, issues) = document_watched(bytes, opts, recognizer, go_on)?;
    let warnings = issues.iter().map(|i| i.message.clone()).collect();
    let quality = quality::quality(&issues);
    let modified = opts.modified.clone().unwrap_or_else(epub::now_utc);
    let epub = epub::write(&document, &modified);
    Ok(Conversion {
        epub,
        document,
        warnings,
        issues,
        quality,
    })
}
