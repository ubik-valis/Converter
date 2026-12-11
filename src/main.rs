use converter::{Options, batch, convert_pdf};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const USAGE: &str = "\
Converts PDFs into EPUB e-books. The PDFs are only read, never changed.

Usage: converter <input.pdf> [options]
       converter <folder> [options]

A folder is searched for PDFs, including all folders inside it. The e-books
go into a new folder beside it, named \"<folder> (EPUB)\", laid out like the
original; existing files are never overwritten.

Options:
  -o, --output <path>    For a PDF: the output file (default: input name
                         with .epub). For a folder: the folder that
                         receives the e-books.
      --title <text>     Book title (default: taken from the PDF)
      --author <text>    Author (default: taken from the PDF)
      --language <tag>   Language, e.g. en or de (default: detected)
      --no-text-recognition
                         Keep scanned pages as pictures instead of reading
                         their text
  -q, --quiet            Do not print notes about the conversion
  -h, --help             Show this help
  -V, --version          Show the version
";

/// Convert every PDF below `root`; fails if any of them did.
fn convert_folder(root: &Path, dest: Option<&Path>, opts: &Options, quiet: bool) -> ExitCode {
    let pdfs = batch::find_pdfs(root);
    if pdfs.is_empty() {
        eprintln!("error: no PDFs found in {}", root.display());
        return ExitCode::FAILURE;
    }
    let out_root = match dest {
        Some(d) => d.to_path_buf(),
        None => batch::output_root(root, None),
    };
    let (mut done, mut failed) = (0usize, 0usize);
    for (n, pdf) in pdfs.iter().enumerate() {
        let shown = pdf.strip_prefix(root).unwrap_or(pdf).display();
        let stem = pdf
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "book".into());
        let mut o = opts.clone();
        o.fallback_title = Some(stem.clone());
        let result = std::fs::read(pdf)
            .map_err(converter::Error::Io)
            .and_then(|bytes| convert_pdf(bytes, &o))
            .and_then(|c| {
                let output = batch::free_path(&batch::output_dir(&out_root, root, pdf), &stem);
                batch::write_book(&output, &c.epub).map(|_| (output, c.warnings))
            });
        match result {
            Ok((output, warnings)) => {
                done += 1;
                if !quiet {
                    println!("[{}/{}] {shown} -> {}", n + 1, pdfs.len(), output.display());
                    for w in &warnings {
                        eprintln!("  note: {w}");
                    }
                }
            }
            Err(e) => {
                failed += 1;
                eprintln!("[{}/{}] {shown}: error: {e}", n + 1, pdfs.len());
            }
        }
    }
    if !quiet {
        println!(
            "{done} converted, {failed} failed. E-books are in {}",
            out_root.display()
        );
    }
    if failed == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

fn main() -> ExitCode {
    let mut input: Option<PathBuf> = None;
    let mut output: Option<PathBuf> = None;
    let mut opts = Options::default();
    let mut quiet = false;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        let mut value = |name: &str| -> Result<String, ExitCode> {
            args.next().ok_or_else(|| {
                eprintln!("error: {name} needs a value");
                ExitCode::from(2)
            })
        };
        let r = match a.as_str() {
            "-h" | "--help" => {
                print!("{USAGE}");
                return ExitCode::SUCCESS;
            }
            "-V" | "--version" => {
                println!("{}", env!("CARGO_PKG_VERSION"));
                return ExitCode::SUCCESS;
            }
            "-q" | "--quiet" => {
                quiet = true;
                Ok(())
            }
            "-o" | "--output" => value("--output").map(|v| output = Some(v.into())),
            "--title" => value("--title").map(|v| opts.title = Some(v)),
            "--author" => value("--author").map(|v| opts.author = Some(v)),
            "--language" => value("--language").map(|v| opts.language = Some(v)),
            "--no-text-recognition" => {
                opts.no_text_recognition = true;
                Ok(())
            }
            s if s.starts_with('-') && s.len() > 1 => {
                eprintln!("error: unknown option {s}\n\n{USAGE}");
                Err(ExitCode::from(2))
            }
            _ if input.is_none() => {
                input = Some(a.into());
                Ok(())
            }
            _ => {
                eprintln!("error: only one input is supported\n\n{USAGE}");
                Err(ExitCode::from(2))
            }
        };
        if let Err(code) = r {
            return code;
        }
    }
    let Some(input) = input else {
        eprint!("{USAGE}");
        return ExitCode::from(2);
    };
    if input.is_dir() {
        return convert_folder(&input, output.as_deref(), &opts, quiet);
    }
    let output = output.unwrap_or_else(|| input.with_extension("epub"));
    opts.fallback_title = input.file_stem().map(|s| s.to_string_lossy().into_owned());

    let bytes = match std::fs::read(&input) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("error: cannot read {}: {e}", input.display());
            return ExitCode::FAILURE;
        }
    };
    match convert_pdf(bytes, &opts) {
        Ok(c) => {
            if let Err(e) = std::fs::write(&output, &c.epub) {
                eprintln!("error: cannot write {}: {e}", output.display());
                return ExitCode::FAILURE;
            }
            if !quiet {
                for w in &c.warnings {
                    eprintln!("note: {w}");
                }
                println!("{}", output.display());
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}
