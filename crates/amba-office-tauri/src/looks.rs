//! How the sheet looks: formats, merged cells, the sizes of rows and columns, frozen panes.

use amba_office::numfmt::Locale;
use amba_office::xlsx::cf_edit::CfChange;
use amba_office::xlsx::dv_edit::DataRule;
use amba_office::xlsx::format::{CellFormat, NumberPreview};
use amba_office::xlsx::ops::Op;
use amba_office::xlsx::view::{SpillRange, ViewWorkbook};
use amba_office_session::plan_cond_formats::{cond_format_op, cond_rules, CondRule};
use amba_office_session::plan_format::{
    check_format, plan_format, preview_code, read_format, FormatAction,
};
use amba_office_session::plan_names::{names_ops, NameChange, NameItem};
use amba_office_session::plan_number_text::{plan_ignore_number_texts, plan_to_numbers};
use amba_office_session::plan_sizes::{
    check_sizes, default_size_op, plan_default_size, shown_heights, ColSize, RowSize,
};
use amba_office_session::plan_structure::StructureAxis;
use amba_office_session::plan_validation::validation_op;
use amba_office_session::{Actor, CellArea, SessionError, Stage, Version, WriteMeta};
use serde::{Deserialize, Serialize};

use crate::changes::{change, Saved};
use crate::edits::{writing, TOOL};
use crate::error::{Kind, OfficeError};
use crate::views::Cell;
use crate::{blocking, App, Office, Result};

// ─── Formats ───

/// A format action that is on the disk.
#[derive(Debug, Clone, Serialize)]
pub struct Formatted {
    #[serde(flatten)]
    pub saved: Saved,
    /// Values a merge dropped: all but the top left one of each area.
    pub cleared: usize,
}

/// Refuses to merge the results of a formula: the formula would have no room for them.
fn no_results(
    wb: &ViewWorkbook,
    sheet: &str,
    areas: &[CellArea],
) -> std::result::Result<(), SessionError> {
    let meets = |r: &SpillRange, a: &CellArea| {
        r.first_row <= a.last_row
            && a.first_row <= r.last_row
            && r.first_col <= a.last_col
            && a.first_col <= r.last_col
    };
    // A sheet that is not there is refused by the plan.
    if wb.sheet_index(sheet).is_none() {
        return Ok(());
    }
    let unreadable = |e: String| SessionError::failed(Stage::Read, e);
    let spills = wb.spill_ranges(sheet).map_err(unreadable)?;
    // One cell is never merged, so it takes nothing away.
    let merged = |a: &&CellArea| (a.first_row, a.first_col) != (a.last_row, a.last_col);
    if areas
        .iter()
        .filter(merged)
        .any(|a| spills.iter().any(|r| meets(r, a)))
    {
        return Err(SessionError::invalid(
            "merge_spill",
            "the results of a formula cannot be merged",
        ));
    }
    Ok(())
}

/// Applies one action of the format bar to `areas`.
pub fn format(
    s: &Office,
    id: &str,
    sheet: &str,
    areas: &[CellArea],
    action: &FormatAction,
    base: &str,
) -> Result<Formatted> {
    // A selection that is too large is refused before the file is read.
    check_format(areas)?;
    let (saved, cleared) = change(s, id, base, |wb| {
        if matches!(action, FormatAction::Merge) {
            no_results(wb, sheet, areas)?;
        }
        let plan = plan_format(wb, sheet, areas, action)?;
        Ok((plan.ops, plan.cleared))
    })?;
    Ok(Formatted { saved, cleared })
}

/// The format of a cell, for the format bar.
pub fn cell_format(
    s: &Office,
    id: &str,
    sheet: &str,
    at: Cell,
    locale: Locale,
) -> Result<CellFormat> {
    let t = s.files.target(id)?;
    s.session
        .with_workbook(&t, |wb| Ok(read_format(wb, sheet, at.row, at.col, locale)?))
}

/// A cell as the number format `code` would show it.
pub fn number_preview(
    s: &Office,
    id: &str,
    sheet: &str,
    at: Cell,
    code: &str,
    locale: Locale,
) -> Result<NumberPreview> {
    let t = s.files.target(id)?;
    s.session.with_workbook(&t, |wb| {
        Ok(preview_code(wb, sheet, at.row, at.col, code, locale)?)
    })
}

/// Formats, merges or splits the selected cells.
#[tauri::command(async, rename = "format")]
pub async fn format_command(
    app: App<'_>,
    id: String,
    sheet: String,
    areas: Vec<CellArea>,
    action: FormatAction,
    base: String,
) -> Result<Formatted> {
    blocking(app, move |s| format(s, &id, &sheet, &areas, &action, &base)).await
}

#[tauri::command(async, rename = "cell_format")]
pub async fn cell_format_command(
    app: App<'_>,
    id: String,
    sheet: String,
    at: Cell,
    locale: Option<Locale>,
) -> Result<CellFormat> {
    blocking(app, move |s| {
        cell_format(s, &id, &sheet, at, s.locale(locale))
    })
    .await
}

#[tauri::command(async, rename = "number_preview")]
pub async fn number_preview_command(
    app: App<'_>,
    id: String,
    sheet: String,
    at: Cell,
    code: String,
    locale: Option<Locale>,
) -> Result<NumberPreview> {
    blocking(app, move |s| {
        number_preview(s, &id, &sheet, at, &code, s.locale(locale))
    })
    .await
}

// ─── Rows and columns ───

/// New widths and heights.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Sizes {
    pub cols: Vec<ColSize>,
    pub rows: Vec<RowSize>,
}

/// A column with its width before. Written back, that one undoes the resize.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ResizedCol {
    #[serde(flatten)]
    pub now: ColSize,
    pub previous: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ResizedRow {
    #[serde(flatten)]
    pub now: RowSize,
    pub previous: Option<f64>,
    /// The height it is shown with, in points. The page cannot tell it of a row that fits its
    /// content.
    pub shown: f64,
}

/// A resize that is on the disk.
#[derive(Debug, Clone, Serialize)]
pub struct Resized {
    #[serde(flatten)]
    pub saved: Saved,
    pub cols: Vec<ResizedCol>,
    pub rows: Vec<ResizedRow>,
}

/// The size that rows or columns have when the sheet says nothing about them.
#[derive(Debug, Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DefaultSize {
    /// In points.
    pub row_height: Option<f64>,
    /// In characters.
    pub col_width: Option<f64>,
}

pub fn resize(s: &Office, id: &str, sheet: &str, to: &Sizes, base: &str) -> Result<Resized> {
    let (cols, rows) = (&to.cols, &to.rows);
    check_sizes(cols, rows)?;
    let t = s.files.writable(id)?;
    let base = Version::from(base);
    let done = writing(s, &t, &base, || {
        let meta = WriteMeta::new(&Actor::Owner, TOOL);
        s.session.resize(&t, sheet, cols, rows, &base, &meta)
    })?;
    // The change is written. A file that cannot be read now is one to read again, not a
    // change that failed.
    let shown = s.session.views().get(&t.path);
    let shown = shown.and_then(|wb| shown_heights(&wb, sheet, rows));
    let shown = shown.map_err(|e| OfficeError {
        kind: Kind::Conflict,
        code: "conflict".into(),
        ..e.into()
    })?;
    let cols = cols.iter().zip(done.previous_cols);
    let rows = rows.iter().zip(done.previous_rows).zip(shown);
    Ok(Resized {
        saved: Saved::from(&done.write),
        cols: cols
            .map(|(now, previous)| ResizedCol {
                now: *now,
                previous,
            })
            .collect(),
        rows: rows
            .map(|((now, previous), shown)| ResizedRow {
                now: *now,
                previous,
                shown,
            })
            .collect(),
    })
}

pub fn default_size(
    s: &Office,
    id: &str,
    sheet: &str,
    to: DefaultSize,
    base: &str,
) -> Result<Saved> {
    default_size_op(sheet, to.row_height, to.col_width)?;
    let done = change(s, id, base, |wb| {
        Ok((
            plan_default_size(wb, sheet, to.row_height, to.col_width)?,
            (),
        ))
    })?;
    Ok(done.0)
}

/// Sets widths and heights. 0 hides, and a row without a height fits its content.
#[tauri::command(async, rename = "resize")]
pub async fn resize_command(
    app: App<'_>,
    id: String,
    sheet: String,
    sizes: Sizes,
    base: String,
) -> Result<Resized> {
    blocking(app, move |s| resize(s, &id, &sheet, &sizes, &base)).await
}

#[tauri::command(async, rename = "default_size")]
pub async fn default_size_command(
    app: App<'_>,
    id: String,
    sheet: String,
    size: DefaultSize,
    base: String,
) -> Result<Saved> {
    blocking(app, move |s| default_size(s, &id, &sheet, size, &base)).await
}

/// What is done with numbers that are stored as text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum NumberText {
    /// They are written as numbers.
    Convert,
    /// The file notes that they are meant so.
    Ignore,
}

/// Turns the numbers stored as text in `areas` into numbers, read by the signs of `locale`, or has them
/// marked no more.
pub fn number_text(
    s: &Office,
    id: &str,
    sheet: &str,
    areas: &[CellArea],
    (to, locale): (NumberText, Locale),
    base: &str,
) -> Result<Saved> {
    let done = change(s, id, base, |wb| {
        let ops = match to {
            NumberText::Convert => plan_to_numbers(wb, sheet, areas, locale)?,
            NumberText::Ignore => plan_ignore_number_texts(wb, sheet, areas)?,
        };
        Ok((ops, ()))
    })?;
    Ok(done.0)
}

#[tauri::command(async, rename = "number_text")]
pub async fn number_text_command(
    app: App<'_>,
    id: String,
    sheet: String,
    areas: Vec<CellArea>,
    to: NumberText,
    base: String,
    locale: Locale,
) -> Result<Saved> {
    blocking(app, move |s| {
        number_text(s, &id, &sheet, &areas, (to, locale), &base)
    })
    .await
}

/// The conditional formats of a sheet, in the order in which they count, with values as they are typed by
/// the signs of `locale`.
pub fn cond_formats(s: &Office, id: &str, sheet: &str, locale: Locale) -> Result<Vec<CondRule>> {
    s.session.with_workbook(&s.files.target(id)?, |wb| {
        Ok(cond_rules(wb, sheet, locale)?)
    })
}

#[tauri::command(async, rename = "cond_formats")]
pub async fn cond_formats_command(
    app: App<'_>,
    id: String,
    sheet: String,
    locale: Option<Locale>,
) -> Result<Vec<CondRule>> {
    blocking(app, move |s| cond_formats(s, &id, &sheet, s.locale(locale))).await
}

/// Adds, changes, deletes, clears or reorders the conditional formats of a sheet.
pub fn edit_cond_formats(
    s: &Office,
    id: &str,
    sheet: &str,
    to: CfChange,
    locale: Locale,
    base: &str,
) -> Result<Saved> {
    let done = change(s, id, base, |wb| {
        Ok((vec![cond_format_op(wb, sheet, to, locale)?], ()))
    })?;
    Ok(done.0)
}

#[tauri::command(async, rename = "edit_cond_formats")]
pub async fn edit_cond_formats_command(
    app: App<'_>,
    id: String,
    sheet: String,
    change: CfChange,
    base: String,
    locale: Option<Locale>,
) -> Result<Saved> {
    blocking(app, move |s| {
        edit_cond_formats(s, &id, &sheet, change, s.locale(locale), &base)
    })
    .await
}

/// Gives the cells of `range` a rule of data validation in place of theirs, or none.
pub fn set_validation(
    s: &Office,
    id: &str,
    sheet: &str,
    range: &str,
    rule: Option<DataRule>,
    locale: Locale,
    base: &str,
) -> Result<Saved> {
    let done = change(s, id, base, |wb| {
        Ok((vec![validation_op(wb, sheet, range, rule, locale)?], ()))
    })?;
    Ok(done.0)
}

#[tauri::command(async, rename = "set_validation")]
pub async fn set_validation_command(
    app: App<'_>,
    id: String,
    sheet: String,
    range: String,
    rule: Option<DataRule>,
    base: String,
    locale: Option<Locale>,
) -> Result<Saved> {
    blocking(app, move |s| {
        set_validation(s, &id, &sheet, &range, rule, s.locale(locale), &base)
    })
    .await
}

/// Rows or columns to hide or show.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HideLines {
    pub axis: StructureAxis,
    /// The first one, from 0.
    pub at: u32,
    pub count: u32,
    pub hidden: bool,
}

/// Hides rows or columns, or shows them with the height or width they had.
pub fn hide_lines(s: &Office, id: &str, sheet: &str, to: HideLines, base: &str) -> Result<Saved> {
    let t = s.files.writable(id)?;
    let base = Version::from(base);
    let (at, count) = (to.at, to.count);
    let done = writing(s, &t, &base, || {
        let meta = WriteMeta::new(&Actor::Owner, TOOL);
        let lines = (at, count);
        (s.session).hide_lines(&t, sheet, to.axis, lines, to.hidden, &base, &meta)
    })?;
    Ok(Saved::from(&done))
}

#[tauri::command(async, rename = "hide_lines")]
pub async fn hide_lines_command(
    app: App<'_>,
    id: String,
    sheet: String,
    lines: HideLines,
    base: String,
) -> Result<Saved> {
    blocking(app, move |s| hide_lines(s, &id, &sheet, lines, &base)).await
}

// ─── Calculation ───

/// Calculates every formula of a workbook that is calculated by hand.
pub fn calculate(s: &Office, id: &str, base: &str) -> Result<Saved> {
    Ok(change(s, id, base, |_| Ok((vec![Op::Calculate {}], ())))?.0)
}

#[tauri::command(async, rename = "calculate")]
pub async fn calculate_command(app: App<'_>, id: String, base: String) -> Result<Saved> {
    blocking(app, move |s| calculate(s, &id, &base)).await
}

// ─── Frozen panes ───

/// Keeps the first `rows` rows and `cols` columns in view; 0 and 0 lets them scroll again.
pub fn freeze(
    s: &Office,
    id: &str,
    sheet: &str,
    rows: u32,
    cols: u32,
    base: &str,
) -> Result<Saved> {
    let done = change(s, id, base, |_| {
        let sheet = sheet.to_string();
        Ok((vec![Op::SetFreeze { sheet, rows, cols }], ()))
    })?;
    Ok(done.0)
}

#[tauri::command(async, rename = "freeze")]
pub async fn freeze_command(
    app: App<'_>,
    id: String,
    sheet: String,
    rows: u32,
    cols: u32,
    base: String,
) -> Result<Saved> {
    blocking(app, move |s| freeze(s, &id, &sheet, rows, cols, &base)).await
}

/// The defined names of the workbook, in alphabetical order.
pub fn names(s: &Office, id: &str, locale: Locale) -> Result<Vec<NameItem>> {
    let t = s.files.target(id)?;
    s.session.with_workbook(&t, |wb| {
        Ok(amba_office_session::plan_names::names(wb, locale)?)
    })
}

#[tauri::command(async, rename = "names")]
pub async fn names_command(
    app: App<'_>,
    id: String,
    locale: Option<Locale>,
) -> Result<Vec<NameItem>> {
    blocking(app, move |s| names(s, &id, s.locale(locale))).await
}

/// Adds, changes or deletes a defined name.
pub fn edit_name(
    s: &Office,
    id: &str,
    to: NameChange,
    locale: Locale,
    base: &str,
) -> Result<Saved> {
    let done = change(s, id, base, |wb| Ok((names_ops(wb, to, locale)?, ())))?;
    Ok(done.0)
}

#[tauri::command(async, rename = "edit_name")]
pub async fn edit_name_command(
    app: App<'_>,
    id: String,
    change: NameChange,
    base: String,
    locale: Option<Locale>,
) -> Result<Saved> {
    blocking(app, move |s| {
        edit_name(s, &id, change, s.locale(locale), &base)
    })
    .await
}
