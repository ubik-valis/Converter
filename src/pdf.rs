//! PDF reading. Everything engine-specific lives here; the rest of the crate
//! only sees [`RawDoc`].

use crate::error::Error;
use pdf_oxide::elements::PathOperation;
use pdf_oxide::extractors::images::{ColorSpace, ImageData};
use pdf_oxide::layout::TextChar;
use pdf_oxide::object::Object;
use pdf_oxide::structure::{StructChild, StructElem, StructType};
use pdf_oxide::{Destination, OutlineItem, PdfDocument};
use std::collections::HashMap;

/// One glyph, in display coordinates: origin top-left, y grows downwards,
/// unit is the PDF point, page rotation already applied.
#[derive(Clone, Debug)]
pub struct Glyph {
    pub ch: char,
    pub x: f32,
    /// Advance width; 0 when the engine could not tell.
    pub w: f32,
    /// Baseline.
    pub base: f32,
    pub size: f32,
    pub bold: bool,
    pub italic: bool,
    pub mono: bool,
    /// Block this glyph belongs to in a tagged PDF: index + 1 into
    /// [`RawDoc::tags`], 0 when untagged.
    pub tag: u32,
}

/// What a tagged PDF says a block of text is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// Level 1 to 6; 0 when the tag gives none.
    Heading(u8),
    Para,
    ListItem,
    Cell,
    Other,
}

#[derive(Clone, Debug)]
pub struct RawImage {
    /// Description from the PDF's tags.
    pub alt: Option<String>,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub data: Vec<u8>,
    pub mime: &'static str,
    pub px_w: u32,
    pub px_h: u32,
}

/// A straight drawn line (or thin bar), axis-aligned, in display coordinates.
#[derive(Clone, Copy, Debug)]
pub struct Rule {
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
}

#[derive(Clone, Debug, Default)]
pub struct RawPage {
    pub width: f32,
    pub height: f32,
    pub glyphs: Vec<Glyph>,
    pub images: Vec<RawImage>,
    pub rules: Vec<Rule>,
    /// Drawn shapes that are not straight lines: parts of charts and
    /// diagrams, backgrounds, text set as outlines.
    pub shapes: usize,
    /// Set by layout analysis when it flips a right-to-left page.
    pub mirrored: bool,
    /// The page drawn as a picture, when its text cannot be decoded and
    /// text recognition may read it instead.
    pub drawn: Option<RawImage>,
    /// The page drawn as a picture, when it has signs of mathematics:
    /// formulas set on their own lines may be cut out of it.
    pub view: Option<RawImage>,
}

#[derive(Clone, Debug)]
pub struct RawOutline {
    pub title: String,
    pub page: Option<usize>,
    pub children: Vec<RawOutline>,
}

#[derive(Clone, Debug, Default)]
pub struct RawDoc {
    pub title: Option<String>,
    pub author: Option<String>,
    pub subject: Option<String>,
    pub language: Option<String>,
    pub outline: Vec<RawOutline>,
    pub pages: Vec<RawPage>,
    pub warnings: Vec<String>,
    /// Blocks of a tagged PDF, in logical order; empty when the PDF is not
    /// tagged or its tags cover too little of the text to be trusted.
    pub tags: Vec<Role>,
    /// Pages whose text was read off a picture by text recognition.
    pub recognized_pages: usize,
    /// How many of those were not scans: their text could not be decoded,
    /// so they were drawn and read from the picture.
    pub redrawn_pages: usize,
    /// Of those, pages the recogniser was not sure about.
    pub unsure_pages: usize,
}

/// The structure tree of a tagged PDF, flattened to what layout needs.
#[derive(Default)]
struct Tagging {
    roles: Vec<Role>,
    /// (page, marked-content id) -> index + 1 into `roles`.
    block_of: HashMap<(u32, u32), u32>,
    /// Pictures in logical order: the page each is on.
    figures: Vec<Option<u32>>,
}

/// `/Alt` of every `Figure` element, in the order of the structure tree.
/// (The engine's own tree does not carry it.)
fn figure_alts(doc: &PdfDocument) -> Vec<Option<String>> {
    fn walk(
        doc: &PdfDocument,
        node: &Object,
        depth: usize,
        budget: &mut usize,
        out: &mut Vec<Option<String>>,
    ) {
        if depth > 200 || *budget == 0 {
            return;
        }
        *budget -= 1;
        let Ok(node) = doc.resolve_object(node) else {
            return;
        };
        if let Some(list) = node.as_array() {
            for k in list {
                walk(doc, k, depth + 1, budget, out);
            }
            return;
        }
        let Some(d) = node.as_dict() else { return };
        let Some(kind) = d.get("S").and_then(|s| doc.resolve_object(s).ok()) else {
            return;
        };
        if kind.as_name() == Some("Figure") {
            let alt = d
                .get("Alt")
                .and_then(|a| doc.resolve_object(a).ok())
                .and_then(|a| a.as_string().map(decode_text))
                .map(|a| a.split_whitespace().collect::<Vec<_>>().join(" "))
                .filter(|a| !a.is_empty());
            out.push(alt);
        }
        if let Some(k) = d.get("K") {
            walk(doc, k, depth + 1, budget, out);
        }
    }
    let mut out = Vec::new();
    let root = doc
        .catalog()
        .ok()
        .and_then(|c| c.as_dict().and_then(|c| c.get("StructTreeRoot").cloned()))
        .and_then(|r| doc.resolve_object(&r).ok());
    if let Some(k) = root
        .as_ref()
        .and_then(|r| r.as_dict())
        .and_then(|r| r.get("K"))
    {
        walk(doc, k, 0, &mut 500_000, &mut out);
    }
    out
}

fn tagging(doc: &PdfDocument) -> Option<Tagging> {
    let info = doc.mark_info().ok()?;
    if !info.is_structure_reliable() {
        return None;
    }
    let tree = doc.structure_tree().ok()??;
    fn first_page(e: &StructElem) -> Option<u32> {
        e.page.or_else(|| {
            e.children.iter().find_map(|c| match c {
                StructChild::MarkedContentRef { page, .. } => Some(*page),
                StructChild::StructElem(k) => first_page(k),
                StructChild::ObjectRef(..) => None,
            })
        })
    }
    fn walk(e: &StructElem, block: u32, depth: usize, t: &mut Tagging) {
        if depth > 200 || t.roles.len() > 2_000_000 {
            return;
        }
        let role = match &e.struct_type {
            StructType::H => Some(Role::Heading(0)),
            StructType::P => Some(Role::Para),
            StructType::LI => Some(Role::ListItem),
            StructType::TD | StructType::TH => Some(Role::Cell),
            StructType::Figure | StructType::Formula | StructType::Code => Some(Role::Other),
            StructType::Custom(name) => match name.as_str() {
                "Title" => Some(Role::Heading(0)),
                "Caption" | "TOCI" => Some(Role::Para),
                _ => None,
            },
            other => other.heading_level().map(Role::Heading),
        };
        if e.struct_type == StructType::Figure {
            t.figures.push(first_page(e));
        }
        // The outermost block wins: a list item keeps its label and body
        // together, a table cell its paragraphs.
        let block = match role {
            Some(r) if block == 0 => {
                t.roles.push(r);
                t.roles.len() as u32
            }
            _ => block,
        };
        for c in &e.children {
            match c {
                StructChild::StructElem(k) => walk(k, block, depth + 1, t),
                StructChild::MarkedContentRef { mcid, scope, .. } => {
                    if let (Some(page), true) = (scope.page(), block > 0) {
                        t.block_of.entry((page, *mcid)).or_insert(block);
                    }
                }
                StructChild::ObjectRef(..) => {}
            }
        }
    }
    let mut t = Tagging::default();
    for e in &tree.root_elements {
        walk(e, 0, 0, &mut t);
    }
    (!t.block_of.is_empty()).then_some(t)
}

fn decode_text(bytes: &[u8]) -> String {
    let s: String = if bytes.starts_with(&[0xfe, 0xff]) {
        let units: Vec<u16> = bytes[2..]
            .chunks_exact(2)
            .map(|c| u16::from_be_bytes([c[0], c[1]]))
            .collect();
        String::from_utf16_lossy(&units)
    } else if bytes.starts_with(&[0xff, 0xfe]) {
        let units: Vec<u16> = bytes[2..]
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        String::from_utf16_lossy(&units)
    } else if bytes.starts_with(&[0xef, 0xbb, 0xbf]) {
        String::from_utf8_lossy(&bytes[3..]).into_owned()
    } else {
        // PDFDocEncoding matches Latin-1 for everything that matters here.
        bytes.iter().map(|&b| b as char).collect()
    };
    s.chars()
        .filter(|c| !c.is_control())
        .collect::<String>()
        .trim()
        .to_string()
}

fn info_string(doc: &PdfDocument, info: &Object, key: &str) -> Option<String> {
    let v = info.as_dict()?.get(key)?;
    let v = doc.resolve_object(v).ok()?;
    let s = decode_text(v.as_string()?);
    if s.is_empty() { None } else { Some(s) }
}

fn outline(doc: &PdfDocument, items: &[OutlineItem], depth: usize) -> Vec<RawOutline> {
    if depth > 16 {
        return Vec::new();
    }
    items
        .iter()
        .filter_map(|it| {
            let title: String = it
                .title
                .chars()
                .filter(|c| !c.is_control())
                .collect::<String>()
                .trim()
                .to_string();
            let page = match &it.dest {
                Some(Destination::PageIndex(p)) => Some(*p),
                Some(Destination::Named(n)) => doc.resolve_named_destination(n).ok().flatten(),
                None => None,
            };
            let children = outline(doc, &it.children, depth + 1);
            if title.is_empty() && children.is_empty() {
                None
            } else {
                Some(RawOutline {
                    title,
                    page,
                    children,
                })
            }
        })
        .collect()
}

fn font_flags(name: &str) -> (bool, bool, bool) {
    let n = name.to_ascii_lowercase();
    let bold = ["bold", "black", "heavy", "semibold", "demi"]
        .iter()
        .any(|k| n.contains(k));
    let italic = n.contains("italic") || n.contains("oblique");
    let mono = ["mono", "courier", "consolas", "menlo", "typewriter"]
        .iter()
        .any(|k| n.contains(k));
    (bold, italic, mono)
}

struct Xform {
    bx: f32,
    by: f32,
    bw: f32,
    bh: f32,
    rot: i32,
}

impl Xform {
    fn size(&self) -> (f32, f32) {
        if self.rot == 90 || self.rot == 270 {
            (self.bh, self.bw)
        } else {
            (self.bw, self.bh)
        }
    }
    /// PDF user space -> display space (top-left origin, y down).
    fn point(&self, x: f32, y: f32) -> (f32, f32) {
        let (xr, yr) = (x - self.bx, y - self.by);
        let (xd, yu) = match self.rot {
            90 => (yr, self.bw - xr),
            180 => (self.bw - xr, self.bh - yr),
            270 => (self.bh - yr, xr),
            _ => (xr, yr),
        };
        (xd, self.size().1 - yu)
    }
}

/// Read a PDF into the raw page model.
pub fn load(bytes: Vec<u8>) -> Result<RawDoc, Error> {
    load_with(bytes, false)
}

/// A character the PDF's fonts give no meaning to.
pub(crate) fn undecodable(ch: char) -> bool {
    let c = ch as u32;
    ch == '\u{fffd}' || (0xe000..=0xf8ff).contains(&c) || c >= 0xf0000
}

/// A sign that hardly occurs outside formulas.
fn mathematical(ch: char) -> bool {
    matches!(ch, '=' | '\u{b1}' | '\u{d7}' | '\u{f7}')
        || matches!(ch as u32, 0x2200..=0x22ff | 0x27c0..=0x27ef | 0x2980..=0x2aff | 0x1d400..=0x1d7ff)
}

/// Like [`load`]; with `draw`, pages whose text cannot be decoded are also
/// drawn as pictures, for text recognition to read.
pub fn load_with(bytes: Vec<u8>, draw: bool) -> Result<RawDoc, Error> {
    // The engine is defensive, but a panic on hostile input must never take
    // the caller down with it.
    match std::panic::catch_unwind(move || load_inner(bytes, draw)) {
        Ok(r) => r,
        Err(_) => Err(Error::Internal("the PDF engine failed on this file".into())),
    }
}

/// The page as a picture, sharp enough to read.
fn draw_page(doc: &PdfDocument, pi: usize, width: f32, height: f32) -> Option<RawImage> {
    let mut opts = pdf_oxide::rendering::RenderOptions::default();
    opts.dpi = 200;
    let r = pdf_oxide::rendering::render_page(doc, pi, &opts).ok()?;
    Some(RawImage {
        alt: None,
        x: 0.0,
        y: 0.0,
        w: width,
        h: height,
        data: r.data,
        mime: "image/png",
        px_w: r.width,
        px_h: r.height,
    })
}

/// Where the drawings of a page are, and of how many parts each is made:
/// groups of drawn shapes that touch or nearly touch, with at least one
/// curve or slanted line among them (a grid of straight lines is a table),
/// together with the few words that label them.
fn drawings(
    drawn: &[([f32; 4], bool)],
    page: &RawPage,
    turned: &[(f32, f32)],
) -> Vec<([f32; 4], usize)> {
    let n = drawn.len();
    if n < 5 {
        return Vec::new();
    }
    const NEAR: f32 = 6.0;
    let mut group: Vec<usize> = (0..n).collect();
    fn top(g: &mut [usize], mut i: usize) -> usize {
        while g[i] != i {
            g[i] = g[g[i]];
            i = g[i];
        }
        i
    }
    for a in 0..n {
        for b in a + 1..n {
            let (p, q) = (&drawn[a].0, &drawn[b].0);
            if p[0] <= q[2] + NEAR
                && q[0] <= p[2] + NEAR
                && p[1] <= q[3] + NEAR
                && q[1] <= p[3] + NEAR
            {
                let (ra, rb) = (top(&mut group, a), top(&mut group, b));
                group[ra] = rb;
            }
        }
    }
    let mut found: std::collections::BTreeMap<usize, ([f32; 4], usize, bool)> = Default::default();
    for i in 0..n {
        let g = top(&mut group, i);
        let (b, bent) = &drawn[i];
        let e = found.entry(g).or_insert((*b, 0, false));
        e.0 = [
            e.0[0].min(b[0]),
            e.0[1].min(b[1]),
            e.0[2].max(b[2]),
            e.0[3].max(b[3]),
        ];
        e.1 += 1;
        e.2 |= *bent;
    }
    let mut sizes: Vec<f32> = page.glyphs.iter().map(|g| g.size).collect();
    sizes.sort_by(f32::total_cmp);
    let body = sizes.get(sizes.len() / 2).copied().unwrap_or(10.0);
    let mut out: Vec<([f32; 4], usize)> = Vec::new();
    for (mut b, parts, bent) in found.into_values() {
        let (w, h) = (b[2] - b[0], b[3] - b[1]);
        if !bent || parts < 5 || w < 40.0 || h < 40.0 || w * h > 0.7 * page.width * page.height {
            continue;
        }
        let within = |b: &[f32; 4], m: f32, x: f32, y: f32| {
            x >= b[0] - m && x <= b[2] + m && y >= b[1] - m && y <= b[3] + m
        };
        // A box drawn round running text is not a drawing.
        let words = page
            .glyphs
            .iter()
            .filter(|g| within(&b, 0.0, g.x, g.base))
            .count();
        if words > 400 {
            continue;
        }
        // Labels just outside: the names of the axes, a legend.
        let m = 1.5 * body;
        let shape = b;
        for g in &page.glyphs {
            if within(&shape, m, g.x + g.w / 2.0, g.base - 0.3 * g.size) {
                b[0] = b[0].min(g.x);
                b[2] = b[2].max(g.x + g.w);
                b[1] = b[1].min(g.base - g.size);
                b[3] = b[3].max(g.base + 0.3 * g.size);
            }
        }
        for &(x, y) in turned {
            if within(&shape, 2.0 * m, x, y) {
                b[0] = b[0].min(x - body);
                b[2] = b[2].max(x + body);
                b[1] = b[1].min(y - body);
                b[3] = b[3].max(y + body);
            }
        }
        b = [
            (b[0] - 2.0).max(0.0),
            (b[1] - 2.0).max(0.0),
            (b[2] + 2.0).min(page.width),
            (b[3] + 2.0).min(page.height),
        ];
        out.push((b, parts));
    }
    out
}

fn load_inner(bytes: Vec<u8>, draw: bool) -> Result<RawDoc, Error> {
    if !bytes.windows(5).take(1024).any(|w| w == b"%PDF-") {
        return Err(Error::InvalidPdf("missing PDF header".into()));
    }
    let doc = PdfDocument::from_bytes(bytes).map_err(|e| Error::InvalidPdf(e.to_string()))?;
    if doc.is_encrypted() {
        // An empty user password is the normal case for "protected" PDFs that
        // open without a prompt. Anything else needs a password we don't have.
        match doc.authenticate(b"") {
            Ok(true) => {}
            _ => return Err(Error::PasswordRequired),
        }
        if let Some(p) = doc.permissions() {
            if !p.copy {
                return Err(Error::ExtractionNotPermitted);
            }
        }
    }
    let n = doc
        .page_count()
        .map_err(|e| Error::InvalidPdf(e.to_string()))?;
    if n == 0 {
        return Err(Error::Empty);
    }

    let mut out = RawDoc::default();
    if let Some(Some(info)) = doc
        .trailer()
        .as_dict()
        .map(|t| t.get("Info").and_then(|i| doc.resolve_object(i).ok()))
    {
        out.title = info_string(&doc, &info, "Title");
        out.author = info_string(&doc, &info, "Author");
        out.subject = info_string(&doc, &info, "Subject");
    }
    if let Ok(cat) = doc.catalog() {
        if let Some(l) = cat
            .as_dict()
            .and_then(|c| c.get("Lang"))
            .and_then(|l| doc.resolve_object(l).ok())
        {
            if let Some(s) = l.as_string() {
                let s = decode_text(s);
                if !s.is_empty()
                    && s.len() <= 16
                    && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
                {
                    out.language = Some(s);
                }
            }
        }
    }
    if let Ok(Some(items)) = doc.get_outline() {
        out.outline = outline(&doc, &items, 0);
    }

    let tagged = tagging(&doc);
    let mut rotated_dropped = 0usize;
    let mut failed_pages = 0usize;
    for pi in 0..n {
        let rot = doc.get_page_rotation(pi).unwrap_or(0).rem_euclid(360);
        let (bx, by, bw, bh) = match doc
            .get_page_visible_box(pi)
            .or_else(|_| doc.get_page_media_box(pi))
        {
            Ok((x0, y0, x1, y1)) => (x0.min(x1), y0.min(y1), (x1 - x0).abs(), (y1 - y0).abs()),
            Err(_) => (0.0, 0.0, 612.0, 792.0),
        };
        let (bw, bh) = if bw > 1.0 && bh > 1.0 {
            (bw, bh)
        } else {
            (612.0, 792.0)
        };
        let xf = Xform {
            bx,
            by,
            bw,
            bh,
            rot,
        };
        let (width, height) = xf.size();
        let mut page = RawPage {
            width,
            height,
            ..Default::default()
        };

        // Sideways letters, and everything drawn: (box, whether it has a
        // curve or a slanted line).
        let mut turned: Vec<(f32, f32)> = Vec::new();
        let mut drawn: Vec<([f32; 4], bool)> = Vec::new();
        match doc.extract_chars(pi) {
            Ok(chars) => {
                let chars = repair_unknown(&doc, pi, chars);
                for c in chars {
                    let rel = (c.rotation_degrees - rot as f32).rem_euclid(360.0);
                    if rel > 5.0 && rel < 355.0 {
                        rotated_dropped += 1;
                        // It may be the label of a drawing.
                        let at = xf.point(c.origin_x, c.origin_y);
                        if at.0.is_finite() && at.1.is_finite() {
                            turned.push(at);
                        }
                        continue;
                    }
                    if c.char.is_control() || c.font_size <= 0.0 || !c.font_size.is_finite() {
                        continue;
                    }
                    let (x, base) = xf.point(c.origin_x, c.origin_y);
                    if !x.is_finite() || !base.is_finite() {
                        continue;
                    }
                    // Glyphs fully outside the visible page are not content.
                    if x < -c.font_size
                        || x > width + 1.0
                        || base < -1.0
                        || base > height + c.font_size
                    {
                        continue;
                    }
                    let (nb, ni, nm) = font_flags(&c.font_name);
                    let tag = match (&tagged, c.mcid) {
                        (Some(t), Some(m)) => t.block_of.get(&(pi as u32, m)).copied().unwrap_or(0),
                        _ => 0,
                    };
                    page.glyphs.push(Glyph {
                        ch: c.char,
                        x,
                        w: if rot == 0 {
                            c.advance_width.max(0.0)
                        } else {
                            0.0
                        },
                        base,
                        size: c.font_size,
                        bold: nb || (c.font_weight as u16) >= 600,
                        italic: ni || c.is_italic,
                        mono: nm || c.is_monospace,
                        tag,
                    });
                }
            }
            Err(_) => failed_pages += 1,
        }

        // Browsers and some word processors draw list bullets as small
        // filled shapes instead of text. Give those lines a real bullet.
        if let Ok(paths) = doc.extract_paths(pi) {
            // Straight lines, for finding tables.
            for p in paths.iter().take(20000) {
                let mut add = |ax: f32, ay: f32, bx: f32, by: f32| {
                    let (x0, y0) = xf.point(ax, ay);
                    let (x1, y1) = xf.point(bx, by);
                    let r = Rule {
                        x0: x0.min(x1),
                        y0: y0.min(y1),
                        x1: x0.max(x1),
                        y1: y0.max(y1),
                    };
                    let (w, h) = (r.x1 - r.x0, r.y1 - r.y0);
                    if page.rules.len() < 4000 && ((w >= 8.0 && h <= 3.0) || (h >= 8.0 && w <= 3.0))
                    {
                        page.rules.push(r);
                    }
                };
                let b = &p.bbox;
                if b.width > 3.0 && b.height > 3.0 {
                    page.shapes += 1;
                }
                if drawn.len() < 3000 && b.width * b.height < 0.5 * width * height {
                    let (ax, ay) = xf.point(b.x, b.y);
                    let (bx, by) = xf.point(b.x + b.width, b.y + b.height);
                    let mut at: Option<(f32, f32)> = None;
                    let mut bent = false;
                    for op in &p.operations {
                        match *op {
                            PathOperation::MoveTo(x, y) => at = Some((x, y)),
                            PathOperation::LineTo(x, y) => {
                                if let Some((cx, cy)) = at {
                                    bent |= (x - cx).abs() > 1.5 && (y - cy).abs() > 1.5;
                                }
                                at = Some((x, y));
                            }
                            PathOperation::CurveTo(..) => bent = true,
                            _ => {}
                        }
                    }
                    if [ax, ay, bx, by].iter().all(|v| v.is_finite()) {
                        drawn.push(([ax.min(bx), ay.min(by), ax.max(bx), ay.max(by)], bent));
                    }
                }
                if b.width <= 3.0 || b.height <= 3.0 {
                    add(b.x, b.y, b.x + b.width, b.y + b.height);
                } else if p.stroke_color.is_some() && p.fill_color.is_none() {
                    // An outlined box or a polyline: take its straight edges.
                    let inside = |x: f32, y: f32| {
                        x >= b.x - 1.0
                            && x <= b.x + b.width + 1.0
                            && y >= b.y - 1.0
                            && y <= b.y + b.height + 1.0
                    };
                    let (mut start, mut cur): (Option<(f32, f32)>, Option<(f32, f32)>) =
                        (None, None);
                    for op in &p.operations {
                        match *op {
                            PathOperation::MoveTo(x, y) => {
                                start = Some((x, y));
                                cur = start;
                            }
                            PathOperation::LineTo(x, y) => {
                                if let Some((cx, cy)) = cur {
                                    if inside(x, y) && inside(cx, cy) {
                                        add(cx, cy, x, y);
                                    }
                                }
                                cur = Some((x, y));
                            }
                            PathOperation::ClosePath => {
                                if let (Some((cx, cy)), Some((sx, sy))) = (cur, start) {
                                    if inside(sx, sy) && inside(cx, cy) {
                                        add(cx, cy, sx, sy);
                                    }
                                }
                                cur = start;
                            }
                            PathOperation::Rectangle(x, y, w, h) => {
                                if inside(x, y) && inside(x + w, y + h) {
                                    add(x, y, x + w, y);
                                    add(x, y + h, x + w, y + h);
                                    add(x, y, x, y + h);
                                    add(x + w, y, x + w, y + h);
                                }
                            }
                            PathOperation::CurveTo(.., x, y) => cur = Some((x, y)),
                        }
                    }
                }
            }
            let mut bullets = Vec::new();
            for p in paths.iter().filter(|p| p.fill_color.is_some()).take(2000) {
                let (w, h) = (p.bbox.width, p.bbox.height);
                if !(1.5..=8.0).contains(&w)
                    || !(1.5..=8.0).contains(&h)
                    || w / h < 0.6
                    || w / h > 1.6
                {
                    continue;
                }
                let (x0, y0) = xf.point(p.bbox.x, p.bbox.y);
                let (x1, y1) = xf.point(p.bbox.x + w, p.bbox.y + h);
                let (left, right, cy) = (x0.min(x1), x0.max(x1), (y0 + y1) / 2.0);
                let on_line =
                    |g: &&Glyph| cy < g.base - 0.1 * g.size && cy > g.base - 0.75 * g.size;
                // The text that follows the shape; nothing may precede it
                // closely (that would be a shape inside a line of text).
                let Some(first) = page
                    .glyphs
                    .iter()
                    .filter(on_line)
                    .filter(|g| g.x >= right)
                    .min_by(|a, b| a.x.total_cmp(&b.x))
                else {
                    continue;
                };
                if page
                    .glyphs
                    .iter()
                    .filter(on_line)
                    .any(|g| g.x < left && left - g.x < 2.0 * g.size)
                {
                    continue;
                }
                let gap = first.x - right;
                if gap > 0.0 && gap <= 3.0 * first.size && right - left <= 0.8 * first.size {
                    bullets.push(Glyph {
                        ch: '\u{2022}',
                        x: left,
                        w: if rot == 0 { right - left } else { 0.0 },
                        base: first.base,
                        size: first.size,
                        bold: false,
                        italic: false,
                        mono: false,
                        tag: first.tag,
                    });
                }
            }
            page.glyphs.extend(bullets);
        }

        // Charts and diagrams drawn with lines and curves have no picture
        // in the PDF. The page is drawn once and they are cut out of it.
        let boxes = drawings(&drawn, &page, &turned);
        let mut whole: Option<RawImage> = None;
        if !boxes.is_empty() {
            whole = draw_page(&doc, pi, width, height);
        }
        if let Some(whole) = &whole
            && let Ok(img) = image::load_from_memory(&whole.data)
        {
            let (sx, sy) = (img.width() as f32 / width, img.height() as f32 / height);
            for (b, parts) in boxes {
                let (x0, y0) = ((b[0] * sx).floor() as u32, (b[1] * sy).floor() as u32);
                let x1 = ((b[2] * sx).ceil() as u32).min(img.width());
                let y1 = ((b[3] * sy).ceil() as u32).min(img.height());
                if x1 <= x0 + 8 || y1 <= y0 + 8 {
                    continue;
                }
                let mut data = Vec::new();
                if img
                    .crop_imm(x0, y0, x1 - x0, y1 - y0)
                    .write_to(
                        &mut std::io::Cursor::new(&mut data),
                        image::ImageFormat::Png,
                    )
                    .is_err()
                {
                    continue;
                }
                let inside = |x: f32, y: f32| x >= b[0] && x <= b[2] && y >= b[1] && y <= b[3];
                page.glyphs
                    .retain(|g| !inside(g.x + g.w / 2.0, g.base - 0.3 * g.size));
                page.rules
                    .retain(|r| !inside((r.x0 + r.x1) / 2.0, (r.y0 + r.y1) / 2.0));
                page.shapes = page.shapes.saturating_sub(parts);
                page.images.push(RawImage {
                    alt: None,
                    x: b[0],
                    y: b[1],
                    w: b[2] - b[0],
                    h: b[3] - b[1],
                    data,
                    mime: "image/png",
                    px_w: x1 - x0,
                    px_h: y1 - y0,
                });
            }
        }

        if let Ok(images) = doc.extract_images(pi) {
            for img in images {
                let Some(b) = img.bbox() else { continue };
                let (x0, y0) = xf.point(b.x, b.y);
                let (x1, y1) = xf.point(b.x + b.width, b.y + b.height);
                let (x, y, w, h) = (x0.min(x1), y0.min(y1), (x1 - x0).abs(), (y1 - y0).abs());
                if !(w.is_finite() && h.is_finite()) || w < 1.0 || h < 1.0 {
                    continue;
                }
                let (px_w, px_h) = (img.width(), img.height());
                if px_w == 0 || px_h == 0 {
                    continue;
                }
                let passthrough = matches!(img.data(), ImageData::Jpeg(_))
                    && matches!(
                        img.color_space(),
                        ColorSpace::DeviceRGB | ColorSpace::DeviceGray
                    )
                    && rot == 0;
                let (data, mime) = match img.data() {
                    ImageData::Jpeg(d) if passthrough => (d.clone(), "image/jpeg"),
                    _ => match img.to_png_bytes() {
                        Ok(d) => (d, "image/png"),
                        Err(_) => continue,
                    },
                };
                if data.is_empty() {
                    continue;
                }
                page.images.push(RawImage {
                    alt: None,
                    x,
                    y,
                    w,
                    h,
                    data,
                    mime,
                    px_w,
                    px_h,
                });
            }
        }
        if draw && page.glyphs.iter().any(|g| mathematical(g.ch)) {
            page.view = whole.or_else(|| draw_page(&doc, pi, width, height));
        }
        if draw {
            let spaces = page.glyphs.iter().filter(|g| g.ch.is_whitespace()).count();
            let marks = page.glyphs.iter().filter(|g| !g.ch.is_whitespace());
            let (bad, all) = marks.fold((0usize, 0usize), |(b, a), g| {
                (b + undecodable(g.ch) as usize, a + 1)
            });
            // Either most of it is unknown, or a good part is and the rest
            // runs on without a single space: letters taken for others.
            let lost = bad * 3 > all || (bad * 10 > all && spaces * 20 < all);
            if all >= 20 && lost {
                page.drawn = draw_page(&doc, pi, width, height);
            }
        }
        out.pages.push(page);
    }
    if let Some(t) = tagged {
        let alts = figure_alts(&doc);
        let described: Vec<(u32, String)> = if alts.len() == t.figures.len() {
            t.figures
                .iter()
                .zip(alts)
                .filter_map(|(p, a)| Some(((*p)?, a?)))
                .collect()
        } else {
            Vec::new()
        };
        // Tags are only worth following when they cover the text; page
        // headers and footers are legitimately left out.
        let (mut all, mut with) = (0usize, 0usize);
        for g in out.pages.iter().flat_map(|p| p.glyphs.iter()) {
            all += 1;
            with += (g.tag > 0) as usize;
        }
        if all > 0 && with * 5 >= all * 4 {
            out.tags = t.roles;
        } else {
            for g in out.pages.iter_mut().flat_map(|p| p.glyphs.iter_mut()) {
                g.tag = 0;
            }
        }
        // Descriptions go to the pictures of their page, in order, when
        // the two lists match up.
        for (pi, page) in out.pages.iter_mut().enumerate() {
            let alts: Vec<&String> = described
                .iter()
                .filter(|(p, _)| *p as usize == pi)
                .map(|(_, a)| a)
                .collect();
            if !alts.is_empty() && alts.len() == page.images.len() {
                for (img, alt) in page.images.iter_mut().zip(alts) {
                    img.alt = Some(alt.clone());
                }
            }
        }
    }
    if rotated_dropped > 0 {
        out.warnings.push(format!(
            "{rotated_dropped} rotated characters (watermarks or sideways text) were left out"
        ));
    }
    if failed_pages > 0 {
        out.warnings.push(format!(
            "{failed_pages} pages could not be read and were skipped"
        ));
    }
    Ok(out)
}

/// The engine's per-glyph path reports some mapped characters (ligatures,
/// typographic hyphens) as U+FFFD although its span path decodes them. Fill
/// those in from the spans, matching by position.
fn repair_unknown(doc: &PdfDocument, page: usize, chars: Vec<TextChar>) -> Vec<TextChar> {
    const UNKNOWN: char = '\u{fffd}';
    if !chars.iter().any(|c| c.char == UNKNOWN) {
        return chars;
    }
    let Ok(spans) = doc.extract_spans(page) else {
        return chars;
    };
    let mut known: Vec<(char, f32, f32, f32, usize)> = Vec::new();
    for (si, s) in spans.iter().enumerate() {
        let n = s.text.chars().count();
        if s.char_x_offsets.len() != n || s.char_widths.len() != n {
            continue;
        }
        for (k, ch) in s.text.chars().enumerate() {
            if ch != UNKNOWN {
                known.push((ch, s.char_x_offsets[k], s.bbox.y, s.char_widths[k], si));
            }
        }
    }
    let mut out: Vec<TextChar> = Vec::with_capacity(chars.len());
    let mut prev_repaired = false;
    for (i, c) in chars.iter().enumerate() {
        if c.char != UNKNOWN {
            prev_repaired = false;
            out.push(c.clone());
            continue;
        }
        // The glyph that starts here, plus the rest of a ligature: spans
        // split a ligature's width evenly between its letters.
        let Some(first) = known
            .iter()
            .position(|k| (k.2 - c.origin_y).abs() < 1.0 && (k.1 - c.origin_x).abs() < 0.3)
        else {
            // The second half of a glyph that was reported twice.
            if !prev_repaired {
                out.push(c.clone());
            }
            continue;
        };
        // Room the glyph takes: its reported advance, or the distance to the
        // next glyph on the line when that is more (advances can be off).
        let room = match chars.get(i + 1) {
            Some(n)
                if (n.origin_y - c.origin_y).abs() < 1.0
                    && n.origin_x > c.origin_x
                    && n.origin_x - c.origin_x < 2.0 * c.font_size =>
            {
                c.advance_width.max(n.origin_x - c.origin_x)
            }
            _ => c.advance_width,
        };
        let w = known[first].3;
        let mut last = first;
        while last + 1 < known.len()
            && known[last + 1].4 == known[first].4
            && (known[last + 1].3 - w).abs() < 0.01
            && w * (last + 2 - first) as f32 <= room + 0.1
        {
            last += 1;
        }
        for (n, k) in known[first..=last].iter().enumerate() {
            let mut g = c.clone();
            g.char = k.0;
            g.origin_x = c.origin_x + w * n as f32;
            g.advance_width = w;
            out.push(g);
        }
        prev_repaired = true;
    }
    out
}
