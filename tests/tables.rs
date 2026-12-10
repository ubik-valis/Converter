//! Tables: drawn grids, lines above and below only, and plain aligned text.

mod common;
use common::pdfgen::*;
use common::typeset::*;
use common::*;
use converter::edit;
use converter::ir::Block as B;

const PLANETS: &[&[&str]] = &[
    &["Planet", "Moons", "Day length"],
    &["Mercury", "0", "1408 hours"],
    &["Earth", "1", "24 hours"],
    &["Jupiter", "95", "10 hours"],
];

fn around(t: Block, seed: u64) -> Vec<Block> {
    let mut rng = Rng(seed);
    vec![
        Block::Heading(1, "Measurements".into()),
        para(&prose(&mut rng, 5)),
        t,
        para(&prose(&mut rng, 5)),
    ]
}

fn the_table(c: &converter::Conversion) -> (bool, Vec<Vec<String>>) {
    let tables: Vec<_> = c
        .document
        .blocks
        .iter()
        .filter(|b| matches!(b, B::Table { .. }))
        .collect();
    assert_eq!(
        tables.len(),
        1,
        "expected one table, blocks: {:#?}",
        texts(&c.document)
    );
    let B::Table { header, rows } = tables[0] else {
        unreachable!()
    };
    let cells = rows
        .iter()
        .map(|r| {
            r.iter()
                .map(|c| c.iter().map(|i| i.text.as_str()).collect())
                .collect()
        })
        .collect();
    (*header, cells)
}

fn strings(rows: &[&[&str]]) -> Vec<Vec<String>> {
    rows.iter()
        .map(|r| r.iter().map(|c| c.replace('\n', " ")).collect())
        .collect()
}

#[test]
fn a_drawn_grid_becomes_a_table_with_a_heading_row() {
    let blocks = around(
        table(PLANETS, &[120.0, 70.0, 110.0], TableLines::Grid, true),
        1,
    );
    let c = run(&blocks, &PageStyle::default(), FileOpts::default());
    assert_matches(&c, &blocks, "grid");
    let (header, cells) = the_table(&c);
    assert!(header);
    assert_eq!(cells, strings(PLANETS));
    let book = epubcheck::validate(&c.epub).spine_xhtml();
    assert!(
        book.contains(
            "<thead>\n<tr><th scope=\"col\"><b>Planet</b></th><th scope=\"col\"><b>Moons</b></th>"
        ),
        "{book}"
    );
    assert!(book.contains("<tr><td>Earth</td><td>1</td><td>24 hours</td></tr>"));
    let preview = edit::preview_html(&c.document, 0);
    assert!(preview.contains("<table data-b=\"2\">"));
}

#[test]
fn cells_with_several_lines_stay_one_cell() {
    let rows: &[&[&str]] = &[
        &["Tool", "What it is for"],
        &[
            "Tide gauge",
            "Reading the height of the\nwater against a fixed mark\nby the steps",
        ],
        &["Almanac", "Predicted times of high\nand low water"],
    ];
    let blocks = around(table(rows, &[100.0, 200.0], TableLines::Grid, false), 2);
    let c = run(&blocks, &PageStyle::default(), FileOpts::default());
    assert_matches(&c, &blocks, "multi-line cells");
    let (header, cells) = the_table(&c);
    assert!(!header);
    assert_eq!(cells, strings(rows));
}

#[test]
fn empty_cells_keep_their_place() {
    let rows: &[&[&str]] = &[
        &["Name", "Spring", "Autumn"],
        &["Robin", "", "seen"],
        &["Swift", "seen", ""],
    ];
    let blocks = around(table(rows, &[100.0, 80.0, 80.0], TableLines::Grid, true), 3);
    let c = run(&blocks, &PageStyle::default(), FileOpts::default());
    assert_eq!(the_table(&c).1, strings(rows));
}

#[test]
fn lines_above_and_below_are_enough_for_two_columns() {
    let rows: &[&[&str]] = &[
        &["Term", "Meaning"],
        &["Ebb", "Falling tide"],
        &["Flood", "Rising tide"],
        &["Slack", "No current"],
    ];
    let blocks = around(
        table(rows, &[110.0, 180.0], TableLines::Horizontal, false),
        4,
    );
    let c = run(&blocks, &PageStyle::default(), FileOpts::default());
    assert_matches(&c, &blocks, "horizontal lines");
    let (header, cells) = the_table(&c);
    assert!(header, "the line under the first row marks it as headings");
    assert_eq!(cells, strings(rows));
}

#[test]
fn aligned_text_without_lines_is_a_table() {
    let rows: &[&[&str]] = &[
        &["Station", "High", "Low", "Range"],
        &["Harbour", "4.2", "0.8", "3.4"],
        &["Lighthouse", "4.6", "0.5", "4.1"],
        &["River mouth", "3.9", "1.1", "2.8"],
        &["Old pier", "4.0", "0.9", "3.1"],
    ];
    let blocks = around(
        table(rows, &[130.0, 60.0, 60.0, 60.0], TableLines::None, true),
        5,
    );
    let c = run(&blocks, &PageStyle::default(), FileOpts::default());
    assert_matches(&c, &blocks, "no lines");
    let (header, cells) = the_table(&c);
    assert!(header);
    assert_eq!(cells, strings(rows));
}

#[test]
fn a_wrapped_cell_without_lines_joins_its_row() {
    let rows: &[&[&str]] = &[
        &["Day", "Wind", "Remarks"],
        &["Monday", "NW 4", "Clear, long swell"],
        &[
            "Tuesday",
            "W 6",
            "Fog until noon, two ships\nat anchor off the point",
        ],
        &["Wednesday", "SW 3", "Calm"],
    ];
    let blocks = around(
        table(rows, &[90.0, 70.0, 200.0], TableLines::None, false),
        6,
    );
    let c = run(&blocks, &PageStyle::default(), FileOpts::default());
    assert_eq!(the_table(&c).1, strings(rows));
}

#[test]
fn a_grid_inside_one_column_of_a_two_column_page() {
    let mut rng = Rng(7);
    let small: &[&[&str]] = &[&["Key", "Value"], &["Depth", "12 m"], &["Width", "40 m"]];
    let mut blocks = vec![Block::Heading(1, "Survey".into())];
    blocks.extend((0..3).map(|_| para(&prose(&mut rng, 5))));
    blocks.push(table(small, &[90.0, 90.0], TableLines::Grid, true));
    blocks.extend((0..8).map(|_| para(&prose(&mut rng, 5))));
    let style = PageStyle {
        columns: 2,
        ..PageStyle::default()
    };
    let c = run(&blocks, &style, FileOpts::default());
    assert_matches(&c, &blocks, "table in a column");
    assert_eq!(the_table(&c).1, strings(small));
}

#[test]
fn two_tables_on_a_page_stay_apart_and_in_order() {
    let mut rng = Rng(8);
    let other: &[&[&str]] = &[
        &["City", "North", "East"],
        &["Hamburg", "53.5", "10.0"],
        &["Kiel", "54.3", "10.1"],
        &["Emden", "53.4", "7.2"],
    ];
    let blocks = vec![
        para(&prose(&mut rng, 4)),
        table(PLANETS, &[120.0, 70.0, 110.0], TableLines::Grid, true),
        para(&prose(&mut rng, 4)),
        table(other, &[120.0, 70.0, 70.0], TableLines::None, true),
        para(&prose(&mut rng, 4)),
    ];
    let c = run(&blocks, &PageStyle::default(), FileOpts::default());
    assert_matches(&c, &blocks, "two tables");
}

#[test]
fn a_frame_around_a_paragraph_is_not_a_table() {
    let mut rng = Rng(9);
    let text = prose(&mut rng, 5);
    let blocks = vec![
        para(&prose(&mut rng, 4)),
        para(&text),
        para(&prose(&mut rng, 4)),
    ];
    let (mut pages, _) = typeset(&blocks, &PageStyle::default());
    let (w, h) = (pages[0].w, pages[0].h);
    for (x0, y0, x1, y1) in [
        (60.0, 60.0, w - 60.0, 60.0),
        (60.0, h - 60.0, w - 60.0, h - 60.0),
        (60.0, 60.0, 60.0, h - 60.0),
        (w - 60.0, 60.0, w - 60.0, h - 60.0),
    ] {
        pages[0].items.push(Item::Rule {
            x0,
            y0,
            x1,
            y1,
            width: 1.0,
        });
    }
    let c = converter::convert_pdf(
        PdfDoc {
            pages,
            ..Default::default()
        }
        .build(),
        &options(),
    )
    .unwrap();
    assert_matches(&c, &blocks, "framed page");
}

#[test]
fn underlines_and_separators_are_not_tables() {
    let mut rng = Rng(10);
    let blocks = vec![
        Block::Heading(1, "Notes".into()),
        para(&prose(&mut rng, 5)),
        para(&prose(&mut rng, 5)),
    ];
    let (mut pages, _) = typeset(&blocks, &PageStyle::default());
    let (w, h) = (pages[0].w, pages[0].h);
    for y in [h - 100.0, h - 180.0, h - 260.0] {
        pages[0].items.push(Item::Rule {
            x0: 72.0,
            y0: y,
            x1: w - 72.0,
            y1: y,
            width: 0.5,
        });
    }
    let c = converter::convert_pdf(
        PdfDoc {
            pages,
            ..Default::default()
        }
        .build(),
        &options(),
    )
    .unwrap();
    assert_matches(&c, &blocks, "separator lines");
}

#[test]
fn tables_survive_other_ways_of_writing_the_file() {
    let variants = [
        FileOpts {
            font_kind: FontKind::Type0,
            ..FileOpts::default()
        },
        FileOpts {
            font_kind: FontKind::Standard14,
            ..FileOpts::default()
        },
        FileOpts {
            rotate: 90,
            ..FileOpts::default()
        },
        FileOpts {
            flip_ctm: true,
            scale_ctm: 0.75,
            ..FileOpts::default()
        },
        FileOpts {
            form_xobject: true,
            compress: true,
            xref_stream: true,
            ..FileOpts::default()
        },
        FileOpts {
            media_origin: (30.0, -20.0),
            split_content: true,
            ..FileOpts::default()
        },
    ];
    for (n, opts) in variants.into_iter().enumerate() {
        let blocks = around(
            table(PLANETS, &[120.0, 70.0, 110.0], TableLines::Grid, true),
            11,
        );
        let c = run(&blocks, &PageStyle::default(), opts);
        assert_eq!(the_table(&c).1, strings(PLANETS), "variant {n}");
        assert_matches(&c, &blocks, &format!("variant {n}"));
    }
}
