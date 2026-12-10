//! Test-only typesetter: lays logical blocks out onto pages, so every
//! generated PDF comes with a known ground truth.

use super::pdfgen::*;

pub const SHY: char = '\u{ad}';

#[derive(Clone, Debug)]
pub struct Span {
    pub style: Style,
    pub text: String,
    pub sup: bool,
}

pub fn r(t: &str) -> Span {
    Span {
        style: Style::Regular,
        text: t.into(),
        sup: false,
    }
}
pub fn b(t: &str) -> Span {
    Span {
        style: Style::Bold,
        text: t.into(),
        sup: false,
    }
}
pub fn i(t: &str) -> Span {
    Span {
        style: Style::Italic,
        text: t.into(),
        sup: false,
    }
}
pub fn m(t: &str) -> Span {
    Span {
        style: Style::Mono,
        text: t.into(),
        sup: false,
    }
}
pub fn sup(t: &str) -> Span {
    Span {
        style: Style::Regular,
        text: t.into(),
        sup: true,
    }
}

#[derive(Clone, Debug)]
pub enum Block {
    /// Full-width title above the columns (only at the top of a page).
    Title(String),
    Heading(u8, String),
    Para(Vec<Span>),
    Bullet(Vec<Span>),
    Numbered(u32, Vec<Span>),
    Code(Vec<String>),
    Image {
        img: usize,
        w: f32,
        h: f32,
    },
    Centered(String, f32, Style),
    /// Rows of cells (a line break inside a cell starts a new line in it),
    /// column widths in points, drawn lines, bold first row.
    Table(Vec<Vec<String>>, Vec<f32>, TableLines, bool),
    /// A block whose tag in a tagged PDF differs from what it looks like.
    Tagged(&'static str, Box<Block>),
    /// Footnotes at the foot of the current column: marker and text. The
    /// flow moves on to the next column afterwards.
    Footnotes(Vec<(String, String)>, NoteMarks),
    PageBreak,
}

/// How a footnote's marker is set in front of its text.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum NoteMarks {
    /// Small and raised, as in the running text.
    Raised,
    /// `1. Text`
    Dotted,
    /// `1 Text`
    Plain,
}

pub fn notes(items: &[(&str, &str)], marks: NoteMarks) -> Block {
    Block::Footnotes(
        items
            .iter()
            .map(|(l, t)| (l.to_string(), t.to_string()))
            .collect(),
        marks,
    )
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TableLines {
    None,
    /// Above, under the first row, and below.
    Horizontal,
    Grid,
}

pub fn table(rows: &[&[&str]], widths: &[f32], lines: TableLines, bold_header: bool) -> Block {
    Block::Table(
        rows.iter()
            .map(|r| r.iter().map(|c| c.to_string()).collect())
            .collect(),
        widths.to_vec(),
        lines,
        bold_header,
    )
}

pub fn para(t: &str) -> Block {
    Block::Para(vec![r(t)])
}

#[derive(Clone, Debug)]
pub struct PageStyle {
    pub w: f32,
    pub h: f32,
    pub margin_l: f32,
    pub margin_r: f32,
    pub margin_t: f32,
    pub margin_b: f32,
    pub columns: usize,
    pub gutter: f32,
    /// `{n}` is replaced by the page number.
    pub header: Option<String>,
    pub footer: Option<String>,
    pub body_size: f32,
    pub leading: f32,
    pub justify: bool,
    pub hyphenate: bool,
    pub para_indent: f32,
    pub para_gap: f32,
}

impl Default for PageStyle {
    fn default() -> Self {
        PageStyle {
            w: 595.0,
            h: 842.0,
            margin_l: 72.0,
            margin_r: 72.0,
            margin_t: 72.0,
            margin_b: 72.0,
            columns: 1,
            gutter: 24.0,
            header: None,
            footer: None,
            body_size: 11.0,
            leading: 14.0,
            justify: true,
            hyphenate: true,
            para_indent: 0.0,
            para_gap: 8.0,
        }
    }
}

#[derive(Clone, Debug)]
pub struct HeadingPos {
    pub level: u8,
    pub title: String,
    pub page: usize,
    pub y: f32,
}

type Ch = (char, Style, bool);

fn chars_of(spans: &[Span]) -> Vec<Ch> {
    spans
        .iter()
        .flat_map(|s| s.text.chars().map(move |c| (c, s.style, s.sup)))
        .collect()
}

fn ch_w(c: &Ch, size: f32) -> f32 {
    char_w(c.0, c.1) * size * if c.2 { 0.65 } else { 1.0 } / 1000.0
}

fn word_w(w: &[Ch], size: f32) -> f32 {
    w.iter().filter(|c| c.0 != SHY).map(|c| ch_w(c, size)).sum()
}

struct Flow<'a> {
    st: &'a PageStyle,
    pages: Vec<Page>,
    col: usize,
    y: f32,
    col_top: f32,
    after_heading: bool,
    headings: Vec<HeadingPos>,
    /// Write tags (a structure tree) for what is typeset.
    tagging: bool,
    tags: Vec<TagElem>,
    open: Option<usize>,
    next_mcid: u32,
}

impl Flow<'_> {
    fn mark(&mut self, idx: usize) {
        let page = self.pages.len() - 1;
        let mcid = self.next_mcid;
        self.next_mcid += 1;
        self.tags[idx].mcs.push((page, mcid));
        let role = self.tags[idx].role.clone();
        self.push(Item::Raw(format!("/{role} <</MCID {mcid}>> BDC")));
    }
    fn open_tag(&mut self, role: &str, alt: Option<String>) {
        if !self.tagging || self.open.is_some() {
            return;
        }
        self.tags.push(TagElem {
            role: role.to_string(),
            alt,
            mcs: vec![],
        });
        let idx = self.tags.len() - 1;
        self.open = Some(idx);
        self.mark(idx);
    }
    fn close_tag(&mut self) {
        if self.open.take().is_some() {
            self.push(Item::Raw("EMC".into()));
        }
    }
    fn col_w(&self) -> f32 {
        let st = self.st;
        (st.w - st.margin_l - st.margin_r - st.gutter * (st.columns as f32 - 1.0))
            / st.columns as f32
    }
    fn left(&self) -> f32 {
        self.st.margin_l + self.col as f32 * (self.col_w() + self.st.gutter)
    }
    fn new_page(&mut self) {
        let st = self.st;
        // An element that runs on gets a new piece of marked content.
        let running = self.open;
        if running.is_some() && !self.pages.is_empty() {
            self.push(Item::Raw("EMC".into()));
        }
        self.next_mcid = 0;
        let artifact = |page: &mut Page, on: bool| {
            if self.tagging {
                let op = if on { "/Artifact BMC" } else { "EMC" };
                page.items.push(Item::Raw(op.into()));
            }
        };
        let mut page = Page {
            w: st.w,
            h: st.h,
            items: vec![],
        };
        let n = self.pages.len() + 1;
        if let Some(h) = &st.header {
            artifact(&mut page, true);
            page.items.push(Item::Line(LineItem {
                x: st.margin_l,
                y: st.h - st.margin_t * 0.5,
                size: 9.0,
                word_space: 0.0,
                segs: vec![Seg::new(Style::Italic, h.replace("{n}", &n.to_string()))],
            }));
            artifact(&mut page, false);
        }
        if let Some(f) = &st.footer {
            let t = f.replace("{n}", &n.to_string());
            let tw = text_w(&t, Style::Regular, 9.0);
            page.items.push(Item::Line(LineItem {
                x: (st.w - tw) / 2.0,
                y: st.margin_b * 0.5,
                size: 9.0,
                word_space: 0.0,
                segs: vec![Seg::new(Style::Regular, t)],
            }));
            artifact(&mut page, false);
        }
        self.pages.push(page);
        self.col = 0;
        self.col_top = st.h - st.margin_t;
        self.y = self.col_top;
        if let Some(idx) = running {
            self.mark(idx);
        }
    }
    fn next_col(&mut self) {
        if self.col + 1 < self.st.columns {
            self.col += 1;
            self.y = self.col_top;
        } else {
            self.new_page();
        }
    }
    fn at_top(&self) -> bool {
        (self.y - self.col_top).abs() < 0.01
    }
    /// Reserve `h` points; returns the top y of the reserved area.
    fn take(&mut self, h: f32) -> f32 {
        if self.y - h < self.st.margin_b && !self.at_top() {
            self.next_col();
        }
        let top = self.y;
        self.y -= h;
        top
    }
    fn gap(&mut self, h: f32) {
        if !self.at_top() {
            self.y -= h;
        }
    }
    fn push(&mut self, item: Item) {
        self.pages.last_mut().unwrap().items.push(item);
    }

    /// Break `spans` into lines and place them. Returns nothing; lines go
    /// straight onto pages.
    #[allow(clippy::too_many_arguments)]
    fn text(
        &mut self,
        spans: &[Span],
        size: f32,
        leading: f32,
        x_off: f32,
        first_indent: f32,
        justify: bool,
        centered: bool,
        full_width: bool,
    ) {
        let st = self.st;
        let chars = chars_of(spans);
        let mut queue: std::collections::VecDeque<Vec<Ch>> = chars
            .split(|c| c.0 == ' ')
            .filter(|w| !w.is_empty())
            .map(|w| w.to_vec())
            .collect();
        let space = char_w(' ', Style::Regular) * size / 1000.0;
        let total_w = if full_width {
            st.w - st.margin_l - st.margin_r
        } else {
            self.col_w()
        };
        let mut first = true;
        while !queue.is_empty() {
            let indent = if first { first_indent } else { 0.0 };
            let avail = total_w - x_off - indent;
            let mut line: Vec<Vec<Ch>> = Vec::new();
            let mut lw = 0.0;
            let mut last = true;
            while let Some(word) = queue.pop_front() {
                let add = if line.is_empty() { 0.0 } else { space };
                let ww = word_w(&word, size);
                if lw + add + ww <= avail {
                    lw += add + ww;
                    line.push(word.iter().filter(|c| c.0 != SHY).cloned().collect());
                    continue;
                }
                // Does not fit: try to hyphenate.
                let mut placed = false;
                if st.hyphenate {
                    let room = avail - lw - add;
                    let mut best: Option<(Vec<Ch>, Vec<Ch>)> = None;
                    for k in 2..word.len().saturating_sub(1) {
                        let (pre, post): (Vec<Ch>, Vec<Ch>);
                        if word[k].0 == SHY {
                            let mut p: Vec<Ch> =
                                word[..k].iter().filter(|c| c.0 != SHY).cloned().collect();
                            let hy = ('-', word[k - 1].1, false);
                            p.push(hy);
                            pre = p;
                            post = word[k + 1..].to_vec();
                        } else if word[k - 1].0 == '-' {
                            pre = word[..k].iter().filter(|c| c.0 != SHY).cloned().collect();
                            post = word[k..].to_vec();
                        } else {
                            continue;
                        }
                        if post.iter().filter(|c| c.0 != SHY).count() >= 2
                            && word_w(&pre, size) <= room
                        {
                            best = Some((pre, post));
                        }
                    }
                    if let Some((pre, post)) = best {
                        lw += add + word_w(&pre, size);
                        line.push(pre);
                        queue.push_front(post);
                        placed = true;
                    }
                }
                if !placed {
                    if line.is_empty() {
                        // Overlong word: let it overflow rather than loop.
                        lw += ww;
                        line.push(word.iter().filter(|c| c.0 != SHY).cloned().collect());
                    } else {
                        queue.push_front(word);
                    }
                }
                last = queue.is_empty();
                break;
            }
            if queue.is_empty() {
                last = true;
            }
            // Build segments.
            let mut segs: Vec<Seg> = Vec::new();
            let mut n_spaces = 0;
            for (wi, word) in line.iter().enumerate() {
                if wi > 0 {
                    n_spaces += 1;
                    match segs.last_mut() {
                        Some(s) if s.scale == 1.0 => s.text.push(' '),
                        _ => segs.push(Seg::new(Style::Regular, " ")),
                    }
                }
                for c in word {
                    let (scale, rise) = if c.2 { (0.65, size * 0.35) } else { (1.0, 0.0) };
                    match segs.last_mut() {
                        Some(s) if s.style == c.1 && s.scale == scale => s.text.push(c.0),
                        _ => segs.push(Seg {
                            style: c.1,
                            text: c.0.to_string(),
                            scale,
                            rise,
                        }),
                    }
                }
            }
            let ws = if justify && !last && n_spaces > 0 {
                (avail - lw) / n_spaces as f32
            } else {
                0.0
            };
            let top = self.take(leading);
            let base_x = if full_width { st.margin_l } else { self.left() };
            let x = if centered {
                base_x + (total_w - lw) / 2.0
            } else {
                base_x + x_off + indent
            };
            self.push(Item::Line(LineItem {
                x,
                y: top - size * 0.8,
                size,
                word_space: ws,
                segs,
            }));
            first = false;
        }
    }
}

pub fn typeset(blocks: &[Block], st: &PageStyle) -> (Vec<Page>, Vec<HeadingPos>) {
    let (pages, headings, _) = typeset_with(blocks, st, false);
    (pages, headings)
}

/// Typeset as a tagged PDF: every block gets the structure element a
/// careful producer would give it.
pub fn typeset_tagged(blocks: &[Block], st: &PageStyle) -> (Vec<Page>, Vec<TagElem>) {
    let (pages, _, tags) = typeset_with(blocks, st, true);
    (pages, tags)
}

fn role_of(blk: &Block) -> Option<String> {
    Some(match blk {
        Block::Title(_) => "H1".to_string(),
        Block::Heading(l, _) => format!("H{}", (*l).clamp(1, 6)),
        Block::Para(_) | Block::Centered(..) => "P".to_string(),
        Block::Bullet(_) | Block::Numbered(..) => "LI".to_string(),
        Block::Code(_) => "Code".to_string(),
        Block::Image { .. } => "Figure".to_string(),
        Block::Tagged(role, _) => role.to_string(),
        // Tagged cell by cell and note by note.
        Block::Table(..) | Block::Footnotes(..) | Block::PageBreak => return None,
    })
}

fn typeset_with(
    blocks: &[Block],
    st: &PageStyle,
    tagging: bool,
) -> (Vec<Page>, Vec<HeadingPos>, Vec<TagElem>) {
    let mut f = Flow {
        tagging,
        tags: vec![],
        open: None,
        next_mcid: 0,
        st,
        pages: vec![],
        col: 0,
        y: 0.0,
        col_top: 0.0,
        after_heading: true,
        headings: vec![],
    };
    f.new_page();
    for outer in blocks {
        if let Some(role) = role_of(outer) {
            let alt = match outer {
                Block::Image { img, .. } => Some(format!("Description of picture {img}")),
                _ => None,
            };
            f.open_tag(&role, alt);
        }
        let blk = match outer {
            Block::Tagged(_, inner) => inner.as_ref(),
            other => other,
        };
        match blk {
            Block::Tagged(..) => panic!("nested Tagged"),
            Block::PageBreak => f.new_page(),
            Block::Title(t) => {
                assert!(f.col == 0 && f.at_top(), "Title must start a page");
                f.text(&[b(t)], 22.0, 27.0, 0.0, 0.0, false, false, true);
                f.y -= 14.0;
                f.col_top = f.y;
                f.after_heading = true;
            }
            Block::Heading(level, t) => {
                let (size, lead) = match level {
                    1 => (20.0, 25.0),
                    2 => (16.0, 20.0),
                    _ => (13.0, 16.5),
                };
                f.gap(lead * 0.7);
                // Keep the heading with at least two following lines.
                if f.y - lead - 2.0 * st.leading < st.margin_b && !f.at_top() {
                    f.next_col();
                }
                let page = f.pages.len() - 1;
                let y = f.y;
                f.text(&[b(t)], size, lead, 0.0, 0.0, false, false, false);
                f.headings.push(HeadingPos {
                    level: *level,
                    title: t.replace(SHY, ""),
                    page,
                    y,
                });
                f.y -= lead * 0.3;
                f.after_heading = true;
            }
            Block::Para(spans) => {
                if !f.after_heading {
                    f.gap(st.para_gap);
                }
                let indent = if f.after_heading { 0.0 } else { st.para_indent };
                f.text(
                    spans,
                    st.body_size,
                    st.leading,
                    0.0,
                    indent,
                    st.justify,
                    false,
                    false,
                );
                f.after_heading = false;
            }
            Block::Bullet(spans) | Block::Numbered(_, spans) => {
                f.gap(st.para_gap.max(3.0) * 0.5);
                let label = match blk {
                    Block::Numbered(n, _) => format!("{n}."),
                    _ => "\u{2022}".to_string(),
                };
                // Reserve the first line so label and text share a baseline.
                if f.y - st.leading < st.margin_b && !f.at_top() {
                    f.next_col();
                }
                let x = f.left() + 10.0;
                let y = f.y - st.body_size * 0.8;
                f.push(Item::Line(LineItem {
                    x,
                    y,
                    size: st.body_size,
                    word_space: 0.0,
                    segs: vec![Seg::new(Style::Regular, label)],
                }));
                f.text(
                    spans,
                    st.body_size,
                    st.leading,
                    28.0,
                    0.0,
                    false,
                    false,
                    false,
                );
                f.after_heading = false;
            }
            Block::Code(lines) => {
                f.gap(st.para_gap.max(6.0));
                for l in lines {
                    let top = f.take(11.0);
                    if l.trim().is_empty() {
                        continue;
                    }
                    let x = f.left() + 12.0;
                    f.push(Item::Line(LineItem {
                        x,
                        y: top - 9.0 * 0.8,
                        size: 9.0,
                        word_space: 0.0,
                        segs: vec![Seg::new(Style::Mono, l.clone())],
                    }));
                }
                f.gap(st.para_gap.max(6.0));
                f.after_heading = false;
            }
            Block::Image { img, w, h } => {
                f.gap(8.0);
                let top = f.take(*h);
                let x = f.left() + (f.col_w() - *w) / 2.0;
                f.push(Item::Image {
                    x,
                    y: top - *h,
                    w: *w,
                    h: *h,
                    img: *img,
                });
                f.gap(8.0);
                f.after_heading = false;
            }
            Block::Table(rows, widths, lines, bold_header) => {
                f.gap(10.0);
                let (size, leading, pad) = (st.body_size, st.leading, 4.0);
                let width: f32 = widths.iter().sum();
                let rule = |x0: f32, y0: f32, x1: f32, y1: f32| Item::Rule {
                    x0,
                    y0,
                    x1,
                    y1,
                    width: 0.5,
                };
                let mut bottom = 0.0;
                for (rn, row) in rows.iter().enumerate() {
                    let n_lines = row
                        .iter()
                        .map(|c| c.lines().count())
                        .max()
                        .unwrap_or(1)
                        .max(1);
                    let h = n_lines as f32 * leading + 2.0 * pad;
                    let top = f.take(h);
                    let left = f.left();
                    bottom = top - h;
                    let mut x = left;
                    for (cell, w) in row.iter().zip(widths) {
                        f.open_tag(if *bold_header && rn == 0 { "TH" } else { "TD" }, None);
                        for (ln, text) in cell.lines().enumerate() {
                            let style = if *bold_header && rn == 0 {
                                Style::Bold
                            } else {
                                Style::Regular
                            };
                            f.push(Item::Line(LineItem {
                                x: x + pad,
                                y: top - pad - size * 0.8 - ln as f32 * leading,
                                size,
                                word_space: 0.0,
                                segs: vec![Seg::new(style, text)],
                            }));
                        }
                        f.close_tag();
                        if *lines == TableLines::Grid {
                            f.push(rule(x, top, x, bottom));
                        }
                        x += w;
                    }
                    match lines {
                        TableLines::Grid => {
                            f.push(rule(x, top, x, bottom));
                            f.push(rule(left, top, left + width, top));
                        }
                        TableLines::Horizontal if rn <= 1 => {
                            f.push(rule(left, top, left + width, top))
                        }
                        _ => {}
                    }
                }
                if *lines != TableLines::None {
                    let left = f.left();
                    f.push(rule(left, bottom, left + width, bottom));
                }
                f.gap(10.0);
                f.after_heading = false;
            }
            Block::Footnotes(items, marks) => {
                let (size, leading) = (st.body_size * 0.8, st.body_size);
                let width = f.col_w();
                let mut lines: Vec<Vec<Seg>> = Vec::new();
                let mut starts: Vec<usize> = Vec::new();
                for (label, text) in items {
                    starts.push(lines.len());
                    let lead = match marks {
                        NoteMarks::Raised => format!("{label} "),
                        NoteMarks::Dotted => format!("{label}. "),
                        NoteMarks::Plain => format!("{label} "),
                    };
                    let lead_w = text_w(&lead, Style::Regular, size);
                    let mut cur = String::new();
                    let mut first = true;
                    let mut flush = |cur: &mut String, first: &mut bool| {
                        let mut segs = Vec::new();
                        if *first {
                            match marks {
                                NoteMarks::Raised => {
                                    segs.push(Seg {
                                        style: Style::Regular,
                                        text: label.clone(),
                                        scale: 0.65,
                                        rise: size * 0.35,
                                    });
                                    segs.push(Seg::new(Style::Regular, format!(" {cur}")));
                                }
                                _ => segs.push(Seg::new(Style::Regular, format!("{lead}{cur}"))),
                            }
                        } else {
                            segs.push(Seg::new(Style::Regular, cur.clone()));
                        }
                        lines.push(segs);
                        cur.clear();
                        *first = false;
                    };
                    for word in text.split(' ') {
                        let room = width - if first { lead_w } else { 0.0 };
                        let trial = if cur.is_empty() {
                            word.to_string()
                        } else {
                            format!("{cur} {word}")
                        };
                        if text_w(&trial, Style::Regular, size) > room && !cur.is_empty() {
                            flush(&mut cur, &mut first);
                            cur = word.to_string();
                        } else {
                            cur = trial;
                        }
                    }
                    flush(&mut cur, &mut first);
                }
                let top = st.margin_b + lines.len() as f32 * leading;
                assert!(f.y >= top + 14.0, "no room left for the footnotes");
                let left = f.left();
                f.push(Item::Rule {
                    x0: left,
                    y0: top + 4.0,
                    x1: left + 110.0,
                    y1: top + 4.0,
                    width: 0.4,
                });
                for (n, segs) in lines.into_iter().enumerate() {
                    if starts.contains(&n) {
                        f.close_tag();
                        f.open_tag("P", None);
                    }
                    f.push(Item::Line(LineItem {
                        x: left,
                        y: top - size * 0.8 - n as f32 * leading,
                        size,
                        word_space: 0.0,
                        segs,
                    }));
                }
                f.close_tag();
                f.next_col();
                f.after_heading = true;
            }
            Block::Centered(t, size, style) => {
                f.gap(size * 0.6);
                let s = Span {
                    style: *style,
                    text: t.clone(),
                    sup: false,
                };
                f.text(&[s], *size, size * 1.25, 0.0, 0.0, false, true, false);
                f.after_heading = false;
            }
        }
        f.close_tag();
    }
    (f.pages, f.headings, f.tags)
}

/// Text of a span list as a reader should see it.
pub fn plain(spans: &[Span]) -> String {
    spans
        .iter()
        .map(|s| s.text.as_str())
        .collect::<String>()
        .replace(SHY, "")
}

/// Ground truth: the text of every block, in reading order.
pub fn expected(blocks: &[Block]) -> Vec<String> {
    let mut out = Vec::new();
    for blk in blocks {
        let blk = match blk {
            Block::Tagged(_, inner) => inner.as_ref(),
            other => other,
        };
        match blk {
            Block::Tagged(..) => {}
            Block::Title(t) | Block::Heading(_, t) | Block::Centered(t, _, _) => {
                out.push(t.replace(SHY, ""))
            }
            Block::Para(s) | Block::Bullet(s) | Block::Numbered(_, s) => out.push(plain(s)),
            Block::Code(lines) => out.push(lines.join("\n")),
            Block::Table(rows, ..) => out.push(
                rows.iter()
                    .map(|r| {
                        r.iter()
                            .map(|c| c.replace('\n', " "))
                            .collect::<Vec<_>>()
                            .join("\t")
                    })
                    .collect::<Vec<_>>()
                    .join("\n"),
            ),
            Block::Image { .. } | Block::PageBreak | Block::Footnotes(..) => {}
        }
    }
    out
}

/// Outline tree from heading positions.
pub fn outline_from(headings: &[HeadingPos]) -> Vec<Outline> {
    fn build(hs: &[HeadingPos], idx: &mut usize, level: u8) -> Vec<Outline> {
        let mut out: Vec<Outline> = Vec::new();
        while *idx < hs.len() {
            let h = &hs[*idx];
            if h.level < level {
                break;
            }
            if h.level > level {
                let kids = build(hs, idx, h.level);
                match out.last_mut() {
                    Some(last) => last.children.extend(kids),
                    None => out.extend(kids),
                }
                continue;
            }
            out.push(Outline {
                title: h.title.clone(),
                page: h.page,
                y: h.y,
                children: vec![],
            });
            *idx += 1;
        }
        out
    }
    let top = headings.iter().map(|h| h.level).min().unwrap_or(1);
    build(headings, &mut 0, top)
}

// ---------------------------------------------------------------------------
// Deterministic prose
// ---------------------------------------------------------------------------

const SENTENCES: &[&str] = &[
    "The har\u{ad}bour lay quiet un\u{ad}der a thin morn\u{ad}ing mist.",
    "No\u{ad}body in the vil\u{ad}lage re\u{ad}mem\u{ad}bered who had built the light\u{ad}house.",
    "She car\u{ad}ried the let\u{ad}ters in a leather satchel that had be\u{ad}longed to her grand\u{ad}father.",
    "Every eve\u{ad}ning the fish\u{ad}er\u{ad}men counted their nets and ar\u{ad}gued about the weather.",
    "A nar\u{ad}row path climbed be\u{ad}tween the or\u{ad}chards to\u{ad}wards the old ob\u{ad}ser\u{ad}va\u{ad}tory.",
    "The in\u{ad}stru\u{ad}ments were cov\u{ad}ered with dust, yet the mech\u{ad}a\u{ad}nism still turned.",
    "He wrote down each meas\u{ad}ure\u{ad}ment with ex\u{ad}traor\u{ad}di\u{ad}nary pa\u{ad}tience.",
    "By the time the rain ar\u{ad}rived, the mar\u{ad}ket had al\u{ad}ready emp\u{ad}tied.",
    "Chil\u{ad}dren chased one an\u{ad}other along the wa\u{ad}ter\u{ad}front un\u{ad}til dark.",
    "The li\u{ad}brar\u{ad}ian kept a cat\u{ad}a\u{ad}logue of every ship that had ever an\u{ad}chored there.",
    "Its pages de\u{ad}scribed car\u{ad}goes of cin\u{ad}na\u{ad}mon, cop\u{ad}per and un\u{ad}fin\u{ad}ished por\u{ad}ce\u{ad}lain.",
    "Some\u{ad}times a stran\u{ad}ger would ask for di\u{ad}rec\u{ad}tions and stay for a week.",
    "The con\u{ad}ver\u{ad}sa\u{ad}tion drifted from pol\u{ad}i\u{ad}tics to the price of bar\u{ad}ley.",
    "Win\u{ad}ter brought long nights and an un\u{ad}ex\u{ad}pected sense of com\u{ad}pan\u{ad}ion\u{ad}ship.",
    "They re\u{ad}paired the roof to\u{ad}gether, pass\u{ad}ing slates from hand to hand.",
    "An in\u{ad}scrip\u{ad}tion above the door had been worn smooth by cen\u{ad}turies of wind.",
    "What re\u{ad}mained of the gar\u{ad}den was a tan\u{ad}gle of rose\u{ad}mary and black\u{ad}ber\u{ad}ries.",
    "The ex\u{ad}pe\u{ad}di\u{ad}tion left at dawn with three mules and a bor\u{ad}rowed com\u{ad}pass.",
    "Their ob\u{ad}ser\u{ad}va\u{ad}tions con\u{ad}tra\u{ad}dicted every\u{ad}thing printed in the al\u{ad}ma\u{ad}nac.",
    "Nev\u{ad}er\u{ad}the\u{ad}less, the cap\u{ad}tain in\u{ad}sisted on fol\u{ad}low\u{ad}ing the orig\u{ad}i\u{ad}nal chart.",
    "A sin\u{ad}gle lan\u{ad}tern marked the en\u{ad}trance to the tun\u{ad}nel.",
    "In\u{ad}side, the air was cool and smelled faintly of iron.",
    "The ma\u{ad}chin\u{ad}ery hummed with a reg\u{ad}u\u{ad}lar\u{ad}ity that was al\u{ad}most com\u{ad}fort\u{ad}ing.",
    "Was it pos\u{ad}si\u{ad}ble that the whole ar\u{ad}range\u{ad}ment had been a mis\u{ad}un\u{ad}der\u{ad}stand\u{ad}ing?",
    "Her an\u{ad}swer came with\u{ad}out hes\u{ad}i\u{ad}ta\u{ad}tion.",
    "Across the val\u{ad}ley, bells an\u{ad}nounced the be\u{ad}gin\u{ad}ning of the har\u{ad}vest.",
];

pub struct Rng(pub u64);

impl Rng {
    pub fn next(&mut self) -> u32 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.0 >> 33) as u32
    }
    pub fn below(&mut self, n: u32) -> u32 {
        self.next() % n
    }
}

/// A paragraph of `n` sentences. Paragraphs from different calls differ.
pub fn prose(rng: &mut Rng, n: usize) -> String {
    let mut out: Vec<&str> = Vec::new();
    let mut last = usize::MAX;
    while out.len() < n {
        let k = rng.below(SENTENCES.len() as u32) as usize;
        if k != last {
            out.push(SENTENCES[k]);
            last = k;
        }
    }
    out.join(" ")
}

/// A simple article: headings and paragraphs.
pub fn article(seed: u64, sections: usize, paras_per_section: usize) -> Vec<Block> {
    let mut rng = Rng(seed);
    let titles = [
        "The Harbour",
        "Letters and Ledgers",
        "An Unexpected Visitor",
        "Measurements",
        "The Long Winter",
        "Across the Valley",
        "What the Almanac Said",
        "Departure",
    ];
    let mut out = Vec::new();
    for s in 0..sections {
        out.push(Block::Heading(1, titles[s % titles.len()].to_string()));
        for _ in 0..paras_per_section {
            let n = 3 + rng.below(4) as usize;
            out.push(para(&prose(&mut rng, n)));
        }
    }
    out
}
