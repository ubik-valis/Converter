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

/// Real fonts, real shaping: the browser sets each script with whatever
/// font the system has for it. Scripts the system cannot draw are left out
/// by comparing only what was printed with a font (no empty boxes).
#[test]
fn chrome_many_scripts() {
    let Some(chrome) = chrome() else {
        eprintln!("skipped: no Chrome found");
        return;
    };
    // (language, right to left, title, paragraph)
    let samples: &[(&str, bool, &str, &str)] = &[
        (
            "de",
            false,
            "Der Hafen",
            "Der Hafen war am frühen Morgen still. Die Schiffe warteten seit drei Tagen auf den Wind, und der Kapitän schrieb in sein Buch, dass das Meer mit niemandem gnädig ist.",
        ),
        (
            "ru",
            false,
            "Гавань",
            "Гавань была тихой ранним утром. Корабли уже три дня ждали ветра. Капитан записал в тетради, что море не щадит никого и что он это знал, как знал его отец.",
        ),
        (
            "el",
            false,
            "Το λιμάνι",
            "Το λιμάνι ήταν ήσυχο νωρίς το πρωί. Τα πλοία περίμεναν τον άνεμο τρεις μέρες. Ο καπετάνιος έγραψε στο τετράδιό του ότι η θάλασσα δεν λυπάται κανέναν.",
        ),
        (
            "he",
            true,
            "הנמל",
            "הנמל היה שקט בשעות הבוקר המוקדמות. הספינות חיכו לרוח שלושה ימים. הקברניט כתב ביומנו בשנת 1902 שהים אינו מרחם על איש.",
        ),
        (
            "ar",
            true,
            "الميناء",
            "كان الميناء هادئا في الصباح الباكر. انتظرت السفن الريح ثلاثة أيام. كتب القبطان في دفتره عام 1902 أن البحر لا يرحم أحدا.",
        ),
        (
            "ja",
            false,
            "港",
            "港は早朝には静かだった。船は三晩、嵐を待っていた。船頭は、海は誰にも情けをかけないと帳簿に書いた。港は早朝には静かだった。船は三晩、嵐を待っていた。",
        ),
        (
            "zh",
            false,
            "海港",
            "清晨的港口十分安静。船只已经等了三天的风。船长在本子上写道，大海对谁都不留情。清晨的港口十分安静。船只已经等了三天的风。船长在本子上写道，大海对谁都不留情。",
        ),
        (
            "ko",
            false,
            "항구",
            "항구는 이른 아침에 고요했다. 배들은 사흘 동안 바람을 기다렸다. 선장은 바다가 누구에게도 자비롭지 않다고 공책에 적었다.",
        ),
    ];
    // `keep-all` as in printed Korean books: words stay whole at line ends.
    // (A browser's default breaks Korean words anywhere, and which line
    // ends fell inside a word cannot be told afterwards.)
    for (lang, rtl, title, text) in samples {
        let page = format!(
            "<!DOCTYPE html><html lang=\"{lang}\"{dir}><head><meta charset=\"utf-8\"><title>t</title>\
             <style>@page{{size:A5;margin:20mm}}body{{font:11pt/1.5 serif;word-break:keep-all}}p{{margin:0 0 1em}}</style></head>\
             <body><h1>{title}</h1><p>{text}</p><p>{text}</p></body></html>",
            dir = if *rtl { " dir=\"rtl\"" } else { "" },
        );
        let pdf = print(&chrome, &format!("script-{lang}"), &page, false);
        let conv = convert_pdf(pdf, &options()).unwrap();
        let got = texts(&conv.document);
        let want = vec![title.to_string(), text.to_string(), text.to_string()];
        assert_eq!(got, want, "{lang}");
        assert_eq!(conv.document.language, *lang, "{lang}");
        assert!(conv.warnings.is_empty(), "{lang}: {:?}", conv.warnings);
    }
    // Known gap: this browser describes a few everyday characters (day,
    // wind, long, face) by their dictionary-radical twins in a way the PDF
    // library garbles. The book must at least say so.
    let page = "<!DOCTYPE html><html lang=\"ja\"><head><meta charset=\"utf-8\"><title>t</title>\
                <style>body{font:11pt/1.5 serif}</style></head><body>\
                <p>船は三日間、風を待っていた。船長は、海は誰にも情けをかけないと帳面に書いた。船は三日間、風を待っていた。船長は帳面に書いた。</p></body></html>";
    let conv = convert_pdf(
        print(&chrome, "script-ja-radicals", page, false),
        &options(),
    )
    .unwrap();
    let text = texts(&conv.document).join("");
    if !text.contains("三日間、風を") {
        assert!(
            conv.issues.iter().any(|i| i.code == "garbled"),
            "garbled text was not noticed: {text} {:?}",
            conv.issues
        );
    }
}

fn find(hay: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    hay[from..]
        .windows(needle.len())
        .position(|w| w == needle)
        .map(|i| i + from)
}

fn number_at(b: &[u8], at: usize) -> usize {
    let digits: Vec<u8> = b[at..]
        .iter()
        .copied()
        .take_while(u8::is_ascii_digit)
        .collect();
    String::from_utf8(digits).unwrap().parse().unwrap()
}

/// The same PDF with its fonts' character tables and its own character
/// mappings taken out: the letters are still drawn, but nothing says which
/// letters they are. This is how text that "copies as rubbish" comes about.
fn without_character_mappings(pdf: &[u8]) -> Vec<u8> {
    use flate2::{Compression, read::ZlibDecoder, write::ZlibEncoder};
    use std::io::{Read, Write};
    // (number, body between "obj" and "endobj")
    let mut objects: Vec<(usize, Vec<u8>)> = Vec::new();
    let mut at = 0;
    while let Some(i) = find(pdf, b" 0 obj", at) {
        let start = pdf[..i]
            .iter()
            .rposition(|c| !c.is_ascii_digit())
            .map_or(0, |p| p + 1);
        let end = find(pdf, b"endobj", i).unwrap();
        objects.push((number_at(pdf, start), pdf[i + 6..end].to_vec()));
        at = end;
    }
    let mut fonts = Vec::new();
    let mut at = 0;
    while let Some(i) = find(pdf, b"/FontFile2 ", at) {
        fonts.push(number_at(pdf, i + 11));
        at = i + 11;
    }
    assert!(!fonts.is_empty(), "the browser embedded no fonts");
    for (n, body) in &mut objects {
        if fonts.contains(n) {
            let s = find(body, b"stream\n", 0).unwrap();
            let e = find(body, b"\nendstream", s).unwrap();
            let mut font = Vec::new();
            ZlibDecoder::new(&body[s + 7..e])
                .read_to_end(&mut font)
                .unwrap();
            let tables = 12 + 16 * u16::from_be_bytes([font[4], font[5]]) as usize;
            let tag = find(&font[..tables], b"cmap", 0).unwrap();
            font[tag + 3] = b'q';
            let mut z = ZlibEncoder::new(Vec::new(), Compression::default());
            z.write_all(&font).unwrap();
            let z = z.finish().unwrap();
            let len = find(body, b"/Length ", 0).unwrap() + 8;
            let old = body[len..]
                .iter()
                .take_while(|c| c.is_ascii_digit())
                .count();
            let mut new = body[..len].to_vec();
            new.extend(z.len().to_string().bytes());
            new.extend(&body[len + old..s + 7]);
            new.extend(z);
            new.extend(b"\nendstream\n");
            *body = new;
        }
        while let Some(i) = find(body, b"/ToUnicode", 0) {
            body[i + 1] = b'X';
        }
    }
    let t0 = find(pdf, b"trailer", 0).unwrap();
    let t1 = find(pdf, b"startxref", t0).unwrap();
    let mut out = b"%PDF-1.4\n".to_vec();
    objects.sort_by_key(|o| o.0);
    let top = objects.last().unwrap().0 + 1;
    let mut offsets = vec![None; top];
    for (n, body) in &objects {
        offsets[*n] = Some(out.len());
        out.extend(format!("{n} 0 obj").bytes());
        out.extend(body);
        out.extend(b"endobj\n");
    }
    let xref = out.len();
    out.extend(format!("xref\n0 {top}\n0000000000 65535 f \n").bytes());
    for o in &offsets[1..] {
        match o {
            Some(o) => out.extend(format!("{o:010} 00000 n \n").bytes()),
            None => out.extend(b"0000000000 65535 f \n"),
        }
    }
    out.extend(&pdf[t0..t1]);
    out.extend(format!("startxref\n{xref}\n%%EOF\n").bytes());
    out
}

/// Some PDFs show text that their fonts give no meaning to: it can be seen
/// but not copied. Such pages are drawn and read like scans.
#[test]
fn chrome_page_whose_text_cannot_be_decoded_is_read_from_its_picture() {
    let Some(chrome) = chrome() else {
        eprintln!("skipped: no Chrome or Chromium found");
        return;
    };
    let page = include_str!("fixtures/textbook-page.html");
    let pdf = without_character_mappings(&print(&chrome, "unreadable", page, false));

    // Without recognition the text is lost, and the book says so.
    let plain = converter::convert_pdf_with(pdf.clone(), &options(), None).unwrap();
    assert!(plain.issues.iter().any(|i| i.code == "undecodable"));
    assert!(!plain.epub.is_empty());

    converter::ocr::models::set_folder(concat!(env!("CARGO_MANIFEST_DIR"), "/app/models"));
    let Some(dir) = converter::ocr::models::folder() else {
        eprintln!("skipped: the models are not here (scripts/fetch_models.py)");
        return;
    };
    let models = converter::ocr::models::load(&dir).expect("the models load");
    let c = converter::convert_pdf_with(pdf, &options(), Some(&models)).unwrap();
    let got: Vec<String> = c.document.blocks.iter().map(|b| b.text()).collect();
    let got = got.join("\n");
    assert!(got.contains("3.2 Free Fall"), "{got}");
    assert!(
        got.contains("Galileo showed that a heavy ball and a light one reach the ground together.")
    );
    assert!(got.contains("Measured values"));
    assert!(
        !c.issues
            .iter()
            .any(|i| i.severity == converter::quality::Severity::Poor)
    );
    assert!(c.issues.iter().any(|i| i.code == "redrawn"));
    assert!(!c.issues.iter().any(|i| i.code == "recognized"));
    // The formula and the chart come along as pictures, the table as a
    // table.
    let count = |f: fn(&B) -> bool| c.document.blocks.iter().filter(|b| f(b)).count();
    assert_eq!(count(|b| matches!(b, B::Image { .. })), 2);
    assert_eq!(count(|b| matches!(b, B::Table { .. })), 1);
    assert!(got.contains("11.04"), "{got}");
}

/// A chart drawn with lines and curves has no picture in the PDF. It is
/// cut out of the drawn page, with the names of its axes; its caption and
/// the table below it stay text.
#[test]
fn chrome_drawn_chart_becomes_a_picture() {
    let Some(chrome) = chrome() else {
        eprintln!("skipped: no Chrome or Chromium found");
        return;
    };
    let page = include_str!("fixtures/textbook-page.html");
    // Without any text recognition: drawings need none.
    let pdf = print(&chrome, "figure", page, false);
    let c = converter::convert_pdf_with(pdf, &options(), None).unwrap();
    let shape: Vec<String> = c
        .document
        .blocks
        .iter()
        .map(|b| match b {
            B::Image { .. } => "picture".to_string(),
            B::Table { .. } => "table".to_string(),
            _ => b.text(),
        })
        .collect();
    let at = shape
        .iter()
        .position(|s| s == "picture")
        .expect("a picture");
    assert_eq!(shape.iter().filter(|s| *s == "picture").count(), 1);
    assert!(shape[at - 1].ends_with("as the curve in Figure 3.1 shows."));
    assert_eq!(shape[at + 1], "Figure 3.1 Distance fallen against time.");
    assert!(shape.contains(&"table".to_string()));
    // The names of the axes are in the picture, not in the text.
    assert!(!shape.iter().any(|s| s.contains("time in seconds")));
    let picture = &c.document.assets[0];
    assert!(picture.width > 600 && picture.height > 300);
    assert!(!c.issues.iter().any(|i| i.code == "drawings"));
    epubcheck::validate(&c.epub);
}

/// A formula on a line of its own cannot be rebuilt from the letters of
/// the PDF. Where the layout model is at hand, it is cut out of the drawn
/// page, together with its number; without the model it stays text.
#[test]
fn chrome_displayed_formula_becomes_a_picture() {
    let Some(chrome) = chrome() else {
        eprintln!("skipped: no Chrome or Chromium found");
        return;
    };
    converter::ocr::models::set_folder(concat!(env!("CARGO_MANIFEST_DIR"), "/app/models"));
    let Some(dir) = converter::ocr::models::folder().filter(|d| d.join("layout").is_dir()) else {
        eprintln!("skipped: the models are not here (scripts/fetch_models.py)");
        return;
    };
    let models = converter::ocr::models::load(&dir).expect("the models load");
    let page = include_str!("fixtures/textbook-page.html");
    let pdf = print(&chrome, "formula", page, false);
    let c = converter::convert_pdf_with(pdf, &options(), Some(&models)).unwrap();
    let shape: Vec<String> = c
        .document
        .blocks
        .iter()
        .map(|b| match b {
            B::Image { asset } => format!("picture {:?}", c.document.assets[*asset].alt),
            _ => b.text(),
        })
        .collect();
    let at = shape
        .iter()
        .position(|s| s == "picture Some(\"Formula\")")
        .expect("the formula as a picture");
    assert!(shape[at - 1].ends_with("follows from the constant acceleration g:"));
    assert!(shape[at + 1].starts_with("The speed grows in proportion to the time"));
    // Neither the formula nor its number is left in the text.
    assert!(
        !shape
            .iter()
            .any(|s| s.contains("(3.4)") || s.contains('\u{bd}'))
    );
    // A wide strip, black on white.
    let formula = c
        .document
        .assets
        .iter()
        .find(|a| a.alt.as_deref() == Some("Formula"))
        .unwrap();
    assert!(formula.width > 6 * formula.height);
    assert_eq!(formula.mime, "image/png");
    // The page was only looked at, not read: its text is the PDF's own.
    assert!(
        !c.issues
            .iter()
            .any(|i| i.code == "recognized" || i.code == "redrawn")
    );
    epubcheck::validate(&c.epub);
}
