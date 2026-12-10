//! Tagged PDFs: the structure tree says what is a heading, where a
//! paragraph ends and what a picture shows. It is followed when it covers
//! the text and ignored when it does not.

mod common;
use common::pdfgen::*;
use common::typeset::*;
use common::*;
use converter::convert_pdf;
use converter::ir::Block as B;

fn d() -> FileOpts {
    FileOpts::default()
}

fn headings(c: &converter::Conversion) -> Vec<(u8, String)> {
    c.document
        .blocks
        .iter()
        .filter_map(|b| match b {
            B::Heading { level, .. } => Some((*level, b.text())),
            _ => None,
        })
        .collect()
}

fn body(seed: u64, n: usize) -> Block {
    para(&prose(&mut Rng(seed), n).replace(SHY, ""))
}

#[test]
fn tagged_articles_read_like_their_source() {
    for (columns, mode) in [
        (1, TextMode::Line),
        (1, TextMode::PerWord),
        (2, TextMode::Line),
        (2, TextMode::PerChar),
    ] {
        let st = PageStyle {
            columns,
            header: Some("Harbour Notes".into()),
            footer: Some("{n}".into()),
            ..PageStyle::default()
        };
        let mut blocks = article(40 + columns as u64, 4, 5);
        blocks.insert(3, Block::Bullet(vec![r("First point of several.")]));
        blocks.insert(4, Block::Bullet(vec![r("Second point, a little longer.")]));
        let c = run_tagged(
            &blocks,
            &st,
            FileOpts {
                text_mode: mode,
                ..d()
            },
        );
        assert_matches(&c, &blocks, &format!("{columns} columns {mode:?}"));
        assert_eq!(headings(&c).len(), 4);
    }
}

#[test]
fn tags_decide_what_is_a_heading() {
    let blocks = vec![
        Block::Heading(1, "The Harbour".into()),
        body(1, 4),
        // Looks like body text, is a heading.
        Block::Tagged("H2", Box::new(para("A quiet morning"))),
        body(2, 4),
        // Looks like a heading, is a paragraph.
        Block::Tagged("P", Box::new(Block::Heading(2, "NOTICE TO READERS".into()))),
        body(3, 4),
    ];
    let c = run_tagged(&blocks, &PageStyle::default(), d());
    assert_matches(&c, &blocks, "headings by tag");
    assert_eq!(
        headings(&c),
        vec![
            (1, "The Harbour".to_string()),
            (2, "A quiet morning".to_string())
        ]
    );

    // Without tags the same pages are read by their looks.
    let c = run(&blocks, &PageStyle::default(), d());
    assert_eq!(
        headings(&c),
        vec![
            (1, "The Harbour".to_string()),
            (2, "NOTICE TO READERS".to_string())
        ]
    );
}

#[test]
fn heading_levels_come_from_the_tags() {
    let blocks = vec![
        Block::Heading(1, "Part One".into()),
        body(4, 3),
        // No level 2 anywhere: by size alone this would be level 2.
        Block::Heading(3, "A detail".into()),
        body(5, 3),
        Block::Tagged("H4", Box::new(Block::Heading(3, "A finer detail".into()))),
        body(6, 3),
    ];
    let c = run_tagged(&blocks, &PageStyle::default(), d());
    assert_eq!(
        headings(&c),
        vec![
            (1, "Part One".to_string()),
            (3, "A detail".to_string()),
            (4, "A finer detail".to_string())
        ]
    );
    let toc = &c.document.toc;
    assert_eq!(toc.len(), 1);
    assert_eq!(toc[0].children.len(), 1);
    assert_eq!(toc[0].children[0].children.len(), 1);
}

#[test]
fn tags_say_where_paragraphs_end() {
    // Ragged text without gaps or indents: looks alone cannot always tell.
    let st = PageStyle {
        para_gap: 0.0,
        para_indent: 0.0,
        justify: false,
        hyphenate: false,
        ..PageStyle::default()
    };
    for seed in 0..12 {
        let mut rng = Rng(100 + seed);
        let mut blocks = vec![Block::Heading(1, "Minutes".into())];
        for _ in 0..14 {
            let n = 1 + rng.below(4) as usize;
            blocks.push(para(&prose(&mut rng, n).replace(SHY, "")));
        }
        let c = run_tagged(&blocks, &st, d());
        assert_matches(&c, &blocks, &format!("seed {seed}"));
    }
}

#[test]
fn pictures_get_their_description() {
    let gray: Vec<u8> = (0..64 * 64).map(|i| (i % 251) as u8).collect();
    let blocks = vec![
        Block::Heading(1, "Plates".into()),
        body(7, 3),
        Block::Image {
            img: 0,
            w: 200.0,
            h: 200.0,
        },
        body(8, 3),
    ];
    let (pages, tags) = typeset_tagged(&blocks, &PageStyle::default());
    let pdf = PdfDoc {
        pages,
        tags,
        images: vec![ImageSpec::Raw {
            w: 64,
            h: 64,
            cs: ColorSpace::Gray,
            bpc: 8,
            data: gray,
            smask: None,
        }],
        ..Default::default()
    }
    .build();
    let c = convert_pdf(pdf, &options()).unwrap();
    assert_matches(&c, &blocks, "picture");
    assert_eq!(
        c.document.assets[0].alt.as_deref(),
        Some("Description of picture 0")
    );
    assert!(
        epubcheck::validate(&c.epub)
            .spine_xhtml()
            .contains("alt=\"Description of picture 0\"")
    );
}

/// Wrap every line of untagged pages in marked content of its own.
fn tag_lines(pages: &mut [Page], role: impl Fn(usize) -> Option<&'static str>) -> Vec<TagElem> {
    let mut tags = Vec::new();
    let mut n = 0;
    for (pi, page) in pages.iter_mut().enumerate() {
        let mut items = Vec::new();
        let mut mcid = 0;
        for item in std::mem::take(&mut page.items) {
            let line = matches!(item, Item::Line(_));
            match role(n).filter(|_| line) {
                Some(r) => {
                    items.push(Item::Raw(format!("/{r} <</MCID {mcid}>> BDC")));
                    items.push(item);
                    items.push(Item::Raw("EMC".into()));
                    tags.push(TagElem {
                        role: r.to_string(),
                        alt: None,
                        mcs: vec![(pi, mcid)],
                    });
                    mcid += 1;
                }
                None => items.push(item),
            }
            n += line as usize;
        }
        page.items = items;
    }
    tags
}

#[test]
fn a_paragraph_tag_on_every_line_is_not_believed() {
    let blocks = article(77, 3, 4);
    let (mut pages, _) = typeset(&blocks, &PageStyle::default());
    let tags = tag_lines(&mut pages, |_| Some("P"));
    let pdf = PdfDoc {
        pages,
        tags,
        ..Default::default()
    }
    .build();
    let c = convert_pdf(pdf, &options()).unwrap();
    assert_matches(&c, &blocks, "line tags");
    assert_eq!(headings(&c).len(), 3);
}

#[test]
fn tags_on_a_fraction_of_the_text_are_ignored() {
    let blocks = article(78, 3, 4);
    let (mut pages, _) = typeset(&blocks, &PageStyle::default());
    // One body line is called a heading; nothing else is tagged.
    let tags = tag_lines(&mut pages, |n| (n == 2).then_some("H1"));
    let pdf = PdfDoc {
        pages,
        tags,
        ..Default::default()
    }
    .build();
    let c = convert_pdf(pdf, &options()).unwrap();
    assert_matches(&c, &blocks, "stray tag");
    assert_eq!(headings(&c).len(), 3);
}
