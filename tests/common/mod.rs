#![allow(dead_code)]

pub mod epubcheck;
pub mod pdfgen;
pub mod typeset;

use converter::ir::{Block as IrBlock, Document};
use converter::{Conversion, Options, convert_pdf};
use pdfgen::{FileOpts, PdfDoc};
use typeset::{Block, PageStyle, expected, outline_from, typeset};

pub fn options() -> Options {
    Options {
        modified: Some("2026-01-01T00:00:00Z".into()),
        ..Default::default()
    }
}

/// Typeset `blocks`, build the PDF and convert it.
pub fn run(blocks: &[Block], style: &PageStyle, opts: FileOpts) -> Conversion {
    let (pages, _) = typeset(blocks, style);
    let pdf = PdfDoc {
        pages,
        opts,
        ..Default::default()
    }
    .build();
    convert_pdf(pdf, &options()).expect("conversion failed")
}

/// Typeset `blocks` as a tagged PDF and convert it.
pub fn run_tagged(blocks: &[Block], style: &PageStyle, opts: FileOpts) -> Conversion {
    let (pages, tags) = typeset::typeset_tagged(blocks, style);
    let pdf = PdfDoc {
        pages,
        tags,
        opts,
        ..Default::default()
    }
    .build();
    convert_pdf(pdf, &options()).expect("conversion failed")
}

/// Same, with bookmarks generated from the headings.
pub fn run_with_outline(blocks: &[Block], style: &PageStyle, opts: FileOpts) -> Conversion {
    let (pages, heads) = typeset(blocks, style);
    let pdf = PdfDoc {
        pages,
        opts,
        outline: outline_from(&heads),
        ..Default::default()
    }
    .build();
    convert_pdf(pdf, &options()).expect("conversion failed")
}

/// Text of every block, list items as separate entries.
pub fn texts(doc: &Document) -> Vec<String> {
    let mut out = Vec::new();
    for b in &doc.blocks {
        match b {
            IrBlock::Image { .. } => {}
            IrBlock::List { items, .. } => {
                for it in items {
                    out.push(it.iter().map(|i| i.text.as_str()).collect());
                }
            }
            other => out.push(other.text()),
        }
    }
    out
}

/// Assert the converted document reads exactly like the source blocks.
pub fn assert_matches(conv: &Conversion, blocks: &[Block], what: &str) {
    let got = texts(&conv.document);
    let want = expected(blocks);
    if got != want {
        let n = got.len().max(want.len());
        let mut msg = format!(
            "{what}: {} blocks expected, {} found\n",
            want.len(),
            got.len()
        );
        for k in 0..n {
            let (g, w) = (got.get(k), want.get(k));
            if g != w {
                msg.push_str(&format!(
                    "first difference at block {k}\n  want: {w:?}\n  got:  {g:?}\n"
                ));
                break;
            }
        }
        panic!("{msg}");
    }
}
