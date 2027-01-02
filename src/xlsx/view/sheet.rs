//! One worksheet of the view reader: a streaming parse into a sparse, row-major cell store.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::io::BufRead;
use std::ops::Range;
use std::sync::{Arc, OnceLock};

use crate::verifier::refs::{self, RefEdit};
use quick_xml::events::{BytesStart, Event};
use quick_xml::Reader;

use super::super::EResult;
use super::auto_filter::parse_auto_filter;
use super::compute::{Computed, ComputedCell};
use super::live::Live;
use super::outdated::Marks;
pub use super::range::CellRange;
use super::xml::{
    attr, attr_local, attr_raw, bool_attr, decode_escapes, num_attr, parse_cell_ref,
    parse_row_number, read_string_item, xml_reader, SharedStrings,
};
use super::CellValue;
use crate::clock::LocalTime;
use crate::evaluator::Val;
use crate::numfmt::{number_in_text, FormatOptions, TypedNumber};
use crate::xlsx::auto_filter::AutoFilter;
use crate::xlsx::cf_graphics::{stats_cache, StatsCache};
use crate::xlsx::cond_format::{
    parse_conditional_formats, CellLookup, ConditionalFormat, RuleCell, RuleCells,
};

#[path = "autosize.rs"]
mod autosize;
#[path = "blanks.rs"]
mod blanks;
#[path = "cell_store.rs"]
mod cell_store;
#[path = "cells_patch.rs"]
mod cells_patch;
#[path = "filter_rows_patch.rs"]
mod filter_rows_patch;
#[cfg(test)]
#[path = "tests_cell_store.rs"]
mod tests_cell_store;
#[cfg(test)]
pub(super) use autosize::FIT_SHORTCUTS;
#[path = "glyph_width.rs"]
mod glyph_width;
#[path = "scan.rs"]
mod scan;
#[path = "tail.rs"]
mod tail;
#[cfg(any(test, not(feature = "bundled-fonts")))]
#[path = "twin_advances.rs"]
mod twin_advances;
pub use autosize::{col_width_px, line_height_pt, width_from_base_col_width, MAX_DIGIT_WIDTH_PX};
pub use glyph_width::{max_digit_width, text_width_px};
pub(crate) use scan::ScanCell;
pub(crate) use tail::SheetTail;
#[cfg(any(test, not(feature = "bundled-fonts")))]
pub(crate) use twin_advances::twin_width_pt;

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

#[derive(Clone, Copy, Debug, PartialEq)]
enum Raw {
    Empty,
    Number(f64),
    Shared(u32),
    Local(u32),
    Bool(bool),
    Error(u32),
}

/// A cell as the parse reads it and [`cell_store::CellStore`] returns it.
#[derive(Clone, Copy, Debug, PartialEq)]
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
#[non_exhaustive]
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
#[non_exhaustive]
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
    /// The hover text (`tooltip`), if the file has one.
    pub tooltip: Option<String>,
    /// Relationship id of the external address, until it is resolved.
    pub(super) rid: Option<String>,
}

/// A parsed worksheet. Cells are stored once, sparse and row-major.
pub struct ViewSheet {
    sst: Arc<SharedStrings>,
    hyperlinks: Vec<Hyperlink>,
    cells: cell_store::CellStore,
    pool: Pool,
    /// Plain formulas, by index in `pool`.
    formulas: Vec<u32>,
    /// Shared formula masters by `si`: (row, col, pool index of the text).
    shared: HashMap<u32, (u32, u32, u32)>,
    /// The array formulas and data tables, by the cell that has them.
    arrays: HashMap<(u32, u32), Filled>,
    /// The formulas with `ca="1"`: to be calculated the next time.
    asked: HashSet<(u32, u32)>,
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
    /// Bounding box of the empty cells (no value, no formula) of each style that differ from
    /// their place's row or column style, gathered by the parse so [`ViewSheet::measure_shown`] need not scan the cells again; `None` when the
    /// cells were reordered after the parse (then it scans).
    styled_empty: Option<HashMap<u32, CellRange>>,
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
    /// The workbook counts its days from 1904, set when the sheet loads.
    date1904: bool,
    frozen: Option<Frozen>,
    show_grid_lines: bool,
    /// The sheet's top-level `<conditionalFormatting>` elements, re-serialised as read.
    cf_xml: Vec<u8>,
    /// The sheet's own `<autoFilter>`, read by the parse (it follows `sheetData`, so a sheet
    /// too large to hold as one buffer still has it).
    auto_filter: Option<AutoFilter>,
    /// Where the file says that numbers stored as text are meant so (`<ignoredError>`).
    number_text_ignored: Vec<CellRange>,
    cf: OnceLock<Vec<ConditionalFormat>>,
    /// The values of each conditional-format block, for the rules over a whole range.
    cf_stats: OnceLock<StatsCache>,
    /// The cells their formulas have read.
    rule_cells: RuleCells,
    /// What they need beside the sheet, set when the workbook gives the sheet out.
    pub(super) outside: OnceLock<Option<Arc<super::outside::Outside>>>,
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
    /// The cells of [`Self::is_outdated`], for the view that read the sheet last.
    pub(super) marks: Marks,
    /// The moment of the view, set when the sheet loads.
    pub(super) clock: Option<LocalTime>,
    /// What the cells show at that moment, set by the workbook when the sheet is first read.
    pub(super) live: OnceLock<Arc<Live>>,
}

impl ViewSheet {
    pub(super) fn empty(sst: Arc<SharedStrings>) -> Self {
        Self {
            sst,
            hyperlinks: Vec::new(),
            cells: cell_store::CellStore::default(),
            pool: Pool::default(),
            formulas: Vec::new(),
            shared: HashMap::new(),
            arrays: HashMap::new(),
            asked: HashSet::new(),
            dimension: None,
            used: None,
            values: None,
            merges: Vec::new(),
            cols: Vec::new(),
            rows: Vec::new(),
            rows_file: Vec::new(),
            shown: None,
            styled_empty: Some(HashMap::new()),
            zoom: None,
            default_row_height: DEFAULT_ROW_HEIGHT,
            default_row_height_set: false,
            default_col_width: None,
            base_col_width: None,
            rows_hidden_by_default: false,
            mdw: MAX_DIGIT_WIDTH_PX,
            date1904: false,
            frozen: None,
            show_grid_lines: true,
            cf_xml: Vec::new(),
            auto_filter: None,
            number_text_ignored: Vec::new(),
            cf: OnceLock::new(),
            cf_stats: OnceLock::new(),
            rule_cells: RuleCells::default(),
            outside: OnceLock::new(),
            areas: Vec::new(),
            tables: Vec::new(),
            print_xml: Vec::new(),
            print: OnceLock::new(),
            uncached: 0,
            computed: OnceLock::new(),
            marks: Marks::default(),
            clock: None,
            live: OnceLock::new(),
        }
    }

    pub(super) fn parse<R: BufRead>(r: R, sst: Arc<SharedStrings>) -> EResult<Self> {
        Self::parse_capped(r, sst, None, 0)
    }

    /// [`ViewSheet::parse`] that keeps at most about `max_cells` cells: once a row ends with
    /// that many read, the rest of `sheetData` is skipped (scanned, not stored) and the
    /// elements after it (merges, conditional formats, print settings) are read as usual.
    /// `part_bytes`, the inflated size of the part (0 if unknown), bounds the cell store
    /// reserved from `<dimension>`.
    pub(super) fn parse_capped<R: BufRead>(
        r: R,
        sst: Arc<SharedStrings>,
        max_cells: Option<usize>,
        part_bytes: u64,
    ) -> EResult<Self> {
        Ok(Self::parse_with(r, sst, max_cells, None, part_bytes)?.0)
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
        part_bytes: u64,
    ) -> EResult<(Self, Option<u32>)> {
        Self::parse_with(r, sst, None, Some((rows, min_cells)), part_bytes)
    }

    /// The parser run shared by [`ViewSheet::parse_capped`] and [`ViewSheet::parse_head`];
    /// the rows read when it stopped at the head.
    fn parse_with<R: BufRead>(
        r: R,
        sst: Arc<SharedStrings>,
        max_cells: Option<usize>,
        head: Option<(u32, usize)>,
        part_bytes: u64,
    ) -> EResult<(Self, Option<u32>)> {
        let mut p = Parser {
            part_bytes,
            sheet: Self::empty(sst),
            reader: xml_reader(r),
            buf: Vec::new(),
            inner: Vec::new(),
            text: String::new(),
            max_cells,
            sheet_data: None,
            head,
            stopped: None,
            blank: None,
        };
        p.run().map_err(|e| format!("worksheet: {e}"))?;
        p.flush_blank();
        let stopped = p.stopped;
        let mut s = p.sheet;
        // Out-of-order or repeated cells are sorted, the last one written wins.
        if s.cells.finish() {
            s.styled_empty = None;
        }
        if !s.rows.windows(2).all(|w| w[0].0 < w[1].0) {
            s.rows.sort_by_key(|r| r.0);
        }
        s.rows_file = s.rows.clone();
        s.cf_xml.shrink_to_fit();
        s.print_xml.shrink_to_fit();
        Ok((s, stopped))
    }

    /// The sheet's conditional formats, parsed on first use: the `<conditionalFormatting>` blocks, and of the
    /// `x14` ones in `extLst` those with a rule that has its own format.
    pub fn conditional_formats(&self) -> &[ConditionalFormat] {
        if let Some(Some(outside)) = self.outside.get() {
            return &outside.formats;
        }
        self.cf.get_or_init(|| {
            if self.cf_xml.is_empty() {
                Vec::new()
            } else {
                parse_conditional_formats(&self.cf_xml)
            }
        })
    }

    /// The differential format `id` when it is one that a rule of this sheet has itself.
    pub(crate) fn rule_format(
        &self,
        table: &crate::xlsx::style_table::StyleTable,
        id: u32,
    ) -> Option<&crate::xlsx::style_table::DiffStyle> {
        match self.outside.get() {
            Some(Some(outside)) => outside.format(table, id),
            _ => None,
        }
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

    /// The cells the sheet holds in memory, a measure of its size: cells with a value or a
    /// formula and lone empty cells count one each, and so does each run of empty cells
    /// that follow each other in a row with one style (however long).
    pub fn held_cell_count(&self) -> usize {
        self.cells.held()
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
    /// cells whose style draws a fill or a border and is not the style their place has
    /// without a cell (the row's style when the row has one, else the column's, else 0).
    /// Empty cells that only carry a font, alignment or number format draw nothing, and
    /// empty cells that repeat their row's or column's format add nothing to it, so neither
    /// stretches the extent (a file can hold millions of them out to column XFD). The
    /// layout's extent ([`super::sheet_layout`]) starts from this range; unlike
    /// [`Self::used_range`], which, like Excel's used range, counts every cell present.
    pub fn shown_range(&self) -> Option<CellRange> {
        self.shown
    }

    /// Computes [`Self::shown_range`]; `draws(style)` tells whether an empty cell of that
    /// style draws anything.
    pub(super) fn measure_shown(&mut self, draws: impl Fn(u32) -> bool) {
        if let Some(styled) = self.styled_empty.take() {
            // From what the parse gathered: the cells with a value or a formula
            // (`values`), and the empty cells of each style that draws.
            let mut shown = self.values;
            for (style, r) in styled {
                if draws(style) {
                    CellRange::grow(&mut shown, r.first_row, r.first_col);
                    CellRange::grow(&mut shown, r.last_row, r.last_col);
                }
            }
            self.shown = shown;
            return;
        }
        let mut seen: HashMap<u32, bool> = HashMap::new();
        let mut draws = |style: u32| *seen.entry(style).or_insert_with(|| draws(style));
        let mut shown = None;
        let row_style = |row: u32| self.row_meta(row).and_then(|m| m.style);
        for c in self.cells.stored() {
            let visible = !matches!(c.value, Raw::Empty)
                || c.formula != NO_FORMULA
                || (draws(c.style)
                    && blanks::visible_blanks(&self.cols, row_style(c.row), c.col, c.col, c.style)
                        .is_some());
            if visible {
                CellRange::grow(&mut shown, c.row, c.col);
            }
        }
        for (row, first, last, style) in self.cells.blank_runs() {
            if !draws(style) {
                continue;
            }
            let seen = blanks::visible_blanks(&self.cols, row_style(row), first, last, style);
            if let Some((a, b)) = seen {
                CellRange::grow(&mut shown, row, a);
                CellRange::grow(&mut shown, row, b);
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
            arrays: self.arrays.clone(),
            asked: self.asked.clone(),
            dimension: self.dimension,
            used: self.used,
            values: self.values,
            merges: self.merges.clone(),
            cols: self.cols.clone(),
            rows: Vec::new(),
            rows_file: self.rows_file.clone(),
            shown: self.shown,
            styled_empty: None,
            zoom: self.zoom,
            default_row_height: self.default_row_height,
            default_row_height_set: self.default_row_height_set,
            default_col_width: self.default_col_width,
            base_col_width: self.base_col_width,
            rows_hidden_by_default: self.rows_hidden_by_default,
            mdw: self.mdw,
            date1904: self.date1904,
            frozen: self.frozen.clone(),
            show_grid_lines: self.show_grid_lines,
            cf_xml: self.cf_xml.clone(),
            number_text_ignored: self.number_text_ignored.clone(),
            auto_filter: self.auto_filter.clone(),
            cf: OnceLock::new(),
            cf_stats: OnceLock::new(),
            rule_cells: RuleCells::default(),
            outside: self.outside.clone(),
            areas: self.areas.clone(),
            tables: self.tables.clone(),
            print_xml: self.print_xml.clone(),
            print: OnceLock::new(),
            uncached: self.uncached,
            computed: self.computed.clone(),
            marks: self.marks.carried(|_| true),
            clock: self.clock,
            live: self.live.clone(),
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
                Event::Start(e) | Event::Empty(e) => {
                    row_meta(&e).or_else(|| s.rows_hidden_by_default.then(RowMeta::default))
                }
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

    /// The sheet's own AutoFilter (`<autoFilter>`), if it has one with a valid range.
    pub fn auto_filter(&self) -> Option<&AutoFilter> {
        self.auto_filter.as_ref()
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

    /// The number that the text of `cell` reads as, with the signs of `opts`
    /// ([`number_in_text`](crate::numfmt::number_in_text)): a spreadsheet marks such a cell. `None` for
    /// every other cell, for a formula and what it spills, for the header of a table, which is always a
    /// text, and where the file says to ignore it.
    pub fn number_stored_as_text(
        &self,
        cell: &TileCell<'_>,
        opts: &FormatOptions,
    ) -> Option<TypedNumber> {
        let CellValue::Text(text) = cell.value else {
            return None;
        };
        if cell.formula.is_some() {
            return None;
        }
        let number = number_in_text(text, opts)?;
        let at = |r: &CellRange| r.contains(cell.row, cell.col);
        let header = |t: &super::layout::LayoutTable| {
            at(&t.range) && cell.row - t.range.first_row < t.header_rows
        };
        let quiet = self.number_text_ignored.iter().any(at)
            || self.tables.iter().any(header)
            || self.array_formulas().any(|(_, filled)| at(&filled));
        (!quiet).then_some(number)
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

    pub(super) fn col_span(&self, col: u32) -> Option<&ColSpan> {
        let i = self.cols.partition_point(|c| c.max < col);
        self.cols.get(i).filter(|c| c.min <= col)
    }

    pub(super) fn row_meta(&self, row: u32) -> Option<&RowMeta> {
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

    /// The formula as people read it: `_xlfn.` prefixes removed (F-xlookup) and this-row
    /// references in Excel's short form, `[@Qty]`; the write path puts both back.
    fn formula_of(&self, c: &Cell) -> Option<Cow<'_, str>> {
        let f = match self.stored_formula_of(c)? {
            Cow::Borrowed(f) => crate::xlsx::future_fns::without_future_prefixes(f),
            Cow::Owned(f) => match crate::xlsx::future_fns::without_future_prefixes(&f) {
                Cow::Borrowed(_) => Cow::Owned(f),
                Cow::Owned(s) => Cow::Owned(s),
            },
        };
        if !f.contains('[') || !f.to_ascii_lowercase().contains("#this row") {
            return Some(f);
        }
        let here = self.tables.iter().find(|t| {
            (t.range.first_row..=t.range.last_row).contains(&c.row)
                && (t.range.first_col..=t.range.last_col).contains(&c.col)
        });
        Some(Cow::Owned(crate::xlsx::structured_text::this_row_display(
            &f,
            here.map(|t| t.name.as_str()),
        )))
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
        let live = self.live.get();
        if let Some(new) = live.and_then(|l| l.value((c.row, c.col), c.formula != NO_FORMULA)) {
            return Some(new);
        }
        if c.formula == NO_FORMULA || !matches!(c.value, Raw::Empty) {
            return None;
        }
        self.computed.get()?.cells.get(&(c.row, c.col))
    }

    /// The value AMBA computed for display at (row, col): a formula cell the file left
    /// without a cached value (see `compute.rs`). `None` for every other cell, also for one that
    /// shows another value than the file has because time has passed
    /// ([`super::ViewWorkbook::with_clock`]).
    pub fn computed_cell(&self, row: u32, col: u32) -> Option<&ComputedCell> {
        if self.uncached == 0 {
            return None;
        }
        if let Some(live) = self.live.get().filter(|l| l.whole) {
            let empty = |c: &Cell| matches!(c.value, Raw::Empty);
            self.cells.get(row, col).filter(empty)?;
            return live.value((row, col), true);
        }
        self.computed.get()?.cells.get(&(row, col))
    }

    /// Whether the value of the cell at (row, col) may be out of date: it is the one saved in the
    /// file and its formula, or the array formula that fills it, cannot be calculated here, or it
    /// rests on such a value. The
    /// latter also when the value itself was computed ([`Self::computed_cell`]). The value may well
    /// be right. False for a cell that could not be computed: it shows no value.
    ///
    /// In a view that knows the time ([`super::ViewWorkbook::with_clock`]) so are the cells that
    /// depend on it and could not be calculated for it.
    pub fn is_outdated(&self, row: u32, col: u32) -> bool {
        let shows_a_value = |c: &ComputedCell| c.note.is_none();
        let kept = self.live.get().is_some_and(|l| l.is_kept((row, col)));
        (kept || self.marks.contains(row, col))
            && self.computed_cell(row, col).is_none_or(shows_a_value)
    }

    /// Number of formula cells the file left without a cached value.
    pub fn uncached_formula_count(&self) -> usize {
        self.uncached as usize
    }

    /// Every cell with its stored value only (computed values ignored), row-major.
    pub(crate) fn raw_cells(&self) -> impl Iterator<Item = TileCell<'_>> + '_ {
        self.cells.iter().map(move |c| TileCell {
            row: c.row,
            col: c.col,
            style: c.style,
            value: self.value_of(c.value),
            formula: self.formula_of(&c),
        })
    }

    /// The formula cells without a cached value: (row, col, formula text).
    pub(super) fn uncached_formulas(&self) -> impl Iterator<Item = (u32, u32, Cow<'_, str>)> + '_ {
        let any = self.uncached > 0;
        self.cells
            .stored()
            .filter(move |c| any && c.formula != NO_FORMULA && matches!(c.value, Raw::Empty))
            .filter_map(move |c| Some((c.row, c.col, self.formula_of(&c)?)))
    }

    /// The cells of [`Self::uncached_formulas`].
    pub(super) fn uncached_cells(&self) -> HashSet<(u32, u32)> {
        if self.uncached == 0 {
            return HashSet::new();
        }
        let cells = self.cells.stored();
        let uncached = |c: &Cell| c.formula != NO_FORMULA && matches!(c.value, Raw::Empty);
        cells.filter(uncached).map(|c| (c.row, c.col)).collect()
    }

    /// The texts of all formulas, with those of cells among them.
    pub(super) fn texts(&self) -> &[u8] {
        self.pool.text.as_bytes()
    }

    pub(super) fn formats_xml(&self) -> &[u8] {
        &self.cf_xml
    }

    pub(super) fn has_formulas(&self) -> bool {
        !(self.formulas.is_empty() && self.shared.is_empty() && self.arrays.is_empty())
    }

    /// The values the conditional formats go by are gathered again.
    pub(super) fn forget_formats(&mut self) {
        self.cf_stats = OnceLock::new();
        self.rule_cells.forget();
    }

    /// Whether a conditional format is for a period such as the last seven days, or asks what day it is.
    pub(super) fn has_period_formats(&self) -> bool {
        crate::xlsx::size_patch::find(&self.cf_xml, b"timePeriod", 0).is_some()
            || crate::clock::may_be_asked(&self.cf_xml)
    }

    /// The cell at (row, col), if the file has one.
    pub fn cell(&self, row: u32, col: u32) -> Option<TileCell<'_>> {
        self.cells.get(row, col).map(|c| self.tile_cell(&c))
    }

    /// Cells present inside the half-open window, row-major.
    pub fn cells_in(
        &self,
        rows: Range<u32>,
        cols: Range<u32>,
    ) -> impl Iterator<Item = TileCell<'_>> + '_ {
        self.cells
            .window(rows, cols)
            .map(move |c| self.tile_cell(&c))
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
    fn date1904(&self) -> bool {
        self.date1904
    }

    fn clock(&self) -> Option<LocalTime> {
        self.clock
    }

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

    fn for_each_cell(
        &self,
        r: &crate::xlsx::cond_format::CellRange,
        f: &mut dyn FnMut(u32, u32, RuleCell),
    ) {
        let rows = r.first_row.saturating_sub(1)..r.last_row;
        let cols = r.first_col.saturating_sub(1)..r.last_col;
        for c in self.cells.window(rows, cols) {
            let formula = c.formula != NO_FORMULA;
            let computed = self.computed_of(&c);
            let value = match computed {
                // It says why it has no value.
                Some(k) if k.note.is_some() => CellValue::Empty,
                Some(k) => k.value(),
                None => self.value_of(c.value),
            };
            let cell = match value {
                CellValue::Number(n) => RuleCell::Value(Val::Num(n), formula),
                CellValue::Bool(b) => RuleCell::Value(Val::Bool(b), formula),
                CellValue::Text(t) => RuleCell::Value(Val::Text(t.to_string()), formula),
                CellValue::Error(e) => RuleCell::Error(e.to_string()),
                CellValue::Empty if formula => RuleCell::Unknown,
                CellValue::Empty => continue,
            };
            f(c.row + 1, c.col + 1, cell);
        }
    }

    fn for_each_outside(
        &self,
        sheet: &str,
        r: &crate::xlsx::cond_format::CellRange,
        f: &mut dyn FnMut(u32, u32, RuleCell),
    ) -> bool {
        match self.outside.get() {
            Some(Some(outside)) => outside.for_each(self, sheet, r, f),
            _ => false,
        }
    }

    fn rule_cells(&self) -> Option<&RuleCells> {
        Some(&self.rule_cells)
    }
}

// ─── Streaming parser ───

struct Parser<R: BufRead> {
    /// Inflated size of the part (0 if unknown): bounds the store reserved from `<dimension>`.
    part_bytes: u64,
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
    /// The run of empty cells being read, for the shown range.
    blank: Option<blanks::Pending>,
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

/// What an array formula or a data table fills.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Filled {
    /// All its cells, the one that has it included.
    pub range: CellRange,
    /// The engine never calculates it: an array formula entered as one, or a data table. False for
    /// one that spills.
    pub kept: bool,
}

/// The attributes of a `<c>` the store keeps.
struct CellHead {
    pos: Option<(u32, u32)>,
    style: u32,
    ty: CellType,
    /// It has a `cm`: the formula spills.
    dynamic: bool,
}

impl CellHead {
    fn of(e: &BytesStart<'_>) -> Self {
        let mut head = Self {
            pos: None,
            style: 0,
            ty: CellType::Number,
            dynamic: false,
        };
        for a in e.attributes().with_checks(false).flatten() {
            match a.key.as_ref().as_bytes() {
                b"r" => head.pos = parse_cell_ref(a.value.as_bytes()),
                b"cm" => head.dynamic = true,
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

/// Bytes of sheet XML a stored cell takes at least (`<c r="A1"><v>1</v></c>` is 20): with the
/// part's size, a bound on the cells a `<dimension>` may reserve.
const MIN_CELL_XML: u64 = 20;

/// Most cells reserved up front (about 400 MB of store); a larger sheet grows past it.
const MAX_RESERVED_CELLS: u64 = 32 << 20;

/// Cells to reserve for a sheet whose `<dimension>` is `dim`: its area, but no more than
/// the part could hold (`part_bytes`, 0 unknown: nothing reserved), the cap of a capped read,
/// the rows of a head (`head`: rows, least cells), and [`MAX_RESERVED_CELLS`]. A stale or
/// inflated `<dimension>` costs at most that bound, and the store is shrunk after the parse.
pub(super) fn reserve_cells(
    dim: Option<CellRange>,
    part_bytes: u64,
    max_cells: Option<usize>,
    head: Option<(u32, usize)>,
) -> usize {
    let Some(d) = dim else { return 0 };
    let rows = u64::from(d.last_row.saturating_sub(d.first_row)) + 1;
    let cols = u64::from(d.last_col.saturating_sub(d.first_col)) + 1;
    let mut n = (rows * cols)
        .min(part_bytes / MIN_CELL_XML)
        .min(MAX_RESERVED_CELLS);
    if let Some(m) = max_cells {
        n = n.min(m as u64);
    }
    if let Some((head_rows, least)) = head {
        let in_rows = u64::from(head_rows.saturating_add(1)) * cols;
        n = n.min(in_rows.max(least as u64));
    }
    usize::try_from(n).unwrap_or(0)
}

/// The shared group index of an `<f t="shared" si>`.
fn shared_si(f: &BytesStart<'_>) -> Option<u32> {
    if attr_raw(f, b"t").as_deref() != Some(b"shared") {
        return None;
    }
    num_attr::<u32>(f, b"si").filter(|si| si & SHARED_BIT == 0)
}

/// What an `<f>` says beside its text.
#[derive(Clone, Copy, Default)]
struct FormulaHead {
    /// The shared group.
    si: Option<u32>,
    /// `t="array"`, `t="dataTable"`.
    array: bool,
    data_table: bool,
    /// The `ref` of one of these.
    range: Option<CellRange>,
    /// `ca="1"`.
    asked: bool,
}

impl FormulaHead {
    fn of(f: &BytesStart<'_>) -> Self {
        let t = attr_raw(f, b"t");
        let (array, data_table) = match t.as_deref() {
            Some(b"array") => (true, false),
            Some(b"dataTable") => (false, true),
            _ => (false, false),
        };
        let range = attr_raw(f, b"ref").filter(|_| array || data_table);
        Self {
            si: shared_si(f),
            array,
            data_table,
            range: range.and_then(|r| CellRange::parse(std::str::from_utf8(&r).ok()?)),
            asked: matches!(attr_raw(f, b"ca").as_deref(), Some(b"1" | b"true")),
        }
    }

    /// `None` for a formula of one cell. `dynamic`: its cell has a `cm`. The engine's own rule is
    /// `is_array` in `recalc.rs`.
    fn filled(&self, dynamic: bool, row: u32, col: u32) -> Option<Filled> {
        if !self.array && !self.data_table && !dynamic {
            return None;
        }
        let own = CellRange {
            first_row: row,
            first_col: col,
            last_row: row,
            last_col: col,
        };
        Some(Filled {
            range: self.range.filter(|r| r.contains(row, col)).unwrap_or(own),
            kept: !(self.array && dynamic && self.range.is_some()),
        })
    }
}

enum Child {
    V,
    F(FormulaHead),
    EmptyF(FormulaHead),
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
    /// The qualified name of the `extLst` just opened.
    Extensions(Vec<u8>),
    /// Raw start tag content and qualified name of an element kept as XML.
    Capture(Vec<u8>, Vec<u8>),
    /// Likewise, a print setting.
    Print(Vec<u8>, Vec<u8>),
    /// Likewise, the sheet's `<autoFilter>`.
    Filter(Vec<u8>, Vec<u8>),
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
        let mut custom_views = false;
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
                            row >= rows && self.sheet.cells.held() >= cells
                        }) {
                            self.stopped = Some(row);
                            return Ok(());
                        }
                        let full = self.max_cells.is_some_and(|n| self.sheet.cells.held() >= n);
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
                    let want =
                        reserve_cells(sheet.dimension, self.part_bytes, self.max_cells, self.head);
                    sheet.cells.reserve(want);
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
                            tooltip: attr(&e, b"tooltip").filter(|t| !t.is_empty()),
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
                b"ignoredError" if bool_attr(&e, b"numberStoredAsText") => {
                    let areas = attr_raw(&e, b"sqref").unwrap_or_default();
                    let areas = String::from_utf8_lossy(&areas);
                    let areas = areas.split_whitespace().filter_map(CellRange::parse);
                    sheet.number_text_ignored.extend(areas);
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
                // Custom views come after the sheet's own filter and carry their own.
                b"customSheetViews" => {
                    custom_views = true;
                    Tag::Other
                }
                // The sheet's own filter, not a custom view's.
                b"autoFilter" if !custom_views && sheet.auto_filter.is_none() => {
                    if empty {
                        let mut xml = b"<".to_vec();
                        xml.extend_from_slice(e.as_bytes());
                        xml.extend_from_slice(b"/>");
                        sheet.auto_filter = parse_auto_filter(&xml);
                        Tag::Other
                    } else {
                        Tag::Filter(e.as_bytes().to_vec(), e.name().as_ref().as_bytes().to_vec())
                    }
                }
                // Sections with no view data: skipped without tokenising their content.
                b"extLst" if !empty => Tag::Extensions(e.name().as_ref().as_bytes().to_vec()),
                b"dataValidations" if !empty => Tag::Skip(e.name().as_ref().as_bytes().to_vec()),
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
                    if empty {
                        self.fast_blanks(&mut row, &mut next_col, in_row)?;
                    }
                }
                Tag::Row { r, meta } => {
                    if let Some(r) = r {
                        row = r;
                    }
                    next_col = 0;
                    // A row that is listed shows, unless it says otherwise, where the others are hidden.
                    let listed = || self.sheet.rows_hidden_by_default.then(RowMeta::default);
                    if let Some(m) = meta.or_else(listed) {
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
                Tag::Extensions(name) => self.extensions(&name)?,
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
                Tag::Filter(start, name) => {
                    let mut out = Vec::new();
                    self.capture(&start, &name, &mut out)?;
                    self.sheet.auto_filter = parse_auto_filter(&out);
                }
                Tag::Other => {}
            }
        }
        Ok(())
    }

    /// Reads the extensions up to the end of the element `name`: the conditional formats in them that go by a
    /// formula are kept with the others. What they say of data bars and icons is not read.
    fn extensions(&mut self, name: &[u8]) -> EResult<()> {
        loop {
            self.inner.clear();
            let start = match self
                .reader
                .read_event_into(&mut self.inner)
                .map_err(|e| e.to_string())?
            {
                Event::Start(e)
                    if e.local_name().as_ref().as_bytes() == b"conditionalFormatting" =>
                {
                    (e.as_bytes().to_vec(), e.name().as_ref().as_bytes().to_vec())
                }
                Event::End(e) if e.name().as_ref().as_bytes() == name => return Ok(()),
                Event::Eof => return Err("unexpected end inside <extLst>".into()),
                _ => continue,
            };
            let mut block = Vec::new();
            self.capture(&start.0, &start.1, &mut block)?;
            if crate::xlsx::cond_format::has_own_format(&block) {
                self.sheet.cf_xml.extend_from_slice(&block);
            }
        }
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
        let mut filled = None;
        let mut asked = false;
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
                        b"f" => Child::F(FormulaHead::of(&ch)),
                        b"is" => Child::Is,
                        _ => Child::Other(ch.name().as_ref().as_bytes().to_vec()),
                    },
                    Event::Empty(ch) if ch.local_name().as_ref().as_bytes() == b"f" => {
                        Child::EmptyF(FormulaHead::of(&ch))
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
                    Child::F(f) => {
                        self.read_text(b"f")?;
                        let text = std::mem::take(&mut self.text);
                        formula = self.formula(f.si, row, col, &text);
                        filled = f.filled(head.dynamic, row, col);
                        asked = f.asked;
                    }
                    Child::EmptyF(f) => {
                        formula = self.formula(f.si, row, col, "");
                        filled = f.filled(head.dynamic, row, col);
                        asked = f.asked;
                    }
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
        if let Some(filled) = filled {
            self.sheet.arrays.insert((row, col), filled);
        }
        if asked {
            self.sheet.asked.insert((row, col));
        }
        CellRange::grow(&mut self.sheet.used, row, col);
        // A formula shows a value even when the file did not store one.
        if !matches!(value, Raw::Empty) || formula != NO_FORMULA {
            CellRange::grow(&mut self.sheet.values, row, col);
        }
        if formula != NO_FORMULA && matches!(value, Raw::Empty) {
            self.sheet.uncached += 1;
        }
        if matches!(value, Raw::Empty) && formula == NO_FORMULA {
            self.note_blank(row, col, head.style);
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
