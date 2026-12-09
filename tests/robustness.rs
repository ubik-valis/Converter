//! Broken, hostile and protected input. The converter may refuse a file, but
//! it must never crash, hang, or hand back a broken EPUB.

mod common;
use common::pdfgen::*;
use common::typeset::*;
use common::*;
use converter::{Error, convert_pdf};

fn sample(opts: FileOpts) -> Vec<u8> {
    let mut blocks = article(3, 3, 4);
    blocks.insert(
        2,
        Block::Image {
            img: 0,
            w: 120.0,
            h: 90.0,
        },
    );
    let (pages, heads) = typeset(
        &blocks,
        &PageStyle {
            footer: Some("{n}".into()),
            ..Default::default()
        },
    );
    let img = ImageSpec::Raw {
        w: 24,
        h: 18,
        cs: ColorSpace::Rgb,
        bpc: 8,
        data: (0..24 * 18 * 3).map(|i| i as u8).collect(),
        smask: None,
    };
    let outline = if opts.encrypt.is_some() {
        vec![]
    } else {
        outline_from(&heads)
    };
    PdfDoc {
        pages,
        images: vec![img],
        outline,
        opts,
        ..Default::default()
    }
    .build()
}

/// Convert; if it succeeds the EPUB has to be valid.
fn attempt(bytes: Vec<u8>) -> Result<(), Error> {
    let c = convert_pdf(bytes, &options())?;
    epubcheck::validate(&c.epub);
    Ok(())
}

#[test]
fn files_that_are_not_pdfs_are_refused() {
    let epub = convert_pdf(sample(FileOpts::default()), &options())
        .unwrap()
        .epub;
    let cases: Vec<(&str, Vec<u8>)> = vec![
        ("empty file", vec![]),
        (
            "plain text",
            b"Just some text, definitely not a PDF.".to_vec(),
        ),
        (
            "HTML",
            b"<!DOCTYPE html><html><body>%PDF is mentioned much too late".to_vec(),
        ),
        ("an EPUB", epub),
        (
            "binary noise",
            (0..4096u32)
                .map(|i| (i.wrapping_mul(2654435761) >> 13) as u8)
                .collect(),
        ),
        ("PNG", b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec()),
    ];
    for (name, bytes) in cases {
        assert!(
            matches!(convert_pdf(bytes, &options()), Err(Error::InvalidPdf(_))),
            "{name} was not refused"
        );
    }
}

#[test]
fn a_bare_header_or_empty_shell_is_refused() {
    for bytes in [
        b"%PDF-1.7\n".to_vec(),
        b"%PDF-1.7\n%%EOF\n".to_vec(),
        b"%PDF-1.4\n1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n2 0 obj\n<< /Type /Pages /Kids [] /Count 0 >>\nendobj\nxref\n0 3\n0000000000 65535 f \n0000000009 00000 n \n0000000058 00000 n \ntrailer\n<< /Size 3 /Root 1 0 R >>\nstartxref\n110\n%%EOF\n".to_vec(),
    ] {
        assert!(convert_pdf(bytes, &options()).is_err());
    }
}

#[test]
fn leading_junk_before_the_header_is_tolerated() {
    let mut bytes = b"\r\n\r\nSome mail gateway added this line\r\n".to_vec();
    bytes.extend(sample(FileOpts::default()));
    // Either outcome is acceptable; a crash or an invalid EPUB is not.
    let _ = attempt(bytes);
}

#[test]
fn truncated_files_never_crash() {
    for opts in [
        FileOpts::default(),
        FileOpts {
            compress: true,
            xref_stream: true,
            ..Default::default()
        },
    ] {
        let full = sample(opts);
        for tenth in 1..10 {
            let cut = full.len() * tenth / 10;
            let _ = attempt(full[..cut].to_vec());
        }
        // Missing only the trailer: the cross-reference table has to be rebuilt.
        let cut = full.windows(9).rposition(|w| w == b"startxref").unwrap();
        let _ = attempt(full[..cut].to_vec());
    }
}

#[test]
fn randomly_damaged_files_never_crash() {
    let bases = [
        sample(FileOpts::default()),
        sample(FileOpts {
            compress: true,
            xref_stream: true,
            ..Default::default()
        }),
        sample(FileOpts {
            font_kind: FontKind::Type0,
            text_mode: TextMode::Kerned,
            nested_page_tree: true,
            ..Default::default()
        }),
    ];
    let mut rng = Rng(0xC0FFEE);
    let start = std::time::Instant::now();
    let (mut ok, mut refused) = (0, 0);
    for round in 0..240 {
        let mut bytes = bases[round % bases.len()].clone();
        let hits = 1 + rng.below(12);
        for _ in 0..hits {
            let pos = rng.below(bytes.len() as u32) as usize;
            match rng.below(4) {
                0 => bytes[pos] = rng.below(256) as u8,
                1 => bytes[pos] ^= 1 << rng.below(8),
                2 => {
                    // Overwrite a short run, as a bad sector or transfer would.
                    for b in bytes.iter_mut().skip(pos).take(1 + rng.below(40) as usize) {
                        *b = 0;
                    }
                }
                _ => {
                    bytes.remove(pos);
                }
            }
        }
        match attempt(bytes) {
            Ok(()) => ok += 1,
            Err(_) => refused += 1,
        }
    }
    println!(
        "damaged files: {ok} converted, {refused} refused, in {:?}",
        start.elapsed()
    );
    assert!(
        start.elapsed().as_secs() < 240,
        "damaged files take too long: {:?}",
        start.elapsed()
    );
}

#[test]
fn pathological_structures_do_not_hang() {
    let start = std::time::Instant::now();
    // A page tree that claims a million pages and a page that is its own parent.
    let lying = b"%PDF-1.4\n1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1000000 >>\nendobj\n3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 10 10] >>\nendobj\ntrailer\n<< /Size 4 /Root 1 0 R >>\n%%EOF\n".to_vec();
    let cyclic = b"%PDF-1.4\n1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n2 0 obj\n<< /Type /Pages /Kids [2 0 R 2 0 R] /Count 2 >>\nendobj\ntrailer\n<< /Size 3 /Root 1 0 R >>\n%%EOF\n".to_vec();
    let self_ref =
        b"%PDF-1.4\n1 0 obj\n1 0 R\nendobj\ntrailer\n<< /Size 2 /Root 1 0 R >>\n%%EOF\n".to_vec();
    for bytes in [lying, cyclic, self_ref] {
        let _ = attempt(bytes);
    }
    // Degenerate geometry: zero-sized and absurdly large pages and fonts.
    for (w, h, size) in [
        (0.0, 0.0, 11.0),
        (1.0, 1.0, 11.0),
        (14400.0, 14400.0, 11.0),
        (595.0, 842.0, 0.0),
        (595.0, 842.0, 5000.0),
        (595.0, 842.0, 0.01),
    ] {
        let page = Page {
            w,
            h,
            items: vec![Item::Line(LineItem {
                x: 10.0,
                y: 10.0,
                size,
                word_space: 0.0,
                segs: vec![Seg::new(Style::Regular, "Edge case text")],
            })],
        };
        let _ = attempt(
            PdfDoc {
                pages: vec![page],
                ..Default::default()
            }
            .build(),
        );
    }
    // Invalid operators and unbalanced state in the content stream.
    let page = Page {
        w: 595.0,
        h: 842.0,
        items: vec![
            Item::Raw("Q Q Q ET ET 1 0 0 0 0 0 cm /Nope Do /F9 12 Tf (x) Tj BT BT 0 0 0 0 0 0 Tm (y) Tj nonsense 1e999 Td".into()),
            Item::Line(LineItem { x: 72.0, y: 700.0, size: 11.0, word_space: 0.0, segs: vec![Seg::new(Style::Regular, "Still here.")] }),
        ],
    };
    let _ = attempt(
        PdfDoc {
            pages: vec![page],
            ..Default::default()
        }
        .build(),
    );
    assert!(
        start.elapsed().as_secs() < 60,
        "pathological input takes too long: {:?}",
        start.elapsed()
    );
}

#[test]
fn thousands_of_tiny_fragments_stay_fast() {
    // 30 pages of text placed glyph by glyph.
    let blocks = article(13, 6, 14);
    let start = std::time::Instant::now();
    let c = run(
        &blocks,
        &PageStyle::default(),
        FileOpts {
            text_mode: TextMode::PerChar,
            compress: true,
            ..Default::default()
        },
    );
    assert_matches(&c, &blocks, "glyph-by-glyph book");
    assert!(start.elapsed().as_secs() < 60, "{:?}", start.elapsed());
}

// --- protected files ---------------------------------------------------------------

#[test]
fn protected_but_openable_pdf_with_copying_allowed_converts() {
    let blocks = article(3, 2, 3);
    let opts = FileOpts {
        encrypt: Some(Encrypt {
            user_password: String::new(),
            permissions: -4,
        }),
        ..Default::default()
    };
    let c = run(&blocks, &PageStyle::default(), opts);
    assert_matches(&c, &blocks, "encrypted, extraction allowed");
}

#[test]
fn pdf_whose_publisher_forbids_extraction_is_refused() {
    let opts = FileOpts {
        encrypt: Some(Encrypt {
            user_password: String::new(),
            permissions: -4 - 16,
        }),
        ..Default::default()
    };
    let r = convert_pdf(sample(opts), &options());
    assert!(
        matches!(r, Err(Error::ExtractionNotPermitted)),
        "{:?}",
        r.err()
    );
}

#[test]
fn password_protected_pdf_is_refused() {
    let opts = FileOpts {
        encrypt: Some(Encrypt {
            user_password: "secret".into(),
            permissions: -4,
        }),
        ..Default::default()
    };
    let r = convert_pdf(sample(opts), &options());
    assert!(matches!(r, Err(Error::PasswordRequired)), "{:?}", r.err());
}

#[test]
fn error_messages_are_plain_language() {
    for (e, needle) in [
        (Error::PasswordRequired, "password"),
        (Error::ExtractionNotPermitted, "protected"),
        (Error::Empty, "no pages"),
        (Error::InvalidPdf("x".into()), "not a readable PDF"),
    ] {
        assert!(e.to_string().contains(needle));
    }
}
