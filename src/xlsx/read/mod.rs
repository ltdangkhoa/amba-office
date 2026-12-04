//! Typed cell values of an xlsx workbook (TASK-901): the values reader the app uses where it
//! used calamine.
//!
//! [`Workbook`] wraps the view reader ([`ViewWorkbook`]): the package is read once, the sheet
//! list, shared strings (rich text flattened, phonetic runs dropped), styles and the 1904
//! date flag up front; each worksheet is parsed when asked for, by a streaming pass into a
//! compact sparse store. A [`Sheet`] is owned by the caller and dropped with it, so reading a
//! large book sheet by sheet keeps one sheet in memory.
//!
//! Values are typed like Excel stores them, with one interpretation added: a number whose
//! cell style has a date or time number format reads as [`Value::DateTime`].
//!
//! Formula cells hold the result cached in the file. A formula the producer saved without a
//! result reads as [`Value::Empty`] with [`Source::Uncached`]; [`Formulas::Evaluated`] asks
//! AMBA's evaluator for those cells instead (TASK-879).
//!
//! Coordinates are 0-based (`row`, `col`).

#[cfg(test)]
mod tests;

use std::borrow::Cow;
use std::path::Path;
use std::sync::{Arc, OnceLock};

use chrono::{Duration, NaiveDate, NaiveDateTime};

use super::style_table::StyleTable;
use super::view::{CellValue, ComputedValue, ViewSheet, ViewWorkbook};
use super::EResult;
use crate::numfmt::{self, Locale};

pub use super::view::{CellRange, SheetEntry, SheetKind, SheetState};

/// What a formula cell without a cached result reads as.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Formulas {
    /// The file's content only: such a cell is [`Value::Empty`] with [`Source::Uncached`].
    #[default]
    Cached,
    /// AMBA's evaluator computes such cells ([`Source::Evaluated`]). The sheet then stays
    /// cached in the workbook, with the sheets its formulas refer to.
    Evaluated,
}

/// Where a cell's value comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// Stored in the file: a constant, or a formula's cached result.
    Stored,
    /// A formula saved without a result; the value is [`Value::Empty`].
    Uncached,
    /// A formula saved without a result, computed by AMBA ([`Formulas::Evaluated`]).
    Evaluated,
}

/// A date or time: a serial number in the workbook's date system.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ExcelDateTime {
    /// Days since the epoch of the date system; the fraction is the time of day.
    pub serial: f64,
    /// The serial counts from 1904-01-01 (`workbookPr date1904`), not from 1900.
    pub date1904: bool,
}

/// Days between the 1900 and the 1904 epochs as Excel counts them.
const EPOCH_1904_IN_1900: f64 = 1462.0;

impl ExcelDateTime {
    /// The serial in the 1900 date system (what calamine and most tools report).
    pub fn serial_1900(&self) -> f64 {
        if self.date1904 {
            self.serial + EPOCH_1904_IN_1900
        } else {
            self.serial
        }
    }

    /// The calendar date and time, rounded to the millisecond. `None` for negative serials
    /// and for the 1900 system's fictitious days 0 (January 0) and 60 (February 29, 1900).
    pub fn to_naive(&self) -> Option<NaiveDateTime> {
        if !self.serial.is_finite() || self.serial < 0.0 {
            return None;
        }
        let ms = (self.serial * 86_400_000.0).round() as i64;
        let days = ms.div_euclid(86_400_000);
        let epoch = match (self.date1904, days) {
            (true, _) => NaiveDate::from_ymd_opt(1904, 1, 1)?,
            (false, 0) | (false, 60) => return None,
            (false, 1..=59) => NaiveDate::from_ymd_opt(1899, 12, 31)?,
            (false, _) => NaiveDate::from_ymd_opt(1899, 12, 30)?,
        };
        let midnight = epoch
            .checked_add_signed(Duration::days(days))?
            .and_hms_opt(0, 0, 0)?;
        midnight.checked_add_signed(Duration::milliseconds(ms.rem_euclid(86_400_000)))
    }
}

/// A typed cell value.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Value<'a> {
    /// No value: a style-only cell, or a formula without a cached result.
    Empty,
    /// A number whose number format is not a date or time.
    Number(f64),
    /// Shared, inline and formula strings; also ISO 8601 dates stored as `t="d"`.
    Text(&'a str),
    /// A logical value.
    Bool(bool),
    /// An error literal such as `#DIV/0!` or `#N/A`.
    Error(&'a str),
    /// A number whose number format shows a date, a time or a duration.
    DateTime(ExcelDateTime),
}

/// One cell present in the file.
#[derive(Clone, Debug, PartialEq)]
pub struct Cell<'a> {
    /// Row, 0-based.
    pub row: u32,
    /// Column, 0-based.
    pub col: u32,
    /// Index into `cellXfs` (`s`); 0 when the cell has none.
    pub style: u32,
    /// The value.
    pub value: Value<'a>,
    /// Formula text without the leading `=`; shared formulas expanded for this cell.
    pub formula: Option<Cow<'a, str>>,
    /// Where the value comes from.
    pub source: Source,
}

/// An xlsx workbook opened for reading values.
pub struct Workbook {
    view: ViewWorkbook,
    locale: Locale,
    styles: OnceLock<Arc<StyleTable>>,
}

impl Workbook {
    /// Reads the file at `path`; see [`Workbook::from_bytes`].
    pub fn open(path: impl AsRef<Path>) -> EResult<Self> {
        Ok(Self::wrap(ViewWorkbook::open(path)?))
    }

    /// Parses the package's workbook part, shared strings and styles. Worksheets are parsed
    /// by [`Workbook::sheet_at`].
    pub fn from_bytes(bytes: Vec<u8>) -> EResult<Self> {
        Ok(Self::wrap(ViewWorkbook::from_bytes(bytes)?))
    }

    fn wrap(view: ViewWorkbook) -> Self {
        Self {
            view,
            locale: Locale::default(),
            styles: OnceLock::new(),
        }
    }

    /// Sets the locale of [`Sheet::display_text`] (separators, built-in date formats).
    pub fn with_locale(mut self, locale: Locale) -> Self {
        self.locale = locale;
        self.styles = OnceLock::new();
        self
    }

    /// All sheets in tab order, hidden ones and chartsheets included.
    pub fn sheets(&self) -> &[SheetEntry] {
        self.view.sheets()
    }

    /// Sheet names in tab order.
    pub fn sheet_names(&self) -> Vec<String> {
        self.view.sheet_names()
    }

    /// Position of a sheet by exact name.
    pub fn sheet_index(&self, name: &str) -> Option<usize> {
        self.view.sheet_index(name)
    }

    /// The workbook uses the 1904 date system.
    pub fn date1904(&self) -> bool {
        self.view.date1904()
    }

    /// The sheet called `name`; see [`Workbook::sheet_at`].
    pub fn sheet(&self, name: &str, formulas: Formulas) -> EResult<Sheet> {
        let i = self
            .sheet_index(name)
            .ok_or_else(|| format!("no sheet named '{name}'"))?;
        self.sheet_at(i, formulas)
    }

    /// The sheet at tab position `index`. Chartsheets and other non-worksheet entries read
    /// as an empty sheet.
    pub fn sheet_at(&self, index: usize, formulas: Formulas) -> EResult<Sheet> {
        let cells = match formulas {
            Formulas::Cached => self.view.values_sheet(index)?,
            Formulas::Evaluated => self.view.sheet_at(index)?,
        };
        Ok(Sheet {
            cells,
            styles: self.styles()?,
            date1904: self.date1904(),
            evaluated: formulas == Formulas::Evaluated,
        })
    }

    fn styles(&self) -> EResult<Arc<StyleTable>> {
        if let Some(t) = self.styles.get() {
            return Ok(t.clone());
        }
        let t = self.view.style_table(self.locale)?;
        Ok(self.styles.get_or_init(|| t).clone())
    }
}

/// The cells of one worksheet.
pub struct Sheet {
    cells: Arc<ViewSheet>,
    styles: Arc<StyleTable>,
    date1904: bool,
    evaluated: bool,
}

impl Sheet {
    /// Bounding box of the cells with a value or a formula; `None` for a sheet without any.
    pub fn dimensions(&self) -> Option<CellRange> {
        self.cells.value_range()
    }

    /// Bounding box of every cell present, style-only cells included.
    pub fn used_range(&self) -> Option<CellRange> {
        self.cells.used_range()
    }

    /// Merged ranges.
    pub fn merges(&self) -> &[CellRange] {
        self.cells.merges()
    }

    /// Number of formula cells the file left without a cached result.
    pub fn uncached_formula_count(&self) -> usize {
        self.cells.uncached_formula_count()
    }

    /// Every cell present in the file, style-only cells included, row-major.
    pub fn cells(&self) -> impl Iterator<Item = Cell<'_>> + '_ {
        self.cells.raw_cells().map(|c| self.typed(c))
    }

    /// The cell at (row, col), if the file has one.
    pub fn cell(&self, row: u32, col: u32) -> Option<Cell<'_>> {
        let mut c = self.cells.cell(row, col)?;
        // `ViewSheet::cell` substitutes computed values; type the stored one.
        if c.formula.is_some() && self.cells.computed_cell(row, col).is_some() {
            c.value = CellValue::Empty;
        }
        Some(self.typed(c))
    }

    /// The text Excel shows for `cell`, from its number format (without column-width `#`
    /// filling).
    pub fn display_text(&self, cell: &Cell<'_>) -> String {
        let v = match cell.value {
            Value::Empty => numfmt::Value::Empty,
            Value::Number(n) => numfmt::Value::Number(n),
            Value::DateTime(d) => numfmt::Value::Number(d.serial),
            Value::Text(t) => numfmt::Value::Text(t),
            Value::Bool(b) => numfmt::Value::Bool(b),
            Value::Error(e) => numfmt::Value::Error(e),
        };
        self.styles.format_cell(cell.style, v).text
    }

    fn typed<'a>(&'a self, c: super::view::TileCell<'a>) -> Cell<'a> {
        let (value, source) = match c.value {
            CellValue::Empty if c.formula.is_some() => self.uncached(c.row, c.col, c.style),
            v => (self.number_kind(stored(v), c.style), Source::Stored),
        };
        Cell {
            row: c.row,
            col: c.col,
            style: c.style,
            value,
            formula: c.formula,
            source,
        }
    }

    fn uncached(&self, row: u32, col: u32, style: u32) -> (Value<'_>, Source) {
        let computed = self
            .evaluated
            .then(|| self.cells.computed_cell(row, col))
            .flatten();
        let value = match computed.map(|k| &k.value) {
            Some(ComputedValue::Number(n)) => Value::Number(*n),
            Some(ComputedValue::Text(t)) => Value::Text(t),
            Some(ComputedValue::Bool(b)) => Value::Bool(*b),
            Some(ComputedValue::Error(e)) if *e != super::view::NOT_COMPUTED => Value::Error(e),
            _ => return (Value::Empty, Source::Uncached),
        };
        (self.number_kind(value, style), Source::Evaluated)
    }

    /// A number in a date or time format becomes [`Value::DateTime`].
    fn number_kind<'a>(&self, v: Value<'a>, style: u32) -> Value<'a> {
        match v {
            Value::Number(n) if self.styles.num_format(style).is_date_time() => {
                Value::DateTime(ExcelDateTime {
                    serial: n,
                    date1904: self.date1904,
                })
            }
            v => v,
        }
    }
}

fn stored(v: CellValue<'_>) -> Value<'_> {
    match v {
        CellValue::Empty => Value::Empty,
        CellValue::Number(n) => Value::Number(n),
        CellValue::Text(t) => Value::Text(t),
        CellValue::Bool(b) => Value::Bool(b),
        CellValue::Error(e) => Value::Error(e),
    }
}
