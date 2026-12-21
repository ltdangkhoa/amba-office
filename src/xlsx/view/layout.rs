//! Whole-sheet geometry for virtualised viewers.
//!
//! A canvas grid scrolls the whole sheet, so before it asks for any tile it needs the size
//! of every row and column: [`sheet_layout`] returns the sheet defaults plus only the rows and
//! columns that differ from them, as runs of equal size, together with the extent of the
//! content, the frozen pane, the merges and the gridline flag. Tiles
//! ([`super::super::tile_codec`]) then carry cells and styles only for what is on screen.

use super::sheet::{CellRange, Frozen, ViewSheet};

/// Consecutive rows (or columns) `first..=last`, 0-based, sharing one size and visibility.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AxisRun {
    /// First row or column of the run, 0-based.
    pub first: u32,
    /// Last row or column of the run, 0-based inclusive.
    pub last: u32,
    /// Points for rows, characters for columns.
    pub size: f64,
    /// The rows or columns are hidden (their `size` is kept).
    pub hidden: bool,
}

/// Geometry of a worksheet for a viewer.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SheetLayout {
    /// Last row holding a value, a formula, a visible fill or border, a merge or a frozen
    /// pane edge (0-based); `None` for an empty sheet. Empty cells that only carry a style
    /// drawing nothing are left out, whatever `<dimension>` says.
    pub last_row: Option<u32>,
    /// Last column likewise, 0-based; `None` for an empty sheet.
    pub last_col: Option<u32>,
    /// Points: `sheetFormatPr defaultRowHeight` or the default font's line height. Rows Excel
    /// sizes automatically for larger fonts or wrapped text come as runs.
    pub default_row_height: f64,
    /// Stored width (characters, padding included; see [`super::col_width_px`]).
    pub default_col_width: f64,
    /// The default column in pixels at 100 %, from the crate's column rule, so
    /// viewers do not convert [`Self::default_col_width`] themselves.
    pub default_col_width_px: u32,
    /// Maximum digit width of the workbook's Normal font in pixels: the unit of column widths
    /// (`px = trunc(((256 × width + trunc(128 / mdw)) / 256) × mdw)`, X2P-F12).
    pub max_digit_width: f64,
    /// Rows without a run are hidden (`zeroHeight`).
    pub rows_hidden_by_default: bool,
    /// Rows whose height or visibility differ from the default, ascending.
    pub rows: Vec<AxisRun>,
    /// Columns whose width or visibility differ from the default, ascending.
    pub cols: Vec<AxisRun>,
    /// The frozen pane; `None` when nothing is frozen.
    pub frozen: Option<Frozen>,
    /// `sheetView showGridLines` (`true` when absent).
    pub show_grid_lines: bool,
    /// The zoom the sheet was saved with, percent (`sheetView zoomScale`); `None`: 100 %.
    pub zoom: Option<u32>,
    /// Every merged range of the sheet, 0-based.
    pub merges: Vec<CellRange>,
}

/// An Excel table (ListObject) of a sheet as a grid sees it: where it is, which of its rows are
/// the header and the totals, and its column names. Read with the sheet
/// ([`super::ViewSheet::tables`]); the layout JSON of `Document::sheet_layout_json` (preview)
/// carries the sheet's tables as `tables`.
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LayoutTable {
    /// The display name formulas use (`Table1`).
    pub name: String,
    /// The whole table, header and totals rows included, 0-based.
    pub range: CellRange,
    /// Header rows at the top (0 or 1).
    pub header_rows: u32,
    /// Totals rows at the bottom (0 or 1).
    pub totals_rows: u32,
    /// The column names, left to right (`tableColumn name`).
    pub columns: Vec<String>,
    /// The table shows its filter buttons on its header row (it has an `autoFilter`).
    pub auto_filter: bool,
    /// The sheet columns (0-based) whose filter has a criterion (a funnel button); JSON
    /// `filteredCols`, left out when empty.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub filtered_cols: Vec<u32>,
    /// The Table Style Options of its `tableStyleInfo`; JSON `styleOptions`, left out when the
    /// table has no `tableStyleInfo`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub style_options: Option<LayoutTableStyleOptions>,
}

/// The Table Style Options of a [`LayoutTable`] (its `tableStyleInfo` flags).
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LayoutTableStyleOptions {
    /// Banded rows (`showRowStripes`).
    pub banded_rows: bool,
    /// Banded columns (`showColumnStripes`).
    pub banded_columns: bool,
    /// First column (`showFirstColumn`).
    pub first_column: bool,
    /// Last column (`showLastColumn`).
    pub last_column: bool,
}

impl LayoutTable {
    /// The table part's XML (`xl/tables/tableN.xml`) read as a [`LayoutTable`]; `None` without
    /// a name or a valid `ref`.
    pub fn parse(xml: &[u8]) -> Option<Self> {
        let doc = crate::verifier::xml::parse(xml).ok()?;
        let t = &doc.root;
        let count = |k: &str, d: u32| t.get(k).and_then(|v| v.parse().ok()).unwrap_or(d);
        let columns = t
            .child("tableColumns")
            .map(|c| {
                c.els()
                    .filter(|e| e.local() == "tableColumn")
                    .map(|e| e.get("name").unwrap_or_default().to_string())
                    .collect()
            })
            .unwrap_or_default();
        let range = CellRange::parse(t.get("ref")?)?;
        let header_rows = count("headerRowCount", 1).min(1);
        let filter = t.child("autoFilter").filter(|_| header_rows > 0);
        let filtered_cols = filter
            .map(|af| {
                let first = af
                    .get("ref")
                    .and_then(CellRange::parse)
                    .map_or(range.first_col, |r| r.first_col);
                let mut cols: Vec<u32> = af
                    .els()
                    .filter(|e| e.local() == "filterColumn" && e.els().next().is_some())
                    .filter_map(|e| e.get("colId")?.parse::<u32>().ok())
                    .map(|id| first + id)
                    .collect();
                cols.sort_unstable();
                cols.dedup();
                cols
            })
            .unwrap_or_default();
        Some(Self {
            name: t.get("displayName").or(t.get("name"))?.to_string(),
            range,
            header_rows,
            totals_rows: count("totalsRowCount", 0).min(1),
            columns,
            auto_filter: filter.is_some(),
            filtered_cols,
            style_options: t.child("tableStyleInfo").map(|si| {
                let on = |k: &str| matches!(si.get(k), Some("1") | Some("true"));
                LayoutTableStyleOptions {
                    banded_rows: on("showRowStripes"),
                    banded_columns: on("showColumnStripes"),
                    first_column: on("showFirstColumn"),
                    last_column: on("showLastColumn"),
                }
            }),
        })
    }

    /// The data rows (no header, no totals); `None` for a table without data rows.
    pub fn data_range(&self) -> Option<CellRange> {
        let mut r = self.range;
        r.first_row += self.header_rows;
        r.last_row = r.last_row.saturating_sub(self.totals_rows);
        (r.first_row <= r.last_row).then_some(r)
    }
}

fn push_run(runs: &mut Vec<AxisRun>, first: u32, last: u32, size: f64, hidden: bool) {
    if let Some(prev) = runs.last_mut() {
        if prev.last + 1 == first && prev.size == size && prev.hidden == hidden {
            prev.last = last;
            return;
        }
    }
    runs.push(AxisRun {
        first,
        last,
        size,
        hidden,
    });
}

/// The geometry of `sheet` (see [`SheetLayout`]).
pub fn sheet_layout(sheet: &ViewSheet) -> SheetLayout {
    let default_row_height = sheet.default_row_height();
    let default_col_width = sheet.default_col_width();

    let mut rows = Vec::new();
    for (row, meta) in sheet.row_metas() {
        let size = meta.height.unwrap_or(default_row_height);
        let hidden = meta.hidden || meta.height == Some(0.0);
        if size != default_row_height || hidden != sheet.rows_hidden_by_default() {
            push_run(&mut rows, *row, *row, size, hidden);
        }
    }
    let mut cols = Vec::new();
    for span in sheet.col_spans() {
        let size = span.width.unwrap_or(default_col_width);
        let hidden = span.hidden || span.width == Some(0.0);
        if size != default_col_width || hidden {
            push_run(&mut cols, span.min, span.max, size, hidden);
        }
    }

    let mut last_row = sheet.shown_range().map(|r| r.last_row);
    let mut last_col = sheet.shown_range().map(|r| r.last_col);
    let mut grow = |r: u32, c: u32| {
        last_row = Some(last_row.map_or(r, |x| x.max(r)));
        last_col = Some(last_col.map_or(c, |x| x.max(c)));
    };
    for m in sheet.merges() {
        grow(m.last_row, m.last_col);
    }
    if let Some(f) = sheet.frozen() {
        if f.rows > 0 || f.cols > 0 {
            grow(f.rows.saturating_sub(1), f.cols.saturating_sub(1));
        }
    }

    SheetLayout {
        last_row,
        last_col,
        default_row_height,
        default_col_width,
        default_col_width_px: sheet.default_col_width_px(),
        max_digit_width: sheet.max_digit_width(),
        rows_hidden_by_default: sheet.rows_hidden_by_default(),
        rows,
        cols,
        frozen: sheet.frozen().cloned(),
        show_grid_lines: sheet.show_grid_lines(),
        zoom: sheet.zoom(),
        merges: sheet.merges().to_vec(),
    }
}

#[cfg(test)]
mod tests {
    use super::super::ViewWorkbook;
    use super::*;
    use rust_xlsxwriter::{Format, Workbook};

    #[test]
    fn runs_extent_frozen_and_merges() {
        let mut wb = Workbook::new();
        let ws = wb.add_worksheet();
        ws.merge_range(0, 0, 1, 3, "Tiêu đề", &Format::new())
            .unwrap();
        ws.write_number(5, 1, 1.0).unwrap();
        ws.set_column_width(1, 30).unwrap();
        ws.set_column_width(2, 30).unwrap();
        ws.set_column_hidden(6).unwrap();
        ws.set_row_height(2, 40).unwrap();
        ws.set_row_height(3, 40).unwrap();
        ws.set_row_hidden(4).unwrap();
        ws.set_freeze_panes(1, 8).unwrap();
        ws.set_screen_gridlines(false);
        let wb = ViewWorkbook::from_bytes(wb.save_to_buffer().unwrap()).unwrap();
        let l = sheet_layout(&wb.sheet_at(0).unwrap());

        assert_eq!(l.rows.len(), 2, "{:?}", l.rows);
        assert_eq!(
            (
                l.rows[0].first,
                l.rows[0].last,
                l.rows[0].size,
                l.rows[0].hidden
            ),
            // rust_xlsxwriter (0.105+) stores row heights in whole pixels: 40 pt -> 53 px.
            (2, 3, 39.75, false)
        );
        assert!(l.rows[1].hidden && l.rows[1].first == 4);
        assert_eq!((l.cols[0].first, l.cols[0].last), (1, 2));
        assert!(l.cols.iter().any(|c| c.hidden && c.first == 6));
        // Frozen columns reach past the last cell (col 3): the extent covers them.
        assert_eq!((l.last_row, l.last_col), (Some(5), Some(7)));
        assert_eq!(l.frozen.as_ref().map(|f| (f.rows, f.cols)), Some((1, 8)));
        assert!(!l.show_grid_lines);
        assert_eq!(l.merges, [CellRange::parse("A1:D2").unwrap()]);

        let mut blank = Workbook::new();
        blank.add_worksheet();
        let empty = ViewWorkbook::from_bytes(blank.save_to_buffer().unwrap()).unwrap();
        let e = sheet_layout(&empty.sheet_at(0).unwrap());
        assert_eq!((e.last_row, e.last_col), (None, None));
        assert!(e.rows.is_empty() && e.cols.is_empty() && e.show_grid_lines);
    }
}
