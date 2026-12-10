//! Text recognition for scanned pages.
//!
//! A scan is a photograph of a page: the PDF holds a picture and no text.
//! A recogniser reads the picture and reports lines of words with their
//! place on it; those are put on the page as if the PDF had carried them,
//! and the rest of the conversion treats the page like any other.
//!
//! Recognition runs on this computer. On macOS it is the system's own text
//! recognition; nothing is downloaded and nothing leaves the machine.

use crate::pdf::{Glyph, RawDoc};

#[cfg(target_os = "macos")]
mod macos;

/// One word and its horizontal extent, as fractions of the picture's width.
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
}

/// Something that can read text off a picture.
pub trait Recognizer: Send + Sync {
    /// `image` is an encoded JPEG or PNG.
    fn recognize(&self, image: &[u8]) -> Result<Vec<Line>, String>;
}

/// The text recognition built into this operating system, if it has one.
pub fn system() -> Option<Box<dyn Recognizer>> {
    #[cfg(target_os = "macos")]
    {
        Some(Box::new(macos::Vision))
    }
    #[cfg(not(target_os = "macos"))]
    {
        None
    }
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
        )
    })
}

/// Read the pages that are pictures of text. Returns how many pages were
/// read.
pub fn apply(raw: &mut RawDoc, rec: &dyn Recognizer) -> usize {
    // (page, picture, lines)
    let mut read: Vec<(usize, usize, Vec<Line>)> = Vec::new();
    for (pi, page) in raw.pages.iter().enumerate() {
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
        let Ok(lines) = rec.recognize(&img.data) else {
            continue;
        };
        let lines: Vec<Line> = lines
            .into_iter()
            .filter(|l| l.bottom > l.top && !l.words.is_empty())
            .collect();
        let chars: usize = lines
            .iter()
            .flat_map(|l| l.words.iter())
            .map(|w| w.text.chars().filter(|c| c.is_alphanumeric()).count())
            .sum();
        // A photograph with a caption or a sign in it is still a picture.
        if chars >= 40 {
            read.push((pi, ii, lines));
        }
    }

    // The box round a line hugs its ink, so lines of the same type differ
    // in height. Give every line of ordinary size the same size, or the
    // paragraphs fall apart.
    let heights: Vec<f32> = read
        .iter()
        .flat_map(|(pi, ii, lines)| {
            let h = raw.pages[*pi].images[*ii].h;
            lines.iter().map(move |l| {
                let text: String = l.words.iter().map(|w| w.text.as_str()).collect();
                let ink = (l.bottom - l.top) * h;
                // Without descenders the box is about a fifth shorter.
                if hangs(&text) { ink } else { ink * 1.22 }
            })
        })
        .collect();
    let usual = median(heights);

    for (pi, ii, lines) in &read {
        let page = &mut raw.pages[*pi];
        let img = page.images.remove(*ii);
        for l in lines {
            let text: String = l.words.iter().map(|w| w.text.as_str()).collect();
            let hang = hangs(&text);
            let ink = (l.bottom - l.top) * img.h;
            let full = if hang { ink } else { ink * 1.22 };
            let ordinary = usual > 0.0 && full > 0.72 * usual && full < 1.3 * usual;
            let full = if ordinary { usual } else { full };
            let size = ((full * 0.86) * 2.0).round() / 2.0;
            let bottom = img.y + l.bottom * img.h;
            let base = if hang { bottom - 0.2 * full } else { bottom };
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
                for (k, ch) in w.text.chars().enumerate() {
                    page.glyphs.push(Glyph {
                        ch,
                        x: x0 + k as f32 * step,
                        w: step,
                        base,
                        size: size.max(1.0),
                        bold: false,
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
    read.len()
}
