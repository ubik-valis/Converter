//! Demanding books: picture books, reports that are mostly tables, and
//! science textbooks with numbered sections, formulas, figures, tables,
//! footnotes and references.

mod common;
use common::epubcheck::validate;
use common::pdfgen::*;
use common::typeset::*;
use common::*;
use converter::ir::Block as B;
use converter::quality::Quality;
use converter::{Conversion, convert_pdf};

fn d() -> FileOpts {
    FileOpts::default()
}

/// A picture unlike any other: its size and colours follow from `n`.
fn picture(n: usize) -> ImageSpec {
    let (w, h) = (40 + (n as u32 % 7) * 6, 30 + (n as u32 % 5) * 8);
    let data = (0..w * h)
        .flat_map(|i| [(i % 251) as u8, (n * 37 % 256) as u8, (i / w * 3) as u8])
        .collect();
    ImageSpec::Raw {
        w,
        h,
        cs: ColorSpace::Rgb,
        bpc: 8,
        data,
        smask: None,
    }
}

fn convert(blocks: &[Block], st: &PageStyle, opts: FileOpts, images: Vec<ImageSpec>) -> Conversion {
    let (pages, _) = typeset(blocks, st);
    let c = convert_pdf(
        PdfDoc {
            pages,
            images,
            opts,
            ..Default::default()
        }
        .build(),
        &options(),
    )
    .expect("conversion failed");
    validate(&c.epub);
    c
}

fn kinds(c: &Conversion) -> String {
    c.document
        .blocks
        .iter()
        .map(|b| match b {
            B::Heading { .. } => 'H',
            B::Paragraph { .. } => 'p',
            B::List { .. } => 'l',
            B::Code(_) => 'c',
            B::Image { .. } => 'I',
            B::Table { .. } => 'T',
        })
        .collect()
}

// --- pictures -----------------------------------------------------------------

#[test]
fn a_picture_book_keeps_every_picture_in_its_place() {
    // 120 pictures, each followed by its caption, a few to a page.
    let mut rng = Rng(11);
    let mut blocks = vec![Block::Heading(1, "A Field Guide".into())];
    let mut images = Vec::new();
    for n in 0..120 {
        if n % 12 == 0 {
            blocks.push(Block::Heading(2, format!("Plate group {}", n / 12 + 1)));
        }
        let spec = picture(n);
        let ImageSpec::Raw { w, h, .. } = &spec else {
            unreachable!()
        };
        blocks.push(Block::Image {
            img: n,
            w: *w as f32 * 2.5,
            h: *h as f32 * 2.5,
        });
        images.push(spec);
        blocks.push(para(&format!(
            "Plate {}. {}",
            n + 1,
            prose(&mut rng, 1).replace(SHY, "")
        )));
    }
    for opts in [
        d(),
        FileOpts {
            compress: true,
            xref_stream: true,
            ..d()
        },
    ] {
        let c = convert(&blocks, &PageStyle::default(), opts, images.clone());
        assert_matches(&c, &blocks, "picture book");
        assert_eq!(c.quality, Quality::Good, "{:?}", c.issues);
        assert_eq!(c.document.assets.len(), 120);
        // Every picture is followed by its own caption, in the original order.
        let mut seen = 0;
        for (i, b) in c.document.blocks.iter().enumerate() {
            if let B::Image { asset } = b {
                let a = &c.document.assets[*asset];
                let ImageSpec::Raw { w, h, .. } = picture(seen) else {
                    unreachable!()
                };
                assert_eq!(
                    (a.width, a.height),
                    (w, h),
                    "picture {seen} is out of order"
                );
                let caption = c.document.blocks[i + 1].text();
                assert!(
                    caption.starts_with(&format!("Plate {}.", seen + 1)),
                    "picture {seen} lost its caption: {caption}"
                );
                seen += 1;
            }
        }
        assert_eq!(seen, 120);
    }
}

#[test]
fn a_picture_used_again_is_stored_once_and_an_ornament_is_left_out() {
    let mut rng = Rng(12);
    let mut blocks = Vec::new();
    for n in 0..30 {
        blocks.push(Block::Heading(1, format!("Lesson {}", n + 1)));
        blocks.push(para(&prose(&mut rng, 3 + n % 4)));
        // The same small ornament in every lesson.
        blocks.push(Block::Image {
            img: 0,
            w: 60.0,
            h: 40.0,
        });
        blocks.push(para(&prose(&mut rng, 4)));
        // A diagram of its own, except that three lessons share one.
        blocks.push(Block::Image {
            img: if n % 10 == 4 { 5 } else { 1 + n },
            w: 180.0,
            h: 120.0,
        });
        blocks.push(para(&prose(&mut rng, 4)));
        blocks.push(Block::PageBreak);
    }
    let mut images = vec![picture(1000)];
    images.extend((0..30).map(picture));
    let c = convert(&blocks, &PageStyle::default(), d(), images);
    assert_matches(&c, &blocks, "repeated pictures");
    // The ornament on every page is decoration and is dropped; the shared
    // diagram appears three times and is stored once.
    assert_eq!(kinds(&c), "HpIpp".repeat(30).replace("pIpp", "ppIp"));
    assert_eq!(c.document.assets.len(), 28 + 1);
    let shared = c
        .document
        .blocks
        .iter()
        .filter_map(|b| match b {
            B::Image { asset } => Some(*asset),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(shared[4], shared[14]);
    assert_eq!(shared[4], shared[24]);
}

#[test]
fn pictures_side_by_side_in_two_columns_stay_with_their_text() {
    let mut rng = Rng(13);
    let mut blocks = vec![Block::Title("Catalogue of Instruments".into())];
    let mut images = Vec::new();
    for n in 0..16 {
        blocks.push(Block::Heading(2, format!("Instrument {}", n + 1)));
        blocks.push(Block::Image {
            img: n,
            w: 150.0,
            h: 80.0 + (n % 3) as f32 * 20.0,
        });
        images.push(picture(n));
        blocks.push(para(&prose(&mut rng, 3)));
    }
    let st = PageStyle {
        columns: 2,
        ..Default::default()
    };
    let c = convert(&blocks, &st, d(), images);
    assert_matches(&c, &blocks, "two-column catalogue");
    assert_eq!(kinds(&c), format!("H{}", "HIp".repeat(16)));
}

// --- tables -------------------------------------------------------------------

fn data_table(n: usize, cols: usize, rows: usize) -> Vec<Vec<String>> {
    let names = ["Sample", "Mass", "Volume", "Density", "Error", "Note"];
    let mut out = vec![
        names[..cols]
            .iter()
            .map(|s| s.to_string())
            .collect::<Vec<_>>(),
    ];
    for r in 0..rows {
        out.push(
            (0..cols)
                .map(|c| match c {
                    0 => format!("S{n}-{}", r + 1),
                    5 => ["ok", "repeat", "outlier"][(n + r) % 3].to_string(),
                    _ => format!("{}.{}", (n * 7 + r * 13 + c * 5) % 90 + 10, (r + c) % 10),
                })
                .collect(),
        );
    }
    out
}

#[test]
fn a_report_that_is_mostly_tables() {
    let mut rng = Rng(21);
    for lines in [TableLines::Grid, TableLines::Horizontal, TableLines::None] {
        let mut blocks = vec![Block::Heading(1, "Laboratory Results".into())];
        let mut want = Vec::new();
        for n in 0..24 {
            // Two columns of text without any lines are not taken for a
            // table: they are more often just two columns of text.
            let cols = if lines == TableLines::None {
                3 + n % 4
            } else {
                2 + n % 5
            };
            let rows = 3 + (n * 5) % 14;
            let cells = data_table(n, cols, rows);
            blocks.push(Block::Heading(2, format!("Series {}", n + 1)));
            blocks.push(para(&prose(&mut rng, 2)));
            blocks.push(Block::Table(
                cells.clone(),
                vec![440.0 / cols as f32; cols],
                lines,
                true,
            ));
            blocks.push(para(&prose(&mut rng, 2)));
            // One series to a page; tables that run over the page are
            // tested on their own below.
            blocks.push(Block::PageBreak);
            want.push(cells);
        }
        let c = convert(&blocks, &PageStyle::default(), d(), vec![]);
        let got: Vec<Vec<Vec<String>>> = c
            .document
            .blocks
            .iter()
            .filter_map(|b| match b {
                B::Table { rows, .. } => Some(
                    rows.iter()
                        .map(|r| {
                            r.iter()
                                .map(|c| c.iter().map(|i| i.text.as_str()).collect())
                                .collect()
                        })
                        .collect(),
                ),
                _ => None,
            })
            .collect();
        assert_eq!(
            got.len(),
            want.len(),
            "{lines:?}: tables found: {}",
            kinds(&c)
        );
        for (n, (g, w)) in got.iter().zip(&want).enumerate() {
            assert_eq!(g, w, "{lines:?}: table {}", n + 1);
        }
        assert_matches(&c, &blocks, "report");
        assert_eq!(c.quality, Quality::Good, "{lines:?}: {:?}", c.issues);
    }
}

// --- science textbooks ----------------------------------------------------------

/// One chapter of a physics textbook.
fn chapter(rng: &mut Rng, n: usize) -> Vec<Block> {
    let p = |rng: &mut Rng, k| para(&prose(rng, k));
    vec![
        Block::Heading(1, format!("{n} Motion in One Dimension")),
        p(rng, 4),
        Block::Heading(2, format!("{n}.1 Velocity and Acceleration")),
        Block::Para(vec![
            r("The kinetic energy of a body grows with the square of its speed, E = mv"),
            sup("2"),
            r("/2, while its momentum grows only in proportion. "),
            r(&prose(rng, 2)),
        ]),
        Block::Centered(format!("v = v\u{2080} + at ({n}.1)"), 11.0, Style::Italic),
        p(rng, 3),
        Block::Centered(
            format!("s = v\u{2080}t + \u{bd}at\u{b2} ({n}.2)"),
            11.0,
            Style::Italic,
        ),
        p(rng, 2),
        Block::Image {
            img: n - 1,
            w: 220.0,
            h: 130.0,
        },
        para(&format!(
            "Figure {n}.1: Position of a falling body against time."
        )),
        p(rng, 3),
        Block::PageBreak,
        Block::Heading(2, format!("{n}.2 Free Fall")),
        p(rng, 3),
        para(&format!("Table {n}.1: Time to fall from a given height.")),
        table(
            &[
                &["Height (m)", "Time (s)", "Final speed (m/s)"],
                &["1", "0.45", "4.4"],
                &["5", "1.01", "9.9"],
                &["20", "2.02", "19.8"],
                &["80", "4.04", "39.6"],
            ],
            &[140.0, 140.0, 140.0],
            TableLines::Horizontal,
            true,
        ),
        p(rng, 3),
        Block::Heading(3, "Worked example".into()),
        Block::Numbered(
            1,
            vec![r(
                "Write down what is known: the height and the starting speed.",
            )],
        ),
        Block::Numbered(2, vec![r("Choose the equation that contains the unknown.")]),
        Block::Numbered(3, vec![r("Solve for the unknown and check the units.")]),
        p(rng, 2),
        Block::Heading(2, format!("{n}.3 Exercises")),
        Block::Bullet(vec![r(
            "A stone is dropped from a bridge 45 m high. How long does it fall?",
        )]),
        Block::Bullet(vec![r(
            "A car brakes from 30 m/s to rest in 6 s. How far does it travel?",
        )]),
        Block::PageBreak,
    ]
}

fn textbook() -> (Vec<Block>, Vec<ImageSpec>) {
    let mut rng = Rng(31);
    let mut blocks = Vec::new();
    for n in 1..=4 {
        blocks.extend(chapter(&mut rng, n));
    }
    blocks.push(Block::Heading(1, "References".into()));
    for (n, t) in [
        "Galilei, G. Dialogues Concerning Two New Sciences. Leiden, 1638.",
        "Newton, I. Philosophiae Naturalis Principia Mathematica. London, 1687.",
        "Mach, E. The Science of Mechanics. Chicago, 1893.",
    ]
    .iter()
    .enumerate()
    {
        blocks.push(para(&format!("[{}] {t}", n + 1)));
    }
    (blocks, (0..4).map(picture).collect())
}

fn check_textbook(c: &Conversion, blocks: &[Block], what: &str) {
    assert_matches(c, blocks, what);
    // Contents: four chapters and the references, each chapter with its
    // three sections.
    let toc = &c.document.toc;
    let titles: Vec<&str> = toc.iter().map(|t| t.title.as_str()).collect();
    assert_eq!(
        titles,
        vec![
            "1 Motion in One Dimension",
            "2 Motion in One Dimension",
            "3 Motion in One Dimension",
            "4 Motion in One Dimension",
            "References"
        ],
        "{what}"
    );
    for (n, ch) in toc[..4].iter().enumerate() {
        let sections: Vec<&str> = ch.children.iter().map(|t| t.title.as_str()).collect();
        assert_eq!(sections.len(), 3, "{what}: chapter {} {sections:?}", n + 1);
        assert!(sections[1].ends_with("Free Fall"), "{what}");
    }
    let k = kinds(c);
    assert_eq!(k.matches('I').count(), 4, "{what}: {k}");
    assert_eq!(k.matches('T').count(), 4, "{what}: {k}");
    assert_eq!(k.matches('l').count(), 8, "{what}: {k}");
    // A figure is followed by its caption, a table preceded by its own.
    for (i, b) in c.document.blocks.iter().enumerate() {
        match b {
            B::Image { .. } => assert!(c.document.blocks[i + 1].text().starts_with("Figure ")),
            B::Table { header, .. } => {
                assert!(*header, "{what}: table without heading row");
                assert!(c.document.blocks[i - 1].text().starts_with("Table "));
            }
            _ => {}
        }
    }
    // The exponent stays an exponent.
    let page = validate(&c.epub).spine_xhtml();
    assert!(page.contains("E = mv<sup>2</sup>/2"), "{what}");
    // Formulas are not reconstructed, and the book says so; nothing else
    // is wrong with it.
    let codes: Vec<&str> = c.issues.iter().map(|i| i.code).collect();
    assert!(
        codes.iter().all(|c| *c == "formulas"),
        "{what}: {:?}",
        c.issues
    );
}

#[test]
fn a_science_textbook_in_one_column() {
    let (blocks, images) = textbook();
    for opts in [
        FileOpts {
            font_kind: FontKind::Type0,
            ..d()
        },
        FileOpts {
            font_kind: FontKind::Type0,
            compress: true,
            flip_ctm: true,
            ..d()
        },
    ] {
        let c = convert(&blocks, &PageStyle::default(), opts, images.clone());
        check_textbook(&c, &blocks, "one column");
    }
}

#[test]
fn a_science_textbook_with_running_heads_and_page_numbers() {
    let (blocks, images) = textbook();
    let st = PageStyle {
        header: Some("Elements of Mechanics".into()),
        footer: Some("{n}".into()),
        para_indent: 14.0,
        para_gap: 0.0,
        ..Default::default()
    };
    let c = convert(
        &blocks,
        &st,
        FileOpts {
            font_kind: FontKind::Type0,
            ..d()
        },
        images,
    );
    check_textbook(&c, &blocks, "running heads");
}

#[test]
fn a_formula_heavy_page_is_flagged() {
    let mut rng = Rng(33);
    let mut blocks = vec![Block::Heading(1, "Field Equations".into())];
    for n in 0..10 {
        blocks.push(para(&prose(&mut rng, 2)));
        blocks.push(Block::Centered(
            format!("\u{2207} \u{22c5} E = \u{3c1}/\u{3b5}\u{2080}, \u{222e} B \u{22c5} dl = \u{3bc}\u{2080}I + \u{2202}\u{3a6}/\u{2202}t, \u{2211} F\u{1d62} \u{2260} 0 ({})", n + 1),
            11.0,
            Style::Regular,
        ));
    }
    let c = convert(
        &blocks,
        &PageStyle::default(),
        FileOpts {
            font_kind: FontKind::Type0,
            ..d()
        },
        vec![],
    );
    assert_matches(&c, &blocks, "formulas");
    assert_eq!(c.quality, Quality::Check);
    assert!(
        c.issues.iter().any(|i| i.code == "formulas"),
        "{:?}",
        c.issues
    );
}

/// A table of 15 rows after `filler` lines of text, so that the page ends
/// somewhere inside it.
fn broken_table(filler: usize, lines: TableLines) -> (Vec<Block>, Conversion) {
    let mut blocks = vec![Block::Heading(1, "Laboratory Results".into())];
    for k in 0..filler {
        blocks.push(para(&format!("Line number {k} of the filler text.")));
    }
    blocks.push(Block::Table(
        data_table(8, 5, 15),
        vec![88.0; 5],
        lines,
        true,
    ));
    blocks.push(para("The closing paragraph after the table."));
    let c = convert(&blocks, &PageStyle::default(), d(), vec![]);
    (blocks, c)
}

#[test]
fn a_table_that_runs_over_the_page_is_one_table() {
    for lines in [TableLines::Grid, TableLines::Horizontal, TableLines::None] {
        // The page ends after the 4th to the 12th row.
        for filler in 31..=39 {
            let (blocks, c) = broken_table(filler, lines);
            assert_matches(&c, &blocks, &format!("{lines:?}, {filler} lines before"));
        }
    }
}

#[test]
fn a_table_broken_near_its_end_loses_no_text() {
    // Known gap: one or two rows left alone on a page are too little to
    // recognise as a table and become plain lines. Nothing may go missing.
    for lines in [TableLines::Grid, TableLines::Horizontal, TableLines::None] {
        for filler in 20..=60 {
            let (_, c) = broken_table(filler, lines);
            let all = texts(&c.document).join("\n");
            for row in data_table(8, 5, 15) {
                for cell in row {
                    assert!(
                        all.contains(&cell),
                        "{lines:?}, {filler} lines before: {cell} is missing"
                    );
                }
            }
        }
    }
}
