//! What a workbook grid paints above its cells: the charts, pictures and shapes anchored on
//! a visible sheet ([`Document::sheet_drawings`]), each drawn by the crate into an AMBD
//! display list at its size on the sheet's grid, with its cell anchor. The drawings are those
//! of [`crate::xlsx::view::ViewWorkbook::sheet_charts`] (at most
//! [`crate::xlsx::view::MAX_SHEET_CHARTS`] per sheet).

use std::sync::Arc;

use super::display::fonts_used;
use super::grid_cache::stopped;
use super::grid_read::{tab_of, Need};
use super::render::package_error;
use super::{guard, Document, Error, FontUse};
use crate::numfmt::Locale;
use crate::text::FontLibrary;
use crate::xlsx::view::{CellPoint, ChartSummary, DrawingLink, SheetLayout, ViewWorkbook};

/// What a drawing is.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DrawingKind {
    /// A chart frame.
    Chart,
    /// A picture (a metafile the crate does not draw is a stand-in box, not native).
    Picture,
    /// A text box, line, group or other drawing object.
    Shape,
}

impl DrawingKind {
    /// `chart`, `picture` or `shape`, as the JSON writes it.
    pub fn as_str(self) -> &'static str {
        match self {
            DrawingKind::Chart => "chart",
            DrawingKind::Picture => "picture",
            DrawingKind::Shape => "shape",
        }
    }

    fn of(kind: &str) -> DrawingKind {
        match kind {
            "picture" => DrawingKind::Picture,
            "shape" => DrawingKind::Shape,
            _ => DrawingKind::Chart,
        }
    }
}

/// One drawing anchored on a sheet, ready to paint over the grid.
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq)]
pub struct SheetDrawing {
    /// The object's id in the sheet's drawing part (`xdr:cNvPr/@id`).
    pub id: u32,
    /// The object's name.
    pub name: String,
    /// Chart, picture or shape.
    pub kind: DrawingKind,
    /// Top-left corner: a cell plus an offset into it in CSS pixels (an absolute anchor is
    /// row 0, column 0 plus its position).
    pub from: CellPoint,
    /// Bottom-right corner of a two-cell anchor.
    pub to: Option<CellPoint>,
    /// Width in CSS pixels at the sheet's column widths (zoom 1).
    pub width: f64,
    /// Height in CSS pixels at the sheet's row heights (zoom 1).
    pub height: f64,
    /// Drawn natively; false for a stand-in box of something the crate does not draw.
    pub native: bool,
    /// The drawing as AMBD bytes ([`crate::display::codec::encode`], as
    /// [`super::PageDisplay::ambd`]), in points: `width` × 0.75 by `height` × 0.75.
    pub ambd: Vec<u8>,
    /// Index of the anchor among the sheet's drawing part's elements: what the chart edit
    /// ops and `move_drawing` name the object by.
    pub anchor: u32,
    /// A chart's title, type, legend, axis titles and series ranges in the vocabulary of
    /// the chart edit ops ([`ChartSummary`]); `None` for pictures and shapes, and for a
    /// chart whose part is missing.
    pub chart: Option<ChartSummary>,
    /// The object's link (`a:hlinkClick`): a web address or a place in the workbook a click
    /// follows ([`DrawingLink`]); `None` without one.
    pub link: Option<DrawingLink>,
}

/// The drawings of a visible sheet ([`Document::sheet_drawings`]).
#[non_exhaustive]
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SheetDrawings {
    /// In the drawing part's order (paint order).
    pub drawings: Vec<SheetDrawing>,
    /// The distinct fonts the drawings' glyph runs use. Register each with
    /// [`Document::font_data`] as for pages ([`FontUse`]); the JSON's `fonts` entries
    /// deserialise back into these.
    pub fonts: Vec<FontUse>,
}

/// A sheet's drawings with their JSON and the locale they were drawn in.
pub(super) struct KeptDrawings {
    pub locale: Locale,
    pub drawings: SheetDrawings,
    pub json: String,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct DrawingsJson<'a> {
    sheet_index: u32,
    drawings: Vec<DrawingJson<'a>>,
    fonts: &'a [FontUse],
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct DrawingJson<'a> {
    id: u32,
    name: &'a str,
    kind: &'static str,
    from: CellPoint,
    to: Option<CellPoint>,
    width: f64,
    height: f64,
    native: bool,
    anchor: u32,
    ambd: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    chart: Option<&'a ChartSummary>,
    #[serde(skip_serializing_if = "Option::is_none")]
    link: Option<&'a DrawingLink>,
}

/// The drawings of tab `tab` (visible sheet `sheet`) of `wb` on the grid of `layout`, drawn
/// in `locale` with `lib`.
pub(super) fn drawings_of(
    wb: &ViewWorkbook,
    tab: usize,
    sheet: usize,
    layout: &SheetLayout,
    lib: &FontLibrary,
    locale: Locale,
) -> Result<KeptDrawings, Error> {
    if guard::expired() {
        return Err(Error::Timeout);
    }
    let charts = wb
        .sheet_drawn_objects(tab, layout, lib, locale)
        .map_err(package_error)?;
    if guard::expired() {
        return Err(Error::Timeout);
    }
    let mut fonts: Vec<FontUse> = Vec::new();
    let mut drawings = Vec::with_capacity(charts.len());
    for (c, chart, link) in charts {
        for f in fonts_used(&c.list, lib) {
            let same =
                |u: &FontUse| (&u.family, u.weight, u.italic) == (&f.family, f.weight, f.italic);
            if !fonts.iter().any(same) {
                fonts.push(f);
            }
        }
        drawings.push(SheetDrawing {
            id: c.id,
            name: c.name,
            kind: DrawingKind::of(c.kind),
            from: c.from,
            to: c.to,
            width: c.width,
            height: c.height,
            native: c.native,
            ambd: crate::display::codec::encode(&c.list),
            anchor: c.anchor,
            chart: chart.filter(|_| c.kind == "chart"),
            link,
        });
    }
    let drawings = SheetDrawings { drawings, fonts };
    let json = DrawingsJson {
        sheet_index: u32::try_from(sheet).unwrap_or(u32::MAX),
        drawings: drawings
            .drawings
            .iter()
            .map(|d| DrawingJson {
                id: d.id,
                name: &d.name,
                kind: d.kind.as_str(),
                from: d.from,
                to: d.to,
                width: d.width,
                height: d.height,
                native: d.native,
                anchor: d.anchor,
                ambd: base64(&d.ambd),
                chart: d.chart.as_ref(),
                link: d.link.as_ref(),
            })
            .collect(),
        fonts: &drawings.fonts,
    };
    let json = serde_json::to_string(&json).map_err(|e| Error::Corrupt(e.to_string()))?;
    Ok(KeptDrawings {
        locale,
        drawings,
        json,
    })
}

/// Standard base64 with padding (RFC 4648), as `atob` reads it.
pub(crate) fn base64(bytes: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            chunk.get(1).copied().unwrap_or(0),
            chunk.get(2).copied().unwrap_or(0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(ABC[((n >> (18 - 6 * i)) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

impl Document {
    /// The charts, pictures and shapes anchored on visible worksheet `sheet`, each drawn
    /// into an AMBD display list at its size on the sheet's exact grid, with its cell anchor,
    /// for a grid to paint above its cells (they scroll with the cells under them). Drawn in
    /// [`Document::locale`] with this document's [`FontLibrary`]; register
    /// [`SheetDrawings::fonts`] with [`Document::font_data`]. A sheet without a drawing part
    /// has none.
    ///
    /// Anchors need the exact row heights and column widths, so this reads the whole sheet
    /// first if only its head is read (as [`Document::sheet_complete`]). The answer is kept
    /// per sheet until [`Document::set_locale`] changes the locale, so asking again
    /// (switching back to the tab) takes microseconds; [`Document::prefetch_layouts`] fills
    /// it too. Honours the limits, the deadline and the [`super::Cancel`] token.
    /// [`Error::OutOfRange`] past the last visible sheet, [`Error::Unsupported`] for a file
    /// that is not a workbook.
    pub fn sheet_drawings(&mut self, sheet: usize) -> Result<SheetDrawings, Error> {
        Ok(self.drawings_entry(sheet)?.drawings.clone())
    }

    /// [`Document::sheet_drawings`] as JSON (camelCase) for a webview grid:
    /// `{"sheetIndex", "drawings": [{"id", "name", "kind", "from": {"row", "col", "dx", "dy"},
    /// "to", "width", "height", "native", "anchor", "ambd", "chart", "link"}], "fonts": [{"family",
    /// "weight", "italic", "syntheticBold", "syntheticItalic", "face"}]}`, with `ambd` the
    /// AMBD bytes in standard base64 and `to` null for a one-cell or absolute anchor. Kept
    /// with the drawings.
    ///
    /// `anchor` is [`SheetDrawing::anchor`], the index the chart edit ops take. A chart
    /// carries `chart`, its [`ChartSummary`] (absent on pictures and shapes):
    /// `{"title", "type", "legend", "axisTitles": {"category", "value"}, "series": [{"name",
    /// "nameRef", "categories", "values"}]}`, each field in the form the op that sets it
    /// takes (`type` is `other` for a chart `set_chart_type` has no name for).
    ///
    /// An object with a link (`a:hlinkClick`) carries `link`, a serialised [`DrawingLink`]:
    /// `{"url"}` for an external target, or `{"location", "place": {"sheet", "cell"}}` for a
    /// place in the workbook (`place` absent when the location is not a cell reference, such
    /// as a defined name that names no single range), each with an optional `"tooltip"`. A
    /// click follows it; the host decides what a hidden or missing sheet does.
    ///
    /// Each `fonts` entry is a serialised [`FontUse`] and is its own handle for
    /// [`Document::font_data`]: deserialise the entry (`serde_json::from_value::<FontUse>`)
    /// and pass it, with no second call to [`Document::sheet_drawings`]. `face` (added in
    /// 0.9.0) is the face's index in this document's font library.
    pub fn sheet_drawings_json(&mut self, sheet: usize) -> Result<String, Error> {
        Ok(self.drawings_entry(sheet)?.json.clone())
    }

    fn drawings_entry(&mut self, sheet: usize) -> Result<Arc<KeptDrawings>, Error> {
        if let Some(kept) = self.grid.drawings(sheet, self.locale) {
            stopped(&self.limits)?;
            return Ok(kept);
        }
        let layout = self.whole_layout(sheet)?;
        let (lib, locale) = (self.fonts.clone(), self.locale);
        let kept = self.with_sheet(sheet, Need::Whole, |book, _, _, _| {
            let tab = tab_of(book, sheet)?;
            drawings_of(book, tab, sheet, &layout.grid.layout, &lib, locale)
        })?;
        Ok(self.grid.keep_drawings(sheet, kept))
    }
}
