//! Pagination: the effective page setup, the printed areas and title bands, the sheet's
//! geometry in points, the scale, and the bands of rows and columns on each page.

use super::{Band, PagePlan, PrintOptions, SheetPlan};
use crate::xlsx::view::{CellRange, Orientation, PageOrder, PageSetup, ViewSheet, ViewWorkbook};
use crate::xlsx::EResult;

/// Most pages one sheet may print.
pub const MAX_SHEET_PAGES: usize = 5_000;
/// Points per CSS pixel.
pub(super) const PT_PER_PX: f64 = 0.75;
/// Height of the column-letter band when headings print, points (20 px).
pub(super) const HEADING_H: f64 = 15.0;

/// Paper size in points (portrait) for an Excel `paperSize` code; A4 for unknown codes.
pub fn paper_points(code: Option<u32>) -> (f64, f64) {
    let mm = |w: f64, h: f64| (w * 72.0 / 25.4, h * 72.0 / 25.4);
    match code.unwrap_or(9) {
        1 | 2 => (612.0, 792.0), // Letter
        3 => (792.0, 1224.0),    // Tabloid
        4 => (1224.0, 792.0),    // Ledger
        5 => (612.0, 1008.0),    // Legal
        7 => (522.0, 756.0),     // Executive
        8 => mm(297.0, 420.0),   // A3
        11 => mm(148.0, 210.0),  // A5
        12 => mm(250.0, 354.0),  // B4 (JIS)
        13 => mm(182.0, 257.0),  // B5 (JIS)
        34 => mm(176.0, 250.0),  // B5 (ISO)
        _ => mm(210.0, 297.0),   // A4 (9, 10) and anything unknown
    }
}

/// Sizes along one axis in points, as prefix sums; hidden entries are 0.
#[derive(Clone, Debug)]
pub(super) struct Axis {
    pos: Vec<f64>,
    default: f64,
}

impl Axis {
    pub(super) fn rows(sheet: &ViewSheet, count: u32) -> Axis {
        let mut pos = Vec::with_capacity(count as usize + 1);
        pos.push(0.0);
        let mut at = 0.0;
        for r in 0..count {
            if !sheet.row_hidden(r) {
                at += sheet.row_height(r).max(0.0);
            }
            pos.push(at);
        }
        Axis {
            pos,
            default: sheet.default_row_height(),
        }
    }

    pub(super) fn cols(sheet: &ViewSheet, count: u32) -> Axis {
        let mut pos = Vec::with_capacity(count as usize + 1);
        pos.push(0.0);
        let mut at = 0.0;
        for c in 0..count {
            if !sheet.col_hidden(c) {
                at += sheet.col_width_px(c) as f64 * PT_PER_PX;
            }
            pos.push(at);
        }
        Axis {
            pos,
            default: sheet.default_col_width_px() as f64 * PT_PER_PX,
        }
    }

    /// Offset of the start of entry `i`.
    pub(super) fn at(&self, i: u32) -> f64 {
        let n = self.pos.len() - 1;
        match self.pos.get(i as usize) {
            Some(v) => *v,
            None => self.pos[n] + (i as usize - n) as f64 * self.default,
        }
    }

    pub(super) fn size(&self, i: u32) -> f64 {
        self.at(i + 1) - self.at(i)
    }

    /// Size of the inclusive band.
    pub(super) fn span(&self, b: Band) -> f64 {
        self.at(b.last + 1) - self.at(b.first)
    }
}

/// Splits `refs` (a defined name's formula or an override) at commas outside quotes.
fn split_refs(refs: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let (mut quoted, mut start) = (false, 0);
    for (i, ch) in refs.char_indices() {
        match ch {
            '\'' => quoted = !quoted,
            ',' if !quoted => {
                out.push(refs[start..i].trim());
                start = i + 1;
            }
            _ => {}
        }
    }
    out.push(refs[start..].trim());
    out.retain(|s| !s.is_empty());
    out
}

/// One reference of a print area or print titles, sheet prefix and `$` removed.
enum Ref {
    Cells(CellRange),
    Rows(Band),
    Cols(Band),
}

fn parse_ref(r: &str) -> Option<Ref> {
    let (_, local) = crate::a1::split_sheet_prefix(r.trim());
    let local = local.replace('$', "");
    let (a, b) = local.split_once(':').unwrap_or((&local, &local));
    let (a, b) = (a.trim(), b.trim());
    if !a.is_empty() && a.bytes().all(|c| c.is_ascii_digit()) {
        let (x, y) = (a.parse::<u32>().ok()?, b.parse::<u32>().ok()?);
        let (x, y) = (x.min(y).max(1) - 1, x.max(y).max(1) - 1);
        return Some(Ref::Rows(Band::new(x, y)));
    }
    if !a.is_empty() && a.bytes().all(|c| c.is_ascii_alphabetic()) {
        let x = crate::a1::parse_col_ref(a)? as u32;
        let y = crate::a1::parse_col_ref(b)? as u32;
        let (x, y) = (x.min(y).max(1) - 1, x.max(y).max(1) - 1);
        return Some(Ref::Cols(Band::new(x, y)));
    }
    CellRange::parse(&local).map(Ref::Cells)
}

/// The defined name `_xlnm.<name>` of sheet `index`.
fn sheet_name_value<'a>(wb: &'a ViewWorkbook, index: usize, name: &str) -> Option<&'a str> {
    let full = format!("_xlnm.{name}");
    wb.defined_names()
        .iter()
        .find(|d| d.local_sheet == Some(index) && d.name.eq_ignore_ascii_case(&full))
        .map(|d| d.value.as_str())
}

/// The print areas (an override, else `_xlnm.Print_Area`), `None` for "the used range".
pub(super) fn print_areas(
    wb: &ViewWorkbook,
    index: usize,
    opts: &PrintOptions,
) -> Option<Vec<CellRange>> {
    let value = match &opts.print_area {
        Some(v) => v.as_str(),
        None => sheet_name_value(wb, index, "Print_Area")?,
    };
    let areas: Vec<CellRange> = split_refs(value)
        .into_iter()
        .filter_map(|r| match parse_ref(r)? {
            Ref::Cells(c) => Some(c),
            Ref::Rows(b) => Some(CellRange {
                first_row: b.first,
                last_row: b.last,
                first_col: 0,
                last_col: u32::MAX,
            }),
            Ref::Cols(b) => Some(CellRange {
                first_row: 0,
                last_row: u32::MAX,
                first_col: b.first,
                last_col: b.last,
            }),
        })
        .collect();
    (!areas.is_empty()).then_some(areas)
}

/// Title rows and columns (overrides, else `_xlnm.Print_Titles`).
pub(super) fn print_titles(
    wb: &ViewWorkbook,
    index: usize,
    opts: &PrintOptions,
) -> (Option<Band>, Option<Band>) {
    let stored = sheet_name_value(wb, index, "Print_Titles").unwrap_or("");
    let (mut rows, mut cols) = (None, None);
    for r in split_refs(stored) {
        match parse_ref(r) {
            Some(Ref::Rows(b)) => rows = Some(b),
            Some(Ref::Cols(b)) => cols = Some(b),
            _ => {}
        }
    }
    let band = |v: &str, want_rows: bool| match parse_ref(v) {
        Some(Ref::Rows(b)) if want_rows => Some(b),
        Some(Ref::Cols(b)) if !want_rows => Some(b),
        _ => None,
    };
    if let Some(v) = &opts.title_rows {
        rows = band(v, true);
    }
    if let Some(v) = &opts.title_cols {
        cols = band(v, false);
    }
    (rows, cols)
}

/// The file's page setup with the overrides of `opts`.
pub(super) fn effective_setup(file: &PageSetup, opts: &PrintOptions) -> PageSetup {
    let mut s = file.clone();
    if let Some(o) = opts.orientation {
        s.orientation = o;
    }
    if opts.paper_size.is_some() {
        s.paper_size = opts.paper_size;
    }
    if let Some(v) = opts.scale {
        s.scale = v.clamp(10, 400);
        s.fit_to_page = false;
    }
    if opts.fit_to_width.is_some() || opts.fit_to_height.is_some() {
        if !s.fit_to_page {
            s.fit_to_width = 0;
            s.fit_to_height = 0;
        }
        s.fit_to_page = true;
        if let Some(v) = opts.fit_to_width {
            s.fit_to_width = v;
        }
        if let Some(v) = opts.fit_to_height {
            s.fit_to_height = v;
        }
    }
    if let Some(v) = opts.grid_lines {
        s.grid_lines = v;
    }
    if let Some(v) = opts.headings {
        s.headings = v;
    }
    if let Some(v) = opts.center_horizontally {
        s.center_horizontally = v;
    }
    if let Some(v) = opts.center_vertically {
        s.center_vertically = v;
    }
    if let Some(m) = opts.margins {
        s.margins = m;
    }
    s
}

/// Splits `first..=last` into page bands that fit `room` points (minus the title band on
/// pages that do not already show it), starting a page at each honoured manual break.
fn bands(axis: &Axis, area: Band, titles: Option<Band>, room: f64, breaks: &[u32]) -> Vec<Band> {
    let mut out = Vec::new();
    let mut start = area.first;
    while start <= area.last {
        let title = match titles {
            Some(t) if start > t.last => axis.span(t),
            _ => 0.0,
        };
        let room = (room - title).max(1.0);
        let mut end = start;
        let mut used = axis.size(start);
        while end < area.last {
            let next = end + 1;
            if breaks.binary_search(&next).is_ok() {
                break;
            }
            let s = axis.size(next);
            if used + s > room + 0.01 {
                break;
            }
            used += s;
            end = next;
        }
        out.push(Band::new(start, end));
        start = end + 1;
        if out.len() > MAX_SHEET_PAGES {
            break;
        }
    }
    out
}

/// Inputs of one sheet's pagination.
pub(super) struct Geometry<'a> {
    pub rows: &'a Axis,
    pub cols: &'a Axis,
    pub title_rows: Option<Band>,
    pub title_cols: Option<Band>,
}

/// Width of the row-number band when headings print, points.
pub(super) fn heading_w(last_row: u32) -> f64 {
    let digits = (last_row as f64 + 1.0).log10().floor() + 1.0;
    (36.0f64).max(7.0 * digits + 16.0) * PT_PER_PX
}

/// The pages of one sheet: scale, then bands per area, in page order.
pub(super) fn paginate(
    setup: &PageSetup,
    areas: &[CellRange],
    g: &Geometry<'_>,
    sheet: usize,
    name: &str,
) -> EResult<SheetPlan> {
    let (pw, ph) = paper_points(setup.paper_size);
    let (pw, ph) = match setup.orientation {
        Orientation::Portrait => (pw, ph),
        Orientation::Landscape => (ph, pw),
    };
    let m = &setup.margins;
    let last_row = areas.iter().map(|a| a.last_row).max().unwrap_or(0);
    let (hw, hh) = if setup.headings {
        (heading_w(last_row), HEADING_H)
    } else {
        (0.0, 0.0)
    };
    let avail_w = (pw - (m.left + m.right) * 72.0).max(36.0);
    let avail_h = (ph - (m.top + m.bottom) * 72.0).max(36.0);

    let row_breaks: Vec<u32> = if setup.fit_to_page && setup.fit_to_height > 0 {
        Vec::new()
    } else {
        setup.row_breaks.clone()
    };
    let col_breaks: Vec<u32> = if setup.fit_to_page && setup.fit_to_width > 0 {
        Vec::new()
    } else {
        setup.col_breaks.clone()
    };
    let layout = |scale: f64| -> Vec<(Vec<Band>, Vec<Band>)> {
        areas
            .iter()
            .map(|a| {
                let rows = bands(
                    g.rows,
                    Band::new(a.first_row, a.last_row),
                    g.title_rows,
                    avail_h / scale - hh,
                    &row_breaks,
                );
                let cols = bands(
                    g.cols,
                    Band::new(a.first_col, a.last_col),
                    g.title_cols,
                    avail_w / scale - hw,
                    &col_breaks,
                );
                (rows, cols)
            })
            .collect()
    };

    let mut percent = setup.scale.clamp(10, 400);
    let mut laid = layout(percent as f64 / 100.0);
    if setup.fit_to_page && (setup.fit_to_width > 0 || setup.fit_to_height > 0) {
        // Excel never enlarges to fit: start at 100 % (or the first guess below it) and shrink
        // one percent at a time until every area fits the requested pages.
        let fits = |laid: &[(Vec<Band>, Vec<Band>)]| {
            laid.iter().all(|(r, c)| {
                (setup.fit_to_height == 0 || r.len() <= setup.fit_to_height as usize)
                    && (setup.fit_to_width == 0 || c.len() <= setup.fit_to_width as usize)
            })
        };
        let mut guess: f64 = 100.0;
        for a in areas {
            let w = g.cols.span(Band::new(a.first_col, a.last_col)) + hw;
            let h = g.rows.span(Band::new(a.first_row, a.last_row)) + hh;
            if setup.fit_to_width > 0 && w > 0.0 {
                guess = guess.min(100.0 * avail_w * setup.fit_to_width as f64 / w);
            }
            if setup.fit_to_height > 0 && h > 0.0 {
                guess = guess.min(100.0 * avail_h * setup.fit_to_height as f64 / h);
            }
        }
        percent = (guess.floor() as u32).clamp(10, 100);
        loop {
            laid = layout(percent as f64 / 100.0);
            if fits(&laid) || percent <= 10 {
                break;
            }
            percent -= 1;
        }
    }

    let mut pages = Vec::new();
    for (rows, cols) in &laid {
        let page = |r: Band, c: Band| PagePlan {
            rows: with_titles(r, g.title_rows),
            cols: with_titles(c, g.title_cols),
        };
        match setup.page_order {
            PageOrder::DownThenOver => {
                for c in cols {
                    for r in rows {
                        pages.push(page(*r, *c));
                    }
                }
            }
            PageOrder::OverThenDown => {
                for r in rows {
                    for c in cols {
                        pages.push(page(*r, *c));
                    }
                }
            }
        }
        if pages.len() > MAX_SHEET_PAGES {
            return Err(format!(
                "sheet '{name}' would print more than {MAX_SHEET_PAGES} pages"
            ));
        }
    }
    Ok(SheetPlan {
        sheet,
        name: name.to_string(),
        paper_width: pw as f32,
        paper_height: ph as f32,
        scale: percent as f32 / 100.0,
        setup: setup.clone(),
        areas: areas.to_vec(),
        title_rows: g.title_rows,
        title_cols: g.title_cols,
        pages,
    })
}

/// The bands of one page axis: the titles first when the body band starts after them.
fn with_titles(body: Band, titles: Option<Band>) -> Vec<Band> {
    match titles {
        Some(t) if body.first > t.last => vec![t, body],
        _ => vec![body],
    }
}
