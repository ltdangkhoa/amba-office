//! One worksheet of the view reader: a streaming parse into a sparse, row-major cell store.

use std::borrow::Cow;
use std::collections::HashMap;
use std::io::BufRead;
use std::ops::Range;
use std::sync::{Arc, OnceLock};

use crate::verifier::refs::{self, RefEdit};
use quick_xml::events::{BytesStart, Event};
use quick_xml::Reader;

use super::super::EResult;
use super::compute::{Computed, ComputedCell};
pub use super::range::CellRange;
use super::xml::{
    attr, attr_local, attr_raw, bool_attr, decode_escapes, num_attr, parse_cell_ref,
    parse_row_number, read_string_item, xml_reader, SharedStrings,
};
use super::CellValue;
use crate::evaluator::Val;
use crate::xlsx::cf_graphics::{stats_cache, StatsCache};
use crate::xlsx::cond_format::{parse_conditional_formats, CellLookup, ConditionalFormat};

#[path = "autosize.rs"]
mod autosize;
#[cfg(test)]
pub(super) use autosize::FIT_SHORTCUTS;
#[path = "glyph_width.rs"]
mod glyph_width;
pub use autosize::{col_width_px, line_height_pt, width_from_base_col_width, MAX_DIGIT_WIDTH_PX};
pub use glyph_width::{max_digit_width, text_width_px};

/// Excel's default row height in points for its default font (Calibri 11), used when
/// `sheetFormatPr` gives none and the workbook's styles are not read.
pub const DEFAULT_ROW_HEIGHT: f64 = 15.0;
/// Excel's default column width as a stored `<col width>` (characters of the maximum digit
/// width, cell padding included): `baseColWidth` 8 of Calibri 11 is 64 px, which Excel's
/// column dialog shows as 8.43 (the width without the padding). See [`col_width_px`].
pub const DEFAULT_COL_WIDTH: f64 = 9.140625;

const NO_FORMULA: u32 = u32::MAX;
const SHARED_BIT: u32 = 1 << 31;

/// A `<col>` span, 0-based inclusive columns.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ColSpan {
    /// First column, 0-based (the file's 1-based `min` minus one).
    pub min: u32,
    /// Last column, 0-based inclusive, clamped to 16383 (`XFD`).
    pub max: u32,
    /// Width in max-digit-width characters ([`col_width_px`]); `None`: the sheet default.
    pub width: Option<f64>,
    /// `customWidth`: the width was set by the user rather than computed.
    pub custom_width: bool,
    /// The columns are hidden.
    pub hidden: bool,
    /// Default style index of empty cells in these columns.
    pub style: Option<u32>,
}

/// Attributes of a `<row>` that differ from the sheet default.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RowMeta {
    /// Height in points: the row's `ht`, or the automatic height when `fitted`.
    pub height: Option<f64>,
    /// `customHeight`: the height was set by the user, so Excel does not auto-fit the row.
    pub custom_height: bool,
    /// The row is hidden.
    pub hidden: bool,
    /// Row default style (`s` with `customFormat="1"`).
    pub style: Option<u32>,
    /// `height` is Excel's automatic height for the row's fonts or wrapped text, not the
    /// file's `ht`, applied when the workbook loads the sheet (rules in `autosize.rs`).
    pub fitted: bool,
}

/// A frozen pane: the first `rows` rows and `cols` columns stay in place.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Frozen {
    /// Number of frozen rows at the top (`ySplit`); 0 when only columns are frozen.
    pub rows: u32,
    /// Number of frozen columns on the left (`xSplit`); 0 when only rows are frozen.
    pub cols: u32,
    /// Top-left cell of the scrolling pane, 0-based (row, col).
    pub top_left: Option<(u32, u32)>,
}

#[derive(Clone, Copy, Debug)]
enum Raw {
    Empty,
    Number(f64),
    Shared(u32),
    Local(u32),
    Bool(bool),
    Error(u32),
}

#[derive(Clone, Copy, Debug)]
struct Cell {
    row: u32,
    col: u32,
    style: u32,
    formula: u32,
    value: Raw,
}

/// Strings owned by the sheet (inline, formula results, errors, ISO dates, formulas).
#[derive(Clone, Default)]
struct Pool {
    text: String,
    ends: Vec<u32>,
}

impl Pool {
    fn push(&mut self, s: &str) -> u32 {
        self.text.push_str(s);
        self.ends.push(self.text.len() as u32);
        (self.ends.len() - 1) as u32
    }

    fn get(&self, i: u32) -> &str {
        let i = i as usize;
        let start = if i == 0 { 0 } else { self.ends[i - 1] as usize };
        self.ends
            .get(i)
            .and_then(|&e| self.text.get(start..e as usize))
            .unwrap_or("")
    }
}

/// One cell of a [`Tile`].
#[derive(Clone, Debug, PartialEq)]
pub struct TileCell<'a> {
    /// Row, 0-based.
    pub row: u32,
    /// Column, 0-based.
    pub col: u32,
    /// Index into `cellXfs` (`s`); 0 when the cell has none.
    pub style: u32,
    /// The stored value (cached result for formula cells).
    pub value: CellValue<'a>,
    /// Formula text without the leading `=`; shared formulas expanded for this cell.
    pub formula: Option<Cow<'a, str>>,
}

/// The cells and layout of a window of a sheet.
#[derive(Clone, Debug)]
pub struct Tile<'a> {
    /// The window's rows, 0-based, half-open.
    pub rows: Range<u32>,
    /// The window's columns, likewise.
    pub cols: Range<u32>,
    /// Cells present in the file inside the window (styled empty cells included), row-major.
    pub cells: Vec<TileCell<'a>>,
    /// Merged ranges that touch the window (whole ranges, possibly reaching outside it).
    pub merges: Vec<CellRange>,
    /// Height in points of each row of the window.
    pub row_heights: Vec<f64>,
    /// Width in characters of each column of the window.
    pub col_widths: Vec<f64>,
    /// Hidden rows of the window, as absolute 0-based row numbers, ascending.
    pub hidden_rows: Vec<u32>,
    /// Hidden columns of the window, as absolute 0-based column numbers, ascending.
    pub hidden_cols: Vec<u32>,
}

/// A cell hyperlink of a worksheet (`<hyperlink>`): the cells it covers and where it goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hyperlink {
    /// The cell or range the link covers.
    pub range: CellRange,
    /// The external address (from the sheet's relationships), if the link has one.
    pub url: Option<String>,
    /// The place inside the workbook (`Sheet2!A1`, a defined name), if the link has one.
    pub location: Option<String>,
    /// Relationship id of the external address, until it is resolved.
    pub(super) rid: Option<String>,
}

/// A parsed worksheet. Cells are stored once, sparse and row-major.
pub struct ViewSheet {
    sst: Arc<SharedStrings>,
    hyperlinks: Vec<Hyperlink>,
    cells: Vec<Cell>,
    pool: Pool,
    /// Plain formulas, by index in `pool`.
    formulas: Vec<u32>,
    /// Shared formula masters by `si`: (row, col, pool index of the text).
    shared: HashMap<u32, (u32, u32, u32)>,
    dimension: Option<CellRange>,
    used: Option<CellRange>,
    values: Option<CellRange>,
    merges: Vec<CellRange>,
    cols: Vec<ColSpan>,
    rows: Vec<(u32, RowMeta)>,
    /// `rows` as the file wrote them, before automatic heights (a resize fits again from them).
    rows_file: Vec<(u32, RowMeta)>,
    /// Bounding box of the cells with a value, a formula or a visible fill or border,
    /// set when the workbook loads the sheet; `None` before or when empty.
    shown: Option<CellRange>,
    /// `sheetView zoomScale` (or `zoomScaleNormal` outside the normal view), percent.
    zoom: Option<u32>,
    default_row_height: f64,
    /// `sheetFormatPr defaultRowHeight` was present.
    default_row_height_set: bool,
    default_col_width: Option<f64>,
    base_col_width: Option<u32>,
    rows_hidden_by_default: bool,
    /// Maximum digit width of the Normal font in pixels, set when the sheet loads.
    mdw: f64,
    frozen: Option<Frozen>,
    show_grid_lines: bool,
    /// The sheet's top-level `<conditionalFormatting>` elements, re-serialised as read.
    cf_xml: Vec<u8>,
    cf: OnceLock<Vec<ConditionalFormat>>,
    /// The values of each conditional-format block, for the rules over a whole range.
    cf_stats: OnceLock<StatsCache>,
    /// Tables and pivot tables with a style (X2P-F3), set when the workbook loads the sheet.
    pub(super) areas: Vec<crate::xlsx::table_style::StyleArea>,
    /// The Excel tables of the sheet, set when the workbook loads the sheet.
    pub(super) tables: Vec<super::layout::LayoutTable>,
    /// The print settings (`pageSetUpPr`, `printOptions`, `pageMargins`, `pageSetup`,
    /// `headerFooter`, `rowBreaks`, `colBreaks`), re-serialised as read.
    print_xml: Vec<u8>,
    print: OnceLock<super::print_setup::PageSetup>,
    /// Formula cells without a cached value.
    pub(super) uncached: u32,
    /// Their display values, computed by the workbook when the sheet is first read.
    pub(super) computed: OnceLock<Arc<Computed>>,
}

impl ViewSheet {
    pub(super) fn empty(sst: Arc<SharedStrings>) -> Self {
        Self {
            sst,
            hyperlinks: Vec::new(),
            cells: Vec::new(),
            pool: Pool::default(),
            formulas: Vec::new(),
            shared: HashMap::new(),
            dimension: None,
            used: None,
            values: None,
            merges: Vec::new(),
            cols: Vec::new(),
            rows: Vec::new(),
            rows_file: Vec::new(),
            shown: None,
            zoom: None,
            default_row_height: DEFAULT_ROW_HEIGHT,
            default_row_height_set: false,
            default_col_width: None,
            base_col_width: None,
            rows_hidden_by_default: false,
            mdw: MAX_DIGIT_WIDTH_PX,
            frozen: None,
            show_grid_lines: true,
            cf_xml: Vec::new(),
            cf: OnceLock::new(),
            cf_stats: OnceLock::new(),
            areas: Vec::new(),
            tables: Vec::new(),
            print_xml: Vec::new(),
            print: OnceLock::new(),
            uncached: 0,
            computed: OnceLock::new(),
        }
    }

    pub(super) fn parse<R: BufRead>(r: R, sst: Arc<SharedStrings>) -> EResult<Self> {
        Self::parse_capped(r, sst, None)
    }

    /// [`ViewSheet::parse`] that keeps at most about `max_cells` cells: once a row ends with
    /// that many read, the rest of `sheetData` is skipped (scanned, not stored) and the
    /// elements after it (merges, conditional formats, print settings) are read as usual.
    pub(super) fn parse_capped<R: BufRead>(
        r: R,
        sst: Arc<SharedStrings>,
        max_cells: Option<usize>,
    ) -> EResult<Self> {
        Ok(Self::parse_with(r, sst, max_cells, None)?.0)
    }

    /// The head of a worksheet: its rows up to row `rows` (0-based, exclusive), and further
    /// until at least `min_cells` cells are kept, then the read stops. Nothing after the
    /// stop is read: not the rest of `sheetData`, nor the merges, conditional formats,
    /// hyperlinks and print settings the part writes after it. With the sheet, the rows read
    /// (exclusive end) when the read stopped, `None` when it reached the end of the part
    /// anyway (the head is the whole sheet).
    pub(super) fn parse_head<R: BufRead>(
        r: R,
        sst: Arc<SharedStrings>,
        rows: u32,
        min_cells: usize,
    ) -> EResult<(Self, Option<u32>)> {
        Self::parse_with(r, sst, None, Some((rows, min_cells)))
    }

    /// The parser run shared by [`ViewSheet::parse_capped`] and [`ViewSheet::parse_head`];
    /// the rows read when it stopped at the head.
    fn parse_with<R: BufRead>(
        r: R,
        sst: Arc<SharedStrings>,
        max_cells: Option<usize>,
        head: Option<(u32, usize)>,
    ) -> EResult<(Self, Option<u32>)> {
        let mut p = Parser {
            sheet: Self::empty(sst),
            reader: xml_reader(r),
            buf: Vec::new(),
            inner: Vec::new(),
            text: String::new(),
            max_cells,
            sheet_data: None,
            head,
            stopped: None,
        };
        p.run().map_err(|e| format!("worksheet: {e}"))?;
        let stopped = p.stopped;
        let mut s = p.sheet;
        if !s
            .cells
            .windows(2)
            .all(|w| (w[0].row, w[0].col) < (w[1].row, w[1].col))
        {
            // Out-of-order or repeated cells: sort, the last one written wins.
            s.cells.reverse();
            s.cells.sort_by_key(|c| (c.row, c.col));
            s.cells.dedup_by_key(|c| (c.row, c.col));
        }
        if !s.rows.windows(2).all(|w| w[0].0 < w[1].0) {
            s.rows.sort_by_key(|r| r.0);
        }
        s.rows_file = s.rows.clone();
        s.cells.shrink_to_fit();
        s.cf_xml.shrink_to_fit();
        s.print_xml.shrink_to_fit();
        Ok((s, stopped))
    }

    /// The sheet's conditional formats (top-level `<conditionalFormatting>` blocks; the
    /// `x14` ones in `extLst` are not read, they are unsupported by
    /// [`crate::xlsx::cond_format`] anyway), parsed on first use.
    pub fn conditional_formats(&self) -> &[ConditionalFormat] {
        self.cf.get_or_init(|| {
            if self.cf_xml.is_empty() {
                Vec::new()
            } else {
                parse_conditional_formats(&self.cf_xml)
            }
        })
    }

    /// Range statistics of [`ViewSheet::conditional_formats`], one entry per block, each
    /// gathered on first use.
    pub fn cf_stats(&self) -> &StatsCache {
        self.cf_stats
            .get_or_init(|| stats_cache(self.conditional_formats()))
    }

    /// The sheet's styled tables and pivot tables.
    pub fn style_areas(&self) -> &[crate::xlsx::table_style::StyleArea] {
        &self.areas
    }

    /// The sheet's Excel tables (ListObjects), in relationship order: name, range, header and
    /// totals rows, column names.
    pub fn tables(&self) -> &[super::layout::LayoutTable] {
        &self.tables
    }

    /// The sheet's print settings ([`super::PageSetup`]), parsed on first use.
    pub fn page_setup(&self) -> &super::print_setup::PageSetup {
        self.print
            .get_or_init(|| super::print_setup::PageSetup::parse(&self.print_xml))
    }

    /// Number of cells present in the file (styled empty cells included).
    pub fn cell_count(&self) -> usize {
        self.cells.len()
    }

    /// `<dimension ref>` as written by the producer (may be stale).
    pub fn dimension(&self) -> Option<CellRange> {
        self.dimension
    }

    /// Bounding box of every cell present, styled empty cells included.
    pub fn used_range(&self) -> Option<CellRange> {
        self.used
    }

    /// Bounding box of the cells that hold a value.
    pub fn value_range(&self) -> Option<CellRange> {
        self.values
    }

    /// Bounding box of what the sheet shows: cells with a value or a formula, and empty
    /// cells whose style draws a fill or a border. Empty cells that only carry a
    /// font, alignment or number format draw nothing, so they do not stretch the extent (a
    /// file can hold millions of them out to column XFD).
    pub fn shown_range(&self) -> Option<CellRange> {
        self.shown
    }

    /// Computes [`Self::shown_range`]; `draws(style)` tells whether an empty cell of that
    /// style draws anything.
    pub(super) fn measure_shown(&mut self, draws: impl Fn(u32) -> bool) {
        let mut seen: HashMap<u32, bool> = HashMap::new();
        let mut shown = None;
        for c in self.cells.iter() {
            let visible = !matches!(c.value, Raw::Empty)
                || c.formula != NO_FORMULA
                || *seen.entry(c.style).or_insert_with(|| draws(c.style));
            if visible {
                CellRange::grow(&mut shown, c.row, c.col);
            }
        }
        self.shown = shown;
    }

    /// A copy of the sheet with a new `<cols>` element (`cols_xml`, as written to the file)
    /// and new `<row>` start tags (`rows`: 1-based number and tag), so a resize updates the
    /// open view without reading the file again. Automatic row heights are fitted
    /// again with `fonts`, since a width changes how wrapped text breaks.
    pub(super) fn with_sizes(
        &self,
        cols_xml: Option<&[u8]>,
        rows: &[(u32, Vec<u8>)],
        fonts: &crate::xlsx::style_table::StyleTable,
    ) -> EResult<ViewSheet> {
        let mut s = ViewSheet {
            sst: self.sst.clone(),
            hyperlinks: self.hyperlinks.clone(),
            cells: self.cells.clone(),
            pool: self.pool.clone(),
            formulas: self.formulas.clone(),
            shared: self.shared.clone(),
            dimension: self.dimension,
            used: self.used,
            values: self.values,
            merges: self.merges.clone(),
            cols: self.cols.clone(),
            rows: Vec::new(),
            rows_file: self.rows_file.clone(),
            shown: self.shown,
            zoom: self.zoom,
            default_row_height: self.default_row_height,
            default_row_height_set: self.default_row_height_set,
            default_col_width: self.default_col_width,
            base_col_width: self.base_col_width,
            rows_hidden_by_default: self.rows_hidden_by_default,
            mdw: self.mdw,
            frozen: self.frozen.clone(),
            show_grid_lines: self.show_grid_lines,
            cf_xml: self.cf_xml.clone(),
            cf: OnceLock::new(),
            cf_stats: OnceLock::new(),
            areas: self.areas.clone(),
            tables: self.tables.clone(),
            print_xml: self.print_xml.clone(),
            print: OnceLock::new(),
            uncached: self.uncached,
            computed: self.computed.clone(),
        };
        if let Some(xml) = cols_xml {
            s.cols.clear();
            let mut r = xml_reader(xml);
            let mut buf = Vec::new();
            loop {
                match r
                    .read_event_into(&mut buf)
                    .map_err(|e| format!("<cols>: {e}"))?
                {
                    Event::Start(e) | Event::Empty(e)
                        if e.local_name().as_ref().as_bytes() == b"col" =>
                    {
                        col(&mut s, &e)
                    }
                    Event::Eof => break,
                    _ => {}
                }
                buf.clear();
            }
        }
        for (r, tag) in rows {
            let mut rd = xml_reader(tag.as_slice());
            let mut buf = Vec::new();
            let meta = match rd
                .read_event_into(&mut buf)
                .map_err(|e| format!("<row>: {e}"))?
            {
                Event::Start(e) | Event::Empty(e) => row_meta(&e),
                _ => return Err("not a <row> tag".into()),
            };
            let row = r.checked_sub(1).ok_or("row 0")?;
            match (s.rows_file.binary_search_by_key(&row, |m| m.0), meta) {
                (Ok(i), Some(m)) => s.rows_file[i].1 = m,
                (Ok(i), None) => {
                    s.rows_file.remove(i);
                }
                (Err(i), Some(m)) => s.rows_file.insert(i, (row, m)),
                (Err(_), None) => {}
            }
        }
        s.rows = s.rows_file.clone();
        s.fit_rows(fonts);
        Ok(s)
    }

    /// The sheet view's zoom in percent (`zoomScale`, or `zoomScaleNormal` when the view is
    /// a page layout or page break preview), clamped to Excel's 10–400.
    pub fn zoom(&self) -> Option<u32> {
        self.zoom
    }

    /// The cell hyperlinks (`<hyperlink>`), in file order. External targets are resolved
    /// through the sheet's relationships when the workbook loads the sheet.
    pub fn hyperlinks(&self) -> &[Hyperlink] {
        &self.hyperlinks
    }

    /// Sets the URL of the hyperlinks that name a relationship id (`targets`: id, target).
    pub(super) fn resolve_hyperlinks(&mut self, targets: &[(String, String)]) {
        for h in &mut self.hyperlinks {
            if let Some(id) = &h.rid {
                h.url = targets.iter().find(|t| &t.0 == id).map(|t| t.1.clone());
            }
        }
    }

    /// Merged ranges (`<mergeCell>`), in file order.
    pub fn merges(&self) -> &[CellRange] {
        &self.merges
    }

    /// The `<col>` spans, sorted by first column.
    pub fn col_spans(&self) -> &[ColSpan] {
        &self.cols
    }

    /// Rows with their own attributes (height, hidden, style), ascending.
    pub fn row_metas(&self) -> &[(u32, RowMeta)] {
        &self.rows
    }

    /// The frozen pane, if the sheet view has one (`state="frozen"` or `frozenSplit`).
    pub fn frozen(&self) -> Option<&Frozen> {
        self.frozen.as_ref()
    }

    /// `sheetView showGridLines`; `true` when absent.
    pub fn show_grid_lines(&self) -> bool {
        self.show_grid_lines
    }

    /// `sheetFormatPr defaultRowHeight` in points, else the line height of the workbook's
    /// default font ([`line_height_pt`]), else [`DEFAULT_ROW_HEIGHT`].
    pub fn default_row_height(&self) -> f64 {
        self.default_row_height
    }

    /// The default column as a stored width (characters, padding included):
    /// `sheetFormatPr defaultColWidth`, else Excel's rule for `baseColWidth`
    /// ([`width_from_base_col_width`], 8 when absent) at the sheet's maximum digit width.
    pub fn default_col_width(&self) -> f64 {
        let base = self.base_col_width.unwrap_or(8);
        self.default_col_width
            .unwrap_or_else(|| width_from_base_col_width(base, self.mdw))
    }

    /// The default column in pixels at 100 % ([`col_width_px`] of [`Self::default_col_width`]).
    pub fn default_col_width_px(&self) -> u32 {
        col_width_px(self.default_col_width(), self.mdw)
    }

    /// Maximum digit width of the workbook's Normal font in pixels, the unit of column widths
    /// ([`MAX_DIGIT_WIDTH_PX`] until the sheet is loaded with its styles).
    pub fn max_digit_width(&self) -> f64 {
        self.mdw
    }

    /// Width of `col` in pixels at 100 % (hidden columns keep their width).
    pub fn col_width_px(&self, col: u32) -> u32 {
        col_width_px(self.col_width(col), self.mdw)
    }

    fn col_span(&self, col: u32) -> Option<&ColSpan> {
        let i = self.cols.partition_point(|c| c.max < col);
        self.cols.get(i).filter(|c| c.min <= col)
    }

    fn row_meta(&self, row: u32) -> Option<&RowMeta> {
        self.rows
            .binary_search_by_key(&row, |r| r.0)
            .ok()
            .map(|i| &self.rows[i].1)
    }

    /// Column width in characters (hidden columns keep their width; see [`Self::col_hidden`]).
    pub fn col_width(&self, col: u32) -> f64 {
        self.col_span(col)
            .and_then(|c| c.width)
            .unwrap_or_else(|| self.default_col_width())
    }

    /// True when 0-based `col` is hidden or zero-width.
    pub fn col_hidden(&self, col: u32) -> bool {
        self.col_span(col)
            .is_some_and(|c| c.hidden || c.width == Some(0.0))
    }

    /// Row height in points.
    pub fn row_height(&self, row: u32) -> f64 {
        self.row_meta(row)
            .and_then(|m| m.height)
            .unwrap_or(self.default_row_height)
    }

    /// `sheetFormatPr zeroHeight`: rows without their own `<row>` are hidden.
    pub fn rows_hidden_by_default(&self) -> bool {
        self.rows_hidden_by_default
    }

    /// True when 0-based `row` is hidden, zero-height, or hidden by default without a `<row>`.
    pub fn row_hidden(&self, row: u32) -> bool {
        match self.row_meta(row) {
            Some(m) => m.hidden || m.height == Some(0.0),
            None => self.rows_hidden_by_default,
        }
    }

    fn value_of(&self, v: Raw) -> CellValue<'_> {
        match v {
            Raw::Empty => CellValue::Empty,
            Raw::Number(n) => CellValue::Number(n),
            Raw::Shared(i) => CellValue::Text(self.sst.get(i as usize).unwrap_or("")),
            Raw::Local(i) => CellValue::Text(self.pool.get(i)),
            Raw::Bool(b) => CellValue::Bool(b),
            Raw::Error(i) => CellValue::Error(self.pool.get(i)),
        }
    }

    /// The formula as people read it: `_xlfn.` prefixes removed (F-xlookup; the write path
    /// puts them back).
    fn formula_of(&self, c: &Cell) -> Option<Cow<'_, str>> {
        Some(match self.stored_formula_of(c)? {
            Cow::Borrowed(f) => crate::xlsx::future_fns::without_future_prefixes(f),
            Cow::Owned(f) => match crate::xlsx::future_fns::without_future_prefixes(&f) {
                Cow::Borrowed(_) => Cow::Owned(f),
                Cow::Owned(s) => Cow::Owned(s),
            },
        })
    }

    fn stored_formula_of(&self, c: &Cell) -> Option<Cow<'_, str>> {
        if c.formula == NO_FORMULA {
            return None;
        }
        if c.formula & SHARED_BIT == 0 {
            return Some(Cow::Borrowed(
                self.pool.get(self.formulas[c.formula as usize]),
            ));
        }
        let &(mr, mc, text) = self.shared.get(&(c.formula & !SHARED_BIT))?;
        let master = self.pool.get(text);
        if (mr, mc) == (c.row, c.col) {
            return Some(Cow::Borrowed(master));
        }
        // Character-based translation (non-ASCII strings in the master).
        let edit = RefEdit::Translate {
            drow: c.row as i64 - mr as i64,
            dcol: c.col as i64 - mc as i64,
        };
        Some(Cow::Owned(refs::edit_formula(master, &edit, None)))
    }

    fn tile_cell(&self, c: &Cell) -> TileCell<'_> {
        let value = match self.computed_of(c) {
            Some(k) => k.value(),
            None => self.value_of(c.value),
        };
        TileCell {
            row: c.row,
            col: c.col,
            style: c.style,
            value,
            formula: self.formula_of(c),
        }
    }

    fn computed_of(&self, c: &Cell) -> Option<&ComputedCell> {
        if c.formula == NO_FORMULA || !matches!(c.value, Raw::Empty) {
            return None;
        }
        self.computed.get()?.cells.get(&(c.row, c.col))
    }

    /// The value AMBA computed for display at (row, col): a formula cell the file left
    /// without a cached value (see `compute.rs`). `None` for every other cell.
    pub fn computed_cell(&self, row: u32, col: u32) -> Option<&ComputedCell> {
        if self.uncached == 0 {
            return None;
        }
        self.computed.get()?.cells.get(&(row, col))
    }

    /// Number of formula cells the file left without a cached value.
    pub fn uncached_formula_count(&self) -> usize {
        self.uncached as usize
    }

    /// Every cell with its stored value only (computed values ignored), row-major.
    pub(crate) fn raw_cells(&self) -> impl Iterator<Item = TileCell<'_>> + '_ {
        self.cells.iter().map(|c| TileCell {
            row: c.row,
            col: c.col,
            style: c.style,
            value: self.value_of(c.value),
            formula: self.formula_of(c),
        })
    }

    /// The formula cells without a cached value: (row, col, formula text).
    pub(super) fn uncached_formulas(&self) -> impl Iterator<Item = (u32, u32, Cow<'_, str>)> + '_ {
        let any = self.uncached > 0;
        self.cells
            .iter()
            .filter(move |c| any && c.formula != NO_FORMULA && matches!(c.value, Raw::Empty))
            .filter_map(|c| Some((c.row, c.col, self.formula_of(c)?)))
    }

    /// The cell at (row, col), if the file has one.
    pub fn cell(&self, row: u32, col: u32) -> Option<TileCell<'_>> {
        self.cells
            .binary_search_by_key(&(row, col), |c| (c.row, c.col))
            .ok()
            .map(|i| self.tile_cell(&self.cells[i]))
    }

    /// Cells present inside the half-open window, row-major.
    pub fn cells_in(
        &self,
        rows: Range<u32>,
        cols: Range<u32>,
    ) -> impl Iterator<Item = TileCell<'_>> + '_ {
        let mut i = self
            .cells
            .partition_point(|c| (c.row, c.col) < (rows.start, cols.start));
        std::iter::from_fn(move || loop {
            let c = self.cells.get(i)?;
            if c.row >= rows.end {
                return None;
            }
            if c.col < cols.start {
                i += self.cells[i..].partition_point(|x| (x.row, x.col) < (c.row, cols.start));
                continue;
            }
            if c.col >= cols.end {
                i += self.cells[i..].partition_point(|x| x.row <= c.row);
                continue;
            }
            i += 1;
            return Some(self.tile_cell(c));
        })
    }

    /// Cells, merges and sizes of the half-open window `rows` × `cols`.
    pub fn tile(&self, rows: Range<u32>, cols: Range<u32>) -> Tile<'_> {
        Tile {
            cells: self.cells_in(rows.clone(), cols.clone()).collect(),
            merges: self
                .merges
                .iter()
                .filter(|m| m.intersects(&rows, &cols))
                .copied()
                .collect(),
            row_heights: rows.clone().map(|r| self.row_height(r)).collect(),
            col_widths: cols.clone().map(|c| self.col_width(c)).collect(),
            hidden_rows: rows.clone().filter(|&r| self.row_hidden(r)).collect(),
            hidden_cols: cols.clone().filter(|&c| self.col_hidden(c)).collect(),
            rows,
            cols,
        }
    }
}

/// Cell values for conditional-format rules (1-based row and column).
impl CellLookup for ViewSheet {
    fn value(&self, row: u32, col: u32) -> Val {
        if row == 0 || col == 0 {
            return Val::Empty;
        }
        match self.cell(row - 1, col - 1).map(|c| c.value) {
            Some(CellValue::Number(n)) => Val::Num(n),
            Some(CellValue::Bool(b)) => Val::Bool(b),
            Some(CellValue::Text(t) | CellValue::Error(t)) => Val::Text(t.to_string()),
            Some(CellValue::Empty) | None => Val::Empty,
        }
    }

    fn for_each_in(&self, r: &crate::xlsx::cond_format::CellRange, f: &mut dyn FnMut(Val)) {
        let rows = r.first_row.saturating_sub(1)..r.last_row;
        let cols = r.first_col.saturating_sub(1)..r.last_col;
        for c in self.cells_in(rows, cols) {
            match c.value {
                CellValue::Number(n) => f(Val::Num(n)),
                CellValue::Bool(b) => f(Val::Bool(b)),
                CellValue::Text(t) | CellValue::Error(t) => f(Val::Text(t.to_string())),
                CellValue::Empty => {}
            }
        }
    }
}

// ─── Streaming parser ───

struct Parser<R: BufRead> {
    sheet: ViewSheet,
    reader: Reader<R>,
    buf: Vec<u8>,
    inner: Vec<u8>,
    text: String,
    /// Cells kept before the rest of `sheetData` is skipped ([`ViewSheet::parse_capped`]).
    max_cells: Option<usize>,
    /// The qualified name of the open `sheetData` element.
    sheet_data: Option<Vec<u8>>,
    /// Rows (exclusive) and least cells after which the read stops ([`ViewSheet::parse_head`]).
    head: Option<(u32, usize)>,
    /// The rows read (exclusive end) when the read stopped at the head.
    stopped: Option<u32>,
}

#[derive(Clone, Copy, PartialEq)]
enum CellType {
    Number,
    Shared,
    Str,
    Inline,
    Bool,
    Error,
    Date,
}

/// The attributes of a `<c>` the store keeps.
struct CellHead {
    pos: Option<(u32, u32)>,
    style: u32,
    ty: CellType,
}

impl CellHead {
    fn of(e: &BytesStart<'_>) -> Self {
        let mut head = Self {
            pos: None,
            style: 0,
            ty: CellType::Number,
        };
        for a in e.attributes().with_checks(false).flatten() {
            match a.key.as_ref().as_bytes() {
                b"r" => head.pos = parse_cell_ref(a.value.as_bytes()),
                b"s" => head.style = Some(&*a.value).and_then(|s| s.parse().ok()).unwrap_or(0),
                b"t" => {
                    head.ty = match a.value.as_bytes() {
                        b"s" => CellType::Shared,
                        b"str" => CellType::Str,
                        b"inlineStr" => CellType::Inline,
                        b"b" => CellType::Bool,
                        b"e" => CellType::Error,
                        b"d" => CellType::Date,
                        _ => CellType::Number,
                    }
                }
                _ => {}
            }
        }
        head
    }
}

/// The shared group index of an `<f t="shared" si>`.
fn shared_si(f: &BytesStart<'_>) -> Option<u32> {
    if attr_raw(f, b"t").as_deref() != Some(b"shared") {
        return None;
    }
    num_attr::<u32>(f, b"si").filter(|si| si & SHARED_BIT == 0)
}

enum Child {
    V,
    F(Option<u32>),
    EmptyF(Option<u32>),
    Is,
    Other(Vec<u8>),
    End,
    Ignore,
}

enum Tag {
    C(CellHead),
    Row {
        r: Option<u32>,
        meta: Option<RowMeta>,
    },
    Skip(Vec<u8>),
    /// Raw start tag content and qualified name of an element kept as XML.
    Capture(Vec<u8>, Vec<u8>),
    /// Likewise, a print setting.
    Print(Vec<u8>, Vec<u8>),
    Other,
}

/// Consumes `r` up to and including the first `needle`, which starts with `<` and holds no
/// other `<` (an end tag). Fails at the end of the stream, or when a preview's deadline or
/// cancel trips (`crate::preview`).
fn skip_past<R: BufRead>(r: &mut R, needle: &[u8]) -> std::io::Result<()> {
    let mut matched = 0usize;
    for step in 0usize.. {
        if crate::preview::guard::expired_every(step, 64) {
            return Err(std::io::Error::other("deadline passed"));
        }
        let buf = r.fill_buf()?;
        if buf.is_empty() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::UnexpectedEof,
                "sheetData is not closed",
            ));
        }
        let mut i = 0;
        let mut found = None;
        while i < buf.len() {
            if matched == 0 {
                match buf[i..].iter().position(|&b| b == b'<') {
                    Some(p) => i += p,
                    None => {
                        i = buf.len();
                        break;
                    }
                }
            }
            let b = buf[i];
            if b == needle[matched] {
                matched += 1;
                if matched == needle.len() {
                    found = Some(i + 1);
                    break;
                }
            } else {
                matched = usize::from(b == b'<');
            }
            i += 1;
        }
        let n = found.unwrap_or(i);
        r.consume(n);
        if found.is_some() {
            return Ok(());
        }
    }
    Ok(())
}

impl<R: BufRead> Parser<R> {
    fn run(&mut self) -> EResult<()> {
        let mut row: u32 = 0;
        let mut next_col: u32 = 0;
        let mut in_row = false;
        let mut views = 0u32;
        loop {
            self.buf.clear();
            let ev = self
                .reader
                .read_event_into(&mut self.buf)
                .map_err(|e| e.to_string())?;
            let (e, empty) = match ev {
                Event::Start(e) => (e, false),
                Event::Empty(e) => (e, true),
                Event::End(e) => {
                    if e.local_name().as_ref().as_bytes() == b"row" {
                        in_row = false;
                        row += 1;
                        // A preview's deadline or cancel (`crate::preview`).
                        if row.is_multiple_of(256) && crate::preview::guard::expired() {
                            return Err("deadline passed".into());
                        }
                        if self.head.is_some_and(|(rows, cells)| {
                            row >= rows && self.sheet.cells.len() >= cells
                        }) {
                            self.stopped = Some(row);
                            return Ok(());
                        }
                        let full = self.max_cells.is_some_and(|n| self.sheet.cells.len() >= n);
                        if let Some(name) = full.then(|| self.sheet_data.take()).flatten() {
                            // Skips to `</sheetData>` without keeping a cell: a byte
                            // scan of the stream, not XML events (the reader sits between
                            // tags here, so it resumes cleanly after the end tag).
                            let mut end = b"</".to_vec();
                            end.extend_from_slice(&name);
                            end.push(b'>');
                            skip_past(self.reader.get_mut(), &end)
                                .map_err(|e| format!("worksheet: {e}"))?;
                        }
                    }
                    continue;
                }
                Event::Eof => break,
                _ => continue,
            };
            let sheet = &mut self.sheet;
            let tag = match e.local_name().as_ref().as_bytes() {
                b"c" => Tag::C(CellHead::of(&e)),
                b"sheetData" if !empty => {
                    self.sheet_data = Some(e.name().as_ref().as_bytes().to_vec());
                    Tag::Other
                }
                b"row" => Tag::Row {
                    r: attr_raw(&e, b"r").and_then(|r| parse_row_number(&r)),
                    meta: row_meta(&e),
                },
                b"dimension" => {
                    sheet.dimension = attr_raw(&e, b"ref")
                        .and_then(|r| CellRange::parse(&String::from_utf8_lossy(&r)));
                    Tag::Other
                }
                b"sheetView" => {
                    views += 1;
                    if views == 1 {
                        let normal =
                            matches!(attr_raw(&e, b"view").as_deref(), None | Some(b"normal"));
                        let scale = if normal {
                            num_attr::<f64>(&e, b"zoomScale")
                        } else {
                            num_attr::<f64>(&e, b"zoomScaleNormal")
                        };
                        // 0 means the default (100 %).
                        sheet.zoom = scale
                            .filter(|z| *z > 0.0)
                            .map(|z| z.round().clamp(10.0, 400.0) as u32);
                        sheet.show_grid_lines = !matches!(
                            attr_raw(&e, b"showGridLines").as_deref(),
                            Some(b"0") | Some(b"false")
                        );
                    }
                    Tag::Other
                }
                b"pane" if views == 1 => {
                    pane(sheet, &e);
                    Tag::Other
                }
                b"sheetFormatPr" => {
                    if let Some(h) = num_attr::<f64>(&e, b"defaultRowHeight") {
                        sheet.default_row_height = h;
                        sheet.default_row_height_set = true;
                    }
                    sheet.default_col_width = num_attr(&e, b"defaultColWidth");
                    sheet.base_col_width = num_attr(&e, b"baseColWidth");
                    sheet.rows_hidden_by_default = bool_attr(&e, b"zeroHeight");
                    Tag::Other
                }
                b"col" => {
                    col(sheet, &e);
                    Tag::Other
                }
                b"hyperlink" => {
                    if let Some(range) = attr_raw(&e, b"ref")
                        .and_then(|r| CellRange::parse(&String::from_utf8_lossy(&r)))
                    {
                        sheet.hyperlinks.push(Hyperlink {
                            range,
                            url: None,
                            location: attr(&e, b"location").filter(|l| !l.is_empty()),
                            rid: attr_local(&e, b"id"),
                        });
                    }
                    Tag::Other
                }
                b"mergeCell" => {
                    if let Some(m) = attr_raw(&e, b"ref")
                        .and_then(|r| CellRange::parse(&String::from_utf8_lossy(&r)))
                    {
                        sheet.merges.push(m);
                    }
                    Tag::Other
                }
                b"conditionalFormatting" if !empty => {
                    Tag::Capture(e.as_bytes().to_vec(), e.name().as_ref().as_bytes().to_vec())
                }
                // Print settings, kept as XML for `page_setup`.
                b"pageSetUpPr" | b"printOptions" | b"pageMargins" | b"pageSetup" => {
                    let out = &mut sheet.print_xml;
                    out.push(b'<');
                    out.extend_from_slice(e.as_bytes());
                    out.extend_from_slice(b"/>");
                    Tag::Other
                }
                b"headerFooter" | b"rowBreaks" | b"colBreaks" if !empty => {
                    Tag::Print(e.as_bytes().to_vec(), e.name().as_ref().as_bytes().to_vec())
                }
                // Sections with no view data: skipped without tokenising their content.
                b"extLst" | b"dataValidations" if !empty => {
                    Tag::Skip(e.name().as_ref().as_bytes().to_vec())
                }
                _ => Tag::Other,
            };
            match tag {
                Tag::C(head) => {
                    let (r, c) = head.pos.unwrap_or((row, next_col));
                    if !in_row {
                        row = r;
                    }
                    next_col = c + 1;
                    self.cell(head, r, c, empty)?;
                }
                Tag::Row { r, meta } => {
                    if let Some(r) = r {
                        row = r;
                    }
                    next_col = 0;
                    if let Some(m) = meta {
                        self.sheet.rows.push((row, m));
                    }
                    if empty {
                        row += 1;
                    } else {
                        in_row = true;
                    }
                }
                Tag::Skip(name) => {
                    self.reader
                        .read_to_end_into(
                            quick_xml::name::QName(&String::from_utf8_lossy(&name)),
                            &mut self.inner,
                        )
                        .map_err(|e| e.to_string())?;
                    self.inner.clear();
                }
                Tag::Capture(start, name) => {
                    let mut out = std::mem::take(&mut self.sheet.cf_xml);
                    let r = self.capture(&start, &name, &mut out);
                    self.sheet.cf_xml = out;
                    r?
                }
                Tag::Print(start, name) => {
                    let mut out = std::mem::take(&mut self.sheet.print_xml);
                    let r = self.capture(&start, &name, &mut out);
                    self.sheet.print_xml = out;
                    r?
                }
                Tag::Other => {}
            }
        }
        Ok(())
    }

    /// Copies the element just opened (`<start>`) up to its end tag into `out`.
    fn capture(&mut self, start: &[u8], name: &[u8], out: &mut Vec<u8>) -> EResult<()> {
        out.push(b'<');
        out.extend_from_slice(start);
        out.push(b'>');
        let mut depth = 0u32;
        loop {
            self.inner.clear();
            match self
                .reader
                .read_event_into(&mut self.inner)
                .map_err(|e| e.to_string())?
            {
                Event::Start(e) => {
                    depth += u32::from(e.name().as_ref().as_bytes() == name);
                    out.push(b'<');
                    out.extend_from_slice(e.as_bytes());
                    out.push(b'>');
                }
                Event::Empty(e) => {
                    out.push(b'<');
                    out.extend_from_slice(e.as_bytes());
                    out.extend_from_slice(b"/>");
                }
                Event::End(e) => {
                    out.extend_from_slice(b"</");
                    out.extend_from_slice(e.as_bytes());
                    out.push(b'>');
                    if e.name().as_ref().as_bytes() == name {
                        if depth == 0 {
                            return Ok(());
                        }
                        depth -= 1;
                    }
                }
                Event::Text(t) => out.extend_from_slice(t.as_bytes()),
                // A reference is copied as written (`&amp;`, `&#10;`).
                Event::GeneralRef(r) => {
                    out.push(b'&');
                    out.extend_from_slice(r.as_bytes());
                    out.push(b';');
                }
                Event::CData(t) => {
                    out.extend_from_slice(b"<![CDATA[");
                    out.extend_from_slice(t.as_bytes());
                    out.extend_from_slice(b"]]>");
                }
                Event::Eof => return Err("unexpected end inside a captured element".into()),
                _ => {}
            }
        }
    }

    fn cell(&mut self, head: CellHead, row: u32, col: u32, empty: bool) -> EResult<()> {
        let mut value = Raw::Empty;
        let mut formula = NO_FORMULA;
        let mut v_text: Option<String> = None;
        if !empty {
            loop {
                self.inner.clear();
                let child = match self
                    .reader
                    .read_event_into(&mut self.inner)
                    .map_err(|e| e.to_string())?
                {
                    Event::Start(ch) => match ch.local_name().as_ref().as_bytes() {
                        b"v" => Child::V,
                        b"f" => Child::F(shared_si(&ch)),
                        b"is" => Child::Is,
                        _ => Child::Other(ch.name().as_ref().as_bytes().to_vec()),
                    },
                    Event::Empty(ch) if ch.local_name().as_ref().as_bytes() == b"f" => {
                        Child::EmptyF(shared_si(&ch))
                    }
                    Event::End(ch) if ch.local_name().as_ref().as_bytes() == b"c" => Child::End,
                    Event::Eof => return Err("unexpected end inside <c>".into()),
                    _ => Child::Ignore,
                };
                match child {
                    Child::V => {
                        self.read_text(b"v")?;
                        v_text = Some(std::mem::take(&mut self.text));
                    }
                    Child::F(si) => {
                        self.read_text(b"f")?;
                        let text = std::mem::take(&mut self.text);
                        formula = self.formula(si, row, col, &text);
                    }
                    Child::EmptyF(si) => formula = self.formula(si, row, col, ""),
                    Child::Is => {
                        let mut s = String::new();
                        read_string_item(&mut self.reader, &mut self.buf, b"is", &mut s)?;
                        value = Raw::Local(self.sheet.pool.push(&decode_escapes(&s)));
                    }
                    Child::Other(name) => {
                        self.reader
                            .read_to_end_into(
                                quick_xml::name::QName(&String::from_utf8_lossy(&name)),
                                &mut self.buf,
                            )
                            .map_err(|e| e.to_string())?;
                    }
                    Child::End => break,
                    Child::Ignore => {}
                }
            }
        }
        if let Some(v) = v_text {
            value = self.value(head.ty, &v);
        }
        CellRange::grow(&mut self.sheet.used, row, col);
        // A formula shows a value even when the file did not store one.
        if !matches!(value, Raw::Empty) || formula != NO_FORMULA {
            CellRange::grow(&mut self.sheet.values, row, col);
        }
        if formula != NO_FORMULA && matches!(value, Raw::Empty) {
            self.sheet.uncached += 1;
        }
        self.sheet.cells.push(Cell {
            row,
            col,
            style: head.style,
            formula,
            value,
        });
        Ok(())
    }

    fn value(&mut self, ty: CellType, v: &str) -> Raw {
        match ty {
            CellType::Shared => v.trim().parse().map(Raw::Shared).unwrap_or(Raw::Empty),
            CellType::Bool => Raw::Bool(matches!(v.trim(), "1" | "true")),
            CellType::Error => Raw::Error(self.sheet.pool.push(v)),
            CellType::Str | CellType::Inline | CellType::Date => {
                Raw::Local(self.sheet.pool.push(&decode_escapes(v)))
            }
            CellType::Number if v.is_empty() => Raw::Empty,
            CellType::Number => match v.trim().parse::<f64>() {
                Ok(n) => Raw::Number(n),
                Err(_) => Raw::Local(self.sheet.pool.push(v)),
            },
        }
    }

    fn formula(&mut self, si: Option<u32>, row: u32, col: u32, text: &str) -> u32 {
        if let Some(si) = si {
            if !text.is_empty() {
                let idx = self.sheet.pool.push(text);
                self.sheet.shared.insert(si, (row, col, idx));
            }
            return si | SHARED_BIT;
        }
        if text.is_empty() {
            return NO_FORMULA;
        }
        let idx = self.sheet.pool.push(text);
        self.sheet.formulas.push(idx);
        (self.sheet.formulas.len() - 1) as u32
    }

    /// Text content of the current element up to its end tag, into `self.text`.
    fn read_text(&mut self, end: &[u8]) -> EResult<()> {
        self.text.clear();
        loop {
            self.buf.clear();
            match self
                .reader
                .read_event_into(&mut self.buf)
                .map_err(|e| e.to_string())?
            {
                Event::Text(t) => self.text.push_str(&t),
                Event::GeneralRef(r) => self
                    .text
                    .push_str(&crate::xml_ref::ref_text(&r).map_err(|e| e.to_string())?),
                Event::CData(t) => self.text.push_str(&t),
                Event::End(e) if e.local_name().as_ref().as_bytes() == end => return Ok(()),
                Event::Eof => return Err("unexpected end of text".into()),
                _ => {}
            }
        }
    }
}

fn pane(sheet: &mut ViewSheet, e: &BytesStart<'_>) {
    if !matches!(
        attr_raw(e, b"state").as_deref(),
        Some(b"frozen") | Some(b"frozenSplit")
    ) {
        return;
    }
    let rows = num_attr::<f64>(e, b"ySplit").unwrap_or(0.0).max(0.0) as u32;
    let cols = num_attr::<f64>(e, b"xSplit").unwrap_or(0.0).max(0.0) as u32;
    let top_left = attr_raw(e, b"topLeftCell").and_then(|r| parse_cell_ref(&r));
    if rows > 0 || cols > 0 {
        sheet.frozen = Some(Frozen {
            rows,
            cols,
            top_left,
        });
    }
}

fn col(sheet: &mut ViewSheet, e: &BytesStart<'_>) {
    let (Some(min), Some(max)) = (num_attr::<u32>(e, b"min"), num_attr::<u32>(e, b"max")) else {
        return;
    };
    if min == 0 || max < min {
        return;
    }
    sheet.cols.push(ColSpan {
        min: min - 1,
        max: (max - 1).min(16_383),
        width: num_attr(e, b"width"),
        custom_width: bool_attr(e, b"customWidth"),
        hidden: bool_attr(e, b"hidden"),
        style: num_attr(e, b"style"),
    });
    let n = sheet.cols.len();
    if n > 1 && sheet.cols[n - 2].min > sheet.cols[n - 1].min {
        sheet.cols.sort_by_key(|c| c.min);
    }
}

fn row_meta(e: &BytesStart<'_>) -> Option<RowMeta> {
    let height = num_attr::<f64>(e, b"ht");
    let hidden = bool_attr(e, b"hidden");
    let style = if bool_attr(e, b"customFormat") {
        num_attr::<u32>(e, b"s")
    } else {
        None
    };
    (height.is_some() || hidden || style.is_some()).then(|| RowMeta {
        height,
        custom_height: bool_attr(e, b"customHeight"),
        hidden,
        style,
        fitted: false,
    })
}
