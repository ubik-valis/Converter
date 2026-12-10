//! PDFs written by real software rather than by the test generator.
//!
//! These run when the producing program is installed and are skipped (with a
//! note) otherwise. On build servers (`CI` set) they run only when `CHROME`
//! names the browser to use.

mod common;
use common::typeset::*;
use common::*;
use converter::convert_pdf;
use converter::ir::Block as B;
use std::path::{Path, PathBuf};
use std::process::Command;

fn chrome() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("CHROME") {
        return Some(p.into());
    }
    // Build servers have other fonts and sandboxes; there the browser has to
    // be named explicitly.
    if std::env::var_os("CI").is_some() {
        return None;
    }
    [
        "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
        "/Applications/Chromium.app/Contents/MacOS/Chromium",
        "/usr/bin/google-chrome",
        "/usr/bin/chromium",
        "/usr/bin/chromium-browser",
    ]
    .iter()
    .map(PathBuf::from)
    .find(|p| p.exists())
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn spans_html(spans: &[Span]) -> String {
    spans
        .iter()
        .map(|s| {
            let t = esc(&s.text.replace(SHY, ""));
            match (s.sup, s.style) {
                (true, _) => format!("<sup>{t}</sup>"),
                (_, common::pdfgen::Style::Bold) => format!("<b>{t}</b>"),
                (_, common::pdfgen::Style::Italic) => format!("<i>{t}</i>"),
                (_, common::pdfgen::Style::Mono) => format!("<code>{t}</code>"),
                _ => t,
            }
        })
        .collect()
}

fn html(blocks: &[Block], css: &str) -> String {
    let mut body = String::new();
    let mut i = 0;
    while i < blocks.len() {
        match &blocks[i] {
            Block::Heading(l, t) => body.push_str(&format!("<h{l}>{}</h{l}>\n", esc(t))),
            Block::Para(s) => body.push_str(&format!("<p>{}</p>\n", spans_html(s))),
            Block::Bullet(_) => {
                body.push_str("<ul>\n");
                while let Some(Block::Bullet(s)) = blocks.get(i) {
                    body.push_str(&format!("<li>{}</li>\n", spans_html(s)));
                    i += 1;
                }
                body.push_str("</ul>\n");
                continue;
            }
            Block::Numbered(..) => {
                body.push_str("<ol>\n");
                while let Some(Block::Numbered(_, s)) = blocks.get(i) {
                    body.push_str(&format!("<li>{}</li>\n", spans_html(s)));
                    i += 1;
                }
                body.push_str("</ol>\n");
                continue;
            }
            Block::Code(lines) => {
                body.push_str(&format!("<pre>{}</pre>\n", esc(&lines.join("\n"))))
            }
            Block::Table(rows, _, _, bold_header) => {
                body.push_str("<table>\n");
                for (n, r) in rows.iter().enumerate() {
                    let tag = if *bold_header && n == 0 { "th" } else { "td" };
                    let cells: String = r
                        .iter()
                        .map(|c| format!("<{tag}>{}</{tag}>", esc(c)))
                        .collect();
                    body.push_str(&format!("<tr>{cells}</tr>\n"));
                }
                body.push_str("</table>\n");
            }
            Block::Footnotes(items, _) => {
                body.push_str("<div class=\"notes\">\n");
                for (label, text) in items {
                    body.push_str(&format!("<p><sup>{}</sup> {}</p>\n", esc(label), esc(text)));
                }
                body.push_str("</div>\n");
            }
            _ => {}
        }
        i += 1;
    }
    format!(
        "<!DOCTYPE html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>Harbour Notes</title>\
         <style>@page {{ size: A4; margin: 22mm; }} body {{ font-family: Georgia, 'Times New Roman', serif; font-size: 11pt; line-height: 1.4; }} \
         p {{ text-align: justify; hyphens: auto; -webkit-hyphens: auto; margin: 0 0 0.8em; }} pre {{ font-size: 9pt; }} {css}</style>\
         </head><body>\n{body}</body></html>"
    )
}

fn print(chrome: &Path, name: &str, html: &str, header_footer: bool) -> Vec<u8> {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("chrome");
    std::fs::create_dir_all(&dir).unwrap();
    let src = dir.join(format!("{name}.html"));
    let out = dir.join(format!("{name}.pdf"));
    let _ = std::fs::remove_file(&out);
    std::fs::write(&src, html).unwrap();
    let mut cmd = Command::new(chrome);
    cmd.arg("--headless=new")
        .arg("--disable-gpu")
        .arg("--no-first-run")
        .arg(format!("--print-to-pdf={}", out.display()));
    cmd.arg(format!(
        "--user-data-dir={}",
        dir.join(format!("profile-{name}")).display()
    ));
    if !header_footer {
        cmd.arg("--no-pdf-header-footer");
    }
    cmd.arg(format!("file://{}", src.display()));
    let status = cmd.output().expect("could not start the browser");
    assert!(
        out.exists(),
        "browser produced no PDF: {}",
        String::from_utf8_lossy(&status.stderr)
    );
    std::fs::read(out).unwrap()
}

fn rich_document() -> Vec<Block> {
    let mut rng = Rng(99);
    let mut blocks = vec![Block::Heading(1, "The Harbour".into())];
    for _ in 0..5 {
        blocks.push(para(&prose(&mut rng, 5)));
    }
    blocks.push(Block::Heading(2, "Letters & Ledgers".into()));
    blocks.push(Block::Para(vec![
        r("She kept "),
        b("careful records"),
        r(" of every "),
        i("unexpected arrival"),
        r(" and noted the tide with "),
        m("tide_table()"),
        r(" before the lamps were lit in the evening."),
    ]));
    blocks.push(Block::Bullet(vec![r("Count the nets.")]));
    blocks.push(Block::Bullet(vec![r("Repair the roof before the first storm of the winter arrives from the north and makes work on the slates impossible.")]));
    blocks.push(Block::Bullet(vec![r("Light the lantern.")]));
    blocks.push(Block::Heading(1, "An Unexpected Visitor".into()));
    for _ in 0..14 {
        blocks.push(para(&prose(&mut rng, 6)));
    }
    blocks.push(Block::Code(vec![
        "fn main() {".into(),
        "    let nets = 3;".into(),
        "    println!(\"{nets}\");".into(),
        "}".into(),
    ]));
    blocks.push(Block::Heading(1, "Departure".into()));
    for _ in 0..8 {
        blocks.push(para(&prose(&mut rng, 5)));
    }
    blocks
}

fn check(name: &str, pdf: Vec<u8>, blocks: &[Block]) {
    let c = convert_pdf(pdf, &options()).unwrap_or_else(|e| panic!("{name}: {e}"));
    epubcheck::validate(&c.epub);
    assert_matches(&c, blocks, name);
    let heads: Vec<(u8, String)> = c
        .document
        .blocks
        .iter()
        .filter_map(|b| {
            if let B::Heading { level, .. } = b {
                Some((*level, b.text()))
            } else {
                None
            }
        })
        .collect();
    let want: Vec<(u8, String)> = blocks
        .iter()
        .filter_map(|b| {
            if let Block::Heading(l, t) = b {
                Some((*l, t.clone()))
            } else {
                None
            }
        })
        .collect();
    assert_eq!(heads, want, "{name}: headings");
    assert!(
        c.document
            .blocks
            .iter()
            .any(|b| matches!(b, B::List { ordered: false, items, .. } if items.len() == 3)),
        "{name}: list"
    );
    assert!(
        c.document.blocks.iter().any(|b| matches!(b, B::Code(_))),
        "{name}: code block"
    );
    assert_eq!(c.document.language, "en", "{name}");
    assert!(c.warnings.is_empty(), "{name}: {:?}", c.warnings);
}

#[test]
fn chrome_single_column() {
    let Some(chrome) = chrome() else {
        return eprintln!("skipped: no Chromium-based browser found");
    };
    let blocks = rich_document();
    check(
        "chrome",
        print(&chrome, "single", &html(&blocks, ""), false),
        &blocks,
    );
}

#[test]
fn chrome_with_its_own_header_and_footer() {
    let Some(chrome) = chrome() else {
        return eprintln!("skipped: no Chromium-based browser found");
    };
    let blocks = rich_document();
    // Date, title, file URL and "n/m" page counters on every page.
    check(
        "chrome header/footer",
        print(&chrome, "furniture", &html(&blocks, ""), true),
        &blocks,
    );
}

#[test]
fn chrome_two_columns() {
    let Some(chrome) = chrome() else {
        return eprintln!("skipped: no Chromium-based browser found");
    };
    let blocks = rich_document();
    let css =
        "body { column-count: 2; column-gap: 9mm; font-size: 9.5pt; } h1 { column-span: all; }";
    check(
        "chrome two columns",
        print(&chrome, "columns", &html(&blocks, css), false),
        &blocks,
    );
}

#[test]
fn chrome_sans_serif_ragged_small_page() {
    let Some(chrome) = chrome() else {
        return eprintln!("skipped: no Chromium-based browser found");
    };
    let blocks = rich_document();
    let css = "@page { size: 120mm 190mm; margin: 14mm; } body { font-family: Helvetica, Arial, sans-serif; font-size: 10pt; } p { text-align: left; hyphens: manual; -webkit-hyphens: manual; text-indent: 1.4em; margin: 0; } h1 + p, h2 + p, ul + p, pre + p { text-indent: 0; }";
    check(
        "chrome paperback",
        print(&chrome, "paperback", &html(&blocks, css), false),
        &blocks,
    );
}

fn table_document() -> (Vec<Block>, Vec<Vec<String>>) {
    let mut rng = Rng(5);
    let rows: &[&[&str]] = &[
        &["Station", "High water", "Low water", "Remarks"],
        &[
            "Harbour",
            "4.2 m",
            "0.8 m",
            "Gauge by the lighthouse steps, read every morning before the ferry leaves",
        ],
        &["River mouth", "3.9 m", "1.1 m", "Sand bar"],
        &["Old pier", "4.0 m", "", "Low water not recorded"],
    ];
    let blocks = vec![
        Block::Heading(1, "Tide Tables".into()),
        para(&prose(&mut rng, 5)),
        table(rows, &[], TableLines::Grid, true),
        para(&prose(&mut rng, 5)),
    ];
    let cells = rows
        .iter()
        .map(|r| r.iter().map(|c| c.to_string()).collect())
        .collect();
    (blocks, cells)
}

fn check_table(name: &str, pdf: Vec<u8>, blocks: &[Block], cells: &[Vec<String>]) {
    let c = convert_pdf(pdf, &options()).unwrap_or_else(|e| panic!("{name}: {e}"));
    epubcheck::validate(&c.epub);
    assert_matches(&c, blocks, name);
    let found = c.document.blocks.iter().find_map(|b| match b {
        B::Table { header, rows } => Some((*header, rows)),
        _ => None,
    });
    let (header, rows) = found.unwrap_or_else(|| panic!("{name}: no table"));
    let got: Vec<Vec<String>> = rows
        .iter()
        .map(|r| {
            r.iter()
                .map(|c| c.iter().map(|i| i.text.as_str()).collect())
                .collect()
        })
        .collect();
    assert_eq!(got, cells, "{name}");
    assert!(header, "{name}: heading row");
}

#[test]
fn chrome_table_with_borders() {
    let Some(chrome) = chrome() else {
        return eprintln!("skipped: no Chromium-based browser found");
    };
    let (blocks, cells) = table_document();
    let css = "table { border-collapse: collapse; width: 100%; } th, td { border: 1px solid #444; padding: 4px 8px; text-align: left; vertical-align: top; }";
    check_table(
        "bordered",
        print(&chrome, "table-bordered", &html(&blocks, css), false),
        &blocks,
        &cells,
    );
}

#[test]
fn chrome_table_with_row_lines_only() {
    let Some(chrome) = chrome() else {
        return eprintln!("skipped: no Chromium-based browser found");
    };
    let (blocks, cells) = table_document();
    let css = "table { border-collapse: collapse; width: 100%; border-top: 2px solid #000; border-bottom: 2px solid #000; } th { border-bottom: 1px solid #000; } th, td { padding: 4px 8px; text-align: left; vertical-align: top; }";
    check_table(
        "row lines",
        print(&chrome, "table-lines", &html(&blocks, css), false),
        &blocks,
        &cells,
    );
}

#[test]
fn chrome_table_without_any_lines() {
    let Some(chrome) = chrome() else {
        return eprintln!("skipped: no Chromium-based browser found");
    };
    let (blocks, cells) = table_document();
    let css = "table { width: 100%; } th, td { padding: 4px 8px; text-align: left; vertical-align: top; }";
    check_table(
        "no lines",
        print(&chrome, "table-plain", &html(&blocks, css), false),
        &blocks,
        &cells,
    );
}

#[test]
fn chrome_footnotes_at_the_foot_of_the_page() {
    let Some(chrome) = chrome() else {
        return eprintln!("skipped: no Chromium-based browser found");
    };
    let mut rng = Rng(31);
    let blocks = vec![
        Block::Heading(1, "Harbour Notes".into()),
        Block::Para(vec![
            r(&prose(&mut rng, 3)),
            sup("1"),
            r(" "),
            r(&prose(&mut rng, 3)),
        ]),
        Block::Para(vec![r(&prose(&mut rng, 4)), sup("2")]),
        notes(
            &[
                ("1", "Harbour register for the year 1902, second volume."),
                (
                    "2",
                    "The figures were copied by hand and checked against the customs ledger, which survives only in part and has gaps of several months in every year.",
                ),
            ],
            NoteMarks::Raised,
        ),
    ];
    let css = ".notes { position: absolute; left: 0; right: 0; bottom: 0; font-size: 8.5pt; } \
               .notes::before { content: ''; display: block; width: 30%; border-top: 1px solid #000; margin-bottom: 4px; } \
               .notes p { margin: 0 0 2px; text-align: left; hyphens: none; }";
    let pdf = print(&chrome, "footnotes", &html(&blocks, css), false);
    let c = convert_pdf(pdf, &options()).unwrap();
    epubcheck::validate(&c.epub);
    assert_matches(&c, &blocks, "footnotes");
    let got: Vec<(String, String)> = c
        .document
        .notes
        .iter()
        .map(|n| {
            (
                n.label.clone(),
                n.inlines.iter().map(|i| i.text.as_str()).collect(),
            )
        })
        .collect();
    assert_eq!(
        got,
        vec![
            (
                "1".to_string(),
                "Harbour register for the year 1902, second volume.".to_string()
            ),
            (
                "2".to_string(),
                "The figures were copied by hand and checked against the customs ledger, which survives only in part and has gaps of several months in every year.".to_string()
            ),
        ]
    );
    let xhtml = epubcheck::validate(&c.epub).spine_xhtml();
    assert!(xhtml.contains("href=\"#fn1\"") && xhtml.contains("href=\"#fn2\""));
}
