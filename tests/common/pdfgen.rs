//! Test-only PDF generator.
//!
//! Produces the same logical document in many physical encodings (text
//! operators, font types, file structures, coordinate systems) so the
//! converter can be checked against a known ground truth without shipping
//! third-party PDF files.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::io::Write as _;

// ---------------------------------------------------------------------------
// Options
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Style {
    Regular,
    Bold,
    Italic,
    Mono,
}

/// How text is written into the content stream.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TextMode {
    /// One `Tj` per style run, absolute `Tm` per line, word spacing via `Tw`.
    Line,
    /// `TJ` arrays with small kerning adjustments inside words.
    Kerned,
    /// Each word positioned on its own; no space glyphs at all (TeX style).
    PerWord,
    /// Each glyph positioned on its own; no space glyphs.
    PerChar,
    /// One text object per page, lines advanced with relative `Td`.
    Relative,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FontKind {
    /// Type1, WinAnsi, explicit /Widths, not embedded.
    Simple,
    /// Standard-14 names without widths (reader supplies metrics).
    Standard14,
    /// Type0 / Identity-H composite font; text only recoverable via ToUnicode.
    Type0,
}

#[derive(Clone, Debug)]
pub struct FileOpts {
    pub text_mode: TextMode,
    pub font_kind: FontKind,
    pub compress: bool,
    /// PDF 1.5 cross-reference stream plus object streams.
    pub xref_stream: bool,
    /// Top-left origin via a flipped CTM (Chrome / Cairo / Skia style).
    pub flip_ctm: bool,
    /// Scale applied through the CTM; coordinates and sizes are divided by it.
    pub scale_ctm: f32,
    pub nested_page_tree: bool,
    pub split_content: bool,
    pub form_xobject: bool,
    pub media_origin: (f32, f32),
    /// 0 or 90. With 90 the page is stored landscape and rotated for display.
    pub rotate: i32,
    /// Use fi / fl ligature glyphs.
    pub ligatures: bool,
    /// Omit the ToUnicode map of Type0 fonts (text becomes unrecoverable).
    pub omit_tounicode: bool,
    pub crlf: bool,
    /// Standard security handler, 40-bit RC4 (revision 2).
    pub encrypt: Option<Encrypt>,
}

#[derive(Clone, Debug)]
pub struct Encrypt {
    pub user_password: String,
    /// The /P permission bits. -4 allows everything; clearing bit 5
    /// (value 16) forbids copying and extraction.
    pub permissions: i32,
}

impl Default for FileOpts {
    fn default() -> Self {
        FileOpts {
            text_mode: TextMode::Line,
            font_kind: FontKind::Simple,
            compress: false,
            xref_stream: false,
            flip_ctm: false,
            scale_ctm: 1.0,
            nested_page_tree: false,
            split_content: false,
            form_xobject: false,
            media_origin: (0.0, 0.0),
            rotate: 0,
            ligatures: false,
            omit_tounicode: false,
            crlf: false,
            encrypt: None,
        }
    }
}

// ---------------------------------------------------------------------------
// Document model
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct Seg {
    pub style: Style,
    pub text: String,
    /// Font size multiplier relative to the line size.
    pub scale: f32,
    /// Baseline shift in points (positive = up).
    pub rise: f32,
}

impl Seg {
    pub fn new(style: Style, text: impl Into<String>) -> Seg {
        Seg {
            style,
            text: text.into(),
            scale: 1.0,
            rise: 0.0,
        }
    }
}

#[derive(Clone, Debug)]
pub struct LineItem {
    pub x: f32,
    /// Baseline, PDF coordinates (origin bottom-left of the displayed page).
    pub y: f32,
    pub size: f32,
    pub word_space: f32,
    pub segs: Vec<Seg>,
}

#[derive(Clone, Debug)]
pub enum Item {
    Line(LineItem),
    Image {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        img: usize,
    },
    InlineImage {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        pw: u32,
        ph: u32,
        gray: Vec<u8>,
    },
    Rule {
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        width: f32,
    },
    Raw(String),
}

#[derive(Clone, Debug, Default)]
pub struct Page {
    pub w: f32,
    pub h: f32,
    pub items: Vec<Item>,
}

#[derive(Clone, Debug)]
pub enum ColorSpace {
    Gray,
    Rgb,
    Cmyk,
    Indexed(Vec<[u8; 3]>),
}

#[derive(Clone, Debug)]
pub enum ImageSpec {
    Jpeg {
        w: u32,
        h: u32,
        data: Vec<u8>,
        gray: bool,
    },
    Raw {
        w: u32,
        h: u32,
        cs: ColorSpace,
        bpc: u8,
        data: Vec<u8>,
        smask: Option<Vec<u8>>,
    },
}

#[derive(Clone, Debug)]
pub struct Outline {
    pub title: String,
    pub page: usize,
    pub y: f32,
    pub children: Vec<Outline>,
}

/// One element of the structure tree of a tagged PDF.
#[derive(Clone, Debug)]
pub struct TagElem {
    /// Structure type, e.g. `P` or `H1`.
    pub role: String,
    pub alt: Option<String>,
    /// Marked content of this element: page index and id.
    pub mcs: Vec<(usize, u32)>,
}

#[derive(Clone, Debug, Default)]
pub struct PdfDoc {
    /// Structure elements; a tagged PDF is written when there are any.
    pub tags: Vec<TagElem>,
    pub pages: Vec<Page>,
    pub images: Vec<ImageSpec>,
    pub info: Vec<(&'static str, String)>,
    pub outline: Vec<Outline>,
    pub opts: FileOpts,
}

// ---------------------------------------------------------------------------
// Metrics (shared by the typesetter and the /Widths arrays)
// ---------------------------------------------------------------------------

/// Glyph advance in 1/1000 em.
pub fn char_w(c: char, style: Style) -> f32 {
    if style == Style::Mono {
        return 600.0;
    }
    match c {
        ' ' | '\u{a0}' => 250.0,
        'i' | 'j' | 'l' | '\'' | '.' | ',' | ';' | ':' | '!' | '|' | '\u{2019}' | '\u{2018}' => {
            278.0
        }
        'f' | 't' | 'r' | 'I' | '-' | '(' | ')' | '[' | ']' | '"' => 333.0,
        'm' | 'M' | 'W' => 833.0,
        'w' => 722.0,
        'A'..='Z' => 667.0,
        _ => 500.0,
    }
}

pub fn text_w(s: &str, style: Style, size: f32) -> f32 {
    s.chars().map(|c| char_w(c, style)).sum::<f32>() * size / 1000.0
}

fn winansi(c: char) -> Option<u8> {
    let u = c as u32;
    if u < 0x80 || (0xa0..=0xff).contains(&u) {
        return Some(u as u8);
    }
    let b = match c {
        '\u{20ac}' => 0x80,
        '\u{201a}' => 0x82,
        '\u{192}' => 0x83,
        '\u{201e}' => 0x84,
        '\u{2026}' => 0x85,
        '\u{2020}' => 0x86,
        '\u{2021}' => 0x87,
        '\u{2c6}' => 0x88,
        '\u{2030}' => 0x89,
        '\u{160}' => 0x8a,
        '\u{2039}' => 0x8b,
        '\u{152}' => 0x8c,
        '\u{17d}' => 0x8e,
        '\u{2018}' => 0x91,
        '\u{2019}' => 0x92,
        '\u{201c}' => 0x93,
        '\u{201d}' => 0x94,
        '\u{2022}' => 0x95,
        '\u{2013}' => 0x96,
        '\u{2014}' => 0x97,
        '\u{2dc}' => 0x98,
        '\u{2122}' => 0x99,
        '\u{161}' => 0x9a,
        '\u{203a}' => 0x9b,
        '\u{153}' => 0x9c,
        '\u{17e}' => 0x9e,
        '\u{178}' => 0x9f,
        _ => return None,
    };
    Some(b)
}

fn winansi_decode(b: u8) -> char {
    for u in 0x2000u32..0x2200 {
        if let Some(c) = char::from_u32(u) {
            if winansi(c) == Some(b) {
                return c;
            }
        }
    }
    for u in 0x100u32..0x300 {
        if let Some(c) = char::from_u32(u) {
            if winansi(c) == Some(b) {
                return c;
            }
        }
    }
    b as char
}

fn num(v: f32) -> String {
    let s = format!("{:.3}", v);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s.is_empty() || s == "-" || s == "-0" {
        "0".to_string()
    } else {
        s.to_string()
    }
}

const STYLES: [Style; 4] = [Style::Regular, Style::Bold, Style::Italic, Style::Mono];

fn font_res_name(style: Style) -> &'static str {
    match style {
        Style::Regular => "F1",
        Style::Bold => "F2",
        Style::Italic => "F3",
        Style::Mono => "F4",
    }
}

fn base_font(style: Style, kind: FontKind) -> String {
    match kind {
        FontKind::Standard14 => match style {
            Style::Regular => "Times-Roman",
            Style::Bold => "Times-Bold",
            Style::Italic => "Times-Italic",
            Style::Mono => "Courier",
        }
        .to_string(),
        _ => {
            let n = match style {
                Style::Regular => "TestSerif",
                Style::Bold => "TestSerif-Bold",
                Style::Italic => "TestSerif-Italic",
                Style::Mono => "TestMono",
            };
            if kind == FontKind::Type0 {
                format!("ABCDEF+{n}")
            } else {
                n.to_string()
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Glyph encoding
// ---------------------------------------------------------------------------

#[derive(Clone, PartialEq, Eq, Hash, Debug)]
enum Glyph {
    Ch(char),
    Fi,
    Fl,
}

impl Glyph {
    fn unicode(&self) -> String {
        match self {
            Glyph::Ch(c) => c.to_string(),
            Glyph::Fi => "fi".into(),
            Glyph::Fl => "fl".into(),
        }
    }
    fn width(&self, style: Style) -> f32 {
        self.unicode().chars().map(|c| char_w(c, style)).sum()
    }
    fn is_space(&self) -> bool {
        matches!(self, Glyph::Ch(' '))
    }
}

fn glyphs(text: &str, ligatures: bool, style: Style) -> Vec<Glyph> {
    let cs: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < cs.len() {
        if ligatures && style != Style::Mono && cs[i] == 'f' && i + 1 < cs.len() {
            if cs[i + 1] == 'i' {
                out.push(Glyph::Fi);
                i += 2;
                continue;
            }
            if cs[i + 1] == 'l' {
                out.push(Glyph::Fl);
                i += 2;
                continue;
            }
        }
        out.push(Glyph::Ch(cs[i]));
        i += 1;
    }
    out
}

#[derive(Default)]
struct CidMap {
    map: HashMap<Glyph, u16>,
    order: Vec<Glyph>,
}

impl CidMap {
    fn cid(&mut self, g: &Glyph) -> u16 {
        if let Some(c) = self.map.get(g) {
            return *c;
        }
        // Scrambled, non-Unicode ids so extraction really needs ToUnicode.
        let cid = 3 + (self.order.len() as u16) * 7 % 4001 + (self.order.len() as u16 / 571) * 4001;
        self.map.insert(g.clone(), cid);
        self.order.push(g.clone());
        cid
    }
}

struct Enc<'a> {
    opts: &'a FileOpts,
    cids: &'a mut CidMap,
}

impl Enc<'_> {
    fn string(&mut self, gs: &[Glyph]) -> String {
        if self.opts.font_kind == FontKind::Type0 {
            let mut s = String::from("<");
            for g in gs {
                let _ = write!(s, "{:04X}", self.cids.cid(g));
            }
            s.push('>');
            s
        } else {
            let mut s = String::from("(");
            for g in gs {
                let b = match g {
                    Glyph::Fi => 1,
                    Glyph::Fl => 2,
                    Glyph::Ch(c) => winansi(*c)
                        .unwrap_or_else(|| panic!("{c:?} is not WinAnsi; use FontKind::Type0")),
                };
                match b {
                    b'(' | b')' | b'\\' => {
                        s.push('\\');
                        s.push(b as char);
                    }
                    0x20..=0x7e => s.push(b as char),
                    _ => {
                        let _ = write!(s, "\\{:03o}", b);
                    }
                }
            }
            s.push(')');
            s
        }
    }
}

// ---------------------------------------------------------------------------
// Content stream generation
// ---------------------------------------------------------------------------

struct Geo {
    h: f32,
    s: f32,
    flip: bool,
}

impl Geo {
    fn x(&self, x: f32) -> f32 {
        x / self.s
    }
    fn y(&self, y: f32) -> f32 {
        if self.flip {
            (self.h - y) / self.s
        } else {
            y / self.s
        }
    }
    fn tm(&self, x: f32, y: f32) -> String {
        if self.flip {
            format!("1 0 0 -1 {} {} Tm", num(self.x(x)), num(self.y(y)))
        } else {
            format!("1 0 0 1 {} {} Tm", num(self.x(x)), num(self.y(y)))
        }
    }
}

fn show(enc: &mut Enc, gs: &[Glyph], kerned: bool, type0_ws: f32) -> String {
    if !kerned && type0_ws == 0.0 {
        return format!("{} Tj", enc.string(gs));
    }
    let mut out = String::from("[");
    let mut chunk: Vec<Glyph> = Vec::new();
    let mut flip = false;
    for g in gs {
        chunk.push(g.clone());
        let mut adj = 0.0;
        let mut flush = false;
        if g.is_space() && type0_ws != 0.0 {
            adj -= type0_ws;
            flush = true;
        }
        if kerned && chunk.len() >= 3 {
            adj += if flip { 18.0 } else { -18.0 };
            flip = !flip;
            flush = true;
        }
        if flush {
            let _ = write!(out, "{} {} ", enc.string(&chunk), num(adj));
            chunk.clear();
        }
    }
    if !chunk.is_empty() {
        out.push_str(&enc.string(&chunk));
    }
    out.push_str("] TJ");
    out
}

fn page_content(page: &Page, opts: &FileOpts, cids: &mut CidMap) -> String {
    let geo = Geo {
        h: page.h,
        s: opts.scale_ctm,
        flip: opts.flip_ctm,
    };
    let mut enc = Enc { opts, cids };
    let mut out = String::new();
    let (ox, oy) = opts.media_origin;
    if ox != 0.0 || oy != 0.0 {
        let _ = writeln!(out, "1 0 0 1 {} {} cm", num(ox), num(oy));
    }
    if opts.rotate == 90 {
        let _ = writeln!(out, "0 1 -1 0 {} 0 cm", num(page.h));
    }
    if geo.flip {
        let _ = writeln!(
            out,
            "{} 0 0 {} 0 {} cm",
            num(geo.s),
            num(-geo.s),
            num(page.h)
        );
    } else if geo.s != 1.0 {
        let _ = writeln!(out, "{} 0 0 {} 0 0 cm", num(geo.s), num(geo.s));
    }
    let relative = opts.text_mode == TextMode::Relative && !geo.flip;
    let simple = opts.font_kind != FontKind::Type0;
    let mut bt_open = false;
    let mut last = (0.0f32, 0.0f32);

    for item in &page.items {
        if !matches!(item, Item::Line(_)) && bt_open {
            out.push_str("ET\n");
            bt_open = false;
        }
        match item {
            Item::Line(l) => {
                let mode = if relative || opts.text_mode == TextMode::Relative {
                    TextMode::Line
                } else {
                    opts.text_mode
                };
                match mode {
                    TextMode::Line | TextMode::Kerned => {
                        if relative {
                            if !bt_open {
                                out.push_str("BT\n");
                                bt_open = true;
                                last = (0.0, 0.0);
                            }
                            let (ux, uy) = (geo.x(l.x), geo.y(l.y));
                            let _ = writeln!(out, "{} {} Td", num(ux - last.0), num(uy - last.1));
                            last = (ux, uy);
                        } else {
                            let _ = writeln!(out, "BT\n{}", geo.tm(l.x, l.y));
                        }
                        if simple {
                            let _ = writeln!(out, "{} Tw", num(l.word_space / geo.s));
                        }
                        for seg in &l.segs {
                            let fs = l.size * seg.scale;
                            let _ = writeln!(
                                out,
                                "/{} {} Tf",
                                font_res_name(seg.style),
                                num(fs / geo.s)
                            );
                            let _ = writeln!(out, "{} Ts", num(seg.rise / geo.s));
                            let gs = glyphs(&seg.text, opts.ligatures, seg.style);
                            let t0 = if simple {
                                0.0
                            } else {
                                l.word_space / fs * 1000.0
                            };
                            let _ = writeln!(
                                out,
                                "{}",
                                show(&mut enc, &gs, mode == TextMode::Kerned, t0)
                            );
                        }
                        if relative {
                            out.push_str("0 Ts\n");
                        } else {
                            out.push_str("ET\n");
                        }
                    }
                    TextMode::PerWord | TextMode::PerChar => {
                        out.push_str("BT\n");
                        let mut x = l.x;
                        for seg in &l.segs {
                            let fs = l.size * seg.scale;
                            let _ = writeln!(
                                out,
                                "/{} {} Tf",
                                font_res_name(seg.style),
                                num(fs / geo.s)
                            );
                            let gs = glyphs(&seg.text, opts.ligatures, seg.style);
                            let mut word: Vec<Glyph> = Vec::new();
                            let mut wx = x;
                            for g in gs.iter().chain(std::iter::once(&Glyph::Ch(' '))) {
                                let per_char = mode == TextMode::PerChar;
                                if g.is_space() || (per_char && !word.is_empty()) {
                                    if !word.is_empty() {
                                        let _ = writeln!(
                                            out,
                                            "{}\n{} Tj",
                                            geo.tm(wx, l.y + seg.rise),
                                            enc.string(&word)
                                        );
                                        word.clear();
                                    }
                                }
                                if g.is_space() {
                                    x += g.width(seg.style) * fs / 1000.0 + l.word_space;
                                } else {
                                    if word.is_empty() {
                                        wx = x;
                                    }
                                    word.push(g.clone());
                                    x += g.width(seg.style) * fs / 1000.0;
                                }
                            }
                            // The sentinel space above is not part of the text.
                            x -= char_w(' ', seg.style) * fs / 1000.0 + l.word_space;
                        }
                        out.push_str("ET\n");
                    }
                    TextMode::Relative => unreachable!(),
                }
            }
            Item::Image { x, y, w, h, img } => {
                let d = if geo.flip { -*h / geo.s } else { *h / geo.s };
                let _ = writeln!(
                    out,
                    "q {} 0 0 {} {} {} cm /Im{} Do Q",
                    num(*w / geo.s),
                    num(d),
                    num(geo.x(*x)),
                    num(geo.y(*y)),
                    img
                );
            }
            Item::InlineImage {
                x,
                y,
                w,
                h,
                pw,
                ph,
                gray,
            } => {
                let d = if geo.flip { -*h / geo.s } else { *h / geo.s };
                let hex: String = gray.iter().map(|b| format!("{b:02X}")).collect();
                let _ = writeln!(
                    out,
                    "q {} 0 0 {} {} {} cm\nBI /W {} /H {} /CS /G /BPC 8 /F /AHx ID\n{}>\nEI Q",
                    num(*w / geo.s),
                    num(d),
                    num(geo.x(*x)),
                    num(geo.y(*y)),
                    pw,
                    ph,
                    hex
                );
            }
            Item::Rule {
                x0,
                y0,
                x1,
                y1,
                width,
            } => {
                let _ = writeln!(
                    out,
                    "{} w {} {} m {} {} l S",
                    num(*width / geo.s),
                    num(geo.x(*x0)),
                    num(geo.y(*y0)),
                    num(geo.x(*x1)),
                    num(geo.y(*y1))
                );
            }
            Item::Raw(s) => {
                out.push_str(s);
                out.push('\n');
            }
        }
    }
    if bt_open {
        out.push_str("ET\n");
    }
    out
}

// ---------------------------------------------------------------------------
// File writer
// ---------------------------------------------------------------------------

fn deflate(data: &[u8]) -> Vec<u8> {
    let mut e = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    e.write_all(data).unwrap();
    e.finish().unwrap()
}

enum Obj {
    Plain(String),
    Stream(String, Vec<u8>),
}

struct Writer {
    objs: Vec<Option<Obj>>,
    compress: bool,
    /// Encryption dictionary object and file key.
    crypt: Option<(usize, Vec<u8>)>,
}

const PAD: [u8; 32] = [
    0x28, 0xBF, 0x4E, 0x5E, 0x4E, 0x75, 0x8A, 0x41, 0x64, 0x00, 0x4E, 0x56, 0xFF, 0xFA, 0x01, 0x08,
    0x2E, 0x2E, 0x00, 0xB6, 0xD0, 0x68, 0x3E, 0x80, 0x2F, 0x0C, 0xA9, 0xFE, 0x64, 0x53, 0x69, 0x7A,
];
const FILE_ID: [u8; 16] = *b"converter-tests!";

fn md5(parts: &[&[u8]]) -> [u8; 16] {
    use md5::Digest;
    let mut h = md5::Md5::new();
    for p in parts {
        h.update(p);
    }
    h.finalize().into()
}

fn rc4(key: &[u8], data: &[u8]) -> Vec<u8> {
    let mut s: Vec<u8> = (0..=255).collect();
    let mut j = 0u8;
    for i in 0..256 {
        j = j.wrapping_add(s[i]).wrapping_add(key[i % key.len()]);
        s.swap(i, j as usize);
    }
    let (mut i, mut j) = (0u8, 0u8);
    data.iter()
        .map(|b| {
            i = i.wrapping_add(1);
            j = j.wrapping_add(s[i as usize]);
            s.swap(i as usize, j as usize);
            b ^ s[(s[i as usize].wrapping_add(s[j as usize])) as usize]
        })
        .collect()
}

fn pad_password(p: &str) -> [u8; 32] {
    let mut out = [0u8; 32];
    let b = p.as_bytes();
    let n = b.len().min(32);
    out[..n].copy_from_slice(&b[..n]);
    out[n..].copy_from_slice(&PAD[..32 - n]);
    out
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02X}")).collect()
}

impl Writer {
    fn alloc(&mut self) -> usize {
        self.objs.push(None);
        self.objs.len()
    }
    fn set(&mut self, id: usize, body: String) {
        self.objs[id - 1] = Some(Obj::Plain(body));
    }
    fn add(&mut self, body: String) -> usize {
        let id = self.alloc();
        self.set(id, body);
        id
    }
    /// `dict` is the dictionary content without the surrounding `<< >>`.
    fn add_stream(&mut self, dict: &str, data: &[u8], allow_compress: bool) -> usize {
        let id = self.alloc();
        let obj = if self.compress && allow_compress {
            Obj::Stream(format!("{dict} /Filter /FlateDecode"), deflate(data))
        } else {
            Obj::Stream(dict.to_string(), data.to_vec())
        };
        self.objs[id - 1] = Some(obj);
        id
    }

    fn finish(self, root: usize, info: Option<usize>, xref_stream: bool, crlf: bool) -> Vec<u8> {
        let nl: &[u8] = if crlf { b"\r\n" } else { b"\n" };
        let mut out: Vec<u8> = Vec::new();
        out.extend_from_slice(if xref_stream {
            b"%PDF-1.7"
        } else {
            b"%PDF-1.4"
        });
        out.extend_from_slice(nl);
        out.extend_from_slice(b"%\xE2\xE3\xCF\xD3");
        out.extend_from_slice(nl);
        let n = self.objs.len();
        let mut offsets = vec![0usize; n + 1];
        let fix = |s: &str| -> Vec<u8> {
            if crlf {
                s.replace('\n', "\r\n").into_bytes()
            } else {
                s.as_bytes().to_vec()
            }
        };
        let write_stream = |out: &mut Vec<u8>, id: usize, dict: &str, data: &[u8]| {
            out.extend_from_slice(format!("{id} 0 obj").as_bytes());
            out.extend_from_slice(nl);
            out.extend_from_slice(format!("<< {dict} /Length {} >>", data.len()).as_bytes());
            out.extend_from_slice(nl);
            out.extend_from_slice(b"stream");
            out.extend_from_slice(nl);
            out.extend_from_slice(data);
            out.extend_from_slice(nl);
            out.extend_from_slice(b"endstream");
            out.extend_from_slice(nl);
            out.extend_from_slice(b"endobj");
            out.extend_from_slice(nl);
        };

        if !xref_stream {
            for (i, o) in self.objs.iter().enumerate() {
                let id = i + 1;
                offsets[id] = out.len();
                match o.as_ref().expect("unset object") {
                    Obj::Plain(body) => {
                        out.extend_from_slice(format!("{id} 0 obj").as_bytes());
                        out.extend_from_slice(nl);
                        out.extend_from_slice(&fix(body));
                        out.extend_from_slice(nl);
                        out.extend_from_slice(b"endobj");
                        out.extend_from_slice(nl);
                    }
                    Obj::Stream(dict, data) => match &self.crypt {
                        Some((_, key)) => {
                            let id3 = (id as u32).to_le_bytes();
                            let okey = md5(&[key, &id3[..3], &[0, 0]]);
                            write_stream(&mut out, id, dict, &rc4(&okey[..key.len() + 5], data));
                        }
                        None => write_stream(&mut out, id, dict, data),
                    },
                }
            }
            let xref_at = out.len();
            out.extend_from_slice(format!("xref\n0 {}\n", n + 1).as_bytes());
            out.extend_from_slice(b"0000000000 65535 f \n");
            for off in offsets.iter().skip(1) {
                out.extend_from_slice(format!("{:010} 00000 n \n", off).as_bytes());
            }
            let mut info_s = info.map(|i| format!(" /Info {i} 0 R")).unwrap_or_default();
            if let Some((enc, _)) = &self.crypt {
                let id = hex(&FILE_ID);
                info_s.push_str(&format!(" /Encrypt {enc} 0 R /ID [<{id}> <{id}>]"));
            }
            out.extend_from_slice(
                format!(
                    "trailer\n<< /Size {} /Root {root} 0 R{info_s} >>\nstartxref\n{xref_at}\n%%EOF\n",
                    n + 1
                )
                .as_bytes(),
            );
            return out;
        }

        // Object stream holding every non-stream object, then an xref stream.
        let objstm_id = n + 1;
        let xref_id = n + 2;
        let mut index = String::new();
        let mut bodies = String::new();
        let mut in_stm: Vec<(usize, usize)> = Vec::new(); // (object id, index in stream)
        for (i, o) in self.objs.iter().enumerate() {
            let id = i + 1;
            match o.as_ref().expect("unset object") {
                Obj::Plain(body) => {
                    let _ = write!(index, "{} {} ", id, bodies.len());
                    bodies.push_str(body);
                    bodies.push('\n');
                    in_stm.push((id, in_stm.len()));
                }
                Obj::Stream(dict, data) => {
                    offsets[id] = out.len();
                    write_stream(&mut out, id, dict, data);
                }
            }
        }
        let first = index.len();
        let mut stm = index.into_bytes();
        stm.extend_from_slice(bodies.as_bytes());
        let (filter, stm) = if self.compress {
            (" /Filter /FlateDecode", deflate(&stm))
        } else {
            ("", stm)
        };
        let objstm_off = out.len();
        write_stream(
            &mut out,
            objstm_id,
            &format!("/Type /ObjStm /N {} /First {first}{filter}", in_stm.len()),
            &stm,
        );
        let xref_off = out.len();
        let mut rows: Vec<u8> = Vec::new();
        let mut row = |t: u8, a: u32, b: u16| {
            rows.push(t);
            rows.extend_from_slice(&a.to_be_bytes());
            rows.extend_from_slice(&b.to_be_bytes());
        };
        row(0, 0, 65535);
        for id in 1..=n {
            if let Some((_, idx)) = in_stm.iter().find(|(i, _)| *i == id) {
                row(2, objstm_id as u32, *idx as u16);
            } else {
                row(1, offsets[id] as u32, 0);
            }
        }
        row(1, objstm_off as u32, 0);
        row(1, xref_off as u32, 0);
        let (filter, rows) = if self.compress {
            (" /Filter /FlateDecode", deflate(&rows))
        } else {
            ("", rows)
        };
        let info_s = info.map(|i| format!(" /Info {i} 0 R")).unwrap_or_default();
        write_stream(
            &mut out,
            xref_id,
            &format!(
                "/Type /XRef /Size {} /W [1 4 2] /Root {root} 0 R{info_s}{filter}",
                n + 3
            ),
            &rows,
        );
        out.extend_from_slice(format!("startxref\n{xref_off}\n%%EOF\n").as_bytes());
        out
    }
}

fn pdf_text_string(s: &str) -> String {
    if s.is_ascii() {
        let mut o = String::from("(");
        for c in s.chars() {
            if matches!(c, '(' | ')' | '\\') {
                o.push('\\');
            }
            o.push(c);
        }
        o.push(')');
        o
    } else {
        let mut o = String::from("<FEFF");
        for u in s.encode_utf16() {
            let _ = write!(o, "{:04X}", u);
        }
        o.push('>');
        o
    }
}

fn to_unicode_cmap(cids: &CidMap) -> String {
    let mut s = String::from(
        "/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n\
         /CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n\
         /CMapName /Adobe-Identity-UCS def\n/CMapType 2 def\n\
         1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n",
    );
    let entries: Vec<(u16, String)> = cids
        .order
        .iter()
        .map(|g| (cids.map[g], g.unicode()))
        .collect();
    for chunk in entries.chunks(100) {
        let _ = writeln!(s, "{} beginbfchar", chunk.len());
        for (cid, uni) in chunk {
            let hex: String = uni.encode_utf16().map(|u| format!("{u:04X}")).collect();
            let _ = writeln!(s, "<{cid:04X}> <{hex}>");
        }
        s.push_str("endbfchar\n");
    }
    s.push_str("endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n");
    s
}

fn descriptor(style: Style, name: &str) -> String {
    let mut flags = 32;
    if style != Style::Mono {
        flags |= 2;
    } else {
        flags |= 1;
    }
    if style == Style::Italic {
        flags |= 64;
    }
    if style == Style::Bold {
        flags |= 1 << 18;
    }
    format!(
        "<< /Type /FontDescriptor /FontName /{name} /Flags {flags} /FontBBox [-200 -250 1000 900] \
         /ItalicAngle {} /Ascent 800 /Descent -200 /CapHeight 700 /StemV {} >>",
        if style == Style::Italic { -12 } else { 0 },
        if style == Style::Bold { 140 } else { 80 }
    )
}

impl PdfDoc {
    pub fn build(&self) -> Vec<u8> {
        let o = &self.opts;
        let mut w = Writer {
            objs: Vec::new(),
            compress: o.compress,
            crypt: None,
        };
        let mut cids = CidMap::default();

        // Content first: it decides which CIDs exist.
        let contents: Vec<String> = self
            .pages
            .iter()
            .map(|p| page_content(p, o, &mut cids))
            .collect();

        // Fonts
        let mut font_ids = Vec::new();
        for style in STYLES {
            let name = base_font(style, o.font_kind);
            let id = match o.font_kind {
                FontKind::Standard14 => w.add(format!(
                    "<< /Type /Font /Subtype /Type1 /BaseFont /{name} /Encoding /WinAnsiEncoding >>"
                )),
                FontKind::Simple => {
                    let fd = w.add(descriptor(style, &name));
                    let mut widths = String::new();
                    for b in 0u16..=255 {
                        let wd = match b {
                            1 => Glyph::Fi.width(style),
                            2 => Glyph::Fl.width(style),
                            _ => char_w(winansi_decode(b as u8), style),
                        };
                        let _ = write!(widths, "{} ", wd as u32);
                    }
                    w.add(format!(
                        "<< /Type /Font /Subtype /Type1 /BaseFont /{name} /FirstChar 0 /LastChar 255 \
                         /Widths [{widths}] /FontDescriptor {fd} 0 R /Encoding << /Type /Encoding \
                         /BaseEncoding /WinAnsiEncoding /Differences [1 /fi /fl] >> >>"
                    ))
                }
                FontKind::Type0 => {
                    let fd = w.add(descriptor(style, &name));
                    let mut ws = String::new();
                    for g in &cids.order {
                        let _ = write!(ws, "{} [{}] ", cids.map[g], g.width(style) as u32);
                    }
                    let cid_font = w.add(format!(
                        "<< /Type /Font /Subtype /CIDFontType2 /BaseFont /{name} /CIDSystemInfo \
                         << /Registry (Adobe) /Ordering (Identity) /Supplement 0 >> \
                         /FontDescriptor {fd} 0 R /DW 500 /W [{ws}] /CIDToGIDMap /Identity >>"
                    ));
                    let tu = if o.omit_tounicode {
                        String::new()
                    } else {
                        let id = w.add_stream("", to_unicode_cmap(&cids).as_bytes(), true);
                        format!(" /ToUnicode {id} 0 R")
                    };
                    w.add(format!(
                        "<< /Type /Font /Subtype /Type0 /BaseFont /{name} /Encoding /Identity-H \
                         /DescendantFonts [{cid_font} 0 R]{tu} >>"
                    ))
                }
            };
            font_ids.push((style, id));
        }

        // Images
        let mut image_ids = Vec::new();
        for img in &self.images {
            let id = match img {
                ImageSpec::Jpeg {
                    w: iw,
                    h: ih,
                    data,
                    gray,
                } => w.add_stream(
                    &format!(
                        "/Type /XObject /Subtype /Image /Width {iw} /Height {ih} /ColorSpace /{} \
                         /BitsPerComponent 8 /Filter /DCTDecode",
                        if *gray { "DeviceGray" } else { "DeviceRGB" }
                    ),
                    data,
                    false,
                ),
                ImageSpec::Raw {
                    w: iw,
                    h: ih,
                    cs,
                    bpc,
                    data,
                    smask,
                } => {
                    let cs_s = match cs {
                        ColorSpace::Gray => "/DeviceGray".to_string(),
                        ColorSpace::Rgb => "/DeviceRGB".to_string(),
                        ColorSpace::Cmyk => "/DeviceCMYK".to_string(),
                        ColorSpace::Indexed(pal) => {
                            let hex: String = pal
                                .iter()
                                .flat_map(|c| c.iter())
                                .map(|b| format!("{b:02X}"))
                                .collect();
                            format!("[/Indexed /DeviceRGB {} <{hex}>]", pal.len() - 1)
                        }
                    };
                    let sm = match smask {
                        Some(m) => {
                            let id = w.add_stream(
                                &format!(
                                    "/Type /XObject /Subtype /Image /Width {iw} /Height {ih} \
                                     /ColorSpace /DeviceGray /BitsPerComponent 8"
                                ),
                                m,
                                true,
                            );
                            format!(" /SMask {id} 0 R")
                        }
                        None => String::new(),
                    };
                    w.add_stream(
                        &format!(
                            "/Type /XObject /Subtype /Image /Width {iw} /Height {ih} \
                             /ColorSpace {cs_s} /BitsPerComponent {bpc}{sm}"
                        ),
                        data,
                        true,
                    )
                }
            };
            image_ids.push(id);
        }

        let mut res = String::from("<< /Font << ");
        for (style, id) in &font_ids {
            let _ = write!(res, "/{} {} 0 R ", font_res_name(*style), id);
        }
        res.push_str(">> /XObject << ");
        for (i, id) in image_ids.iter().enumerate() {
            let _ = write!(res, "/Im{i} {id} 0 R ");
        }
        res.push_str(">> >>");
        let res_id = w.add(res.clone());

        // Pages
        let root_pages = w.alloc();
        let uniform = self
            .pages
            .windows(2)
            .all(|p| p[0].w == p[1].w && p[0].h == p[1].h);
        let inherit = o.nested_page_tree && uniform && !self.pages.is_empty();
        let media = |p: &Page| -> String {
            let (ox, oy) = o.media_origin;
            let (mw, mh) = if o.rotate == 90 {
                (p.h, p.w)
            } else {
                (p.w, p.h)
            };
            format!(
                "[{} {} {} {}]",
                num(ox),
                num(oy),
                num(ox + mw),
                num(oy + mh)
            )
        };
        let page_ids: Vec<usize> = self.pages.iter().map(|_| w.alloc()).collect();
        let groups: Vec<Vec<usize>> = if o.nested_page_tree {
            page_ids.chunks(3).map(|c| c.to_vec()).collect()
        } else {
            vec![page_ids.clone()]
        };
        let mut parent_of: HashMap<usize, usize> = HashMap::new();
        let mut kids_top: Vec<usize> = Vec::new();
        if o.nested_page_tree {
            for g in &groups {
                let node = w.alloc();
                let kids: String = g.iter().map(|k| format!("{k} 0 R ")).collect();
                w.set(
                    node,
                    format!(
                        "<< /Type /Pages /Parent {root_pages} 0 R /Kids [{kids}] /Count {} >>",
                        g.len()
                    ),
                );
                for k in g {
                    parent_of.insert(*k, node);
                }
                kids_top.push(node);
            }
        } else {
            for k in &page_ids {
                parent_of.insert(*k, root_pages);
            }
            kids_top = page_ids.clone();
        }

        for (i, page) in self.pages.iter().enumerate() {
            let mut content = contents[i].clone();
            let mut extra_res = String::new();
            if o.form_xobject {
                let form = w.add_stream(
                    &format!(
                        "/Type /XObject /Subtype /Form /BBox [-10000 -10000 20000 20000] \
                         /Resources {res_id} 0 R"
                    ),
                    content.as_bytes(),
                    true,
                );
                extra_res = format!(" /Resources << /XObject << /Fm1 {form} 0 R >> >>");
                content = "/Fm1 Do\n".to_string();
            }
            let contents_ref = if o.split_content && !o.form_xobject {
                let lines: Vec<&str> = content.lines().collect();
                let third = lines.len().div_ceil(3).max(1);
                let ids: Vec<String> = lines
                    .chunks(third)
                    .map(|c| {
                        let mut s = c.join("\n");
                        s.push('\n');
                        format!("{} 0 R", w.add_stream("", s.as_bytes(), true))
                    })
                    .collect();
                format!("[{}]", ids.join(" "))
            } else {
                format!("{} 0 R", w.add_stream("", content.as_bytes(), true))
            };
            let mut body = format!("<< /Type /Page /Parent {} 0 R", parent_of[&page_ids[i]]);
            if !inherit {
                let _ = write!(body, " /MediaBox {}", media(page));
            }
            if o.form_xobject {
                body.push_str(&extra_res);
            } else if !inherit {
                let _ = write!(body, " /Resources {res_id} 0 R");
            }
            if o.rotate != 0 {
                let _ = write!(body, " /Rotate {}", o.rotate);
            }
            if !self.tags.is_empty() {
                let _ = write!(body, " /StructParents {i}");
            }
            let _ = write!(body, " /Contents {contents_ref} >>");
            w.set(page_ids[i], body);
        }
        let kids: String = kids_top.iter().map(|k| format!("{k} 0 R ")).collect();
        let mut pages_body = format!("<< /Type /Pages /Kids [{kids}] /Count {}", self.pages.len());
        if inherit {
            let _ = write!(pages_body, " /MediaBox {}", media(&self.pages[0]));
            if !o.form_xobject {
                let _ = write!(pages_body, " /Resources {res_id} 0 R");
            }
        }
        pages_body.push_str(" >>");
        w.set(root_pages, pages_body);

        // Outline
        let mut catalog = format!("<< /Type /Catalog /Pages {root_pages} 0 R");
        if !self.outline.is_empty() {
            let root = w.alloc();
            let (first, last, count) = write_outline(&mut w, &self.outline, root, &page_ids);
            w.set(
                root,
                format!("<< /Type /Outlines /First {first} 0 R /Last {last} 0 R /Count {count} >>"),
            );
            let _ = write!(catalog, " /Outlines {root} 0 R");
        }
        if !self.tags.is_empty() {
            let tree = w.alloc();
            let document = w.alloc();
            let ids: Vec<usize> = self.tags.iter().map(|_| w.alloc()).collect();
            let mut per_page: Vec<Vec<(u32, usize)>> = vec![Vec::new(); self.pages.len()];
            for (t, id) in self.tags.iter().zip(&ids) {
                let mut kids = String::new();
                for (page, mcid) in &t.mcs {
                    let _ = write!(
                        kids,
                        "<< /Type /MCR /Pg {} 0 R /MCID {mcid} >> ",
                        page_ids[*page]
                    );
                    per_page[*page].push((*mcid, *id));
                }
                let mut body = format!(
                    "<< /Type /StructElem /S /{} /P {document} 0 R /K [{kids}]",
                    t.role
                );
                if let Some((page, _)) = t.mcs.first() {
                    let _ = write!(body, " /Pg {} 0 R", page_ids[*page]);
                }
                if let Some(alt) = &t.alt {
                    let _ = write!(body, " /Alt {}", pdf_text_string(alt));
                }
                body.push_str(" >>");
                w.set(*id, body);
            }
            let kids: String = ids.iter().map(|k| format!("{k} 0 R ")).collect();
            w.set(
                document,
                format!("<< /Type /StructElem /S /Document /P {tree} 0 R /K [{kids}] >>"),
            );
            let mut nums = String::new();
            for (i, list) in per_page.iter_mut().enumerate() {
                list.sort();
                let refs: String = list.iter().map(|(_, id)| format!("{id} 0 R ")).collect();
                let _ = write!(nums, "{i} [{refs}] ");
            }
            let parents = w.add(format!("<< /Nums [{nums}] >>"));
            w.set(
                tree,
                format!(
                    "<< /Type /StructTreeRoot /K {document} 0 R /ParentTree {parents} 0 R /ParentTreeNextKey {} >>",
                    self.pages.len()
                ),
            );
            let _ = write!(
                catalog,
                " /MarkInfo << /Marked true >> /StructTreeRoot {tree} 0 R"
            );
        }
        catalog.push_str(" >>");
        let root = w.add(catalog);

        let info = if self.info.is_empty() {
            None
        } else {
            let mut s = String::from("<< ");
            for (k, v) in &self.info {
                let _ = write!(s, "/{k} {} ", pdf_text_string(v));
            }
            s.push_str(">>");
            Some(w.add(s))
        };
        if let Some(e) = &o.encrypt {
            assert!(
                !o.xref_stream
                    && self.info.is_empty()
                    && self.outline.is_empty()
                    && o.font_kind != FontKind::Type0,
                "the test generator only encrypts streams"
            );
            let owner_key = md5(&[&pad_password("owner")]);
            let o_entry = rc4(&owner_key[..5], &pad_password(&e.user_password));
            let key = md5(&[
                &pad_password(&e.user_password),
                &o_entry,
                &e.permissions.to_le_bytes(),
                &FILE_ID,
            ])[..5]
                .to_vec();
            let u_entry = rc4(&key, &PAD);
            let enc = w.add(format!(
                "<< /Filter /Standard /V 1 /R 2 /O <{}> /U <{}> /P {} >>",
                hex(&o_entry),
                hex(&u_entry),
                e.permissions
            ));
            w.crypt = Some((enc, key));
        }
        w.finish(root, info, o.xref_stream, o.crlf)
    }
}

fn write_outline(
    w: &mut Writer,
    items: &[Outline],
    parent: usize,
    pages: &[usize],
) -> (usize, usize, usize) {
    let ids: Vec<usize> = items.iter().map(|_| w.alloc()).collect();
    let mut total = items.len();
    for (i, it) in items.iter().enumerate() {
        let mut body = format!(
            "<< /Title {} /Parent {parent} 0 R /Dest [{} 0 R /XYZ 0 {} 0]",
            pdf_text_string(&it.title),
            pages[it.page],
            num(it.y)
        );
        if i > 0 {
            let _ = write!(body, " /Prev {} 0 R", ids[i - 1]);
        }
        if i + 1 < ids.len() {
            let _ = write!(body, " /Next {} 0 R", ids[i + 1]);
        }
        if !it.children.is_empty() {
            let (f, l, c) = write_outline(w, &it.children, ids[i], pages);
            let _ = write!(body, " /First {f} 0 R /Last {l} 0 R /Count {c}");
            total += c;
        }
        body.push_str(" >>");
        w.set(ids[i], body);
    }
    (ids[0], *ids.last().unwrap(), total)
}
