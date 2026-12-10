//! Whole folders: every PDF below a folder is converted, the originals are
//! left exactly as they were, and the e-books mirror the folder's layout.

mod common;
use common::pdfgen::*;
use common::typeset::*;
use converter::batch;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

fn temp_dir(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("folders-{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn pdf(seed: u64) -> Vec<u8> {
    let (pages, _) = typeset(&article(seed, 2, 2), &PageStyle::default());
    PdfDoc {
        pages,
        ..Default::default()
    }
    .build()
}

fn put(path: &Path, bytes: &[u8]) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, bytes).unwrap();
}

/// Every file below `dir` with its bytes, by relative path.
fn snapshot(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    fn walk(base: &Path, dir: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let kind = e.file_type().unwrap();
            if kind.is_dir() {
                walk(base, &e.path(), out);
            } else if kind.is_file() {
                let rel = e
                    .path()
                    .strip_prefix(base)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/");
                out.insert(rel, std::fs::read(e.path()).unwrap());
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(dir, dir, &mut out);
    out
}

fn library(dir: &Path) -> PathBuf {
    let root = dir.join("Library");
    put(&root.join("b-second.pdf"), &pdf(2));
    put(&root.join("A-first.PDF"), &pdf(1));
    put(&root.join("notes.txt"), b"not a book");
    put(&root.join("Science/Physics/waves.pdf"), &pdf(3));
    put(&root.join("Science/chemistry.pdf"), &pdf(4));
    put(&root.join("Science/broken.pdf"), b"this is not a PDF");
    put(&root.join("Novels/Deep/Deeper/Deepest/tale.pdf"), &pdf(5));
    put(&root.join(".hidden/secret.pdf"), &pdf(6));
    put(&root.join("Novels/.draft.pdf"), &pdf(7));
    std::fs::create_dir_all(root.join("Empty")).unwrap();
    root
}

fn names(root: &Path, found: &[PathBuf]) -> Vec<String> {
    found
        .iter()
        .map(|p| {
            p.strip_prefix(root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/")
        })
        .collect()
}

#[test]
fn finds_every_pdf_below_a_folder() {
    let dir = temp_dir("find");
    let root = library(&dir);
    assert_eq!(
        names(&root, &batch::find_pdfs(&root)),
        vec![
            "A-first.PDF",
            "b-second.pdf",
            "Novels/Deep/Deeper/Deepest/tale.pdf",
            "Science/broken.pdf",
            "Science/chemistry.pdf",
            "Science/Physics/waves.pdf",
        ]
    );
    assert!(batch::find_pdfs(&root.join("Empty")).is_empty());
    assert!(batch::find_pdfs(&root.join("does not exist")).is_empty());
}

#[cfg(unix)]
#[test]
fn links_are_not_followed() {
    let dir = temp_dir("links");
    let root = library(&dir);
    // A link back to the top would otherwise never end.
    std::os::unix::fs::symlink(&root, root.join("Science/loop")).unwrap();
    let outside = dir.join("Outside");
    put(&outside.join("elsewhere.pdf"), &pdf(8));
    std::os::unix::fs::symlink(&outside, root.join("Novels/outside")).unwrap();
    std::os::unix::fs::symlink(outside.join("elsewhere.pdf"), root.join("linked.pdf")).unwrap();
    assert_eq!(batch::find_pdfs(&root).len(), 6);
}

#[test]
fn e_books_mirror_the_folder_and_never_overwrite() {
    let root = Path::new("/books/Library");
    assert_eq!(
        batch::output_root(root, None),
        Path::new("/books/Library (EPUB)")
    );
    assert_eq!(
        batch::output_root(root, Some(Path::new("/out"))),
        Path::new("/out/Library")
    );
    let out = batch::output_root(root, None);
    assert_eq!(
        batch::output_dir(&out, root, &root.join("Science/Physics/waves.pdf")),
        Path::new("/books/Library (EPUB)/Science/Physics")
    );
    assert_eq!(batch::output_dir(&out, root, &root.join("top.pdf")), out);
    // A PDF that is not below the folder cannot escape the output folder.
    assert_eq!(
        batch::output_dir(&out, root, Path::new("/etc/../secret/x.pdf")),
        out
    );

    let dir = temp_dir("names");
    assert_eq!(batch::free_path(&dir, "book"), dir.join("book.epub"));
    batch::write_book(&dir.join("book.epub"), b"x").unwrap();
    assert_eq!(batch::free_path(&dir, "book"), dir.join("book (2).epub"));
    batch::write_book(&dir.join("new/deep/book.epub"), b"x").unwrap();
    assert!(dir.join("new/deep/book.epub").exists());
    assert!(!dir.join("new/deep/book.epub.part").exists());
}

#[test]
fn the_command_line_converts_a_folder_and_leaves_it_untouched() {
    let dir = temp_dir("cli");
    let root = library(&dir);
    let before = snapshot(&root);

    let run = Command::new(env!("CARGO_BIN_EXE_converter"))
        .arg(&root)
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&run.stdout);
    let stderr = String::from_utf8_lossy(&run.stderr);
    // One file is broken, so the run reports failure but finishes the rest.
    assert!(!run.status.success());
    assert!(
        stdout.contains("5 converted, 1 failed"),
        "{stdout}\n{stderr}"
    );
    assert!(stderr.contains("broken.pdf"), "{stderr}");

    assert_eq!(snapshot(&root), before, "the original folder changed");

    let out = dir.join("Library (EPUB)");
    let books = snapshot(&out);
    assert_eq!(
        books.keys().map(String::as_str).collect::<Vec<_>>(),
        vec![
            "A-first.epub",
            "Novels/Deep/Deeper/Deepest/tale.epub",
            "Science/Physics/waves.epub",
            "Science/chemistry.epub",
            "b-second.epub",
        ]
    );
    assert!(books.values().all(|b| b.starts_with(b"PK")));

    // A second run adds new files instead of replacing the first ones.
    let again = Command::new(env!("CARGO_BIN_EXE_converter"))
        .arg(&root)
        .arg("--quiet")
        .output()
        .unwrap();
    assert!(again.stdout.is_empty());
    let books = snapshot(&out);
    assert_eq!(books.len(), 10);
    assert!(books.contains_key("Science/chemistry (2).epub"));
    assert_eq!(snapshot(&root), before);
}

#[test]
fn the_command_line_takes_a_destination_and_reports_an_empty_folder() {
    let dir = temp_dir("dest");
    let root = library(&dir);
    let dest = dir.join("Elsewhere/Books");
    let run = Command::new(env!("CARGO_BIN_EXE_converter"))
        .arg(&root)
        .arg("-o")
        .arg(&dest)
        .output()
        .unwrap();
    assert!(String::from_utf8_lossy(&run.stdout).contains("5 converted"));
    assert!(dest.join("Science/Physics/waves.epub").exists());
    assert!(!dir.join("Library (EPUB)").exists());

    let empty = Command::new(env!("CARGO_BIN_EXE_converter"))
        .arg(root.join("Empty"))
        .output()
        .unwrap();
    assert!(!empty.status.success());
    assert!(String::from_utf8_lossy(&empty.stderr).contains("no PDFs found"));
    assert!(!root.join("Empty (EPUB)").exists());
}
