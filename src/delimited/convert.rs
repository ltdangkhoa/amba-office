//! Conversions: a delimited file to an in-memory xlsx package (as [`crate::ods::convert`]
//! does for OpenDocument), and a worksheet to CSV or TSV text.

use std::fmt::Write as _;

use super::edit::{needs_quotes, quote_into, LineEnding};
use super::typed::TypedValue;
use super::view::{DelimitedView, SHEET_NAME};
use crate::numfmt::Value;
use crate::xlsx::sheets::{clean_sheet_name, validate_sheet_name};
use crate::xlsx::style_table::StyleTable;
use crate::xlsx::view::{CellValue, ViewSheet};
use crate::xlsx::EResult;
use crate::xlsx_pack::{esc, package, t_el, NS, REL_NS};

/// Styles of the converted package: General, `0%`, `0.00%`, the short date.
const STYLES_XML: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><fonts count="1"><font><sz val="11"/><name val="Calibri"/><family val="2"/></font></fonts><fills count="2"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill></fills><borders count="1"><border><left/><right/><top/><bottom/><diagonal/></border></borders><cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs><cellXfs count="4"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/><xf numFmtId="9" fontId="0" fillId="0" borderId="0" xfId="0" applyNumberFormat="1"/><xf numFmtId="10" fontId="0" fillId="0" borderId="0" xfId="0" applyNumberFormat="1"/><xf numFmtId="14" fontId="0" fillId="0" borderId="0" xfId="0" applyNumberFormat="1"/></cellXfs><cellStyles count="1"><cellStyle name="Normal" xfId="0" builtinId="0"/></cellStyles></styleSheet>"#;

/// A delimited file as an xlsx package with one sheet ([`SHEET_NAME`]), so the xlsx readers,
/// viewers and editors open it. Every field is a text cell, unless the view has
/// [`super::Typing`]: then numbers, percentages (`0%` or `0.00%`), dates (the short date
/// format) and booleans are values. The automatic column widths of the view are kept.
/// Honours a preview's deadline and cancel token when called inside one.
///
/// ```
/// use amba_office::delimited::{to_xlsx, DelimitedView, ViewOptions};
///
/// let view = DelimitedView::open(b"Name,Amount\nAn,1.50\n".to_vec(), &ViewOptions::default());
/// let xlsx = to_xlsx(&view).unwrap();
/// let book = amba_office::xlsx::view::ViewWorkbook::from_bytes(xlsx).unwrap();
/// assert_eq!(book.sheets()[0].name, "Sheet 1");
/// ```
pub fn to_xlsx(view: &DelimitedView) -> EResult<Vec<u8>> {
    to_xlsx_named(view, SHEET_NAME)
}

/// [`to_xlsx`] with a name for the sheet. The error of a name that a workbook does not take (over 31
/// characters, or with one of `[ ] : * ? / \`) says why.
pub fn to_xlsx_named(view: &DelimitedView, name: &str) -> EResult<Vec<u8>> {
    let name = clean_sheet_name(name);
    validate_sheet_name(&name)?;
    let layout = view.layout();
    let mut s = String::with_capacity(view.text().len() * 2 + 1024);
    let _ = write!(
        s,
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<worksheet xmlns="{NS}" xmlns:r="{REL_NS}">"#
    );
    if let (Some(r), Some(c)) = (layout.last_row, layout.last_col) {
        let _ = write!(s, r#"<dimension ref="A1:{}"/>"#, a1(r, c));
    }
    if !layout.cols.is_empty() {
        s.push_str("<cols>");
        for run in &layout.cols {
            let _ = write!(
                s,
                r#"<col min="{}" max="{}" width="{}" customWidth="1"/>"#,
                run.first + 1,
                run.last + 1,
                run.size
            );
        }
        s.push_str("</cols>");
    }
    s.push_str("<sheetData>");
    let mut col_names: Vec<String> = Vec::new();
    for (i, (row, rec)) in view.rows(0..view.row_count()).enumerate() {
        if crate::preview::guard::expired_every(i, 1024) {
            return Err("stopped: the preview deadline passed or it was cancelled".into());
        }
        if rec.iter().all(String::is_empty) {
            continue;
        }
        let r = row + 1;
        let _ = write!(s, r#"<row r="{r}">"#);
        for (c, field) in rec.iter().enumerate() {
            if field.is_empty() {
                continue;
            }
            while col_names.len() <= c {
                col_names.push(crate::a1::col_idx_to_letters(col_names.len() + 1));
            }
            let at = &col_names[c];
            match view.value_of(field) {
                TypedValue::Number(n) => {
                    let _ = write!(s, r#"<c r="{at}{r}"><v>{n}</v></c>"#);
                }
                TypedValue::Percent(n) => {
                    let whole = ((n * 100.0).round() - n * 100.0).abs() < 1e-9;
                    let style = if whole { 1 } else { 2 };
                    let _ = write!(s, r#"<c r="{at}{r}" s="{style}"><v>{n}</v></c>"#);
                }
                TypedValue::Date(n) => {
                    let _ = write!(s, r#"<c r="{at}{r}" s="3"><v>{n}</v></c>"#);
                }
                TypedValue::Bool(b) => {
                    let _ = write!(s, r#"<c r="{at}{r}" t="b"><v>{}</v></c>"#, u8::from(b));
                }
                _ => {
                    let _ = write!(
                        s,
                        r#"<c r="{at}{r}" t="inlineStr"><is>{}</is></c>"#,
                        t_el(field)
                    );
                }
            }
        }
        s.push_str("</row>");
    }
    s.push_str("</sheetData></worksheet>");
    let workbook = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<workbook xmlns="{NS}" xmlns:r="{REL_NS}"><sheets><sheet name="{}" sheetId="1" r:id="rId1"/></sheets></workbook>"#,
        esc(&name)
    );
    let sst = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<sst xmlns="{NS}" count="0" uniqueCount="0"/>"#
    );
    package(&workbook, STYLES_XML, &sst, &[s]).map_err(|e| e.to_string())
}

fn a1(row: u32, col: u32) -> String {
    format!(
        "{}{}",
        crate::a1::col_idx_to_letters(col as usize + 1),
        row + 1
    )
}

/// How [`sheet_to_csv`] writes a worksheet.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CsvExport {
    /// The delimiter. Default `,`.
    pub delimiter: char,
    /// Start with a UTF-8 BOM, as Excel's "CSV UTF-8" does. Default on.
    pub bom: bool,
    /// The line end after each record. Default CRLF.
    pub line_ending: LineEnding,
}

impl Default for CsvExport {
    fn default() -> CsvExport {
        CsvExport {
            delimiter: ',',
            bom: true,
            line_ending: LineEnding::CrLf,
        }
    }
}

impl CsvExport {
    /// Tab-delimited text (TSV), UTF-8 with a BOM, CRLF.
    pub fn tsv() -> CsvExport {
        CsvExport {
            delimiter: '\t',
            ..CsvExport::default()
        }
    }

    /// Sets [`CsvExport::bom`].
    pub fn with_bom(mut self, bom: bool) -> CsvExport {
        self.bom = bom;
        self
    }

    /// Sets [`CsvExport::line_ending`].
    pub fn with_line_ending(mut self, line_ending: LineEnding) -> CsvExport {
        self.line_ending = line_ending;
        self
    }
}

/// A worksheet as CSV (or TSV) bytes, UTF-8: the text each cell shows through its number
/// format (as Excel's "CSV UTF-8" writes it, never `####` for a narrow column), from A1 to
/// the last cell with a value, every record padded to the same number of fields. Formula
/// cells give their cached (or computed) value. `table` is the workbook's
/// [`crate::xlsx::view::ViewWorkbook::style_table`] for the locale the texts are written in.
pub fn sheet_to_csv(sheet: &ViewSheet, table: &StyleTable, opts: &CsvExport) -> Vec<u8> {
    let mut cells: Vec<(u32, u32, String)> = Vec::new();
    let (mut last_row, mut last_col) = (None::<u32>, 0u32);
    for c in sheet.scan_values(0..u32::MAX, 0..u32::MAX) {
        if c.value == CellValue::Empty {
            continue;
        }
        let text = table.format_cell(c.style, value_of(c.value)).text;
        if text.is_empty() {
            continue;
        }
        last_row = Some(c.row);
        last_col = last_col.max(c.col);
        cells.push((c.row, c.col, text));
    }
    let mut out = String::new();
    if opts.bom {
        out.push('\u{feff}');
    }
    let Some(last_row) = last_row else {
        return out.into_bytes();
    };
    let delim = opts.delimiter;
    let eol = opts.line_ending.as_str();
    let mut it = cells.into_iter().peekable();
    for row in 0..=last_row {
        for col in 0..=last_col {
            if col > 0 {
                out.push(delim);
            }
            if let Some((_, _, text)) = it.next_if(|(r, c, _)| (*r, *c) == (row, col)) {
                if needs_quotes(&text, delim) {
                    quote_into(&mut out, &text);
                } else {
                    out.push_str(&text);
                }
            }
        }
        out.push_str(eol);
    }
    out.into_bytes()
}

fn value_of(v: CellValue<'_>) -> Value<'_> {
    crate::xlsx::paint::format_value(v)
}
