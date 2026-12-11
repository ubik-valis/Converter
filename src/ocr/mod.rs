//! Text recognition for scanned pages.
//!
//! A scan is a photograph of a page: the PDF holds a picture and no text.
//! A recogniser reads the picture and reports lines of words with their
//! place on it; those are put on the page as if the PDF had carried them,
//! and the rest of the conversion treats the page like any other.
//!
//! Recognition runs on this computer. On macOS it is the system's own text
//! recognition; nothing is downloaded and nothing leaves the machine.

use crate::pdf::{Glyph, RawDoc, RawImage};

#[cfg(target_os = "macos")]
mod macos;
pub mod models;

/// One word and its horizontal extent, as fractions of the picture's width.
/// The text is in reading order, also for right-to-left writing.
#[derive(Clone, Debug, PartialEq)]
pub struct Word {
    pub text: String,
    pub x0: f32,
    pub x1: f32,
}

/// One line of text. The box is in fractions of the picture, measured from
/// its top-left corner.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub top: f32,
    pub bottom: f32,
    pub words: Vec<Word>,
    /// How sure the recogniser is of this line, 0 to 1.
    pub sure: f32,
    /// Where the letters stand, if the recogniser can tell: the line that
    /// tails of letters like g and p hang below. Same measure as `bottom`.
    pub base: Option<f32>,
}

/// What a part of a scanned page is, when it is not running text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A photograph, drawing or chart: kept as a picture.
    Picture,
    /// A formula set on its own line: kept as a picture.
    Formula,
    /// A table: kept as a picture.
    Table,
    /// Running head, foot or page number: left out.
    Furniture,
    /// A title or section heading.
    Heading,
}

/// A part of the page, in fractions of the picture from its top-left
/// corner.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Region {
    pub kind: Kind,
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
}

impl Region {
    /// Whether the middle of a line lies in this region.
    pub fn holds(&self, l: &Line) -> bool {
        let (Some(a), Some(b)) = (l.words.first(), l.words.last()) else {
            return false;
        };
        let (x, y) = ((a.x0 + b.x1) / 2.0, (l.top + l.bottom) / 2.0);
        x >= self.x0 && x <= self.x1 && y >= self.y0 && y <= self.y1
    }
}

/// What was read off one picture.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Page {
    pub lines: Vec<Line>,
    /// How sure the recogniser is of the page as a whole, 0 to 1.
    pub sure: f32,
    /// The parts of the page that are not running text, if the recogniser
    /// can tell.
    pub regions: Vec<Region>,
}

impl Page {
    /// A page whose sureness is that of its lines, longer lines weighing
    /// more.
    pub fn of(lines: Vec<Line>) -> Page {
        let letters = |l: &Line| {
            l.words
                .iter()
                .map(|w| w.text.chars().count())
                .sum::<usize>()
        };
        let all: usize = lines.iter().map(letters).sum();
        let sure = if all == 0 {
            0.0
        } else {
            lines
                .iter()
                .map(|l| l.sure * letters(l) as f32)
                .sum::<f32>()
                / all as f32
        };
        Page {
            lines,
            sure,
            regions: Vec::new(),
        }
    }
}

/// Something that can read text off a picture.
pub trait Recognizer: Send + Sync {
    /// `image` is an encoded JPEG or PNG.
    fn recognize(&self, image: &[u8]) -> Result<Page, String>;

    /// The parts of a page that are not running text, without reading
    /// the page. A recogniser that cannot tell says there are none.
    fn layout(&self, _image: &[u8]) -> Result<Vec<Region>, String> {
        Ok(Vec::new())
    }
}

/// A reading this sure is taken without asking anyone else.
const SURE: f32 = 0.9;
/// Below this a page is left as a picture: the text would be mostly wrong.
const USABLE: f32 = 0.6;
/// Below this the reader of the book is told to expect mistakes.
const SHAKY: f32 = 0.85;

/// Two recognisers: the second is asked when the first is not sure, and
/// the surer reading wins.
pub struct Either {
    pub first: Box<dyn Recognizer>,
    pub second: Box<dyn Recognizer>,
}

impl Recognizer for Either {
    fn recognize(&self, image: &[u8]) -> Result<Page, String> {
        let a = self.first.recognize(image);
        if let Ok(p) = &a {
            if p.sure >= SURE {
                return a;
            }
        }
        match (a, self.second.recognize(image)) {
            (Ok(a), Ok(b)) => Ok(if b.sure > a.sure {
                // What the first saw of the page's make-up still holds.
                Page {
                    regions: if b.regions.is_empty() {
                        a.regions
                    } else {
                        b.regions
                    },
                    ..b
                }
            } else {
                a
            }),
            (Ok(p), Err(_)) | (Err(_), Ok(p)) => Ok(p),
            (Err(e), Err(_)) => Err(e),
        }
    }

    fn layout(&self, image: &[u8]) -> Result<Vec<Region>, String> {
        match self.first.layout(image) {
            Ok(r) if !r.is_empty() => Ok(r),
            _ => self.second.layout(image),
        }
    }
}

/// The text recognition built into this operating system, if it has one.
pub fn system_only() -> Option<Box<dyn Recognizer>> {
    #[cfg(target_os = "macos")]
    {
        Some(Box::new(macos::Vision))
    }
    #[cfg(not(target_os = "macos"))]
    {
        None
    }
}

/// The best text recognition available here: the models that ship with the
/// app, backed by what the operating system offers.
pub fn system() -> Option<Box<dyn Recognizer>> {
    let models: Option<Box<dyn Recognizer>> = models::folder()
        .and_then(|dir| models::load(&dir).ok())
        .map(|m| Box::new(m) as Box<dyn Recognizer>);
    match (models, system_only()) {
        (Some(first), Some(second)) => Some(Box::new(Either { first, second })),
        (m, s) => m.or(s),
    }
}

/// Hebrew, Arabic and their relatives.
pub(crate) fn right_to_left(c: char) -> bool {
    matches!(c, '\u{590}'..='\u{8ff}' | '\u{fb1d}'..='\u{fdff}' | '\u{fe70}'..='\u{feff}')
}

/// Turn a word that was read from left to right, as it stands on the page,
/// into reading order. Numbers inside it already are.
pub(crate) fn reading_order(seen: &str) -> String {
    if !seen.chars().any(right_to_left) {
        return seen.to_string();
    }
    let turned: Vec<char> = seen.chars().rev().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < turned.len() {
        if turned[i].is_ascii_alphanumeric() || ('\u{660}'..='\u{669}').contains(&turned[i]) {
            let mut j = i;
            while j < turned.len()
                && (turned[j].is_ascii_alphanumeric()
                    || ('\u{660}'..='\u{669}').contains(&turned[j])
                    || (matches!(turned[j], '.' | ',' | ':' | '/' | '-')
                        && j + 1 < turned.len()
                        && turned[j + 1].is_ascii_digit()))
            {
                j += 1;
            }
            out.extend(turned[i..j].iter().rev());
            i = j;
        } else {
            out.push(turned[i]);
            i += 1;
        }
    }
    out
}

fn median(mut v: Vec<f32>) -> f32 {
    if v.is_empty() {
        return 0.0;
    }
    v.sort_by(|a, b| a.total_cmp(b));
    v[v.len() / 2]
}

/// Letters that hang below the line they stand on.
fn hangs(text: &str) -> bool {
    text.chars().any(|c| {
        matches!(
            c,
            'g' | 'j' | 'p' | 'q' | 'y' | ',' | ';' | '(' | ')' | 'Q' | '/'
                // Cyrillic
                | '\u{440}' | '\u{443}' | '\u{444}' | '\u{449}' | '\u{446}' | '\u{434}'
                // Greek
                | '\u{3b3}' | '\u{3b7}' | '\u{3bc}' | '\u{3c1}' | '\u{3c6}' | '\u{3c7}'
                | '\u{3c8}' | '\u{3c2}' | '\u{3b6}' | '\u{3be}' | '\u{3b2}'
        )
    })
}

/// Dark ink on light paper, stretched so that the paper is white and
/// the ink black. A picture that is light on dark, or without contrast,
/// is left as it is.
fn on_white(gray: &image::GrayImage) -> image::GrayImage {
    let mut count = [0usize; 256];
    for p in gray.pixels() {
        count[p.0[0] as usize] += 1;
    }
    let total = gray.width() as usize * gray.height() as usize;
    let level = |share: f32| {
        let mut run = 0usize;
        (0..256usize)
            .find(|&v| {
                run += count[v];
                run as f32 >= share * total as f32
            })
            .unwrap_or(255) as f32
    };
    // Paper is most of the picture; ink is its darkest few per cent.
    let (ink, paper) = (level(0.01), level(0.6));
    if paper < 150.0 || paper - ink < 60.0 {
        return gray.clone();
    }
    let (lo, hi) = (ink + 0.1 * (paper - ink), paper - 0.15 * (paper - ink));
    image::GrayImage::from_fn(gray.width(), gray.height(), |x, y| {
        let v = (gray.get_pixel(x, y).0[0] as f32 - lo) / (hi - lo);
        image::Luma([(v.clamp(0.0, 1.0) * 255.0).round() as u8])
    })
}

/// The pictures, formulas and tables of a scanned page, cut out of it.
fn cut_out(page: &RawImage, regions: &[Region]) -> Vec<RawImage> {
    // The layout sometimes names one thing twice (a chart and the picture
    // it is): parts that mostly cover each other become one.
    let mut keep: Vec<Region> = Vec::new();
    for r in regions
        .iter()
        .filter(|r| matches!(r.kind, Kind::Picture | Kind::Formula | Kind::Table))
    {
        let area = |r: &Region| (r.x1 - r.x0).max(0.0) * (r.y1 - r.y0).max(0.0);
        let same = keep.iter_mut().find(|k| {
            let shared = (k.x1.min(r.x1) - k.x0.max(r.x0)).max(0.0)
                * (k.y1.min(r.y1) - k.y0.max(r.y0)).max(0.0);
            shared > 0.6 * area(k).min(area(r))
        });
        match same {
            Some(k) => {
                k.x0 = k.x0.min(r.x0);
                k.y0 = k.y0.min(r.y0);
                k.x1 = k.x1.max(r.x1);
                k.y1 = k.y1.max(r.y1);
            }
            None => keep.push(r.clone()),
        }
    }
    if keep.is_empty() {
        return Vec::new();
    }
    let Ok(img) = image::load_from_memory(&page.data) else {
        return Vec::new();
    };
    let (w, h) = (img.width(), img.height());
    let mut out = Vec::new();
    for r in keep {
        // A little air round the part, so nothing is shaved off.
        let (ax, ay) = (0.006, 0.004);
        let x0 = (((r.x0 - ax).max(0.0)) * w as f32) as u32;
        let y0 = (((r.y0 - ay).max(0.0)) * h as f32) as u32;
        let x1 = ((((r.x1 + ax).min(1.0)) * w as f32).ceil() as u32).min(w);
        let y1 = ((((r.y1 + ay).min(1.0)) * h as f32).ceil() as u32).min(h);
        if x1 <= x0 + 8 || y1 <= y0 + 8 {
            continue;
        }
        let part = img.crop_imm(x0, y0, x1 - x0, y1 - y0);
        let mut data = Vec::new();
        // A formula or a table is black on white: JPEG would smear it,
        // and readers that darken the page need its paper to be white.
        let line_art = matches!(r.kind, Kind::Formula | Kind::Table);
        let part = if line_art {
            image::DynamicImage::ImageLuma8(on_white(&part.to_luma8()))
        } else {
            part
        };
        let photo = page.mime == "image/jpeg" && !line_art;
        let done = if photo {
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut data, 88)
                .encode_image(&part.to_rgb8())
                .is_ok()
        } else {
            part.write_to(
                &mut std::io::Cursor::new(&mut data),
                image::ImageFormat::Png,
            )
            .is_ok()
        };
        if !done {
            continue;
        }
        out.push(RawImage {
            alt: Some(
                match r.kind {
                    Kind::Formula => "Formula",
                    Kind::Table => "Table",
                    _ => "Figure",
                }
                .to_string(),
            ),
            x: page.x + x0 as f32 / w as f32 * page.w,
            y: page.y + y0 as f32 / h as f32 * page.h,
            w: (x1 - x0) as f32 / w as f32 * page.w,
            h: (y1 - y0) as f32 / h as f32 * page.h,
            data,
            mime: if photo { "image/jpeg" } else { "image/png" },
            px_w: x1 - x0,
            px_h: y1 - y0,
        });
    }
    out
}

/// The lines of the grid of a table (x0, y0, x1, y1, as fractions of the
/// picture), if the pieces of text in it form one: rows of the same number
/// of cells, standing in columns that do not reach into each other.
fn grid(table: &Region, lines: &[Line]) -> Option<Vec<[f32; 4]>> {
    // (left, right, top, bottom)
    let mut cells: Vec<[f32; 4]> = lines
        .iter()
        .filter(|l| l.bottom > l.top && !l.words.is_empty() && table.holds(l))
        .map(|l| {
            let x0 = l.words.iter().map(|w| w.x0).fold(f32::MAX, f32::min);
            let x1 = l.words.iter().map(|w| w.x1).fold(f32::MIN, f32::max);
            [x0, x1, l.top, l.bottom]
        })
        .collect();
    cells.sort_by(|a, b| (a[2] + a[3]).total_cmp(&(b[2] + b[3])));
    let mut rows: Vec<Vec<[f32; 4]>> = Vec::new();
    for c in cells {
        let mid = (c[2] + c[3]) / 2.0;
        match rows.last_mut() {
            Some(row) if mid < row.iter().map(|c| c[3]).fold(f32::MIN, f32::max) => row.push(c),
            _ => rows.push(vec![c]),
        }
    }
    let n = rows.first()?.len();
    if rows.len() < 2 || n < 2 || rows.iter().any(|r| r.len() != n) {
        return None;
    }
    for row in &mut rows {
        row.sort_by(|a, b| a[0].total_cmp(&b[0]));
    }
    let edge = |k: usize, far: bool, side: usize| {
        let all = rows.iter().map(|r| r[k][side]);
        if far {
            all.fold(f32::MIN, f32::max)
        } else {
            all.fold(f32::MAX, f32::min)
        }
    };
    let mut xs = vec![table.x0.min(edge(0, false, 0))];
    for k in 0..n - 1 {
        let (end, start) = (edge(k, true, 1), edge(k + 1, false, 0));
        if end >= start {
            return None;
        }
        xs.push((end + start) / 2.0);
    }
    xs.push(table.x1.max(edge(n - 1, true, 1)));
    let mut ys = vec![
        table
            .y0
            .min(rows[0].iter().map(|c| c[2]).fold(f32::MAX, f32::min)),
    ];
    for pair in rows.windows(2) {
        let end = pair[0].iter().map(|c| c[3]).fold(f32::MIN, f32::max);
        let start = pair[1].iter().map(|c| c[2]).fold(f32::MAX, f32::min);
        if end >= start {
            return None;
        }
        ys.push((end + start) / 2.0);
    }
    let last = rows.last()?;
    ys.push(
        table
            .y1
            .max(last.iter().map(|c| c[3]).fold(f32::MIN, f32::max)),
    );
    let (left, right) = (xs[0], xs[xs.len() - 1]);
    let (top, bottom) = (ys[0], ys[ys.len() - 1]);
    let mut out: Vec<[f32; 4]> = xs.iter().map(|&x| [x, top, x, bottom]).collect();
    out.extend(ys.iter().map(|&y| [left, y, right, y]));
    Some(out)
}

/// Whether the ink of a line reaches below the line its letters stand on.
fn tails(l: &Line) -> bool {
    match l.base {
        Some(b) if b > l.top && b <= l.bottom => (l.bottom - b) > 0.1 * (l.bottom - l.top),
        _ => {
            let text: String = l.words.iter().map(|w| w.text.as_str()).collect();
            hangs(&text)
        }
    }
}

/// Read the pages that are pictures of text. Returns how many pages were
/// read.
pub fn apply(raw: &mut RawDoc, rec: &dyn Recognizer) -> usize {
    apply_watched(raw, rec, &mut |_, _| true).unwrap_or(0)
}

/// Like [`apply`]. Before each page that is read, `go_on` is told which
/// page it is and how many the PDF has; when it answers no, reading stops
/// and nothing is returned.
pub fn apply_watched(
    raw: &mut RawDoc,
    rec: &dyn Recognizer,
    go_on: &mut dyn FnMut(usize, usize) -> bool,
) -> Option<usize> {
    let pages = raw.pages.len();
    // Formulas set on a line of their own cannot be rebuilt from the
    // letters of the PDF: fractions, roots and indices come out of order.
    // Where the layout can be told, they are cut out of the drawn page.
    for pi in 0..pages {
        let Some(view) = raw.pages[pi].view.take() else {
            continue;
        };
        if !go_on(pi + 1, pages) {
            return None;
        }
        let formulas: Vec<Region> = rec
            .layout(&view.data)
            .unwrap_or_default()
            .into_iter()
            .filter(|r| r.kind == Kind::Formula)
            .collect();
        let page = &mut raw.pages[pi];
        for picture in cut_out(&view, &formulas) {
            let (x0, y0) = (picture.x, picture.y);
            let (x1, y1) = (x0 + picture.w, y0 + picture.h);
            page.glyphs.retain(|g| {
                let (x, y) = (g.x + g.w / 2.0, g.base - 0.3 * g.size);
                !(x >= x0 && x <= x1 && y >= y0 && y <= y1)
            });
            page.images.push(picture);
        }
    }
    // (page, picture, lines, regions)
    // (page, picture, lines, regions, drawn lines of rebuilt tables)
    type Seen = (usize, usize, Vec<Line>, Vec<Region>, Vec<[f32; 4]>);
    let mut read: Vec<Seen> = Vec::new();
    let mut shaky = 0usize;
    // Pages whose own text cannot be decoded were drawn as pictures. Where
    // the picture can be read, it takes the place of everything on the page.
    let mut redrawn = 0usize;
    let mut drawn: Vec<Option<(RawImage, Page)>> = Vec::new();
    for (pi, page) in raw.pages.iter_mut().enumerate() {
        let Some(img) = page.drawn.take() else {
            drawn.push(None);
            continue;
        };
        if !go_on(pi + 1, pages) {
            return None;
        }
        let seen = rec
            .recognize(&img.data)
            .ok()
            .filter(|seen| seen.sure >= SHAKY)
            .map(|seen| (img, seen));
        drawn.push(seen);
    }
    for (pi, was_drawn) in drawn.into_iter().enumerate() {
        let page = &mut raw.pages[pi];
        if let Some((img, _)) = &was_drawn {
            page.glyphs.clear();
            page.rules.clear();
            page.shapes = 0;
            page.images = vec![img.clone()];
            redrawn += 1;
        }
        let page = &raw.pages[pi];
        let letters = page
            .glyphs
            .iter()
            .filter(|g| g.ch.is_alphanumeric())
            .count();
        if letters >= 20 {
            continue;
        }
        let area = page.width * page.height;
        let Some((ii, img)) = page
            .images
            .iter()
            .enumerate()
            .filter(|(_, i)| i.w * i.h >= 0.5 * area)
            .max_by(|a, b| (a.1.w * a.1.h).total_cmp(&(b.1.w * b.1.h)))
        else {
            continue;
        };
        let seen = match was_drawn {
            Some((_, seen)) => seen,
            None => {
                if !go_on(pi + 1, pages) {
                    return None;
                }
                match rec.recognize(&img.data) {
                    Ok(seen) => seen,
                    Err(_) => continue,
                }
            }
        };
        if seen.sure < USABLE {
            continue;
        }
        let sure = seen.sure;
        let mut regions = seen.regions;
        // A table whose cells form an even grid is rebuilt as a table:
        // its words stay text, and the lines of the grid are drawn in for
        // the layout to find. Any other table stays a picture.
        let mut drawn_lines: Vec<[f32; 4]> = Vec::new();
        regions.retain(|r| {
            if r.kind != Kind::Table {
                return true;
            }
            match grid(r, &seen.lines) {
                Some(g) => {
                    drawn_lines.extend(g);
                    false
                }
                None => true,
            }
        });
        let lines: Vec<Line> = seen
            .lines
            .into_iter()
            .filter(|l| l.bottom > l.top && !l.words.is_empty())
            // Words inside a picture, a formula or a table stay part of
            // the picture; running heads and page numbers are left out.
            .filter(|l| {
                !regions
                    .iter()
                    .any(|r| r.kind != Kind::Heading && r.holds(l))
            })
            .collect();
        let chars: usize = lines
            .iter()
            .flat_map(|l| l.words.iter())
            .map(|w| w.text.chars().filter(|c| c.is_alphanumeric()).count())
            .sum();
        // A photograph with a caption or a sign in it is still a picture.
        if chars >= 40 {
            if sure < SHAKY {
                shaky += 1;
            }
            read.push((pi, ii, lines, regions, drawn_lines));
        }
    }

    // The box round a line hugs its ink, so lines of the same type differ
    // in height. Give every line of ordinary size the same size, or the
    // paragraphs fall apart.
    let heights: Vec<f32> = read
        .iter()
        .flat_map(|(pi, ii, lines, _, _)| {
            let h = raw.pages[*pi].images[*ii].h;
            lines.iter().map(move |l| {
                let ink = (l.bottom - l.top) * h;
                // Without descenders the box is about a fifth shorter.
                if tails(l) { ink } else { ink * 1.22 }
            })
        })
        .collect();
    let usual = median(heights);

    for (pi, ii, lines, regions, drawn_lines) in &read {
        let page = &mut raw.pages[*pi];
        let img = page.images.remove(*ii);
        for l in drawn_lines {
            let (x0, x1) = (img.x + l[0] * img.w, img.x + l[2] * img.w);
            let (y0, y1) = (img.y + l[1] * img.h, img.y + l[3] * img.h);
            page.rules.push(crate::pdf::Rule {
                x0: x0 - 0.25,
                y0: y0 - 0.25,
                x1: x1 + 0.25,
                y1: y1 + 0.25,
            });
        }
        page.images.extend(cut_out(&img, regions));
        // Marks stacked above and below letters (Thai, Hindi, Vietnamese)
        // make the box of a line taller here and there. A line that sits
        // at the usual distance from the lines above and below it is still
        // a line of the same text.
        let stands = |l: &Line| l.base.unwrap_or(l.bottom);
        let steps: Vec<f32> = lines
            .windows(2)
            .map(|p| stands(&p[1]) - stands(&p[0]))
            .filter(|d| *d > 0.0)
            .collect();
        let step = median(steps);
        let even = |a: &Line, b: &Line| {
            let d = stands(b) - stands(a);
            step > 0.0 && d > 0.8 * step && d < 1.2 * step
        };
        for (li, l) in lines.iter().enumerate() {
            let heading = regions
                .iter()
                .any(|r| r.kind == Kind::Heading && r.holds(l));
            let hang = tails(l);
            let ink = (l.bottom - l.top) * img.h;
            let full = if hang { ink } else { ink * 1.22 };
            let between = li > 0
                && li + 1 < lines.len()
                && even(&lines[li - 1], l)
                && even(l, &lines[li + 1]);
            let ordinary = usual > 0.0
                && full > 0.72 * usual
                && (full < 1.3 * usual || (between && !heading && full < 1.9 * usual));
            let full = if ordinary { usual } else { full };
            let size = ((full * 0.86) * 2.0).round() / 2.0;
            let bottom = img.y + l.bottom * img.h;
            let base = match l.base {
                Some(b) if b > l.top && b <= l.bottom => img.y + b * img.h,
                _ if hang => bottom - 0.2 * full,
                _ => bottom,
            };
            let mut prev_end: Option<f32> = None;
            for w in &l.words {
                let n = w.text.chars().count().max(1) as f32;
                let (x0, x1) = (img.x + w.x0 * img.w, img.x + w.x1 * img.w);
                if let Some(end) = prev_end {
                    page.glyphs.push(Glyph {
                        ch: ' ',
                        x: end,
                        w: (x0 - end).max(0.0),
                        base,
                        size,
                        bold: false,
                        italic: false,
                        mono: false,
                        tag: 0,
                    });
                }
                let step = (x1 - x0).max(0.0) / n;
                // Right-to-left writing starts at the right end of the word.
                let rtl = w.text.chars().any(right_to_left);
                for (k, ch) in w.text.chars().enumerate() {
                    let k = if rtl { n as usize - 1 - k } else { k };
                    page.glyphs.push(Glyph {
                        ch,
                        x: x0 + k as f32 * step,
                        w: step,
                        base,
                        size: size.max(1.0),
                        bold: heading,
                        italic: false,
                        mono: false,
                        tag: 0,
                    });
                }
                prev_end = Some(x1);
            }
        }
    }
    raw.recognized_pages = read.len();
    raw.redrawn_pages = redrawn.min(read.len());
    raw.unsure_pages = shaky.min(read.len());
    Some(read.len())
}
