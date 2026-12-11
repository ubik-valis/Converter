use std::fmt;

/// Everything that can stop a conversion.
#[derive(Debug)]
pub enum Error {
    /// The input is not a readable PDF.
    InvalidPdf(String),
    /// The PDF needs a password we do not have.
    PasswordRequired,
    /// The PDF's own permission flags forbid extracting its content.
    ExtractionNotPermitted,
    /// The PDF has no pages.
    Empty,
    /// The PDF engine failed in an unexpected way.
    Internal(String),
    Io(std::io::Error),
    /// The caller asked to stop (see `convert_pdf_watched`).
    Cancelled,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Cancelled => write!(f, "the conversion was stopped"),
            Error::InvalidPdf(m) => write!(f, "this file is not a readable PDF ({m})"),
            Error::PasswordRequired => {
                write!(f, "this PDF is password-protected and cannot be converted")
            }
            Error::ExtractionNotPermitted => write!(
                f,
                "this PDF is protected against content extraction by its publisher and cannot be converted"
            ),
            Error::Empty => write!(f, "this PDF has no pages"),
            Error::Internal(m) => write!(f, "the PDF could not be processed ({m})"),
            Error::Io(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Io(e)
    }
}
