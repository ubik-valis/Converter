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
    let raw = pdf::load(bytes)?;
    Ok(layout::analyze(raw, opts))
}

/// Convert a PDF into an EPUB.
pub fn convert_pdf(bytes: Vec<u8>, opts: &Options) -> Result<Conversion, Error> {
    let (document, issues) = pdf_to_document(bytes, opts)?;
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
