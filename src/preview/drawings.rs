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
use crate::xlsx::view::{CellPoint, SheetLayout, ViewWorkbook};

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
}

/// The drawings of a visible sheet ([`Document::sheet_drawings`]).
#[non_exhaustive]
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SheetDrawings {
    /// In the drawing part's order (paint order).
    pub drawings: Vec<SheetDrawing>,
    /// The distinct fonts the drawings' glyph runs use. Register each with
    /// [`Document::font_data`] as for pages ([`FontUse`]).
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
    fonts: Vec<FontJson<'a>>,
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
    ambd: String,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct FontJson<'a> {
    family: &'a str,
    weight: u16,
    italic: bool,
    synthetic_bold: bool,
    synthetic_italic: bool,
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
        .sheet_charts(tab, layout, lib, locale)
        .map_err(package_error)?;
    if guard::expired() {
        return Err(Error::Timeout);
    }
    let mut fonts: Vec<FontUse> = Vec::new();
    let mut drawings = Vec::with_capacity(charts.len());
    for c in charts {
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
                ambd: base64(&d.ambd),
            })
            .collect(),
        fonts: drawings
            .fonts
            .iter()
            .map(|f| FontJson {
                family: &f.family,
                weight: f.weight,
                italic: f.italic,
                synthetic_bold: f.synthetic_bold,
                synthetic_italic: f.synthetic_italic,
            })
            .collect(),
    };
    let json = serde_json::to_string(&json).map_err(|e| Error::Corrupt(e.to_string()))?;
    Ok(KeptDrawings {
        locale,
        drawings,
        json,
    })
}

/// Standard base64 with padding (RFC 4648), as `atob` reads it.
pub(super) fn base64(bytes: &[u8]) -> String {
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
    /// "to", "width", "height", "native", "ambd"}], "fonts": [{"family", "weight", "italic",
    /// "syntheticBold", "syntheticItalic"}]}`, with `ambd` the AMBD bytes in standard base64
    /// and `to` null for a one-cell or absolute anchor. Kept with the drawings.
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
