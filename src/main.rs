use converter::{Options, convert_pdf};
use std::path::PathBuf;
use std::process::ExitCode;

const USAGE: &str = "\
Converts a PDF into an EPUB e-book.

Usage: converter <input.pdf> [options]

Options:
  -o, --output <file>    Output file (default: input name with .epub)
      --title <text>     Book title (default: taken from the PDF)
      --author <text>    Author (default: taken from the PDF)
      --language <tag>   Language, e.g. en or de (default: detected)
  -q, --quiet            Do not print notes about the conversion
  -h, --help             Show this help
  -V, --version          Show the version
";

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
            s if s.starts_with('-') && s.len() > 1 => {
                eprintln!("error: unknown option {s}\n\n{USAGE}");
                Err(ExitCode::from(2))
            }
            _ if input.is_none() => {
                input = Some(a.into());
                Ok(())
            }
            _ => {
                eprintln!("error: only one input file is supported\n\n{USAGE}");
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
