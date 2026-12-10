//! Footnotes: notes at the foot of a page are taken out of the text and
//! linked from their markers.

mod common;
use common::pdfgen::*;
use common::typeset::*;
use common::*;
use converter::edit;
use converter::ir::{Block as B, Document, Inline};

fn d() -> FileOpts {
    FileOpts::default()
}

fn style() -> PageStyle {
    PageStyle::default()
}

fn note_texts(doc: &Document) -> Vec<(String, String)> {
    doc.notes
        .iter()
        .map(|n| {
            (
                n.label.clone(),
                n.inlines.iter().map(|i| i.text.as_str()).collect(),
            )
        })
        .collect()
}

/// Every marker in the running text: its text and the note it points at.
fn markers(doc: &Document) -> Vec<(String, String)> {
    fn of(list: &[Inline], out: &mut Vec<(String, String)>) {
        for i in list {
            if let Some(id) = &i.note {
                assert!(i.sup, "a marker must be raised: {i:?}");
                out.push((i.text.clone(), id.clone()));
            }
        }
    }
    let mut out = Vec::new();
    for b in &doc.blocks {
        match b {
            B::Paragraph { inlines, .. } | B::Heading { inlines, .. } => of(inlines, &mut out),
            B::List { items, .. } => items.iter().for_each(|i| of(i, &mut out)),
            _ => {}
        }
    }
    out
}

fn two_notes(marks: NoteMarks) -> Vec<Block> {
    let mut rng = Rng(7);
    vec![
        Block::Heading(1, "On sources".into()),
        Block::Para(vec![
            r("The first claim rests on an old survey"),
            sup("1"),
            r(" and has been repeated ever since. "),
            r(&prose(&mut rng, 3)),
        ]),
        Block::Para(vec![
            r(&prose(&mut rng, 2)),
            r(" A later study disagreed."),
            sup("2"),
        ]),
        notes(
            &[
                ("1", "Survey of the northern districts, 1911, page 14."),
                (
                    "2",
                    "The later study used a much larger sample and a different method, which explains part of the difference between the two results reported here.",
                ),
            ],
            marks,
        ),
    ]
}

#[test]
fn notes_are_taken_out_and_linked() {
    for marks in [NoteMarks::Raised, NoteMarks::Dotted, NoteMarks::Plain] {
        for mode in [TextMode::Line, TextMode::PerWord, TextMode::PerChar] {
            let blocks = two_notes(marks);
            let c = run(
                &blocks,
                &style(),
                FileOpts {
                    text_mode: mode,
                    ..d()
                },
            );
            let what = format!("{marks:?} {mode:?}");
            assert_matches(&c, &blocks, &what);
            assert_eq!(
                note_texts(&c.document),
                vec![
                    (
                        "1".to_string(),
                        "Survey of the northern districts, 1911, page 14.".to_string()
                    ),
                    (
                        "2".to_string(),
                        "The later study used a much larger sample and a different method, which explains part of the difference between the two results reported here.".to_string()
                    ),
                ],
                "{what}"
            );
            assert_eq!(
                markers(&c.document),
                vec![
                    ("1".to_string(), "fn1".to_string()),
                    ("2".to_string(), "fn2".to_string())
                ],
                "{what}"
            );

            let xhtml = epubcheck::validate(&c.epub).spine_xhtml();
            assert!(
                xhtml.contains(
                    "survey<sup><a epub:type=\"noteref\" role=\"doc-noteref\" href=\"#fn1\" id=\"ref-fn1\">1</a></sup> and"
                ),
                "{what}: {xhtml}"
            );
            assert!(
                xhtml.contains(
                    "<aside id=\"fn1\" epub:type=\"footnote\" role=\"doc-footnote\"><p><a role=\"doc-backlink\" href=\"#ref-fn1\">1</a> Survey of the northern districts, 1911, page 14.</p></aside>"
                ),
                "{what}: {xhtml}"
            );
            assert!(xhtml.contains("xmlns:epub=\"http://www.idpf.org/2007/ops\""));
        }
    }
}

#[test]
fn symbols_work_as_markers() {
    let mut rng = Rng(3);
    let blocks = vec![
        Block::Para(vec![
            r("The author*"),
            r(" wrote this in a hurry, and the editor\u{2020} let it pass. "),
            r(&prose(&mut rng, 2)),
        ]),
        notes(
            &[
                ("*", "Who would rather not be named."),
                ("\u{2020}", "Who would."),
            ],
            NoteMarks::Plain,
        ),
    ];
    let c = run(&blocks, &style(), d());
    assert_matches(&c, &blocks, "symbols");
    assert_eq!(
        note_texts(&c.document),
        vec![
            (
                "*".to_string(),
                "Who would rather not be named.".to_string()
            ),
            ("\u{2020}".to_string(), "Who would.".to_string()),
        ]
    );
    assert_eq!(markers(&c.document).len(), 2);
}

#[test]
fn numbering_that_restarts_on_each_page_stays_unambiguous() {
    let mut rng = Rng(11);
    let mut blocks = Vec::new();
    for page in 0..3 {
        blocks.push(Block::Heading(1, format!("Chapter {}", page + 1)));
        blocks.push(Block::Para(vec![
            r(&prose(&mut rng, 3)),
            sup("1"),
            r(" "),
            r(&prose(&mut rng, 2)),
        ]));
        blocks.push(notes(
            &[("1", &format!("Note of chapter {}.", page + 1))],
            NoteMarks::Raised,
        ));
    }
    let c = run(&blocks, &style(), d());
    assert_matches(&c, &blocks, "restarting numbers");
    assert_eq!(
        note_texts(&c.document),
        (1..=3)
            .map(|n| ("1".to_string(), format!("Note of chapter {n}.")))
            .collect::<Vec<_>>()
    );
    let ids: Vec<String> = markers(&c.document).into_iter().map(|m| m.1).collect();
    assert_eq!(ids, vec!["fn1", "fn2", "fn3"]);

    // Each note sits in the file of the chapter that refers to it.
    let epub = epubcheck::validate(&c.epub);
    for n in 1..=3 {
        let file = epub.text(&format!("OEBPS/c{n:03}.xhtml"));
        assert!(
            file.contains(&format!("href=\"#fn{n}\""))
                && file.contains(&format!("<aside id=\"fn{n}\"")),
            "chapter {n}: {file}"
        );
    }
}

#[test]
fn a_paragraph_runs_on_past_the_notes_of_its_page() {
    let st = PageStyle {
        h: 300.0,
        hyphenate: false,
        ..style()
    };
    // End the page on a full line in the middle of a sentence.
    let second = "meetings that followed, which says a good deal about the committee.";
    let width = st.w - st.margin_l - st.margin_r;
    let w = |t: &str| text_w(t, Style::Regular, st.body_size);
    let mut rng = Rng(9);
    let source = prose(&mut rng, 12)
        .replace(SHY, "")
        .replace(['.', '?', '!'], ",");
    let (mut first, mut line, mut lines) = (String::new(), String::new(), 1);
    for word in source.split(' ') {
        if lines >= 3 && w(&format!("{line} meetings")) > width {
            break;
        }
        if !line.is_empty() && w(&format!("{line} {word}")) > width {
            line.clear();
            lines += 1;
        }
        for t in [&mut first, &mut line] {
            if !t.is_empty() {
                t.push(' ');
            }
            t.push_str(word);
        }
    }
    let first = first.as_str();
    let blocks = vec![
        Block::Para(vec![r("It began slowly."), sup("1")]),
        Block::Para(vec![r(first)]),
        notes(&[("1", "Or so the minutes claim.")], NoteMarks::Raised),
        Block::Para(vec![r(second)]),
    ];
    let c = run(&blocks, &st, d());
    assert_eq!(
        texts(&c.document),
        vec!["It began slowly.1".to_string(), format!("{first} {second}")]
    );
    assert_eq!(c.document.notes.len(), 1);
}

#[test]
fn notes_under_one_of_two_columns() {
    let st = PageStyle {
        columns: 2,
        ..style()
    };
    let mut rng = Rng(21);
    let blocks = vec![
        Block::Para(vec![
            r(&prose(&mut rng, 4)),
            sup("1"),
            r(" "),
            r(&prose(&mut rng, 3)),
        ]),
        notes(
            &[("1", "A note that belongs to the left column.")],
            NoteMarks::Raised,
        ),
        Block::Para(vec![r(&prose(&mut rng, 6)), sup("2")]),
        Block::Para(vec![r(&prose(&mut rng, 4))]),
        notes(
            &[("2", "A note that belongs to the right column.")],
            NoteMarks::Raised,
        ),
    ];
    let c = run(&blocks, &st, d());
    assert_matches(&c, &blocks, "two columns");
    assert_eq!(
        note_texts(&c.document),
        vec![
            (
                "1".to_string(),
                "A note that belongs to the left column.".to_string()
            ),
            (
                "2".to_string(),
                "A note that belongs to the right column.".to_string()
            ),
        ]
    );
}

#[test]
fn small_print_without_a_marker_in_the_text_stays_where_it_is() {
    let mut rng = Rng(5);
    let body = prose(&mut rng, 4);
    let blocks = vec![
        Block::Para(vec![r(&body)]),
        notes(
            &[(
                "3",
                "copies of this leaflet were printed on recycled paper.",
            )],
            NoteMarks::Plain,
        ),
    ];
    let c = run(&blocks, &style(), d());
    assert!(c.document.notes.is_empty());
    assert_eq!(
        texts(&c.document),
        vec![
            body.replace(SHY, ""),
            "3 copies of this leaflet were printed on recycled paper.".to_string()
        ]
    );
    assert!(markers(&c.document).is_empty());
    assert!(
        !epubcheck::validate(&c.epub)
            .spine_xhtml()
            .contains("epub:type")
    );
}

#[test]
fn a_raised_number_without_a_note_is_only_raised() {
    let blocks = vec![Block::Para(vec![
        r("The area is 12 m"),
        sup("2"),
        r(" and the volume 30 m"),
        sup("3"),
        r(", measured twice."),
    ])];
    let c = run(&blocks, &style(), d());
    assert_matches(&c, &blocks, "exponents");
    assert!(c.document.notes.is_empty() && markers(&c.document).is_empty());
}

#[test]
fn the_review_screen_shows_notes() {
    let blocks = two_notes(NoteMarks::Raised);
    let c = run(&blocks, &style(), d());
    let html = edit::preview_html(&c.document, 0);
    assert!(
        html.contains("<sup>1</sup>") && html.contains("Survey of the northern districts"),
        "{html}"
    );
    // Links would leave the page inside the app.
    assert!(!html.contains("<a "));
}
