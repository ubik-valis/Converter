//! Text recognition with models that ship with the app.
//!
//! Two small neural networks do the work: one finds the lines of text on a
//! picture of a page, the other reads each line. Both are PP-OCR models
//! (PaddlePaddle, Apache-2.0) and run on this computer through ONNX Runtime.
//! Nothing is sent anywhere.

use super::{Kind, Line, Page, Recognizer, Region, Word};
use image::{GrayImage, RgbImage, imageops};
use ndarray::Array4;
use ort::session::Session;
use ort::value::Tensor;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

/// Longest side, in pixels, at which lines are looked for.
const DETECT_SIDE: u32 = 1536;
/// Height every line is scaled to before it is read.
const LINE_HEIGHT: u32 = 48;
const MAX_LINE_WIDTH: u32 = 3200;
/// How many times wider than high a piece of a line may be when read.
const PIECE: f32 = 12.0;

/// Readers for writing systems the main model does not know.
const SCRIPTS: [&str; 6] = [
    "cyrillic_PP-OCRv5_mobile_rec",
    "arabic_PP-OCRv5_mobile_rec",
    "korean_PP-OCRv5_mobile_rec",
    "devanagari_PP-OCRv5_mobile_rec",
    "th_PP-OCRv5_mobile_rec",
    GREEK,
];
const GREEK: &str = "el_PP-OCRv5_mobile_rec";

#[cfg(target_os = "windows")]
const RUNTIME: &str = "onnxruntime.dll";
#[cfg(target_os = "macos")]
const RUNTIME: &str = "libonnxruntime.dylib";
#[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
const RUNTIME: &str = "libonnxruntime.so";

static FOLDER: OnceLock<PathBuf> = OnceLock::new();

/// Tell the library where the models are. The first call wins.
pub fn set_folder(dir: impl Into<PathBuf>) {
    let _ = FOLDER.set(dir.into());
}

fn complete(dir: &Path) -> bool {
    dir.join(RUNTIME).is_file()
        && dir.join("text-lines").join("inference.onnx").is_file()
        && dir.join("text").join("inference.onnx").is_file()
}

/// The folder with the models: the one set by the app, the one named by
/// `CONVERTER_MODELS`, or `models` next to the program.
pub fn folder() -> Option<PathBuf> {
    let mut places: Vec<PathBuf> = Vec::new();
    if let Some(d) = FOLDER.get() {
        places.push(d.clone());
    }
    if let Some(d) = std::env::var_os("CONVERTER_MODELS") {
        places.push(d.into());
    }
    if let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(Path::to_path_buf))
    {
        places.push(dir.join("models"));
        places.push(dir.join("../Resources/models"));
        places.push(dir.join("../lib/converter/models"));
    }
    places.into_iter().find(|d| complete(d))
}

struct Reader {
    session: Session,
    /// Index 0 is "nothing here"; the last entry is the space.
    chars: Vec<String>,
}

pub struct Models {
    dir: PathBuf,
    lines: Mutex<Session>,
    text: Mutex<Reader>,
    /// Tells text from pictures, formulas, tables and running heads.
    layout: Option<Mutex<Session>>,
    /// Script readers, loaded when first needed.
    scripts: Mutex<Vec<(usize, Reader)>>,
    /// The script reader that won on an earlier page.
    liked: Mutex<Option<usize>>,
}

fn start_runtime(dir: &Path) -> Result<(), String> {
    static STARTED: OnceLock<Result<(), String>> = OnceLock::new();
    STARTED
        .get_or_init(|| {
            // The runtime shipped with the app is built without usage
            // reporting. Should any other build ever be loaded, this keeps
            // its reporting off as well.
            // SAFETY: set once, before the library is loaded and before any
            // of its threads exist.
            unsafe { std::env::set_var("ORT_DISABLE_TELEMETRY", "1") };
            let lib = dir.join(RUNTIME);
            ort::init_from(&lib)
                .map_err(|e| e.to_string())?
                .with_name("converter")
                .commit();
            Ok(())
        })
        .clone()
}

fn session(path: &Path) -> Result<Session, String> {
    let threads = std::thread::available_parallelism()
        .map(|n| n.get().min(4))
        .unwrap_or(2);
    Session::builder()
        .map_err(|e| e.to_string())?
        // The wrapper would otherwise pick a neural accelerator where
        // there is one. Those compute with less precision, and the small
        // readers get much worse on them; results would also differ from
        // machine to machine.
        .with_auto_device(ort::session::builder::AutoDevicePolicy::PreferCPU)
        .map_err(|e| e.to_string())?
        .with_intra_threads(threads)
        .map_err(|e| e.to_string())?
        .commit_from_file(path)
        .map_err(|e| format!("{}: {e}", path.display()))
}

/// The list of characters a reader knows, from the settings file that
/// comes with it.
fn characters(yml: &str) -> Vec<String> {
    let mut out = vec![String::new()];
    let mut inside = false;
    for line in yml.lines() {
        if line.trim_end() == "  character_dict:" {
            inside = true;
            continue;
        }
        if !inside {
            continue;
        }
        let Some(item) = line.strip_prefix("  - ") else {
            break;
        };
        let item = item.trim_end_matches(['\r', '\n']);
        let ch = if item.len() >= 2 && item.starts_with('\'') && item.ends_with('\'') {
            item[1..item.len() - 1].replace("''", "'")
        } else {
            item.to_string()
        };
        out.push(ch);
    }
    out.push(" ".to_string());
    out
}

fn reader(dir: &Path) -> Result<Reader, String> {
    let yml = std::fs::read_to_string(dir.join("inference.yml")).map_err(|e| e.to_string())?;
    let chars = characters(&yml);
    if chars.len() < 50 {
        return Err(format!("{}: no character list", dir.display()));
    }
    Ok(Reader {
        session: session(&dir.join("inference.onnx"))?,
        chars,
    })
}

/// Load the models from a folder.
pub fn load(dir: &Path) -> Result<Models, String> {
    start_runtime(dir)?;
    Ok(Models {
        dir: dir.to_path_buf(),
        lines: Mutex::new(session(&dir.join("text-lines").join("inference.onnx"))?),
        text: Mutex::new(reader(&dir.join("text"))?),
        layout: {
            let path = dir.join("layout").join("inference.onnx");
            if path.is_file() {
                Some(Mutex::new(session(&path)?))
            } else {
                None
            }
        },
        scripts: Mutex::new(Vec::new()),
        liked: Mutex::new(None),
    })
}

/// A line found on the page, in pixels.
#[derive(Clone, Copy, Debug)]
struct Found {
    x0: u32,
    y0: u32,
    x1: u32,
    y1: u32,
}

/// One line as read.
struct Read {
    /// (character, place along the line from 0 to 1)
    chars: Vec<(char, f32)>,
    sure: f32,
}

fn tensor(img: &RgbImage, w: u32, h: u32, mean: [f32; 3], std: [f32; 3]) -> Array4<f32> {
    // The models were trained on pictures with blue first.
    let mut a = Array4::<f32>::zeros((1, 3, h as usize, w as usize));
    for (x, y, p) in img.enumerate_pixels() {
        if x >= w || y >= h {
            continue;
        }
        for c in 0..3 {
            let v = p.0[2 - c] as f32 / 255.0;
            a[[0, c, y as usize, x as usize]] = (v - mean[c]) / std[c];
        }
    }
    a
}

impl Models {
    /// The lines of text on the page, and how much they lean: the rise of
    /// a line over its run, to the right (0 on a straight page).
    fn find_lines(&self, img: &RgbImage) -> Result<(Vec<Found>, f32), String> {
        let (w, h) = img.dimensions();
        let scale = (DETECT_SIDE as f32 / w.max(h) as f32).min(1.0);
        let round = |v: u32| (((v as f32 * scale / 32.0).round() as u32).max(1)) * 32;
        let (sw, sh) = (round(w), round(h));
        let small = imageops::resize(img, sw, sh, imageops::FilterType::CatmullRom);
        let input = tensor(&small, sw, sh, [0.485, 0.456, 0.406], [0.229, 0.224, 0.225]);
        let mut session = self.lines.lock().map_err(|e| e.to_string())?;
        let out = session
            .run(ort::inputs![
                Tensor::from_array(input).map_err(|e| e.to_string())?
            ])
            .map_err(|e| e.to_string())?;
        let map = out[0]
            .try_extract_array::<f32>()
            .map_err(|e| e.to_string())?;
        let map = map
            .as_slice()
            .ok_or_else(|| "unexpected output".to_string())?;
        let (sw, sh) = (sw as usize, sh as usize);
        if map.len() != sw * sh {
            return Err("unexpected output size".into());
        }

        // Every connected patch of "text here" is one line.
        let mut seen = vec![false; sw * sh];
        let mut found = Vec::new();
        let mut leans: Vec<(f32, f32)> = Vec::new();
        let mut stack = Vec::new();
        for start in 0..sw * sh {
            if seen[start] || map[start] <= 0.2 {
                continue;
            }
            seen[start] = true;
            stack.push(start);
            let (mut x0, mut y0, mut x1, mut y1) = (sw, sh, 0usize, 0usize);
            let (mut sum, mut n) = (0.0f32, 0usize);
            // For the line through the patch.
            let (mut sx, mut sy, mut sxy, mut sxx) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
            while let Some(i) = stack.pop() {
                let (x, y) = (i % sw, i / sw);
                sx += x as f64;
                sy += y as f64;
                sxy += (x * y) as f64;
                sxx += (x * x) as f64;
                x0 = x0.min(x);
                x1 = x1.max(x);
                y0 = y0.min(y);
                y1 = y1.max(y);
                sum += map[i];
                n += 1;
                for (dx, dy) in [(-1i32, 0i32), (1, 0), (0, -1), (0, 1)] {
                    let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                    if nx < 0 || ny < 0 || nx >= sw as i32 || ny >= sh as i32 {
                        continue;
                    }
                    let j = ny as usize * sw + nx as usize;
                    if !seen[j] && map[j] > 0.2 {
                        seen[j] = true;
                        stack.push(j);
                    }
                }
            }
            let (bw, bh) = ((x1 - x0 + 1) as f32, (y1 - y0 + 1) as f32);
            if bw < 3.0 || bh < 3.0 || sum / (n as f32) < 0.45 {
                continue;
            }
            let (fx, fy) = (w as f32 / sw as f32, h as f32 / sh as f32);
            if bw >= 10.0 * bh {
                let nn = n as f64;
                let spread = nn * sxx - sx * sx;
                if spread > 0.0 {
                    let lean = ((nn * sxy - sx * sy) / spread) as f32 * fy / fx;
                    leans.push((lean, bw));
                }
            }
            // The patch is the shrunken core of the line; grow it back.
            let grow = bw * bh * 1.4 / (2.0 * (bw + bh));
            let px0 = ((x0 as f32 - grow) * fx).floor().max(0.0) as u32;
            let py0 = ((y0 as f32 - grow) * fy).floor().max(0.0) as u32;
            let px1 = (((x1 + 1) as f32 + grow) * fx).ceil().min(w as f32) as u32;
            let py1 = (((y1 + 1) as f32 + grow) * fy).ceil().min(h as f32) as u32;
            if px1 > px0 + 2 && py1 > py0 + 2 {
                found.push(Found {
                    x0: px0,
                    y0: py0,
                    x1: px1,
                    y1: py1,
                });
            }
        }
        found.sort_by(|a, b| (a.y0, a.x0).cmp(&(b.y0, b.x0)));
        // The lean of the page is that of its typical long line.
        leans.sort_by(|a, b| a.0.total_cmp(&b.0));
        let lean = if leans.len() >= 3 {
            let half: f32 = leans.iter().map(|l| l.1).sum::<f32>() / 2.0;
            let mut run = 0.0;
            leans
                .iter()
                .find(|l| {
                    run += l.1;
                    run >= half
                })
                .map_or(0.0, |l| l.0)
        } else {
            0.0
        };
        Ok((found, lean))
    }

    /// The parts of the page that are not running text (PP-DocLayoutV4).
    ///
    /// Also returns the places the model calls text of some kind, as
    /// (x0, y0, x1, y1).
    fn regions(&self, img: &RgbImage) -> Result<(Vec<Region>, Vec<[f32; 4]>), String> {
        let Some(layout) = &self.layout else {
            return Ok((Vec::new(), Vec::new()));
        };
        const SIDE: u32 = 800;
        let (w, h) = img.dimensions();
        let small = imageops::resize(img, SIDE, SIDE, imageops::FilterType::CatmullRom);
        let mut input = Array4::<f32>::zeros((1, 3, SIDE as usize, SIDE as usize));
        for (x, y, p) in small.enumerate_pixels() {
            for c in 0..3 {
                input[[0, c, y as usize, x as usize]] = p.0[c] as f32 / 255.0;
            }
        }
        let shape = ndarray::arr2(&[[SIDE as f32, SIDE as f32]]);
        let scale = ndarray::arr2(&[[SIDE as f32 / h as f32, SIDE as f32 / w as f32]]);
        let t = |e: ort::Error| e.to_string();
        let mut session = layout.lock().map_err(|e| e.to_string())?;
        let out = session
            .run(ort::inputs![
                "im_shape" => Tensor::from_array(shape).map_err(t)?,
                "image" => Tensor::from_array(input).map_err(t)?,
                "scale_factor" => Tensor::from_array(scale).map_err(t)?
            ])
            .map_err(t)?;
        let boxes = out[0].try_extract_array::<f32>().map_err(t)?;
        if boxes.ndim() != 2 || boxes.shape()[1] != 10 {
            return Err("unexpected layout output".into());
        }
        let mut regions = Vec::new();
        let mut text = Vec::new();
        for row in boxes.rows() {
            // class, sureness, then the four corners.
            if row[1] < 0.5 {
                continue;
            }
            let kind = match row[0] as i32 {
                3 | 9 | 13 | 14 | 20 => Some(Kind::Picture),
                5 => Some(Kind::Formula),
                // The number of a formula goes with the formula.
                11 => Some(Kind::Formula),
                21 => Some(Kind::Table),
                8 | 12 | 16 => Some(Kind::Furniture),
                6 | 17 => Some(Kind::Heading),
                // A formula inside a sentence is read with the sentence.
                15 => continue,
                _ => None,
            };
            let xs = [row[2], row[4], row[6], row[8]];
            let ys = [row[3], row[5], row[7], row[9]];
            let lo = |v: &[f32; 4]| v.iter().copied().fold(f32::MAX, f32::min);
            let hi = |v: &[f32; 4]| v.iter().copied().fold(f32::MIN, f32::max);
            let (x0, y0, x1, y1) = (
                (lo(&xs) / w as f32).clamp(0.0, 1.0),
                (lo(&ys) / h as f32).clamp(0.0, 1.0),
                (hi(&xs) / w as f32).clamp(0.0, 1.0),
                (hi(&ys) / h as f32).clamp(0.0, 1.0),
            );
            if x1 <= x0 || y1 <= y0 {
                continue;
            }
            match kind {
                Some(kind) => {
                    if kind == Kind::Heading {
                        text.push([x0, y0, x1, y1]);
                    }
                    regions.push(Region {
                        kind,
                        x0,
                        y0,
                        x1,
                        y1,
                    });
                }
                None => text.push([x0, y0, x1, y1]),
            }
        }
        // A formula and its number, side by side, are one picture.
        let mut merged: Vec<Region> = Vec::new();
        for r in regions {
            if r.kind == Kind::Formula {
                if let Some(m) = merged.iter_mut().find(|m| {
                    m.kind == Kind::Formula
                        && m.y0.max(r.y0) < m.y1.min(r.y1)
                        && (m.x1 < r.x0 || r.x1 < m.x0)
                }) {
                    m.x0 = m.x0.min(r.x0);
                    m.x1 = m.x1.max(r.x1);
                    m.y0 = m.y0.min(r.y0);
                    m.y1 = m.y1.max(r.y1);
                    continue;
                }
            }
            merged.push(r);
        }
        // A picture inside a table or another picture is part of it.
        let inside = |a: &Region, b: &Region| {
            a.x0 >= b.x0 - 0.01 && a.x1 <= b.x1 + 0.01 && a.y0 >= b.y0 - 0.01 && a.y1 <= b.y1 + 0.01
        };
        let cut = |r: &Region| matches!(r.kind, Kind::Picture | Kind::Formula | Kind::Table);
        let all = merged.clone();
        merged.retain(|r| {
            !all.iter().any(|o| {
                o != r
                    && cut(o)
                    && inside(r, o)
                    && !(inside(o, r) && (o.x0, o.y0, o.x1) >= (r.x0, r.y0, r.x1))
            })
        });
        Ok((merged, text))
    }

    /// Read lines, a handful at a time.
    /// Read lines. The readers learnt from short pieces of text, and a
    /// line across a whole page is several times wider than anything they
    /// saw: letters get squeezed out, small marks first. So a long line is
    /// read in pieces, cut where there is a gap in the ink.
    fn read(reader: &mut Reader, img: &RgbImage, lines: &[Found]) -> Result<Vec<Read>, String> {
        let most = PIECE;
        // (line, piece, whether a space stood where it was cut off)
        let mut pieces: Vec<(usize, Found, bool)> = Vec::new();
        for (i, f) in lines.iter().enumerate() {
            let (w, h) = (f.x1 - f.x0, (f.y1 - f.y0).max(1));
            if (w as f32) <= most * 1.3 * h as f32 {
                pieces.push((i, *f, false));
                continue;
            }
            // Ink per column.
            let crop = imageops::crop_imm(img, f.x0, f.y0, w, h).to_image();
            let gray = imageops::grayscale(&crop);
            let (mut lo, mut hi) = (255u8, 0u8);
            for p in gray.pixels() {
                lo = lo.min(p.0[0]);
                hi = hi.max(p.0[0]);
            }
            let mid = lo as u32 + (hi.saturating_sub(lo)) as u32 / 2;
            let dark = gray.pixels().filter(|p| (p.0[0] as u32) < mid).count();
            let ink_is_dark = dark * 2 < (w * h) as usize;
            let empty: Vec<bool> = (0..w)
                .map(|x| (0..h).all(|y| ((gray.get_pixel(x, y).0[0] as u32) < mid) != ink_is_dark))
                .collect();
            let want = ((w as f32 / (most * h as f32)).ceil() as u32).max(2);
            let step = w / want;
            let mut start = 0u32;
            for k in 1..want {
                // The widest gap near where the cut should fall.
                let (from, to) = (k * step - step / 3, k * step + step / 3);
                let (mut best, mut x) = (None::<(u32, u32)>, from.max(start + h));
                while x < to.min(w) {
                    if empty[x as usize] {
                        let a = x;
                        while x < w && empty[x as usize] {
                            x += 1;
                        }
                        if best.is_none_or(|(a0, b0)| x - a > b0 - a0) {
                            best = Some((a, x));
                        }
                    } else {
                        x += 1;
                    }
                }
                let Some((a, b)) = best else { continue };
                let cut = (a + b) / 2;
                let space = (b - a) as f32 > 0.2 * h as f32;
                pieces.push((
                    i,
                    Found {
                        x0: f.x0 + start,
                        x1: f.x0 + cut,
                        ..*f
                    },
                    space,
                ));
                start = cut;
            }
            pieces.push((
                i,
                Found {
                    x0: f.x0 + start,
                    ..*f
                },
                false,
            ));
        }
        let boxes: Vec<Found> = pieces.iter().map(|p| p.1).collect();
        let reads = Self::read_pieces(reader, img, &boxes)?;
        let mut out: Vec<Read> = lines
            .iter()
            .map(|_| Read {
                chars: Vec::new(),
                sure: 0.0,
            })
            .collect();
        let mut weight = vec![0.0f32; lines.len()];
        for ((i, piece, space), r) in pieces.iter().zip(reads) {
            let line = &lines[*i];
            let whole = (line.x1 - line.x0).max(1) as f32;
            let (off, part) = (
                (piece.x0 - line.x0) as f32 / whole,
                (piece.x1 - piece.x0) as f32,
            );
            let o = &mut out[*i];
            o.chars
                .extend(r.chars.iter().map(|(c, at)| (*c, off + at * part / whole)));
            if *space && o.chars.last().is_some_and(|c| c.0 != ' ') {
                o.chars.push((' ', off + part / whole));
            }
            o.sure += r.sure * part;
            weight[*i] += part;
        }
        for (o, w) in out.iter_mut().zip(weight) {
            if w > 0.0 {
                o.sure /= w;
            }
        }
        Ok(out)
    }

    fn read_pieces(
        reader: &mut Reader,
        img: &RgbImage,
        lines: &[Found],
    ) -> Result<Vec<Read>, String> {
        let mut order: Vec<usize> = (0..lines.len()).collect();
        let width = |f: &Found| {
            let (w, h) = ((f.x1 - f.x0) as f32, (f.y1 - f.y0) as f32);
            ((w * LINE_HEIGHT as f32 / h).round() as u32).clamp(16, MAX_LINE_WIDTH)
        };
        order.sort_by_key(|&i| width(&lines[i]));
        let mut out: Vec<Option<Read>> = (0..lines.len()).map(|_| None).collect();
        for group in order.chunks(8) {
            let widest = group.iter().map(|&i| width(&lines[i])).max().unwrap_or(16);
            let mut input =
                Array4::<f32>::zeros((group.len(), 3, LINE_HEIGHT as usize, widest as usize));
            for (n, &i) in group.iter().enumerate() {
                let f = &lines[i];
                let crop = imageops::crop_imm(img, f.x0, f.y0, f.x1 - f.x0, f.y1 - f.y0).to_image();
                let w = width(f);
                let line =
                    imageops::resize(&crop, w, LINE_HEIGHT, imageops::FilterType::CatmullRom);
                for (x, y, p) in line.enumerate_pixels() {
                    for c in 0..3 {
                        input[[n, c, y as usize, x as usize]] = p.0[2 - c] as f32 / 127.5 - 1.0;
                    }
                }
            }
            let result = reader
                .session
                .run(ort::inputs![
                    Tensor::from_array(input).map_err(|e| e.to_string())?
                ])
                .map_err(|e| e.to_string())?;
            let probs = result[0]
                .try_extract_array::<f32>()
                .map_err(|e| e.to_string())?;
            let shape = probs.shape().to_vec();
            if shape.len() != 3 || shape[0] != group.len() {
                return Err("unexpected output".into());
            }
            let (steps, classes) = (shape[1], shape[2]);
            let flat = probs
                .as_slice()
                .ok_or_else(|| "unexpected output".to_string())?;
            for (n, &i) in group.iter().enumerate() {
                let own = width(&lines[i]) as f32 / widest as f32;
                let mut chars = Vec::new();
                let (mut sum, mut count) = (0.0f32, 0usize);
                let mut last = 0usize;
                for t in 0..steps {
                    let row = &flat[(n * steps + t) * classes..(n * steps + t + 1) * classes];
                    let (mut best, mut p) = (0usize, f32::MIN);
                    for (k, &v) in row.iter().enumerate() {
                        if v > p {
                            best = k;
                            p = v;
                        }
                    }
                    if best != 0 && best != last {
                        let at = ((t as f32 + 0.5) / steps as f32 / own).min(1.0);
                        if let Some(s) = reader.chars.get(best) {
                            for ch in s.chars() {
                                chars.push((ch, at));
                            }
                        }
                        sum += p;
                        count += 1;
                    }
                    last = best;
                }
                out[i] = Some(Read {
                    chars,
                    sure: if count == 0 { 0.0 } else { sum / count as f32 },
                });
            }
        }
        Ok(out.into_iter().flatten().collect())
    }

    /// How sure a reading is, from 0 to 1. Long lines weigh more, and a
    /// line that was found but could not be read counts as not sure at all.
    fn sure(found: &[Found], reads: &[Read]) -> f32 {
        let (mut sum, mut all) = (0.0f32, 0.0f32);
        for (f, r) in found.iter().zip(reads) {
            let w = (f.x1 - f.x0) as f32;
            all += w;
            if r.chars.iter().any(|(c, _)| c.is_alphanumeric()) {
                sum += w * r.sure;
            }
        }
        if all > 0.0 { sum / all } else { 0.0 }
    }

    fn with_script<T>(
        &self,
        which: usize,
        f: impl FnOnce(&mut Reader) -> Result<T, String>,
    ) -> Result<T, String> {
        let mut loaded = self.scripts.lock().map_err(|e| e.to_string())?;
        if !loaded.iter().any(|(k, _)| *k == which) {
            let r = reader(&self.dir.join(SCRIPTS[which]))?;
            loaded.push((which, r));
        }
        let (_, r) = loaded
            .iter_mut()
            .find(|(k, _)| *k == which)
            .expect("just loaded");
        f(r)
    }
}

/// Where full stops stand in a line, as fractions of its width: small
/// round marks on the line the letters stand on, with nothing above or
/// below them. `top`, `bottom` and `stands` are what [`ink`] gave.
fn full_stops(gray: &GrayImage, top: f32, bottom: f32, stands: f32) -> Vec<f32> {
    let (w, h) = gray.dimensions();
    let (mut lo, mut hi) = (255u8, 0u8);
    for p in gray.pixels() {
        lo = lo.min(p.0[0]);
        hi = hi.max(p.0[0]);
    }
    if hi - lo < 40 || h < 8 {
        return Vec::new();
    }
    let mid = lo as u32 + (hi - lo) as u32 / 2;
    let dark = gray.pixels().filter(|p| (p.0[0] as u32) < mid).count();
    let ink_is_dark = dark * 2 < (w * h) as usize;
    let is_ink = |x: u32, y: u32| ((gray.get_pixel(x, y).0[0] as u32) < mid) == ink_is_dark;
    let (y0, y1) = ((top * h as f32) as u32, ((bottom * h as f32) as u32).min(h));
    let high = (y1.saturating_sub(y0)) as f32;
    let base = stands * h as f32;
    let mut out = Vec::new();
    let mut x = 0;
    while x < w {
        if !(y0..y1).any(|y| is_ink(x, y)) {
            x += 1;
            continue;
        }
        let start = x;
        let (mut r0, mut r1) = (u32::MAX, 0u32);
        while x < w {
            let rows: Vec<u32> = (y0..y1).filter(|&y| is_ink(x, y)).collect();
            let (Some(a), Some(b)) = (rows.first(), rows.last()) else {
                break;
            };
            r0 = r0.min(*a);
            r1 = r1.max(*b);
            x += 1;
        }
        let (wide, tall) = ((x - start) as f32, (r1 - r0 + 1) as f32);
        let small = |v: f32| v >= 0.07 * high && v <= 0.17 * high;
        if small(wide)
            && small(tall)
            && wide < 2.0 * tall
            && tall < 2.0 * wide
            && ((r1 + 1) as f32 - base).abs() <= 0.15 * high
        {
            out.push((start as f32 + wide / 2.0) / w as f32);
        }
    }
    out
}

/// The picture turned about its middle so that lines leaning by `angle`
/// (radians, positive when they sink to the right) lie level.
fn turn(img: &RgbImage, angle: f32) -> RgbImage {
    let (w, h) = img.dimensions();
    // What shows at the corners afterwards is paper.
    let paper = {
        let mut c = [0u32; 3];
        for (x, y) in [(2, 2), (w - 3, 2), (2, h - 3), (w - 3, h - 3)] {
            let p = img.get_pixel(x, y).0;
            for k in 0..3 {
                c[k] += p[k] as u32;
            }
        }
        image::Rgb([(c[0] / 4) as u8, (c[1] / 4) as u8, (c[2] / 4) as u8])
    };
    let (sin, cos) = angle.sin_cos();
    let (cx, cy) = (w as f32 / 2.0, h as f32 / 2.0);
    RgbImage::from_fn(w, h, |x, y| {
        let (dx, dy) = (x as f32 - cx, y as f32 - cy);
        let (sx, sy) = (cx + dx * cos - dy * sin, cy + dx * sin + dy * cos);
        if sx < 0.0 || sy < 0.0 || sx >= (w - 1) as f32 || sy >= (h - 1) as f32 {
            return paper;
        }
        let (x0, y0) = (sx as u32, sy as u32);
        let (ax, ay) = (sx - x0 as f32, sy - y0 as f32);
        let mut out = [0u8; 3];
        for (k, o) in out.iter_mut().enumerate() {
            let at = |x: u32, y: u32| img.get_pixel(x, y).0[k] as f32;
            let v = at(x0, y0) * (1.0 - ax) * (1.0 - ay)
                + at(x0 + 1, y0) * ax * (1.0 - ay)
                + at(x0, y0 + 1) * (1.0 - ax) * ay
                + at(x0 + 1, y0 + 1) * ax * ay;
            *o = v.round() as u8;
        }
        image::Rgb(out)
    })
}

/// Where the ink of a line starts and ends, top to bottom, and where its
/// letters stand, all as fractions of the crop. The box round a line has
/// air above and below.
fn ink(gray: &GrayImage) -> (f32, f32, f32) {
    let (w, h) = gray.dimensions();
    let (mut lo, mut hi) = (255u8, 0u8);
    for p in gray.pixels() {
        lo = lo.min(p.0[0]);
        hi = hi.max(p.0[0]);
    }
    if hi - lo < 40 || h < 4 {
        return (0.0, 1.0, 1.0);
    }
    let mid = lo as u32 + (hi - lo) as u32 / 2;
    let dark = gray.pixels().filter(|p| (p.0[0] as u32) < mid).count();
    // Ink is whichever there is less of.
    let ink_is_dark = dark * 2 < (w * h) as usize;
    let need = ((w as f32 * 0.02) as usize).max(2);
    let rows: Vec<usize> = (0..h)
        .map(|y| {
            (0..w)
                .filter(|&x| ((gray.get_pixel(x, y).0[0] as u32) < mid) == ink_is_dark)
                .count()
        })
        .collect();
    let first = rows.iter().position(|&r| r >= need).unwrap_or(0);
    let last = rows
        .iter()
        .rposition(|&r| r >= need)
        .unwrap_or(h as usize - 1);
    if last <= first {
        return (0.0, 1.0, 1.0);
    }
    // The body of the letters is where most of the ink is; tails below it
    // are thin.
    let most = rows[first..=last].iter().copied().max().unwrap_or(0);
    let body = rows[first..=last]
        .iter()
        .rposition(|&r| r * 5 >= most * 2)
        .map(|i| first + i)
        .unwrap_or(last);
    (
        first as f32 / h as f32,
        (last + 1) as f32 / h as f32,
        (body + 1) as f32 / h as f32,
    )
}

impl Recognizer for Models {
    fn layout(&self, image: &[u8]) -> Result<Vec<Region>, String> {
        let img = image::load_from_memory(image)
            .map_err(|e| e.to_string())?
            .to_rgb8();
        if img.width() < 32 || img.height() < 32 {
            return Ok(Vec::new());
        }
        Ok(self.regions(&img)?.0)
    }

    fn recognize(&self, image: &[u8]) -> Result<Page, String> {
        let img = image::load_from_memory(image)
            .map_err(|e| e.to_string())?
            .to_rgb8();
        let (w, h) = img.dimensions();
        if w < 32 || h < 32 {
            return Ok(Page::default());
        }
        // A page that lies a little crooked on the scanner is turned
        // straight first: otherwise the box round each line also catches
        // its neighbours, and lines no longer sit evenly below each other.
        let (mut found, lean) = self.find_lines(&img)?;
        let degrees = lean.atan().to_degrees();
        let img = if (0.15..=4.0).contains(&degrees.abs()) {
            let straight = turn(&img, lean.atan());
            found = self.find_lines(&straight)?.0;
            straight
        } else {
            img
        };
        let (mut regions, text) = self.regions(&img)?;
        // A title at the top of a page is sometimes called both a heading
        // and a running head. It is a heading.
        let headings: Vec<Region> = regions
            .iter()
            .filter(|r| r.kind == Kind::Heading)
            .copied()
            .collect();
        regions.retain(|r| {
            r.kind != Kind::Furniture
                || !headings.iter().any(|t| {
                    let shared = (t.x1.min(r.x1) - t.x0.max(r.x0)).max(0.0)
                        * (t.y1.min(r.y1) - t.y0.max(r.y0)).max(0.0);
                    shared > 0.6 * ((r.x1 - r.x0) * (r.y1 - r.y0)).max(1e-9)
                })
        });

        // A few words right beside a picture that the layout does not
        // call text are its labels: the names of the axes, a legend. They
        // belong in the picture.
        if !regions.is_empty() {
            let frac = |f: &Found| {
                [
                    f.x0 as f32 / w as f32,
                    f.y0 as f32 / h as f32,
                    f.x1 as f32 / w as f32,
                    f.y1 as f32 / h as f32,
                ]
            };
            let mid_in = |b: &[f32; 4], r: &[f32; 4]| {
                let (x, y) = ((b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0);
                x >= r[0] && x <= r[2] && y >= r[1] && y <= r[3]
            };
            for f in &found {
                let b = frac(f);
                if text.iter().any(|t| mid_in(&b, t))
                    || regions
                        .iter()
                        .any(|r| mid_in(&b, &[r.x0, r.y0, r.x1, r.y1]))
                {
                    continue;
                }
                let near = 0.03;
                if let Some(r) = regions.iter_mut().find(|r| {
                    r.kind == Kind::Picture
                        && b[2] > r.x0 - near
                        && b[0] < r.x1 + near
                        && b[3] > r.y0 - near
                        && b[1] < r.y1 + near
                }) {
                    r.x0 = r.x0.min(b[0]);
                    r.y0 = r.y0.min(b[1]);
                    r.x1 = r.x1.max(b[2]);
                    r.y1 = r.y1.max(b[3]);
                }
            }
        }

        // Marks stacked above or below the letters are sometimes found as
        // a line of their own, lying across the line they belong to.
        let part_of = |a: &Found, b: &Found| {
            let area = |f: &Found| (f.x1 - f.x0) as u64 * (f.y1 - f.y0) as u64;
            let over = |a0: u32, a1: u32, b0: u32, b1: u32| a1.min(b1).saturating_sub(a0.max(b0));
            area(a) < area(b)
                && over(a.y0, a.y1, b.y0, b.y1) * 2 >= a.y1 - a.y0
                && over(a.x0, a.x1, b.x0, b.x1) * 5 >= (a.x1 - a.x0) * 4
        };
        let whole = found.clone();
        found.retain(|a| !whole.iter().any(|b| part_of(a, b)));

        // Running heads and page numbers are no larger than the text. A
        // line well above that size is a title, also when the layout takes
        // it for a running head.
        let mut heights: Vec<u32> = found.iter().map(|f| f.y1 - f.y0).collect();
        heights.sort_unstable();
        let ordinary = heights.get(heights.len() / 2).copied().unwrap_or(0) as f32;
        for f in &found {
            if ((f.y1 - f.y0) as f32) < 1.4 * ordinary {
                continue;
            }
            let (x, y) = (
                (f.x0 + f.x1) as f32 / 2.0 / w as f32,
                (f.y0 + f.y1) as f32 / 2.0 / h as f32,
            );
            for r in regions.iter_mut().filter(|r| {
                r.kind == Kind::Furniture && x >= r.x0 && x <= r.x1 && y >= r.y0 && y <= r.y1
            }) {
                r.kind = Kind::Heading;
            }
        }

        // Words in pictures, formulas, tables and running heads are not
        // read: they stay in the picture, or are left out.
        found = found
            .into_iter()
            .filter(|f| {
                let (x, y) = (
                    (f.x0 + f.x1) as f32 / 2.0 / w as f32,
                    (f.y0 + f.y1) as f32 / 2.0 / h as f32,
                );
                !regions.iter().any(|r| {
                    // The words of a table are read: it may be rebuilt.
                    !matches!(r.kind, Kind::Heading | Kind::Table)
                        && x >= r.x0
                        && x <= r.x1
                        && y >= r.y0
                        && y <= r.y1
                })
            })
            .collect();
        if found.is_empty() {
            return Ok(Page {
                regions,
                ..Page::default()
            });
        }
        let mut reads = {
            let mut text = self.text.lock().map_err(|e| e.to_string())?;
            Self::read(&mut text, &img, &found)?
        };

        // Writing the main reader does not know comes out unsure. Let the
        // script readers try a few long lines and keep the surest.
        let mut sure = Self::sure(&found, &reads);

        // The main reader knows the Greek letters from formulas, and reads
        // Greek prose as a confident jumble of them. That is the Greek
        // reader's job.
        let (greek, letters) = reads
            .iter()
            .flat_map(|r| r.chars.iter())
            .filter(|(c, _)| c.is_alphabetic())
            .fold((0usize, 0usize), |(g, n), (c, _)| {
                (g + ('\u{370}'..='\u{3ff}').contains(c) as usize, n + 1)
            });
        let greek_page = letters >= 20 && greek * 10 >= letters * 3;
        if greek_page {
            if let Some(k) = SCRIPTS.iter().position(|s| *s == GREEK) {
                if self.dir.join(GREEK).join("inference.onnx").is_file() {
                    reads = self.with_script(k, |r| Self::read(r, &img, &found))?;
                    sure = Self::sure(&found, &reads);
                }
            }
        }
        if !greek_page && sure < 0.9 && found.len() >= 2 {
            let mut sample: Vec<Found> = found.clone();
            sample.sort_by_key(|f| std::cmp::Reverse(f.x1 - f.x0));
            sample.truncate(6);
            let base = {
                let mut text = self.text.lock().map_err(|e| e.to_string())?;
                Self::sure(&sample, &Self::read(&mut text, &img, &sample)?)
            };
            let liked = *self.liked.lock().map_err(|e| e.to_string())?;
            let mut order: Vec<usize> = (0..SCRIPTS.len()).collect();
            if let Some(k) = liked {
                order.retain(|&i| i != k);
                order.insert(0, k);
            }
            let mut best: Option<(usize, f32)> = None;
            for k in order {
                if !self.dir.join(SCRIPTS[k]).join("inference.onnx").is_file() {
                    continue;
                }
                let s = self.with_script(k, |r| {
                    Ok(Self::sure(&sample, &Self::read(r, &img, &sample)?))
                })?;
                if s > base + 0.03 && best.is_none_or(|(_, b)| s > b) {
                    best = Some((k, s));
                }
            }
            if let Some((k, _)) = best {
                let other = self.with_script(k, |r| Self::read(r, &img, &found))?;
                let s = Self::sure(&found, &other);
                if s > sure {
                    reads = other;
                    sure = s;
                    *self.liked.lock().map_err(|e| e.to_string())? = Some(k);
                }
            }
        }

        let mut lines = Vec::new();
        for (f, r) in found.iter().zip(reads) {
            if r.chars.iter().all(|(c, _)| c.is_whitespace()) {
                continue;
            }
            let crop = imageops::crop_imm(&img, f.x0, f.y0, f.x1 - f.x0, f.y1 - f.y0).to_image();
            let gray = image::DynamicImage::ImageRgb8(crop).to_luma8();
            let (a, b, stands) = ink(&gray);
            let (bw, bh) = ((f.x1 - f.x0) as f32, (f.y1 - f.y0) as f32);
            let top = (f.y0 as f32 + a * bh) / h as f32;
            let bottom = (f.y0 as f32 + b * bh) / h as f32;
            let base = (f.y0 as f32 + stands * bh) / h as f32;

            // Split into words; a character sits where the reader saw it.
            let step = if r.chars.len() > 1 {
                let (first, last) = (r.chars[0].1, r.chars[r.chars.len() - 1].1);
                ((last - first) / (r.chars.len() - 1) as f32).max(0.002)
            } else {
                0.02
            };
            let mut words = Vec::new();
            let mut cur: Option<(String, f32, f32)> = None;
            for (ch, at) in r.chars {
                if ch.is_whitespace() {
                    if let Some(wd) = cur.take() {
                        words.push(wd);
                    }
                    continue;
                }
                match cur.as_mut() {
                    Some(wd) => {
                        wd.0.push(ch);
                        wd.2 = at;
                    }
                    None => cur = Some((ch.to_string(), at, at)),
                }
            }
            if let Some(wd) = cur.take() {
                words.push(wd);
            }
            let mut words: Vec<Word> = words
                .into_iter()
                .map(|(text, a, b)| Word {
                    // The readers report letters from left to right.
                    text: super::reading_order(&text),
                    x0: (f.x0 as f32 + ((a - step / 2.0).max(0.0)) * bw) / w as f32,
                    x1: (f.x0 as f32 + ((b + step / 2.0).min(1.0)) * bw) / w as f32,
                })
                .collect();
            // The reader for Arabic leaves out full stops. They are plain
            // to see, so they are taken from the ink.
            let rtl = |w: &Word| w.text.chars().any(super::right_to_left);
            if words.iter().any(rtl) && !words.iter().any(|w| w.text.contains('.')) {
                for dot in full_stops(&gray, a, b, stands) {
                    let x = (f.x0 as f32 + dot * bw) / w as f32;
                    // The word it ends stands to its right.
                    let word = words
                        .iter_mut()
                        .filter(|wd| (wd.x0 + wd.x1) / 2.0 > x)
                        .min_by(|p, q| p.x0.total_cmp(&q.x0));
                    if let Some(word) = word
                        && rtl(word)
                        && word.text.chars().last().is_some_and(char::is_alphanumeric)
                    {
                        word.text.push('.');
                    }
                }
            }
            if !words.is_empty() {
                lines.push(Line {
                    top,
                    bottom,
                    words,
                    sure: r.sure,
                    base: Some(base),
                });
            }
        }
        Ok(Page {
            lines,
            sure,
            regions,
        })
    }
}
