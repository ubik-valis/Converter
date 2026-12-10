//! Corrections a person makes after looking at a converted book, and the
//! HTML preview they look at.

use crate::epub::{esc, inlines};
use crate::ir::{Block, Document, TocEntry};
use std::collections::HashSet;
use std::fmt::Write;

/// What a text block should be.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Ordinary paragraph.
    Text,
    /// Heading of level 1 (highest) to 6.
    Heading(u8),
}

/// A set of corrections. Everything left at its default changes nothing.
#[derive(Clone, Debug, Default)]
pub struct Edits {
    pub title: Option<String>,
    /// An empty string removes the author.
    pub author: Option<String>,
    /// BCP 47 tag such as `en` or `de-DE`.
    pub language: Option<String>,
    /// `Some(None)` removes the cover; `Some(Some(n))` uses asset `n`.
    pub cover: Option<Option<usize>>,
    /// New kinds for paragraphs and headings, by block index.
    pub kinds: Vec<(usize, Kind)>,
}

fn valid_language(tag: &str) -> bool {
    !tag.is_empty()
        && tag.len() <= 35
        && tag
            .split('-')
            .all(|p| !p.is_empty() && p.len() <= 8 && p.chars().all(|c| c.is_ascii_alphanumeric()))
        && tag.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
}

/// Apply corrections. Values that make no sense (an empty title, a cover
/// that does not exist, a block that is not text) are ignored.
pub fn apply(doc: &mut Document, edits: &Edits) {
    if let Some(t) = edits
        .title
        .as_deref()
        .map(str::trim)
        .filter(|t| !t.is_empty())
    {
        doc.title = t.to_string();
    }
    if let Some(a) = edits.author.as_deref().map(str::trim) {
        doc.authors = if a.is_empty() {
            vec![]
        } else {
            vec![a.to_string()]
        };
    }
    if let Some(l) = edits
        .language
        .as_deref()
        .map(str::trim)
        .filter(|l| valid_language(l))
    {
        doc.language = l.to_string();
    }
    match edits.cover {
        Some(None) => doc.cover = None,
        Some(Some(n)) if n < doc.assets.len() => doc.cover = Some(n),
        _ => {}
    }

    let mut ids: HashSet<String> = doc
        .blocks
        .iter()
        .filter_map(|b| match b {
            Block::Heading { id, .. } => Some(id.clone()),
            Block::Paragraph { id, .. } => id.clone(),
            _ => None,
        })
        .collect();
    let mut next = 0usize;
    let mut fresh_id = move |ids: &mut HashSet<String>| loop {
        next += 1;
        let id = format!("e{next}");
        if ids.insert(id.clone()) {
            return id;
        }
    };
    let mut changed = false;
    for &(index, kind) in &edits.kinds {
        let Some(block) = doc.blocks.get_mut(index) else {
            continue;
        };
        let replacement = match (&*block, kind) {
            (Block::Heading { level, inlines, id }, Kind::Heading(l))
                if *level != l.clamp(1, 6) =>
            {
                Some(Block::Heading {
                    level: l.clamp(1, 6),
                    inlines: inlines.clone(),
                    id: id.clone(),
                })
            }
            (Block::Heading { inlines, id, .. }, Kind::Text) => Some(Block::Paragraph {
                inlines: inlines.clone(),
                centered: false,
                id: Some(id.clone()),
            }),
            (Block::Paragraph { inlines, id, .. }, Kind::Heading(l)) => {
                let id = id.clone().unwrap_or_else(|| fresh_id(&mut ids));
                Some(Block::Heading {
                    level: l.clamp(1, 6),
                    inlines: inlines.clone(),
                    id,
                })
            }
            _ => None,
        };
        if let Some(r) = replacement {
            *block = r;
            changed = true;
        }
    }
    if changed {
        doc.toc = toc_from_headings(doc);
    }
}

/// A nested table of contents that follows the heading levels.
pub fn toc_from_headings(doc: &Document) -> Vec<TocEntry> {
    fn nest(items: &[(u8, String, String)], i: &mut usize, level: u8) -> Vec<TocEntry> {
        let mut out: Vec<TocEntry> = Vec::new();
        while *i < items.len() {
            let (l, title, id) = &items[*i];
            if *l < level {
                break;
            }
            if *l > level {
                let kids = nest(items, i, *l);
                match out.last_mut() {
                    Some(last) => last.children.extend(kids),
                    None => out.extend(kids),
                }
                continue;
            }
            out.push(TocEntry {
                title: title.clone(),
                target: id.clone(),
                children: vec![],
            });
            *i += 1;
        }
        out
    }
    let items: Vec<(u8, String, String)> = doc
        .blocks
        .iter()
        .filter_map(|b| match b {
            Block::Heading { level, id, .. } => Some((*level, b.text(), id.clone())),
            _ => None,
        })
        .collect();
    match items.iter().map(|i| i.0).min() {
        Some(top) => nest(&items, &mut 0, top),
        None => vec![],
    }
}

/// Standard base64, for `data:` addresses.
pub fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let n = (chunk[0] as u32) << 16
            | (*chunk.get(1).unwrap_or(&0) as u32) << 8
            | *chunk.get(2).unwrap_or(&0) as u32;
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 {
            T[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            T[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

/// A `data:` address for one picture of the document.
pub fn asset_data_url(doc: &Document, asset: usize) -> Option<String> {
    let a = doc.assets.get(asset)?;
    Some(format!("data:{};base64,{}", a.mime, base64(&a.data)))
}

/// The book's text as an HTML fragment for on-screen preview. Every block
/// carries its index in `data-b`; headings and paragraphs also carry
/// `data-kind` (`h1`..`h6` or `p`). Pictures are embedded until
/// `image_budget` bytes are used up; after that they become placeholders
/// (`<div class="figure more">`).
pub fn preview_html(doc: &Document, image_budget: usize) -> String {
    let mut out = String::new();
    let mut spent = 0usize;
    for (n, b) in doc.blocks.iter().enumerate() {
        match b {
            Block::Heading {
                level, inlines: i, ..
            } => {
                let l = (*level).clamp(1, 6);
                let _ = writeln!(
                    out,
                    "<h{l} data-b=\"{n}\" data-kind=\"h{l}\">{}</h{l}>",
                    inlines(i)
                );
            }
            Block::Paragraph {
                inlines: i,
                centered,
                ..
            } => {
                let class = if *centered { " class=\"center\"" } else { "" };
                let _ = writeln!(
                    out,
                    "<p data-b=\"{n}\" data-kind=\"p\"{class}>{}</p>",
                    inlines(i)
                );
            }
            Block::List {
                ordered,
                start,
                items,
            } => {
                let tag = if *ordered { "ol" } else { "ul" };
                let start = if *ordered && *start != 1 {
                    format!(" start=\"{start}\"")
                } else {
                    String::new()
                };
                let _ = writeln!(out, "<{tag} data-b=\"{n}\"{start}>");
                for it in items {
                    let _ = writeln!(out, "<li>{}</li>", inlines(it));
                }
                let _ = writeln!(out, "</{tag}>");
            }
            Block::Code(c) => {
                let _ = writeln!(out, "<pre data-b=\"{n}\"><code>{}</code></pre>", esc(c));
            }
            Block::Table { header, rows } => {
                let attrs = format!(" data-b=\"{n}\"");
                out.push_str(&crate::epub::table_html(*header, rows, &attrs));
            }
            Block::Image { asset } => {
                let Some(a) = doc.assets.get(*asset) else {
                    continue;
                };
                if spent + a.data.len() <= image_budget {
                    spent += a.data.len();
                    let _ = writeln!(
                        out,
                        "<div class=\"figure\" data-b=\"{n}\"><img src=\"data:{};base64,{}\" alt=\"\"></div>",
                        a.mime,
                        base64(&a.data)
                    );
                } else {
                    let _ = writeln!(out, "<div class=\"figure more\" data-b=\"{n}\"></div>");
                }
            }
        }
    }
    if !doc.notes.is_empty() {
        out.push_str("<div class=\"notes\">\n");
        for note in &doc.notes {
            let _ = writeln!(
                out,
                "<p><sup>{}</sup> {}</p>",
                esc(&note.label),
                inlines(&note.inlines)
            );
        }
        out.push_str("</div>\n");
    }
    out
}
