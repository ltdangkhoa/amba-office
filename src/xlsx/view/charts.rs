//! Charts anchored on a worksheet (TASK-807): the sheet's drawing part, each chart frame's
//! anchor in cells and pixels, and the chart drawn into a display list by
//! [`crate::chart`] with the workbook's theme. Series without a cache read the stored cells
//! of this workbook (never evaluated).

use std::collections::HashMap;

use crate::verifier::xml::{self, El};
use serde::Serialize;

use super::{read_part, read_rels, rels_part_of, CellValue, SheetLayout, ViewWorkbook};
use crate::chart::{self, ChartError, ChartTheme, DataSource, DrawOptions, SourceCell};
use crate::color::Rgba;
use crate::display::{DisplayList, DisplayListBuilder, Rect, Stroke};
use crate::numfmt::{builtin_code, FormatOptions, Locale};
use crate::pptx_layout::sheet_objects::ObjectPainter;
use crate::pptx_layout::stand_in::{paint_stand_in, StandIn};
use crate::text::FontLibrary;
use crate::xlsx::EResult;

/// Most charts drawn per sheet.
pub const MAX_SHEET_CHARTS: usize = 200;
/// Most cells read for one series without a cache.
const MAX_SOURCE_CELLS: u64 = 100_000;
/// EMUs per CSS pixel (96 dpi).
const EMU_PER_PX: f64 = 9525.0;

/// A cell corner plus an offset into the cell, CSS pixels.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CellPoint {
    /// Row, 0-based.
    pub row: u32,
    /// Column, 0-based.
    pub col: u32,
    /// Offset right of the column's left edge, px.
    pub dx: f64,
    /// Offset below the row's top edge, px.
    pub dy: f64,
}

/// One chart of a sheet, ready to paint over the grid.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SheetChart {
    /// The frame's `xdr:cNvPr/@id`.
    pub id: u32,
    /// The frame's name.
    pub name: String,
    /// Top-left corner (an absolute anchor is row 0, column 0 plus its position).
    pub from: CellPoint,
    /// Bottom-right corner of a two-cell anchor.
    pub to: Option<CellPoint>,
    /// Size in CSS pixels at the sheet's current column widths and row heights.
    pub width: f64,
    /// See [`SheetChart::width`].
    pub height: f64,
    /// `chart`, `picture` or `shape` (a text box, line, group or other drawing object).
    pub kind: &'static str,
    /// Index of the anchor among the drawing part's elements (to delete it).
    pub anchor: u32,
    /// Drawn natively (else the list is a stand-in box).
    pub native: bool,
    /// The drawing, in points (`width` × 0.75 by `height` × 0.75).
    #[serde(skip)]
    pub list: DisplayList,
}

/// A workbook's theme colours and fonts (`xl/theme/theme1.xml`).
#[derive(Clone, Debug, Default)]
pub struct WorkbookTheme {
    colors: HashMap<String, Rgba>,
    minor: Option<String>,
    major: Option<String>,
}

impl WorkbookTheme {
    /// Reads a theme part; missing pieces fall back to the Office theme.
    pub fn read(bytes: &[u8]) -> WorkbookTheme {
        let mut t = WorkbookTheme::default();
        let Ok(doc) = xml::parse(bytes) else { return t };
        let Some(el) = doc.root.child("themeElements") else {
            return t;
        };
        if let Some(scheme) = el.child("clrScheme") {
            for slot in scheme.els() {
                if let Some(c) = slot
                    .els()
                    .next()
                    .and_then(|c| crate::dml_color::base_color(c, None))
                {
                    t.colors.insert(slot.local().to_string(), c);
                }
            }
        }
        let face = |which: &str| {
            el.child("fontScheme")?
                .child(which)?
                .child("latin")?
                .get("typeface")
                .filter(|f| !f.is_empty())
                .map(str::to_string)
        };
        t.minor = face("minorFont");
        t.major = face("majorFont");
        t
    }
}

impl ChartTheme for WorkbookTheme {
    fn scheme_color(&self, name: &str) -> Option<Rgba> {
        let slot = match name {
            "tx1" => "dk1",
            "bg1" => "lt1",
            "tx2" => "dk2",
            "bg2" => "lt2",
            n => n,
        };
        self.colors
            .get(slot)
            .copied()
            .or_else(|| chart::OfficeTheme.scheme_color(slot))
    }

    fn font(&self, typeface: &str) -> String {
        match typeface {
            t if t.starts_with("+mj") => {
                self.major.clone().unwrap_or_else(|| "Calibri Light".into())
            }
            t if t.starts_with('+') => self.minor.clone().unwrap_or_else(|| "Calibri".into()),
            t => t.to_string(),
        }
    }
}

/// Stored cells of a workbook for series without a cache: the workbook a sheet chart lives
/// in, or the workbook embedded in a slide chart.
pub(crate) struct BookCells<'w> {
    wb: &'w ViewWorkbook,
    sheet: usize,
    locale: Locale,
    preferred: bool,
}

impl<'w> BookCells<'w> {
    /// Cells of `wb`; references without a sheet name read sheet `sheet` (0-based).
    /// `preferred`: the workbook the chart lives in, whose cells win over the part's cache
    /// (see [`DataSource::preferred`]).
    pub(crate) fn new(wb: &'w ViewWorkbook, sheet: usize, locale: Locale, preferred: bool) -> Self {
        BookCells {
            wb,
            sheet,
            locale,
            preferred,
        }
    }
}

/// Splits `'My Sheet'!$A$1:$B$2` into the sheet name and the range.
fn split_ref(reference: &str) -> (Option<String>, &str) {
    match reference.rsplit_once('!') {
        Some((sheet, range)) => {
            let s = sheet.trim();
            let name = match s.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')) {
                Some(q) => q.replace("''", "'"),
                None => s.to_string(),
            };
            (Some(name), range)
        }
        None => (None, reference),
    }
}

impl DataSource for BookCells<'_> {
    fn preferred(&self) -> bool {
        self.preferred
    }

    fn cells(&self, reference: &str) -> Option<Vec<SourceCell>> {
        let (sheet, range) = split_ref(reference);
        let index = match sheet {
            Some(n) => self.wb.sheet_index(&n)?,
            None => self.sheet,
        };
        let (a, b) = crate::xlsx::parse_range(range).ok()?;
        let (r0, r1) = (a.row.min(b.row), a.row.max(b.row));
        let (c0, c1) = (a.col.min(b.col), a.col.max(b.col));
        if u64::from(r1 - r0 + 1) * u64::from(c1 - c0 + 1) > MAX_SOURCE_CELLS {
            return None;
        }
        let sh = self.wb.sheet_at(index).ok()?;
        let mut out = Vec::new();
        for r in r0..=r1 {
            for c in c0..=c1 {
                let cell = sh.cell(r, c);
                out.push(match cell.as_ref().map(|c| &c.value) {
                    Some(CellValue::Number(v)) => {
                        let style = cell.as_ref().map_or(0, |c| c.style);
                        let (id, code) = self.wb.style_num_fmt(style);
                        let code = code
                            .map(str::to_string)
                            .or_else(|| builtin_code(id, self.locale).map(str::to_string))
                            .unwrap_or_else(|| "General".into());
                        SourceCell::Number(*v, code)
                    }
                    Some(CellValue::Text(t) | CellValue::Error(t)) => {
                        SourceCell::Text(t.to_string())
                    }
                    Some(CellValue::Bool(b)) => {
                        SourceCell::Text(if *b { "TRUE" } else { "FALSE" }.into())
                    }
                    _ => SourceCell::Empty,
                });
            }
        }
        Some(out)
    }
}

/// `xdr:from` / `xdr:to`: column, column offset, row, row offset (EMU).
fn cell_point(e: &El) -> Option<CellPoint> {
    let n = |k: &str| e.child(k).and_then(|c| c.text().trim().parse::<f64>().ok());
    Some(CellPoint {
        col: n("col")?.max(0.0) as u32,
        row: n("row")?.max(0.0) as u32,
        dx: n("colOff").unwrap_or(0.0) / EMU_PER_PX,
        dy: n("rowOff").unwrap_or(0.0) / EMU_PER_PX,
    })
}

/// `(cx, cy)` of an `xdr:ext`, `a:ext` or `xdr:pos` style element, px.
fn emu_pair(e: Option<&El>, x: &str, y: &str) -> Option<(f64, f64)> {
    let e = e?;
    let n = |k: &str| e.get(k).and_then(|v| v.parse::<f64>().ok());
    Some((n(x)? / EMU_PER_PX, n(y)? / EMU_PER_PX))
}

/// What a drawing anchor holds.
enum What {
    Chart(String),
    /// A labelled box written for a picture the `.xls` converter could not keep.
    Metafile(String),
    /// A picture, shape or group, drawn by [`ObjectPainter`]: its kind and anchor index.
    Object(&'static str, usize),
}

struct Frame {
    anchor: u32,
    id: u32,
    name: String,
    from: CellPoint,
    to: Option<CellPoint>,
    ext: Option<(f64, f64)>,
    what: What,
}

/// The `r:id`-style attribute of an element (`r:id`, `r:embed`).
fn rel_id<'a>(e: &'a El, suffix: &str) -> Option<&'a String> {
    e.attrs
        .iter()
        .find(|(k, _)| k.ends_with(suffix))
        .map(|(_, v)| v)
}

/// The content of one anchor, with the element that names it.
fn content<'a>(
    anchor: &'a El,
    index: usize,
    rels: &[super::Rel],
) -> Option<(What, Option<&'a El>)> {
    let object = anchor.els().find(|e| {
        matches!(
            e.local(),
            "sp" | "pic" | "cxnSp" | "grpSp" | "graphicFrame" | "AlternateContent"
        )
    })?;
    let pr = object.find_all("cNvPr").into_iter().next();
    let frame = match object.local() {
        "graphicFrame" => Some(object),
        "AlternateContent" => object.child("Choice").and_then(|c| c.child("graphicFrame")),
        _ => None,
    };
    let chart = frame.and_then(|gf| {
        let c = gf
            .find_all("graphicData")
            .into_iter()
            .find(|d| d.get("uri").is_some_and(|u| u.ends_with("/chart")))
            .and_then(|d| d.els().next())?;
        rels.iter().find(|r| Some(&r.id) == rel_id(c, ":id"))
    });
    if let Some(rel) = chart {
        return Some((What::Chart(rel.target.clone()), pr));
    }
    if object.local() == "sp" {
        // "emf picture (why)" is shown as "EMF picture (why)".
        if let Some(descr) = pr
            .and_then(|p| p.get("descr"))
            .filter(|d| d.contains(" picture ("))
        {
            let label = match descr.split_once(' ') {
                Some((ext, rest)) => format!("{} {rest}", ext.to_uppercase()),
                None => descr.to_uppercase(),
            };
            return Some((What::Metafile(label), pr));
        }
    }
    let kind = if object.local() == "pic" {
        "picture"
    } else {
        "shape"
    };
    Some((What::Object(kind, index), pr))
}

fn frames(drawing: &El, rels: &[super::Rel]) -> Vec<Frame> {
    let mut out = Vec::new();
    for (index, anchor) in drawing.els().enumerate() {
        let kind = anchor.local();
        if !matches!(kind, "twoCellAnchor" | "oneCellAnchor" | "absoluteAnchor") {
            continue;
        }
        let Some((what, pr)) = content(anchor, index, rels) else {
            continue;
        };
        let (from, to, ext) = match kind {
            "absoluteAnchor" => {
                let Some((x, y)) = emu_pair(anchor.child("pos"), "x", "y") else {
                    continue;
                };
                let from = CellPoint {
                    row: 0,
                    col: 0,
                    dx: x,
                    dy: y,
                };
                (from, None, emu_pair(anchor.child("ext"), "cx", "cy"))
            }
            _ => {
                let Some(from) = anchor.child("from").and_then(cell_point) else {
                    continue;
                };
                let to = anchor.child("to").and_then(cell_point);
                (from, to, emu_pair(anchor.child("ext"), "cx", "cy"))
            }
        };
        out.push(Frame {
            anchor: index as u32,
            id: pr.and_then(|p| p.get("id")?.parse().ok()).unwrap_or(0),
            name: pr.and_then(|p| p.get("name")).unwrap_or("").to_string(),
            from,
            to: if kind == "twoCellAnchor" { to } else { None },
            ext,
            what,
        });
        if out.len() >= MAX_SHEET_CHARTS {
            break;
        }
    }
    out
}

/// A chart with nothing to plot: its white area with the default thin border; true (drawn).
fn blank_chart(b: &mut DisplayListBuilder, wp: f32, hp: f32) -> bool {
    b.fill_rect(Rect::new(0.0, 0.0, wp, hp), Rgba::WHITE);
    b.stroke_rect(
        Rect::new(0.375, 0.375, (wp - 0.75).max(0.0), (hp - 0.75).max(0.0)),
        Stroke::new(0.75),
        Rgba::rgb(0xD9, 0xD9, 0xD9),
    );
    true
}

/// Image media type from a part name.
impl ViewWorkbook {
    /// The charts anchored on the sheet at `index`, each drawn at its size on the grid of
    /// `layout` (the sheet's [`super::sheet_layout`]). A chart the renderer does not draw
    /// (see [`crate::chart`]) is a stand-in box naming it.
    pub fn sheet_charts(
        &self,
        index: usize,
        layout: &SheetLayout,
        fonts: &FontLibrary,
        locale: Locale,
    ) -> EResult<Vec<SheetChart>> {
        let Some(part) = self.sheets.get(index).and_then(|s| s.part.clone()) else {
            return Ok(Vec::new());
        };
        let mut archive = self.archive.clone();
        let sheet_rels = read_rels(&mut archive, &rels_part_of(&part))?;
        let Some(drawing_part) = sheet_rels
            .iter()
            .find(|r| r.ty.ends_with("/drawing"))
            .map(|r| r.target.clone())
        else {
            return Ok(Vec::new());
        };
        let Some(bytes) = read_part(&mut archive, &drawing_part)? else {
            return Ok(Vec::new());
        };
        let drawing = xml::parse(&bytes)?;
        let rels = read_rels(&mut archive, &rels_part_of(&drawing_part))?;
        let found = frames(&drawing.root, &rels);
        if found.is_empty() {
            return Ok(Vec::new());
        }
        let theme = match &self.theme_part {
            Some(p) => read_part(&mut archive, p)?
                .map(|b| WorkbookTheme::read(&b))
                .unwrap_or_default(),
            None => WorkbookTheme::default(),
        };
        // The grid as the canvas draws it, grown to hold every anchor.
        let mut grown = layout.clone();
        for f in &found {
            let end = f.to.unwrap_or(f.from);
            grown.last_row = Some(grown.last_row.unwrap_or(0).max(end.row));
            grown.last_col = Some(grown.last_col.unwrap_or(0).max(end.col));
        }
        let grid = grown.grid();
        let format = FormatOptions {
            date1904: self.date1904,
            locale,
        };
        let data = BookCells::new(self, index, locale, true);
        let mut out = Vec::new();
        let mut objects: Option<Option<ObjectPainter>> = None;
        for f in found {
            let x0 = grid.col_x(f.from.col) + f.from.dx;
            let y0 = grid.row_y(f.from.row) + f.from.dy;
            let (w, h) = match (f.to, f.ext) {
                (Some(t), _) => (grid.col_x(t.col) + t.dx - x0, grid.row_y(t.row) + t.dy - y0),
                (None, Some(e)) => e,
                (None, None) => continue,
            };
            // A straight line may have no width or no height.
            if !(w >= 0.0 && h >= 0.0 && w.max(h) >= 1.0 && w < 20_000.0 && h < 20_000.0) {
                continue;
            }
            let (w, h) = (w.max(1.0), h.max(1.0));
            let (wp, hp) = ((w * 0.75) as f32, (h * 0.75) as f32);
            let mut b = DisplayListBuilder::new(wp, hp);
            let rect = Rect::new(0.0, 0.0, wp, hp);
            let chart_part = match &f.what {
                What::Object(kind, index) => {
                    let Some(anchor) = drawing.root.els().nth(*index) else {
                        continue;
                    };
                    if objects.is_none() {
                        // A picture painter reads the package itself; a file that
                        // changed since opening paints no objects.
                        let bytes = self
                            .archive
                            .clone()
                            .into_inner()
                            .to_vec()
                            .unwrap_or_default();
                        objects = Some(ObjectPainter::new(bytes, self.theme_part.as_deref()));
                    }
                    let Some(painter) = objects.as_mut().and_then(Option::as_mut) else {
                        continue;
                    };
                    let Ok(Some(list)) =
                        painter.draw(fonts, &drawing_part, anchor, wp, hp, locale.tag())
                    else {
                        continue;
                    };
                    out.push(SheetChart {
                        id: f.id,
                        name: f.name,
                        from: f.from,
                        to: f.to,
                        width: w,
                        height: h,
                        kind,
                        anchor: f.anchor,
                        native: true,
                        list,
                    });
                    continue;
                }
                What::Metafile(label) => {
                    b.fill_rect(rect, Rgba::WHITE);
                    paint_stand_in(
                        &mut b,
                        fonts,
                        rect,
                        StandIn::Object,
                        Some(label),
                        locale.tag(),
                        "Excel",
                    );
                    out.push(SheetChart {
                        id: f.id,
                        name: f.name,
                        from: f.from,
                        to: f.to,
                        width: w,
                        height: h,
                        kind: "picture",
                        anchor: f.anchor,
                        native: false,
                        list: b.finish(),
                    });
                    continue;
                }
                What::Chart(part) => part.clone(),
            };
            let parsed = match read_part(&mut archive, &chart_part)? {
                Some(b) => chart::parse_xml(&b, &theme, Some(&data), &format),
                None => Err(ChartError::Malformed("missing chart part".into())),
            };
            let native = match &parsed {
                Ok(c) => {
                    let opts = DrawOptions {
                        background: Some(Rgba::WHITE),
                        border: Some(Rgba::rgb(0xD9, 0xD9, 0xD9)),
                        format,
                    };
                    chart::draw(&mut b, fonts, c, rect, &opts);
                    true
                }
                // A chart without data or without a plot (x2t keeps a `.xls` chart's frame
                // but drops what it cannot read): Excel shows its blank area, not a stand-in.
                Err(ChartError::Empty) => blank_chart(&mut b, wp, hp),
                Err(ChartError::Malformed(m)) if m == "no c:plotArea" => {
                    blank_chart(&mut b, wp, hp)
                }
                Err(_) => {
                    let title = read_part(&mut archive, &chart_part)
                        .ok()
                        .flatten()
                        .and_then(|b| xml::parse(&b).ok())
                        .and_then(|d| crate::pptx_layout::stand_in::chart_title(&d.root))
                        .or_else(|| Some(f.name.clone()).filter(|n| !n.trim().is_empty()));
                    b.fill_rect(rect, Rgba::WHITE);
                    paint_stand_in(
                        &mut b,
                        fonts,
                        rect,
                        StandIn::Chart,
                        title.as_deref(),
                        locale.tag(),
                        "Excel",
                    );
                    false
                }
            };
            out.push(SheetChart {
                id: f.id,
                name: f.name,
                from: f.from,
                to: f.to,
                width: w,
                height: h,
                kind: "chart",
                anchor: f.anchor,
                native,
                list: b.finish(),
            });
        }
        Ok(out)
    }
}
