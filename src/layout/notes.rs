//! Footnotes: small text at the foot of a column that starts with a marker
//! which also appears, raised, in the text above it.

use super::Unit;
use super::geometry::{G, Line};

/// A footnote taken out of the page flow.
pub struct Found {
    /// Number used for ids, counted from 1 over the whole document.
    pub num: u32,
    /// The marker as printed.
    pub label: String,
    /// The note's lines, marker removed.
    pub lines: Vec<Line>,
}

const SYMBOLS: &[char] = &['*', '\u{2020}', '\u{2021}', '\u{a7}', '\u{b6}'];

fn is_symbol(c: char) -> bool {
    SYMBOLS.contains(&c)
}

fn gap(prev: &G, g: &G) -> bool {
    g.space_before || g.x - prev.right() > 0.2 * prev.size.max(g.size)
}

/// Marker at the start of a note: its text and how many glyphs it takes
/// (including a following `.` or `)`).
pub fn label_of(line: &Line) -> Option<(String, usize)> {
    let gs = &line.gs;
    let first = gs.first()?;
    let raised = |g: &G| g.sup || g.size <= 0.8 * line.size;
    let mut n = 0;
    if raised(first) {
        while n < gs.len() && n < 4 && raised(&gs[n]) && (n == 0 || !gap(&gs[n - 1], &gs[n])) {
            n += 1;
        }
    } else if first.ch.is_ascii_digit() {
        while n < gs.len()
            && n < 4
            && gs[n].ch.is_ascii_digit()
            && (n == 0 || !gap(&gs[n - 1], &gs[n]))
        {
            n += 1;
        }
    } else if is_symbol(first.ch) {
        while n < gs.len() && n < 3 && gs[n].ch == first.ch && (n == 0 || !gap(&gs[n - 1], &gs[n]))
        {
            n += 1;
        }
    }
    if n == 0 || n > 3 || n >= gs.len() {
        return None;
    }
    let label: String = gs[..n].iter().map(|g| g.ch).collect();
    let digits = label.chars().all(|c| c.is_ascii_digit());
    let symbols = label.chars().all(is_symbol);
    if !digits && !symbols {
        return None;
    }
    let mut take = n;
    let next = &gs[n];
    if matches!(next.ch, '.' | ')') && !gap(&gs[n - 1], next) {
        // "1." or "1)" must be followed by a space.
        match gs.get(n + 1) {
            Some(after) if gap(next, after) => take = n + 1,
            _ => return None,
        }
    } else if digits && !raised(first) && !gap(&gs[n - 1], next) {
        // "12th", "3D": an ordinary word that starts with digits.
        return None;
    }
    Some((label, take))
}

/// Markers in one line of running text: glyph range and text of each.
/// `early`: before raised glyphs have been told apart, when any small
/// glyph may be one.
fn line_refs(line: &Line, early: bool, mut found: impl FnMut(usize, usize, String)) {
    let gs = &line.gs;
    let up = |g: &G| g.sup || (early && g.size <= 0.75 * line.size);
    let text = |a: usize, b: usize| gs[a..b].iter().map(|g| g.ch).collect::<String>();
    let mut i = 1;
    while i < gs.len() {
        let g = &gs[i];
        let prev = &gs[i - 1];
        if up(g) {
            // A raised run; commas separate several markers.
            let mut j = i;
            while j < gs.len() && up(&gs[j]) && (j == i || !gap(&gs[j - 1], &gs[j])) {
                j += 1;
            }
            let mut from = i;
            for k in i..=j {
                if k == j || gs[k].ch == ',' {
                    if k > from {
                        found(from, k, text(from, k));
                    }
                    from = k + 1;
                }
            }
            i = j;
        } else if is_symbol(g.ch) && !gap(prev, g) && !is_symbol(prev.ch) {
            // Asterisks and daggers sit high without being raised.
            let mut j = i;
            while j < gs.len() && gs[j].ch == g.ch && (j == i || !gap(&gs[j - 1], &gs[j])) {
                j += 1;
            }
            if j == gs.len() || gap(&gs[j - 1], &gs[j]) || !gs[j].ch.is_alphanumeric() {
                found(i, j, text(i, j));
            }
            i = j;
        } else {
            i += 1;
        }
    }
}

/// Whether any of the freshly built `rows` carries a marker that reads
/// `label`.
pub fn has_marker(rows: &[Line], label: &str) -> bool {
    let mut hit = false;
    for r in rows {
        line_refs(r, true, |_, _, l| hit |= l == label);
    }
    hit
}

/// Place of a marker in the running text.
struct Ref {
    page: usize,
    unit: usize,
    line: usize,
    from: usize,
    to: usize,
    label: String,
    used: bool,
}

/// A possible note: a marker and the lines after it, up to the next marker.
struct Cand {
    page: usize,
    label: String,
    /// Glyphs the marker takes at the start of the first line.
    take: usize,
    /// (unit, first line, one past the last line)
    parts: Vec<(usize, usize, usize)>,
    /// Starts in the middle of a paragraph.
    inner: bool,
}

fn follows(prev: &str, label: &str) -> bool {
    match (prev.parse::<u32>(), label.parse::<u32>()) {
        (Ok(a), Ok(b)) => b == a + 1,
        (Err(_), Err(_)) => prev != label,
        _ => false,
    }
}

/// Take footnotes out of `units` and mark the glyphs that refer to them.
/// `regions` are the unit ranges of the page regions, in order, with their
/// page number.
pub fn extract(units: &mut Vec<Unit>, regions: &[(usize, usize, usize)], body: f32) -> Vec<Found> {
    let small = |u: &Unit| match u {
        Unit::Para(p) => p.size() <= 0.93 * body && !p.all(|g| g.mono),
        _ => false,
    };

    // Small print at the foot of each region, from its first marker on.
    let mut feet: Vec<(usize, usize, usize)> = Vec::new();
    let mut in_foot = vec![false; units.len()];
    for &(start, end, page) in regions {
        let mut k = end;
        while k > start && small(&units[k - 1]) {
            k -= 1;
        }
        while k < end {
            match &units[k] {
                Unit::Para(p) if label_of(&p.lines[0].line).is_some() => break,
                _ => k += 1,
            }
        }
        if k < end {
            feet.push((k, end, page));
            in_foot[k..end].iter_mut().for_each(|f| *f = true);
        }
    }
    if feet.is_empty() {
        return Vec::new();
    }

    // Markers in the running text.
    let mut refs: Vec<Ref> = Vec::new();
    for &(start, end, page) in regions {
        for u in start..end {
            let Unit::Para(p) = &units[u] else { continue };
            if in_foot[u] {
                continue;
            }
            for (li, l) in p.lines.iter().enumerate() {
                line_refs(&l.line, false, |from, to, label| {
                    refs.push(Ref {
                        page,
                        unit: u,
                        line: li,
                        from,
                        to,
                        label,
                        used: false,
                    })
                });
            }
        }
    }

    let mut cands: Vec<Cand> = Vec::new();
    for &(start, end, page) in &feet {
        let first = cands.len();
        for u in start..end {
            let Unit::Para(p) = &units[u] else { continue };
            let mut from = 0;
            for li in 0..p.lines.len() {
                let Some((label, take)) = label_of(&p.lines[li].line) else {
                    continue;
                };
                // A marker further down only starts a new note when it
                // continues the sequence and the text refers to it.
                if li > 0 {
                    let prev = match cands.len() > first {
                        true => cands.last().unwrap().label.as_str(),
                        false => "",
                    };
                    let known = refs.iter().any(|r| r.page == page && r.label == label);
                    if !known || !follows(prev, &label) {
                        continue;
                    }
                    cands.last_mut().unwrap().parts.push((u, from, li));
                } else if cands.len() > first && from < li {
                    cands.last_mut().unwrap().parts.push((u, from, li));
                }
                from = li;
                cands.push(Cand {
                    page,
                    label,
                    take,
                    parts: Vec::new(),
                    inner: li > 0,
                });
            }
            if cands.len() > first {
                cands
                    .last_mut()
                    .unwrap()
                    .parts
                    .push((u, from, p.lines.len()));
            }
        }
    }

    // A note counts when the text of its page refers to it.
    let mut found: Vec<Found> = Vec::new();
    // For every line of a unit taken out: note index and glyphs to drop.
    let mut taken: Vec<Vec<Option<(usize, usize)>>> = units
        .iter()
        .map(|u| match u {
            Unit::Para(p) => vec![None; p.lines.len()],
            _ => Vec::new(),
        })
        .collect();
    let mut prev_accepted = false;
    for c in &cands {
        if c.inner && !prev_accepted {
            continue;
        }
        let hit = refs
            .iter_mut()
            .find(|r| !r.used && r.page == c.page && r.label == c.label);
        let (note, take) = match hit {
            Some(r) => {
                r.used = true;
                let num = found.len() as u32 + 1;
                if let Unit::Para(p) = &mut units[r.unit] {
                    for g in &mut p.lines[r.line].line.gs[r.from..r.to] {
                        g.note = num;
                        g.sup = true;
                        g.sub = false;
                    }
                }
                found.push(Found {
                    num,
                    label: c.label.clone(),
                    lines: Vec::new(),
                });
                (found.len() - 1, c.take)
            }
            // Part of the note before it after all.
            None if c.inner => (found.len() - 1, 0),
            None => {
                prev_accepted = false;
                continue;
            }
        };
        prev_accepted = true;
        for (n, &(u, a, b)) in c.parts.iter().enumerate() {
            for li in a..b {
                taken[u][li] = Some((note, if n == 0 && li == a { take } else { 0 }));
            }
        }
    }
    if found.is_empty() {
        return found;
    }

    // Lift the notes out, keeping the region flags of what remains.
    let gone = |u: usize| taken[u].first().is_some_and(|t| t.is_some());
    for &(start, end, _) in regions {
        if let Some(u) = (start..end).rev().find(|&u| !gone(u)) {
            if let Unit::Para(p) = &mut units[u] {
                p.last_in_region = true;
            }
        }
    }
    let old = std::mem::take(units);
    for (u, unit) in old.into_iter().enumerate() {
        match unit {
            Unit::Para(p) if gone(u) => {
                for (li, pl) in p.lines.into_iter().enumerate() {
                    let Some((note, take)) = taken[u][li] else {
                        continue;
                    };
                    let mut line = pl.line;
                    if take > 0 {
                        line.gs.drain(..take.min(line.gs.len()));
                        if let Some(g) = line.gs.first_mut() {
                            g.space_before = false;
                        }
                    }
                    if !line.gs.is_empty() {
                        found[note].lines.push(line);
                    }
                }
            }
            unit => units.push(unit),
        }
    }
    found
}
