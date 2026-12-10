//! Table detection. Runs on a page's text rows before column analysis, takes
//! the text of every table it finds out of the rows and returns the tables.
//!
//! Two kinds are recognised:
//! * ruled grids: drawn lines that form at least two cells side by side;
//! * aligned text: at least three rows whose cells line up in columns, with
//!   three or more columns, or two when lines are drawn above and below.

use super::geometry::{AtomKind, G, Line, atoms_of};
use super::text::line_inlines;
use crate::ir::Inline;
use crate::pdf::Rule;

pub struct Found {
    pub x0: f32,
    pub x1: f32,
    pub top: f32,
    pub bottom: f32,
    pub header: bool,
    /// Rows of cells; every row has the same length.
    pub cells: Vec<Vec<Vec<Inline>>>,
}

/// Lines of glyphs that belong to one cell, top to bottom.
type CellLines = Vec<Vec<G>>;

fn cell_inlines(lines: &CellLines) -> Vec<Inline> {
    let mut out: Vec<Inline> = Vec::new();
    for gs in lines {
        let mut gs = gs.clone();
        gs.sort_by(|a, b| a.x.total_cmp(&b.x));
        if let Some(first) = gs.first_mut() {
            first.space_before = false;
        }
        let mut part = line_inlines(&Line::new(gs));
        if let (Some(last), Some(first)) = (out.last_mut(), part.first_mut()) {
            if last.text.ends_with('-') && last.text.len() > 1 {
                // Keep the hyphen: inside a cell it is more often a real one.
            } else if !last.text.ends_with(' ') {
                if last.same_style(first) {
                    first.text.insert(0, ' ');
                } else {
                    last.text.push(' ');
                }
            }
        }
        for i in part {
            match out.last_mut() {
                Some(last) if last.same_style(&i) => last.text.push_str(&i.text),
                _ => out.push(i),
            }
        }
    }
    if let Some(last) = out.last_mut() {
        let trimmed = last.text.trim_end().len();
        last.text.truncate(trimmed);
    }
    out
}

fn all_bold(row: &[CellLines]) -> bool {
    let mut any = false;
    for g in row.iter().flatten().flatten() {
        if !g.bold {
            return false;
        }
        any = true;
    }
    any
}

/// Turn a grid of cell lines into a table, dropping empty rows and columns.
fn finish(
    grid: Vec<Vec<CellLines>>,
    rule_under_first: bool,
    bbox: (f32, f32, f32, f32),
) -> Option<Found> {
    let grid: Vec<Vec<CellLines>> = grid
        .into_iter()
        .filter(|r| r.iter().any(|c| !c.is_empty()))
        .collect();
    let ncols = grid.first()?.len();
    let keep: Vec<usize> = (0..ncols)
        .filter(|&c| grid.iter().any(|r| !r[c].is_empty()))
        .collect();
    if keep.len() < 2 || grid.len() * keep.len() < 2 {
        return None;
    }
    let filled = grid.iter().flatten().filter(|c| !c.is_empty()).count();
    if filled < 2 {
        return None;
    }
    let header = grid.len() > 1
        && ((all_bold(&grid[0]) && !grid[1..].iter().all(|r| all_bold(r))) || rule_under_first);
    let cells = grid
        .iter()
        .map(|r| keep.iter().map(|&c| cell_inlines(&r[c])).collect())
        .collect();
    Some(Found {
        x0: bbox.0,
        top: bbox.1,
        x1: bbox.2,
        bottom: bbox.3,
        header,
        cells,
    })
}

/// Sorted values with near-duplicates merged.
fn cluster(mut v: Vec<f32>, tol: f32) -> Vec<f32> {
    v.sort_by(|a, b| a.total_cmp(b));
    let mut out: Vec<f32> = Vec::new();
    for x in v {
        match out.last() {
            Some(l) if x - l <= tol => {}
            _ => out.push(x),
        }
    }
    out
}

fn is_h(r: &Rule) -> bool {
    r.x1 - r.x0 >= r.y1 - r.y0
}

// ---------------------------------------------------------------------------
// Ruled grids
// ---------------------------------------------------------------------------

fn grids(rows: &mut Vec<Line>, rules: &[Rule], used: &mut [bool]) -> Vec<Found> {
    let n = rules.len();
    if n < 3 || n > 4000 {
        return vec![];
    }
    // Connected groups of lines that touch.
    let mut parent: Vec<usize> = (0..n).collect();
    fn find(p: &mut [usize], mut i: usize) -> usize {
        while p[i] != i {
            p[i] = p[p[i]];
            i = p[i];
        }
        i
    }
    const T: f32 = 2.0;
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|&a, &b| rules[a].x0.total_cmp(&rules[b].x0));
    for (k, &a) in order.iter().enumerate() {
        for &b in &order[k + 1..] {
            if rules[b].x0 > rules[a].x1 + T {
                break;
            }
            if rules[a].y0 <= rules[b].y1 + T && rules[b].y0 <= rules[a].y1 + T {
                let (ra, rb) = (find(&mut parent, a), find(&mut parent, b));
                parent[ra] = rb;
            }
        }
    }
    let mut groups: std::collections::BTreeMap<usize, Vec<usize>> = Default::default();
    for i in 0..n {
        let r = find(&mut parent, i);
        groups.entry(r).or_default().push(i);
    }

    let mut out = Vec::new();
    for members in groups.into_values() {
        let hs: Vec<&Rule> = members
            .iter()
            .map(|&i| &rules[i])
            .filter(|r| is_h(r))
            .collect();
        let vs: Vec<&Rule> = members
            .iter()
            .map(|&i| &rules[i])
            .filter(|r| !is_h(r))
            .collect();
        if vs.is_empty() || hs.is_empty() {
            continue;
        }
        let x0 = members
            .iter()
            .map(|&i| rules[i].x0)
            .fold(f32::MAX, f32::min);
        let x1 = members
            .iter()
            .map(|&i| rules[i].x1)
            .fold(f32::MIN, f32::max);
        let y0 = members
            .iter()
            .map(|&i| rules[i].y0)
            .fold(f32::MAX, f32::min);
        let y1 = members
            .iter()
            .map(|&i| rules[i].y1)
            .fold(f32::MIN, f32::max);
        let mut xs: Vec<f32> = vs.iter().map(|r| (r.x0 + r.x1) / 2.0).collect();
        xs.extend([x0, x1]);
        let mut ys: Vec<f32> = hs.iter().map(|r| (r.y0 + r.y1) / 2.0).collect();
        ys.extend([y0, y1]);
        let (xs, ys) = (cluster(xs, 4.0), cluster(ys, 4.0));
        let (nc, nr) = (xs.len() - 1, ys.len() - 1);
        if nc < 2 || nr < 1 || nc > 40 || nr > 400 {
            continue;
        }
        let mut grid: Vec<Vec<CellLines>> = vec![vec![Vec::new(); nc]; nr];
        let slot = |v: &[f32], x: f32| v.windows(2).position(|w| x >= w[0] && x < w[1]);
        let mut taken: Vec<(usize, Vec<G>)> = Vec::new();
        for (ri, row) in rows.iter().enumerate() {
            let mut in_cells: Vec<Option<usize>> = vec![None; nc * nr];
            let mut mine = Vec::new();
            for g in &row.gs {
                let (cx, cy) = (g.x + g.w / 2.0, g.base - 0.3 * g.size);
                if let (Some(c), Some(r)) = (slot(&xs, cx), slot(&ys, cy)) {
                    let k = r * nc + c;
                    let line = *in_cells[k].get_or_insert_with(|| {
                        grid[r][c].push(Vec::new());
                        grid[r][c].len() - 1
                    });
                    grid[r][c][line].push(g.clone());
                    mine.push(g.clone());
                }
            }
            if !mine.is_empty() {
                taken.push((ri, mine));
            }
        }
        let Some(found) = finish(grid, false, (x0, y0, x1, y1)) else {
            continue;
        };
        // Take the table's glyphs out of the page rows.
        for (ri, mine) in taken.into_iter().rev() {
            let rest: Vec<G> = rows[ri]
                .gs
                .iter()
                .filter(|g| {
                    !mine
                        .iter()
                        .any(|m| m.x == g.x && m.base == g.base && m.ch == g.ch)
                })
                .cloned()
                .collect();
            if rest.is_empty() {
                rows.remove(ri);
            } else {
                rows[ri] = Line::new(rest);
            }
        }
        for &i in &members {
            used[i] = true;
        }
        out.push(found);
    }
    out
}

// ---------------------------------------------------------------------------
// Aligned text
// ---------------------------------------------------------------------------

struct RowAtoms {
    /// (x0, x1, glyphs) of each fragment, left to right.
    atoms: Vec<(f32, f32, Vec<G>)>,
    base: f32,
    top: f32,
    bottom: f32,
    size: f32,
    mono: bool,
}

/// Column intervals for rows `i..=j`, from the fragments of rows that have
/// more than one.
fn columns(rows: &[RowAtoms], body: f32) -> Vec<(f32, f32)> {
    let mut spans: Vec<(f32, f32)> = rows
        .iter()
        .filter(|r| r.atoms.len() >= 2)
        .flat_map(|r| r.atoms.iter().map(|a| (a.0, a.1)))
        .collect();
    spans.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut cols: Vec<(f32, f32)> = Vec::new();
    for (a, b) in spans {
        match cols.last_mut() {
            Some(c) if a - c.1 < 0.5 * body => c.1 = c.1.max(b),
            _ => cols.push((a, b)),
        }
    }
    cols
}

fn column_of(cols: &[(f32, f32)], x0: f32, x1: f32) -> Option<usize> {
    let mut hit = None;
    for (n, c) in cols.iter().enumerate() {
        if x1 > c.0 && x0 < c.1 {
            if hit.is_some() {
                return None; // lies across two columns
            }
            hit = Some(n);
        }
    }
    hit
}

fn aligned(rows: &mut Vec<Line>, rules: &[Rule], used: &[bool], body: f32) -> Vec<Found> {
    let hrules: Vec<&Rule> = rules
        .iter()
        .zip(used)
        .filter(|(r, u)| !**u && is_h(r))
        .map(|(r, _)| r)
        .collect();
    let info: Vec<RowAtoms> = rows
        .iter()
        .map(|row| {
            let atoms: Vec<(f32, f32, Vec<G>)> = atoms_of(row.clone())
                .into_iter()
                .filter_map(|a| match a.kind {
                    AtomKind::Text(gs) => Some((a.x0, a.x1, gs)),
                    _ => None,
                })
                .collect();
            RowAtoms {
                atoms,
                base: row.base,
                top: row.top(),
                bottom: row.bottom(),
                size: row.size,
                mono: row.all(|g| g.mono),
            }
        })
        .collect();

    let candidate = |r: &RowAtoms| r.atoms.len() >= 2 && !r.mono;
    let mut out: Vec<Found> = Vec::new();
    let mut remove: Vec<usize> = Vec::new();
    let mut i = 0;
    while i < info.len() {
        if !candidate(&info[i]) {
            i += 1;
            continue;
        }
        // Longest run of rows at an even distance from each other.
        let mut j = i;
        while j + 1 < info.len() {
            let (a, b) = (&info[j], &info[j + 1]);
            if b.base - a.base > 3.0 * a.size.max(b.size) || b.mono || b.atoms.is_empty() {
                break;
            }
            j += 1;
        }
        // Cut the run before a row that lies across the columns.
        let mut cols;
        loop {
            while j > i && !candidate(&info[j]) {
                j -= 1;
            }
            cols = columns(&info[i..=j], body);
            let crossing = (i..=j).find(|&k| {
                info[k]
                    .atoms
                    .iter()
                    .any(|a| column_of(&cols, a.0, a.1).is_none())
            });
            match crossing {
                Some(k) if k > i => j = k - 1,
                // The first row itself does not fit the columns: rows far
                // below (a numbered list, say) may have blurred them. Try
                // again with a shorter run.
                Some(_) if j > i => j -= 1,
                // Everything has run into a single column: the same.
                None if cols.len() < 2 && j > i => j -= 1,
                _ => break,
            }
        }
        let run = &info[i..=j];
        let n_cand = run.iter().filter(|r| candidate(r)).count();
        let (left, right) = (
            cols.first().map_or(0.0, |c| c.0),
            cols.last().map_or(0.0, |c| c.1),
        );
        let (top, bottom) = (run[0].top, run[run.len() - 1].bottom);
        let em = run[0].size.max(body);
        let spans = |r: &&&Rule| {
            r.x1 - r.x0 >= 0.8 * (right - left) && r.x0 < left + 2.0 * em && r.x1 > right - 2.0 * em
        };
        let above = hrules
            .iter()
            .filter(spans)
            .any(|r| r.y1 <= top + 0.3 * em && r.y0 >= top - 1.6 * em);
        let below = hrules
            .iter()
            .filter(spans)
            .any(|r| r.y0 >= bottom - 0.3 * em && r.y1 <= bottom + 1.6 * em);
        let ruled = above && below;
        let inner: Vec<f32> = cluster(
            hrules
                .iter()
                .filter(spans)
                .map(|r| (r.y0 + r.y1) / 2.0)
                .filter(|y| *y > run[0].base && *y < run[run.len() - 1].top)
                .collect(),
            2.0,
        );

        // Cells of each row by column.
        let mut grid: Vec<Vec<CellLines>> = Vec::new();
        let mut bases: Vec<f32> = Vec::new();
        for r in run {
            let mut cells: Vec<CellLines> = vec![Vec::new(); cols.len()];
            for a in &r.atoms {
                if let Some(c) = column_of(&cols, a.0, a.1) {
                    if cells[c].is_empty() {
                        cells[c].push(Vec::new());
                    }
                    cells[c][0].extend(a.2.iter().cloned());
                }
            }
            grid.push(cells);
            bases.push(r.base);
        }

        // Is this prose set in columns rather than a table?
        let mut prose_cols = 0;
        let mut aligned_cols = 0;
        for (c, col) in cols.iter().enumerate() {
            let cells: Vec<(f32, f32)> = run
                .iter()
                .flat_map(|r| {
                    r.atoms
                        .iter()
                        .filter(|a| column_of(&cols, a.0, a.1) == Some(c))
                })
                .map(|a| (a.0, a.1))
                .collect();
            let wide = (0.6 * (col.1 - col.0)).max(8.0 * body);
            let long = cells.iter().filter(|a| a.1 - a.0 >= wide).count();
            if long * 5 >= cells.len() * 3 {
                prose_cols += 1;
            }
            let tol = 0.5 * body;
            let share = |f: &dyn Fn(&(f32, f32)) -> f32| {
                cells
                    .iter()
                    .map(|a| cells.iter().filter(|b| (f(a) - f(b)).abs() <= tol).count())
                    .max()
                    .unwrap_or(0)
            };
            let best = share(&|a| a.0)
                .max(share(&|a| a.1))
                .max(share(&|a| (a.0 + a.1) / 2.0));
            if cells.len() >= 2 && best * 5 >= cells.len() * 3 {
                aligned_cols += 1;
            }
        }
        let n = cols.len();
        let enough = if ruled {
            n >= 2 && n_cand >= 2
        } else {
            n >= 3 && n_cand >= 3
        };
        let prose = prose_cols == n || (!ruled && prose_cols * 2 > n);
        if !enough || prose || aligned_cols < n {
            // Without enough columns a shorter run starting lower may still work.
            i = if enough { j + 1 } else { i + 1 };
            continue;
        }

        // Rows: drawn lines between them decide; otherwise a row with
        // an empty cell that sits closer than usual continues the row above.
        let mut gaps: Vec<f32> = bases.windows(2).map(|w| w[1] - w[0]).collect();
        gaps.sort_by(|a, b| a.total_cmp(b));
        let usual = gaps.get(gaps.len() / 2).copied().unwrap_or(0.0);
        let mut merged: Vec<Vec<CellLines>> = Vec::new();
        let mut last_base = f32::MIN;
        for (cells, base) in grid.into_iter().zip(bases.iter().copied()) {
            let continues = if inner.len() >= 2 {
                !merged.is_empty() && !inner.iter().any(|y| *y > last_base && *y < base)
            } else {
                !merged.is_empty()
                    && cells.iter().any(|c| c.is_empty())
                    && base - last_base < 0.85 * usual
            };
            if continues {
                let prev = merged.last_mut().unwrap();
                for (p, c) in prev.iter_mut().zip(cells) {
                    p.extend(c);
                }
            } else {
                merged.push(cells);
            }
            last_base = base;
        }
        let rule_under_first = inner.len() == 1 && merged.len() > 1 && inner[0] < run[1].base;
        let pad = if ruled { 1.6 * em } else { 0.0 };
        if let Some(found) = finish(
            merged,
            rule_under_first,
            (left, top - pad, right, bottom + pad),
        ) {
            out.push(found);
            remove.extend(i..=j);
        }
        i = j + 1;
    }
    for k in remove.into_iter().rev() {
        rows.remove(k);
    }
    out
}

/// Find the tables on a page and take their text out of `rows`.
pub fn detect(rows: &mut Vec<Line>, rules: &[Rule], body: f32) -> Vec<Found> {
    rows.sort_by(|a, b| a.base.total_cmp(&b.base));
    let mut used = vec![false; rules.len()];
    let mut out = grids(rows, rules, &mut used);
    out.extend(aligned(rows, rules, &used, body));
    out
}
