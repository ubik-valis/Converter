//! Desktop app: a window around the converter library.
//!
//! Everything happens on this computer. The app opens no network
//! connections and stores nothing besides the EPUB files it is asked to write.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use converter::batch::{self, free_path, write_book};
use converter::edit::{self, Edits, Kind};
use converter::ir::Document;
use converter::quality::{self, Issue};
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
    /// `good`, `check` or `poor`.
    quality: &'static str,
    warnings: Vec<String>,
    /// The folder a whole-folder conversion writes into.
    out_root: Option<String>,
}

/// A PDF waiting to be converted.
#[derive(Serialize)]
struct Found {
    path: String,
    /// What the list shows: the file name, or the path from the dropped
    /// folder on.
    name: String,
    /// The dropped folder this PDF was found in.
    root: Option<String>,
}

/// What was dropped, sorted out: PDFs to convert, and what was left aside.
#[derive(Serialize)]
struct Dropped {
    found: Vec<Found>,
    /// Folders without any PDF.
    empty: Vec<String>,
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
            Error::Cancelled => "cancelled",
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
    issues: Vec<Issue>,
    output: PathBuf,
    out_root: Option<PathBuf>,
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

fn summary(id: u64, book: &Book) -> Done {
    Done {
        id,
        output: book.output.to_string_lossy().into_owned(),
        title: book.document.title.clone(),
        chapters: book.document.toc.len(),
        images: book.document.assets.len(),
        quality: quality::quality(&book.issues).as_str(),
        warnings: book.issues.iter().map(|i| i.message.clone()).collect(),
        out_root: book
            .out_root
            .as_ref()
            .map(|p| p.to_string_lossy().into_owned()),
    }
}

/// Sort out what was dropped or chosen: files stay as they are, folders are
/// searched for PDFs, all the way down.
fn expand(paths: &[String]) -> Dropped {
    let mut dropped = Dropped {
        found: Vec::new(),
        empty: Vec::new(),
    };
    let base = |p: &Path| {
        p.file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| p.to_string_lossy().into_owned())
    };
    for raw in paths {
        let path = Path::new(raw);
        if !path.is_dir() {
            dropped.found.push(Found {
                path: raw.clone(),
                name: base(path),
                root: None,
            });
            continue;
        }
        let pdfs = batch::find_pdfs(path);
        if pdfs.is_empty() {
            dropped.empty.push(base(path));
        }
        for pdf in pdfs {
            let rel = pdf.strip_prefix(path).unwrap_or(&pdf);
            let name = Path::new(&base(path)).join(rel);
            dropped.found.push(Found {
                path: pdf.to_string_lossy().into_owned(),
                name: name.to_string_lossy().replace('\\', "/"),
                root: Some(raw.clone()),
            });
        }
    }
    dropped
}

#[cfg(test)]
fn convert_file(
    input: &Path,
    out_dir: Option<&Path>,
    root: Option<&Path>,
) -> Result<Book, Failure> {
    convert_file_watched(input, out_dir, root, &mut |_| true)
}

/// Convert one PDF. A PDF from a dropped folder (`root`) goes into that
/// folder's own output folder, laid out like the original; any other PDF
/// goes to `out_dir`, or beside the PDF. The PDF is only read. `go_on`
/// hears of every scanned page about to be read and may stop the
/// conversion; nothing is written then.
fn convert_file_watched(
    input: &Path,
    out_dir: Option<&Path>,
    root: Option<&Path>,
    go_on: &mut dyn FnMut(converter::Progress) -> bool,
) -> Result<Book, Failure> {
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
    let recognizer = converter::ocr::system();
    let result = converter::convert_pdf_watched(bytes, &options, recognizer.as_deref(), go_on)?;
    let out_root = root.map(|r| batch::output_root(r, out_dir));
    let dir = match (&out_root, root) {
        (Some(o), Some(r)) => batch::output_dir(o, r, input),
        _ => out_dir
            .or(input.parent())
            .unwrap_or(Path::new("."))
            .to_path_buf(),
    };
    let output = free_path(&dir, &stem);
    write_book(&output, &result.epub)?;
    Ok(Book {
        document: result.document,
        issues: result.issues,
        output,
        out_root,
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
    // Headings marked by hand settle the missing contents list.
    if !book.document.toc.is_empty() {
        book.issues.retain(|i| i.code != "no-headings");
    }
    Ok(())
}

fn gone() -> Failure {
    Failure {
        code: "internal",
        detail: "this book is no longer open".into(),
    }
}

/// Set when the window asks to stop the book being converted.
#[derive(Default)]
struct Stop(std::sync::Arc<std::sync::atomic::AtomicBool>);

/// Told to the window while the pages of a scan are read.
#[derive(Clone, Serialize)]
struct Reading {
    page: usize,
    pages: usize,
}

#[tauri::command]
async fn convert(
    window: tauri::Window,
    shelf: tauri::State<'_, Shelf>,
    stop: tauri::State<'_, Stop>,
    input: String,
    out_dir: Option<String>,
    root: Option<String>,
) -> Result<Done, Failure> {
    use std::sync::atomic::Ordering;
    use tauri::Emitter as _;
    let stop = stop.0.clone();
    stop.store(false, Ordering::SeqCst);
    let task = tauri::async_runtime::spawn_blocking(move || {
        convert_file_watched(
            Path::new(&input),
            out_dir.as_deref().map(Path::new),
            root.as_deref().map(Path::new),
            &mut |p| {
                let _ = window.emit(
                    "reading",
                    Reading {
                        page: p.page,
                        pages: p.pages,
                    },
                );
                !stop.load(Ordering::SeqCst)
            },
        )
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

/// Stop the book that is being converted. Nothing is written for it.
#[tauri::command]
fn cancel(stop: tauri::State<'_, Stop>) {
    stop.0.store(true, std::sync::atomic::Ordering::SeqCst);
}

#[tauri::command]
async fn dropped(paths: Vec<String>) -> Result<Dropped, Failure> {
    tauri::async_runtime::spawn_blocking(move || expand(&paths))
        .await
        .map_err(|e| Failure {
            code: "internal",
            detail: e.to_string(),
        })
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
        .manage(Stop::default())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            // The models for text recognition ship inside the app.
            use tauri::Manager as _;
            if let Ok(dir) = app.path().resource_dir() {
                converter::ocr::models::set_folder(dir.join("models"));
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            convert,
            cancel,
            dropped,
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
        let failure = convert_file(&input, None, None).err().expect("must fail");
        assert_eq!(failure.code, "invalid");
        let missing = convert_file(&dir.join("missing.pdf"), None, None)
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

    /// The smallest useful PDF: one page, one line of text.
    fn tiny_pdf() -> String {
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
        pdf
    }

    #[test]
    fn a_dropped_folder_is_searched_and_mirrored() {
        let dir = temp_dir("folder");
        let root = dir.join("Shelf");
        std::fs::create_dir_all(root.join("Sub/Deeper")).unwrap();
        std::fs::create_dir_all(dir.join("Nothing")).unwrap();
        std::fs::write(root.join("one.pdf"), tiny_pdf()).unwrap();
        std::fs::write(root.join("Sub/Deeper/two.pdf"), tiny_pdf()).unwrap();
        std::fs::write(root.join("Sub/readme.txt"), "no").unwrap();
        let single = dir.join("single.pdf");
        std::fs::write(&single, tiny_pdf()).unwrap();

        let text = |p: &Path| p.to_string_lossy().into_owned();
        let dropped = expand(&[text(&root), text(&single), text(&dir.join("Nothing"))]);
        let names: Vec<&str> = dropped.found.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(
            names,
            vec!["Shelf/one.pdf", "Shelf/Sub/Deeper/two.pdf", "single.pdf"]
        );
        assert_eq!(dropped.empty, vec!["Nothing".to_string()]);
        assert_eq!(dropped.found[0].root.as_deref(), Some(text(&root).as_str()));
        assert!(dropped.found[2].root.is_none());

        // The folder's books go into a folder of their own; the folder
        // itself gains nothing.
        let before: Vec<_> = std::fs::read_dir(&root).unwrap().count().to_string().into();
        for f in &dropped.found[..2] {
            let book = convert_file(Path::new(&f.path), None, f.root.as_deref().map(Path::new))
                .ok()
                .expect("conversion failed");
            assert_eq!(book.out_root, Some(dir.join("Shelf (EPUB)")));
        }
        assert!(dir.join("Shelf (EPUB)/one.epub").exists());
        assert!(dir.join("Shelf (EPUB)/Sub/Deeper/two.epub").exists());
        let after: Vec<_> = std::fs::read_dir(&root).unwrap().count().to_string().into();
        assert_eq!(before, after);
        assert!(!root.join("one.epub").exists());

        // With a destination chosen, the folder keeps its name inside it.
        let dest = dir.join("Dest");
        let f = &dropped.found[1];
        let book = convert_file(
            Path::new(&f.path),
            Some(&dest),
            f.root.as_deref().map(Path::new),
        )
        .ok()
        .expect("conversion failed");
        assert_eq!(book.output, dest.join("Shelf/Sub/Deeper/two.epub"));
        assert_eq!(summary(1, &book).quality, "good");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_pdf_becomes_an_epub_in_the_chosen_folder() {
        let pdf = tiny_pdf();

        let dir = temp_dir("ok");
        let out = dir.join("out");
        std::fs::create_dir_all(&out).unwrap();
        let input = dir.join("My Book.pdf");
        std::fs::write(&input, pdf).unwrap();
        let mut book = convert_file(&input, Some(&out), None)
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
