//! Desktop app: a window around the converter library.
//!
//! Everything happens on this computer. The app opens no network
//! connections and stores nothing besides the EPUB files it is asked to write.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use converter::{Error, Options};
use serde::Serialize;
use std::path::{Path, PathBuf};

#[derive(Serialize)]
struct Done {
    output: String,
    title: String,
    chapters: usize,
    images: usize,
    warnings: Vec<String>,
}

/// A failure the window can explain in the user's language.
#[derive(Serialize)]
struct Failure {
    code: &'static str,
    detail: String,
}

impl From<Error> for Failure {
    fn from(e: Error) -> Self {
        let code = match &e {
            Error::InvalidPdf(_) => "invalid",
            Error::PasswordRequired => "password",
            Error::ExtractionNotPermitted => "protected",
            Error::Empty => "empty",
            Error::Internal(_) => "internal",
            Error::Io(_) => "io",
        };
        Failure {
            code,
            detail: e.to_string(),
        }
    }
}

/// `book.epub`, or `book (2).epub` and so on if that name is taken.
fn free_path(dir: &Path, stem: &str) -> PathBuf {
    let mut path = dir.join(format!("{stem}.epub"));
    let mut n = 2;
    while path.exists() {
        path = dir.join(format!("{stem} ({n}).epub"));
        n += 1;
    }
    path
}

fn convert_file(input: &Path, out_dir: Option<&Path>) -> Result<Done, Failure> {
    let bytes = std::fs::read(input).map_err(Error::Io)?;
    let stem = input
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("book")
        .to_string();
    let options = Options {
        fallback_title: Some(stem.clone()),
        ..Options::default()
    };
    let result = converter::convert_pdf(bytes, &options)?;

    let dir = out_dir.or(input.parent()).unwrap_or(Path::new("."));
    let output = free_path(dir, &stem);
    // Write next to the target first so a failure never leaves half a book.
    let partial = output.with_extension("epub.part");
    std::fs::write(&partial, &result.epub).map_err(Error::Io)?;
    if let Err(e) = std::fs::rename(&partial, &output) {
        let _ = std::fs::remove_file(&partial);
        return Err(Error::Io(e).into());
    }

    let doc = &result.document;
    Ok(Done {
        output: output.to_string_lossy().into_owned(),
        title: doc.title.clone(),
        chapters: doc.toc.len(),
        images: doc.assets.len(),
        warnings: result.warnings,
    })
}

#[tauri::command]
async fn convert(input: String, out_dir: Option<String>) -> Result<Done, Failure> {
    let task = tauri::async_runtime::spawn_blocking(move || {
        convert_file(Path::new(&input), out_dir.as_deref().map(Path::new))
    });
    task.await.unwrap_or_else(|e| {
        Err(Failure {
            code: "internal",
            detail: e.to_string(),
        })
    })
}

#[tauri::command]
fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .invoke_handler(tauri::generate_handler![convert, version])
        .run(tauri::generate_context!())
        .expect("the app could not start");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("converter-app-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn existing_books_are_never_overwritten() {
        let dir = temp_dir("names");
        assert_eq!(free_path(&dir, "book"), dir.join("book.epub"));
        std::fs::write(dir.join("book.epub"), b"x").unwrap();
        assert_eq!(free_path(&dir, "book"), dir.join("book (2).epub"));
        std::fs::write(dir.join("book (2).epub"), b"x").unwrap();
        assert_eq!(free_path(&dir, "book"), dir.join("book (3).epub"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn failures_carry_a_code_and_leave_no_file_behind() {
        let dir = temp_dir("fail");
        let input = dir.join("notes.pdf");
        std::fs::write(&input, b"this is not a PDF").unwrap();
        let failure = convert_file(&input, None).err().expect("must fail");
        assert_eq!(failure.code, "invalid");
        let missing = convert_file(&dir.join("missing.pdf"), None)
            .err()
            .expect("must fail");
        assert_eq!(missing.code, "io");
        let left: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(left, vec![std::ffi::OsString::from("notes.pdf")]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_pdf_becomes_an_epub_in_the_chosen_folder() {
        // The smallest useful PDF: one page, one line of text.
        let content = "BT /F1 12 Tf 72 720 Td (A short line of text for the test.) Tj ET";
        let objects = [
            "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
            "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>".to_string(),
            format!("<< /Length {} >>\nstream\n{content}\nendstream", content.len()),
            "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_string(),
        ];
        let mut pdf = String::from("%PDF-1.4\n");
        let mut offsets = Vec::new();
        for (i, o) in objects.iter().enumerate() {
            offsets.push(pdf.len());
            pdf.push_str(&format!("{} 0 obj\n{o}\nendobj\n", i + 1));
        }
        let xref = pdf.len();
        pdf.push_str("xref\n0 6\n0000000000 65535 f \n");
        for o in offsets {
            pdf.push_str(&format!("{o:010} 00000 n \n"));
        }
        pdf.push_str(&format!(
            "trailer\n<< /Size 6 /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n"
        ));

        let dir = temp_dir("ok");
        let out = dir.join("out");
        std::fs::create_dir_all(&out).unwrap();
        let input = dir.join("My Book.pdf");
        std::fs::write(&input, pdf).unwrap();
        let done = convert_file(&input, Some(&out))
            .ok()
            .expect("conversion failed");
        assert_eq!(Path::new(&done.output), out.join("My Book.epub"));
        assert_eq!(done.title, "My Book");
        let bytes = std::fs::read(&done.output).unwrap();
        assert_eq!(&bytes[..2], b"PK");
        assert!(!out.join("My Book.epub.part").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
