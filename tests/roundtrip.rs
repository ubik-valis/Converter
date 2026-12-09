//! The same article, written in every physical PDF encoding the generator
//! knows, must always come out as the same text.

mod common;
use common::pdfgen::*;
use common::typeset::*;
use common::*;

fn encodings() -> Vec<(&'static str, FileOpts)> {
    let d = FileOpts::default;
    vec![
        ("plain", d()),
        (
            "kerned TJ arrays",
            FileOpts {
                text_mode: TextMode::Kerned,
                ..d()
            },
        ),
        (
            "one Tj per word, no space glyphs",
            FileOpts {
                text_mode: TextMode::PerWord,
                ..d()
            },
        ),
        (
            "one Tj per glyph",
            FileOpts {
                text_mode: TextMode::PerChar,
                ..d()
            },
        ),
        (
            "relative Td positioning",
            FileOpts {
                text_mode: TextMode::Relative,
                ..d()
            },
        ),
        (
            "flate-compressed streams",
            FileOpts {
                compress: true,
                ..d()
            },
        ),
        (
            "xref stream + object streams",
            FileOpts {
                xref_stream: true,
                ..d()
            },
        ),
        (
            "compressed xref and object streams",
            FileOpts {
                xref_stream: true,
                compress: true,
                ..d()
            },
        ),
        (
            "flipped CTM (top-left origin)",
            FileOpts {
                flip_ctm: true,
                ..d()
            },
        ),
        (
            "scaled CTM",
            FileOpts {
                scale_ctm: 0.1,
                ..d()
            },
        ),
        (
            "flipped and scaled CTM",
            FileOpts {
                flip_ctm: true,
                scale_ctm: 0.75,
                ..d()
            },
        ),
        (
            "nested page tree, inherited resources",
            FileOpts {
                nested_page_tree: true,
                ..d()
            },
        ),
        (
            "content split over several streams",
            FileOpts {
                split_content: true,
                ..d()
            },
        ),
        (
            "content inside a form XObject",
            FileOpts {
                form_xobject: true,
                ..d()
            },
        ),
        (
            "media box with offset origin",
            FileOpts {
                media_origin: (36.0, -120.0),
                ..d()
            },
        ),
        ("CRLF line endings", FileOpts { crlf: true, ..d() }),
        (
            "ligature glyphs",
            FileOpts {
                ligatures: true,
                ..d()
            },
        ),
        (
            "composite font with ToUnicode",
            FileOpts {
                font_kind: FontKind::Type0,
                ..d()
            },
        ),
        (
            "composite font, ligatures",
            FileOpts {
                font_kind: FontKind::Type0,
                ligatures: true,
                ..d()
            },
        ),
        (
            "composite font, per word",
            FileOpts {
                font_kind: FontKind::Type0,
                text_mode: TextMode::PerWord,
                ..d()
            },
        ),
        (
            "composite font, kerned, compressed",
            FileOpts {
                font_kind: FontKind::Type0,
                text_mode: TextMode::Kerned,
                compress: true,
                xref_stream: true,
                ..d()
            },
        ),
        ("rotated page", FileOpts { rotate: 90, ..d() }),
        (
            "rotated page, per word",
            FileOpts {
                rotate: 90,
                text_mode: TextMode::PerWord,
                ..d()
            },
        ),
        (
            "everything at once",
            FileOpts {
                text_mode: TextMode::PerWord,
                font_kind: FontKind::Type0,
                compress: true,
                xref_stream: true,
                flip_ctm: true,
                scale_ctm: 0.5,
                nested_page_tree: true,
                split_content: true,
                ligatures: true,
                ..d()
            },
        ),
    ]
}

fn layouts() -> Vec<(&'static str, PageStyle)> {
    let d = PageStyle::default;
    vec![
        ("justified, hyphenated, spaced paragraphs", d()),
        (
            "ragged right",
            PageStyle {
                justify: false,
                hyphenate: false,
                ..d()
            },
        ),
        (
            "indented paragraphs, no gaps",
            PageStyle {
                para_indent: 14.0,
                para_gap: 0.0,
                ..d()
            },
        ),
        (
            "header and page numbers",
            PageStyle {
                header: Some("The Harbour Chronicle".into()),
                footer: Some("{n}".into()),
                ..d()
            },
        ),
        (
            "two columns",
            PageStyle {
                columns: 2,
                margin_l: 48.0,
                margin_r: 48.0,
                body_size: 9.5,
                leading: 12.0,
                ..d()
            },
        ),
        (
            "two columns, indented, with furniture",
            PageStyle {
                columns: 2,
                margin_l: 48.0,
                margin_r: 48.0,
                body_size: 9.5,
                leading: 12.0,
                para_indent: 10.0,
                para_gap: 0.0,
                header: Some("Chronicle {n}".into()),
                footer: Some("Page {n} of 9".into()),
                ..d()
            },
        ),
        (
            "three columns",
            PageStyle {
                columns: 3,
                margin_l: 36.0,
                margin_r: 36.0,
                gutter: 18.0,
                body_size: 8.0,
                leading: 10.0,
                ..d()
            },
        ),
        (
            "small paperback page",
            PageStyle {
                w: 360.0,
                h: 540.0,
                margin_l: 40.0,
                margin_r: 40.0,
                margin_t: 50.0,
                margin_b: 50.0,
                body_size: 10.0,
                leading: 13.0,
                para_indent: 12.0,
                para_gap: 0.0,
                footer: Some("{n}".into()),
                ..d()
            },
        ),
        (
            "US letter, large type",
            PageStyle {
                w: 612.0,
                h: 792.0,
                body_size: 14.0,
                leading: 18.0,
                ..d()
            },
        ),
    ]
}

#[test]
fn every_encoding_of_every_layout() {
    let blocks = article(7, 4, 5);
    let mut failures = Vec::new();
    for (lname, style) in layouts() {
        for (ename, opts) in encodings() {
            let what = format!("{lname} / {ename}");
            let r = std::panic::catch_unwind(|| {
                let conv = run(&blocks, &style, opts.clone());
                assert_matches(&conv, &blocks, &what);
            });
            if let Err(e) = r {
                let msg = e
                    .downcast_ref::<String>()
                    .cloned()
                    .unwrap_or_else(|| what.clone());
                failures.push(msg);
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} of {} combinations failed:\n{}",
        failures.len(),
        layouts().len() * encodings().len(),
        failures.join("\n")
    );
}

#[test]
fn every_layout_produces_a_valid_epub() {
    let blocks = article(11, 3, 4);
    for (lname, style) in layouts() {
        let conv = run_with_outline(&blocks, &style, FileOpts::default());
        let epub = std::panic::catch_unwind(|| epubcheck::validate(&conv.epub));
        assert!(epub.is_ok(), "invalid EPUB for layout {lname}");
        assert!(
            conv.warnings.is_empty(),
            "{lname}: unexpected warnings {:?}",
            conv.warnings
        );
    }
}
