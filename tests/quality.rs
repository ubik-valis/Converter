//! Problem detection: a converted book is judged good, worth checking or
//! poor, and every doubt comes with a plain reason.

mod common;
use common::pdfgen::*;
use common::typeset::*;
use common::*;
use converter::ir::{Block as B, Document, Inline};
use converter::quality::{self, Facts, Quality};
use converter::{Conversion, convert_pdf};

fn d() -> FileOpts {
    FileOpts::default()
}

/// Pages of hand-placed lines: 11 pt, `leading` apart, 40 to a page.
fn pages_of(lines: &[String], leading: f32) -> Vec<Page> {
    lines
        .chunks(40)
        .map(|chunk| Page {
            w: 595.0,
            h: 842.0,
            items: chunk
                .iter()
                .enumerate()
                .map(|(i, l)| {
                    Item::Line(LineItem {
                        x: 72.0,
                        y: 770.0 - i as f32 * leading,
                        size: 11.0,
                        word_space: 0.0,
                        segs: vec![Seg::new(Style::Regular, l.clone())],
                    })
                })
                .collect(),
        })
        .collect()
}

fn convert(pages: Vec<Page>, opts: FileOpts) -> Conversion {
    let pdf = PdfDoc {
        pages,
        opts,
        ..Default::default()
    }
    .build();
    convert_pdf(pdf, &options()).unwrap()
}

fn codes(c: &Conversion) -> Vec<&'static str> {
    c.issues.iter().map(|i| i.code).collect()
}

fn sentences(n: usize, seed: u64) -> Vec<String> {
    let text = prose(&mut Rng(seed), n).replace(SHY, "");
    text.split_inclusive(". ")
        .map(|s| s.trim().to_string())
        .collect()
}

#[test]
fn a_clean_book_is_good() {
    let blocks = article(5, 6, 6);
    let c = run(&blocks, &PageStyle::default(), d());
    assert_eq!(c.quality, Quality::Good, "{:?}", c.issues);
    assert!(c.warnings.is_empty());
}

#[test]
fn words_that_run_together_are_noticed() {
    let lines: Vec<String> = sentences(60, 1)
        .iter()
        .map(|s| s.replace(' ', ""))
        .collect();
    let c = convert(pages_of(&lines, 14.0), d());
    assert!(codes(&c).contains(&"spaces"), "{:?}", c.issues);
    assert_eq!(c.quality, Quality::Check);
}

#[test]
fn words_broken_into_letters_are_noticed() {
    let lines: Vec<String> = sentences(40, 2)
        .iter()
        .map(|s| {
            s.chars()
                .filter(|c| *c != ' ')
                .take(38)
                .map(|c| c.to_string())
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect();
    let c = convert(pages_of(&lines, 14.0), d());
    assert!(codes(&c).contains(&"spaced-letters"), "{:?}", c.issues);
}

#[test]
fn text_drawn_twice_for_boldness_is_noticed() {
    let lines: Vec<String> = sentences(40, 3)
        .iter()
        .map(|s| {
            let doubled: String = s
                .chars()
                .take(40)
                .flat_map(|c| if c == ' ' { vec![c] } else { vec![c, c] })
                .collect();
            doubled
        })
        .collect();
    let c = convert(pages_of(&lines, 14.0), d());
    assert!(codes(&c).contains(&"doubled"), "{:?}", c.issues);
}

#[test]
fn lines_that_never_became_paragraphs_are_noticed() {
    // Every line stands alone and stops in the middle of a sentence.
    let text = prose(&mut Rng(4), 80).replace(SHY, "");
    let words: Vec<&str> = text.split(' ').collect();
    let lines: Vec<String> = words.chunks(9).map(|w| w.join(" ")).collect();
    assert!(lines.len() >= 60);
    let c = convert(pages_of(&lines, 34.0), d());
    assert!(codes(&c).contains(&"paragraphs"), "{:?}", c.issues);

    // A book of short, finished lines (dialogue, verse) is left alone.
    let lines = sentences(80, 5);
    let c = convert(pages_of(&lines, 34.0), d());
    assert!(!codes(&c).contains(&"paragraphs"), "{:?}", c.issues);
}

#[test]
fn a_long_book_without_headings_is_pointed_out() {
    let mut rng = Rng(6);
    let blocks: Vec<Block> = (0..160).map(|_| para(&prose(&mut rng, 5))).collect();
    let c = run(&blocks, &PageStyle::default(), d());
    assert_eq!(codes(&c), vec!["no-headings"], "{:?}", c.issues);
    assert_eq!(c.quality, Quality::Check);

    // A short handout without headings is nothing unusual.
    let c = run(&blocks[..6], &PageStyle::default(), d());
    assert_eq!(c.quality, Quality::Good, "{:?}", c.issues);
}

#[test]
fn formulas_are_pointed_out() {
    let mut blocks = article(7, 2, 3);
    for n in 0..12 {
        blocks.push(para(&format!(
            "For every n \u{2208} \u{2115} we have \u{2211} a\u{2099} \u{2264} \u{222b} f(x) dx \u{2260} {n}, hence \u{2202}u/\u{2202}t \u{2248} \u{2207}u."
        )));
    }
    let c = run(
        &blocks,
        &PageStyle::default(),
        FileOpts {
            font_kind: FontKind::Type0,
            ..d()
        },
    );
    assert_eq!(codes(&c), vec!["formulas"], "{:?}", c.issues);

    // An occasional symbol in ordinary prose is not a formula.
    let mut blocks = article(7, 2, 6);
    blocks.push(para("The result was \u{2248} 40 % higher, at \u{b1} 2 %."));
    let c = run(
        &blocks,
        &PageStyle::default(),
        FileOpts {
            font_kind: FontKind::Type0,
            ..d()
        },
    );
    assert_eq!(c.quality, Quality::Good, "{:?}", c.issues);
}

#[test]
fn pages_with_drawings_are_named() {
    let (mut pages, _) = typeset(&article(8, 6, 6), &PageStyle::default());
    assert!(pages.len() >= 3);
    // A bar chart of sorts on the second and third page.
    for page in &mut pages[1..3] {
        for k in 0..60 {
            let x = 80.0 + (k % 20) as f32 * 20.0;
            let h = 10.0 + ((k * 37) % 50) as f32;
            page.items
                .push(Item::Raw(format!("0.4 0.6 0.8 rg {x} 100 12 {h} re f")));
        }
    }
    let c = convert(pages, d());
    let issue = c
        .issues
        .iter()
        .find(|i| i.code == "drawings")
        .expect("no drawings issue");
    assert_eq!(
        issue.message,
        "Pages 2 and 3 contain drawings (charts or diagrams) that are not carried over."
    );
    assert_eq!(c.quality, Quality::Check);
}

#[test]
fn a_scan_is_poor() {
    let gray: Vec<u8> = (0..120 * 160).map(|i| (i * 7 % 256) as u8).collect();
    let pages = (0..3)
        .map(|_| Page {
            w: 595.0,
            h: 842.0,
            items: vec![Item::Image {
                x: 0.0,
                y: 0.0,
                w: 595.0,
                h: 842.0,
                img: 0,
            }],
        })
        .collect();
    let pdf = PdfDoc {
        pages,
        images: vec![ImageSpec::Raw {
            w: 120,
            h: 160,
            cs: ColorSpace::Gray,
            bpc: 8,
            data: gray,
            smask: None,
        }],
        ..Default::default()
    }
    .build();
    let c = convert_pdf(pdf, &options()).unwrap();
    assert_eq!(codes(&c), vec!["scan"]);
    assert_eq!(c.quality, Quality::Poor);
}

#[test]
fn lost_text_is_measured() {
    let text = prose(&mut Rng(9), 30).replace(SHY, "");
    let doc = Document {
        title: "T".into(),
        blocks: vec![
            B::Heading {
                level: 1,
                inlines: vec![Inline::plain("Chapter")],
                id: "b1".into(),
            },
            B::Paragraph {
                inlines: vec![Inline::plain(text.clone())],
                centered: false,
                id: None,
            },
        ],
        ..Default::default()
    };
    let letters = text.chars().filter(|c| c.is_alphanumeric()).count() + 7;
    let facts = |source_letters| Facts {
        pages: 3,
        source_letters,
        drawing_pages: vec![],
    };
    assert!(quality::assess(&doc, &facts(letters)).is_empty());
    // A tenth lost to rounding and hyphens is not worth a remark.
    assert!(quality::assess(&doc, &facts(letters * 11 / 10)).is_empty());
    let some = quality::assess(&doc, &facts(letters * 10 / 7));
    assert_eq!(some[0].code, "missing-text");
    assert!(some[0].message.contains("30 %"), "{}", some[0].message);
    assert_eq!(quality::quality(&some), Quality::Check);
    let most = quality::assess(&doc, &facts(letters * 3));
    assert_eq!(quality::quality(&most), Quality::Poor);
}
