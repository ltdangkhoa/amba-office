//! Read-only xlsx reader for viewers (ADR-092).
//!
//! [`ViewWorkbook::open`] reads the package once into memory and parses only what every view
//! needs: the sheet list (`xl/workbook.xml` and its relationships), the shared strings, the
//! 1904 date flag and the number format id of each cell style. Worksheets are parsed lazily,
//! on the first [`ViewWorkbook::sheet`] call, by a streaming `quick-xml` pass (no DOM), into a
//! compact sparse cell store ([`ViewSheet`]).
//!
//! The reader exposes raw data only:
//! - per cell: the value (cached result for formula cells), the formula text, and the style
//!   index (`s`, an index into `cellXfs`). Dates stay serial numbers; resolving styles and
//!   number formats is a separate layer.
//! - per sheet: merges, column widths, row heights, hidden rows and columns, the frozen pane
//!   and the used range. Row heights include Excel's automatic heights for larger fonts and
//!   wrapped text, applied when the sheet loads (`autosize.rs` holds the rules).
//!
//! Shared formulas are expanded per member on request, translating the master's relative
//! references on characters (never bytes), so non-ASCII text in a master formula is safe.
//!
//! Coordinates are 0-based (`row`, `col`) unless a name says otherwise.

mod auto_filter;
mod chart_summary;
mod charts;
mod compute;
mod drawing_link;
mod head;
mod hit;
mod layout;
mod list_source;
pub(in crate::xlsx) mod live;
mod named;
mod notes;
mod outdated;
mod outside;
mod parsed;
mod print_setup;
mod range;
mod refresh;
mod sheet;
mod source;
mod spill_ranges;
mod validation;
mod xml;

// A sheet filter's rows on the parsed sheet, and the view after a filter splice.
pub mod filter_plan;
mod filter_refresh;

#[cfg(any(test, feature = "test-support"))]
#[doc(hidden)]
pub mod corpus;

/// Corpus of the fidelity harness (`examples/fidelity_corpus.rs`).
#[cfg(any(test, feature = "test-support"))]
#[doc(hidden)]
pub mod fidelity;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_autosize;
#[cfg(test)]
mod tests_bench;
#[cfg(test)]
mod tests_blanks;
#[cfg(test)]
mod tests_cells_hook;
#[cfg(test)]
mod tests_cells_patch;
#[cfg(test)]
mod tests_charts;
#[cfg(test)]
mod tests_compute;
#[cfg(test)]
mod tests_drawing_clamp;
#[cfg(test)]
pub(crate) mod tests_drawings;
#[cfg(test)]
mod tests_filter_blanks;
#[cfg(test)]
mod tests_hit;
#[cfg(test)]
mod tests_memory;
#[cfg(test)]
pub(crate) mod tests_shape_links;
#[cfg(test)]
mod tests_shape_overflow;
#[cfg(test)]
mod tests_shape_shadow;
#[cfg(test)]
mod tests_styles_patch;

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};

use quick_xml::events::Event;
use zip::ZipArchive;

pub use auto_filter::{parse_auto_filter, SheetTable};
pub use chart_summary::{ChartAxisTitles, ChartSeriesSummary, ChartSummary, OTHER_CHART_TYPE};
pub(crate) use charts::BookCells;
pub use charts::{CellPoint, SheetChart, WorkbookTheme, MAX_SHEET_CHARTS};
pub use compute::{ComputedCell, ComputedValue, MAX_COMPUTE_CELLS, NOT_COMPUTED};
pub use drawing_link::{DrawingLink, LinkPlace};
pub use head::{HeadLayout, SheetHead, HEAD_MIN_CELLS};
pub use hit::{row_height_px, SheetGrid, SheetHit, HEADER_HEIGHT};
pub use layout::{sheet_layout, AxisRun, LayoutTable, LayoutTableStyleOptions, SheetLayout};
pub use parsed::MAX_PARSED_SHEETS;
pub use print_setup::{DefinedName, HeaderFooter, Margins, Orientation, PageOrder, PageSetup};
pub use refresh::SheetRefresh;
#[cfg(any(test, not(feature = "bundled-fonts")))]
pub(crate) use sheet::twin_width_pt;
pub use sheet::{
    col_width_px, line_height_pt, max_digit_width, text_width_px, width_from_base_col_width,
    CellRange, ColSpan, Frozen, Hyperlink, RowMeta, Tile, TileCell, ViewSheet, DEFAULT_COL_WIDTH,
    DEFAULT_ROW_HEIGHT, MAX_DIGIT_WIDTH_PX,
};
pub(crate) use sheet::{ScanCell, SheetTail};
pub use spill_ranges::{parse_spill_ranges, SpillRange};
pub use validation::{
    parse_data_rules, parse_list_rules, ErrorStyle, ListRule, SheetRule, ValidationList,
    MAX_LIST_ITEMS,
};
pub use xml::SharedStrings;

use super::style_table::StyleTable;
use super::EResult;
use crate::numfmt::Locale;
use crate::zip_limits::{self, Limits};
use parsed::ParsedSheets;
use source::Source;
use xml::{attr, attr_local, bool_attr, resolve_target, xml_reader};

/// Visibility of a sheet tab (`<sheet state>`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SheetState {
    /// Shown as a tab (no `state` attribute, or `visible`). JSON `"visible"`.
    Visible,
    /// `hidden`: the user can unhide it from Excel's UI. JSON `"hidden"`.
    Hidden,
    /// `veryHidden`: only code can unhide it. JSON `"veryHidden"`.
    VeryHidden,
}

/// What a `<sheet>` entry points to. Only worksheets have cells; the others read as empty.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SheetKind {
    /// A grid of cells (`.../worksheet` relationship, or no relationship at all).
    Worksheet,
    /// A sheet holding a single chart.
    Chartsheet,
    /// Any other relationship type (dialog sheets, macro sheets, …).
    Other,
}

/// One entry of the workbook's sheet list, in tab order.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct SheetEntry {
    /// The tab name, as written in `<sheet name>`.
    pub name: String,
    /// Tab visibility.
    pub state: SheetState,
    /// What the entry points to.
    pub kind: SheetKind,
    /// Package part of the sheet (`xl/worksheets/sheet1.xml`), when the relationship exists.
    pub part: Option<String>,
}

/// A cell value as stored in the file. Formula cells hold their cached result.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CellValue<'a> {
    /// No cell, or a cell without a value (style only).
    Empty,
    /// Numbers and dates (serial numbers; see [`ViewWorkbook::date1904`]).
    Number(f64),
    /// Shared, inline and formula (`t="str"`) strings, and ISO dates (`t="d"`).
    Text(&'a str),
    /// A boolean (`t="b"`).
    Bool(bool),
    /// Error literal such as `#DIV/0!`.
    Error(&'a str),
}

impl CellValue<'_> {
    /// True for [`CellValue::Empty`].
    pub fn is_empty(&self) -> bool {
        matches!(self, CellValue::Empty)
    }
}

/// An xlsx package opened for viewing. Cheap to share (`Arc`); sheets load on first use and
/// the [`MAX_PARSED_SHEETS`] most recently used stay parsed. Opened from a path, the view
/// reads parts from the file as needed instead of holding the package.
pub struct ViewWorkbook {
    archive: Archive,
    sheets: Vec<SheetEntry>,
    loaded: ParsedSheets,
    sst: Arc<SharedStrings>,
    date1904: bool,
    active_tab: usize,
    defined_names: Vec<DefinedName>,
    xf_num_fmt_ids: Vec<u32>,
    num_fmt_codes: HashMap<u32, String>,
    styles_part: Option<String>,
    theme_part: Option<String>,
    /// Resolved style tables, one per locale asked for (see [`ViewWorkbook::style_table`]).
    style_tables: Mutex<Vec<(Locale, Arc<StyleTable>)>>,
    /// Display values of uncached formulas are computed one evaluation at a time (`compute.rs`).
    compute_lock: Mutex<()>,
    /// For the marks of saved values that may be out of date (`outdated.rs`).
    outdated: outdated::Outdated,
    /// `calcMode="manual"`: a value with a formula stays until the workbook is calculated.
    by_hand: bool,
    values_wait: bool,
    /// The moment of the view, and the values that depend on it (`live.rs`).
    times: live::Times,
    /// List validation rules by sheet index, parsed on first use (`validation.rs`).
    validations: Mutex<Vec<(usize, Arc<Vec<SheetRule>>)>>,
    /// The value sets of list sources, built on the first check (`validation.rs`).
    list_sets: Mutex<Vec<(validation::ListSetKey, Option<Arc<validation::ListSet>>)>>,
    /// Cells kept per worksheet ([`ViewSheet::parse_capped`]); `None` reads every cell.
    max_cells: Option<usize>,
}

impl ViewWorkbook {
    /// Opens the file at `path`; see [`ViewWorkbook::from_bytes`]. The package is not held:
    /// parts are read from the file when needed, and reading fails once the file changes.
    pub fn open(path: impl AsRef<Path>) -> EResult<Self> {
        let source =
            Source::file(path.as_ref()).map_err(|e| format!("cannot read workbook: {e}"))?;
        Self::from_source(source, &Limits::VIEW)
    }

    /// Parses the workbook part, its relationships, the shared strings and the style list.
    /// Worksheets are not read until [`ViewWorkbook::sheet`]. Errors with
    /// `package_too_large` when the package is over [`Limits::VIEW`]: the defaults, except
    /// that a worksheet part, which is streamed rather than held, may inflate up to the
    /// package limit.
    pub fn from_bytes(bytes: Vec<u8>) -> EResult<Self> {
        Self::from_bytes_with_limits(bytes, &Limits::VIEW)
    }

    /// [`ViewWorkbook::from_bytes`] with caller-chosen package size limits, checked against
    /// the sizes the package declares (the zip reader stops any entry that inflates past its
    /// declared size, and whole parts are also counted as they are read).
    pub fn from_bytes_with_limits(bytes: Vec<u8>, limits: &Limits) -> EResult<Self> {
        Self::from_source(Source::bytes(bytes), limits)
    }

    /// [`ViewWorkbook::from_bytes_with_limits`] over bytes shared with the caller (no copy).
    pub(crate) fn from_shared_with_limits(bytes: Arc<[u8]>, limits: &Limits) -> EResult<Self> {
        Self::from_source(Source::shared(bytes), limits)
    }

    /// Keeps at most about `max_cells` cells of each worksheet parsed from now on (a
    /// preview's thumbnail): the rest of a sheet's rows are skipped.
    pub(crate) fn with_cell_cap(mut self, max_cells: usize) -> Self {
        self.max_cells = Some(max_cells);
        self
    }

    fn from_source(source: Source, limits: &Limits) -> EResult<Self> {
        let mut archive =
            ZipArchive::new(source).map_err(|e| format!("not an xlsx package: {e}"))?;
        zip_limits::check_archive(&mut archive, limits)?;

        let wb_part =
            office_document_part(&mut archive).unwrap_or_else(|| super::WORKBOOK.to_string());
        let rels = read_rels(&mut archive, &rels_part_of(&wb_part))?;
        let wb_xml = read_part(&mut archive, &wb_part)?.ok_or("workbook part missing")?;
        let book = parse_workbook(&wb_xml, &rels)?;

        let by_type = |suffix: &str| {
            rels.iter()
                .find(|r| r.ty.ends_with(suffix))
                .map(|r| r.target.clone())
        };
        let sst = match by_type("/sharedStrings") {
            Some(part) => match open_entry(&mut archive, &part)? {
                Some(r) => xml::parse_shared_strings(r)?,
                None => SharedStrings::default(),
            },
            None => SharedStrings::default(),
        };
        let styles_part = by_type("/styles");
        let theme_part = by_type("/theme");
        let (xf_num_fmt_ids, num_fmt_codes) = match by_type("/styles") {
            Some(part) => match read_part(&mut archive, &part)? {
                Some(x) => parse_num_fmts(&x)?,
                None => Default::default(),
            },
            None => Default::default(),
        };

        let loaded = ParsedSheets::new(book.sheets.len());
        Ok(Self {
            // A clone has no open file handle.
            archive: archive.clone(),
            sheets: book.sheets,
            loaded,
            sst: Arc::new(sst),
            date1904: book.date1904,
            active_tab: book.active_tab,
            defined_names: book.defined_names,
            xf_num_fmt_ids,
            num_fmt_codes,
            styles_part,
            theme_part,
            style_tables: Mutex::new(Vec::new()),
            compute_lock: Mutex::new(()),
            outdated: outdated::Outdated::new(book.recalculates),
            by_hand: book.by_hand,
            values_wait: book.values_wait,
            times: live::Times::default(),
            validations: Mutex::new(Vec::new()),
            list_sets: Mutex::new(Vec::new()),
            max_cells: None,
        })
    }

    /// The workbook's resolved cell styles ([`StyleTable`]) for `locale`, read from the
    /// package on first use and cached for the workbook's lifetime (one table per locale).
    pub fn style_table(&self, locale: Locale) -> EResult<Arc<StyleTable>> {
        let mut cache = self.style_tables.lock().unwrap_or_else(|p| p.into_inner());
        if let Some((_, t)) = cache.iter().find(|(l, _)| *l == locale) {
            return Ok(t.clone());
        }
        let mut archive = self.archive.clone();
        let styles = match &self.styles_part {
            Some(p) => read_part(&mut archive, p)?,
            None => None,
        };
        let theme = match &self.theme_part {
            Some(p) => read_part(&mut archive, p)?,
            None => None,
        };
        let mut table = match styles {
            Some(xml) => StyleTable::parse(&xml, theme.as_deref(), locale)?,
            None => StyleTable::default_for(locale),
        };
        table.date1904 = self.date1904;
        let table = Arc::new(table);
        cache.push((locale, table.clone()));
        Ok(table)
    }

    /// A style table for its fonts and alignment, which do not depend on the locale: the
    /// first one already resolved, else the default locale's.
    fn font_table(&self) -> EResult<Arc<StyleTable>> {
        let cached = self
            .style_tables
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .first()
            .map(|(_, t)| t.clone());
        match cached {
            Some(t) => Ok(t),
            None => self.style_table(Locale::default()),
        }
    }

    /// How many sheets are parsed and kept right now (at most [`MAX_PARSED_SHEETS`]).
    pub fn parsed_sheet_count(&self) -> usize {
        self.loaded.count()
    }

    /// All sheets in tab order, hidden ones included.
    pub fn sheets(&self) -> &[SheetEntry] {
        &self.sheets
    }

    /// Sheet names in tab order.
    pub fn sheet_names(&self) -> Vec<String> {
        self.sheets.iter().map(|s| s.name.clone()).collect()
    }

    /// Index of the tab selected when the file was saved (`workbookView activeTab`).
    pub fn active_tab(&self) -> usize {
        self.active_tab.min(self.sheets.len().saturating_sub(1))
    }

    /// The workbook's defined names (`definedNames`), print areas and titles included.
    pub fn defined_names(&self) -> &[DefinedName] {
        &self.defined_names
    }

    /// The workbook uses the 1904 date system (`workbookPr date1904`): serial 0 is 1904-01-01.
    pub fn date1904(&self) -> bool {
        self.date1904
    }

    /// The workbook is calculated by hand (`calcMode="manual"`) and was changed since: formulas may show
    /// an old value until [`Op::Calculate`](crate::xlsx::ops::Op::Calculate).
    pub fn values_wait(&self) -> bool {
        self.values_wait
    }

    /// The shared string table.
    pub fn shared_strings(&self) -> &SharedStrings {
        &self.sst
    }

    /// `numFmtId` of each `cellXfs` entry, indexed by a cell's style index. Formatting values
    /// is left to the style layer.
    pub fn xf_num_fmt_ids(&self) -> &[u32] {
        &self.xf_num_fmt_ids
    }

    /// The custom format codes of `<numFmts>`, by `numFmtId` (built-in ids are not listed).
    pub fn num_fmt_codes(&self) -> &HashMap<u32, String> {
        &self.num_fmt_codes
    }

    /// `numFmtId` and, for a custom format, its code, of a cell style index.
    pub fn style_num_fmt(&self, style: u32) -> (u32, Option<&str>) {
        let id = self
            .xf_num_fmt_ids
            .get(style as usize)
            .copied()
            .unwrap_or(0);
        (id, self.num_fmt_codes.get(&id).map(String::as_str))
    }

    /// Position of a sheet by exact name.
    pub fn sheet_index(&self, name: &str) -> Option<usize> {
        self.sheets.iter().position(|s| s.name == name)
    }

    /// The sheet called `name`, parsed on first use.
    pub fn sheet(&self, name: &str) -> EResult<Arc<ViewSheet>> {
        let i = self
            .sheet_index(name)
            .ok_or_else(|| format!("no sheet named '{name}'"))?;
        self.sheet_at(i)
    }

    /// The sheet at tab position `index`, parsed on first use. Chartsheets and other
    /// non-worksheet entries read as an empty sheet. Formulas the file left without a cached
    /// value get display values computed by AMBA on first use (`compute.rs`), and in a view that
    /// knows the time ([`ViewWorkbook::with_clock`]) so do those that depend on it (`live.rs`).
    ///
    /// Within a [`Stop`](crate::stop::Stop) reading the cells may be given up, with nothing of the
    /// sheet kept.
    pub fn sheet_at(&self, index: usize) -> EResult<Arc<ViewSheet>> {
        let sheet = self.loaded_sheet(index)?;
        let _whole = crate::preview::guard::whole();
        self.tell_outside(index, &sheet);
        self.calculate_time(index, &sheet);
        if sheet.uncached > 0 && sheet.computed.get().is_none() && !sheet.is_calculated() {
            self.compute_values(index);
        }
        self.mark_outdated(index, &sheet);
        Ok(sheet)
    }

    /// [`ViewWorkbook::sheet_at`] for a caller inside a preview scope (`crate::preview`) whose
    /// cancel token or deadline may stop it: reading a sheet that is not parsed yet stops
    /// between rows (every 256) once the scope trips, and fails without keeping anything of
    /// the sheet. Once its cells are read, the sheet's layout and computed values are made
    /// outside the scope, so the sheet kept is always whole.
    pub(crate) fn sheet_at_stoppable(&self, index: usize) -> EResult<Arc<ViewSheet>> {
        let sheet = self.loaded_sheet_with(index, true)?;
        {
            let _whole = crate::preview::guard::unguarded();
            self.tell_outside(index, &sheet);
        }
        if sheet.uncached > 0 && sheet.computed.get().is_none() {
            let _whole = crate::preview::guard::unguarded();
            self.compute_values(index);
        }
        let _whole = crate::preview::guard::unguarded();
        self.mark_outdated(index, &sheet);
        Ok(sheet)
    }

    /// The parsed sheet at `index`, without computing anything.
    fn loaded_sheet(&self, index: usize) -> EResult<Arc<ViewSheet>> {
        self.loaded_sheet_with(index, false)
    }

    /// [`Self::loaded_sheet`]; with `whole_layout`, the layout after the cells are read runs
    /// outside the caller's preview scope.
    fn loaded_sheet_with(&self, index: usize, whole_layout: bool) -> EResult<Arc<ViewSheet>> {
        let entry = self
            .sheets
            .get(index)
            .ok_or_else(|| format!("no sheet at index {index}"))?;
        if let Some(s) = self.loaded.get(index) {
            return Ok(s);
        }
        let mut slot = self.loaded.slot(index).ok_or("no sheet slot")?;
        if let Some(s) = slot.as_ref() {
            return Ok(s.clone());
        }
        let sheet = match (&entry.part, entry.kind) {
            (Some(part), SheetKind::Worksheet) => {
                let mut archive = self.archive.clone();
                let mut parsed = match open_entry(&mut archive, part)? {
                    Some(r) => {
                        let size = r.get_ref().size();
                        ViewSheet::parse_capped(r, self.sst.clone(), self.max_cells, size)?
                    }
                    None => ViewSheet::empty(self.sst.clone()),
                };
                let _whole = match whole_layout {
                    true => Some(crate::preview::guard::unguarded()),
                    false => crate::preview::guard::whole(),
                };
                self.lay_out(&mut archive, part, &mut parsed);
                parsed
            }
            _ => ViewSheet::empty(self.sst.clone()),
        };
        let sheet = Arc::new(sheet);
        *slot = Some(sheet.clone());
        drop(slot);
        self.loaded.filled(index);
        Ok(sheet)
    }

    /// The cells of the sheet at `index` for a values reader (`xlsx::read`): the cached
    /// sheet when a view already loaded it, otherwise a fresh parse that is neither cached
    /// nor laid out (no automatic row heights, no hyperlink targets, nothing computed), so
    /// reading a large book sheet by sheet holds one sheet at a time.
    pub(crate) fn values_sheet(&self, index: usize) -> EResult<Arc<ViewSheet>> {
        let entry = self
            .sheets
            .get(index)
            .ok_or_else(|| format!("no sheet at index {index}"))?;
        if let Some(s) = self.loaded.get(index) {
            return Ok(s);
        }
        let sheet = match (&entry.part, entry.kind) {
            (Some(part), SheetKind::Worksheet) => {
                let mut archive = self.archive.clone();
                let parsed = match open_entry(&mut archive, part)? {
                    Some(r) => ViewSheet::parse(r, self.sst.clone())?,
                    None => ViewSheet::empty(self.sst.clone()),
                };
                parsed
            }
            _ => ViewSheet::empty(self.sst.clone()),
        };
        Ok(Arc::new(sheet))
    }
}

impl ViewWorkbook {
    /// The workbook after a resize written as `bytes`: sheet `index` gets the new
    /// `<cols>` element and row tags ([`ViewSheet`] patched in memory), every other parsed
    /// sheet, the shared strings and the style tables are reused. The open view then follows
    /// the write without parsing the sheet again.
    pub fn with_sheet_sizes(
        &self,
        bytes: Vec<u8>,
        index: usize,
        cols_xml: Option<&[u8]>,
        rows: &[(u32, Vec<u8>)],
    ) -> EResult<Self> {
        self.with_sheet_sizes_from(Source::bytes(bytes), index, cols_xml, rows)
    }

    /// [`ViewWorkbook::with_sheet_sizes`] for a resize already written to the file at
    /// `path`: the new view reads that file as needed, like [`ViewWorkbook::open`].
    pub fn with_sheet_sizes_at(
        &self,
        path: impl AsRef<Path>,
        index: usize,
        cols_xml: Option<&[u8]>,
        rows: &[(u32, Vec<u8>)],
    ) -> EResult<Self> {
        let source =
            Source::file(path.as_ref()).map_err(|e| format!("cannot read workbook: {e}"))?;
        self.with_sheet_sizes_from(source, index, cols_xml, rows)
    }

    fn with_sheet_sizes_from(
        &self,
        source: Source,
        index: usize,
        cols_xml: Option<&[u8]>,
        rows: &[(u32, Vec<u8>)],
    ) -> EResult<Self> {
        let mut archive =
            ZipArchive::new(source).map_err(|e| format!("not an xlsx package: {e}"))?;
        // The same limits as opening the view: the patched sheet is streamed, not held.
        zip_limits::check_archive(&mut archive, &Limits::VIEW)?;
        let loaded = self.loaded.snapshot();
        let mut slot = loaded
            .slot(index)
            .ok_or_else(|| format!("no sheet at index {index}"))?;
        let patched = {
            match slot.as_ref() {
                Some(s) => Some(Arc::new(s.with_sizes(
                    cols_xml,
                    rows,
                    &*self.font_table()?,
                )?)),
                None => None,
            }
        };
        // A sheet never loaded is parsed from the new bytes on first use.
        *slot = patched;
        drop(slot);
        Ok(Self {
            archive: archive.clone(),
            sheets: self.sheets.clone(),
            loaded,
            sst: self.sst.clone(),
            date1904: self.date1904,
            active_tab: self.active_tab,
            defined_names: self.defined_names.clone(),
            xf_num_fmt_ids: self.xf_num_fmt_ids.clone(),
            num_fmt_codes: self.num_fmt_codes.clone(),
            styles_part: self.styles_part.clone(),
            theme_part: self.theme_part.clone(),
            style_tables: Mutex::new(
                self.style_tables
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .clone(),
            ),
            compute_lock: Mutex::new(()),
            outdated: self.outdated.again(),
            by_hand: self.by_hand,
            values_wait: self.values_wait,
            times: self.times.after(&[]),
            validations: Mutex::new(Vec::new()),
            list_sets: Mutex::new(Vec::new()),
            max_cells: self.max_cells,
        })
    }

    /// The view after a cell edit spliced into sheet `index` and written to the file at
    /// `path` ([`crate::xlsx::cell_patch::edit_cells_fast`]). Such an edit changes only
    /// that sheet's cells and appends to the shared strings and the cell styles, so every
    /// other parsed sheet is kept as it is (the indexes it holds stay valid); the shared
    /// strings, formats and workbook part are read again, the edited sheet is parsed from
    /// the new file on first use, and the caches built from cell values (style tables,
    /// list validations) start over. When the sheet list changed, the whole view is read
    /// again.
    pub fn with_sheet_cells_at(&self, path: impl AsRef<Path>, index: usize) -> EResult<Self> {
        Ok(self.reopened(path.as_ref(), &[index])?.0)
    }

    /// [`ViewWorkbook::with_sheet_cells_at`], and whether the other parsed sheets were kept
    /// (false: the sheet list changed and the view was read again whole).
    fn reopened(&self, path: &Path, edited: &[usize]) -> EResult<(Self, bool)> {
        if let Some(index) = edited.iter().find(|i| **i >= self.sheets.len()) {
            return Err(format!("no sheet at index {index}"));
        }
        let mut fresh = Self::open(path)?;
        fresh.max_cells = self.max_cells;
        fresh.outdated.late_as(&self.outdated);
        let same_sheets = fresh.sheets.len() == self.sheets.len()
            && fresh
                .sheets
                .iter()
                .zip(&self.sheets)
                .all(|(a, b)| a.name == b.name && a.part == b.part);
        if !same_sheets {
            return Ok((fresh.with_clock(self.clock()), false));
        }
        fresh.times = self.times.after(edited);
        let loaded = self.loaded.snapshot();
        for index in edited {
            if let Some(mut slot) = loaded.slot(*index) {
                *slot = None;
            }
        }
        fresh.loaded = loaded;
        fresh.forget_outside(self, edited);
        // A name for a part of a table may stand for other cells now.
        let fixed = |n: &DefinedName| !crate::xlsx::names::in_table(&n.value);
        if fresh.defined_names == self.defined_names && fresh.defined_names.iter().all(fixed) {
            fresh.outdated = fresh.outdated.after(&self.outdated, edited);
        }
        Ok((fresh, true))
    }
}

// ─── Package helpers ───

struct Rel {
    id: String,
    ty: String,
    target: String,
}

fn rels_part_of(part: &str) -> String {
    match part.rsplit_once('/') {
        Some((dir, file)) => format!("{dir}/_rels/{file}.rels"),
        None => format!("_rels/{part}.rels"),
    }
}

/// The package, read from the caller's bytes or from the file (`source.rs`).
type Archive = ZipArchive<Source>;

fn find_entry(archive: &Archive, part: &str) -> Option<usize> {
    let want = part.trim_start_matches('/');
    archive.index_for_name(want).or_else(|| {
        // Some writers differ in case or use backslashes.
        (0..archive.len()).find(|&i| {
            archive
                .name_for_index(i)
                .and_then(Result::ok)
                .is_some_and(|n| n.replace('\\', "/").eq_ignore_ascii_case(want))
        })
    })
}

/// A streaming reader over a part (decompressed on the fly), or `None` when it is missing.
/// A decompressing reader over one part of the package.
type EntryReader<'a> = std::io::BufReader<zip::read::ZipFile<'a, Source>>;

fn open_entry<'a>(archive: &'a mut Archive, part: &str) -> EResult<Option<EntryReader<'a>>> {
    let Some(i) = find_entry(archive, part) else {
        return Ok(None);
    };
    let f = archive
        .by_index(i)
        .map_err(|e| format!("cannot open {part}: {e}"))?;
    Ok(Some(std::io::BufReader::with_capacity(64 * 1024, f)))
}

fn read_part(archive: &mut Archive, part: &str) -> EResult<Option<Vec<u8>>> {
    let Some(i) = find_entry(archive, part) else {
        return Ok(None);
    };
    let mut f = archive
        .by_index(i)
        .map_err(|e| format!("cannot open {part}: {e}"))?;
    Ok(Some(zip_limits::read_entry_limited(
        &mut f,
        &Limits::default(),
        &mut 0,
    )?))
}

fn office_document_part(archive: &mut Archive) -> Option<String> {
    read_rels(archive, "_rels/.rels")
        .ok()?
        .into_iter()
        .find(|r| r.ty.ends_with("/officeDocument"))
        .map(|r| r.target)
}

/// Relationships of a part, with targets resolved to package paths (no leading `/`).
fn read_rels(archive: &mut Archive, rels_part: &str) -> EResult<Vec<Rel>> {
    let Some(bytes) = read_part(archive, rels_part)? else {
        return Ok(Vec::new());
    };
    let base = rels_part
        .split_once("_rels/")
        .map(|(dir, _)| dir.to_string())
        .unwrap_or_default();
    let mut reader = xml_reader(&bytes[..]);
    let mut buf = Vec::new();
    let mut out = Vec::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e) | Event::Empty(e))
                if e.local_name().as_ref().as_bytes() == b"Relationship" =>
            {
                if attr(&e, b"TargetMode").as_deref() == Some("External") {
                    continue;
                }
                if let (Some(id), Some(ty), Some(target)) =
                    (attr(&e, b"Id"), attr(&e, b"Type"), attr(&e, b"Target"))
                {
                    out.push(Rel {
                        id,
                        ty,
                        target: resolve_target(&base, &target),
                    });
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(format!("{rels_part}: {e}")),
            _ => {}
        }
        buf.clear();
    }
    Ok(out)
}

/// The hyperlink relationships of a part, external or not: id, target as written, external.
fn read_link_rels(archive: &mut Archive, rels_part: &str) -> Vec<drawing_link::LinkRel> {
    let Ok(Some(bytes)) = read_part(archive, rels_part) else {
        return Vec::new();
    };
    let mut reader = xml_reader(&bytes[..]);
    let mut buf = Vec::new();
    let mut out = Vec::new();
    while let Ok(ev) = reader.read_event_into(&mut buf) {
        match ev {
            Event::Start(e) | Event::Empty(e)
                if e.local_name().as_ref().as_bytes() == b"Relationship" =>
            {
                let link = attr(&e, b"Type").is_some_and(|t| t.ends_with("/hyperlink"));
                if let (true, Some(id), Some(target)) = (link, attr(&e, b"Id"), attr(&e, b"Target"))
                {
                    let external = attr(&e, b"TargetMode").as_deref() == Some("External");
                    out.push(drawing_link::LinkRel {
                        id,
                        target,
                        external,
                    });
                }
            }
            Event::Eof => break,
            _ => {}
        }
        buf.clear();
    }
    out
}

/// The external relationships (`TargetMode="External"`) of a part: id and target as written.
fn read_external_rels(archive: &mut Archive, rels_part: &str) -> Vec<(String, String)> {
    let Ok(Some(bytes)) = read_part(archive, rels_part) else {
        return Vec::new();
    };
    let mut reader = xml_reader(&bytes[..]);
    let mut buf = Vec::new();
    let mut out = Vec::new();
    while let Ok(ev) = reader.read_event_into(&mut buf) {
        match ev {
            Event::Start(e) | Event::Empty(e)
                if e.local_name().as_ref().as_bytes() == b"Relationship" =>
            {
                if attr(&e, b"TargetMode").as_deref() == Some("External") {
                    if let (Some(id), Some(target)) = (attr(&e, b"Id"), attr(&e, b"Target")) {
                        out.push((id, target));
                    }
                }
            }
            Event::Eof => break,
            _ => {}
        }
        buf.clear();
    }
    out
}

struct BookInfo {
    sheets: Vec<SheetEntry>,
    date1904: bool,
    active_tab: usize,
    defined_names: Vec<DefinedName>,
    /// `calcPr fullCalcOnLoad`: the workbook is to be calculated when it is opened.
    recalculates: bool,
    /// `calcMode="manual"`.
    by_hand: bool,
    /// `calcMode="manual"` and `calcCompleted="0"`: see [`ViewWorkbook::values_wait`].
    values_wait: bool,
}

fn parse_workbook(bytes: &[u8], rels: &[Rel]) -> EResult<BookInfo> {
    let mut reader = xml_reader(bytes);
    let mut buf = Vec::new();
    let mut info = BookInfo {
        sheets: Vec::new(),
        date1904: false,
        active_tab: 0,
        defined_names: Vec::new(),
        recalculates: false,
        by_hand: false,
        values_wait: false,
    };
    // The defined name whose formula text is being read.
    let mut name: Option<DefinedName> = None;
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) if e.local_name().as_ref().as_bytes() == b"definedName" => {
                name = Some(DefinedName {
                    name: attr(&e, b"name").unwrap_or_default(),
                    local_sheet: attr(&e, b"localSheetId").and_then(|v| v.parse().ok()),
                    value: String::new(),
                    hidden: bool_attr(&e, b"hidden"),
                });
            }
            Ok(Event::Text(t)) if name.is_some() => {
                if let Some(n) = name.as_mut() {
                    n.value.push_str(&t);
                }
            }
            Ok(Event::GeneralRef(r)) if name.is_some() => {
                if let (Some(n), Ok(v)) = (name.as_mut(), crate::xml_ref::ref_text(&r)) {
                    n.value.push_str(&v);
                }
            }
            Ok(Event::End(e)) if e.local_name().as_ref().as_bytes() == b"definedName" => {
                if let Some(n) = name.take() {
                    info.defined_names.push(n);
                }
            }
            Ok(Event::Start(e) | Event::Empty(e)) => match e.local_name().as_ref().as_bytes() {
                b"calcPr" => {
                    info.recalculates = bool_attr(&e, b"fullCalcOnLoad");
                    let completed = attr(&e, b"calcCompleted");
                    info.by_hand = attr(&e, b"calcMode").as_deref() == Some("manual");
                    info.values_wait =
                        info.by_hand && matches!(completed.as_deref(), Some("0" | "false"));
                }
                b"workbookPr" => info.date1904 = bool_attr(&e, b"date1904"),
                b"workbookView" => {
                    info.active_tab = attr(&e, b"activeTab")
                        .and_then(|v| v.parse().ok())
                        .unwrap_or(0)
                }
                b"sheet" => {
                    let name = attr(&e, b"name").unwrap_or_default();
                    let state = match attr(&e, b"state").as_deref() {
                        Some("hidden") => SheetState::Hidden,
                        Some("veryHidden") => SheetState::VeryHidden,
                        _ => SheetState::Visible,
                    };
                    let rel = attr_local(&e, b"id").and_then(|id| rels.iter().find(|r| r.id == id));
                    let kind = match rel.map(|r| r.ty.rsplit('/').next().unwrap_or("")) {
                        Some("worksheet") => SheetKind::Worksheet,
                        Some("chartsheet") => SheetKind::Chartsheet,
                        // Without a relationship, assume a worksheet at the usual place.
                        None => SheetKind::Worksheet,
                        _ => SheetKind::Other,
                    };
                    info.sheets.push(SheetEntry {
                        name,
                        state,
                        kind,
                        part: rel.map(|r| r.target.clone()),
                    });
                }
                _ => {}
            },
            Ok(Event::Eof) => break,
            Err(e) => return Err(format!("workbook.xml: {e}")),
            _ => {}
        }
        buf.clear();
    }
    Ok(info)
}

/// `numFmtId` of each `<cellXfs><xf>`, and the custom codes of `<numFmts>`.
fn parse_num_fmts(bytes: &[u8]) -> EResult<(Vec<u32>, HashMap<u32, String>)> {
    let mut reader = xml_reader(bytes);
    let mut buf = Vec::new();
    let mut in_cell_xfs = false;
    let mut out = Vec::new();
    let mut codes = HashMap::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e) | Event::Empty(e))
                if e.local_name().as_ref().as_bytes() == b"numFmt" =>
            {
                if let (Some(id), Some(code)) = (
                    attr(&e, b"numFmtId").and_then(|v| v.parse().ok()),
                    attr(&e, b"formatCode"),
                ) {
                    codes.insert(id, code);
                }
            }
            Ok(Event::Start(e)) if e.local_name().as_ref().as_bytes() == b"cellXfs" => {
                in_cell_xfs = true
            }
            Ok(Event::End(e)) if e.local_name().as_ref().as_bytes() == b"cellXfs" => break,
            Ok(Event::Start(e) | Event::Empty(e))
                if in_cell_xfs && e.local_name().as_ref().as_bytes() == b"xf" =>
            {
                out.push(
                    attr(&e, b"numFmtId")
                        .and_then(|v| v.parse().ok())
                        .unwrap_or(0),
                );
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(format!("styles.xml: {e}")),
            _ => {}
        }
        buf.clear();
    }
    Ok((out, codes))
}
