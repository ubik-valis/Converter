//! Scanned pages: pictures of text are read by text recognition and then
//! converted like any other page.

mod common;
use common::epubcheck::validate;
use common::pdfgen::*;
use common::*;
use converter::ir::Block as B;
use converter::ocr::{self, Line, Recognizer, Word};
use converter::quality::Quality;
use converter::{Options, convert_pdf, convert_pdf_with};

/// A PDF whose pages are nothing but one grey picture each.
fn scan_pdf(pictures: Vec<(u32, u32, Vec<u8>)>) -> Vec<u8> {
    let pages = (0..pictures.len())
        .map(|n| Page {
            w: 595.0,
            h: 842.0,
            items: vec![Item::Image {
                x: 0.0,
                y: 0.0,
                w: 595.0,
                h: 842.0,
                img: n,
            }],
        })
        .collect();
    let images = pictures
        .into_iter()
        .map(|(w, h, data)| ImageSpec::Raw {
            w,
            h,
            cs: ColorSpace::Gray,
            bpc: 8,
            data,
            smask: None,
        })
        .collect();
    PdfDoc {
        pages,
        images,
        ..Default::default()
    }
    .build()
}

fn blank() -> (u32, u32, Vec<u8>) {
    (40, 56, vec![235; 40 * 56])
}

/// Stands in for real recognition: reports a fixed page of lines.
struct Typed(Vec<(f32, f32, &'static str)>);

impl Recognizer for Typed {
    fn recognize(&self, _image: &[u8]) -> Result<Vec<Line>, String> {
        Ok(self
            .0
            .iter()
            .map(|(top, height, text)| {
                // Words laid out left to right at 1.1 % of the width per letter.
                let mut x = 0.12;
                let words = text
                    .split(' ')
                    .map(|w| {
                        let width = w.chars().count() as f32 * 0.011 * height / 0.014;
                        let word = Word {
                            text: w.to_string(),
                            x0: x,
                            x1: x + width,
                        };
                        x += width + 0.006;
                        word
                    })
                    .collect();
                // A line without descenders has a shorter box.
                let hangs = text.chars().any(|c| "gjpqy,;".contains(c));
                Line {
                    top: *top,
                    bottom: top + if hangs { *height } else { height * 0.82 },
                    words,
                }
            })
            .collect())
    }
}

fn typed_page() -> Typed {
    Typed(vec![
        (0.100, 0.030, "The Lighthouse Keeper"),
        (
            0.160,
            0.014,
            "Nobody in the village remembered who had built the lighthouse. It",
        ),
        (
            0.180,
            0.014,
            "stood on the last rock before the open sea, and every evening its",
        ),
        (0.200, 0.014, "lamp was lit by a man who rarely spoke."),
        (
            0.235,
            0.014,
            "The fishermen said he counted the waves. The children said he was",
        ),
        (
            0.255,
            0.014,
            "waiting for a ship that had sailed forty years ago and had never",
        ),
        (0.275, 0.014, "returned to the harbour."),
    ])
}

#[test]
fn a_scanned_page_becomes_text() {
    let pdf = scan_pdf(vec![blank(), blank()]);
    let c = convert_pdf_with(pdf, &options(), Some(&typed_page())).unwrap();
    assert_eq!(
        texts(&c.document),
        vec![
            "The Lighthouse Keeper",
            "Nobody in the village remembered who had built the lighthouse. It stood on the last rock before the open sea, and every evening its lamp was lit by a man who rarely spoke.",
            "The fishermen said he counted the waves. The children said he was waiting for a ship that had sailed forty years ago and had never returned to the harbour.",
            "The Lighthouse Keeper",
            "Nobody in the village remembered who had built the lighthouse. It stood on the last rock before the open sea, and every evening its lamp was lit by a man who rarely spoke.",
            "The fishermen said he counted the waves. The children said he was waiting for a ship that had sailed forty years ago and had never returned to the harbour.",
        ]
    );
    assert!(matches!(c.document.blocks[0], B::Heading { .. }));
    // The page pictures are gone, and the book says how its text came about.
    assert!(c.document.assets.is_empty());
    let codes: Vec<&str> = c.issues.iter().map(|i| i.code).collect();
    assert_eq!(codes, vec!["recognized"]);
    assert!(c.warnings[0].starts_with("2 scanned pages were read by automatic text recognition"));
    assert_eq!(c.quality, Quality::Check);
    validate(&c.epub);
}

#[test]
fn without_recognition_a_scan_stays_pictures() {
    let pdf = scan_pdf(vec![blank(), blank(), blank()]);
    let c = convert_pdf_with(pdf, &options(), None).unwrap();
    assert_eq!(c.issues[0].code, "scan");
    assert_eq!(c.quality, Quality::Poor);
    assert_eq!(c.document.assets.len(), 1);

    // Switched off by the caller: the same.
    let pdf = scan_pdf(vec![blank(), blank(), blank()]);
    let off = Options {
        no_text_recognition: true,
        ..options()
    };
    let c = convert_pdf(pdf, &off).unwrap();
    assert_eq!(c.issues[0].code, "scan");
}

#[test]
fn a_photograph_with_a_few_words_in_it_stays_a_picture() {
    let pdf = scan_pdf(vec![blank(), blank(), blank()]);
    let sign = Typed(vec![(0.4, 0.03, "No entry")]);
    let c = convert_pdf_with(pdf, &options(), Some(&sign)).unwrap();
    assert_eq!(c.document.assets.len(), 1);
    assert!(c.issues.iter().all(|i| i.code != "recognized"));
}

#[test]
fn pages_that_already_have_text_are_not_read_again() {
    struct Never;
    impl Recognizer for Never {
        fn recognize(&self, _: &[u8]) -> Result<Vec<Line>, String> {
            panic!("recognition must not run on a page with text");
        }
    }
    let blocks = common::typeset::article(3, 2, 3);
    let (pages, _) = common::typeset::typeset(&blocks, &Default::default());
    let pdf = PdfDoc {
        pages,
        ..Default::default()
    }
    .build();
    let c = convert_pdf_with(pdf, &options(), Some(&Never)).unwrap();
    assert_matches(&c, &blocks, "text PDF");
}

/// How alike two texts are, by shared words (0 to 1).
fn alike(a: &str, b: &str) -> f32 {
    let words = |s: &str| -> Vec<String> {
        s.split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
            .map(|w| w.to_lowercase())
            .collect()
    };
    let (a, b) = (words(a), words(b));
    let hit = a.iter().filter(|w| b.contains(w)).count();
    hit as f32 / a.len().max(b.len()).max(1) as f32
}

/// The real thing, where this system has text recognition: a picture of a
/// printed page (tests/fixtures/scanned-page.png) must come back as its
/// heading and three paragraphs.
#[test]
fn the_system_reads_a_real_page() {
    let Some(rec) = ocr::system() else {
        eprintln!("skipped: this system has no built-in text recognition");
        return;
    };
    let png = image::load_from_memory(include_bytes!("fixtures/scanned-page.png"))
        .unwrap()
        .to_luma8();
    let (w, h) = png.dimensions();
    let pdf = scan_pdf(vec![(w, h, png.into_raw())]);
    let c = convert_pdf_with(pdf, &options(), Some(rec.as_ref())).unwrap();
    let got = texts(&c.document);
    if c.issues.iter().any(|i| i.code == "scan") {
        // Build servers without a graphics session cannot run it.
        eprintln!("skipped: text recognition returned nothing here");
        return;
    }
    let want = [
        "The Lighthouse Keeper",
        "Nobody in the village remembered who had built the lighthouse. It stood on the last rock before the open sea, and every evening its lamp was lit by a man who rarely spoke to anyone.",
        "The fishermen said he counted the waves. The children said he was waiting for a ship that had sailed forty years ago and never returned.",
        "In the winter of 1902 a storm tore the roof from the keeper's house. He moved his bed into the tower and went on lighting the lamp, as he had done every night before.",
    ];
    assert_eq!(got.len(), want.len(), "{got:#?}");
    for (g, w) in got.iter().zip(want) {
        assert!(alike(g, w) >= 0.95, "\n  want {w}\n  got  {g}");
    }
    assert!(
        matches!(c.document.blocks[0], B::Heading { .. }),
        "{got:#?}"
    );
    assert_eq!(c.document.language, "en");
    assert!(c.document.assets.is_empty());
}
