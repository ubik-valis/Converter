//! Desktop app: a window around the converter library.
//!
//! Everything happens on this computer. The app opens no network
//! connections and stores nothing besides the EPUB files it is asked to write.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use converter::edit::{self, Edits, Kind};
use converter::ir::Document;
use converter::{Error, Options};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Most picture data sent to the window for one preview.
const PREVIEW_IMAGE_BUDGET: usize = 12 * 1024 * 1024;
/// Pictures offered as cover.
const COVER_CHOICES: usize = 12;

#[derive(Serialize)]
struct Done {
    /// Handle for reviewing this book later.
    id: u64,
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

/// A converted book kept in memory so it can be reviewed and saved again.
struct Book {
    document: Document,
    warnings: Vec<String>,
    output: PathBuf,
}

#[derive(Default)]
struct Books {
    next: u64,
    open: HashMap<u64, Book>,
}

type Shelf = Mutex<Books>;

/// What the review screen shows.
#[derive(Serialize)]
struct Review {
    title: String,
    author: String,
    language: String,
    cover: Option<usize>,
    covers: Vec<CoverChoice>,
    html: String,
}

#[derive(Serialize)]
struct CoverChoice {
    asset: usize,
    src: String,
}

/// What the review screen sends back.
#[derive(Deserialize)]
struct Changes {
    title: String,
    author: String,
    language: String,
    cover: Option<usize>,
    /// Block index and its new kind: 0 for ordinary text, 1 to 6 for a heading level.
    kinds: Vec<(usize, u8)>,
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

/// Write next to the target first so a failure never leaves half a book.
fn write_book(output: &Path, epub: &[u8]) -> Result<(), Error> {
    let partial = output.with_extension("epub.part");
    std::fs::write(&partial, epub)?;
    if let Err(e) = std::fs::rename(&partial, output) {
        let _ = std::fs::remove_file(&partial);
        return Err(Error::Io(e));
    }
    Ok(())
}

fn summary(id: u64, book: &Book) -> Done {
    Done {
        id,
        output: book.output.to_string_lossy().into_owned(),
        title: book.document.title.clone(),
        chapters: book.document.toc.len(),
        images: book.document.assets.len(),
        warnings: book.warnings.clone(),
    }
}

fn convert_file(input: &Path, out_dir: Option<&Path>) -> Result<Book, Failure> {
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
    write_book(&output, &result.epub)?;
    Ok(Book {
        document: result.document,
        warnings: result.warnings,
        output,
    })
}

fn review_of(book: &Book) -> Review {
    let doc = &book.document;
    let covers = (0..doc.assets.len().min(COVER_CHOICES))
        .filter(|&n| doc.assets[n].data.len() <= PREVIEW_IMAGE_BUDGET / 4)
        .filter_map(|n| {
            Some(CoverChoice {
                asset: n,
                src: edit::asset_data_url(doc, n)?,
            })
        })
        .collect();
    Review {
        title: doc.title.clone(),
        author: doc.authors.join(", "),
        language: doc.language.clone(),
        cover: doc.cover,
        covers,
        html: edit::preview_html(doc, PREVIEW_IMAGE_BUDGET),
    }
}

/// Apply the reviewer's changes and write the book again, in place.
fn save_changes(book: &mut Book, changes: Changes) -> Result<(), Failure> {
    let kinds = changes
        .kinds
        .into_iter()
        .map(|(i, k)| (i, if k == 0 { Kind::Text } else { Kind::Heading(k) }))
        .collect();
    let edits = Edits {
        title: Some(changes.title),
        author: Some(changes.author),
        language: Some(changes.language),
        cover: Some(changes.cover),
        kinds,
    };
    let mut document = book.document.clone();
    edit::apply(&mut document, &edits);
    let epub = converter::epub::write(&document, &converter::epub::now_utc());
    write_book(&book.output, &epub)?;
    book.document = document;
    Ok(())
}

fn gone() -> Failure {
    Failure {
        code: "internal",
        detail: "this book is no longer open".into(),
    }
}

#[tauri::command]
async fn convert(
    shelf: tauri::State<'_, Shelf>,
    input: String,
    out_dir: Option<String>,
) -> Result<Done, Failure> {
    let task = tauri::async_runtime::spawn_blocking(move || {
        convert_file(Path::new(&input), out_dir.as_deref().map(Path::new))
    });
    let book = task.await.unwrap_or_else(|e| {
        Err(Failure {
            code: "internal",
            detail: e.to_string(),
        })
    })?;
    let mut books = shelf.lock().unwrap_or_else(|e| e.into_inner());
    books.next += 1;
    let id = books.next;
    let done = summary(id, &book);
    books.open.insert(id, book);
    Ok(done)
}

#[tauri::command]
fn review(shelf: tauri::State<'_, Shelf>, id: u64) -> Result<Review, Failure> {
    let books = shelf.lock().unwrap_or_else(|e| e.into_inner());
    books.open.get(&id).map(review_of).ok_or_else(gone)
}

#[tauri::command]
fn save_review(shelf: tauri::State<'_, Shelf>, id: u64, changes: Changes) -> Result<Done, Failure> {
    let mut books = shelf.lock().unwrap_or_else(|e| e.into_inner());
    let book = books.open.get_mut(&id).ok_or_else(gone)?;
    save_changes(book, changes)?;
    Ok(summary(id, book))
}

/// The window no longer lists this book; free its memory.
#[tauri::command]
fn forget(shelf: tauri::State<'_, Shelf>, id: u64) {
    shelf
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .open
        .remove(&id);
}

#[tauri::command]
fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

fn main() {
    tauri::Builder::default()
        .manage(Shelf::default())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .invoke_handler(tauri::generate_handler![
            convert,
            review,
            save_review,
            forget,
            version
        ])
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
        let mut book = convert_file(&input, Some(&out))
            .ok()
            .expect("conversion failed");
        assert_eq!(book.output, out.join("My Book.epub"));
        assert_eq!(book.document.title, "My Book");
        let bytes = std::fs::read(&book.output).unwrap();
        assert_eq!(&bytes[..2], b"PK");
        assert!(!out.join("My Book.epub.part").exists());

        // Review: the preview shows the text, and saving rewrites the same file.
        let shown = review_of(&book);
        assert!(shown.html.contains("A short line of text for the test."));
        assert_eq!(shown.title, "My Book");
        let changes = Changes {
            title: "Renamed".into(),
            author: "A. Writer".into(),
            language: "en".into(),
            cover: None,
            kinds: vec![(0, 1)],
        };
        save_changes(&mut book, changes)
            .ok()
            .expect("saving failed");
        assert_eq!(summary(1, &book).title, "Renamed");
        assert_eq!(book.document.toc.len(), 1);
        let again = std::fs::read(&book.output).unwrap();
        assert_ne!(again, bytes);
        let names: Vec<_> = std::fs::read_dir(&out)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(names, vec![std::ffi::OsString::from("My Book.epub")]);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
