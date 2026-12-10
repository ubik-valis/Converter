//! Page geometry: glyphs -> rows -> column regions in reading order.

use crate::pdf::{Glyph, RawPage};

/// A glyph prepared for layout analysis.
#[derive(Clone, Debug)]
pub struct G {
    pub ch: char,
    pub x: f32,
    pub w: f32,
    pub base: f32,
    pub size: f32,
    pub bold: bool,
    pub italic: bool,
    pub mono: bool,
    pub sup: bool,
    pub sub: bool,
    /// A space glyph preceded this one in the PDF.
    pub space_before: bool,
    /// Number of the footnote this glyph is a marker for; 0 = none.
    pub note: u32,
    /// Block of a tagged PDF this glyph belongs to; 0 = none.
    pub tag: u32,
}

impl G {
    pub fn right(&self) -> f32 {
        self.x + self.w
    }
}

/// One line of text (or part of one), glyphs sorted left to right.
#[derive(Clone, Debug)]
pub struct Line {
    pub gs: Vec<G>,
    pub x0: f32,
    pub x1: f32,
    pub base: f32,
    pub size: f32,
}

impl Line {
    pub fn new(mut gs: Vec<G>) -> Line {
        gs.sort_by(|a, b| a.x.total_cmp(&b.x));
        let x0 = gs.iter().map(|g| g.x).fold(f32::MAX, f32::min);
        let x1 = gs.iter().map(|g| g.right()).fold(f32::MIN, f32::max);
        let size = dominant_size(&gs);
        // Baseline of the glyphs at the dominant size (ignores super/subscripts).
        let mut bases: Vec<f32> = gs
            .iter()
            .filter(|g| (g.size - size).abs() < 0.05 * size)
            .map(|g| g.base)
            .collect();
        if bases.is_empty() {
            bases = gs.iter().map(|g| g.base).collect();
        }
        bases.sort_by(|a, b| a.total_cmp(b));
        let base = bases[bases.len() / 2];
        Line {
            gs,
            x0,
            x1,
            base,
            size,
        }
    }
    pub fn top(&self) -> f32 {
        self.base - 0.8 * self.size
    }
    pub fn bottom(&self) -> f32 {
        self.base + 0.2 * self.size
    }
    pub fn all(&self, f: impl Fn(&G) -> bool) -> bool {
        self.gs.iter().all(f)
    }
    /// The tagged block most of this line belongs to; 0 = none.
    pub fn tag(&self) -> u32 {
        let mut best = (0u32, 0usize);
        let mut seen: Vec<(u32, usize)> = Vec::new();
        for g in self.gs.iter().filter(|g| g.tag > 0) {
            match seen.iter_mut().find(|(t, _)| *t == g.tag) {
                Some(e) => e.1 += 1,
                None => seen.push((g.tag, 1)),
            }
        }
        for (t, n) in seen {
            if n > best.1 {
                best = (t, n);
            }
        }
        best.0
    }
}

pub fn dominant_size(gs: &[G]) -> f32 {
    let mut counts: Vec<(i32, usize)> = Vec::new();
    for g in gs {
        let k = (g.size * 4.0).round() as i32;
        match counts.iter_mut().find(|c| c.0 == k) {
            Some(c) => c.1 += 1,
            None => counts.push((k, 1)),
        }
    }
    counts.sort_by(|a, b| b.1.cmp(&a.1).then(b.0.cmp(&a.0)));
    counts.first().map(|c| c.0 as f32 / 4.0).unwrap_or(10.0)
}

/// Cluster a page's glyphs into rows by baseline. Space glyphs are folded
/// into `space_before`; missing widths are estimated; double-struck glyphs
/// (fake bold) are dropped.
pub fn rows(page: &RawPage) -> Vec<Line> {
    let mut gs: Vec<&Glyph> = page.glyphs.iter().collect();
    gs.sort_by(|a, b| a.base.total_cmp(&b.base).then(a.x.total_cmp(&b.x)));
    let mut groups: Vec<Vec<&Glyph>> = Vec::new();
    let mut last_base = f32::MIN;
    for g in gs {
        let tol = (0.12 * g.size).max(0.8);
        if groups.is_empty() || g.base - last_base > tol {
            groups.push(Vec::new());
        }
        last_base = g.base;
        groups.last_mut().unwrap().push(g);
    }
    // Some engines report no advance width for text on rotated pages. Learn
    // each character's width from the tightest spacing it ever shows: inside
    // a word, the distance to the next glyph is exactly the advance.
    // Per style: (min, max, samples). Per character over all styles: min.
    let mut learned: std::collections::HashMap<(char, bool, bool), (f32, f32, usize)> =
        std::collections::HashMap::new();
    let mut any_style: std::collections::HashMap<char, f32> = std::collections::HashMap::new();
    for grp in groups.iter_mut() {
        grp.sort_by(|a, b| a.x.total_cmp(&b.x));
        for w in grp.windows(2) {
            let (g, n) = (w[0], w[1]);
            let d = (n.x - g.x) / g.size;
            if g.w <= 0.0 && d > 0.05 {
                let e = learned
                    .entry((g.ch, g.bold, g.italic))
                    .or_insert((f32::MAX, 0.0, 0));
                *e = (e.0.min(d), e.1.max(d), e.2 + 1);
                let a = any_style.entry(g.ch).or_insert(f32::MAX);
                *a = a.min(d);
            }
        }
    }
    let estimate = |g: &Glyph| -> f32 {
        let cap = if g.mono {
            0.6
        } else if g.ch.is_alphanumeric() {
            1.0
        } else if matches!(g.ch, '.' | ',' | ';' | ':' | '!' | '\'' | '|' | '\u{2019}') {
            // Almost always followed by a space, so never seen "tight".
            0.3
        } else {
            0.5
        };
        let own = learned.get(&(g.ch, g.bold, g.italic));
        let w = match own {
            // Seen both inside words and at word ends, or often enough.
            Some((min, max, n)) if max - min >= 0.15 || *n >= 8 => *min,
            // Rare in this style (a heading, say): borrow from other styles.
            Some((min, _, _)) => min.min(any_style.get(&g.ch).copied().unwrap_or(f32::MAX)),
            None => any_style.get(&g.ch).copied().unwrap_or(0.5),
        };
        w.min(cap) * g.size
    };
    let mut out = Vec::new();
    for grp in groups {
        let mut row: Vec<G> = Vec::new();
        let mut pending_space = false;
        for g in grp.iter() {
            if g.ch.is_whitespace() && g.ch != '\u{a0}' {
                pending_space = true;
                continue;
            }
            let w = if g.w > 0.0 { g.w } else { estimate(g) };
            if let Some(p) = row.last() {
                if p.ch == g.ch
                    && (p.x - g.x).abs() < 0.08 * g.size
                    && (p.size - g.size).abs() < 0.01
                {
                    continue;
                }
            }
            row.push(G {
                ch: g.ch,
                x: g.x,
                w,
                base: g.base,
                size: g.size,
                bold: g.bold,
                italic: g.italic,
                mono: g.mono,
                sup: false,
                sub: false,
                space_before: pending_space && !row.is_empty(),
                note: 0,
                tag: g.tag,
            });
            pending_space = false;
        }
        if !row.is_empty() {
            reorder(&mut row, page.mirrored);
            out.push(Line::new(row));
        }
    }
    out
}

// ---------------------------------------------------------------------------
// XY-cut
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub enum AtomKind {
    Text(Vec<G>),
    Image(usize),
    Table(usize),
}

#[derive(Clone, Debug)]
pub struct Atom {
    pub x0: f32,
    pub x1: f32,
    pub top: f32,
    pub bottom: f32,
    pub kind: AtomKind,
}

/// Split a row into atoms at gaps that could be column gutters.
pub fn atoms_of(row: Line) -> Vec<Atom> {
    let mut out = Vec::new();
    let mut cur: Vec<G> = Vec::new();
    let flush = |cur: &mut Vec<G>, out: &mut Vec<Atom>| {
        if cur.is_empty() {
            return;
        }
        let l = Line::new(std::mem::take(cur));
        out.push(Atom {
            x0: l.x0,
            x1: l.x1,
            top: l.top(),
            bottom: l.bottom(),
            kind: AtomKind::Text(l.gs),
        });
    };
    for g in row.gs {
        if let Some(p) = cur.last() {
            if g.x - p.right() >= 0.75 * g.size.max(p.size) {
                flush(&mut cur, &mut out);
            }
        }
        cur.push(g);
    }
    flush(&mut cur, &mut out);
    out
}

enum Node {
    Leaf(Vec<Atom>),
    Cols(Vec<Node>, Vec<(f32, f32)>),
    Rows(Vec<Node>),
}

fn weight(a: &Atom) -> usize {
    match a.kind {
        AtomKind::Text(_) => 1,
        AtomKind::Image(_) | AtomKind::Table(_) => 3,
    }
}

/// Widest vertical whitespace strip that plausibly separates two columns.
fn find_vcut(atoms: &[Atom], em: f32) -> Option<(f32, f32)> {
    let mut idx: Vec<usize> = (0..atoms.len()).collect();
    idx.sort_by(|a, b| atoms[*a].x0.total_cmp(&atoms[*b].x0));
    let min_x = atoms[idx[0]].x0;
    let max_x = atoms.iter().map(|a| a.x1).fold(f32::MIN, f32::max);
    let mut best: Option<(f32, f32)> = None;
    let mut reach = atoms[idx[0]].x1;
    for &i in &idx[1..] {
        let a = &atoms[i];
        if a.x0 > reach {
            let (ga, gb) = (reach, a.x0);
            let width = gb - ga;
            // Count lines, not fragments: one justified line with wide word
            // gaps is several fragments but no column.
            let side = |f: &dyn Fn(&Atom) -> bool| -> usize {
                let mut v: Vec<(f32, usize)> = atoms
                    .iter()
                    .filter(|t| f(t))
                    .map(|t| (t.top, weight(t)))
                    .collect();
                v.sort_by(|a, b| a.0.total_cmp(&b.0));
                let mut n = 0;
                let mut last = f32::MIN;
                for (top, w) in v {
                    if top - last > 0.3 * em {
                        n += w;
                    }
                    last = top;
                }
                n
            };
            let left = side(&|t| t.x1 <= ga + 0.01);
            let right = side(&|t| t.x0 >= gb - 0.01);
            let need = if width >= 1.5 * em { 3 } else { 4 };
            let wide_enough = ga - min_x >= 5.0 * em && max_x - gb >= 5.0 * em;
            if width >= (0.6 * em).max(5.0) && left >= need && right >= need && wide_enough {
                // The two sides must actually sit next to each other.
                let span = |f: &dyn Fn(&Atom) -> bool| {
                    let t = atoms
                        .iter()
                        .filter(|t| f(t))
                        .map(|t| t.top)
                        .fold(f32::MAX, f32::min);
                    let b = atoms
                        .iter()
                        .filter(|t| f(t))
                        .map(|t| t.bottom)
                        .fold(f32::MIN, f32::max);
                    (t, b)
                };
                let (lt, lb) = span(&|t| t.x1 <= ga + 0.01);
                let (rt, rb) = span(&|t| t.x0 >= gb - 0.01);
                let overlap = lb.min(rb) - lt.max(rt);
                let shorter = (lb - lt).min(rb - rt);
                if overlap > 0.3 * shorter && best.is_none_or(|(a, b)| width > b - a) {
                    best = Some((ga, gb));
                }
            }
        }
        reach = reach.max(a.x1);
    }
    best
}

/// A heading that interrupts a multi-column layout: a band of larger type
/// with clear space across the full width above and below it, and text on
/// both sides. Columns above it are read before columns below it.
fn spanning_heading(atoms: &[Atom], em: f32, gutter: (f32, f32)) -> Option<(f32, f32)> {
    let mut idx: Vec<usize> = (0..atoms.len()).collect();
    idx.sort_by(|a, b| atoms[*a].top.total_cmp(&atoms[*b].top));
    // Bands of vertically overlapping fragments: (top, bottom, all large type).
    let mut bands: Vec<(f32, f32, bool)> = Vec::new();
    for &i in &idx {
        let a = &atoms[i];
        let large = match &a.kind {
            AtomKind::Text(gs) => gs.iter().all(|g| g.size >= 1.15 * em),
            AtomKind::Image(_) | AtomKind::Table(_) => false,
        };
        match bands.last_mut() {
            Some(b) if a.top <= b.1 => {
                b.1 = b.1.max(a.bottom);
                b.2 &= large;
            }
            _ => bands.push((a.top, a.bottom, large)),
        }
    }
    let min_x = atoms.iter().map(|a| a.x0).fold(f32::MAX, f32::min);
    let max_x = atoms.iter().map(|a| a.x1).fold(f32::MIN, f32::max);
    (1..bands.len().saturating_sub(1))
        .find(|&i| {
            let (top, bottom, large) = bands[i];
            // Clear space on both sides, and placed like a heading for the
            // whole width: at the left margin or centred.
            let clear = top - bands[i - 1].1 >= 0.5 * em && bands[i + 1].0 - bottom >= 0.5 * em;
            let inside = atoms
                .iter()
                .filter(|a| a.top >= top - 0.01 && a.bottom <= bottom + 0.01);
            let (x0, x1) =
                inside.fold((f32::MAX, f32::MIN), |(l, r), a| (l.min(a.x0), r.max(a.x1)));
            let placed = x0 - min_x <= em || ((x0 + x1) / 2.0 - (min_x + max_x) / 2.0).abs() <= em;
            // Columns on both sides of the gutter, above and below.
            let has = |above: bool, left: bool| {
                atoms.iter().any(|a| {
                    (if above {
                        a.bottom < top
                    } else {
                        a.top > bottom
                    }) && (if left {
                        a.x1 <= gutter.0 + 0.01
                    } else {
                        a.x0 >= gutter.1 - 0.01
                    })
                })
            };
            // Two headings side by side, one at the start of each column,
            // are not one heading across the page.
            let (mut crossing, mut left, mut right) = (false, false, false);
            for a in atoms
                .iter()
                .filter(|a| a.top >= top - 0.01 && a.bottom <= bottom + 0.01)
            {
                crossing |= a.x0 < gutter.0 && a.x1 > gutter.1;
                left |= a.x1 <= gutter.0 + 0.01;
                right |= a.x0 >= gutter.1 - 0.01 && a.x0 - gutter.1 <= em;
            }
            let side_by_side = !crossing && left && right;
            large
                && !side_by_side
                && clear
                && placed
                && has(true, true)
                && has(true, false)
                && has(false, true)
                && has(false, false)
        })
        .map(|i| (bands[i].0, bands[i].1))
}

fn xycut(atoms: Vec<Atom>, em: f32, depth: usize, hint: Option<(f32, f32)>) -> Node {
    if atoms.len() < 2 || depth > 400 {
        return Node::Leaf(atoms);
    }
    // A gutter already established for this band of the page also holds for
    // a part of it that is too short to prove columns on its own.
    let inherited = hint.filter(|&(a, b)| {
        let third = (b - a) / 3.0;
        atoms.iter().all(|t| t.x1 <= a + third || t.x0 >= b - third)
            && atoms.iter().any(|t| t.x1 <= a + third)
            && atoms.iter().any(|t| t.x0 >= b - third)
    });
    if let Some((a, b)) = find_vcut(&atoms, em).or(inherited) {
        if let Some((top, bottom)) = spanning_heading(&atoms, em, (a, b)) {
            let mut parts: [Vec<Atom>; 3] = Default::default();
            for t in atoms {
                let m = (t.top + t.bottom) / 2.0;
                parts[if m < top {
                    0
                } else if m <= bottom {
                    1
                } else {
                    2
                }]
                .push(t);
            }
            let [above, strip, below] = parts;
            let g = Some((a, b));
            return Node::Rows(vec![
                xycut(above, em, depth + 1, g),
                Node::Leaf(strip),
                xycut(below, em, depth + 1, g),
            ]);
        }
        let mid = (a + b) / 2.0;
        let (l, r): (Vec<Atom>, Vec<Atom>) =
            atoms.into_iter().partition(|t| (t.x0 + t.x1) / 2.0 < mid);
        return Node::Cols(
            vec![xycut(l, em, depth + 1, None), xycut(r, em, depth + 1, None)],
            vec![(a, b)],
        );
    }
    // Largest horizontal gap.
    let mut idx: Vec<usize> = (0..atoms.len()).collect();
    idx.sort_by(|a, b| atoms[*a].top.total_cmp(&atoms[*b].top));
    let mut reach = atoms[idx[0]].bottom;
    let mut best: Option<(f32, f32)> = None;
    for &i in &idx[1..] {
        let a = &atoms[i];
        if a.top > reach && best.is_none_or(|(x, y)| a.top - reach > y - x) {
            best = Some((reach, a.top));
        }
        reach = reach.max(a.bottom);
    }
    match best {
        None => Node::Leaf(atoms),
        Some((a, b)) => {
            let mid = (a + b) / 2.0;
            let (t, bt): (Vec<Atom>, Vec<Atom>) = atoms
                .into_iter()
                .partition(|x| (x.top + x.bottom) / 2.0 < mid);
            Node::Rows(vec![
                xycut(t, em, depth + 1, None),
                xycut(bt, em, depth + 1, None),
            ])
        }
    }
}

/// Flatten nested rows, merge neighbouring leaves, and merge neighbouring
/// column groups that share their gutters (one multi-column band that an
/// accidental horizontal gap had split in two).
fn normalize(node: Node) -> Node {
    match node {
        Node::Leaf(a) => Node::Leaf(a),
        Node::Cols(kids, g) => Node::Cols(kids.into_iter().map(normalize).collect(), g),
        Node::Rows(kids) => {
            let mut flat: Vec<Node> = Vec::new();
            for k in kids {
                match normalize(k) {
                    Node::Rows(inner) => flat.extend(inner),
                    other => flat.push(other),
                }
            }
            let mut out: Vec<Node> = Vec::new();
            for k in flat {
                match (out.pop(), k) {
                    (Some(Node::Leaf(mut a)), Node::Leaf(b)) => {
                        a.extend(b);
                        out.push(Node::Leaf(a));
                    }
                    (Some(Node::Cols(ka, ga)), Node::Cols(kb, gb))
                        if ka.len() == kb.len()
                            && ga.iter().zip(&gb).all(|(x, y)| x.0.max(y.0) < x.1.min(y.1)) =>
                    {
                        let merged: Vec<Node> = ka
                            .into_iter()
                            .zip(kb)
                            .map(|(x, y)| normalize(Node::Rows(vec![x, y])))
                            .collect();
                        let g = ga
                            .iter()
                            .zip(&gb)
                            .map(|(x, y)| (x.0.max(y.0), x.1.min(y.1)))
                            .collect();
                        out.push(Node::Cols(merged, g));
                    }
                    (Some(prev), k) => {
                        out.push(prev);
                        out.push(k);
                    }
                    (None, k) => out.push(k),
                }
            }
            if out.len() == 1 {
                out.pop().unwrap()
            } else {
                Node::Rows(out)
            }
        }
    }
}

fn leaves(node: Node, out: &mut Vec<Vec<Atom>>) {
    match node {
        Node::Leaf(a) => {
            if !a.is_empty() {
                out.push(a)
            }
        }
        Node::Cols(kids, _) | Node::Rows(kids) => {
            for k in kids {
                leaves(k, out);
            }
        }
    }
}

/// Something placed in a column: a line of text or an image.
#[derive(Clone, Debug)]
pub enum Item {
    Line(Line),
    Image(usize),
    Table(usize),
}

/// One column chunk; items are in reading order.
#[derive(Clone, Debug)]
pub struct Region {
    pub items: Vec<Item>,
    pub left: f32,
    pub right: f32,
}

/// Order a page's atoms into column regions.
pub fn regions(atoms: Vec<Atom>, em: f32) -> Vec<Region> {
    let mut ls = Vec::new();
    leaves(normalize(xycut(atoms, em, 0, None)), &mut ls);
    ls.into_iter().map(region_of).collect()
}

fn region_of(atoms: Vec<Atom>) -> Region {
    // Re-join atoms that share a baseline into lines.
    let mut text: Vec<G> = Vec::new();
    let mut images: Vec<(f32, Item)> = Vec::new();
    for a in atoms {
        match a.kind {
            AtomKind::Text(gs) => text.extend(gs),
            AtomKind::Image(i) => images.push((a.top, Item::Image(i))),
            AtomKind::Table(i) => images.push((a.top, Item::Table(i))),
        }
    }
    text.sort_by(|a, b| a.base.total_cmp(&b.base));
    let mut lines: Vec<Line> = Vec::new();
    let mut cur: Vec<G> = Vec::new();
    for g in text {
        if let Some(p) = cur.last() {
            if g.base - p.base > (0.12 * g.size).max(0.8) {
                lines.push(Line::new(std::mem::take(&mut cur)));
            }
        }
        cur.push(g);
    }
    if !cur.is_empty() {
        lines.push(Line::new(cur));
    }
    let mut lines = merge_scripts(lines);
    lines.iter_mut().for_each(mark_unraised_markers);
    let left = lines.iter().map(|l| l.x0).fold(f32::MAX, f32::min);
    let right = lines.iter().map(|l| l.x1).fold(f32::MIN, f32::max);
    let mut items: Vec<(f32, Item)> = lines
        .into_iter()
        .map(|l| (l.top(), Item::Line(l)))
        .collect();
    items.extend(images);
    items.sort_by(|a, b| a.0.total_cmp(&b.0));
    Region {
        items: items.into_iter().map(|i| i.1).collect(),
        left,
        right,
    }
}

/// Fold small raised or lowered rows (footnote markers, exponents, indices)
/// into the line they belong to.
fn merge_scripts(mut lines: Vec<Line>) -> Vec<Line> {
    let mut i = 0;
    while i < lines.len() {
        let s = &lines[i];
        let mut host: Option<usize> = None;
        for j in [i.wrapping_sub(1), i + 1] {
            let Some(m) = lines.get(j) else { continue };
            // Browsers set raised text at 83 % of the size; that close to
            // the full size only a few glyphs can be a marker.
            let limit = if s.gs.len() <= 8 { 0.88 } else { 0.8 };
            if s.size > limit * m.size {
                continue;
            }
            let overlap = s.bottom().min(m.bottom()) - s.top().max(m.top());
            let inside = s.x0 >= m.x0 - m.size && s.x1 <= m.x1 + 2.0 * m.size;
            if overlap >= 0.4 * s.size && inside {
                host = Some(j);
                break;
            }
        }
        match host {
            Some(j) => {
                let s = lines.remove(i);
                let j = if j > i { j - 1 } else { j };
                let m = &mut lines[j];
                let raised = s.base < m.base - 0.1 * m.size;
                let lowered = s.base > m.base + 0.05 * m.size;
                let mut gs = std::mem::take(&mut m.gs);
                gs.extend(s.gs.into_iter().map(|mut g| {
                    g.sup = raised;
                    g.sub = lowered;
                    g
                }));
                let (base, size) = (m.base, m.size);
                *m = Line::new(gs);
                m.base = base;
                m.size = size;
                i = i.saturating_sub(1);
            }
            None => i += 1,
        }
    }
    lines
}

/// Footnote markers whose rise the PDF engine did not report: a short run of
/// small digits or reference marks glued to the end of a word.
fn mark_unraised_markers(line: &mut Line) {
    let size = line.size;
    let n = line.gs.len();
    let mut i = 1;
    while i < n {
        let small = |g: &G| g.size <= 0.75 * size && !g.sup && !g.sub;
        if !small(&line.gs[i]) || small(&line.gs[i - 1]) {
            i += 1;
            continue;
        }
        let mut j = i;
        while j < n && small(&line.gs[j]) && (j == i || !line.gs[j].space_before) {
            j += 1;
        }
        let run = &line.gs[i..j];
        let prev = &line.gs[i - 1];
        let attached = !run[0].space_before && run[0].x - prev.right() < 0.15 * size;
        let marker = run.len() <= 3
            && (run.iter().all(|g| g.ch.is_ascii_digit())
                || (run.len() == 1
                    && matches!(run[0].ch, '*' | '\u{2020}' | '\u{2021}' | '\u{a7}')));
        if attached
            && marker
            && (prev.ch.is_alphanumeric()
                || matches!(
                    prev.ch,
                    '.' | ',' | ';' | ':' | '!' | '?' | '"' | '\u{201d}' | '\u{2019}' | ')'
                ))
        {
            for g in &mut line.gs[i..j] {
                g.sup = true;
            }
        }
        i = j.max(i + 1);
    }
}

/// Which way a character runs. Digits run left to right in every script.
#[derive(Clone, Copy, PartialEq)]
enum Dir {
    Ltr,
    Rtl,
    Neutral,
}

fn dir(c: char) -> Dir {
    if super::lang::is_rtl(c) && !c.is_numeric() {
        Dir::Rtl
    } else if c.is_alphanumeric() {
        Dir::Ltr
    } else {
        Dir::Neutral
    }
}

fn mirrored_bracket(c: char) -> char {
    match c {
        '(' => ')',
        ')' => '(',
        '[' => ']',
        ']' => '[',
        '{' => '}',
        '}' => '{',
        '<' => '>',
        '>' => '<',
        '\u{ab}' => '\u{bb}',
        '\u{bb}' => '\u{ab}',
        c => c,
    }
}

/// A PDF records where each letter is drawn, not the order it is read in.
/// Put a row into reading order: on a mirrored (right-to-left) page the
/// numbers and foreign words come out backwards and are turned round; on
/// any other page it is the quoted Hebrew or Arabic that is.
fn reorder(row: &mut Vec<G>, mirrored: bool) {
    let against = if mirrored { Dir::Ltr } else { Dir::Rtl };
    if !row.iter().any(|g| dir(g.ch) == against) && !mirrored {
        return;
    }
    row.sort_by(|a, b| a.x.total_cmp(&b.x));
    let n = row.len();
    let mut i = 0;
    while i < n {
        if dir(row[i].ch) != against {
            if mirrored {
                row[i].ch = mirrored_bracket(row[i].ch);
            }
            i += 1;
            continue;
        }
        // The run: letters against the grain, and whatever stands between
        // two of them.
        let mut end = i;
        for j in i + 1..n {
            match dir(row[j].ch) {
                d if d == against => end = j,
                Dir::Neutral => {}
                _ => break,
            }
        }
        if end > i {
            let (left, right) = (row[i].x, row[end].right());
            // Spaces sit between two neighbours and stay between them.
            let outer = row[i].space_before;
            let gaps: Vec<bool> = row[i + 1..=end].iter().map(|g| g.space_before).collect();
            for g in &mut row[i..=end] {
                g.x = left + right - g.x - g.w;
            }
            row[i..=end].reverse();
            row[i].space_before = outer;
            for (k, gap) in gaps.iter().rev().enumerate() {
                row[i + 1 + k].space_before = *gap;
            }
        }
        i = end + 1;
    }
}
