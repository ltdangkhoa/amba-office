//! Painting one page: its blocks of cells (fills, gridlines, text, borders), charts,
//! headings, header and footer.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use crate::color::Rgba;
use crate::display::{
    Affine, DisplayList, DisplayListBuilder, Item, LinkTarget, Path, Rect, Stroke,
};
use crate::text::{
    layout_paragraph_with, Align, Faces, FontLibrary, LaidParagraph, Paragraph, ParagraphProps,
    RunStyle,
};
use crate::xlsx::style_table::{BorderStyle, Edge, StyleTable};
use crate::xlsx::view::{sheet_layout, CellRange, CellValue, SheetChart, ViewSheet, ViewWorkbook};
use crate::xlsx::EResult;

use super::cell_text::CellBox;
use super::header::{sections, Fields};
use super::plan::{heading_w, Axis, HEADING_H, PT_PER_PX};
use super::{Band, PagePlan, PrintOptions, SheetPlan};

const GRID: Rgba = Rgba::rgb(0xA6, 0xA6, 0xA6);
const HEADING_FILL: Rgba = Rgba::rgb(0xF2, 0xF2, 0xF2);

/// Everything one sheet's pages share.
pub(super) struct SheetCtx<'a> {
    pub(super) sheet: Arc<ViewSheet>,
    pub(super) table: Arc<StyleTable>,
    pub(super) fonts: &'a FontLibrary,
    /// The faces opened for the texts so far, of every page.
    faces: RefCell<Faces<'a>>,
    /// The same of the bundled fonts, for the widths Office has.
    #[cfg(feature = "bundled-fonts")]
    pub(super) twin_faces: RefCell<Option<Faces<'static>>>,
    pub(super) rows: &'a Axis,
    pub(super) cols: &'a Axis,
    plan: &'a SheetPlan,
    charts: Vec<SheetChart>,
    opts: &'a PrintOptions,
    now: chrono::NaiveDateTime,
}

/// A contiguous rectangle of cells on a page, with the cells and merges around it.
pub(super) struct Block {
    pub(super) rows: Band,
    pub(super) cols: Band,
    /// Top-left corner in content coordinates (sheet points, before the page scale).
    x: f32,
    y: f32,
    /// Style index and "has a value" of the cells of the block and one cell around it.
    cells: HashMap<(u32, u32), (u32, bool)>,
    merges: Vec<CellRange>,
    merge_at: HashMap<(u32, u32), usize>,
}

impl Block {
    pub(super) fn col_x(&self, ctx: &SheetCtx<'_>, c: u32) -> f32 {
        self.x + (ctx.cols.at(c) - ctx.cols.at(self.cols.first)) as f32
    }

    fn row_y(&self, ctx: &SheetCtx<'_>, r: u32) -> f32 {
        self.y + (ctx.rows.at(r) - ctx.rows.at(self.rows.first)) as f32
    }

    pub(super) fn has_value(&self, r: u32, c: u32) -> bool {
        self.cells.get(&(r, c)).is_some_and(|v| v.1)
    }

    pub(super) fn style_at(&self, r: u32, c: u32) -> Option<u32> {
        self.cells.get(&(r, c)).map(|v| v.0)
    }

    pub(super) fn in_merge(&self, r: u32, c: u32) -> bool {
        self.merge_at.contains_key(&(r, c))
    }

    fn merge(&self, r: u32, c: u32) -> Option<usize> {
        self.merge_at.get(&(r, c)).copied()
    }

    fn rect(&self, ctx: &SheetCtx<'_>) -> Rect {
        let x1 = self.col_x(ctx, self.cols.last + 1);
        let y1 = self.row_y(ctx, self.rows.last + 1);
        Rect::new(self.x, self.y, x1 - self.x, y1 - self.y)
    }
}

/// The anchor name of a sheet's first page (internal hyperlinks jump to it).
pub(super) fn sheet_anchor(sheet: &str) -> String {
    format!("sheet:{sheet}")
}

/// The sheet an internal location (`Sheet2!A1`, `'My Sheet'!A1`, `A1`) points into; `here`
/// for a bare cell reference. `None` for anything else (defined names).
fn location_sheet(location: &str, here: &str) -> Option<String> {
    match location.rsplit_once('!') {
        Some((sheet, _)) => Some(
            match sheet.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')) {
                Some(quoted) => quoted.replace("''", "'"),
                None => sheet.to_string(),
            },
        ),
        None => CellRange::parse(location).map(|_| here.to_string()),
    }
}

/// Weight of a border style: the heavier edge of two neighbours wins.
fn rank(s: BorderStyle) -> u8 {
    use BorderStyle::*;
    match s {
        None => 0,
        Hair => 1,
        Dotted => 2,
        DashDotDot => 3,
        DashDot => 4,
        Dashed => 5,
        Thin => 6,
        MediumDashDotDot => 7,
        SlantDashDot => 8,
        MediumDashDot => 9,
        MediumDashed => 10,
        Medium => 11,
        Thick => 12,
        Double => 13,
    }
}

/// The edge drawn between two cells: the heavier; on a tie the second (right or lower) one.
fn pick(a: Edge, b: Edge) -> Edge {
    if rank(b.style) >= rank(a.style) && rank(b.style) > 0 {
        b
    } else {
        a
    }
}

fn dash(s: BorderStyle) -> Vec<f32> {
    use BorderStyle::*;
    let px: &[f32] = match s {
        Dashed => &[3.0, 1.0],
        Dotted | Hair => &[1.0, 1.0],
        MediumDashed => &[6.0, 2.0],
        DashDot | MediumDashDot | SlantDashDot => &[6.0, 2.0, 2.0, 2.0],
        DashDotDot | MediumDashDotDot => &[6.0, 2.0, 2.0, 2.0, 2.0, 2.0],
        _ => &[],
    };
    px.iter().map(|v| v * PT_PER_PX as f32).collect()
}

/// Draws one border segment from `(x0, y0)` to `(x1, y1)` (horizontal or vertical).
fn edge_line(b: &mut DisplayListBuilder, e: Edge, x0: f32, y0: f32, x1: f32, y1: f32) {
    let color = e.color.unwrap_or(Rgba::BLACK);
    let width = match e.style {
        BorderStyle::Hair => 0.35,
        s => s.width() * 0.6,
    };
    if e.style == BorderStyle::Double {
        let (dx, dy) = if x0 == x1 { (0.9, 0.0) } else { (0.0, 0.9) };
        for k in [-1.0, 1.0] {
            let p = Path::new()
                .move_to(x0 + k * dx, y0 + k * dy)
                .line_to(x1 + k * dx, y1 + k * dy);
            b.stroke_path(p, Stroke::new(0.5), color);
        }
        return;
    }
    let mut stroke = Stroke::new(width);
    let d = dash(e.style);
    if !d.is_empty() {
        stroke = stroke.with_dash(d, 0.0);
    }
    b.stroke_path(Path::new().move_to(x0, y0).line_to(x1, y1), stroke, color);
}

impl<'a> SheetCtx<'a> {
    pub(super) fn new(
        wb: &ViewWorkbook,
        index: usize,
        plan: &'a SheetPlan,
        rows: &'a Axis,
        cols: &'a Axis,
        opts: &'a PrintOptions,
        fonts: &'a FontLibrary,
    ) -> EResult<SheetCtx<'a>> {
        let sheet = wb.sheet_at(index)?;
        let table = wb.style_table(opts.locale)?;
        let charts = if plan.pages.is_empty() {
            Vec::new()
        } else {
            wb.sheet_charts(index, &sheet_layout(&sheet), fonts, opts.locale)?
        };
        Ok(SheetCtx {
            sheet,
            table,
            fonts,
            faces: RefCell::new(Faces::new(fonts)),
            #[cfg(feature = "bundled-fonts")]
            twin_faces: RefCell::new(None),
            rows,
            cols,
            plan,
            charts,
            opts,
            now: opts
                .now
                .or_else(|| wb.clock().map(|clock| clock.date_time()))
                .unwrap_or_else(|| chrono::Local::now().naive_local()),
        })
    }

    /// Lays out one text of the sheet; `None` when it cannot be.
    pub(super) fn lay(&self, p: &Paragraph, width: f32) -> Option<LaidParagraph> {
        layout_paragraph_with(&mut self.faces.borrow_mut(), p, width).ok()
    }

    fn block(&self, rows: Band, cols: Band, x: f32, y: f32) -> Block {
        let r0 = rows.first.saturating_sub(1);
        let c0 = cols.first.saturating_sub(1);
        let (r1, c1) = (rows.last + 2, cols.last + 2);
        let cells = self
            .sheet
            .cells_in(r0..r1, c0..c1)
            .map(|c| {
                (
                    (c.row, c.col),
                    (c.style, !matches!(c.value, CellValue::Empty)),
                )
            })
            .collect();
        let merges: Vec<CellRange> = self
            .sheet
            .merges()
            .iter()
            .filter(|m| m.intersects(&(r0..r1), &(c0..c1)))
            .copied()
            .collect();
        let mut merge_at = HashMap::new();
        for (i, m) in merges.iter().enumerate() {
            for r in m.first_row.max(r0)..=m.last_row.min(r1 - 1) {
                for c in m.first_col.max(c0)..=m.last_col.min(c1 - 1) {
                    merge_at.insert((r, c), i);
                }
            }
        }
        Block {
            rows,
            cols,
            x,
            y,
            cells,
            merges,
            merge_at,
        }
    }

    fn visible_rows(&self, b: Band) -> impl Iterator<Item = u32> + 'a {
        let rows = self.rows;
        (b.first..=b.last).filter(move |r| rows.size(*r) > 0.0)
    }

    fn visible_cols(&self, b: Band) -> impl Iterator<Item = u32> + 'a {
        let cols = self.cols;
        (b.first..=b.last).filter(move |c| cols.size(*c) > 0.0)
    }

    fn paint_block(&self, b: &mut DisplayListBuilder, blk: &Block, body: bool) {
        let area = blk.rect(self);
        if area.w <= 0.0 || area.h <= 0.0 {
            return;
        }
        b.push_clip_rect(area);
        let rows: Vec<u32> = self.visible_rows(blk.rows).collect();
        let cols: Vec<u32> = self.visible_cols(blk.cols).collect();
        let cell_rect = |r0: u32, c0: u32, r1: u32, c1: u32| {
            let x = blk.col_x(self, c0);
            let y = blk.row_y(self, r0);
            Rect::new(
                x,
                y,
                blk.col_x(self, c1 + 1) - x,
                blk.row_y(self, r1 + 1) - y,
            )
        };

        // Fills.
        for c in self.sheet.cells_in(
            blk.rows.first..blk.rows.last + 1,
            blk.cols.first..blk.cols.last + 1,
        ) {
            if blk.in_merge(c.row, c.col) {
                continue;
            }
            if let Some(color) = self.table.style(c.style).fill.color {
                b.fill_rect(cell_rect(c.row, c.col, c.row, c.col), color);
            }
        }
        for m in &blk.merges {
            let style = self.sheet.cell(m.first_row, m.first_col).map(|c| c.style);
            if let Some(color) = style.and_then(|s| self.table.style(s).fill.color) {
                b.fill_rect(
                    cell_rect(m.first_row, m.first_col, m.last_row, m.last_col),
                    color,
                );
            }
        }

        // Text, laid out before the gridlines it hides.
        let mut overflow = Vec::new();
        let mut jobs = Vec::new();
        for c in self.sheet.cells_in(
            blk.rows.first..blk.rows.last + 1,
            blk.cols.first..blk.cols.last + 1,
        ) {
            if matches!(c.value, CellValue::Empty)
                || blk.in_merge(c.row, c.col)
                || self.rows.size(c.row) <= 0.0
                || self.cols.size(c.col) <= 0.0
            {
                continue;
            }
            let cell = CellBox {
                row: c.row,
                col: c.col,
                merged: false,
                style: c.style,
                value: c.value,
                rect: cell_rect(c.row, c.col, c.row, c.col),
            };
            jobs.extend(self.cell_text(blk, &cell, &mut overflow));
        }
        for m in &blk.merges {
            let Some(c) = self.sheet.cell(m.first_row, m.first_col) else {
                continue;
            };
            if matches!(c.value, CellValue::Empty) {
                continue;
            }
            let cell = CellBox {
                row: m.first_row,
                col: m.first_col,
                merged: true,
                style: c.style,
                value: c.value,
                rect: cell_rect(m.first_row, m.first_col, m.last_row, m.last_col),
            };
            jobs.extend(self.cell_text(blk, &cell, &mut overflow));
        }

        if self.plan.setup.grid_lines {
            let hidden: HashSet<(u32, u32)> = overflow.into_iter().collect();
            self.gridlines(b, blk, &rows, &cols, &hidden);
        }
        for j in &jobs {
            j.draw(b);
        }
        self.borders(b, blk, &rows, &cols);
        if body {
            self.paint_charts(b, blk, area);
        }
        b.pop();
    }

    /// Link rectangles for the cell hyperlinks that fall in `blk`. `at` is the page offset and
    /// scale of the sheet content (display-list links are in page points, not through the
    /// transforms the content is drawn under). A link on the first cell of a merge covers
    /// the whole merge; a range covers its cells. External addresses link as they are (the
    /// PDF writer keeps only http, https and mailto); `Sheet!A1` locations link to the
    /// sheet's first page (`sheet_anchor`), and others (defined names) are left out.
    fn block_links(&self, b: &mut DisplayListBuilder, blk: &Block, at: (f32, f32, f32)) {
        let (ox, oy, s) = at;
        for h in self.sheet.hyperlinks() {
            let target = match (&h.url, &h.location) {
                (Some(u), _) => LinkTarget::Uri(u.clone()),
                (None, Some(l)) => match location_sheet(l, &self.plan.name) {
                    Some(name) => LinkTarget::Anchor(sheet_anchor(&name)),
                    None => continue,
                },
                _ => continue,
            };
            let mut r = h.range;
            if r.first_row == r.last_row && r.first_col == r.last_col {
                if let Some(m) = blk
                    .merges
                    .iter()
                    .find(|m| m.first_row == r.first_row && m.first_col == r.first_col)
                {
                    r = *m;
                }
            }
            let (r0, r1) = (
                r.first_row.max(blk.rows.first),
                r.last_row.min(blk.rows.last),
            );
            let (c0, c1) = (
                r.first_col.max(blk.cols.first),
                r.last_col.min(blk.cols.last),
            );
            if r0 > r1 || c0 > c1 {
                continue;
            }
            let (x, y) = (blk.col_x(self, c0), blk.row_y(self, r0));
            let (w, h) = (blk.col_x(self, c1 + 1) - x, blk.row_y(self, r1 + 1) - y);
            b.link(Rect::new(ox + x * s, oy + y * s, w * s, h * s), target);
        }
    }

    /// Segments of a boundary, joined where consecutive cells agree.
    fn runs<T: PartialEq + Copy>(
        items: &[u32],
        mut at: impl FnMut(u32) -> Option<T>,
        mut emit: impl FnMut(u32, u32, T),
    ) {
        let mut cur: Option<(u32, u32, T)> = None;
        for &i in items {
            let v = at(i);
            match (cur, v) {
                (Some((s, _, t)), Some(nv)) if t == nv => cur = Some((s, i, t)),
                _ => {
                    if let Some((s, e, t)) = cur.take() {
                        emit(s, e, t);
                    }
                    cur = v.map(|nv| (i, i, nv));
                }
            }
        }
        if let Some((s, e, t)) = cur {
            emit(s, e, t);
        }
    }

    fn gridlines(
        &self,
        b: &mut DisplayListBuilder,
        blk: &Block,
        rows: &[u32],
        cols: &[u32],
        hidden: &HashSet<(u32, u32)>,
    ) {
        let stroke = Stroke::new(0.5);
        let inside = |a: Option<usize>, z: Option<usize>| a.is_some() && a == z;
        for c in blk.cols.first..=blk.cols.last + 1 {
            let x = blk.col_x(self, c);
            Self::runs(
                rows,
                |r| {
                    let skip = hidden.contains(&(r, c))
                        || (c > 0 && inside(blk.merge(r, c - 1), blk.merge(r, c)));
                    (!skip).then_some(())
                },
                |r0, r1, ()| {
                    let (y0, y1) = (blk.row_y(self, r0), blk.row_y(self, r1 + 1));
                    b.stroke_path(
                        Path::new().move_to(x, y0).line_to(x, y1),
                        stroke.clone(),
                        GRID,
                    );
                },
            );
        }
        for r in blk.rows.first..=blk.rows.last + 1 {
            let y = blk.row_y(self, r);
            Self::runs(
                cols,
                |c| {
                    let skip = r > 0 && inside(blk.merge(r - 1, c), blk.merge(r, c));
                    (!skip).then_some(())
                },
                |c0, c1, ()| {
                    let (x0, x1) = (blk.col_x(self, c0), blk.col_x(self, c1 + 1));
                    b.stroke_path(
                        Path::new().move_to(x0, y).line_to(x1, y),
                        stroke.clone(),
                        GRID,
                    );
                },
            );
        }
    }

    fn borders(&self, b: &mut DisplayListBuilder, blk: &Block, rows: &[u32], cols: &[u32]) {
        let border = |r: u32, c: u32| {
            blk.style_at(r, c)
                .map(|s| self.table.style(s).border)
                .unwrap_or_default()
        };
        if !blk.cells.values().any(|(s, _)| {
            let e = self.table.style(*s).border;
            [e.left, e.right, e.top, e.bottom, e.diagonal]
                .iter()
                .any(|x| x.style != BorderStyle::None)
        }) {
            return;
        }
        let inside = |a: Option<usize>, z: Option<usize>| a.is_some() && a == z;
        for c in blk.cols.first..=blk.cols.last + 1 {
            let x = blk.col_x(self, c);
            Self::runs(
                rows,
                |r| {
                    if c > 0 && inside(blk.merge(r, c - 1), blk.merge(r, c)) {
                        return None;
                    }
                    let left = if c > 0 {
                        border(r, c - 1).right
                    } else {
                        Edge::default()
                    };
                    let e = pick(left, border(r, c).left);
                    (e.style != BorderStyle::None).then_some(e)
                },
                |r0, r1, e| edge_line(b, e, x, blk.row_y(self, r0), x, blk.row_y(self, r1 + 1)),
            );
        }
        for r in blk.rows.first..=blk.rows.last + 1 {
            let y = blk.row_y(self, r);
            Self::runs(
                cols,
                |c| {
                    if r > 0 && inside(blk.merge(r - 1, c), blk.merge(r, c)) {
                        return None;
                    }
                    let top = if r > 0 {
                        border(r - 1, c).bottom
                    } else {
                        Edge::default()
                    };
                    let e = pick(top, border(r, c).top);
                    (e.style != BorderStyle::None).then_some(e)
                },
                |c0, c1, e| edge_line(b, e, blk.col_x(self, c0), y, blk.col_x(self, c1 + 1), y),
            );
        }
        // Diagonals.
        for &r in rows {
            for &c in cols {
                let bd = border(r, c);
                if bd.diagonal.style == BorderStyle::None || blk.in_merge(r, c) {
                    continue;
                }
                let (x0, x1) = (blk.col_x(self, c), blk.col_x(self, c + 1));
                let (y0, y1) = (blk.row_y(self, r), blk.row_y(self, r + 1));
                let color = bd.diagonal.color.unwrap_or(Rgba::BLACK);
                let w = bd.diagonal.style.width() * 0.6;
                if bd.diagonal_down {
                    b.stroke_path(
                        Path::new().move_to(x0, y0).line_to(x1, y1),
                        Stroke::new(w),
                        color,
                    );
                }
                if bd.diagonal_up {
                    b.stroke_path(
                        Path::new().move_to(x0, y1).line_to(x1, y0),
                        Stroke::new(w),
                        color,
                    );
                }
            }
        }
    }

    fn paint_charts(&self, b: &mut DisplayListBuilder, blk: &Block, area: Rect) {
        for ch in &self.charts {
            let x = blk.x
                + (self.cols.at(ch.from.col) - self.cols.at(blk.cols.first)
                    + ch.from.dx * PT_PER_PX) as f32;
            let y = blk.y
                + (self.rows.at(ch.from.row) - self.rows.at(blk.rows.first)
                    + ch.from.dy * PT_PER_PX) as f32;
            let r = Rect::new(x, y, ch.list.width, ch.list.height);
            if r.right() <= area.x
                || r.x >= area.right()
                || r.bottom() <= area.y
                || r.y >= area.bottom()
            {
                continue;
            }
            embed(b, &ch.list, x, y);
        }
    }

    fn headings(&self, b: &mut DisplayListBuilder, page: &PagePlan, hw: f32, hh: f32) {
        let run = self.base_run(9.0);
        let stroke = Stroke::new(0.5);
        let label = |b: &mut DisplayListBuilder, text: &str, r: Rect| {
            b.fill_rect(r, HEADING_FILL);
            b.stroke_rect(r, stroke.clone(), GRID);
            let p = Paragraph::plain(text.to_string(), run.clone()).with_props(ParagraphProps {
                align: Align::Center,
                ..ParagraphProps::default()
            });
            if let Some(laid) = self.lay(&p, r.w.max(1.0)) {
                b.paragraph(&laid, r.x, r.y + (r.h - laid.height) / 2.0);
            }
        };
        label(b, "", Rect::new(0.0, 0.0, hw, hh));
        let mut x = hw;
        for band in &page.cols {
            for c in self.visible_cols(*band) {
                let w = self.cols.size(c) as f32;
                label(
                    b,
                    &crate::a1::col_idx_to_letters(c as usize + 1),
                    Rect::new(x, 0.0, w, hh),
                );
                x += w;
            }
        }
        let mut y = hh;
        for band in &page.rows {
            for r in self.visible_rows(*band) {
                let h = self.rows.size(r) as f32;
                label(b, &(r + 1).to_string(), Rect::new(0.0, y, hw, h));
                y += h;
            }
        }
    }

    /// The workbook's default font (style 0) at `size`.
    fn base_run(&self, size: f32) -> RunStyle {
        let f = &self.table.style(0).font;
        RunStyle::new(f.name.clone(), size)
    }

    /// Paints page `index` of the sheet, page number `number` of `total`.
    pub(super) fn page(
        &self,
        page: &PagePlan,
        index: usize,
        number: usize,
        total: usize,
    ) -> DisplayList {
        let plan = self.plan;
        let s = plan.scale;
        let (pw, ph) = (plan.paper_width, plan.paper_height);
        let m = &plan.setup.margins;
        let mut b = DisplayListBuilder::new(pw, ph);
        b.fill_rect(Rect::new(0.0, 0.0, pw, ph), Rgba::WHITE);

        let (hw, hh) = if plan.setup.headings {
            let last = plan.areas.iter().map(|a| a.last_row).max().unwrap_or(0);
            (heading_w(last) as f32, HEADING_H as f32)
        } else {
            (0.0, 0.0)
        };
        let cw = hw
            + page
                .cols
                .iter()
                .map(|c| self.cols.span(*c) as f32)
                .sum::<f32>();
        let ch = hh
            + page
                .rows
                .iter()
                .map(|r| self.rows.span(*r) as f32)
                .sum::<f32>();
        let (ml, mt) = ((m.left * 72.0) as f32, (m.top * 72.0) as f32);
        let avail_w = pw - ((m.left + m.right) * 72.0) as f32;
        let avail_h = ph - ((m.top + m.bottom) * 72.0) as f32;
        let ox = if plan.setup.center_horizontally {
            ml + ((avail_w - cw * s) / 2.0).max(0.0)
        } else {
            ml
        };
        let oy = if plan.setup.center_vertically {
            mt + ((avail_h - ch * s) / 2.0).max(0.0)
        } else {
            mt
        };
        b.push_transform(Affine::translate(ox, oy));
        b.push_transform(Affine::scale(s, s));
        if plan.setup.headings {
            self.headings(&mut b, page, hw, hh);
        }
        let mut y = hh;
        for (ri, rb) in page.rows.iter().enumerate() {
            let mut x = hw;
            for (ci, cb) in page.cols.iter().enumerate() {
                let blk = self.block(*rb, *cb, x, y);
                let body = ri + 1 == page.rows.len() && ci + 1 == page.cols.len();
                self.paint_block(&mut b, &blk, body);
                self.block_links(&mut b, &blk, (ox, oy, s));
                x += self.cols.span(*cb) as f32;
            }
            y += self.rows.span(*rb) as f32;
        }
        b.pop();
        b.pop();
        self.header_footer(&mut b, index, number, total);
        b.finish()
    }

    fn header_footer(&self, b: &mut DisplayListBuilder, index: usize, number: usize, total: usize) {
        let plan = self.plan;
        let hf = &plan.setup.header_footer;
        let (header, footer) = if hf.different_first && index == 0 {
            (&hf.first_header, &hf.first_footer)
        } else if hf.different_odd_even && number.is_multiple_of(2) {
            (&hf.even_header, &hf.even_footer)
        } else {
            (&hf.odd_header, &hf.odd_footer)
        };
        let fields = Fields {
            page: number,
            pages: total,
            sheet: &plan.name,
            file: self.opts.file_name.as_deref().unwrap_or(""),
            now: self.now,
            locale: self.opts.locale,
        };
        let m = &plan.setup.margins;
        let (pw, ph) = (plan.paper_width, plan.paper_height);
        let x = (m.left * 72.0) as f32;
        let width = (pw - ((m.left + m.right) * 72.0) as f32).max(36.0);
        let base = &self.table.style(0).font;
        for (code, top) in [(header, true), (footer, false)] {
            if code.is_empty() {
                continue;
            }
            for (i, sec) in sections(code, &fields).into_iter().enumerate() {
                if sec.text.trim().is_empty() {
                    continue;
                }
                let size = sec.size.unwrap_or(base.size as f32) * plan.scale;
                let mut run =
                    RunStyle::new(sec.font.clone().unwrap_or_else(|| base.name.clone()), size);
                run.bold = sec.bold;
                run.italic = sec.italic;
                run.underline = sec.underline;
                run.strike = sec.strike;
                let align = [Align::Left, Align::Center, Align::Right][i];
                let p = Paragraph::plain(sec.text, run).with_props(ParagraphProps {
                    align,
                    ..ParagraphProps::default()
                });
                let Some(laid) = self.lay(&p, width) else {
                    continue;
                };
                let y = if top {
                    (m.header * 72.0) as f32
                } else {
                    ph - (m.footer * 72.0) as f32 - laid.height
                };
                b.paragraph(&laid, x, y);
            }
        }
    }
}

/// Copies `list` into `b` with its top-left corner at `(x, y)`, remapping fonts and images.
fn embed(b: &mut DisplayListBuilder, list: &DisplayList, x: f32, y: f32) {
    let fonts: Vec<_> = list.fonts.iter().map(|f| b.font(f)).collect();
    let images: Vec<_> = list.images.iter().map(|i| b.shared_image(i)).collect();
    b.push_transform(Affine::translate(x, y));
    b.push_clip_rect(Rect::new(0.0, 0.0, list.width, list.height));
    for item in &list.items {
        let item = match item {
            Item::Glyphs(run) => {
                let mut run = run.clone();
                match fonts.get(run.font.0 as usize) {
                    Some(f) => run.font = *f,
                    None => continue,
                }
                Item::Glyphs(run)
            }
            Item::Image { image, dest, crop } => match images.get(image.0 as usize) {
                Some(id) => Item::Image {
                    image: *id,
                    dest: *dest,
                    crop: *crop,
                },
                None => continue,
            },
            other => other.clone(),
        };
        b.push_item(item);
    }
    b.pop();
    b.pop();
}
