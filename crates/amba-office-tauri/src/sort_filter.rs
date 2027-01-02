//! Sorting and filtering: `.xlsx` and `.xlsm` only, which is asked before anything else.

use amba_office::numfmt::Locale;
use amba_office::xlsx::sort::{Rect, SortColor, SortKey};
use amba_office::xlsx::view::ViewWorkbook;
use amba_office_session::plan_filter::{
    filter_op, filter_values, sheet_filters, Day, FilterAction, FilterValues, SheetFilters,
};
use amba_office_session::plan_sort::{
    check_sortable, sort_colors, sort_op_by, sort_plan, SortColors, SortPlan,
};
use amba_office_session::{Actor, Version, WriteMeta};
use serde::Deserialize;

use crate::changes::{change, Saved};
use crate::edits::{writing, TOOL};
use crate::views::Cell;
use crate::{blocking, App, Office, Result};

/// How the person at the screen reads the cells: rules such as "this month" count from `today`.
#[derive(Debug, Clone, Deserialize)]
pub struct Reader {
    #[serde(default)]
    pub locale: Option<Locale>,
    pub today: Day,
}

/// A sort by the column `key_col`, from 0 on the sheet, and then by those of `then`.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Sort {
    pub range: Rect,
    pub key_col: u32,
    pub descending: bool,
    /// Goes by a colour instead of the values.
    #[serde(default)]
    pub color: Option<SortColor>,
    #[serde(default)]
    pub then: Vec<SortKey>,
    /// The first row stays where it is.
    pub header: bool,
}

fn sortable(s: &Office, id: &str) -> Result<()> {
    Ok(check_sortable(&s.files.target(id)?.path)?)
}

// ─── Sort ───

/// What a sort would work on: the selection, or the cells around the active one. `None` when
/// there is nothing to sort.
pub fn plan(
    s: &Office,
    id: &str,
    sheet: &str,
    selection: Rect,
    at: Cell,
    locale: Locale,
) -> Result<Option<SortPlan>> {
    sortable(s, id)?;
    s.session.with_workbook(&s.files.target(id)?, |wb| {
        Ok(sort_plan(wb, sheet, selection, at.row, at.col, locale)?)
    })
}

/// The colours that the column `col` of a sort of `range` can go by.
pub fn colors(
    s: &Office,
    id: &str,
    sheet: &str,
    range: Rect,
    header: bool,
    col: u32,
) -> Result<SortColors> {
    sortable(s, id)?;
    s.session.with_workbook(&s.files.target(id)?, |wb| {
        Ok(sort_colors(wb, sheet, range, header, col)?)
    })
}

pub fn sort(s: &Office, id: &str, sheet: &str, by: Sort, base: &str) -> Result<Saved> {
    sortable(s, id)?;
    let mut keys = vec![SortKey {
        col: by.key_col,
        descending: by.descending,
        color: by.color,
    }];
    keys.extend(by.then);
    let done = change(s, id, base, |wb| {
        let op = sort_op_by(wb, sheet, by.range, &keys, by.header)?;
        Ok((vec![op], ()))
    })?;
    Ok(done.0)
}

#[tauri::command(async, rename = "sort_plan")]
pub async fn sort_plan_command(
    app: App<'_>,
    id: String,
    sheet: String,
    selection: Rect,
    at: Cell,
    locale: Option<Locale>,
) -> Result<Option<SortPlan>> {
    blocking(app, move |s| {
        plan(s, &id, &sheet, selection, at, s.locale(locale))
    })
    .await
}

#[tauri::command(async, rename = "sort_colors")]
pub async fn sort_colors_command(
    app: App<'_>,
    id: String,
    sheet: String,
    range: Rect,
    header: bool,
    col: u32,
) -> Result<SortColors> {
    blocking(app, move |s| colors(s, &id, &sheet, range, header, col)).await
}

#[tauri::command(async, rename = "sort")]
pub async fn sort_command(
    app: App<'_>,
    id: String,
    sheet: String,
    sort: Sort,
    base: String,
) -> Result<Saved> {
    blocking(app, move |s| self::sort(s, &id, &sheet, sort, &base)).await
}

// ─── Filter ───

/// The sheet's own filter and those of its tables.
pub fn filters(s: &Office, id: &str, sheet: &str) -> Result<SheetFilters> {
    sortable(s, id)?;
    s.session
        .with_workbook(&s.files.target(id)?, |wb| Ok(sheet_filters(wb, sheet)?))
}

/// What the checklist of a column offers. `table`: the filter of that table, else the sheet's.
pub fn values(
    s: &Office,
    id: &str,
    sheet: &str,
    table: Option<&str>,
    col: u32,
    reader: &Reader,
) -> Result<FilterValues> {
    sortable(s, id)?;
    let locale = s.locale(reader.locale);
    s.session.with_workbook(&s.files.target(id)?, |wb| {
        let found = filter_values(wb, sheet, table, col, locale, reader.today);
        Ok(found?)
    })
}

pub fn filter(
    s: &Office,
    id: &str,
    sheet: &str,
    table: Option<&str>,
    action: &FilterAction,
    reader: &Reader,
    base: &str,
) -> Result<Saved> {
    sortable(s, id)?;
    let locale = s.locale(reader.locale);
    let plan = |wb: &ViewWorkbook| filter_op(wb, sheet, table, action, locale, reader.today);
    let t = s.files.writable(id)?;
    let version = Version::from(base);
    // Worked out before the file is locked, on the version the page read. Whatever stands in the
    // way is said by `change`, which plans under the lock.
    let op = if Version::of_file(&t.path).ok().as_ref() == Some(&version) {
        let wb = s.session.views().get(&t.path).ok();
        wb.and_then(|wb| plan(&wb).ok())
    } else {
        None
    };
    if let Some(op) = &op {
        // A sheet that would take the engine long has a way of its own.
        let large = writing(s, &t, &version, || {
            let meta = WriteMeta::new(&Actor::Owner, TOOL);
            s.session.filter_large_sheet(&t, op, &version, &meta)
        })?;
        if let Some(done) = large {
            return Ok(Saved::from(&done.write));
        }
    }
    let done = change(s, id, base, |wb| {
        Ok((vec![op.map_or_else(|| plan(wb), Ok)?], ()))
    })?;
    Ok(done.0)
}

#[tauri::command(async, rename = "filters")]
pub async fn filters_command(app: App<'_>, id: String, sheet: String) -> Result<SheetFilters> {
    blocking(app, move |s| filters(s, &id, &sheet)).await
}

#[tauri::command(async, rename = "filter_values")]
pub async fn filter_values_command(
    app: App<'_>,
    id: String,
    sheet: String,
    table: Option<String>,
    col: u32,
    reader: Reader,
) -> Result<FilterValues> {
    blocking(app, move |s| {
        values(s, &id, &sheet, table.as_deref(), col, &reader)
    })
    .await
}

#[tauri::command(async, rename = "filter")]
pub async fn filter_command(
    app: App<'_>,
    id: String,
    sheet: String,
    table: Option<String>,
    action: FilterAction,
    reader: Reader,
    base: String,
) -> Result<Saved> {
    blocking(app, move |s| {
        filter(s, &id, &sheet, table.as_deref(), &action, &reader, &base)
    })
    .await
}
