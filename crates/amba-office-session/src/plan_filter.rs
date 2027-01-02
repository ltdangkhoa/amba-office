//! AutoFilter: the filters of a sheet, the checklist of a column (only the rows the other
//! columns' filters leave visible, as Excel lists them), the column's kind, and the operation of
//! a change with the rows to hide and show.
//!
//! Values are matched as the grid shows them, so every function that reads them takes the
//! language. The date buckets ("this month") count from the [`Day`] the caller gives: nothing
//! here asks the clock.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashSet};

use amba_office::color::Rgba;
use amba_office::numfmt::Locale;
use amba_office::xlsx::auto_filter::AutoFilter;
use amba_office::xlsx::filter_criteria::{
    CustomFilters, DateGroup, DynamicFilter, EvalContext, IconFilter, Top10, NO_COLOR,
};
use amba_office::xlsx::ops::Op;
use amba_office::xlsx::sort::{compare_values, Rect, SortValue};
use amba_office::xlsx::style_table::StyleTable;
use amba_office::xlsx::view::filter_plan::{
    color_text, filter_cell, filter_day, plan_sheet_filter, plan_table_filter, sheet_evaluator,
    with_colors, with_icons, SheetFilterChange,
};
use amba_office::xlsx::view::{CellValue, SheetTable, ViewWorkbook};
use serde::{Deserialize, Serialize};

use crate::plan_sort::{block_of, sheet_of};
use crate::sheet::unreadable;
use crate::SessionError;

/// Most values a column's checklist lists.
pub const MAX_FILTER_VALUES: usize = 1000;

/// Most days a column's checklist lists.
pub const MAX_FILTER_DAYS: usize = 20_000;

/// Most colours a column offers, of the fills and of the texts.
pub const MAX_FILTER_COLORS: usize = 60;

/// A calendar day, as the person at the screen has it. A day that does not exist, such as the
/// 31st of June, is refused with the code `bad_date` where it is used.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
pub struct Day {
    /// The year, such as 2026.
    pub year: i32,
    /// The month, from 1.
    pub month: u32,
    /// The day of the month, from 1.
    pub day: u32,
}

/// A change of a filter.
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[non_exhaustive]
pub enum FilterAction {
    /// Turn the filter on: the selection, or the current region of the active cell; its
    /// first row is the header row.
    On {
        /// The selected cells.
        selection: Rect,
        /// The row of the active cell, from 0.
        row: u32,
        /// The column of the active cell, from 0.
        col: u32,
    },
    /// Turn it off: every row of the filter is shown again.
    Off,
    /// Rows of column `col` pass when they show one of `values` (or are empty, `blank`).
    Set {
        /// The column, from 0 on the sheet.
        col: u32,
        /// The shown values that pass.
        values: Vec<String>,
        /// Empty cells pass.
        blank: bool,
        /// The dates that pass too: whole years, months, days.
        #[serde(default)]
        dates: Vec<DateGroup>,
    },
    /// Rows pass by the colour that column `col` shows.
    Color {
        /// The column, from 0 on the sheet.
        col: u32,
        /// The colour of the fill; otherwise that of the text.
        cell: bool,
        /// One of [`FilterValues::fills`] or [`FilterValues::inks`].
        color: String,
    },
    /// Rows pass by the icon that a conditional format shows in column `col`.
    Icon {
        /// The column, from 0 on the sheet.
        col: u32,
        /// One of [`FilterValues::icons`].
        #[serde(flatten)]
        icon: IconFilter,
    },
    /// Column `col` no longer filters.
    Clear {
        /// The column, from 0 on the sheet.
        col: u32,
    },
    /// Rows of column `col` pass a rule instead of a value list: one or two comparisons
    /// (`customFilters`), top/bottom N (`top10`) or a date bucket / the average
    /// (`dynamicFilter`); the first one given is written.
    Rule {
        /// The column, from 0 on the sheet.
        col: u32,
        /// One or two comparisons.
        #[serde(default)]
        custom: Option<CustomFilters>,
        /// Top or bottom N or percent.
        #[serde(default)]
        top10: Option<Top10>,
        /// A date bucket or the column average.
        #[serde(default)]
        dynamic: Option<DynamicFilter>,
    },
    /// No column filters any more; the filter stays on and every row of it is shown.
    ClearAll,
    /// The criteria are evaluated again on the values the cells have now, and on the day given.
    /// Refused for a filter with a criterion that is not evaluated.
    Reapply,
    /// Rows pass when they show, in the cell's column, what the cell shows. Without a filter one is
    /// turned on first, over the cell's table or current region, in the same change.
    CellValue {
        /// The row of the cell, from 0.
        row: u32,
        /// The column of the cell, from 0.
        col: u32,
    },
}

/// What most of a column's filled cells hold.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub enum ColumnKind {
    /// Text.
    Text,
    /// Numbers.
    Number,
    /// Numbers with a date or time format.
    Date,
}

/// A day among the values of a filter column.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct FilterDay {
    /// The day, as `2026-10-03`.
    pub day: String,
    /// What the first cell with this day shows.
    pub text: String,
}

/// The shown values of a filter column.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct FilterValues {
    /// Distinct shown texts (up to case and surrounding spaces) of the rows the sheet shows
    /// or only this column's own criterion hides, in sort order
    /// (numbers by value, text by Vietnamese collation). Dates are in `days`.
    pub items: Vec<String>,
    /// The days of the cells that hold dates, the earliest first.
    pub days: Vec<FilterDay>,
    /// Some such row of the column is empty.
    pub blank: bool,
    /// More than [`MAX_FILTER_VALUES`] distinct values or [`MAX_FILTER_DAYS`] days; the rest are not listed.
    pub truncated: bool,
    /// The colours of the fills, as `FFEB9C`, and `none` for cells without one; empty when all are the same.
    pub fills: Vec<String>,
    /// The colours of the texts, with `none` for the automatic one; empty when all are the same.
    pub inks: Vec<String>,
    /// The icons that conditional formats show; empty when there is no choice.
    pub icons: Vec<IconFilter>,
    /// Numbers or dates offer their own criteria form.
    pub kind: ColumnKind,
}

/// Every filter of a sheet: its own AutoFilter and its Excel tables, each with the table's
/// own filter when its buttons are on.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct SheetFilters {
    /// The sheet's own filter, if it has one.
    pub sheet: Option<AutoFilter>,
    /// The tables of the sheet.
    pub tables: Vec<SheetTable>,
}

/// A refused filter change with its code. The engine refuses with the same texts.
fn refused(message: impl Into<String>) -> SessionError {
    let message = message.into();
    let code = match message.as_str() {
        "the sheet has no filter" => "no_filter",
        "the sheet already has a filter" => "has_filter",
        "the column is outside the filter" => "outside_filter",
        "the filter rule is empty" => "empty_rule",
        m if m.starts_with("filter refused [empty]") => "no_data",
        _ => "filter_refused",
    };
    SessionError::invalid(code, message)
}

/// The evaluator's context on `today`.
fn context(table: &StyleTable, today: Day) -> Result<EvalContext, SessionError> {
    let Day { year, month, day } = today;
    let date = format!("{year:04}-{month:02}-{day:02}");
    let today = date
        .parse()
        .map_err(|_| SessionError::invalid("bad_date", format!("{date} is not a day")))?;
    Ok(EvalContext {
        today,
        date1904: table.date1904,
    })
}

/// The Excel table named `name` on `sheet`.
fn table_named(wb: &ViewWorkbook, sheet: &str, name: &str) -> Result<SheetTable, SessionError> {
    wb.tables(sheet)
        .map_err(unreadable)?
        .into_iter()
        .find(|t| t.name.eq_ignore_ascii_case(name))
        .ok_or_else(|| {
            SessionError::invalid("no_table", format!("no table named '{name}' on this sheet"))
        })
}

/// The filter an action works on: table `table`'s own filter, or the sheet's.
fn current_filter(
    wb: &ViewWorkbook,
    sheet: &str,
    table: Option<&SheetTable>,
) -> Result<Option<AutoFilter>, SessionError> {
    match table {
        Some(t) => Ok(t.filter.clone()),
        None => wb.auto_filter(sheet).map_err(unreadable),
    }
}

/// The sheet's AutoFilter and its tables.
pub fn sheet_filters(wb: &ViewWorkbook, sheet: &str) -> Result<SheetFilters, SessionError> {
    sheet_of(wb, sheet)?;
    let mut found = SheetFilters {
        sheet: wb.auto_filter(sheet).map_err(unreadable)?,
        tables: wb.tables(sheet).map_err(unreadable)?,
    };
    let filters = || {
        let tables = found.tables.iter().filter_map(|t| t.filter.as_ref());
        found.sheet.iter().chain(tables)
    };
    // The styles are read only for a colour criterion.
    if filters().any(|f| f.columns.iter().any(|c| c.color.is_some())) {
        let styles = wb.style_table(Locale::EnUs).map_err(unreadable)?;
        let tables = found.tables.iter_mut().filter_map(|t| t.filter.as_mut());
        for f in found.sheet.iter_mut().chain(tables) {
            *f = with_colors(f, &styles);
        }
    }
    Ok(found)
}

/// The colours met in a column, in order.
#[derive(Default)]
pub(crate) struct Colors(Vec<Option<Rgba>>);

impl Colors {
    pub(crate) fn add(&mut self, c: Option<Rgba>) {
        if !self.0.contains(&c) && self.0.len() < MAX_FILTER_COLORS {
            self.0.push(c);
        }
    }

    /// Their names; none when there is no choice, unless the column filters by them (`used`).
    pub(crate) fn listed(self, used: bool) -> Vec<String> {
        if self.0.len() < 2 && !used {
            return vec![];
        }
        let name = |c: Option<Rgba>| c.map_or_else(|| NO_COLOR.to_string(), color_text);
        self.0.into_iter().map(name).collect()
    }
}

/// The shown values of column `col` (from 0 on the sheet) in the rows that the other columns of
/// the filter leave visible. `table` names the Excel table whose filter is meant, `None` means
/// the sheet's own. A `today` that is not a day is refused (`bad_date`).
pub fn filter_values(
    wb: &ViewWorkbook,
    sheet: &str,
    table: Option<&str>,
    col: u32,
    locale: Locale,
    today: Day,
) -> Result<FilterValues, SessionError> {
    let s = sheet_of(wb, sheet)?;
    let t = table.map(|n| table_named(wb, sheet, n)).transpose()?;
    let f =
        current_filter(wb, sheet, t.as_ref())?.ok_or_else(|| refused("the sheet has no filter"))?;
    if !(f.range.first_col..=f.range.last_col).contains(&col) {
        return Err(refused("the column is outside the filter"));
    }
    let table = wb.style_table(locale).map_err(unreadable)?;
    let ctx = context(&table, today)?;
    let f = with_icons(with_colors(&f, &table), &s, &table);
    let eval = sheet_evaluator(&f, &s, ctx);
    let (mut fills, mut inks) = (Colors::default(), Colors::default());
    let mut icons = BTreeSet::new();
    let hides_unseen = f.columns.iter().any(|c| c.col != col && c.other);
    let mut days = BTreeMap::new();
    let others = f.columns.iter().any(|c| c.col != col);
    let mut seen = HashSet::new();
    let mut found: Vec<(SortValue, String)> = vec![];
    let (mut rows, mut filled) = (0u32, 0u32);
    let (mut numbers, mut dates, mut texts) = (0u32, 0u32, 0u32);
    for r in (f.range.first_row + 1)..=f.range.last_row {
        // A row counts when the sheet shows it, or when only `col`'s own criterion hides
        // it. The shown flags come first: a saved filter that went stale (its value no
        // longer in the column) still lists what Excel listed from the rows it showed.
        if others && s.row_hidden(r) {
            let cell = |c| filter_cell(&table, &s, r, c);
            // Hidden though it passes all that is evaluated: by an icon.
            if !eval.passes_except(col, cell) || (hides_unseen && eval.passes(cell)) {
                continue;
            }
        }
        rows += 1;
        let cell = filter_cell(&table, &s, r, col);
        fills.add(cell.fill);
        icons.insert(cell.icon.map(|(set, index)| (set, Reverse(index))));
        let Some(c) = s.cell(r, col) else { continue };
        let text = cell.text;
        if text.trim().is_empty() {
            continue;
        }
        filled += 1;
        inks.add(cell.ink);
        match c.value {
            CellValue::Number(_) if table.num_format(c.style).is_date_time() => dates += 1,
            CellValue::Number(_) => numbers += 1,
            _ => texts += 1,
        }
        if let CellValue::Number(n) = c.value {
            if table.num_format(c.style).is_date_time() {
                if let Some(day) = filter_day(n, &ctx).and_then(|n| ctx.date(n)) {
                    days.entry(day).or_insert_with(|| text.trim().to_string());
                    continue;
                }
            }
        }
        // One entry per value up to case and surrounding spaces, as the matching sees it;
        // the first text met is shown, trimmed.
        if seen.insert(text.trim().to_lowercase()) {
            found.push((SortValue::from_view(&c.value), text.trim().to_string()));
        }
    }
    found.sort_by(|a, b| compare_values(&a.0, &b.0, false));
    let truncated = found.len() > MAX_FILTER_VALUES || days.len() > MAX_FILTER_DAYS;
    found.truncate(MAX_FILTER_VALUES);
    let own = f.column(col).and_then(|c| c.color.as_ref());
    let kind = if numbers + dates <= texts {
        ColumnKind::Text
    } else if dates > numbers {
        ColumnKind::Date
    } else {
        ColumnKind::Number
    };
    Ok(FilterValues {
        items: found.into_iter().map(|(_, t)| t).collect(),
        fills: fills.listed(own.is_some_and(|k| k.cell)),
        icons: if icons.len() > 1 || f.column(col).is_some_and(|c| c.icon.is_some()) {
            let codes = icons.into_iter().flatten();
            codes
                .filter_map(|(set, Reverse(index))| IconFilter::of_code((set, index)))
                .collect()
        } else {
            vec![]
        },
        inks: inks.listed(own.is_some_and(|k| !k.cell)),
        days: days
            .into_iter()
            .take(MAX_FILTER_DAYS)
            .map(|(day, text)| FilterDay {
                day: day.to_string(),
                text,
            })
            .collect(),
        blank: filled < rows,
        truncated,
        kind,
    })
}

/// The operation of a filter change, worked out from the shown sheet: the criteria to write and
/// the rows to hide and show. `table` names the Excel table whose filter is meant, `None` means
/// the sheet's own. Turning the filter on with the active cell in a table always works on that
/// table's own filter, as in Excel. A `today` that is not a day is refused (`bad_date`) where the
/// change needs it.
pub fn filter_op(
    wb: &ViewWorkbook,
    sheet: &str,
    table: Option<&str>,
    action: &FilterAction,
    locale: Locale,
    today: Day,
) -> Result<Op, SessionError> {
    let s = sheet_of(wb, sheet)?;
    let target = match (table, action) {
        (Some(n), _) => Some(table_named(wb, sheet, n)?),
        // Excel: the filter of a cell in a table, or next to one (its region runs into the
        // table), is the table's own.
        (
            None,
            FilterAction::On {
                selection,
                row,
                col,
            },
        ) => match wb.table_at(sheet, *row, *col).map_err(unreadable)? {
            Some(t) => Some(t),
            None => match block_of(&s, *selection, *row, *col) {
                Some(r) => wb
                    .tables(sheet)
                    .map_err(unreadable)?
                    .into_iter()
                    .find(|t| t.range.intersects(&r)),
                None => None,
            },
        },
        (None, FilterAction::CellValue { row, col }) => {
            wb.table_at(sheet, *row, *col).map_err(unreadable)?
        }
        _ => None,
    };
    let block = |selection: Rect, row: u32, col: u32| {
        block_of(&s, selection, row, col)
            .filter(|r| r.first_row < r.last_row)
            .ok_or_else(|| refused("filter refused [empty]: select a cell in a block of data"))
    };
    let change = match action {
        // The table's buttons are on: Excel's Filter turns them off.
        FilterAction::On { .. } if target.as_ref().is_some_and(|t| t.filter.is_some()) => {
            SheetFilterChange::Off
        }
        FilterAction::On {
            selection,
            row,
            col,
        } => SheetFilterChange::On {
            range: match &target {
                Some(t) => t.filter_range(),
                None if s.auto_filter().is_some() => {
                    return Err(refused("the sheet already has a filter"))
                }
                None => block(*selection, *row, *col)?,
            },
        },
        FilterAction::Off => SheetFilterChange::Off,
        FilterAction::Set {
            col,
            values,
            blank,
            dates,
        } => SheetFilterChange::Set {
            col: *col,
            values: values.clone(),
            blank: *blank,
            dates: dates.clone(),
        },
        FilterAction::Icon { col, icon } => SheetFilterChange::Icon {
            col: *col,
            set: icon.set.clone(),
            index: icon.index,
        },
        FilterAction::Color { col, cell, color } => SheetFilterChange::Color {
            col: *col,
            cell: *cell,
            color: color.clone(),
        },
        FilterAction::Clear { col } => SheetFilterChange::Clear { col: *col },
        FilterAction::Rule {
            col,
            custom,
            top10,
            dynamic,
        } => SheetFilterChange::Rule {
            col: *col,
            custom: custom.clone(),
            top10: top10.clone(),
            dynamic: dynamic.clone(),
        },
        FilterAction::ClearAll => SheetFilterChange::ClearAll,
        FilterAction::Reapply => SheetFilterChange::Reapply,
        FilterAction::CellValue { row, col } => {
            let cell = Rect {
                first_row: *row,
                last_row: *row,
                first_col: *col,
                last_col: *col,
            };
            SheetFilterChange::CellValue {
                row: *row,
                col: *col,
                range: match &target {
                    None if s.auto_filter().is_none() => Some(block(cell, *row, *col)?),
                    _ => None,
                },
            }
        }
    };
    let styles = wb.style_table(locale).map_err(unreadable)?;
    let ctx = context(&styles, today)?;
    match &target {
        Some(t) => plan_table_filter(sheet, t, &s, &styles, ctx, &change),
        None => plan_sheet_filter(sheet, &s, &styles, ctx, &change),
    }
    .map_err(refused)
}

#[cfg(test)]
#[path = "plan_filter_tests.rs"]
mod tests;
