//! Tables: column widths from the grid (fixed, or scaled to the table width and the
//! available width), cells measured with the text engine, horizontal (`gridSpan`) and
//! vertical (`vMerge`) merges, row heights, row fragments for rows that break across pages,
//! and drawing with shading and borders.

use std::collections::BTreeMap;
use std::sync::Arc;

use super::cell_floats::{CellFloat, CellFloats};
use super::floats::Behind;
use super::measure::{measure_para, measure_wrapped, para_gap, FieldText, MPara};
use super::paint::{draw_border, draw_line, draw_para_decor, place, Pieces, Placed};
use super::props::{Border, CellFmt, Margins, RowFmt, RowHeight, TblFmt, VAlign, VMerge, Width};
use super::read::{Block, Table};
use super::stack::StackCtx;
use crate::display::{DisplayListBuilder, Rect};
use crate::text::{Align, FontLibrary, TextError};

/// One line of a cell's content, in content coordinates (y = 0 at the content top).
#[derive(Clone, Copy, Debug)]
pub(crate) struct CellLine {
    /// Paragraph of [`MCell::paras`] and its line; for a nested table, `line` is the row.
    pub para: usize,
    pub line: usize,
    /// Nested table of [`MCell::tables`] whose row this is.
    pub table: Option<usize>,
    pub top: f32,
    pub bottom: f32,
    /// The bottom, or the one of a floating object of the paragraph that starts here.
    pub reach: f32,
}

/// A measured cell.
#[derive(Clone, Debug)]
pub(crate) struct MCell {
    /// First grid column and number of grid columns.
    pub col: usize,
    pub span: usize,
    /// Left edge from the table's left edge, and width.
    pub x: f32,
    pub w: f32,
    pub fmt: CellFmt,
    pub margins: Margins,
    pub paras: Vec<MPara>,
    /// Nested tables, laid out at the cell's inner width.
    pub tables: Vec<MTable>,
    pub lines: Vec<CellLine>,
    /// Floating objects anchored in the cell.
    pub floats: Vec<CellFloat>,
    /// Content height, spacing of the first and last paragraph included.
    pub content_h: f32,
    /// The same without the floating objects.
    text_h: f32,
    /// Rows a vertical merge starting here covers (1 when not merged).
    pub rows: usize,
    /// Width of the border line above the row (and below it, for the last row): the row
    /// grows by it and the content starts below it.
    pub rule_top: f32,
    pub rule_bottom: f32,
}

impl MCell {
    /// Where the content continues from line `start`: its top in content coordinates.
    fn base(&self, start: usize) -> f32 {
        if start == 0 {
            0.0
        } else {
            self.lines
                .get(start)
                .map(|l| l.top)
                .unwrap_or(self.content_h)
        }
    }

    /// How far down lines `s..e` reach.
    fn reach(&self, s: usize, e: usize) -> f32 {
        let lines = self.lines[s..e].iter();
        lines.map(|l| l.reach).fold(f32::NEG_INFINITY, f32::max)
    }

    /// The height of the content from line `start` on. An object above that line takes no room any
    /// more: it is on the page before.
    fn rest(&self, start: usize) -> f32 {
        match start {
            0 => self.content_h,
            _ => self.text_h.max(self.reach(start, self.lines.len())) - self.base(start),
        }
    }

    fn pad(&self) -> f32 {
        self.margins.top + self.margins.bottom + self.rule_top + self.rule_bottom
    }

    fn continues(&self) -> bool {
        self.fmt.vmerge == VMerge::Continue
    }
}

/// A measured row.
#[derive(Clone, Debug)]
pub(crate) struct MRow {
    pub cells: Vec<MCell>,
    pub height: f32,
    pub fmt: RowFmt,
    /// Every paragraph of the row is "keep with next": the row stays on the page of the
    /// row after it (Word keeps such rows together, and the last one with what follows).
    pub keep_next: bool,
}

/// A measured table.
#[derive(Clone, Debug)]
pub(crate) struct MTable {
    /// Left edge from the column box's left edge.
    pub x: f32,
    pub cols: Vec<f32>,
    pub rows: Vec<MRow>,
    pub fmt: TblFmt,
    /// Rows at the top marked to repeat on each page.
    pub header_rows: usize,
}

/// A piece of a row placed on a page.
#[derive(Clone, Debug)]
pub(crate) struct RowFrag {
    pub row: usize,
    /// Top of the fragment on the page.
    pub y: f32,
    pub height: f32,
    /// Line range of each cell's content shown in this fragment.
    pub starts: Vec<usize>,
    pub ends: Vec<usize>,
}

/// Measures `t` for a column `avail` points wide.
pub(crate) fn measure_table(
    fonts: &FontLibrary,
    t: &Table,
    avail: f32,
    default_tab: f32,
    field: FieldText<'_>,
) -> Result<MTable, TextError> {
    let n_cols = t
        .rows
        .iter()
        .map(|r| {
            r.fmt.grid_before as usize
                + r.cells
                    .iter()
                    .map(|c| c.fmt.span.max(1) as usize)
                    .sum::<usize>()
        })
        .max()
        .unwrap_or(0)
        .max(t.grid.len())
        .clamp(1, 256);
    let mut cols: Vec<f32> = t.grid.clone();
    cols.resize(n_cols, 0.0);
    if cols.iter().any(|w| *w <= 0.1) {
        // Fill missing grid widths from the first row's cell widths, else share the rest.
        if let Some(first) = t.rows.first() {
            let mut g = first.fmt.grid_before as usize;
            for c in &first.cells {
                let span = c.fmt.span.max(1) as usize;
                let w = match c.fmt.width {
                    Width::Pt(w) => Some(w),
                    Width::Pct(p) => Some(p * avail),
                    Width::Auto => None,
                };
                if let Some(w) = w {
                    for c in cols.iter_mut().take((g + span).min(n_cols)).skip(g) {
                        if *c <= 0.1 {
                            *c = w / span as f32;
                        }
                    }
                }
                g += span;
            }
        }
        let known: f32 = cols.iter().filter(|w| **w > 0.1).sum();
        let missing = cols.iter().filter(|w| **w <= 0.1).count();
        if missing > 0 {
            let each = ((avail - known) / missing as f32).max(18.0);
            for w in cols.iter_mut().filter(|w| **w <= 0.1) {
                *w = each;
            }
        }
    }
    let sum: f32 = cols.iter().sum();
    let target = match t.fmt.width {
        Width::Pt(w) => Some(w),
        Width::Pct(p) => Some(p * avail),
        Width::Auto => None,
    };
    let mut scale = 1.0;
    if let Some(w) = target.filter(|w| *w > 1.0 && !t.fmt.fixed) {
        scale = w / sum;
    }
    if !t.fmt.fixed && sum * scale > avail + 1.0 {
        scale = avail / sum;
    }
    if (scale - 1.0).abs() > 0.0001 {
        for w in &mut cols {
            *w *= scale;
        }
    }
    let width: f32 = cols.iter().sum();
    let x = match t.fmt.align {
        Align::Center => (avail - width) / 2.0,
        Align::Right => avail - width,
        _ => t.fmt.indent,
    };
    let col_x: Vec<f32> = std::iter::once(0.0)
        .chain(cols.iter().scan(0.0, |acc, w| {
            *acc += w;
            Some(*acc)
        }))
        .collect();

    let mut rows = Vec::with_capacity(t.rows.len());
    // A layout that is given up keeps the rows, without their texts; it is dropped.
    let mut given_up = false;
    for (ri, r) in t.rows.iter().enumerate() {
        given_up = given_up || crate::preview::guard::expired_every(ri, 16);
        let mut g = r.fmt.grid_before as usize;
        let mut cells = Vec::with_capacity(r.cells.len());
        for c in &r.cells {
            let span = (c.fmt.span.max(1) as usize).min(n_cols.saturating_sub(g).max(1));
            let col = g.min(n_cols - 1);
            let end = (col + span).min(n_cols);
            let (cx, cw) = (col_x[col], col_x[end] - col_x[col]);
            let margins = c.fmt.margins.unwrap_or(t.fmt.margins);
            let inner = (cw - margins.left - margins.right).max(1.0);
            let mut paras: Vec<MPara> = Vec::new();
            let mut tables: Vec<MTable> = Vec::new();
            let mut lines: Vec<CellLine> = Vec::new();
            let mut floats = CellFloats::default();
            let mut y = 0.0f32;
            let mut prev: Option<(f32, Option<String>, bool)> = None;
            if c.fmt.vmerge != VMerge::Continue && !given_up {
                for b in &c.blocks {
                    match b {
                        Block::Para(p) => {
                            let segs = measure_para(fonts, p, inner, default_tab, field)?;
                            for (seg, mut m) in segs.into_iter().enumerate() {
                                let same = prev.as_ref().is_some_and(|(_, s, _)| *s == m.style);
                                let before = if m.fmt.contextual && same {
                                    0.0
                                } else {
                                    m.before
                                };
                                let after = match &prev {
                                    Some((a, _, ctx)) if !(*ctx && same) => *a,
                                    _ => 0.0,
                                };
                                y += para_gap(after, before);
                                let first = lines.len();
                                let bottom = floats.add(&m, y, first, inner, &margins);
                                if floats.reach(y) {
                                    let bands = |a: f32, b: f32| floats.band(inner, y, a, b);
                                    let bands: super::measure::Bands<'_> = &bands;
                                    m = measure_wrapped(
                                        fonts,
                                        p,
                                        seg,
                                        inner,
                                        default_tab,
                                        field,
                                        Some(bands),
                                    )?;
                                    m.beside = Some(Arc::new(floats.beside(inner, y)));
                                }
                                let pi = paras.len();
                                for (li, l) in m.lines.iter().enumerate() {
                                    lines.push(CellLine {
                                        para: pi,
                                        line: li,
                                        table: None,
                                        top: y + l.top,
                                        bottom: y + l.bottom,
                                        reach: y + l.bottom,
                                    });
                                }
                                if let Some(l) = lines.get_mut(first) {
                                    l.reach = l.reach.max(bottom);
                                }
                                y += m.height();
                                prev = Some((m.after, m.style.clone(), m.fmt.contextual));
                                paras.push(m);
                            }
                        }
                        Block::Table(nt) => {
                            // A nested table: laid out at the cell's width, one line per row.
                            y += prev.take().map(|p| p.0).unwrap_or(0.0);
                            let mt = measure_table(fonts, nt, inner, default_tab, field)?;
                            let ti = tables.len();
                            for (ri, row) in mt.rows.iter().enumerate() {
                                lines.push(CellLine {
                                    para: 0,
                                    line: ri,
                                    table: Some(ti),
                                    top: y,
                                    bottom: y + row.height,
                                    reach: y + row.height,
                                });
                                y += row.height;
                            }
                            tables.push(mt);
                        }
                    }
                }
            }
            let text_h = y + prev.map(|p| p.0).unwrap_or(0.0);
            let content_h = text_h.max(floats.bottom);
            cells.push(MCell {
                col,
                span,
                x: cx,
                w: cw,
                fmt: c.fmt.clone(),
                margins,
                paras,
                tables,
                lines,
                floats: floats.list,
                content_h,
                text_h,
                rows: 1,
                rule_top: 0.0,
                rule_bottom: 0.0,
            });
            g += span;
        }
        let mut paras = cells.iter().flat_map(|c| c.paras.iter()).peekable();
        let keep_next = paras.peek().is_some() && paras.all(|m| m.fmt.keep_next);
        rows.push(MRow {
            cells,
            height: 0.0,
            fmt: r.fmt.clone(),
            keep_next,
        });
    }
    // Vertical merges: how many rows each restart cell covers.
    for ri in 0..rows.len() {
        for ci in 0..rows[ri].cells.len() {
            if rows[ri].cells[ci].fmt.vmerge != VMerge::Restart {
                continue;
            }
            let col = rows[ri].cells[ci].col;
            let mut k = 1;
            while ri + k < rows.len()
                && rows[ri + k]
                    .cells
                    .iter()
                    .any(|c| c.col == col && c.continues())
            {
                k += 1;
            }
            rows[ri].cells[ci].rows = k;
        }
    }
    border_rules(&mut rows, &t.fmt.borders);
    for row in &mut rows {
        let mut h = row
            .cells
            .iter()
            .filter(|c| c.rows == 1 && !c.continues())
            .map(|c| c.pad() + c.content_h)
            .fold(0.0f32, f32::max);
        match row.fmt.height {
            RowHeight::AtLeast(v) => h = h.max(v),
            RowHeight::Exact(v) => h = v,
            RowHeight::Auto => {}
        }
        row.height = h.max(1.0);
    }
    for ri in 0..rows.len() {
        for ci in 0..rows[ri].cells.len() {
            let c = &rows[ri].cells[ci];
            if c.rows < 2 {
                continue;
            }
            let need = c.pad() + c.content_h;
            let last = ri + c.rows - 1;
            let have: f32 = rows[ri..=last].iter().map(|r| r.height).sum();
            if need > have && !matches!(rows[last].fmt.height, RowHeight::Exact(_)) {
                rows[last].height += need - have;
            }
        }
    }
    let header_rows = rows.iter().take_while(|r| r.fmt.header).count();
    Ok(MTable {
        x,
        cols,
        rows,
        fmt: t.fmt.clone(),
        header_rows,
    })
}

/// A cell side's border: the cell's own, else the table's outer or inside line.
fn side(
    own: Option<Border>,
    outer: Option<Border>,
    inside: Option<Border>,
    is_outer: bool,
) -> Option<Border> {
    own.or(if is_outer { outer } else { inside })
}

/// Sets each cell's [`MCell::rule_top`] (and `rule_bottom` in the last row): the widest
/// border line between the row and the one above it (the row's top borders or the bottom
/// borders of the row above), as Word adds it to the row height.
fn border_rules(rows: &mut [MRow], tb: &super::props::Borders) {
    let width = |b: Option<Border>| b.map_or(0.0, |b| b.width);
    let last = rows.len().saturating_sub(1);
    let bottoms: Vec<f32> = rows
        .iter()
        .enumerate()
        .map(|(ri, r)| {
            r.cells
                .iter()
                .map(|c| {
                    width(side(
                        c.fmt.borders.bottom,
                        tb.bottom,
                        tb.inside_h,
                        ri == last,
                    ))
                })
                .fold(0.0, f32::max)
        })
        .collect();
    for ri in 0..rows.len() {
        let tops = rows[ri]
            .cells
            .iter()
            .map(|c| width(side(c.fmt.borders.top, tb.top, tb.inside_h, ri == 0)))
            .fold(0.0, f32::max);
        let above = if ri == 0 { 0.0 } else { bottoms[ri - 1] };
        let rule = tops.max(above);
        let below = if ri == last { bottoms[ri] } else { 0.0 };
        for c in &mut rows[ri].cells {
            c.rule_top = rule;
            c.rule_bottom = below;
        }
    }
}

impl MTable {
    /// Height of the rows that must stay together from row `r`: `r` and the rows after it
    /// while they keep with the next row (the first row that does not keep ends the group).
    pub(crate) fn keep_need(&self, r: usize) -> f32 {
        let mut need = 0.0;
        for row in self.rows.iter().skip(r) {
            need += row.height;
            if !row.keep_next {
                break;
            }
        }
        need
    }

    /// Notes referenced by the lines `starts..ends` of row `r`'s cells (nested tables whole).
    pub(crate) fn notes_of(&self, r: usize, starts: &[usize], ends: &[usize]) -> Vec<usize> {
        let mut out = Vec::new();
        let Some(row) = self.rows.get(r) else {
            return out;
        };
        for (ci, c) in row.cells.iter().enumerate() {
            let s = starts.get(ci).copied().unwrap_or(0);
            let e = ends.get(ci).copied().unwrap_or(c.lines.len());
            for l in c.lines.iter().take(e).skip(s) {
                match l.table {
                    Some(ti) => {
                        let nt = &c.tables[ti];
                        if let Some(nr) = nt.rows.get(l.line) {
                            let ends: Vec<usize> = nr.cells.iter().map(|x| x.lines.len()).collect();
                            out.extend(nt.notes_of(l.line, &vec![0; ends.len()], &ends));
                        }
                    }
                    None => {
                        if let Some(lb) = c.paras.get(l.para).and_then(|m| m.lines.get(l.line)) {
                            out.extend(lb.notes.iter().copied());
                        }
                    }
                }
            }
        }
        out
    }

    /// The next fragment of row `r` from line cursors `starts`, in at most `avail` points.
    /// `None` when nothing fits (the caller moves to a new page); with `force`, at least one
    /// line of each unfinished cell (or the whole row) is taken.
    pub(crate) fn fragment(
        &self,
        r: usize,
        starts: &[usize],
        avail: f32,
        force: bool,
    ) -> Option<(f32, Vec<usize>, bool)> {
        let row = &self.rows[r];
        let fresh = starts.iter().all(|s| *s == 0);
        let all_ends: Vec<usize> = row.cells.iter().map(|c| c.lines.len()).collect();
        if fresh && row.height <= avail + 0.01 {
            return Some((row.height, all_ends, true));
        }
        let fixed = row.fmt.cant_split || matches!(row.fmt.height, RowHeight::Exact(_));
        if fresh && fixed {
            return force.then(|| (row.height, all_ends.clone(), true));
        }
        let mut ends = Vec::with_capacity(row.cells.len());
        let mut h = 0.0f32;
        let mut done = true;
        let mut progress = false;
        for (ci, c) in row.cells.iter().enumerate() {
            let s = starts.get(ci).copied().unwrap_or(0);
            if c.rows > 1 || c.continues() {
                ends.push(c.lines.len());
                continue;
            }
            let base = c.base(s);
            let mut e = s;
            while e < c.lines.len() && c.lines[e].reach - base + c.pad() <= avail + 0.01 {
                e += 1;
            }
            if e == s && s < c.lines.len() && force {
                e = s + 1;
            }
            if e > s {
                progress = true;
            }
            let used = if e == c.lines.len() {
                c.rest(s)
            } else {
                done = false;
                if e > s {
                    c.reach(s, e) - base
                } else {
                    0.0
                }
            };
            h = h.max(used + c.pad());
            ends.push(e);
        }
        if !progress && !done {
            return None;
        }
        if done && fresh {
            // The content fits but the row's minimum height does not: fill the page.
            h = row.height.min(avail.max(h));
        }
        Some((h, ends, done))
    }

    /// Draws the fragments placed on one page; `cursors` keeps where vertically merged
    /// cells' content continues across pages. Body paragraphs drawn are recorded in `placed`.
    /// Floating objects of the cells are drawn over (or behind) the whole table.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw(
        &self,
        b: &mut DisplayListBuilder,
        frags: &[RowFrag],
        left: f32,
        ctx: &StackCtx<'_>,
        cursors: &mut BTreeMap<(usize, usize), usize>,
        placed: &mut Pieces<Placed>,
        behind: &mut Behind,
    ) {
        let mut floats = Vec::new();
        self.draw_cells(b, frags, left, ctx, cursors, placed, &mut floats);
        for (f, rect, cell) in floats {
            f.draw(b, ctx, rect, cell, behind);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_cells<'t>(
        &'t self,
        b: &mut DisplayListBuilder,
        frags: &[RowFrag],
        left: f32,
        ctx: &StackCtx<'_>,
        cursors: &mut BTreeMap<(usize, usize), usize>,
        placed: &mut Pieces<Placed>,
        floats: &mut Vec<(&'t CellFloat, Rect, Rect)>,
    ) {
        let (images, page) = (ctx.images, ctx.page);
        struct CellBox {
            row: usize,
            cell: usize,
            last_row: usize,
            y0: f32,
            y1: f32,
            frag: usize,
            /// The fragment of the last row.
            last_frag: usize,
        }
        let mut boxes: Vec<CellBox> = Vec::new();
        for (fi, f) in frags.iter().enumerate() {
            for (ci, c) in self.rows[f.row].cells.iter().enumerate() {
                if c.continues() {
                    let open = boxes.iter_mut().rev().find(|bx| {
                        let bc = &self.rows[bx.row].cells[bx.cell];
                        bc.col == c.col && bx.last_row + 1 == f.row
                    });
                    if let Some(bx) = open {
                        bx.y1 = f.y + f.height;
                        bx.last_row = f.row;
                        bx.last_frag = fi;
                        continue;
                    }
                    // The merge started on an earlier page: continue its first cell here.
                    if let Some((rr, rc)) = self.merge_origin(f.row, c.col) {
                        boxes.push(CellBox {
                            row: rr,
                            cell: rc,
                            last_row: f.row,
                            y0: f.y,
                            y1: f.y + f.height,
                            frag: fi,
                            last_frag: fi,
                        });
                    }
                    continue;
                }
                boxes.push(CellBox {
                    row: f.row,
                    cell: ci,
                    last_row: f.row,
                    y0: f.y,
                    y1: f.y + f.height,
                    frag: fi,
                    last_frag: fi,
                });
            }
        }
        let last_row = self.rows.len().saturating_sub(1);
        let n_cols = self.cols.len();
        for bx in &boxes {
            let c = &self.rows[bx.row].cells[bx.cell];
            let rect = Rect::new(left + c.x, bx.y0, c.w, bx.y1 - bx.y0);
            if let Some(fill) = c.fmt.shading.or(self.fmt.shading) {
                b.fill_rect(rect, fill);
            }
            // Borders: the cell's own, else the table's outer or inside lines.
            let tb = &self.fmt.borders;
            let cb = &c.fmt.borders;
            let top = side(cb.top, tb.top, tb.inside_h, bx.row == 0);
            let bottom = side(cb.bottom, tb.bottom, tb.inside_h, bx.last_row == last_row);
            let left_b = side(cb.left, tb.left, tb.inside_v, c.col == 0);
            let right_b = side(cb.right, tb.right, tb.inside_v, c.col + c.span >= n_cols);
            // The cell inside its border lines (lines are centred on the edges).
            let half = |b: &Option<Border>| b.map_or(0.0, |b| b.width / 2.0);
            let inner = Rect::new(
                rect.x + half(&left_b),
                rect.y + half(&top),
                (rect.w - half(&left_b) - half(&right_b)).max(0.0),
                (rect.h - half(&top) - half(&bottom)).max(0.0),
            );
            // Content.
            let merged = c.rows > 1;
            let (s, e) = if merged {
                let s = cursors.get(&(bx.row, bx.cell)).copied().unwrap_or(0);
                let base = c.base(s);
                let mut e = s;
                while e < c.lines.len() && c.lines[e].reach - base + c.pad() <= rect.h + 0.01 {
                    e += 1;
                }
                // Nothing of the cell follows: what does not fit reaches out of it, but is there.
                let last = &frags[bx.last_frag];
                let mut cells = self.rows[last.row].cells.iter().zip(&last.ends);
                if bx.last_row == bx.row + c.rows - 1 && cells.all(|(x, e)| *e == x.lines.len()) {
                    e = c.lines.len();
                }
                cursors.insert((bx.row, bx.cell), e);
                (s, e)
            } else {
                let f = &frags[bx.frag];
                (
                    f.starts.get(bx.cell).copied().unwrap_or(0),
                    f.ends.get(bx.cell).copied().unwrap_or(0),
                )
            };
            let base = c.base(s);
            let shown_h = if e == c.lines.len() {
                c.rest(s)
            } else {
                match e {
                    0 => 0.0,
                    _ => c.reach(s.min(e - 1), e) - base,
                }
            };
            let free = (rect.h - c.pad() - shown_h).max(0.0);
            let shift = if s == 0 && e == c.lines.len() {
                match c.fmt.valign {
                    VAlign::Top => 0.0,
                    VAlign::Center => free / 2.0,
                    VAlign::Bottom => free,
                }
            } else {
                0.0
            };
            let cx = rect.x + c.margins.left;
            let cy = rect.y + c.margins.top + c.rule_top + shift - base;
            if matches!(self.rows[bx.row].fmt.height, RowHeight::Exact(_)) {
                b.push_clip_rect(rect);
            }
            let width = (c.w - c.margins.left - c.margins.right).max(1.0);
            for f in &c.floats {
                let line = f.line.min(c.lines.len().saturating_sub(1));
                if s <= line && line < e {
                    floats.push((f, f.at(rect, (cx, cy), width, ctx.section, s > 0), inner));
                }
            }
            let mut k = s;
            while k < e {
                let key = (c.lines[k].para, c.lines[k].table);
                let mut j = k;
                while j < e && (c.lines[j].para, c.lines[j].table) == key {
                    j += 1;
                }
                if let Some(ti) = key.1 {
                    // Rows of a nested table, drawn by the nested table itself.
                    let nt = &c.tables[ti];
                    let frags: Vec<RowFrag> = (k..j)
                        .map(|l| {
                            let row = &nt.rows[c.lines[l].line];
                            RowFrag {
                                row: c.lines[l].line,
                                y: cy + c.lines[l].top,
                                height: row.height,
                                starts: vec![0; row.cells.len()],
                                ends: row.cells.iter().map(|x| x.lines.len()).collect(),
                            }
                        })
                        .collect();
                    let mut inner = BTreeMap::new();
                    nt.draw_cells(b, &frags, cx + nt.x, ctx, &mut inner, placed, floats);
                    k = j;
                    continue;
                }
                let m = &c.paras[key.0];
                let top = cy + c.lines[k].top;
                let bottom = cy + c.lines[j - 1].bottom;
                draw_para_decor(
                    b,
                    m,
                    cx,
                    top,
                    bottom,
                    c.lines[k].line == 0,
                    c.lines[j - 1].line + 1 == m.lines.len(),
                );
                place(
                    placed,
                    page,
                    m,
                    c.lines[k].line,
                    c.lines[j - 1].line + 1,
                    cx,
                    top,
                    bottom,
                    top,
                    Some(inner),
                );
                for l in &c.lines[k..j] {
                    draw_line(b, m, l.line, cx, cy + l.top, images);
                }
                k = j;
            }
            if matches!(self.rows[bx.row].fmt.height, RowHeight::Exact(_)) {
                b.pop();
            }
            let (x0, y0, x1, y1) = (rect.x, rect.y, rect.right(), rect.bottom());
            if let Some(br) = &top {
                draw_border(b, x0, y0, x1, y0, br);
            }
            if let Some(br) = &bottom {
                draw_border(b, x0, y1, x1, y1, br);
            }
            if let Some(br) = &left_b {
                draw_border(b, x0, y0, x0, y1, br);
            }
            if let Some(br) = &right_b {
                draw_border(b, x1, y0, x1, y1, br);
            }
        }
    }

    /// The restart cell of the vertical merge covering grid column `col` at row `r`.
    fn merge_origin(&self, r: usize, col: usize) -> Option<(usize, usize)> {
        (0..r).rev().find_map(|rr| {
            let ci = self.rows[rr].cells.iter().position(|c| c.col == col)?;
            let c = &self.rows[rr].cells[ci];
            (c.fmt.vmerge == VMerge::Restart && rr + c.rows > r).then_some((rr, ci))
        })
    }
}
