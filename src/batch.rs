//! Whole folders: find the PDFs below a folder and decide where each
//! e-book goes. The PDFs themselves are only ever read.

use crate::Error;
use std::path::{Component, Path, PathBuf};

/// Folders deeper than this are not entered.
const MAX_DEPTH: usize = 32;
/// No more than this many PDFs are taken from one folder.
pub const MAX_FILES: usize = 20_000;

/// Whether the path names a PDF, going by its extension.
pub fn is_pdf(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("pdf"))
}

/// Every PDF below `root`, sorted, folder by folder. Hidden files and
/// folders (names starting with a dot) are skipped, links are not followed,
/// and folders that cannot be read are passed over.
pub fn find_pdfs(root: &Path) -> Vec<PathBuf> {
    fn walk(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
        if depth > MAX_DEPTH || out.len() >= MAX_FILES {
            return;
        }
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        let mut files = Vec::new();
        let mut dirs = Vec::new();
        for e in entries.flatten() {
            let name = e.file_name();
            if name.to_string_lossy().starts_with('.') {
                continue;
            }
            // `file_type` does not follow links, so a link is neither.
            let Ok(kind) = e.file_type() else { continue };
            if kind.is_dir() {
                dirs.push(e.path());
            } else if kind.is_file() && is_pdf(&e.path()) {
                files.push(e.path());
            }
        }
        let key = |p: &PathBuf| p.file_name().map(|n| n.to_string_lossy().to_lowercase());
        files.sort_by_key(key);
        dirs.sort_by_key(key);
        for f in files {
            if out.len() < MAX_FILES {
                out.push(f);
            }
        }
        for d in dirs {
            walk(&d, depth + 1, out);
        }
    }
    let mut out = Vec::new();
    walk(root, 0, &mut out);
    out
}

/// The folder that receives the e-books of `root`: `dest/<name of root>`
/// when a destination was chosen, otherwise a new folder beside `root`
/// called `<name of root> (EPUB)`. Either way `root` itself stays untouched.
pub fn output_root(root: &Path, dest: Option<&Path>) -> PathBuf {
    let name = root
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "PDF".to_string());
    match dest {
        Some(d) => d.join(name),
        None => root.with_file_name(format!("{name} (EPUB)")),
    }
}

/// The folder for the e-book of `pdf`, mirroring where the PDF sits below
/// `root`.
pub fn output_dir(out_root: &Path, root: &Path, pdf: &Path) -> PathBuf {
    let mut dir = out_root.to_path_buf();
    if let Some(parent) = pdf.strip_prefix(root).ok().and_then(|rel| rel.parent()) {
        for c in parent.components() {
            if let Component::Normal(part) = c {
                dir.push(part);
            }
        }
    }
    dir
}

/// `book.epub`, or `book (2).epub` and so on if that name is taken.
pub fn free_path(dir: &Path, stem: &str) -> PathBuf {
    let mut path = dir.join(format!("{stem}.epub"));
    let mut n = 2;
    while path.exists() {
        path = dir.join(format!("{stem} ({n}).epub"));
        n += 1;
    }
    path
}

/// Write beside the target first so a failure never leaves half a book.
pub fn write_book(output: &Path, epub: &[u8]) -> Result<(), Error> {
    if let Some(dir) = output.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let partial = output.with_extension("epub.part");
    std::fs::write(&partial, epub)?;
    if let Err(e) = std::fs::rename(&partial, output) {
        let _ = std::fs::remove_file(&partial);
        return Err(Error::Io(e));
    }
    Ok(())
}
