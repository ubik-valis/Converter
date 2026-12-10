//! Layout analysis: raw positioned glyphs -> semantic document.
//!
//! The passes run in a fixed order: rows, running headers and footers,
//! column regions, paragraphs, joins across columns and pages, block
//! classification, table of contents.

pub mod geometry;
mod lang;
mod notes;
mod table;
pub mod text;

use crate::Options;
use crate::ir::{Asset, Block, Document, Inline, Note, TocEntry};
use crate::pdf::{RawDoc, RawOutline, RawPage, Role};
use crate::quality::{self, Facts, Issue};
use geometry::{Atom, AtomKind, Item, Line, Region, atoms_of, regions, rows};
use std::collections::HashMap;
use text::{
    Label, Vocabulary, ends_sentence, first_word_width, furniture_key, is_page_number, join_lines,
    line_inlines, line_text, list_label, match_key, mono_line_text, strip_prefix,
};

#[derive(Clone)]
struct PLine {
    line: Line,
    left: f32,
    right: f32,
    page: usize,
    /// The line runs to the right edge of a justified column, so it is very
    /// unlikely to be the last line of its paragraph.
    flush: bool,
}

struct Para {
    lines: Vec<PLine>,
    first_in_region: bool,
    last_in_region: bool,
    centered: bool,
}

impl Para {
    fn size(&self) -> f32 {
        let gs: Vec<geometry::G> = self
            .lines
            .iter()
            .flat_map(|l| l.line.gs.iter().cloned())
            .collect();
        geometry::dominant_size(&gs)
    }
    fn all(&self, f: impl Fn(&geometry::G) -> bool + Copy) -> bool {
        self.lines.iter().all(|l| l.line.all(f))
    }
    fn page(&self) -> usize {
        self.lines[0].page
    }
}

enum Unit {
    Para(Para),
    Image { asset: usize, page: usize },
    Table { table: usize, page: usize },
}

fn mode(values: impl Iterator<Item = (f32, usize)>, fallback: f32) -> f32 {
    let mut h: HashMap<i32, usize> = HashMap::new();
    for (v, w) in values {
        *h.entry((v * 2.0).round() as i32).or_default() += w;
    }
    h.into_iter()
        .max_by(|a, b| a.1.cmp(&b.1).then(b.0.cmp(&a.0)))
        .map(|(k, _)| k as f32 / 2.0)
        .unwrap_or(fallback)
}

fn mid(l: &Line) -> f32 {
    (l.x0 + l.x1) / 2.0
}

// ---------------------------------------------------------------------------
// Running headers, footers, page numbers
// ---------------------------------------------------------------------------

fn remove_furniture(pages: &mut [Vec<Line>], raw: &[RawPage], body: f32, tagged: bool) {
    struct Cand {
        page: usize,
        row: usize,
        top_zone: bool,
        base: f32,
        key: String,
        text: String,
        size: f32,
        isolated: bool,
        /// In the outermost strip of the page, where only page furniture lives.
        edge: bool,
        /// Left out of the tags of a tagged PDF, as page furniture is.
        untagged: bool,
    }
    let mut cands: Vec<Cand> = Vec::new();
    for (pi, rows) in pages.iter().enumerate() {
        let h = raw[pi].height;
        let mut order: Vec<usize> = (0..rows.len()).collect();
        order.sort_by(|a, b| rows[*a].base.total_cmp(&rows[*b].base));
        let n = order.len();
        for (rank, &ri) in order.iter().enumerate() {
            let r = &rows[ri];
            let top_zone = rank < 2 && r.bottom() < 0.15 * h;
            let bottom_zone = n - rank <= 2 && r.top() > 0.85 * h;
            if !top_zone && !bottom_zone {
                continue;
            }
            let nearest = rows
                .iter()
                .enumerate()
                .filter(|(j, _)| *j != ri)
                .map(|(_, o)| (o.base - r.base).abs())
                .fold(f32::MAX, f32::min);
            let text = line_text(r);
            cands.push(Cand {
                page: pi,
                row: ri,
                top_zone,
                base: r.base,
                key: furniture_key(&text),
                text,
                size: r.size,
                isolated: nearest > 2.0 * r.size.max(body),
                edge: r.bottom() < 0.06 * h || r.top() > 0.94 * h,
                untagged: tagged && r.all(|g| g.tag == 0),
            });
        }
    }
    let mut remove: Vec<(usize, usize)> = Vec::new();
    for c in &cands {
        if c.untagged {
            remove.push((c.page, c.row));
            continue;
        }
        if c.key.is_empty() {
            continue;
        }
        let repeats = cands
            .iter()
            .filter(|o| {
                o.page != c.page
                    && o.top_zone == c.top_zone
                    && o.key == c.key
                    && (o.base - c.base).abs() <= 4.0
            })
            .count();
        // A footnote can repeat from page to page ("1 Ibid."); it is not
        // furniture when the text of its page refers to it.
        let is_note = notes::label_of(&pages[c.page][c.row])
            .is_some_and(|(label, _)| notes::has_marker(&pages[c.page], &label));
        // A row of figures in columns is the first row of a table that
        // starts the page, not a running head, though with its digits
        // blanked it looks the same on every page.
        let row = &pages[c.page][c.row];
        let wide_gaps = row
            .gs
            .windows(2)
            .filter(|w| w[1].x - w[0].right() > 1.5 * w[0].size)
            .count();
        let numbers = c
            .text
            .split(|ch: char| !ch.is_ascii_digit())
            .filter(|n| !n.is_empty())
            .count();
        let tabular = wide_gaps >= 2 && numbers >= 3;
        let repeated = repeats >= 1 && c.size <= 1.05 * body && !is_note && !tabular;
        let page_number = is_page_number(&c.text) && c.isolated && c.size <= 1.05 * body;
        // Small print alone at the very edge of the page is furniture even
        // when nothing repeats, as on a one-page document.
        let marginal = c.edge && c.isolated && c.size <= 0.9 * body;
        if repeated || page_number || marginal {
            remove.push((c.page, c.row));
        }
    }
    remove.sort();
    remove.dedup();
    for (p, r) in remove.into_iter().rev() {
        pages[p].remove(r);
    }
}

// ---------------------------------------------------------------------------
// Paragraphs
// ---------------------------------------------------------------------------

struct Ctx {
    body: f32,
    /// Line pitch divided by font size for body text.
    ratio: f32,
    /// The whole document is set in a monospaced face (typewriter style).
    body_mono: bool,
    /// Lines are so far apart that a paragraph gap cannot be told from a
    /// line gap (double spacing, or a document of one-line paragraphs).
    loose: bool,
    /// The PDF's tags say where paragraphs begin and end.
    para_tags: bool,
}

fn breaks_paragraph(cur: &[PLine], l: &Line, right: f32, ctx: &Ctx) -> bool {
    let p = &cur.last().unwrap().line;
    if ctx.para_tags {
        let (a, b) = (p.tag(), l.tag());
        if a > 0 && b > 0 {
            return a != b;
        }
    }
    let em = l.size.max(p.size);
    if (l.size - p.size).abs() > 0.08 * em {
        return true;
    }
    let (pm, lm) = (p.all(|g| g.mono), l.all(|g| g.mono));
    if pm != lm {
        return true;
    }
    let lead = l.base - p.base;
    let pitch = ctx.ratio * l.size;
    if pm && lm && !ctx.body_mono {
        // Code: keep blank lines inside one block.
        return lead > 2.6 * pitch || lead <= 0.0;
    }
    if p.all(|g| g.bold) != l.all(|g| g.bold) {
        return true;
    }
    if lead > 1.25 * pitch || lead <= 0.0 {
        return true;
    }
    let short = right - p.x1 > first_word_width(l) + 0.35 * em;
    let ltext = line_text(l);
    // A list of references: "[7] ..." is followed by "[8] ...".
    let bracket = |t: &str| -> Option<u32> {
        let rest = t.strip_prefix('[')?;
        let (n, after) = rest.split_once(']')?;
        (n.len() <= 4 && after.starts_with(' ')).then(|| n.parse().ok())?
    };
    if let (Some(a), Some(b)) = (bracket(&line_text(&cur[0].line)), bracket(&ltext)) {
        if b == a + 1 {
            return true;
        }
    }
    if ctx.loose
        && ends_sentence(&line_text(p))
        && !ltext.chars().next().is_some_and(|c| c.is_lowercase())
    {
        return true;
    }
    match list_label(&ltext) {
        Some((Label::Bullet, _)) => return true,
        Some((Label::Number(n), _)) => {
            let first = line_text(&cur[0].line);
            let continues = matches!(list_label(&first), Some((Label::Number(k), _)) if k + 1 == n);
            let outdented = cur.len() > 1 && l.x0 < cur[1].line.x0 - 0.3 * em;
            if continues || short || outdented || lead > 1.1 * pitch {
                return true;
            }
        }
        None => {}
    }
    if (mid(p) - mid(l)).abs() <= 2.5 && (p.x0 - l.x0).abs() > 0.5 * em {
        // Centred lines belong together.
        return false;
    }
    if cur.len() == 1 {
        if l.x0 > p.x0 + 0.8 * em && list_label(&line_text(p)).is_none() {
            return true;
        }
    } else {
        let body_left = cur[1].line.x0;
        if (l.x0 - body_left).abs() > 0.8 * em {
            return true;
        }
    }
    short
}

fn is_centered(lines: &[PLine]) -> bool {
    if lines.len() >= 2 {
        let aligned = lines
            .windows(2)
            .all(|w| (mid(&w[0].line) - mid(&w[1].line)).abs() <= 2.5);
        let ragged = lines
            .windows(2)
            .any(|w| (w[0].line.x0 - w[1].line.x0).abs() > 0.5 * w[0].line.size);
        // An indented first line over lines that start at the margin is an
        // ordinary paragraph, however symmetric it happens to look.
        let paragraph_shape = lines[0].line.x0 - lines[0].left > 0.5 * lines[0].line.size
            && lines[1..].iter().all(|l| l.line.x0 - l.left < 0.5);
        aligned && ragged && !paragraph_shape
    } else {
        let l = &lines[0];
        let em = l.line.size;
        (mid(&l.line) - (l.left + l.right) / 2.0).abs() <= 2.5
            && l.line.x0 - l.left > em
            && l.right - l.line.x1 > em
    }
}

fn segment(region: Region, page: usize, ctx: &Ctx, out: &mut Vec<Unit>) {
    let start = out.len();
    // Column edges as seen by text of one size: a wide heading must not
    // make every body line look short.
    let sized: Vec<(f32, f32, f32)> = region
        .items
        .iter()
        .filter_map(|i| {
            if let Item::Line(l) = i {
                Some((l.size, l.x0, l.x1))
            } else {
                None
            }
        })
        .collect();
    let edges = |size: f32| -> (f32, f32) {
        let same = sized
            .iter()
            .filter(|(s, _, _)| (s - size).abs() <= 0.08 * size);
        let (l, r) = same.fold((f32::MAX, f32::MIN), |(l, r), (_, x0, x1)| {
            (l.min(*x0), r.max(*x1))
        });
        if l <= r {
            (l, r)
        } else {
            (region.left, region.right)
        }
    };
    let mut cur: Vec<PLine> = Vec::new();
    let flush = |cur: &mut Vec<PLine>, out: &mut Vec<Unit>| {
        if cur.is_empty() {
            return;
        }
        let lines = std::mem::take(cur);
        let centered = is_centered(&lines);
        out.push(Unit::Para(Para {
            lines,
            first_in_region: false,
            last_in_region: false,
            centered,
        }));
    };
    for item in region.items {
        match item {
            Item::Image(asset) => {
                flush(&mut cur, out);
                out.push(Unit::Image { asset, page });
            }
            Item::Table(table) => {
                flush(&mut cur, out);
                out.push(Unit::Table { table, page });
            }
            Item::Line(l) => {
                if !cur.is_empty() && breaks_paragraph(&cur, &l, cur.last().unwrap().right, ctx) {
                    flush(&mut cur, out);
                }
                let (left, right) = edges(l.size);
                let at_edge = sized
                    .iter()
                    .filter(|(s, _, x1)| (s - l.size).abs() <= 0.08 * l.size && *x1 >= right - 0.5)
                    .count();
                let flush = at_edge >= 4 && l.x1 >= right - 0.5;
                cur.push(PLine {
                    line: l,
                    left,
                    right,
                    page,
                    flush,
                });
            }
        }
    }
    flush(&mut cur, out);
    if let Some(Unit::Para(p)) = out.get_mut(start) {
        p.first_in_region = true;
    }
    if out.len() > start {
        if let Some(Unit::Para(p)) = out.last_mut() {
            p.last_in_region = true;
        }
    }
}

fn can_join(a: &Para, b: &Para, ctx: &Ctx, indent_style: bool) -> bool {
    let la = &a.lines.last().unwrap().line;
    let fb = &b.lines[0].line;
    if ctx.para_tags {
        let (ta, tb) = (la.tag(), fb.tag());
        if ta > 0 && tb > 0 {
            return ta == tb;
        }
    }
    let em = la.size.max(fb.size);
    if (la.size - fb.size).abs() > 0.08 * em {
        return false;
    }
    let (am, bm) = (a.all(|g| g.mono), b.all(|g| g.mono));
    if !ctx.body_mono {
        if am && bm {
            return true;
        }
        if am || bm {
            return false;
        }
    }
    if a.centered || b.centered {
        return false;
    }
    if a.all(|g| g.bold) || la.all(|g| g.bold) != fb.all(|g| g.bold) || la.size > 1.12 * ctx.body {
        return false;
    }
    let tb = line_text(fb);
    if list_label(&tb).is_some() {
        return false;
    }
    let right = a.lines.last().unwrap().right;
    if right - la.x1 > first_word_width(fb) + 0.35 * em {
        return false;
    }
    let ta = line_text(la);
    if ta.trim_end().ends_with(['-', '\u{2010}', '\u{ad}']) || !ends_sentence(&ta) {
        return true;
    }
    if tb.chars().next().is_some_and(|c| c.is_lowercase()) {
        return true;
    }
    if a.lines.last().unwrap().flush && b.lines.len() >= 2 && fb.x0 - b.lines[0].left < 0.5 {
        return true;
    }
    if indent_style {
        let indented = if b.lines.len() >= 2 {
            fb.x0 > b.lines[1].line.x0 + 0.8 * em
        } else {
            fb.x0 > b.lines[0].left + 0.8 * em
        };
        return !indented;
    }
    false
}

// ---------------------------------------------------------------------------
// Blocks
// ---------------------------------------------------------------------------

#[derive(PartialEq)]
enum Kind {
    Para,
    /// Heading with its size key (half points); 0 = bold at body size.
    Heading(i32),
    Code,
    Bullet,
    Number(u32),
    Image(usize),
    Table(usize),
}

struct Pre {
    kind: Kind,
    inlines: Vec<Inline>,
    code: String,
    page: usize,
    centered: bool,
    level: u8,
    id: Option<String>,
    /// Bytes of list label at the start of the text.
    label_len: usize,
    /// Heading level given by the PDF's tags; 0 = none.
    tag_level: u8,
}

fn plain(inlines: &[Inline]) -> String {
    inlines.iter().map(|i| i.text.as_str()).collect()
}

fn code_text(p: &Para, ctx: &Ctx) -> String {
    let left = p.lines.iter().map(|l| l.line.x0).fold(f32::MAX, f32::min);
    let mut pitch = f32::MAX;
    for w in p.lines.windows(2) {
        let d = w[1].line.base - w[0].line.base;
        if w[0].page == w[1].page && d > 0.5 * w[0].line.size {
            pitch = pitch.min(d);
        }
    }
    if pitch == f32::MAX {
        pitch = ctx.ratio * p.lines[0].line.size;
    }
    let mut out = String::new();
    for (i, l) in p.lines.iter().enumerate() {
        if i > 0 {
            out.push('\n');
            let prev = &p.lines[i - 1];
            let d = l.line.base - prev.line.base;
            if prev.page == l.page && d > 1.7 * pitch {
                let blanks = ((d / pitch).round() as i32 - 1).clamp(1, 3);
                for _ in 0..blanks {
                    out.push('\n');
                }
            }
        }
        out.push_str(mono_line_text(&l.line, left).trim_end());
    }
    out
}

fn fnv(data: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in data {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

fn clean_title(t: &str) -> Option<String> {
    let mut t = t.trim();
    for prefix in ["Microsoft Word - ", "Microsoft PowerPoint - "] {
        t = t.strip_prefix(prefix).unwrap_or(t);
    }
    let lower = t.to_lowercase();
    let junk = lower.is_empty()
        || lower == "untitled"
        || lower.starts_with("untitled-")
        || [
            ".doc", ".docx", ".pdf", ".tex", ".dvi", ".indd", ".qxd", ".odt",
        ]
        .iter()
        .any(|e| lower.ends_with(e));
    if junk { None } else { Some(t.to_string()) }
}

/// Turn the raw page model into a document.
/// Turn a page written right to left into its mirror image, so that
/// everything after this reads it from the left like any other page:
/// lines start at the left margin, paragraphs are ragged on the right,
/// the first table column is on the left.
fn mirror_rtl(raw: &mut RawDoc) {
    for page in &mut raw.pages {
        let letters = page.glyphs.iter().filter(|g| g.ch.is_alphabetic()).count();
        let rtl = page.glyphs.iter().filter(|g| lang::is_rtl(g.ch)).count();
        if rtl * 2 <= letters {
            continue;
        }
        let w = page.width;
        page.mirrored = true;
        // A ligature (lam with alef, most of all) is one drawn shape that
        // stands for two letters. They arrive in reading order, sharing
        // the shape's width half and half, while all else is in drawing
        // order: swap them so the flip below puts them right.
        for i in 1..page.glyphs.len() {
            let (a, b) = (&page.glyphs[i - 1], &page.glyphs[i]);
            if a.ch == '\u{644}'
                && "\u{627}\u{623}\u{625}\u{622}\u{645}\u{62d}\u{62c}\u{62e}\u{64a}\u{649}\u{647}"
                    .contains(b.ch)
                && a.w > 0.0
                && (a.w - b.w).abs() < 0.002
                && (a.x + a.w - b.x).abs() < 0.02
                && (a.base - b.base).abs() < 0.01
                // In a font whose letters are all one width this proves
                // nothing: the neighbours on the line must differ.
                && {
                    let near = |k: Option<usize>| {
                        k.and_then(|k| page.glyphs.get(k))
                            .filter(|n| (n.base - a.base).abs() < 0.01)
                            .map(|n| (n.w - a.w).abs() > 0.002)
                    };
                    let (before, after) = (near(i.checked_sub(2)), near(Some(i + 1)));
                    (before.is_some() || after.is_some())
                        && before.unwrap_or(true)
                        && after.unwrap_or(true)
                }
            {
                let (ca, cb) = (a.ch, b.ch);
                page.glyphs[i - 1].ch = cb;
                page.glyphs[i].ch = ca;
            }
        }
        for g in &mut page.glyphs {
            g.x = w - g.x - g.w.max(0.0);
        }
        for i in &mut page.images {
            i.x = w - i.x - i.w;
        }
        for r in &mut page.rules {
            (r.x0, r.x1) = (w - r.x1, w - r.x0);
        }
    }
}

pub fn analyze(mut raw: RawDoc, opts: &Options) -> (Document, Vec<Issue>) {
    mirror_rtl(&mut raw);
    let mut warnings: Vec<Issue> = raw
        .warnings
        .iter()
        .map(|w| Issue::check("pdf", w.clone()))
        .collect();
    let n_pages = raw.pages.len();

    // --- rows, body font ---------------------------------------------------
    let mut page_rows: Vec<Vec<Line>> = raw.pages.iter().map(rows).collect();
    let body = mode(
        page_rows.iter().flatten().map(|r| (r.size, r.gs.len())),
        10.0,
    )
    .max(1.0);
    let (mono_n, all_n) = page_rows
        .iter()
        .flatten()
        .flat_map(|r| r.gs.iter())
        .fold((0usize, 0usize), |(m, a), g| (m + g.mono as usize, a + 1));
    let body_mono = all_n > 0 && mono_n * 10 > all_n * 6;

    let (mut bad, mut total_chars) = (0usize, 0usize);
    for g in page_rows.iter().flatten().flat_map(|r| r.gs.iter()) {
        total_chars += 1;
        if crate::pdf::undecodable(g.ch) {
            bad += 1;
        }
    }

    // --- tags ----------------------------------------------------------------
    let roles = &raw.tags;
    let role_of = |tag: u32| roles.get((tag as usize).wrapping_sub(1)).copied();
    let mut lines_per_tag: HashMap<u32, usize> = HashMap::new();
    for r in page_rows.iter().flatten() {
        let t = r.tag();
        if t > 0 {
            *lines_per_tag.entry(t).or_default() += 1;
        }
    }
    let heading_tags = lines_per_tag
        .keys()
        .any(|t| matches!(role_of(*t), Some(Role::Heading(_))));
    // A producer that tags every line as a paragraph of its own says
    // nothing about paragraphs.
    let (mut text_blocks, mut long_blocks) = (0usize, 0usize);
    for (t, n) in &lines_per_tag {
        if matches!(role_of(*t), Some(Role::Para | Role::ListItem)) {
            text_blocks += 1;
            long_blocks += (*n >= 2) as usize;
        }
    }
    let para_tags = long_blocks * 10 >= text_blocks.max(1);

    remove_furniture(&mut page_rows, &raw.pages, body, !roles.is_empty());
    let source_letters = page_rows
        .iter()
        .flatten()
        .flat_map(|r| r.gs.iter())
        .filter(|g| g.ch.is_alphanumeric())
        .count();

    // --- images ------------------------------------------------------------
    let mut assets: Vec<Asset> = Vec::new();
    let mut by_hash: HashMap<(u64, usize), usize> = HashMap::new();
    let mut pages_per_asset: HashMap<usize, usize> = HashMap::new();
    let mut page_images: Vec<Vec<(usize, f32, f32, f32, f32)>> = Vec::new();
    let mut full_page_images = 0usize;
    for (pi, p) in raw.pages.iter().enumerate() {
        let glyphs: usize = page_rows[pi].iter().map(|r| r.gs.len()).sum();
        let mut list: Vec<(usize, f32, f32, f32, f32)> = Vec::new();
        let mut seen: Vec<usize> = Vec::new();
        for img in &p.images {
            if img.w < 12.0 || img.h < 12.0 {
                continue;
            }
            let key = (fnv(&img.data), img.data.len());
            let idx = *by_hash.entry(key).or_insert_with(|| {
                assets.push(Asset {
                    data: img.data.clone(),
                    mime: img.mime,
                    width: img.px_w,
                    height: img.px_h,
                    alt: img.alt.clone(),
                });
                assets.len() - 1
            });
            if !seen.contains(&idx) {
                seen.push(idx);
                *pages_per_asset.entry(idx).or_default() += 1;
            }
            let covers = (img.w * img.h) / (p.width * p.height).max(1.0);
            if covers >= 0.85 {
                full_page_images += 1;
                if glyphs >= 50 {
                    // Scan with a text layer, or a page background.
                    continue;
                }
            }
            list.push((idx, img.x, img.y, img.w, img.h));
        }
        page_images.push(list);
    }
    // The same picture on many pages is a logo or decoration.
    let repeated: Vec<usize> = pages_per_asset
        .iter()
        .filter(|(_, n)| n_pages >= 4 && **n >= 3 && **n * 5 >= n_pages * 2)
        .map(|(a, _)| *a)
        .collect();

    // --- tables ------------------------------------------------------------
    let mut tables: Vec<table::Found> = Vec::new();
    let mut page_tables: Vec<Vec<usize>> = Vec::new();
    for (pi, rows) in page_rows.iter_mut().enumerate() {
        let mut here = Vec::new();
        for found in table::detect(rows, &raw.pages[pi].rules, body) {
            here.push(tables.len());
            tables.push(found);
        }
        page_tables.push(here);
    }
    // Pages whose drawn shapes are explained neither by a table (cell
    // shading) nor by being a handful of boxes and backgrounds.
    let drawing_pages: Vec<usize> = raw
        .pages
        .iter()
        .enumerate()
        .filter(|(pi, p)| p.shapes >= 40 && page_tables[*pi].is_empty())
        .map(|(pi, _)| pi + 1)
        .collect();

    // --- regions -----------------------------------------------------------
    let mut page_regions: Vec<Vec<Region>> = Vec::new();
    for (pi, rows) in page_rows.into_iter().enumerate() {
        let mut atoms: Vec<Atom> = rows.into_iter().flat_map(atoms_of).collect();
        for &t in &page_tables[pi] {
            let f = &tables[t];
            atoms.push(Atom {
                x0: f.x0,
                x1: f.x1,
                top: f.top,
                bottom: f.bottom,
                kind: AtomKind::Table(t),
            });
        }
        for (idx, x, y, w, h) in &page_images[pi] {
            if repeated.contains(idx) {
                continue;
            }
            atoms.push(Atom {
                x0: *x,
                x1: x + w,
                top: *y,
                bottom: y + h,
                kind: AtomKind::Image(*idx),
            });
        }
        page_regions.push(regions(atoms, body));
    }

    // --- line pitch and vocabulary ----------------------------------------
    let mut vocab = Vocabulary::default();
    let mut pitches: Vec<(f32, usize)> = Vec::new();
    for region in page_regions.iter().flatten() {
        let mut prev: Option<&Line> = None;
        for item in &region.items {
            match item {
                Item::Line(l) => {
                    vocab.add_line(&line_text(l));
                    if let Some(p) = prev {
                        let d = l.base - p.base;
                        let same = (l.size - body).abs() < 0.06 * body
                            && (p.size - body).abs() < 0.06 * body;
                        if same && d > 0.8 * body && d < 2.2 * body {
                            pitches.push((d, 1));
                        }
                    }
                    prev = Some(l);
                }
                Item::Image(_) | Item::Table(_) => prev = None,
            }
        }
    }
    let pitch = mode(pitches.into_iter(), 1.2 * body);
    let ratio = (pitch / body).clamp(0.9, 2.5);
    let ctx = Ctx {
        body,
        ratio,
        body_mono,
        loose: ratio > 1.65,
        para_tags,
    };

    // --- paragraphs --------------------------------------------------------
    let mut units: Vec<Unit> = Vec::new();
    let mut unit_regions: Vec<(usize, usize, usize)> = Vec::new();
    for (pi, regions) in page_regions.into_iter().enumerate() {
        for region in regions {
            let start = units.len();
            segment(region, pi, &ctx, &mut units);
            unit_regions.push((start, units.len(), pi));
        }
    }

    // --- footnotes ---------------------------------------------------------
    let notes: Vec<Note> = notes::extract(&mut units, &unit_regions, body)
        .into_iter()
        .map(|f| {
            let lines: Vec<Vec<Inline>> = f.lines.iter().map(line_inlines).collect();
            Note {
                id: format!("fn{}", f.num),
                label: f.label,
                inlines: join_lines(&lines, &vocab),
            }
        })
        .collect();
    let (mut indented, mut starts) = (0usize, 0usize);
    for u in &units {
        if let Unit::Para(p) = u {
            if p.lines.len() >= 2 && !p.first_in_region && !p.all(|g| g.mono) {
                starts += 1;
                if p.lines[0].line.x0 > p.lines[1].line.x0 + 0.8 * p.lines[0].line.size {
                    indented += 1;
                }
            }
        }
    }
    let indent_style = starts >= 2 && indented * 2 > starts;

    let mut joined: Vec<Unit> = Vec::new();
    for u in units {
        if let (Some(Unit::Para(a)), Unit::Para(b)) = (joined.last_mut(), &u) {
            if a.last_in_region && b.first_in_region && can_join(a, b, &ctx, indent_style) {
                let Unit::Para(b) = u else { unreachable!() };
                a.lines.extend(b.lines);
                a.last_in_region = b.last_in_region;
                continue;
            }
        }
        joined.push(u);
    }

    // --- classify ----------------------------------------------------------
    let mut pres: Vec<Pre> = Vec::new();
    for u in joined {
        match u {
            Unit::Table { table, page } => {
                // A table that runs on over the page break is one table.
                if let Some(Pre {
                    kind: Kind::Table(prev),
                    page: prev_page,
                    ..
                }) = pres.last()
                {
                    let (prev, prev_page) = (*prev, *prev_page);
                    let (a, b) = (&tables[prev], &tables[table]);
                    let cols = |t: &table::Found| t.cells.first().map_or(0, |r| r.len());
                    let same_place = (a.x0 - b.x0).abs() < 0.03 * (a.x1 - a.x0)
                        && (a.x1 - b.x1).abs() < 0.03 * (a.x1 - a.x0);
                    let text =
                        |r: &Vec<Vec<Inline>>| r.iter().map(|c| plain(c)).collect::<Vec<_>>();
                    // The column headings are often printed again.
                    let repeated = a.header && text(&a.cells[0]) == text(&b.cells[0]);
                    if page == prev_page + 1
                        && cols(a) == cols(b)
                        && cols(a) > 0
                        && same_place
                        && (repeated || !b.header || !a.header)
                    {
                        let mut more = tables[table].cells.clone();
                        if repeated {
                            more.remove(0);
                        }
                        tables[prev].cells.extend(more);
                        continue;
                    }
                }
                pres.push(Pre {
                    kind: Kind::Table(table),
                    inlines: vec![],
                    code: String::new(),
                    page,
                    centered: false,
                    level: 0,
                    id: None,
                    label_len: 0,
                    tag_level: 0,
                })
            }
            Unit::Image { asset, page } => pres.push(Pre {
                kind: Kind::Image(asset),
                inlines: vec![],
                code: String::new(),
                page,
                centered: false,
                level: 0,
                id: None,
                label_len: 0,
                tag_level: 0,
            }),
            Unit::Para(p) => {
                let page = p.page();
                let size = p.size();
                if p.all(|g| g.mono) && !body_mono {
                    // Adjacent code paragraphs form one block.
                    let code = code_text(&p, &ctx);
                    if let Some(last) = pres.last_mut() {
                        if last.kind == Kind::Code {
                            last.code.push_str("\n\n");
                            last.code.push_str(&code);
                            continue;
                        }
                    }
                    pres.push(Pre {
                        kind: Kind::Code,
                        inlines: vec![],
                        code,
                        page,
                        centered: false,
                        level: 0,
                        id: None,
                        label_len: 0,
                        tag_level: 0,
                    });
                    continue;
                }
                let lines: Vec<Vec<Inline>> =
                    p.lines.iter().map(|l| line_inlines(&l.line)).collect();
                let mut inlines = join_lines(&lines, &vocab);
                if inlines.is_empty() {
                    continue;
                }
                let text = plain(&inlines);
                let n_chars = text.chars().count();
                let has_letter = text.chars().any(|c| c.is_alphabetic());
                let all_bold = p.all(|g| g.bold);
                // Tags decide what is a heading when the PDF has them.
                let role = role_of(p.lines[0].line.tag());
                let tag_head = match role {
                    Some(Role::Heading(l)) if has_letter && n_chars <= 400 => Some(l),
                    _ => None,
                };
                let tagged_text = heading_tags && role.is_some();
                let big = !tagged_text
                    && size >= 1.12 * body
                    && p.lines.len() <= 4
                    && n_chars <= 300
                    && has_letter;
                let bold_head = !tagged_text
                    && all_bold
                    && size >= 0.95 * body
                    && p.lines.len() <= 2
                    && n_chars <= 120
                    && has_letter
                    && !text.ends_with(['.', ',', ';']);
                let mut kind = Kind::Para;
                let mut label_len = 0;
                if tag_head.is_some() || big {
                    kind = Kind::Heading((size * 2.0).round() as i32);
                } else if bold_head {
                    kind = Kind::Heading(0);
                } else if let Some((label, len)) = list_label(&text) {
                    label_len = len;
                    kind = match label {
                        Label::Bullet => Kind::Bullet,
                        Label::Number(n) => Kind::Number(n),
                    };
                }
                if matches!(kind, Kind::Heading(_)) {
                    for i in inlines.iter_mut() {
                        i.bold = false;
                    }
                    inlines = text::finish(inlines);
                }
                pres.push(Pre {
                    kind,
                    inlines,
                    code: String::new(),
                    page,
                    centered: p.centered,
                    level: 0,
                    id: None,
                    label_len,
                    tag_level: tag_head.unwrap_or(0),
                });
            }
        }
    }

    // --- heading levels ----------------------------------------------------
    let mut sizes: Vec<i32> = pres
        .iter()
        .filter_map(|p| match p.kind {
            Kind::Heading(k) if k > 0 && p.tag_level == 0 => Some(k),
            _ => None,
        })
        .collect();
    sizes.sort_by(|a, b| b.cmp(a));
    sizes.dedup();
    for p in pres.iter_mut() {
        if let Kind::Heading(k) = p.kind {
            let lvl = if p.tag_level > 0 {
                p.tag_level as usize
            } else if k > 0 {
                sizes.iter().position(|s| *s == k).unwrap() + 1
            } else {
                sizes.len() + 1
            };
            p.level = lvl.min(6) as u8;
        }
    }

    // --- bookmarks -> headings and table of contents ------------------------
    let mut next_para_id = 0usize;
    fn resolve(
        entries: &[RawOutline],
        depth: u8,
        pres: &mut [Pre],
        next_para_id: &mut usize,
    ) -> Vec<TocEntry> {
        let mut out = Vec::new();
        for e in entries {
            let children = resolve(&e.children, depth + 1, pres, next_para_id);
            let key = match_key(&e.title);
            let on_page =
                |p: &Pre, page: usize| p.page == page || p.page + 1 == page || p.page == page + 1;
            let mut target: Option<usize> = None;
            if !key.is_empty() {
                let matches = |p: &Pre| {
                    let k = match_key(&plain(&p.inlines));
                    k == key
                        || (key.len() >= 6
                            && k.len() <= 3 * key.len()
                            && (k.ends_with(&key) || k.starts_with(&key)))
                };
                let text_kind = |p: &Pre| matches!(p.kind, Kind::Heading(_) | Kind::Para);
                target = pres.iter().position(|p| {
                    text_kind(p)
                        && e.page.is_none_or(|pg| on_page(p, pg))
                        && p.id.is_none()
                        && matches(p)
                });
            }
            if let Some(t) = target {
                let p = &mut pres[t];
                if !matches!(p.kind, Kind::Heading(_)) {
                    p.kind = Kind::Heading(0);
                    for i in p.inlines.iter_mut() {
                        i.bold = false;
                    }
                }
                if p.tag_level == 0 {
                    p.level = (depth + 1).min(6);
                }
            } else if let Some(pg) = e.page {
                target = pres
                    .iter()
                    .position(|p| p.page >= pg && !matches!(p.kind, Kind::Image(_)));
            }
            match target {
                Some(t) => {
                    let p = &mut pres[t];
                    if p.id.is_none() {
                        *next_para_id += 1;
                        p.id = Some(format!("b{}", *next_para_id));
                    }
                    let title = if e.title.is_empty() {
                        plain(&p.inlines)
                    } else {
                        e.title.clone()
                    };
                    out.push(TocEntry {
                        title,
                        target: p.id.clone().unwrap(),
                        children,
                    });
                }
                None => out.extend(children),
            }
        }
        out
    }
    let mut toc = resolve(&raw.outline, 0, &mut pres, &mut next_para_id);

    for p in pres.iter_mut() {
        if matches!(p.kind, Kind::Heading(_)) && p.id.is_none() {
            next_para_id += 1;
            p.id = Some(format!("b{next_para_id}"));
        }
    }
    if toc.is_empty() {
        // No bookmarks: build the contents from the headings.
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
        let items: Vec<(u8, String, String)> = pres
            .iter()
            .filter(|p| matches!(p.kind, Kind::Heading(_)))
            .map(|p| (p.level, plain(&p.inlines), p.id.clone().unwrap()))
            .collect();
        if let Some(top) = items.iter().map(|i| i.0).min() {
            toc = nest(&items, &mut 0, top);
        }
    }

    // --- title, language, cover ---------------------------------------------
    let first_heading = pres
        .iter()
        .filter(|p| matches!(p.kind, Kind::Heading(_)) && p.page <= 1)
        .min_by_key(|p| p.level)
        .map(|p| plain(&p.inlines));
    let title = opts
        .title
        .clone()
        .or_else(|| raw.title.as_deref().and_then(clean_title))
        .or(first_heading)
        .or_else(|| opts.fallback_title.clone())
        .unwrap_or_else(|| "Untitled".to_string());
    let authors: Vec<String> = match opts.author.clone().or(raw.author.clone()) {
        Some(a) if !a.trim().is_empty() => vec![a.trim().to_string()],
        _ => vec![],
    };
    let all_text: String = pres
        .iter()
        .map(|p| plain(&p.inlines))
        .collect::<Vec<_>>()
        .join(" ");
    let language = opts
        .language
        .clone()
        .or(raw.language.clone())
        .or_else(|| lang::guess(&all_text).map(|s| s.to_string()))
        .unwrap_or_else(|| "und".to_string());
    let cover = match pres.first() {
        Some(Pre {
            kind: Kind::Image(a),
            page: 0,
            ..
        }) if !pres.iter().skip(1).any(|p| p.page == 0) => {
            let asset = &assets[*a];
            if asset.width >= 300 && asset.height >= 300 {
                Some(*a)
            } else {
                None
            }
        }
        _ => None,
    };

    // --- blocks ---------------------------------------------------------------
    let mut blocks: Vec<Block> = Vec::new();
    let mut i = 0;
    while i < pres.len() {
        let p = &pres[i];
        match &p.kind {
            Kind::Image(a) => blocks.push(Block::Image { asset: *a }),
            Kind::Table(t) => blocks.push(Block::Table {
                header: tables[*t].header,
                rows: tables[*t].cells.clone(),
            }),
            Kind::Code => blocks.push(Block::Code(p.code.clone())),
            Kind::Heading(_) => blocks.push(Block::Heading {
                level: p.level.max(1),
                inlines: p.inlines.clone(),
                id: p.id.clone().unwrap(),
            }),
            Kind::Para => blocks.push(Block::Paragraph {
                inlines: p.inlines.clone(),
                centered: p.centered,
                id: p.id.clone(),
            }),
            Kind::Bullet => {
                let mut items = Vec::new();
                while i < pres.len() && pres[i].kind == Kind::Bullet && pres[i].id.is_none() {
                    items.push(text::finish(strip_prefix(
                        pres[i].inlines.clone(),
                        pres[i].label_len,
                    )));
                    i += 1;
                }
                if items.is_empty() {
                    blocks.push(Block::Paragraph {
                        inlines: p.inlines.clone(),
                        centered: false,
                        id: p.id.clone(),
                    });
                    i += 1;
                } else {
                    blocks.push(Block::List {
                        ordered: false,
                        start: 1,
                        items,
                    });
                }
                continue;
            }
            Kind::Number(n) => {
                let mut j = i;
                let mut expect = *n;
                while j < pres.len() && pres[j].kind == Kind::Number(expect) && pres[j].id.is_none()
                {
                    j += 1;
                    expect += 1;
                }
                if j - i >= 2 {
                    let items = (i..j)
                        .map(|k| {
                            text::finish(strip_prefix(pres[k].inlines.clone(), pres[k].label_len))
                        })
                        .collect();
                    blocks.push(Block::List {
                        ordered: true,
                        start: *n,
                        items,
                    });
                    i = j;
                    continue;
                }
                blocks.push(Block::Paragraph {
                    inlines: p.inlines.clone(),
                    centered: false,
                    id: p.id.clone(),
                });
            }
        }
        i += 1;
    }

    // --- problems ------------------------------------------------------------
    let text_chars: usize = blocks.iter().map(|b| b.text().chars().count()).sum();
    if text_chars < 20 * n_pages && full_page_images * 2 >= n_pages {
        warnings.push(Issue::poor(
            "scan",
            "This PDF looks like a scan without a text layer, and no text could be read from it, so the pages are kept as images.",
        ));
    } else if text_chars == 0 {
        warnings.push(Issue::poor("no-text", "No text was found in this PDF."));
    }
    if raw.redrawn_pages > 0 {
        let n = raw.redrawn_pages;
        warnings.push(Issue::check(
            "redrawn",
            format!(
                "The text of {} page{} could not be decoded, so {} read from {} picture by automatic text recognition on this computer. Expect some misread words, and no bold or italic.",
                n,
                if n == 1 { "" } else { "s" },
                if n == 1 { "it was" } else { "they were" },
                if n == 1 { "its" } else { "their" },
            ),
        ));
    }
    if raw.recognized_pages > raw.redrawn_pages {
        let n = raw.recognized_pages - raw.redrawn_pages;
        warnings.push(Issue::check(
            "recognized",
            format!(
                "{} scanned page{} read by automatic text recognition on this computer. Expect some misread words.",
                n,
                if n == 1 { " was" } else { "s were" }
            ),
        ));
    }
    if raw.unsure_pages > 0 {
        let n = raw.unsure_pages;
        let message = format!(
            "On {} scanned page{} the text recognition was not sure of what it read. Expect many mistakes there.",
            n,
            if n == 1 { "" } else { "s" }
        );
        warnings.push(if n * 2 > raw.recognized_pages {
            Issue::poor("recognized-unsure", message)
        } else {
            Issue::check("recognized-unsure", message)
        });
    }
    if bad > 0 {
        if bad * 3 > total_chars {
            warnings.push(Issue::poor(
                "undecodable",
                "Most of the text in this PDF cannot be decoded (its fonts carry no character mapping). The result will be unreadable.",
            ));
        } else {
            warnings.push(Issue::check(
                "undecodable",
                format!("{bad} characters could not be decoded and may show as symbols."),
            ));
        }
    }

    let doc = Document {
        title,
        authors,
        language,
        description: raw.subject.clone(),
        blocks,
        assets,
        toc,
        cover,
        notes,
    };
    warnings.extend(quality::assess(
        &doc,
        &Facts {
            pages: n_pages,
            source_letters,
            drawing_pages,
        },
    ));
    (doc, warnings)
}
