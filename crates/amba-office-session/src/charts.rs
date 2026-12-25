//! The charts, pictures and shapes over a sheet, drawn for the grid to paint above its cells.

use std::collections::HashMap;

use amba_office::numfmt::Locale;
use amba_office::text::FontLibrary;
use amba_office::xlsx::view::{sheet_layout, CellPoint, ChartSummary, DrawingLink, ViewWorkbook};
use base64::Engine;

use crate::sheet::unreadable;
use crate::SessionError;

/// One chart, picture or shape as the grid paints it.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct SheetChart {
    /// Its id in the sheet's drawing.
    pub id: u32,
    /// Its name in the sheet's drawing.
    pub name: String,
    /// Where its top left corner is.
    pub from: CellPoint,
    /// Where its bottom right corner is, when it is tied to a cell.
    pub to: Option<CellPoint>,
    /// Width, CSS pixels.
    pub width: f64,
    /// Height, CSS pixels.
    pub height: f64,
    /// `chart`, `picture` or `shape` (a text box, line, group or other drawing object).
    pub kind: &'static str,
    /// The place of its anchor in the sheet's drawing, from 0. Edits name the object by it.
    pub anchor: u32,
    /// Drawn natively; false for a stand-in of a type the renderer does not draw.
    pub native: bool,
    /// The drawing, encoded by [`amba_office::display::encode`], in base64.
    pub list: String,
    /// What a chart is set to, in the chart edit ops' words; left out on pictures and shapes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chart: Option<ChartSummary>,
    /// The object's link: a web address, or a place in the workbook; left out when it has none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub link: Option<DrawingLink>,
}

/// The charts of a sheet. Serializes to the JSON that `amba-office-render` reads.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct SheetCharts {
    /// In the order of the sheet's drawing.
    pub charts: Vec<SheetChart>,
}

pub(crate) fn draw(
    wb: &ViewWorkbook,
    index: usize,
    fonts: &FontLibrary,
    locale: Locale,
) -> Result<SheetCharts, SessionError> {
    let sheet = wb.sheet_at(index).map_err(unreadable)?;
    let charts = wb
        .sheet_charts_with_summaries(index, &sheet_layout(&sheet), fonts, locale)
        .map_err(unreadable)?;
    let links = wb.sheet_drawing_links(index).map_err(unreadable)?;
    let mut links: HashMap<u32, DrawingLink> = links.into_iter().collect();
    Ok(SheetCharts {
        charts: charts
            .into_iter()
            .map(|(c, chart)| SheetChart {
                id: c.id,
                name: c.name,
                from: c.from,
                to: c.to,
                width: c.width,
                height: c.height,
                kind: c.kind,
                anchor: c.anchor,
                native: c.native,
                list: base64::engine::general_purpose::STANDARD
                    .encode(amba_office::display::encode(&c.list)),
                link: links.remove(&c.anchor),
                chart,
            })
            .collect(),
    })
}
