//! Streams `content.xml`: the style sections are read whole, then every sheet, column, row and
//! cell is turned into the converter's model. Repeated empty rows and cells are never expanded.

use std::collections::{BTreeSet, HashMap};
use std::io::BufRead;

use chrono::NaiveDate;
use quick_xml::events::Event;
use quick_xml::Reader;

use super::dom;
use super::formula;
use super::model::{
    Book, Cell, ColInfo, DefinedName, Formula, RowInfo, Sheet, Value, XfTable, MAX_COLS, MAX_ROWS,
};
use super::styles::StyleSheet;
use super::{OdsError, Report, Unsupported};

/// Cells with a value or a formula kept per workbook; the rest are cut and reported. As many empty
/// cells with a format are kept beside them, so that these never take the place of a value.
pub(super) const MAX_CELLS: usize = 5_000_000;
/// An empty styled run longer than this is a column or row default, not a run of cells.
const MAX_STYLED_RUN: u32 = 100;
/// An empty row with its own height is expanded only up to this many repeats.
const MAX_ROW_INFO_RUN: u32 = 1000;

/// Elements whose text is not cell text.
const SKIPPED: &[&str] = &[
    "office:annotation",
    "draw:frame",
    "draw:custom-shape",
    "table:shapes",
    "office:forms",
    "table:content-validations",
    "table:conditional-formats",
    "table:database-ranges",
    "table:scenario",
];

/// Reads `content.xml`; a sheet named in `skip` keeps its name and visibility but none of its
/// columns, rows or cells (the `.ods` gate proves those sheets by their bytes).
pub(super) fn read<R: BufRead>(
    reader: &mut Reader<R>,
    styles: StyleSheet,
    report: &mut Report,
    skip: &BTreeSet<String>,
    max_cells: usize,
) -> Result<Book, OdsError> {
    let mut w = Walker::new(styles, report, max_cells);
    let mut buf = Vec::new();
    let mut skipped = Vec::new();
    loop {
        let event = reader
            .read_event_into(&mut buf)
            .map_err(|e| OdsError::Corrupt(e.to_string()))?;
        match event {
            Event::Start(e) => {
                let name = dom::name_of(&e);
                if matches!(
                    name.as_str(),
                    "office:automatic-styles" | "office:styles" | "office:font-face-decls"
                ) {
                    let e = e.into_owned();
                    let section = dom::read_subtree(reader, &e)
                        .map_err(|e| OdsError::Corrupt(e.to_string()))?;
                    w.styles.add(&section);
                } else {
                    let attrs = dom::attributes(&e);
                    let skipped_table = name == "table:table"
                        && w.skip == 0
                        && w.cur.is_none()
                        && attr(&attrs, "table:name").is_some_and(|n| skip.contains(n));
                    w.start(&name, &attrs, false);
                    if skipped_table {
                        let end = e.to_end().into_owned();
                        reader
                            .read_to_end_into(end.name(), &mut skipped)
                            .map_err(|e| OdsError::Corrupt(e.to_string()))?;
                        skipped.clear();
                        w.end(&name);
                    }
                }
            }
            Event::Empty(e) => w.start(&dom::name_of(&e), &dom::attributes(&e), true),
            Event::End(e) => w.end(&String::from_utf8_lossy(e.name().as_ref().as_bytes())),
            Event::Text(t) => w.text(&t),
            Event::GeneralRef(r) => {
                if let Ok(text) = crate::xml_ref::ref_text(&r) {
                    w.text(&text);
                }
            }
            Event::CData(t) => w.text(&t),
            Event::Eof => break,
            _ => {}
        }
        buf.clear();
    }
    Ok(w.finish())
}

#[derive(Default)]
struct Row {
    repeat: u32,
    info: RowInfo,
    cells: Vec<(u32, Cell)>,
    col: u32,
}

struct CellState {
    attrs: Vec<(String, String)>,
    covered: bool,
    text: String,
    paragraphs: u32,
    in_paragraph: bool,
    /// The last character written was a collapsible space.
    raw_tail: bool,
}

struct SheetState {
    sheet: Sheet,
    row: u32,
    declared_cols: u32,
    col_defaults: Vec<(u32, u32, Option<String>)>,
    open_row: Option<Row>,
}

struct Walker<'a> {
    styles: StyleSheet,
    xfs: Option<XfTable>,
    sheets: Vec<Sheet>,
    names: Vec<DefinedName>,
    date1904: bool,
    report: &'a mut Report,
    /// The most cells of each kind.
    max_cells: usize,
    filled_total: usize,
    blank_total: usize,
    formats_cut: bool,
    cur: Option<SheetState>,
    cell: Option<CellState>,
    skip: u32,
    /// Format index per (style name, fallback number format).
    xf_memo: HashMap<(Option<String>, Option<&'static str>), u32>,
}

fn attr<'a>(attrs: &'a [(String, String)], name: &str) -> Option<&'a str> {
    attrs
        .iter()
        .find(|(k, _)| k == name)
        .map(|(_, v)| v.as_str())
}

fn repeat(attrs: &[(String, String)], name: &str) -> u32 {
    attr(attrs, name)
        .and_then(|v| v.parse::<u32>().ok())
        .filter(|n| *n > 0)
        .unwrap_or(1)
}

impl<'a> Walker<'a> {
    fn new(styles: StyleSheet, report: &'a mut Report, max_cells: usize) -> Self {
        Self {
            styles,
            xfs: None,
            sheets: Vec::new(),
            names: Vec::new(),
            date1904: false,
            report,
            max_cells,
            filled_total: 0,
            blank_total: 0,
            formats_cut: false,
            cur: None,
            cell: None,
            skip: 0,
            xf_memo: HashMap::new(),
        }
    }

    fn finish(mut self) -> Book {
        let xfs = self
            .xfs
            .take()
            .unwrap_or_else(|| XfTable::new(&self.styles));
        Book {
            formats_cut: self.formats_cut,
            date1904: self.date1904,
            sheets: self.sheets,
            names: self.names,
            active: 0,
            xfs,
        }
    }

    fn start(&mut self, name: &str, attrs: &[(String, String)], empty: bool) {
        if self.skip > 0 {
            if !empty {
                self.skip += 1;
            }
            return;
        }
        if SKIPPED.contains(&name) {
            if !empty {
                self.skip = 1;
            }
            return;
        }
        match name {
            "table:null-date" => {
                self.date1904 =
                    attr(attrs, "table:date-value").is_some_and(|d| d.starts_with("1904-"));
            }
            "table:named-range" => {
                if let (Some(n), Some(a)) = (
                    attr(attrs, "table:name"),
                    attr(attrs, "table:cell-range-address"),
                ) {
                    if let Ok(reference) = formula::reference(a) {
                        self.names.push(DefinedName {
                            name: n.to_string(),
                            reference,
                        });
                    }
                }
            }
            // A named range whose cells were deleted (saved as `of:=#REF!`); other named
            // expressions are not read.
            "table:named-expression" => {
                if let (Some(n), Some("of:=#REF!")) =
                    (attr(attrs, "table:name"), attr(attrs, "table:expression"))
                {
                    self.names.push(DefinedName {
                        name: n.to_string(),
                        reference: "#REF!".to_string(),
                    });
                }
            }
            "table:table" => {
                let xfs = &mut self.xfs;
                xfs.get_or_insert_with(|| XfTable::new(&self.styles));
                let hidden = self.styles.table_hidden(attr(attrs, "table:style-name"));
                let sheet = Sheet::new(
                    attr(attrs, "table:name").unwrap_or("Sheet").to_string(),
                    hidden,
                );
                self.cur = Some(SheetState {
                    sheet,
                    row: 0,
                    declared_cols: 0,
                    col_defaults: Vec::new(),
                    open_row: None,
                });
                if empty {
                    self.end_table();
                }
            }
            "table:table-column" => self.column(attrs),
            "table:table-row" => {
                let hidden = matches!(attr(attrs, "table:visibility"), Some("collapse" | "filter"));
                let size = self.styles.row_height(attr(attrs, "table:style-name"));
                let info = RowInfo {
                    height: size.map(|s| s.0),
                    custom: size.is_some_and(|s| !s.1),
                    hidden,
                };
                if let Some(s) = self.cur.as_mut() {
                    s.open_row = Some(Row {
                        repeat: repeat(attrs, "table:number-rows-repeated"),
                        info,
                        ..Row::default()
                    });
                }
                if empty {
                    self.end_row();
                }
            }
            "table:table-cell" | "table:covered-table-cell"
                if self.cur.as_ref().is_some_and(|s| s.open_row.is_some()) =>
            {
                self.cell = Some(CellState {
                    attrs: attrs.to_vec(),
                    covered: name == "table:covered-table-cell",
                    text: String::new(),
                    paragraphs: 0,
                    in_paragraph: false,
                    raw_tail: false,
                });
                if empty {
                    self.end_cell();
                }
            }
            "text:p" | "text:h" => {
                if let Some(c) = self.cell.as_mut() {
                    if c.paragraphs > 0 {
                        c.text.push('\n');
                    }
                    c.paragraphs += 1;
                    c.in_paragraph = !empty;
                    c.raw_tail = false;
                }
            }
            "text:s" => {
                if let Some(c) = self.cell.as_mut().filter(|c| c.in_paragraph) {
                    c.text
                        .push_str(&" ".repeat(repeat(attrs, "text:c").min(1000) as usize));
                    c.raw_tail = false;
                }
            }
            "text:tab" | "text:line-break" => {
                if let Some(c) = self.cell.as_mut().filter(|c| c.in_paragraph) {
                    c.text.push(if name == "text:tab" { '\t' } else { '\n' });
                    c.raw_tail = false;
                }
            }
            _ => {}
        }
    }

    fn end(&mut self, name: &str) {
        if self.skip > 0 {
            self.skip -= 1;
            return;
        }
        match name {
            "table:table" => self.end_table(),
            "table:table-row" => self.end_row(),
            "table:table-cell" | "table:covered-table-cell" => self.end_cell(),
            "text:p" | "text:h" => {
                if let Some(c) = self.cell.as_mut() {
                    if c.raw_tail {
                        c.text.pop();
                    }
                    c.in_paragraph = false;
                }
            }
            _ => {}
        }
    }

    /// Raw text: ODF collapses runs of white space to one space and drops it at the ends of
    /// a paragraph (`text:s` carries real spaces).
    fn text(&mut self, text: &str) {
        if self.skip > 0 {
            return;
        }
        let Some(c) = self.cell.as_mut().filter(|c| c.in_paragraph) else {
            return;
        };
        for ch in text.chars() {
            if matches!(ch, ' ' | '\t' | '\n' | '\r') {
                let at_start = c.text.is_empty() || c.text.ends_with('\n');
                if !c.raw_tail && !at_start {
                    c.text.push(' ');
                    c.raw_tail = true;
                }
            } else {
                c.text.push(ch);
                c.raw_tail = false;
            }
        }
    }

    fn column(&mut self, attrs: &[(String, String)]) {
        let Some(s) = self.cur.as_mut() else { return };
        let n = repeat(attrs, "table:number-columns-repeated");
        let first = s.declared_cols;
        s.declared_cols = s.declared_cols.saturating_add(n).min(MAX_COLS);
        if first >= MAX_COLS {
            return;
        }
        let last = s.declared_cols - 1;
        let default = attr(attrs, "table:default-cell-style-name").map(str::to_string);
        let xf = match &default {
            Some(_) => self.xf_for(default.as_deref(), None),
            None => 0,
        };
        let s = self.cur.as_mut().expect("sheet is open");
        let width = self
            .styles
            .column_width(attr(attrs, "table:style-name"))
            .map(|pt| (((pt / 0.75 - 5.0) / 7.0).max(0.0) * 100.0).round() / 100.0);
        let hidden = matches!(attr(attrs, "table:visibility"), Some("collapse" | "filter"));
        s.col_defaults.push((first, last, default));
        if width.is_some() || xf != 0 || hidden {
            s.sheet.cols.push(ColInfo {
                first,
                last,
                width,
                xf,
                hidden,
            });
        }
    }

    fn xf_for(&mut self, style: Option<&str>, fallback: Option<&'static str>) -> u32 {
        let key = (style.map(str::to_string), fallback);
        if let Some(&i) = self.xf_memo.get(&key) {
            return i;
        }
        let props = self.styles.cell(style);
        let xfs = self.xfs.get_or_insert_with(|| XfTable::new(&self.styles));
        let i = xfs.intern(&props, fallback, &self.styles);
        self.xf_memo.insert(key, i);
        i
    }

    fn end_cell(&mut self) {
        let Some(cell) = self.cell.take() else { return };
        let Some(s) = self.cur.as_ref() else { return };
        let (sheet_name, srow) = (s.sheet.name.clone(), s.row);
        let col = s.open_row.as_ref().map_or(0, |r| r.col);
        let column_style = s
            .col_defaults
            .iter()
            .find(|(f, l, _)| (*f..=*l).contains(&col))
            .and_then(|d| d.2.clone());
        let a = &cell.attrs;
        let n = repeat(a, "table:number-columns-repeated");

        let (value, fallback) = self.value(&cell);
        let style = attr(a, "table:style-name")
            .map(str::to_string)
            .or(column_style);
        let xf = self.xf_for(style.as_deref(), fallback);
        let formula = self.formula(&cell, sheet_name, srow, col);
        let blank = value == Value::Blank && formula.is_none();

        let s = self.cur.as_mut().expect("sheet is open");
        let row = s.open_row.as_mut().expect("row is open");
        row.col = row.col.saturating_add(n);
        if col >= MAX_COLS {
            return;
        }
        // A merge counts even when its anchor is empty.
        let (cs, rs) = (
            repeat(a, "table:number-columns-spanned"),
            repeat(a, "table:number-rows-spanned"),
        );
        if !cell.covered && (cs > 1 || rs > 1) {
            let last_row = srow.saturating_add(rs - 1).min(MAX_ROWS - 1);
            let last_col = col.saturating_add(cs - 1).min(MAX_COLS - 1);
            s.sheet.merges.push((srow, col, last_row, last_col));
        }
        if blank && (cell.covered || xf == 0 || n > MAX_STYLED_RUN) {
            return;
        }
        for k in 0..n.min(MAX_COLS - col) {
            row.cells.push((
                col + k,
                Cell {
                    xf,
                    value: value.clone(),
                    formula: copy_formula(&formula, k == 0),
                },
            ));
        }
    }

    /// The value of a cell and the number format its type needs when its style names none.
    fn value(&self, cell: &CellState) -> (Value, Option<&'static str>) {
        let a = &cell.attrs;
        let text = || cell.text.clone();
        let number = |v: Option<&str>| {
            v.and_then(|v| v.parse::<f64>().ok())
                .filter(|n| n.is_finite())
        };
        if attr(a, "calcext:value-type") == Some("error") {
            return (Value::Error(text()), None);
        }
        match attr(a, "office:value-type") {
            Some("float") => (
                number(attr(a, "office:value")).map_or(Value::Blank, Value::Number),
                None,
            ),
            Some("percentage") => (
                number(attr(a, "office:value")).map_or(Value::Blank, Value::Number),
                Some("0%"),
            ),
            Some("currency") => (
                number(attr(a, "office:value")).map_or(Value::Blank, Value::Number),
                Some("#,##0.00"),
            ),
            Some("date") => {
                match attr(a, "office:date-value").and_then(|d| date_serial(d, self.date1904)) {
                    Some(n) => (
                        Value::Number(n),
                        Some(
                            if attr(a, "office:date-value").is_some_and(|d| d.contains('T')) {
                                "yyyy-mm-dd hh:mm:ss"
                            } else {
                                "yyyy-mm-dd"
                            },
                        ),
                    ),
                    None => (Value::Text(text()), None),
                }
            }
            Some("time") => match attr(a, "office:time-value").and_then(duration_days) {
                Some(n) => (Value::Number(n), Some("hh:mm:ss")),
                None => (Value::Text(text()), None),
            },
            Some("boolean") => (
                Value::Bool(attr(a, "office:boolean-value") == Some("true")),
                None,
            ),
            Some("string") => (
                Value::Text(attr(a, "office:string-value").map_or_else(text, str::to_string)),
                None,
            ),
            _ if !cell.text.is_empty() => (Value::Text(text()), None),
            _ => (Value::Blank, None),
        }
    }

    fn formula(&mut self, cell: &CellState, sheet: String, row: u32, col: u32) -> Option<Formula> {
        let text = attr(&cell.attrs, "table:formula")?;
        match formula::to_a1(text) {
            Ok(f) => {
                let (cs, rs) = (
                    repeat(&cell.attrs, "table:number-matrix-columns-spanned"),
                    repeat(&cell.attrs, "table:number-matrix-rows-spanned"),
                );
                if attr(&cell.attrs, "table:number-matrix-columns-spanned").is_some() {
                    let to = format!("{}{}", super::col_name(col + cs - 1), row + rs);
                    return Some(Formula::Array(f, format!("{}:{to}", super::a1(row, col))));
                }
                Some(Formula::Plain(f))
            }
            Err(token) => {
                self.report.unsupported.push(Unsupported {
                    sheet,
                    cell: super::a1(row, col),
                    token,
                });
                None
            }
        }
    }

    fn end_row(&mut self) {
        let Some(s) = self.cur.as_mut() else { return };
        let Some(row) = s.open_row.take() else { return };
        let first = s.row;
        s.row = s.row.saturating_add(row.repeat).min(MAX_ROWS);
        if first >= MAX_ROWS {
            return;
        }
        let times = row.repeat.min(MAX_ROWS - first);
        let has_info = row.info.hidden || row.info.height.is_some();
        if row.cells.is_empty() {
            if has_info && times <= MAX_ROW_INFO_RUN {
                for r in 0..times {
                    s.sheet.rows.insert(first + r, row.info);
                }
            }
            return;
        }
        let is_blank = |c: &Cell| c.value == Value::Blank && c.formula.is_none();
        let blank = row.cells.iter().filter(|(_, c)| is_blank(c)).count();
        let filled = row.cells.len() - blank;
        for r in 0..times {
            let blanks_fit = self.blank_total + blank <= self.max_cells;
            self.formats_cut |= !blanks_fit;
            if filled == 0 && !blanks_fit {
                return;
            }
            if self.filled_total + filled > self.max_cells {
                self.report.truncated = true;
                return;
            }
            self.filled_total += filled;
            if blanks_fit {
                self.blank_total += blank;
            }
            if has_info {
                s.sheet.rows.insert(first + r, row.info);
            }
            for (col, cell) in &row.cells {
                if !blanks_fit && is_blank(cell) {
                    continue;
                }
                s.sheet.cells.insert(
                    (first + r, *col),
                    Cell {
                        xf: cell.xf,
                        value: cell.value.clone(),
                        // An array formula spans its own range; a repeated row repeats values.
                        formula: copy_formula(&cell.formula, r == 0),
                    },
                );
            }
        }
    }

    fn end_table(&mut self) {
        if let Some(s) = self.cur.take() {
            self.sheets.push(s.sheet);
        }
    }
}

/// An ODF date or date-time as a spreadsheet serial number.
pub(super) fn date_serial(value: &str, date1904: bool) -> Option<f64> {
    let (date, time) = match value.split_once('T') {
        Some((d, t)) => (d, Some(t)),
        None => (value, None),
    };
    let mut parts = date.splitn(3, '-');
    let (y, m, d) = (
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
    );
    let day = NaiveDate::from_ymd_opt(y, m, d)?;
    let epoch = if date1904 {
        NaiveDate::from_ymd_opt(1904, 1, 1)?
    } else {
        NaiveDate::from_ymd_opt(1899, 12, 30)?
    };
    let mut days = day.signed_duration_since(epoch).num_days() as f64;
    // Excel's 1900 system counts a 29 February 1900 that never existed.
    if !date1904 && day < NaiveDate::from_ymd_opt(1900, 3, 1)? {
        days -= 1.0;
    }
    if let Some(t) = time {
        let t = t.trim_end_matches('Z');
        let mut it = t.splitn(3, ':');
        let h: f64 = it.next()?.parse().ok()?;
        let mi: f64 = it.next()?.parse().ok()?;
        let s: f64 = it.next().map_or(Some(0.0), |s| s.parse().ok())?;
        days += (h * 3600.0 + mi * 60.0 + s) / 86_400.0;
    }
    Some(days)
}

/// An ISO 8601 duration (`PT12H30M00S`, `P1DT2H`) as days.
pub(super) fn duration_days(value: &str) -> Option<f64> {
    let (negative, rest) = match value.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, value),
    };
    let rest = rest.strip_prefix('P')?;
    let (date, time) = rest.split_once('T').unwrap_or((rest, ""));
    let mut days = 0.0;
    if !date.is_empty() {
        days += date.strip_suffix('D')?.parse::<f64>().ok()?;
    }
    let mut num = String::new();
    for c in time.chars() {
        match c {
            'H' => days += num.parse::<f64>().ok()? / 24.0,
            'M' => days += num.parse::<f64>().ok()? / 1440.0,
            'S' => days += num.parse::<f64>().ok()? / 86_400.0,
            c => {
                num.push(c);
                continue;
            }
        }
        num.clear();
    }
    Some(if negative { -days } else { days })
}

/// A formula for a repeated cell or row: array formulas stay on the first copy.
fn copy_formula(f: &Option<Formula>, first: bool) -> Option<Formula> {
    match f {
        Some(Formula::Plain(text)) => Some(Formula::Plain(text.clone())),
        Some(Formula::Array(text, range)) if first => {
            Some(Formula::Array(text.clone(), range.clone()))
        }
        _ => None,
    }
}
