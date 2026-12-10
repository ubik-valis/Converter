//! Corrections made after conversion, and the preview.

mod common;
use common::pdfgen::*;
use common::typeset::*;
use common::*;
use converter::edit::{self, Edits, Kind};
use converter::ir::Block as B;
use converter::{convert_pdf, epub};

fn book() -> converter::Conversion {
    let blocks = vec![
        Block::Heading(1, "Part One".into()),
        para(&prose(&mut Rng(1), 4)),
        Block::Image {
            img: 0,
            w: 120.0,
            h: 90.0,
        },
        Block::Heading(2, "A Section".into()),
        para(&prose(&mut Rng(2), 4)),
        Block::Heading(1, "Part Two".into()),
        para(&prose(&mut Rng(3), 4)),
    ];
    let (pages, _) = typeset(&blocks, &PageStyle::default());
    let img = ImageSpec::Raw {
        w: 24,
        h: 18,
        cs: ColorSpace::Rgb,
        bpc: 8,
        data: (0..24 * 18 * 3).map(|i| i as u8).collect(),
        smask: None,
    };
    convert_pdf(
        PdfDoc {
            pages,
            images: vec![img],
            ..Default::default()
        }
        .build(),
        &options(),
    )
    .unwrap()
}

#[test]
fn details_and_cover_end_up_in_the_book() {
    let mut doc = book().document;
    let edits = Edits {
        title: Some("  A Better Title ".into()),
        author: Some("A. Writer".into()),
        language: Some("de-DE".into()),
        cover: Some(Some(0)),
        ..Default::default()
    };
    edit::apply(&mut doc, &edits);
    assert_eq!(
        (
            doc.title.as_str(),
            doc.authors[0].as_str(),
            doc.language.as_str(),
            doc.cover
        ),
        ("A Better Title", "A. Writer", "de-DE", Some(0))
    );
    let e = epubcheck::validate(&epub::write(&doc, "2026-01-01T00:00:00Z"));
    let opf = e.text("OEBPS/content.opf");
    assert!(
        opf.contains("<dc:title>A Better Title</dc:title>")
            && opf.contains("<dc:creator>A. Writer</dc:creator>")
    );
    assert!(
        opf.contains("<dc:language>de-DE</dc:language>")
            && opf.contains("properties=\"cover-image\"")
    );

    edit::apply(
        &mut doc,
        &Edits {
            author: Some(String::new()),
            cover: Some(None),
            ..Default::default()
        },
    );
    assert!(doc.authors.is_empty() && doc.cover.is_none());
    epubcheck::validate(&epub::write(&doc, "2026-01-01T00:00:00Z"));
}

#[test]
fn nonsense_is_ignored() {
    let original = book().document;
    let mut doc = original.clone();
    let edits = Edits {
        title: Some("   ".into()),
        language: Some("not a language!".into()),
        cover: Some(Some(99)),
        kinds: vec![(9999, Kind::Heading(1)), (2, Kind::Heading(1))], // out of range; a picture
        ..Default::default()
    };
    edit::apply(&mut doc, &edits);
    assert_eq!(doc, original);
}

#[test]
fn changing_heading_levels_rebuilds_the_contents() {
    let mut doc = book().document;
    let titles = |d: &converter::ir::Document| {
        d.toc
            .iter()
            .map(|t| (t.title.clone(), t.children.len()))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        titles(&doc),
        vec![("Part One".to_string(), 1), ("Part Two".to_string(), 0)]
    );
    let index = |d: &converter::ir::Document, text: &str| {
        d.blocks.iter().position(|b| b.text() == text).unwrap()
    };

    // "Part Two" is really a section of part one; "A Section" is no heading.
    let (two, section) = (index(&doc, "Part Two"), index(&doc, "A Section"));
    edit::apply(
        &mut doc,
        &Edits {
            kinds: vec![(two, Kind::Heading(2)), (section, Kind::Text)],
            ..Default::default()
        },
    );
    assert!(matches!(&doc.blocks[section], B::Paragraph { .. }));
    assert_eq!(titles(&doc), vec![("Part One".to_string(), 1)]);
    assert_eq!(doc.toc[0].children[0].title, "Part Two");

    // A paragraph the converter missed becomes a chapter heading.
    let para_index = doc
        .blocks
        .iter()
        .rposition(|b| matches!(b, B::Paragraph { .. }))
        .unwrap();
    edit::apply(
        &mut doc,
        &Edits {
            kinds: vec![(para_index, Kind::Heading(1))],
            ..Default::default()
        },
    );
    assert_eq!(doc.toc.len(), 2);
    let e = epubcheck::validate(&epub::write(&doc, "2026-01-01T00:00:00Z"));
    assert_eq!(
        e.order
            .iter()
            .filter(|n| n.starts_with("OEBPS/c") && n.ends_with(".xhtml"))
            .count(),
        2
    );
}

#[test]
fn preview_marks_every_block_and_embeds_pictures_within_budget() {
    let doc = book().document;
    let html = edit::preview_html(&doc, usize::MAX);
    for n in 0..doc.blocks.len() {
        assert!(
            html.contains(&format!("data-b=\"{n}\"")),
            "block {n} missing"
        );
    }
    assert!(html.contains("<h1 data-b=\"0\" data-kind=\"h1\">Part One</h1>"));
    assert!(html.contains("<img src=\"data:image/png;base64,iVBOR"));
    assert!(!html.contains("<script"));
    let small = edit::preview_html(&doc, 10);
    assert!(small.contains("class=\"figure more\"") && !small.contains("<img"));
}

#[test]
fn base64_matches_the_standard() {
    for (plain, coded) in [
        ("", ""),
        ("f", "Zg=="),
        ("fo", "Zm8="),
        ("foo", "Zm9v"),
        ("foob", "Zm9vYg=="),
        ("fooba", "Zm9vYmE="),
        ("foobar", "Zm9vYmFy"),
    ] {
        assert_eq!(edit::base64(plain.as_bytes()), coded);
    }
}
