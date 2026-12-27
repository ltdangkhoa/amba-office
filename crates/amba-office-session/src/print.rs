//! Printing spreadsheets: a PDF of the chosen sheets, the layout and the pages of a print
//! preview, and the choices of a print dialog saved as the page setup of the file.
//!
//! [`PrintOverrides`] are the choices of the dialog. [`Session::print_layout`],
//! [`Session::print_page`] and [`Session::print_pdf`] print with them and leave the file alone.
//! [`plan_page_setup`] makes them operations, for [`Session::plan_and_apply`] or
//! [`Session::apply_ops`]: one write, one step to undo.
//!
//! Where a PDF goes is up to the app: it gets the bytes.

use std::path::Path;
use std::sync::Arc;

use amba_office::a1::col_idx_to_letters;
use amba_office::numfmt::Locale;
use amba_office::xlsx::ops::{Op, PageSetupSpec};
use amba_office::xlsx::print::{
    workbook_page, workbook_plans, Band, PrintOptions, SheetPlan, SheetSelection,
};
use amba_office::xlsx::view::{Margins, Orientation, PageSetup, ViewWorkbook};
use serde::{Deserialize, Serialize};

use crate::pdf;
use crate::sheet::unreadable;
use crate::{Session, SessionError, Target};

/// Whether files with the extension `ext` (lower case, no dot) are printed by their page setup.
/// The older formats and delimited files are not.
pub fn is_printable_workbook(ext: &str) -> bool {
    matches!(ext, "xlsx" | "xlsm" | "xltx" | "xltm")
}

/// Which sheets to print.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq, Default)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[non_exhaustive]
pub enum PrintSheets {
    /// Every visible worksheet.
    #[default]
    All,
    /// The sheet active when the file was saved.
    Active,
    /// These sheets, in this order.
    Named {
        /// Their names.
        names: Vec<String>,
    },
}

impl From<&PrintSheets> for SheetSelection {
    fn from(sheets: &PrintSheets) -> SheetSelection {
        match sheets {
            PrintSheets::All => SheetSelection::All,
            PrintSheets::Active => SheetSelection::Active,
            PrintSheets::Named { names } => SheetSelection::Named(names.clone()),
        }
    }
}

/// The choices of a print dialog. `None` keeps what the file says.
#[derive(Debug, Clone, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct PrintOverrides {
    /// `"portrait"` or `"landscape"`.
    pub orientation: Option<String>,
    /// The `paperSize` code of the file format (1 Letter, 9 A4, …).
    pub paper_size: Option<u32>,
    /// A fixed scale in percent.
    pub scale: Option<u32>,
    /// Fit to this many pages wide (0 = automatic).
    pub fit_to_width: Option<u32>,
    /// Fit to this many pages tall (0 = automatic).
    pub fit_to_height: Option<u32>,
    /// A1 references; `""` prints the used range.
    pub print_area: Option<String>,
    /// Rows repeated on every page, `"1:3"`; `""` for none.
    pub title_rows: Option<String>,
    /// Columns repeated on every page, `"A:B"`; `""` for none.
    pub title_cols: Option<String>,
    /// Print the gridlines.
    pub grid_lines: Option<bool>,
    /// Print row numbers and column letters.
    pub headings: Option<bool>,
    /// Centre between the left and right margins.
    pub center_horizontally: Option<bool>,
    /// Centre between the top and bottom margins.
    pub center_vertically: Option<bool>,
    /// Inches: left, right, top, bottom, header, footer.
    pub margins: Option<[f64; 6]>,
}

/// The options of a print job: the overrides, the locale of numbers and dates, and the file
/// name that headers show, which without its extension is also the title of the PDF.
///
/// They hold no creation date, so the same file gives the same PDF. An app that wants one sets
/// [`PrintOptions::creation_date`].
pub fn print_options(
    overrides: Option<&PrintOverrides>,
    locale: Locale,
    file_name: &str,
) -> PrintOptions {
    let mut o = PrintOptions::default();
    o.locale = locale;
    o.file_name = Some(file_name.to_string());
    o.title = Path::new(file_name)
        .file_stem()
        .map(|s| s.to_string_lossy().to_string());
    let Some(v) = overrides else {
        return o;
    };
    o.orientation = match v.orientation.as_deref() {
        Some("landscape") => Some(Orientation::Landscape),
        Some("portrait") => Some(Orientation::Portrait),
        _ => None,
    };
    o.paper_size = v.paper_size;
    o.scale = v.scale;
    o.fit_to_width = v.fit_to_width;
    o.fit_to_height = v.fit_to_height;
    o.print_area = v.print_area.clone();
    o.title_rows = v.title_rows.clone();
    o.title_cols = v.title_cols.clone();
    o.grid_lines = v.grid_lines;
    o.headings = v.headings;
    o.center_horizontally = v.center_horizontally;
    o.center_vertically = v.center_vertically;
    o.margins = v
        .margins
        .map(|[left, right, top, bottom, header, footer]| Margins {
            left,
            right,
            top,
            bottom,
            header,
            footer,
        });
    o
}

/// How one sheet of a print job prints.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct PrintedSheet {
    /// Its name.
    pub name: String,
    /// How many pages it takes.
    pub pages: usize,
    /// The width of a page in points, orientation applied.
    pub width: f32,
    /// The height of a page in points.
    pub height: f32,
    /// The scale of the content in percent.
    pub scale: u32,
    /// The page setup used: the file's, with the overrides.
    pub setup: PageSetup,
    /// The printed areas (`A1:H40`, comma separated).
    pub print_area: String,
    /// The repeated rows (`1:3`) or `""`.
    pub title_rows: String,
    /// The repeated columns (`A:B`) or `""`.
    pub title_cols: String,
}

/// The pages of a print job.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct PrintLayout {
    /// The pages of all sheets together.
    pub total: usize,
    /// The sheets in the order they print.
    pub sheets: Vec<PrintedSheet>,
}

fn rows_a1(b: Option<Band>) -> String {
    b.map(|b| format!("{}:{}", b.first + 1, b.last + 1))
        .unwrap_or_default()
}

fn cols_a1(b: Option<Band>) -> String {
    let letters = |c: u32| col_idx_to_letters(c as usize + 1);
    b.map(|b| format!("{}:{}", letters(b.first), letters(b.last)))
        .unwrap_or_default()
}

fn printed(p: SheetPlan) -> PrintedSheet {
    let areas: Vec<String> = p.areas.iter().map(|a| a.to_a1()).collect();
    PrintedSheet {
        pages: p.pages.len(),
        width: p.paper_width,
        height: p.paper_height,
        scale: (p.scale * 100.0).round() as u32,
        print_area: areas.join(","),
        title_rows: rows_a1(p.title_rows),
        title_cols: cols_a1(p.title_cols),
        name: p.name,
        setup: p.setup,
    }
}

/// Refuses a page setup for no sheet, or one that says nothing. [`plan_page_setup`] asks this
/// too; an app asks it before it opens the file.
pub fn check_page_setup(sheets: &[String], overrides: &PrintOverrides) -> Result<(), SessionError> {
    let refuse = |m: &str| Err(SessionError::invalid("page_setup", m));
    if sheets.is_empty() {
        return refuse("no sheet to write the page setup to");
    }
    if *overrides == PrintOverrides::default() {
        return refuse("nothing to write");
    }
    Ok(())
}

/// The operations that make `overrides` the page setup of each of `sheets`. What is `None` stays
/// as the file has it.
pub fn plan_page_setup(
    wb: &ViewWorkbook,
    sheets: &[String],
    overrides: &PrintOverrides,
) -> Result<Vec<Op>, SessionError> {
    check_page_setup(sheets, overrides)?;
    let op = |name: &String| -> Result<Op, SessionError> {
        let i = wb
            .sheet_index(name)
            .ok_or_else(|| SessionError::invalid("no_sheet", format!("no sheet named {name}")))?;
        let sheet = wb.sheet_at(i).map_err(unreadable)?;
        Ok(Op::SetPageSetup {
            sheet: name.clone(),
            setup: Box::new(spec(overrides, sheet.page_setup())),
        })
    };
    sheets.iter().map(op).collect()
}

/// `o` for a sheet whose stored setup is `file`. Fitting one axis only turns the other to
/// "automatic" when the sheet was not fitted yet, as the print layout reads it.
fn spec(o: &PrintOverrides, file: &PageSetup) -> PageSetupSpec {
    let fit = o.fit_to_width.is_some() || o.fit_to_height.is_some();
    let (w, h) = if file.fit_to_page {
        (file.fit_to_width, file.fit_to_height)
    } else {
        (0, 0)
    };
    PageSetupSpec {
        orientation: o.orientation.clone(),
        paper_size: o.paper_size,
        scale: if fit { None } else { o.scale },
        fit_to_width: fit.then(|| o.fit_to_width.unwrap_or(w)),
        fit_to_height: fit.then(|| o.fit_to_height.unwrap_or(h)),
        grid_lines: o.grid_lines,
        headings: o.headings,
        center_horizontally: o.center_horizontally,
        center_vertically: o.center_vertically,
        margins: o.margins,
        print_area: o.print_area.clone(),
        title_rows: o.title_rows.clone(),
        title_cols: o.title_cols.clone(),
    }
}

/// The engine's reason why a job does not print: no such sheet or page, nothing on the sheets,
/// too many pages.
fn not_printed(message: String) -> SessionError {
    SessionError::invalid("print", message)
}

impl Session {
    fn printable(&self, t: &Target, reader: &str) -> Result<Arc<ViewWorkbook>, SessionError> {
        let ext = t.path.extension().and_then(|e| e.to_str()).unwrap_or("");
        let ext = ext.to_lowercase();
        if !is_printable_workbook(&ext) {
            return Err(SessionError::invalid(
                "unsupported_type",
                format!("{reader} reads xlsx files, not .{ext}"),
            ));
        }
        self.views().get(&t.path)
    }

    /// The PDF of the chosen sheets, drawn with the fonts of [`Ports::fonts`](crate::Ports::fonts).
    /// Its text can be selected. A job without a page is refused. It is made to its end: neither
    /// [`cancel_reads`](Session::cancel_reads) nor [`Limits::read_time`](crate::Limits::read_time)
    /// ends it.
    pub fn print_pdf(
        &self,
        t: &Target,
        sheets: &PrintSheets,
        options: &PrintOptions,
    ) -> Result<Vec<u8>, SessionError> {
        pdf::needed()?;
        let wb = self.printable(t, "PDF export of the print layout")?;
        pdf::workbook_pdf_with(&wb, &sheets.into(), options, self.ports().fonts.fonts())
            .map_err(not_printed)
    }

    /// How many pages the chosen sheets take, and their sizes.
    pub fn print_layout(
        &self,
        t: &Target,
        sheets: &PrintSheets,
        options: &PrintOptions,
    ) -> Result<PrintLayout, SessionError> {
        let plan = || {
            let wb = self.printable(t, "the print preview")?;
            workbook_plans(&wb, &sheets.into(), options).map_err(not_printed)
        };
        let plans = self.reading(&t.path).run(plan)?;
        let sheets: Vec<PrintedSheet> = plans.into_iter().map(printed).collect();
        Ok(PrintLayout {
            total: sheets.iter().map(|s| s.pages).sum(),
            sheets,
        })
    }

    /// The page `page` of the job, from 0, as the bytes of [`amba_office::display::encode`]. Only
    /// this page is drawn, so a long job shows as fast as a short one.
    pub fn print_page(
        &self,
        t: &Target,
        sheets: &PrintSheets,
        options: &PrintOptions,
        page: usize,
    ) -> Result<Vec<u8>, SessionError> {
        let fonts = self.ports().fonts.fonts();
        self.reading(&t.path).run(|| {
            let wb = self.printable(t, "the print preview")?;
            let list = workbook_page(&wb, &sheets.into(), options, fonts, page);
            Ok(amba_office::display::encode(&list.map_err(not_printed)?))
        })
    }
}

#[cfg(test)]
#[path = "print_tests.rs"]
mod tests;
