//! Printing worksheets: pages laid out by the sheet's page setup, painted into
//! display lists and written as PDF through [`crate::display::pdf`].
//!
//! # What is read
//!
//! * The page setup of each sheet ([`crate::xlsx::view::PageSetup`]): paper size,
//!   orientation, scale or fit to `fitToWidth` × `fitToHeight` pages (`pageSetUpPr
//!   fitToPage`), page order, first page number, margins (header and footer included),
//!   centring, gridlines, headings, manual row and column breaks, and the header and footer.
//! * The defined names `_xlnm.Print_Area` (several areas print one after the other) and
//!   `_xlnm.Print_Titles` (rows and columns repeated on every page that does not already
//!   show them). Without a print area the sheet prints its content: cells with a value, a
//!   fill or a border, merges and charts. Hidden rows and columns are skipped.
//! * [`PrintOptions`] overrides any of these without touching the file, so a print dialog
//!   can preview its choices.
//!
//! # Rules
//!
//! * Fit to pages never enlarges: the scale goes down from 100 % one percent at a time until
//!   every area fits. Manual breaks along an axis are ignored when that axis is fitted to a
//!   number of pages, and kept when it is automatic (`fitToHeight="0"`).
//! * Cells paint as the canvas grid does: fills, gridlines (only with `printOptions
//!   gridLines`), text, then borders. Text is formatted by the number format engine
//!   ([`crate::numfmt`]), laid out by [`crate::text`] in the bundled metric-compatible fonts,
//!   aligned (general, left, right, centre, centre across selection, fill, justify, indent,
//!   top/centre/bottom), wrapped, rotated, and overflows into empty neighbours as in Excel.
//!   Numbers that do not fit show `#`. `*` fills of accounting formats push the currency to
//!   the left edge. A shared edge draws the heavier of the two cells' borders.
//! * Charts anchored on the sheet draw on the pages they fall on ([`ViewWorkbook::sheet_charts`]).
//! * Header and footer: left, centre and right sections; `&P`, `&N` (pages of the whole job,
//!   numbered across sheets as Excel prints a workbook), `&D`, `&T`, `&F`, `&A`, `&&`, font
//!   size `&nn`, bold `&B`, italic `&I` and `&"font,style"` (basic: one style per section).
//!
//! # Not yet
//!
//! Pictures (the view reader does not read them), conditional formats, rich text runs inside
//! a cell (the cell's own font applies to the whole text), double underlines (drawn single),
//! header and footer pictures and colours, `&Z` (file path), comments and error printing
//! options, and chartsheets.

mod cell_text;
mod header;
mod paint;
mod plan;

#[cfg(test)]
mod tests;

use std::sync::OnceLock;

#[cfg(feature = "pdf")]
use crate::display::pdf::{render_pdf, PdfOptions};
use crate::display::DisplayList;
use crate::numfmt::Locale;
use crate::text::FontLibrary;
use crate::xlsx::view::{
    sheet_layout, CellRange, CellValue, Margins, Orientation, PageSetup, SheetKind, SheetState,
    ViewWorkbook,
};
use crate::xlsx::EResult;

pub use plan::{paper_points, MAX_SHEET_PAGES};

/// Most pages of one print job.
pub const MAX_JOB_PAGES: usize = 10_000;

/// Overrides of the file's print settings, and what the header and footer show. Every
/// `None` keeps the file's setting.
#[derive(Clone, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct PrintOptions {
    /// Page orientation.
    pub orientation: Option<Orientation>,
    /// Excel `paperSize` code (1 Letter, 9 A4, …).
    pub paper_size: Option<u32>,
    /// A fixed scale in percent (10–400); turns fitting off.
    pub scale: Option<u32>,
    /// Fit to this many pages wide (0 = automatic); turns fitting on.
    pub fit_to_width: Option<u32>,
    /// Fit to this many pages tall (0 = automatic); turns fitting on.
    pub fit_to_height: Option<u32>,
    /// The print area as A1 references (`A1:H40`, several separated by commas, an optional
    /// sheet prefix ignored); an empty string prints the used range.
    pub print_area: Option<String>,
    /// Rows repeated at the top of every page (`1:3`, `$1:$3`); empty for none.
    pub title_rows: Option<String>,
    /// Columns repeated at the left of every page (`A:B`); empty for none.
    pub title_cols: Option<String>,
    /// Print the gridlines.
    pub grid_lines: Option<bool>,
    /// Print row numbers and column letters.
    pub headings: Option<bool>,
    /// Centre the content between the left and right margins.
    pub center_horizontally: Option<bool>,
    /// Centre the content between the top and bottom margins.
    pub center_vertically: Option<bool>,
    /// Page margins.
    pub margins: Option<Margins>,
    /// Locale of number formats and of `&D` / `&T`.
    pub locale: Locale,
    /// The file name `&F` shows.
    pub file_name: Option<String>,
    /// The date and time `&D` and `&T` show; `None` is the moment of the view
    /// ([`ViewWorkbook::with_clock`]), and without one the local time now.
    pub now: Option<chrono::NaiveDateTime>,
    /// The PDF's document title.
    pub title: Option<String>,
    /// The PDF's creation date (`/CreationDate`); `None` writes none (same bytes every time).
    pub creation_date: Option<chrono::DateTime<chrono::Utc>>,
}

/// Which sheets a workbook PDF holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SheetSelection {
    /// Every visible worksheet, in tab order.
    All,
    /// The sheet that was active when the file was saved.
    Active,
    /// These sheets by name, in the order given.
    Named(Vec<String>),
}

/// An inclusive, contiguous band of rows or columns (0-based).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Band {
    /// First row or column.
    pub first: u32,
    /// Last row or column (inclusive).
    pub last: u32,
}

impl Band {
    /// The band `first..=last`.
    pub fn new(first: u32, last: u32) -> Band {
        Band { first, last }
    }
}

/// The cells of one page: its row bands top to bottom and column bands left to right (the
/// title band first when it repeats on this page).
#[derive(Clone, Debug, PartialEq)]
pub struct PagePlan {
    /// Row bands.
    pub rows: Vec<Band>,
    /// Column bands.
    pub cols: Vec<Band>,
}

/// How one sheet prints.
#[derive(Clone, Debug, PartialEq)]
pub struct SheetPlan {
    /// Tab index of the sheet.
    pub sheet: usize,
    /// Sheet name.
    pub name: String,
    /// Page width in points (orientation applied).
    pub paper_width: f32,
    /// Page height in points.
    pub paper_height: f32,
    /// Scale of the content (1 = 100 %).
    pub scale: f32,
    /// The page setup used (the file's, with the overrides).
    pub setup: PageSetup,
    /// The areas printed.
    pub areas: Vec<CellRange>,
    /// Rows repeated on every page.
    pub title_rows: Option<Band>,
    /// Columns repeated on every page.
    pub title_cols: Option<Band>,
    /// The pages in print order; empty when the sheet has nothing to print.
    pub pages: Vec<PagePlan>,
}

/// The bundled font library (metric twins of Office's fonts), loaded once.
pub fn bundled_fonts() -> &'static FontLibrary {
    static FONTS: OnceLock<FontLibrary> = OnceLock::new();
    FONTS.get_or_init(FontLibrary::bundled)
}

/// Excel's print extent when no print area is set: cells with a value, a fill or a border,
/// merges and the cells under charts.
fn content_range(
    wb: &ViewWorkbook,
    index: usize,
    opts: &PrintOptions,
) -> EResult<Option<CellRange>> {
    let sheet = wb.sheet_at(index)?;
    let Some(used) = sheet.used_range() else {
        return Ok(None);
    };
    let table = wb.style_table(opts.locale)?;
    let mut out: Option<CellRange> = None;
    let mut grow = |r0: u32, c0: u32, r1: u32, c1: u32| {
        let o = out.get_or_insert(CellRange {
            first_row: r0,
            first_col: c0,
            last_row: r1,
            last_col: c1,
        });
        o.first_row = o.first_row.min(r0);
        o.first_col = o.first_col.min(c0);
        o.last_row = o.last_row.max(r1);
        o.last_col = o.last_col.max(c1);
    };
    for c in sheet.cells_in(0..used.last_row + 1, 0..used.last_col + 1) {
        let visible = !matches!(c.value, CellValue::Empty) || {
            let s = table.style(c.style);
            let b = &s.border;
            s.fill.color.is_some()
                || [b.left, b.right, b.top, b.bottom]
                    .iter()
                    .any(|e| e.style != crate::xlsx::style_table::BorderStyle::None)
        };
        if visible {
            grow(c.row, c.col, c.row, c.col);
        }
    }
    for m in sheet.merges() {
        grow(m.first_row, m.first_col, m.last_row, m.last_col);
    }
    for ch in wb.sheet_charts(index, &sheet_layout(&sheet), bundled_fonts(), opts.locale)? {
        let end = ch.to.unwrap_or(ch.from);
        grow(ch.from.row, ch.from.col, end.row, end.col);
    }
    Ok(out)
}

/// How sheet `index` prints with `opts`: scale, paper and the cells of every page.
pub fn sheet_plan(wb: &ViewWorkbook, index: usize, opts: &PrintOptions) -> EResult<SheetPlan> {
    Ok(prepare(wb, index, opts)?.plan)
}

struct Prepared {
    plan: SheetPlan,
    rows: plan::Axis,
    cols: plan::Axis,
}

fn prepare(wb: &ViewWorkbook, index: usize, opts: &PrintOptions) -> EResult<Prepared> {
    let entry = wb
        .sheets()
        .get(index)
        .ok_or_else(|| format!("no sheet at index {index}"))?;
    let sheet = wb.sheet_at(index)?;
    let setup = plan::effective_setup(sheet.page_setup(), opts);
    let stored = plan::print_areas(wb, index, opts);
    let needs_content = stored.as_ref().is_none_or(|a| {
        a.iter()
            .any(|x| x.last_row == u32::MAX || x.last_col == u32::MAX)
    });
    let content = if needs_content {
        content_range(wb, index, opts)?
    } else {
        None
    };
    let areas: Vec<CellRange> = match stored {
        // Whole rows or columns end at the content.
        Some(areas) => areas
            .into_iter()
            .filter_map(|mut a| {
                let c = content.unwrap_or(a);
                a.last_row = a.last_row.min(c.last_row.max(a.first_row));
                a.last_col = a.last_col.min(c.last_col.max(a.first_col));
                (a.last_row < 1_048_576 && a.last_col < 16_384).then_some(a)
            })
            .collect(),
        None => content.into_iter().collect(),
    };
    let (title_rows, title_cols) = plan::print_titles(wb, index, opts);
    let row_n = areas
        .iter()
        .map(|a| a.last_row)
        .chain(title_rows.map(|b| b.last))
        .max()
        .unwrap_or(0)
        + 2;
    let col_n = areas
        .iter()
        .map(|a| a.last_col)
        .chain(title_cols.map(|b| b.last))
        .max()
        .unwrap_or(0)
        + 2;
    let rows = plan::Axis::rows(&sheet, row_n);
    let cols = plan::Axis::cols(&sheet, col_n);
    let g = plan::Geometry {
        rows: &rows,
        cols: &cols,
        title_rows,
        title_cols,
    };
    let plan = plan::paginate(&setup, &areas, &g, index, &entry.name)?;
    Ok(Prepared { plan, rows, cols })
}

/// Page numbering of a job: the first number and the total `&N`.
#[derive(Clone, Copy, Debug)]
struct Numbering {
    first: usize,
    total: usize,
}

fn paint_sheet(
    wb: &ViewWorkbook,
    p: &Prepared,
    opts: &PrintOptions,
    fonts: &FontLibrary,
    numbering: Numbering,
) -> EResult<Vec<DisplayList>> {
    let ctx = paint::SheetCtx::new(wb, p.plan.sheet, &p.plan, &p.rows, &p.cols, opts, fonts)?;
    Ok(p.plan
        .pages
        .iter()
        .enumerate()
        .map(|(i, page)| {
            let number = match p.plan.setup.first_page_number {
                Some(n) => n as usize + i,
                None => numbering.first + i,
            };
            ctx.page(page, i, number, numbering.total)
        })
        .collect())
}

/// The pages of sheet `index` as display lists (points, one per page), numbered on their own
/// (`&P` from 1, `&N` the sheet's page count). Empty when the sheet has nothing to print.
pub fn sheet_pages(
    wb: &ViewWorkbook,
    index: usize,
    opts: &PrintOptions,
    fonts: &FontLibrary,
) -> EResult<Vec<DisplayList>> {
    let p = prepare(wb, index, opts)?;
    let total = p.plan.pages.len();
    paint_sheet(wb, &p, opts, fonts, Numbering { first: 1, total })
}

/// The tab indexes a selection prints.
fn selected(wb: &ViewWorkbook, sheets: &SheetSelection) -> EResult<Vec<usize>> {
    match sheets {
        SheetSelection::All => Ok(wb
            .sheets()
            .iter()
            .enumerate()
            .filter(|(_, s)| s.state == SheetState::Visible && s.kind == SheetKind::Worksheet)
            .map(|(i, _)| i)
            .collect()),
        SheetSelection::Active => Ok(vec![wb.active_tab()]),
        SheetSelection::Named(names) => names
            .iter()
            .map(|n| {
                wb.sheet_index(n)
                    .ok_or_else(|| format!("no sheet named '{n}'"))
            })
            .collect(),
    }
}

/// How each selected sheet prints, in job order (sheets with nothing to print have no
/// pages). A print preview's page count is the sum of the plans' pages.
pub fn workbook_plans(
    wb: &ViewWorkbook,
    sheets: &SheetSelection,
    opts: &PrintOptions,
) -> EResult<Vec<SheetPlan>> {
    selected(wb, sheets)?
        .into_iter()
        .map(|i| sheet_plan(wb, i, opts))
        .collect()
}

/// Page `page` (0-based, across the job) of the selected sheets as a display list, numbered
/// as in the job's PDF. Only that page is painted, so a preview of a long job stays fast.
pub fn workbook_page(
    wb: &ViewWorkbook,
    sheets: &SheetSelection,
    opts: &PrintOptions,
    fonts: &FontLibrary,
    page: usize,
) -> EResult<DisplayList> {
    let mut prepared = Vec::new();
    let mut total = 0usize;
    for i in selected(wb, sheets)? {
        let p = prepare(wb, i, opts)?;
        total += p.plan.pages.len();
        prepared.push(p);
    }
    let mut first = 0usize;
    for p in &prepared {
        let n = p.plan.pages.len();
        if page < first + n {
            let i = page - first;
            let ctx =
                paint::SheetCtx::new(wb, p.plan.sheet, &p.plan, &p.rows, &p.cols, opts, fonts)?;
            let number = match p.plan.setup.first_page_number {
                Some(f) => f as usize + i,
                None => first + 1 + i,
            };
            return Ok(ctx.page(&p.plan.pages[i], i, number, total));
        }
        first += n;
    }
    Err(format!("no page {} (the job has {total})", page + 1))
}

/// A PDF of the selected sheets of an open workbook, laid out with `fonts`. Pages are
/// numbered across the whole job, as Excel prints a workbook. Fails when nothing prints.
/// Needs the `pdf` feature.
#[cfg(feature = "pdf")]
pub fn workbook_pdf_with(
    wb: &ViewWorkbook,
    sheets: &SheetSelection,
    opts: &PrintOptions,
    fonts: &FontLibrary,
) -> EResult<Vec<u8>> {
    let mut prepared = Vec::new();
    let mut total = 0usize;
    for i in selected(wb, sheets)? {
        let p = prepare(wb, i, opts)?;
        total += p.plan.pages.len();
        if total > MAX_JOB_PAGES {
            return Err(format!(
                "the selection would print more than {MAX_JOB_PAGES} pages"
            ));
        }
        prepared.push(p);
    }
    if total == 0 {
        return Err("nothing to print: the selected sheets are empty".into());
    }
    let mut pages = Vec::with_capacity(total);
    for p in &prepared {
        let first = pages.len() + 1;
        let mut sheet = paint_sheet(wb, p, opts, fonts, Numbering { first, total })?;
        // One outline entry per sheet, on its first page.
        if let (Some(page), Some(entry)) = (sheet.first_mut(), wb.sheets().get(p.plan.sheet)) {
            page.outline.push(crate::display::OutlineEntry {
                level: 1,
                title: entry.name.clone(),
                y: 0.0,
            });
            page.anchors.push(crate::display::Anchor {
                name: paint::sheet_anchor(&entry.name),
                y: 0.0,
            });
        }
        pages.extend(sheet);
    }
    let refs: Vec<&DisplayList> = pages.iter().collect();
    let mut pdf = PdfOptions::default();
    if let Some(t) = &opts.title {
        pdf = pdf.with_title(t.clone());
    }
    pdf = pdf.with_lang(match opts.locale.language() {
        crate::numfmt::Language::ViVn => "vi",
        _ => "en",
    });
    if let Some(d) = opts.creation_date {
        pdf = pdf.with_creation_date(d);
    }
    render_pdf(&refs, fonts, &pdf).map_err(|e| e.to_string())
}

/// A PDF of the selected sheets of the xlsx package `bytes`, with the bundled fonts (see
/// [`workbook_pdf_with`]). Needs the `pdf` feature.
#[cfg(feature = "pdf")]
pub fn workbook_pdf(
    bytes: Vec<u8>,
    sheets: &SheetSelection,
    opts: &PrintOptions,
) -> EResult<Vec<u8>> {
    let wb = ViewWorkbook::from_bytes(bytes)?;
    workbook_pdf_with(&wb, sheets, opts, bundled_fonts())
}
