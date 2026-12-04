//! Table and pivot table styles on the grid (X2P-F3).
//!
//! A worksheet's tables (`tableStyleInfo`) and pivot tables (`pivotTableStyleInfo`) become
//! [`StyleArea`]s. For a cell inside one, [`StyleArea::layer`] stacks the style's elements in
//! Excel's order — whole table < column stripes < row stripes < first/last column < header
//! row < total row — and [`under`] puts the result beneath the cell's own format: an explicit
//! fill, font colour or border edge of the cell wins, as in Excel.
//!
//! Styles come from the workbook's `tableStyles` (custom, by `dxfId`) or from the built-in
//! definitions in [`preset`].

mod pivot;
pub mod preset;

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use crate::verifier::xml::{parse, El};
use serde::{Deserialize, Serialize};

use crate::color::Rgba;
use crate::xlsx::style_table::{CellStyle, DiffFont, Edge, Fill, Pattern, StyleTable};
use crate::xlsx::view::{CellValue, TileCell, ViewSheet};

pub use pivot::parse_pivot_area;

/// A `tableStyleElement` type the grid draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Element {
    /// The whole range.
    WholeTable,
    /// Odd column bands.
    FirstColumnStripe,
    /// Even column bands.
    SecondColumnStripe,
    /// Odd row bands of the data rows.
    FirstRowStripe,
    /// Even row bands.
    SecondRowStripe,
    /// The first column (pivot: the row headers).
    FirstColumn,
    /// The last column (pivot: the grand total column).
    LastColumn,
    /// Pivot subtotal rows.
    FirstSubtotalRow,
    /// Pivot rows of an outer row field's items.
    FirstRowSubheading,
    /// The header rows.
    HeaderRow,
    /// The totals rows (pivot: the grand total row).
    TotalRow,
}

impl Element {
    fn parse(t: &str) -> Option<Element> {
        use Element::*;
        Some(match t {
            "wholeTable" => WholeTable,
            "firstColumnStripe" => FirstColumnStripe,
            "secondColumnStripe" => SecondColumnStripe,
            "firstRowStripe" => FirstRowStripe,
            "secondRowStripe" => SecondRowStripe,
            "firstColumn" => FirstColumn,
            "lastColumn" => LastColumn,
            "firstSubtotalRow" => FirstSubtotalRow,
            "firstRowSubheading" => FirstRowSubheading,
            "headerRow" => HeaderRow,
            "totalRow" => TotalRow,
            _ => return None,
        })
    }
}

/// The format of one element: font changes, a fill and the edges of its region (left,
/// right, top, bottom, then the inner vertical and horizontal lines).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ElementStyle {
    /// Font changes.
    pub font: DiffFont,
    /// The fill, if the element sets one.
    pub fill: Option<Fill>,
    /// Left, right, top, bottom, vertical, horizontal.
    pub edges: [Option<Edge>; 6],
}

/// A custom table style of `styles.xml` (`<tableStyle>`): elements by differential format.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomStyle {
    /// The style name tables refer to.
    pub name: String,
    /// Element, `dxfId` and band size.
    pub elements: Vec<(Element, u32, u32)>,
}

/// Parses the `<tableStyles>` of `styles.xml`: the custom styles and `defaultTableStyle`.
pub fn parse_custom_styles(root: &El) -> (Vec<CustomStyle>, Option<String>) {
    let Some(ts) = root.child("tableStyles") else {
        return (Vec::new(), None);
    };
    let styles = ts
        .els()
        .filter(|e| e.local() == "tableStyle")
        .filter_map(|t| {
            Some(CustomStyle {
                name: t.get("name")?.to_string(),
                elements: t
                    .els()
                    .filter_map(|e| {
                        let el = Element::parse(e.get("type")?)?;
                        let dxf = e.get("dxfId")?.parse().ok()?;
                        let size = e.get("size").and_then(|s| s.parse().ok()).unwrap_or(1);
                        Some((el, dxf, size))
                    })
                    .collect(),
            })
        })
        .collect();
    (styles, ts.get("defaultTableStyle").map(String::from))
}

/// The resolved elements of style `name`: a custom style of the workbook, else a built-in.
pub fn resolve_style(table: &StyleTable, name: &str) -> Vec<(Element, ElementStyle, u32)> {
    if let Some(c) = table.table_styles.iter().find(|c| c.name == name) {
        return c
            .elements
            .iter()
            .filter_map(|&(el, dxf, size)| {
                let d = table.dxfs.get(dxf as usize)?;
                let b = d.border.unwrap_or_default();
                let some = |e: Edge| (e.style != Default::default()).then_some(e);
                let style = ElementStyle {
                    font: d.font.clone(),
                    fill: d.fill.clone(),
                    edges: [
                        some(b.left),
                        some(b.right),
                        some(b.top),
                        some(b.bottom),
                        None,
                        None,
                    ],
                };
                Some((el, style, size.max(1)))
            })
            .collect();
    }
    preset::builtin(name, &table.theme)
        .unwrap_or_default()
        .into_iter()
        .map(|(e, s)| (e, s, 1))
        .collect()
}

/// A styled table or pivot table on a sheet, 0-based inclusive coordinates.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StyleArea {
    /// The table style name.
    pub style: String,
    /// First row, first column, last row, last column.
    pub range: [u32; 4],
    /// Header rows at the top.
    pub header_rows: u32,
    /// Totals rows at the bottom.
    pub total_rows: u32,
    /// Row header columns at the left that carry `FirstColumn` (tables: 1).
    pub first_cols: u32,
    /// `showFirstColumn` (pivot: `showRowHeaders`).
    pub first_column: bool,
    /// `showLastColumn` (pivot: a grand total column is shown).
    pub last_column: bool,
    /// `showRowStripes`.
    pub row_stripes: bool,
    /// `showColumnStripes`.
    pub col_stripes: bool,
    /// Pivot: data rows (0-based, sheet) that are subtotals.
    pub subtotal_rows: Vec<u32>,
    /// Pivot: data rows that hold an outer row field's item.
    pub subheading_rows: Vec<u32>,
}

/// What [`StyleArea::layer`] puts beneath a cell.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Layer {
    /// Font changes.
    pub font: DiffFont,
    /// The fill.
    pub fill: Option<Fill>,
    /// Left, right, top, bottom.
    pub border: [Option<Edge>; 4],
}

impl StyleArea {
    /// True when the 0-based cell lies in the area.
    pub fn contains(&self, row: u32, col: u32) -> bool {
        let [r0, c0, r1, c1] = self.range;
        (r0..=r1).contains(&row) && (c0..=c1).contains(&col)
    }

    /// Parses a table part (`xl/tables/tableN.xml`). A table without a style name has no
    /// style, as in Excel (`defaultTableStyle` is only for new tables).
    pub fn parse_table(xml: &[u8]) -> Option<StyleArea> {
        let doc = parse(xml).ok()?;
        let t = &doc.root;
        let range = range_of(t.get("ref")?)?;
        let info = t.child("tableStyleInfo");
        let style = info.and_then(|i| i.get("name")).map(String::from)?;
        let flag = |a: &str| info.and_then(|i| i.get(a)).is_some_and(truthy);
        let count = |a: &str, def: u32| t.get(a).and_then(|v| v.parse().ok()).unwrap_or(def);
        Some(StyleArea {
            style,
            range,
            header_rows: count("headerRowCount", 1),
            total_rows: count("totalsRowCount", 0),
            first_cols: 1,
            first_column: flag("showFirstColumn"),
            last_column: flag("showLastColumn"),
            row_stripes: flag("showRowStripes"),
            col_stripes: flag("showColumnStripes"),
            ..Default::default()
        })
    }

    /// The elements over the 0-based cell, lowest precedence first, each with its region.
    fn elements(
        &self,
        row: u32,
        col: u32,
        sizes: &dyn Fn(Element) -> u32,
    ) -> Vec<(Element, [u32; 4])> {
        use Element::*;
        let [r0, c0, r1, c1] = self.range;
        let data0 = r0 + self.header_rows;
        let data1 = r1.saturating_sub(self.total_rows);
        let mut out = vec![(WholeTable, self.range)];
        let in_data = row >= data0 && row <= data1 && data0 <= data1;
        if self.col_stripes && in_data {
            let n = sizes(FirstColumnStripe) + sizes(SecondColumnStripe);
            let at = (col - c0) % n.max(1);
            let first = at < sizes(FirstColumnStripe);
            let start = col - at + if first { 0 } else { sizes(FirstColumnStripe) };
            let end = (if first {
                start + sizes(FirstColumnStripe)
            } else {
                col - at + n
            }) - 1;
            let el = if first {
                FirstColumnStripe
            } else {
                SecondColumnStripe
            };
            out.push((el, [data0, start, data1, end.min(c1)]));
        }
        if self.row_stripes && in_data {
            let n = sizes(FirstRowStripe) + sizes(SecondRowStripe);
            let at = (row - data0) % n.max(1);
            let first = at < sizes(FirstRowStripe);
            let start = row - at + if first { 0 } else { sizes(FirstRowStripe) };
            let end = (if first {
                start + sizes(FirstRowStripe)
            } else {
                row - at + n
            }) - 1;
            let el = if first {
                FirstRowStripe
            } else {
                SecondRowStripe
            };
            out.push((el, [start, c0, end.min(data1), c1]));
        }
        if self.subheading_rows.contains(&row) {
            out.push((FirstRowSubheading, [row, c0, row, c1]));
        }
        if self.subtotal_rows.contains(&row) {
            out.push((FirstSubtotalRow, [row, c0, row, c1]));
        }
        let first1 = c0 + self.first_cols.max(1) - 1;
        if self.first_column && col <= first1 {
            out.push((FirstColumn, [r0, c0, r1, first1]));
        }
        if self.last_column && col == c1 {
            out.push((LastColumn, [r0, c1, r1, c1]));
        }
        if self.header_rows > 0 && row < data0 {
            out.push((HeaderRow, [r0, c0, data0 - 1, c1]));
        }
        if self.total_rows > 0 && row > data1 {
            out.push((TotalRow, [data1 + 1, c0, r1, c1]));
        }
        out
    }

    /// The style layer beneath the 0-based cell (`None` outside the area or when the style
    /// is unknown).
    pub fn layer(&self, table: &StyleTable, row: u32, col: u32) -> Option<Layer> {
        if !self.contains(row, col) {
            return None;
        }
        let styles = resolve_style(table, &self.style);
        if styles.is_empty() {
            return None;
        }
        let size = |el: Element| styles.iter().find(|(e, ..)| *e == el).map_or(1, |s| s.2);
        let mut layer = Layer::default();
        for (el, [ra, ca, rb, cb]) in self.elements(row, col, &size) {
            let Some((_, s, _)) = styles.iter().find(|(e, ..)| *e == el) else {
                continue;
            };
            merge_font(&mut layer.font, &s.font);
            if s.fill.is_some() {
                layer.fill = s.fill.clone();
            }
            let [l, r, t, b, v, h] = s.edges;
            let pick = |outer: bool, edge: Option<Edge>, inner: Option<Edge>| {
                if outer {
                    edge
                } else {
                    inner
                }
            };
            for (i, e) in [
                pick(col == ca, l, v),
                pick(col == cb, r, v),
                pick(row == ra, t, h),
                pick(row == rb, b, h),
            ]
            .into_iter()
            .enumerate()
            {
                if e.is_some() {
                    layer.border[i] = e;
                }
            }
        }
        Some(layer)
    }
}

fn merge_font(dst: &mut DiffFont, src: &DiffFont) {
    if src.bold.is_some() {
        dst.bold = src.bold;
    }
    if src.italic.is_some() {
        dst.italic = src.italic;
    }
    if src.underline.is_some() {
        dst.underline = src.underline;
    }
    if src.strike.is_some() {
        dst.strike = src.strike;
    }
    if src.color.is_some() {
        dst.color = src.color;
    }
}

/// `style` with `layer` beneath it: the layer shows where the cell sets nothing itself. A
/// font colour equal to the Normal style's (`normal_color`) is not the cell's own.
pub fn under(style: &CellStyle, layer: &Layer, normal_color: Option<Rgba>) -> CellStyle {
    let mut s = style.clone();
    if s.fill.pattern == Pattern::None {
        if let Some(f) = &layer.fill {
            s.fill = f.clone();
        }
    }
    let f = &layer.font;
    if f.color.is_some() && s.font.color == normal_color {
        s.font.color = f.color;
    }
    if f.bold == Some(true) {
        s.font.bold = true;
    }
    if f.italic == Some(true) {
        s.font.italic = true;
    }
    if f.strike == Some(true) {
        s.font.strike = true;
    }
    if let (Some(u), crate::xlsx::style_table::Underline::None) = (f.underline, s.font.underline) {
        s.font.underline = u;
    }
    let b = &mut s.border;
    for (dst, src) in [&mut b.left, &mut b.right, &mut b.top, &mut b.bottom]
        .into_iter()
        .zip(layer.border)
    {
        if dst.style == Default::default() {
            if let Some(e) = src {
                *dst = e;
            }
        }
    }
    s
}

/// The cells of the window, row-major, plus empty cells the file does not store but Excel
/// paints: under a row format (`customFormat`) or column format whose style draws a fill or a
/// border, and at every position of a styled area (a table style paints empty cells too).
pub fn with_area_cells<'a>(
    sheet: &'a ViewSheet,
    table: &StyleTable,
    rows: Range<u32>,
    cols: Range<u32>,
) -> Vec<TileCell<'a>> {
    let mut cells: Vec<TileCell<'a>> = sheet.cells_in(rows.clone(), cols.clone()).collect();
    let mut seen: HashSet<(u32, u32)> = HashSet::new();
    let before = cells.len();
    let defaults = DefaultStyles::new(sheet, table, &rows, &cols);
    let mut add = |cells: &mut Vec<TileCell<'a>>, row: u32, col: u32, style: u32| {
        if seen.is_empty() {
            seen.extend(cells.iter().map(|c| (c.row, c.col)));
        }
        if seen.insert((row, col)) {
            cells.push(TileCell {
                row,
                col,
                style,
                value: CellValue::Empty,
                formula: None,
            });
        }
    };
    if defaults.any() && rows.len() as u64 * cols.len() as u64 <= MAX_AREA_CELLS {
        for row in rows.clone() {
            for col in cols.clone() {
                if let Some(style) = defaults.drawing(row, col) {
                    add(&mut cells, row, col, style);
                }
            }
        }
    }
    for a in sheet.style_areas() {
        let [r0, c0, r1, c1] = a.range;
        let (ra, rb) = (r0.max(rows.start), (r1 + 1).min(rows.end));
        let (ca, cb) = (c0.max(cols.start), (c1 + 1).min(cols.end));
        if ra >= rb || ca >= cb || (rb - ra) as u64 * (cb - ca) as u64 > MAX_AREA_CELLS {
            continue;
        }
        for row in ra..rb {
            for col in ca..cb {
                add(&mut cells, row, col, defaults.style(row, col).unwrap_or(0));
            }
        }
    }
    if cells.len() > before {
        cells.sort_by_key(|c| (c.row, c.col));
    }
    cells
}

/// Row and column formats of a window: the style an empty cell takes (the row's first).
struct DefaultStyles {
    rows: HashMap<u32, u32>,
    cols: Vec<(u32, u32, u32)>,
    draws: HashSet<u32>,
}

impl DefaultStyles {
    fn new(sheet: &ViewSheet, table: &StyleTable, rows: &Range<u32>, cols: &Range<u32>) -> Self {
        let row_styles: HashMap<u32, u32> = sheet
            .row_metas()
            .iter()
            .filter(|(r, _)| rows.contains(r))
            .filter_map(|(r, m)| Some((*r, m.style?)))
            .collect();
        let col_styles: Vec<(u32, u32, u32)> = sheet
            .col_spans()
            .iter()
            .filter(|s| s.max >= cols.start && s.min < cols.end)
            .filter_map(|s| Some((s.min, s.max, s.style?)))
            .collect();
        let draws = row_styles
            .values()
            .chain(col_styles.iter().map(|c| &c.2))
            .copied()
            .filter(|&xf| table.style(xf).draws())
            .collect();
        DefaultStyles {
            rows: row_styles,
            cols: col_styles,
            draws,
        }
    }

    fn any(&self) -> bool {
        !self.draws.is_empty()
    }

    fn style(&self, row: u32, col: u32) -> Option<u32> {
        self.rows.get(&row).copied().or_else(|| {
            self.cols
                .iter()
                .find(|(a, b, _)| (*a..=*b).contains(&col))
                .map(|c| c.2)
        })
    }

    /// The default style at (row, col) when it draws something.
    fn drawing(&self, row: u32, col: u32) -> Option<u32> {
        self.style(row, col).filter(|s| self.draws.contains(s))
    }
}

/// Most empty cells one area adds to a tile window.
const MAX_AREA_CELLS: u64 = 1 << 20;

fn truthy(v: &str) -> bool {
    v == "1" || v.eq_ignore_ascii_case("true")
}

/// `A1:D9` as 0-based first row, first column, last row, last column.
fn range_of(a1: &str) -> Option<[u32; 4]> {
    let (a, b) = a1.split_once(':').unwrap_or((a1, a1));
    let a = crate::verifier::refs::parse_cell(a)?;
    let b = crate::verifier::refs::parse_cell(b)?;
    Some([
        a.row.min(b.row),
        a.col.min(b.col),
        a.row.max(b.row),
        a.col.max(b.col),
    ])
}

#[cfg(test)]
mod tests;
