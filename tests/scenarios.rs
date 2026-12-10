//! One test per document feature or awkward situation.

mod common;
use common::pdfgen::*;
use common::typeset::*;
use common::*;
use converter::ir::Block as B;
use converter::{Options, convert_pdf};

fn d() -> FileOpts {
    FileOpts::default()
}
fn style() -> PageStyle {
    PageStyle::default()
}
fn filler(seed: u64) -> Block {
    para(&prose(&mut Rng(seed), 4))
}
fn jpeg(w: u32, h: u32, seed: u8) -> Vec<u8> {
    let img = image::RgbImage::from_fn(w, h, |x, y| {
        image::Rgb([(x * 255 / w) as u8, (y * 255 / h) as u8, seed])
    });
    let mut out = Vec::new();
    image::DynamicImage::ImageRgb8(img)
        .write_to(
            &mut std::io::Cursor::new(&mut out),
            image::ImageFormat::Jpeg,
        )
        .unwrap();
    out
}
fn rgb(w: u32, h: u32, seed: u8) -> ImageSpec {
    let data = (0..w * h)
        .flat_map(|i| [(i % 251) as u8, seed, (i / w) as u8])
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
fn convert(doc: PdfDoc) -> converter::Conversion {
    let c = convert_pdf(doc.build(), &options()).expect("conversion failed");
    epubcheck::validate(&c.epub);
    c
}
fn convert_blocks(
    blocks: &[Block],
    st: &PageStyle,
    opts: FileOpts,
    images: Vec<ImageSpec>,
) -> converter::Conversion {
    let (pages, _) = typeset(blocks, st);
    convert(PdfDoc {
        pages,
        images,
        opts,
        ..Default::default()
    })
}
/// A page of hand-placed lines, 11pt on 14pt leading, from the top margin.
fn lines_page(lines: &[&str]) -> Page {
    let mut page = Page {
        w: 595.0,
        h: 842.0,
        items: vec![],
    };
    for (i, l) in lines.iter().enumerate() {
        page.items.push(Item::Line(LineItem {
            x: 72.0,
            y: 760.0 - 14.0 * i as f32,
            size: 11.0,
            word_space: 0.0,
            segs: vec![Seg::new(Style::Regular, *l)],
        }));
    }
    page
}

// --- inline formatting --------------------------------------------------------

#[test]
fn bold_italic_and_code_survive_inside_a_paragraph() {
    let blocks = vec![Block::Para(vec![
        r("Plain text with "),
        b("bold words"),
        r(" and "),
        i("italic words"),
        r(" and "),
        m("inline_code()"),
        r(" inside one paragraph that is long enough to wrap onto a second line of the page."),
    ])];
    for mode in [TextMode::Line, TextMode::PerWord, TextMode::Kerned] {
        let c = convert_blocks(
            &blocks,
            &style(),
            FileOpts {
                text_mode: mode,
                ..d()
            },
            vec![],
        );
        assert_matches(&c, &blocks, "inline styles");
        let B::Paragraph { inlines, .. } = &c.document.blocks[0] else {
            panic!("not a paragraph")
        };
        let find = |t: &str| {
            inlines
                .iter()
                .find(|x| x.text.trim() == t)
                .unwrap_or_else(|| panic!("run {t:?} missing in {inlines:?}"))
        };
        assert!(find("bold words").bold && !find("bold words").italic);
        assert!(find("italic words").italic && !find("italic words").bold);
        assert!(find("inline_code()").mono);
        assert!(
            inlines
                .iter()
                .filter(|x| !x.bold && !x.italic && !x.mono)
                .count()
                >= 3
        );
        let xhtml = epubcheck::validate(&c.epub).spine_xhtml();
        assert!(
            xhtml.contains("<b>bold words")
                && xhtml.contains("<i>italic words")
                && xhtml.contains("<code>inline_code()")
        );
    }
}

#[test]
fn footnote_markers_become_superscripts() {
    let blocks = vec![Block::Para(vec![
        r("A bold claim"),
        sup("1"),
        r(" that certainly needs a source, written in 2026 with 3 nets."),
    ])];
    // Raised with the text-rise operator, and raised by explicit positioning.
    for mode in [TextMode::Line, TextMode::PerWord, TextMode::PerChar] {
        let c = convert_blocks(
            &blocks,
            &style(),
            FileOpts {
                text_mode: mode,
                ..d()
            },
            vec![],
        );
        assert_matches(&c, &blocks, "superscript");
        let B::Paragraph { inlines, .. } = &c.document.blocks[0] else {
            panic!()
        };
        let sups: Vec<&str> = inlines
            .iter()
            .filter(|x| x.sup)
            .map(|x| x.text.as_str())
            .collect();
        assert_eq!(sups, vec!["1"], "{mode:?}: {inlines:?}");
        assert!(
            epubcheck::validate(&c.epub)
                .spine_xhtml()
                .contains("claim<sup>1</sup> that")
        );
    }
}

#[test]
fn xml_special_characters_are_escaped() {
    let text = "Is 3 < 5 & 7 > 2? \"Quoted\" & 'single' <tag> &amp; done.";
    let blocks = vec![Block::Heading(1, "Q & A <draft>".into()), para(text)];
    let c = convert_blocks(&blocks, &style(), d(), vec![]);
    assert_matches(&c, &blocks, "special characters");
    let x = epubcheck::validate(&c.epub).spine_xhtml();
    assert!(x.contains("3 &lt; 5 &amp; 7 &gt; 2") && x.contains("&lt;tag&gt; &amp;amp; done."));
}

// --- block structure ----------------------------------------------------------

#[test]
fn heading_levels_follow_font_size_and_build_a_nested_contents_list() {
    let blocks = vec![
        Block::Heading(1, "Part One".into()),
        filler(1),
        Block::Heading(2, "A Section".into()),
        filler(2),
        Block::Heading(3, "A Detail".into()),
        filler(3),
        Block::Heading(2, "Another Section".into()),
        filler(4),
        Block::Heading(1, "Part Two".into()),
        filler(5),
    ];
    let c = convert_blocks(&blocks, &style(), d(), vec![]);
    assert_matches(&c, &blocks, "headings");
    let levels: Vec<u8> = c
        .document
        .blocks
        .iter()
        .filter_map(|b| {
            if let B::Heading { level, .. } = b {
                Some(*level)
            } else {
                None
            }
        })
        .collect();
    assert_eq!(levels, vec![1, 2, 3, 2, 1]);
    let toc = &c.document.toc;
    assert_eq!(
        toc.iter().map(|t| t.title.as_str()).collect::<Vec<_>>(),
        vec!["Part One", "Part Two"]
    );
    assert_eq!(
        toc[0]
            .children
            .iter()
            .map(|t| t.title.as_str())
            .collect::<Vec<_>>(),
        vec!["A Section", "Another Section"]
    );
    assert_eq!(toc[0].children[0].children[0].title, "A Detail");
    // One file per top-level heading.
    let e = epubcheck::validate(&c.epub);
    assert_eq!(
        e.order
            .iter()
            .filter(|n| n.starts_with("OEBPS/c") && n.ends_with(".xhtml"))
            .count(),
        2
    );
    assert!(e.text("OEBPS/nav.xhtml").contains("c002.xhtml#"));
}

#[test]
fn bookmarks_drive_the_contents_list() {
    let blocks = article(3, 5, 4);
    let c = run_with_outline(&blocks, &style(), d());
    epubcheck::validate(&c.epub);
    let titles: Vec<&str> = c.document.toc.iter().map(|t| t.title.as_str()).collect();
    assert_eq!(
        titles,
        vec![
            "The Harbour",
            "Letters and Ledgers",
            "An Unexpected Visitor",
            "Measurements",
            "The Long Winter"
        ]
    );
}

#[test]
fn bookmarks_turn_plain_lines_into_headings() {
    // Chapter titles set in the body font: only the bookmarks reveal them.
    let p1 = lines_page(&[
        "Chapter One",
        "",
        "The harbour lay quiet under a thin morning mist and",
        "nobody spoke.",
    ]);
    let p2 = lines_page(&[
        "Chapter Two",
        "",
        "Winter brought long nights to the whole village and",
        "the lamps stayed lit.",
    ]);
    let outline = vec![
        Outline {
            title: "Chapter One".into(),
            page: 0,
            y: 800.0,
            children: vec![],
        },
        Outline {
            title: "Chapter Two".into(),
            page: 1,
            y: 800.0,
            children: vec![],
        },
    ];
    let c = convert(PdfDoc {
        pages: vec![p1, p2],
        outline,
        ..Default::default()
    });
    let heads: Vec<String> = c
        .document
        .blocks
        .iter()
        .filter(|b| matches!(b, B::Heading { .. }))
        .map(|b| b.text())
        .collect();
    assert_eq!(heads, vec!["Chapter One", "Chapter Two"]);
    assert_eq!(c.document.toc.len(), 2);
    assert_eq!(
        texts(&c.document)[1],
        "The harbour lay quiet under a thin morning mist and nobody spoke."
    );
}

#[test]
fn bookmark_without_matching_text_still_links_to_its_page() {
    let p1 = lines_page(&["The harbour lay quiet under a thin morning mist."]);
    let p2 = lines_page(&["Winter brought long nights to the whole village."]);
    let outline = vec![Outline {
        title: "Second part".into(),
        page: 1,
        y: 800.0,
        children: vec![],
    }];
    let c = convert(PdfDoc {
        pages: vec![p1, p2],
        outline,
        ..Default::default()
    });
    assert_eq!(c.document.toc.len(), 1);
    assert_eq!(c.document.toc[0].title, "Second part");
    let B::Paragraph { id, .. } = &c.document.blocks[1] else {
        panic!()
    };
    assert_eq!(id.as_deref(), Some(c.document.toc[0].target.as_str()));
}

#[test]
fn bullet_and_numbered_lists() {
    let blocks = vec![
        filler(1),
        Block::Bullet(vec![r("First point, short.")]),
        Block::Bullet(vec![r(
            "Second point, which is long enough that it has to wrap onto a second line with a hanging indent under the text.",
        )]),
        Block::Bullet(vec![r("Third point.")]),
        filler(2),
        Block::Numbered(1, vec![r("Open the harbour gate.")]),
        Block::Numbered(
            2,
            vec![r(
                "Count the nets twice, and then count them once more to be certain that none of them has gone missing overnight.",
            )],
        ),
        Block::Numbered(3, vec![r("Light the lantern.")]),
        filler(3),
    ];
    for mode in [TextMode::Line, TextMode::PerWord] {
        let c = convert_blocks(
            &blocks,
            &style(),
            FileOpts {
                text_mode: mode,
                ..d()
            },
            vec![],
        );
        assert_matches(&c, &blocks, "lists");
        let lists: Vec<(bool, u32, usize)> = c
            .document
            .blocks
            .iter()
            .filter_map(|b| {
                if let B::List {
                    ordered,
                    start,
                    items,
                } = b
                {
                    Some((*ordered, *start, items.len()))
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(lists, vec![(false, 1, 3), (true, 1, 3)]);
        let x = epubcheck::validate(&c.epub).spine_xhtml();
        assert!(
            x.contains("<ul>\n<li>First point, short.</li>")
                && x.contains("<ol>\n<li>Open the harbour gate.</li>")
        );
    }
}

#[test]
fn numbered_list_can_start_anywhere_and_a_lone_number_stays_text() {
    let blocks = vec![
        Block::Numbered(4, vec![r("Fourth step.")]),
        Block::Numbered(5, vec![r("Fifth step.")]),
        filler(1),
        Block::Numbered(7, vec![r("A paragraph that merely starts with a number.")]),
        filler(2),
    ];
    let c = convert_blocks(&blocks, &style(), d(), vec![]);
    assert!(
        matches!(&c.document.blocks[0], B::List { ordered: true, start: 4, items } if items.len() == 2)
    );
    assert_eq!(
        c.document.blocks[2].text(),
        "7. A paragraph that merely starts with a number."
    );
    assert!(
        epubcheck::validate(&c.epub)
            .spine_xhtml()
            .contains("<ol start=\"4\">")
    );
}

#[test]
fn code_blocks_keep_lines_indentation_and_blank_lines() {
    let code = vec![
        "fn main() {".to_string(),
        "    let nets = count(&harbour);".to_string(),
        "".to_string(),
        "    if nets > 3 {".to_string(),
        "        println!(\"{nets} nets <ok>\");".to_string(),
        "    }".to_string(),
        "}".to_string(),
    ];
    let blocks = vec![filler(1), Block::Code(code.clone()), filler(2)];
    for mode in [TextMode::Line, TextMode::PerWord, TextMode::PerChar] {
        let c = convert_blocks(
            &blocks,
            &style(),
            FileOpts {
                text_mode: mode,
                ..d()
            },
            vec![],
        );
        assert_matches(&c, &blocks, "code");
        assert_eq!(c.document.blocks[1], B::Code(code.join("\n")));
        assert!(
            epubcheck::validate(&c.epub)
                .spine_xhtml()
                .contains("<pre><code>fn main() {\n    let nets")
        );
    }
}

#[test]
fn a_document_set_entirely_in_a_typewriter_face_is_still_prose() {
    let text = prose(&mut Rng(5), 6).replace(SHY, "");
    let blocks = vec![Block::Para(vec![m(&text)]), Block::Para(vec![m(&text)])];
    let c = convert_blocks(
        &blocks,
        &PageStyle {
            justify: false,
            hyphenate: false,
            ..style()
        },
        d(),
        vec![],
    );
    assert_matches(&c, &blocks, "monospaced prose");
    assert!(
        c.document
            .blocks
            .iter()
            .all(|b| matches!(b, B::Paragraph { .. }))
    );
}

#[test]
fn centred_title_page() {
    let mut blocks = vec![
        Block::Centered("The Harbour Chronicle".into(), 26.0, Style::Bold),
        Block::Centered(
            "Being an Account of One Long Winter".into(),
            14.0,
            Style::Italic,
        ),
        Block::Centered("Anna Example".into(), 12.0, Style::Regular),
        Block::PageBreak,
    ];
    blocks.extend(article(9, 2, 3));
    let c = convert_blocks(&blocks, &style(), d(), vec![]);
    assert_matches(&c, &blocks, "title page");
    assert!(matches!(&c.document.blocks[0], B::Heading { level: 1, .. }));
    assert_eq!(c.document.title, "The Harbour Chronicle");
}

#[test]
fn full_width_title_above_two_columns() {
    let mut blocks = vec![Block::Title("A Study of Tides and Harbours".into())];
    for s in 0..26 {
        blocks.push(filler(s + 20));
    }
    let st = PageStyle {
        columns: 2,
        margin_l: 48.0,
        margin_r: 48.0,
        body_size: 9.5,
        leading: 12.0,
        ..style()
    };
    for mode in [TextMode::Line, TextMode::PerWord] {
        let c = convert_blocks(
            &blocks,
            &st,
            FileOpts {
                text_mode: mode,
                ..d()
            },
            vec![],
        );
        assert_matches(&c, &blocks, "title above columns");
    }
}

// --- running headers, footers, page numbers -----------------------------------

#[test]
fn a_single_page_number_is_removed() {
    let blocks = vec![filler(1), filler(2)];
    let c = convert_blocks(
        &blocks,
        &PageStyle {
            footer: Some("{n}".into()),
            ..style()
        },
        d(),
        vec![],
    );
    assert_matches(&c, &blocks, "single page with page number");
}

#[test]
fn chapter_headings_repeated_at_the_top_of_pages_are_kept() {
    let mut blocks = Vec::new();
    for k in 0..4 {
        if k > 0 {
            blocks.push(Block::PageBreak);
        }
        blocks.push(Block::Heading(1, "Notes".into()));
        blocks.push(filler(k + 40));
    }
    let c = convert_blocks(&blocks, &style(), d(), vec![]);
    assert_matches(&c, &blocks, "repeated chapter heading");
}

#[test]
fn alternating_left_and_right_running_heads_are_removed() {
    let blocks = article(21, 6, 6);
    let (mut pages, _) = typeset(&blocks, &style());
    assert!(pages.len() >= 4);
    for (n, p) in pages.iter_mut().enumerate() {
        let (text, x) = if n % 2 == 0 {
            (format!("{}   The Harbour Chronicle", n + 1), 72.0)
        } else {
            (format!("Anna Example   {}", n + 1), 400.0)
        };
        p.items.push(Item::Line(LineItem {
            x,
            y: 806.0,
            size: 9.0,
            word_space: 0.0,
            segs: vec![Seg::new(Style::Italic, text)],
        }));
    }
    let c = convert(PdfDoc {
        pages,
        ..Default::default()
    });
    assert_matches(&c, &blocks, "alternating running heads");
}

// --- hyphenation ----------------------------------------------------------------

#[test]
fn hyphenated_words_are_rejoined_but_real_compounds_keep_their_hyphen() {
    let page = lines_page(&[
        "It is a well-known fact that the old harbour was a well-",
        "known meeting place, and that every single conver-",
        "sation there sooner or later turned to the weather.",
    ]);
    let c = convert(PdfDoc {
        pages: vec![page],
        ..Default::default()
    });
    assert_eq!(
        texts(&c.document),
        vec![
            "It is a well-known fact that the old harbour was a well-known meeting place, and that every single conversation there sooner or later turned to the weather."
        ]
    );
}

// --- images ---------------------------------------------------------------------

#[test]
fn images_keep_their_place_in_the_text() {
    let blocks = vec![
        filler(1),
        Block::Image {
            img: 0,
            w: 200.0,
            h: 120.0,
        },
        filler(2),
        Block::Image {
            img: 1,
            w: 150.0,
            h: 150.0,
        },
        filler(3),
    ];
    let images = vec![
        ImageSpec::Jpeg {
            w: 400,
            h: 240,
            data: jpeg(400, 240, 10),
            gray: false,
        },
        rgb(60, 60, 7),
    ];
    for opts in [
        d(),
        FileOpts {
            compress: true,
            flip_ctm: true,
            ..d()
        },
        FileOpts {
            form_xobject: true,
            ..d()
        },
    ] {
        let c = convert_blocks(&blocks, &style(), opts, images.clone());
        assert_matches(&c, &blocks, "images in flow");
        let kinds: Vec<&str> = c
            .document
            .blocks
            .iter()
            .map(|b| {
                if matches!(b, B::Image { .. }) {
                    "img"
                } else {
                    "text"
                }
            })
            .collect();
        assert_eq!(kinds, vec!["text", "img", "text", "img", "text"]);
        assert_eq!(c.document.assets.len(), 2);
        assert_eq!(
            (
                c.document.assets[0].mime,
                c.document.assets[0].width,
                c.document.assets[0].height
            ),
            ("image/jpeg", 400, 240)
        );
        assert_eq!(c.document.assets[1].mime, "image/png");
        let e = epubcheck::validate(&c.epub);
        // JPEG data is passed through untouched.
        assert_eq!(e.files["OEBPS/images/img001.jpg"], jpeg(400, 240, 10));
        let png = image::load_from_memory(&e.files["OEBPS/images/img002.png"]).unwrap();
        assert_eq!((png.width(), png.height()), (60, 60));
    }
}

#[test]
fn every_image_colour_model_converts() {
    let n = 32u32;
    let px = (n * n) as usize;
    let specs = vec![
        (
            "gray",
            ImageSpec::Raw {
                w: n,
                h: n,
                cs: ColorSpace::Gray,
                bpc: 8,
                data: (0..px).map(|i| i as u8).collect(),
                smask: None,
            },
        ),
        ("rgb", rgb(n, n, 3)),
        (
            "cmyk",
            ImageSpec::Raw {
                w: n,
                h: n,
                cs: ColorSpace::Cmyk,
                bpc: 8,
                data: (0..px * 4).map(|i| (i * 7) as u8).collect(),
                smask: None,
            },
        ),
        (
            "indexed",
            ImageSpec::Raw {
                w: n,
                h: n,
                cs: ColorSpace::Indexed(vec![[255, 0, 0], [0, 255, 0], [0, 0, 255], [9, 9, 9]]),
                bpc: 8,
                data: (0..px).map(|i| (i % 4) as u8).collect(),
                smask: None,
            },
        ),
        (
            "1-bit",
            ImageSpec::Raw {
                w: n,
                h: n,
                cs: ColorSpace::Gray,
                bpc: 1,
                data: (0..px / 8)
                    .map(|i| if i % 2 == 0 { 0xaa } else { 0x55 })
                    .collect(),
                smask: None,
            },
        ),
        (
            "rgb with soft mask",
            ImageSpec::Raw {
                w: n,
                h: n,
                cs: ColorSpace::Rgb,
                bpc: 8,
                data: (0..px * 3).map(|i| i as u8).collect(),
                smask: Some((0..px).map(|i| i as u8).collect()),
            },
        ),
        (
            "gray jpeg",
            ImageSpec::Jpeg {
                w: 40,
                h: 40,
                data: {
                    let img =
                        image::GrayImage::from_fn(40, 40, |x, y| image::Luma([(x * 6 + y) as u8]));
                    let mut out = Vec::new();
                    image::DynamicImage::ImageLuma8(img)
                        .write_to(
                            &mut std::io::Cursor::new(&mut out),
                            image::ImageFormat::Jpeg,
                        )
                        .unwrap();
                    out
                },
                gray: true,
            },
        ),
    ];
    for (name, spec) in specs {
        let blocks = vec![
            filler(1),
            Block::Image {
                img: 0,
                w: 120.0,
                h: 120.0,
            },
            filler(2),
        ];
        for compress in [false, true] {
            let c = convert_blocks(
                &blocks,
                &style(),
                FileOpts { compress, ..d() },
                vec![spec.clone()],
            );
            assert_eq!(
                c.document
                    .blocks
                    .iter()
                    .filter(|b| matches!(b, B::Image { .. }))
                    .count(),
                1,
                "{name}: image lost"
            );
            assert_matches(&c, &blocks, name);
        }
    }
}

#[test]
fn the_same_picture_twice_is_stored_once() {
    let blocks = vec![
        filler(1),
        Block::Image {
            img: 0,
            w: 100.0,
            h: 100.0,
        },
        filler(2),
        Block::Image {
            img: 0,
            w: 100.0,
            h: 100.0,
        },
        filler(3),
    ];
    let c = convert_blocks(&blocks, &style(), d(), vec![rgb(50, 50, 1)]);
    assert_eq!(c.document.assets.len(), 1);
    assert_eq!(
        c.document
            .blocks
            .iter()
            .filter(|b| matches!(b, B::Image { .. }))
            .count(),
        2
    );
    let e = epubcheck::validate(&c.epub);
    assert_eq!(e.order.iter().filter(|n| n.contains("/images/")).count(), 1);
}

#[test]
fn page_backgrounds_and_repeated_logos_are_left_out() {
    let blocks = article(31, 7, 9);
    let (mut pages, _) = typeset(&blocks, &style());
    assert!(pages.len() >= 4);
    for p in pages.iter_mut() {
        // Full-page background behind the text, and a small logo in the corner.
        p.items.insert(
            0,
            Item::Image {
                x: 0.0,
                y: 0.0,
                w: 595.0,
                h: 842.0,
                img: 0,
            },
        );
        p.items.push(Item::Image {
            x: 500.0,
            y: 790.0,
            w: 40.0,
            h: 40.0,
            img: 1,
        });
    }
    let c = convert(PdfDoc {
        pages,
        images: vec![rgb(20, 28, 200), rgb(16, 16, 90)],
        ..Default::default()
    });
    assert_matches(&c, &blocks, "background and logo");
    assert!(
        c.document
            .blocks
            .iter()
            .all(|b| !matches!(b, B::Image { .. }))
    );
    assert!(
        epubcheck::validate(&c.epub)
            .order
            .iter()
            .all(|n| !n.contains("/images/"))
    );
}

#[test]
fn a_first_page_that_is_one_picture_becomes_the_cover() {
    let mut pages = vec![Page {
        w: 595.0,
        h: 842.0,
        items: vec![Item::Image {
            x: 0.0,
            y: 0.0,
            w: 595.0,
            h: 842.0,
            img: 0,
        }],
    }];
    let blocks = article(2, 2, 3);
    pages.extend(typeset(&blocks, &style()).0);
    let c = convert(PdfDoc {
        pages,
        images: vec![ImageSpec::Jpeg {
            w: 600,
            h: 850,
            data: jpeg(600, 850, 99),
            gray: false,
        }],
        ..Default::default()
    });
    assert_eq!(c.document.cover, Some(0));
    assert_matches(&c, &blocks, "cover");
    let opf = epubcheck::validate(&c.epub).text("OEBPS/content.opf");
    assert!(
        opf.contains("properties=\"cover-image\"")
            && opf.contains("<meta name=\"cover\" content=\"img001\"/>")
    );
}

#[test]
fn a_scan_without_text_keeps_its_pages_as_images_and_says_so() {
    let pages: Vec<Page> = (0..3)
        .map(|k| Page {
            w: 595.0,
            h: 842.0,
            items: vec![Item::Image {
                x: 0.0,
                y: 0.0,
                w: 595.0,
                h: 842.0,
                img: k,
            }],
        })
        .collect();
    let images = (0..3)
        .map(|k| ImageSpec::Jpeg {
            w: 300,
            h: 424,
            data: jpeg(300, 424, k * 40),
            gray: false,
        })
        .collect();
    let c = convert(PdfDoc {
        pages,
        images,
        ..Default::default()
    });
    assert_eq!(
        c.document
            .blocks
            .iter()
            .filter(|b| matches!(b, B::Image { .. }))
            .count(),
        3
    );
    assert!(
        c.warnings.iter().any(|w| w.contains("scan")),
        "{:?}",
        c.warnings
    );
}

// --- metadata -------------------------------------------------------------------

#[test]
fn title_and_author_come_from_the_file_and_can_be_overridden() {
    let blocks = article(1, 1, 2);
    let (pages, _) = typeset(&blocks, &style());
    let doc = PdfDoc {
        pages,
        info: vec![
            (
                "Title",
                "Die Gesch\u{e4}fte des Herrn M\u{fc}ller \u{2013} Band 1".into(),
            ),
            ("Author", "J\u{fc}rgen Wei\u{df}".into()),
            ("Subject", "Ein Test".into()),
        ],
        ..Default::default()
    };
    let c = convert(doc.clone());
    assert_eq!(
        c.document.title,
        "Die Gesch\u{e4}fte des Herrn M\u{fc}ller \u{2013} Band 1"
    );
    assert_eq!(c.document.authors, vec!["J\u{fc}rgen Wei\u{df}"]);
    let opf = epubcheck::validate(&c.epub).text("OEBPS/content.opf");
    assert!(
        opf.contains("<dc:creator>J\u{fc}rgen Wei\u{df}</dc:creator>")
            && opf.contains("<dc:description>Ein Test</dc:description>")
    );

    let o = Options {
        title: Some("Other".into()),
        author: Some("Someone".into()),
        language: Some("de".into()),
        ..options()
    };
    let c = convert_pdf(doc.build(), &o).unwrap();
    assert_eq!(
        (
            c.document.title.as_str(),
            c.document.authors[0].as_str(),
            c.document.language.as_str()
        ),
        ("Other", "Someone", "de")
    );
}

#[test]
fn title_falls_back_to_first_heading_then_file_name() {
    let (pages, _) = typeset(&article(1, 1, 2), &style());
    // Junk titles left behind by word processors are ignored.
    let doc = PdfDoc {
        pages,
        info: vec![("Title", "Microsoft Word - draft_final2.docx".into())],
        ..Default::default()
    };
    assert_eq!(convert(doc).document.title, "The Harbour");

    let (pages, _) = typeset(&[filler(1)], &style());
    let o = Options {
        fallback_title: Some("my-file".into()),
        ..options()
    };
    let c = convert_pdf(
        PdfDoc {
            pages: pages.clone(),
            ..Default::default()
        }
        .build(),
        &o,
    )
    .unwrap();
    assert_eq!(c.document.title, "my-file");
    let c = convert_pdf(
        PdfDoc {
            pages,
            ..Default::default()
        }
        .build(),
        &options(),
    )
    .unwrap();
    assert_eq!(c.document.title, "Untitled");
}

#[test]
fn language_is_detected() {
    let c = convert_blocks(&article(4, 2, 4), &style(), d(), vec![]);
    assert_eq!(c.document.language, "en");
    let german = "Der Hafen lag still unter einem d\u{fc}nnen Morgennebel, und niemand im Dorf wusste mehr, wer den Leuchtturm gebaut hatte. Die Fischer z\u{e4}hlten jeden Abend ihre Netze und stritten \u{fc}ber das Wetter. Das war nicht neu, aber es geh\u{f6}rte zu den Dingen, die man mit der Zeit auch zu sch\u{e4}tzen lernte.";
    let blocks = vec![para(german), para(german)];
    let c = convert_blocks(&blocks, &style(), d(), vec![]);
    assert_eq!(c.document.language, "de");
    assert_matches(&c, &blocks, "German text");
    assert!(
        epubcheck::validate(&c.epub)
            .spine_xhtml()
            .contains("xml:lang=\"de\"")
    );
}

// --- character sets -------------------------------------------------------------

#[test]
fn western_punctuation_and_accents() {
    let text = "\u{201c}Na\u{ef}ve caf\u{e9}s\u{201d} \u{2013} she said \u{2014} cost 5\u{a0}\u{20ac}; \u{2018}fa\u{e7}ade\u{2019}, \u{c5}ngstr\u{f6}m, stra\u{df}e, \u{e6}on, se\u{f1}or\u{2026} \u{a9} 2026.";
    let blocks = vec![para(text), para(text)];
    for kind in [FontKind::Simple, FontKind::Type0] {
        let c = convert_blocks(
            &blocks,
            &style(),
            FileOpts {
                font_kind: kind,
                ..d()
            },
            vec![],
        );
        assert_matches(&c, &blocks, "western text");
    }
}

#[test]
fn non_latin_scripts_through_composite_fonts() {
    let blocks = vec![
        para(
            "\u{39a}\u{3b1}\u{3bb}\u{3b7}\u{3bc}\u{3ad}\u{3c1}\u{3b1} \u{3ba}\u{3cc}\u{3c3}\u{3bc}\u{3b5}, \u{3c4}\u{3bf} \u{3bb}\u{3b9}\u{3bc}\u{3ac}\u{3bd}\u{3b9} \u{3b5}\u{3af}\u{3bd}\u{3b1}\u{3b9} \u{3ae}\u{3c3}\u{3c5}\u{3c7}\u{3bf}.",
        ),
        para(
            "\u{41f}\u{440}\u{438}\u{432}\u{435}\u{442}, \u{43c}\u{438}\u{440}! \u{413}\u{430}\u{432}\u{430}\u{43d}\u{44c} \u{431}\u{44b}\u{43b}\u{430} \u{442}\u{438}\u{445}\u{43e}\u{439}.",
        ),
        para("\u{6e2f}\u{53e3}\u{5f88}\u{5b89}\u{9759}\u{3002}"),
        para("\u{6e2f}\u{306f}\u{9759}\u{304b}\u{3067}\u{3057}\u{305f}\u{3002}"),
        para("Emoji and symbols: \u{1f600} \u{2192} \u{221e} \u{2260} \u{3c0}"),
    ];
    let opts = FileOpts {
        font_kind: FontKind::Type0,
        compress: true,
        ..d()
    };
    let c = convert_blocks(
        &blocks,
        &PageStyle {
            justify: false,
            hyphenate: false,
            ..style()
        },
        opts,
        vec![],
    );
    assert_matches(&c, &blocks, "non-Latin scripts");
    assert!(c.warnings.is_empty(), "{:?}", c.warnings);
}

#[test]
fn text_without_a_character_map_is_reported_not_silently_garbled() {
    let blocks = article(1, 2, 3);
    let opts = FileOpts {
        font_kind: FontKind::Type0,
        omit_tounicode: true,
        ..d()
    };
    let (pages, _) = typeset(&blocks, &style());
    let c = convert_pdf(
        PdfDoc {
            pages,
            opts,
            ..Default::default()
        }
        .build(),
        &options(),
    )
    .expect("must not fail");
    epubcheck::validate(&c.epub);
    if texts(&c.document) != expected(&blocks) {
        assert!(
            c.warnings
                .iter()
                .any(|w| w.contains("decoded") || w.contains("No text")),
            "garbled text without a warning: {:?}",
            c.warnings
        );
    }
}

#[test]
fn standard_fonts_without_embedded_metrics() {
    // The reader supplies its own widths here, so paragraph shapes differ from
    // the generator's; every word must still arrive, in order.
    let blocks = article(8, 3, 4);
    let st = PageStyle {
        justify: false,
        hyphenate: false,
        ..style()
    };
    let c = convert_blocks(
        &blocks,
        &st,
        FileOpts {
            font_kind: FontKind::Standard14,
            ..d()
        },
        vec![],
    );
    let words = |v: Vec<String>| {
        v.join(" ")
            .split_whitespace()
            .map(|s| s.to_string())
            .collect::<Vec<_>>()
    };
    assert_eq!(words(texts(&c.document)), words(expected(&blocks)));
}

// --- whole-document properties -----------------------------------------------------

#[test]
fn blank_pages_and_blank_documents() {
    let blank = Page {
        w: 595.0,
        h: 842.0,
        items: vec![],
    };
    let c = convert(PdfDoc {
        pages: vec![blank.clone(), blank.clone()],
        ..Default::default()
    });
    assert!(c.document.blocks.is_empty());
    assert!(c.warnings.iter().any(|w| w.contains("No text")));

    let blocks = article(1, 2, 2);
    let (mut pages, _) = typeset(&blocks, &style());
    pages.insert(0, blank.clone());
    pages.push(blank);
    let c = convert(PdfDoc {
        pages,
        ..Default::default()
    });
    assert_matches(&c, &blocks, "blank pages around content");
}

#[test]
fn mixed_page_sizes() {
    let a = article(1, 2, 3);
    let b2 = article(2, 2, 3);
    let (mut pages, _) = typeset(&a, &style());
    let landscape = PageStyle {
        w: 842.0,
        h: 595.0,
        ..style()
    };
    pages.extend(typeset(&b2, &landscape).0);
    let c = convert(PdfDoc {
        pages,
        opts: FileOpts {
            nested_page_tree: true,
            ..d()
        },
        ..Default::default()
    });
    let mut all = a.clone();
    all.extend(b2);
    assert_matches(&c, &all, "mixed page sizes");
}

#[test]
fn output_is_reproducible() {
    let blocks = article(5, 3, 4);
    let a = run_with_outline(&blocks, &style(), d());
    let b2 = run_with_outline(&blocks, &style(), d());
    assert_eq!(a.epub, b2.epub);
}

#[test]
fn a_long_book_is_split_into_chapters() {
    let blocks = article(77, 8, 30);
    let st = PageStyle {
        para_indent: 14.0,
        para_gap: 0.0,
        header: Some("A Long Book".into()),
        footer: Some("{n}".into()),
        ..style()
    };
    let start = std::time::Instant::now();
    let c = run_with_outline(
        &blocks,
        &st,
        FileOpts {
            compress: true,
            ..d()
        },
    );
    assert_matches(&c, &blocks, "long book");
    let e = epubcheck::validate(&c.epub);
    assert_eq!(
        e.order
            .iter()
            .filter(|n| n.starts_with("OEBPS/c") && n.ends_with(".xhtml"))
            .count(),
        8
    );
    assert!(
        start.elapsed().as_secs() < 60,
        "too slow: {:?}",
        start.elapsed()
    );
}

#[test]
fn a_wide_heading_does_not_break_up_the_narrow_text_below_it() {
    // One short column under a title that is wider than the column.
    let mut blocks = vec![Block::Title("A Study of Tides and Harbours".into())];
    for s in 0..6 {
        blocks.push(filler(s + 60));
    }
    let st = PageStyle {
        columns: 2,
        margin_l: 48.0,
        margin_r: 48.0,
        body_size: 9.5,
        leading: 12.0,
        ..style()
    };
    let c = convert_blocks(&blocks, &st, d(), vec![]);
    assert_matches(&c, &blocks, "wide heading over narrow column");
}

#[test]
fn small_print_at_the_page_edge_is_removed_even_on_a_single_page() {
    // What a browser prints around a page: date and title above, address and
    // page counter below. With one page nothing repeats.
    let mut page = lines_page(&[
        "The harbour lay quiet under a thin morning mist and",
        "nobody spoke for a long while.",
    ]);
    for (x, y, text) in [
        (24.0, 822.0, "10.12.26, 09:16"),
        (300.0, 822.0, "Field Notes"),
        (24.0, 14.0, "file:///notes/tides.html"),
        (560.0, 14.0, "1/1"),
    ] {
        page.items.push(Item::Line(LineItem {
            x,
            y,
            size: 8.0,
            word_space: 0.0,
            segs: vec![Seg::new(Style::Regular, text)],
        }));
    }
    let c = convert(PdfDoc {
        pages: vec![page],
        ..Default::default()
    });
    assert_eq!(
        texts(&c.document),
        vec!["The harbour lay quiet under a thin morning mist and nobody spoke for a long while."]
    );
}
