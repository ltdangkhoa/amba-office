//! Which rows a sheet's AutoFilter lets through, worked out on the parsed sheet: the cell a
//! criterion sees ([`filter_cell`]), the filter prepared over the sheet's data rows
//! ([`sheet_evaluator`]), and the engine op of a change of the sheet's own filter
//! ([`plan_sheet_filter`]) or of an Excel table's ([`plan_table_filter`]) with the rows to
//! hide and show.
//!
//! Both write paths of a filter change take their op from here: the engine's
//! ([`crate::xlsx::ops::Op::SetAutoFilter`] through the whole-part edit) and the splice of a
//! large sheet ([`crate::xlsx::filter_patch`]). The criteria are those of
//! [`crate::xlsx::filter_criteria`].

use serde::Deserialize;

use super::{CellValue, SheetTable, ViewSheet};
use crate::color::Rgba;
use crate::numfmt::Value;
use crate::xlsx::auto_filter::{AutoFilter, FilterColumn};
use crate::xlsx::filter_criteria::{
    ColorFilter, CustomFilters, DateGroup, DynamicFilter, EvalContext, FilterCell, FilterEval,
    IconFilter, Top10, NO_COLOR,
};
use crate::xlsx::ops::Op;
use crate::xlsx::paint::paint_own;
use crate::xlsx::sort::Rect;
use crate::xlsx::style_table::{Pattern, StyleTable};
use crate::xlsx::tile_extras::Graphic;
use crate::xlsx::EResult;

/// A change of a sheet's own AutoFilter, or of an Excel table's.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[non_exhaustive]
pub enum SheetFilterChange {
    /// Turn the filter on over `range` (its first row is the header row).
    On {
        /// The filter range, header row first.
        range: Rect,
    },
    /// Turn it off: every hidden row of the filter is shown again.
    Off,
    /// Rows of column `col` pass when they show one of `values` (or are empty, `blank`).
    Set {
        /// The column, 0-based on the sheet.
        col: u32,
        /// The shown values that pass.
        values: Vec<String>,
        /// Empty cells pass.
        blank: bool,
        /// The dates that pass too.
        #[serde(default)]
        dates: Vec<DateGroup>,
    },
    /// Rows pass by the colour that column `col` shows.
    Color {
        /// The column, 0-based on the sheet.
        col: u32,
        /// The colour of the fill; otherwise that of the text.
        cell: bool,
        /// The colour as `FFEB9C`, or `none` for no fill or the automatic text colour.
        color: String,
    },
    /// Rows pass by the icon that a conditional format shows in column `col`.
    Icon {
        /// The column, 0-based on the sheet.
        col: u32,
        /// The set of icons, such as `3Arrows`.
        set: String,
        /// The icon of it, from 0 for the lowest band.
        index: u32,
    },
    /// Column `col` no longer filters.
    Clear {
        /// The column, 0-based on the sheet.
        col: u32,
    },
    /// Rows of column `col` pass a rule: one or two comparisons, top/bottom N, or a date
    /// bucket or the average; the first one given is written.
    Rule {
        /// The column, 0-based on the sheet.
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
    /// The saved criteria are evaluated again on the current values (and the current day):
    /// rows are hidden and shown to match, and the bounds, average or threshold a criterion
    /// was written with are brought up to date. Refused for a filter with a criterion that
    /// is not evaluated, whose rows it would show again.
    Reapply,
    /// Rows pass when they show, in column `col`, what cell (`row`, `col`) shows (empty
    /// cells when it is empty). Without a filter one is turned on over `range` in the same
    /// change; a table's is over its own rows.
    CellValue {
        /// The cell's row, 0-based: a data row of the filter.
        row: u32,
        /// The cell's column, 0-based on the sheet.
        col: u32,
        /// The filter range, header row first, when the sheet has no filter yet.
        #[serde(default)]
        range: Option<Rect>,
    },
}

/// Cell (`row`, `col`) of `sheet` as a criterion sees it: its shown text and its number.
pub fn filter_cell(styles: &StyleTable, sheet: &ViewSheet, row: u32, col: u32) -> FilterCell {
    let Some(c) = sheet.cell(row, col) else {
        // An empty cell is painted as its row, else its column.
        let style = sheet.row_meta(row).and_then(|m| m.style);
        let style = style.or_else(|| sheet.col_span(col)?.style);
        return FilterCell {
            fill: style.and_then(|s| styles.style(s).fill.color),
            ..Default::default()
        };
    };
    let number = match c.value {
        CellValue::Number(n) => Some(n),
        _ => None,
    };
    // The bands of a table style are no colours to filter by, nor are the shades of a colour scale.
    let painted = paint_own(styles, sheet, &c);
    let automatic = |c: Rgba| c == styles.normal_font().color.unwrap_or(Rgba::BLACK);
    let icon = match painted.graphic {
        Some(Graphic::Icon { set, index }) => Some((set, index)),
        _ => None,
    };
    FilterCell {
        icon,
        fill: painted.style.fill.color.filter(|_| !painted.scaled),
        ink: painted.style.font.color.filter(|c| !automatic(*c)),
        text: painted.formatted.map(|f| f.text).unwrap_or_default(),
        number,
    }
}

/// `f` with the colours its colour criteria name in `styles`. One whose colour is not found there
/// becomes [`FilterColumn::other`].
pub fn with_colors(f: &AutoFilter, styles: &StyleTable) -> AutoFilter {
    let mut f = f.clone();
    for c in &mut f.columns {
        let Some(k) = c.color.as_mut().filter(|k| k.color.is_none()) else {
            continue;
        };
        let dxf = k.dxf.and_then(|d| styles.dxfs.get(d as usize));
        let color = if k.cell {
            dxf.and_then(|d| d.fill.as_ref()).map(|f| match f.pattern {
                // A filter's format has its colour in front, unlike a conditional format's.
                Pattern::Solid => f.fg.or(f.bg),
                _ => f.color,
            })
        } else {
            let automatic = styles.normal_font().color.unwrap_or(Rgba::BLACK);
            dxf.map(|d| d.font.color.filter(|c| *c != automatic))
        };
        match color {
            Some(c) => k.color = Some(c.map_or_else(|| NO_COLOR.into(), color_text)),
            None => c.other = true,
        }
    }
    f
}

/// `f` with each criterion by an icon that no cell of its column shows as [`FilterColumn::other`]: the
/// file may show it by a rule that is not painted, and its rows are to stay as they are.
pub fn with_icons(f: AutoFilter, sheet: &ViewSheet, styles: &StyleTable) -> AutoFilter {
    let mut f = f;
    let rows = (f.range.first_row + 1)..=f.range.last_row;
    for c in &mut f.columns {
        let Some(icon) = c.icon.as_ref().map(IconFilter::code) else {
            continue;
        };
        let shows = |r| filter_cell(styles, sheet, r, c.col).icon == icon;
        c.other = icon.is_none() || !rows.clone().any(shows);
    }
    f
}

/// `c` as a colour criterion names it: `FFEB9C`.
pub fn color_text(c: Rgba) -> String {
    format!("{:06X}", c.0 >> 8)
}

/// `n` when a value list takes a cell with this number and a date format for a date: not a time of
/// day alone, nor one of the days before March 1900 that spreadsheets count one off.
pub fn filter_day(n: f64, ctx: &EvalContext) -> Option<f64> {
    (n >= if ctx.date1904 { 1.0 } else { 61.0 }).then_some(n)
}

/// `f` prepared over the data rows of `sheet` (the numbers top-N and average criteria
/// need are read from them). Colours are looked up before, by [`with_colors`].
pub fn sheet_evaluator(f: &AutoFilter, sheet: &ViewSheet, ctx: EvalContext) -> FilterEval {
    let rows = (f.range.first_row + 1)..f.range.last_row.saturating_add(1);
    f.evaluator(ctx, |col| {
        sheet
            .cells_in(rows.clone(), col..col + 1)
            .filter_map(|c| match c.value {
                CellValue::Number(n) => Some(n),
                _ => None,
            })
            .collect()
    })
}

/// The 1-based data rows of `range` that `sheet` shows hidden.
pub fn hidden_rows(sheet: &ViewSheet, range: &Rect) -> Vec<u32> {
    ((range.first_row + 1)..=range.last_row)
        .filter(|r| sheet.row_hidden(*r))
        .map(|r| r + 1)
        .collect()
}

/// The rows to hide and to show (1-based) so that the data rows of `f` that pass it are
/// shown and the others hidden, and the evaluator it used.
pub fn rows_to_change(
    f: &AutoFilter,
    sheet: &ViewSheet,
    styles: &StyleTable,
    ctx: EvalContext,
) -> (Vec<u32>, Vec<u32>, FilterEval) {
    let eval = sheet_evaluator(f, sheet, ctx);
    let (mut hide, mut show) = (vec![], vec![]);
    for r in (f.range.first_row + 1)..=f.range.last_row {
        let pass = eval.passes(|c| filter_cell(styles, sheet, r, c));
        match (pass, sheet.row_hidden(r)) {
            (false, false) => hide.push(r + 1),
            (true, true) => show.push(r + 1),
            _ => {}
        }
    }
    (hide, show, eval)
}

/// The op of `change` on the own AutoFilter of `sheet` (named `name`), worked out from the
/// parsed sheet: the criteria to write (a top-N threshold or date bounds filled in) and the
/// rows to hide and show. Errors as the viewer reports them (no filter, a column outside it,
/// an empty rule, a filter already on).
pub fn plan_sheet_filter(
    name: &str,
    sheet: &ViewSheet,
    styles: &StyleTable,
    ctx: EvalContext,
    change: &SheetFilterChange,
) -> EResult<Op> {
    let filter = sheet
        .auto_filter()
        .map(|f| with_icons(with_colors(f, styles), sheet, styles));
    let target = Target {
        name,
        table: None,
        filter: filter.as_ref(),
    };
    plan(&target, sheet, styles, ctx, change)
}

/// [`plan_sheet_filter`] on the own filter of Excel table `table` of the sheet. Its range is
/// always the table's header and data rows; a `range` in `change` is not read.
pub fn plan_table_filter(
    name: &str,
    table: &SheetTable,
    sheet: &ViewSheet,
    styles: &StyleTable,
    ctx: EvalContext,
    change: &SheetFilterChange,
) -> EResult<Op> {
    let filter = table
        .filter
        .as_ref()
        .map(|f| with_icons(with_colors(f, styles), sheet, styles));
    let target = Target {
        name,
        table: Some(table),
        filter: filter.as_ref(),
    };
    plan(&target, sheet, styles, ctx, change)
}

/// The filter a change works on.
struct Target<'a> {
    /// The sheet's name.
    name: &'a str,
    /// The Excel table whose own filter it is.
    table: Option<&'a SheetTable>,
    /// The filter as it is now, when on.
    filter: Option<&'a AutoFilter>,
}

impl Target<'_> {
    fn op(
        &self,
        range: Option<Rect>,
        set: Vec<FilterColumn>,
        clear: Vec<u32>,
        hide: Vec<u32>,
        show: Vec<u32>,
    ) -> Op {
        Op::SetAutoFilter {
            sheet: self.name.to_string(),
            table: self.table.map(|t| t.name.clone()),
            range: range.map(|r| r.to_a1()),
            set,
            clear,
            hide,
            show,
        }
    }

    /// The range a filter turned on covers: the table's own, else `range`.
    fn new_range(&self, range: Rect) -> EResult<Rect> {
        let r = self.table.map_or(range, SheetTable::filter_range);
        let why = match self.table {
            Some(t) if t.header_rows == 0 || r.first_row >= r.last_row => {
                "the table has no header or data rows"
            }
            None if r.first_row >= r.last_row => "select a cell in a block of data",
            _ => return Ok(r),
        };
        Err(format!("filter refused [empty]: {why}"))
    }

    fn current(&self) -> EResult<&AutoFilter> {
        self.filter.ok_or_else(|| "the sheet has no filter".into())
    }

    /// The filter, when some column of it filters.
    fn filtering(&self) -> EResult<&AutoFilter> {
        let f = self.current()?;
        if f.columns.is_empty() {
            return Err("no column of the filter has a criterion".into());
        }
        Ok(f)
    }
}

fn plan(
    target: &Target<'_>,
    sheet: &ViewSheet,
    styles: &StyleTable,
    ctx: EvalContext,
    change: &SheetFilterChange,
) -> EResult<Op> {
    // One column's criterion: the filter it goes in, the column, what it becomes.
    let (f, col, new_col) = match change {
        SheetFilterChange::On { range } => {
            if target.filter.is_some() {
                return Err("the sheet already has a filter".into());
            }
            let range = target.new_range(*range)?;
            return Ok(target.op(Some(range), vec![], vec![], vec![], vec![]));
        }
        SheetFilterChange::Off => {
            let show = hidden_rows(sheet, &target.current()?.range);
            return Ok(target.op(None, vec![], vec![], vec![], show));
        }
        SheetFilterChange::ClearAll => {
            let f = target.filtering()?;
            let clear = f.columns.iter().map(|c| c.col).collect();
            let show = hidden_rows(sheet, &f.range);
            return Ok(target.op(Some(f.range), vec![], clear, vec![], show));
        }
        SheetFilterChange::Reapply => {
            let f = target.filtering()?;
            if f.columns.iter().any(|c| c.other) {
                return Err(
                    "a filter by an icon that no cell shows cannot be applied again".into(),
                );
            }
            let (hide, show, eval) = rows_to_change(f, sheet, styles, ctx);
            // Only the criteria whose worked-out bounds moved are written again.
            let set = f
                .columns
                .iter()
                .filter_map(|c| eval.written(c.col).filter(|w| w != c))
                .collect();
            return Ok(target.op(Some(f.range), set, vec![], hide, show));
        }
        SheetFilterChange::CellValue { row, col, range } => {
            let f = match target.filter {
                Some(f) => f.clone(),
                None => {
                    let over = target.table.map(|t| t.range).or(*range);
                    AutoFilter {
                        range: target.new_range(over.ok_or("the sheet has no filter")?)?,
                        columns: vec![],
                    }
                }
            };
            let r = &f.range;
            if !(r.first_row + 1..=r.last_row).contains(row)
                || !(r.first_col..=r.last_col).contains(col)
            {
                return Err(
                    "filter refused [empty]: select a cell of the filter below the header row"
                        .into(),
                );
            }
            let cell = filter_cell(styles, sheet, *row, *col);
            // A date passes as itself, as a spreadsheet keeps it, not as the text it shows. Its time
            // of day counts only where the cell shows it.
            let date = sheet.cell(*row, *col).and_then(|c| {
                let is_date = styles.num_format(c.style).is_date_time();
                let n = filter_day(cell.number.filter(|_| is_date)?, &ctx)?;
                let shown = |n| styles.format_cell(c.style, Value::Number(n)).text;
                let whole = shown(n) == shown(n.floor());
                DateGroup::of(if whole { n.floor() } else { n }, &ctx)
            });
            let text = cell.text;
            // Shown texts are listed and compared trimmed, ignoring case.
            let text = text.trim();
            let c = FilterColumn {
                col: *col,
                blank: text.is_empty(),
                values: (!text.is_empty() && date.is_none())
                    .then(|| text.to_string())
                    .into_iter()
                    .collect(),
                dates: date.into_iter().collect(),
                ..Default::default()
            };
            (f, *col, Some(c))
        }
        SheetFilterChange::Set {
            col,
            values,
            blank,
            dates,
        } => {
            let c = FilterColumn {
                col: *col,
                values: values.clone(),
                blank: *blank,
                dates: dates.clone(),
                ..Default::default()
            };
            (target.current()?.clone(), *col, Some(c))
        }
        SheetFilterChange::Clear { col } => (target.current()?.clone(), *col, None),
        SheetFilterChange::Rule {
            col,
            custom,
            top10,
            dynamic,
        } => {
            let c = FilterColumn {
                col: *col,
                custom: custom.clone().filter(|c| (1..=2).contains(&c.conds.len())),
                top10: top10.clone().filter(|t| t.val > 0.0),
                dynamic: dynamic.clone(),
                ..Default::default()
            };
            (target.current()?.clone(), *col, Some(c))
        }
        SheetFilterChange::Icon { col, set, index } => {
            let k = IconFilter {
                set: set.clone(),
                index: *index,
            };
            if k.code().is_none() {
                return Err(format!("there is no icon {index} of '{set}'"));
            }
            let c = FilterColumn {
                col: *col,
                icon: Some(k),
                ..Default::default()
            };
            (target.current()?.clone(), *col, Some(c))
        }
        SheetFilterChange::Color { col, cell, color } => {
            let k = ColorFilter {
                cell: *cell,
                color: Some(color.clone()),
                dxf: None,
            };
            if !k.is_known() {
                return Err(format!("'{color}' is not a colour"));
            }
            let c = FilterColumn {
                col: *col,
                color: Some(k),
                ..Default::default()
            };
            (target.current()?.clone(), *col, Some(c))
        }
    };
    if !(f.range.first_col..=f.range.last_col).contains(&col) {
        return Err("the column is outside the filter".into());
    }
    if matches!(change, SheetFilterChange::Rule { .. })
        && new_col.as_ref().is_some_and(FilterColumn::is_value_list)
    {
        return Err("the filter rule is empty".into());
    }
    let before = f.clone();
    let mut next = f;
    next.columns.retain(|c| c.col != col);
    next.columns.extend(new_col.iter().cloned());
    let (hide, mut show, eval) = rows_to_change(&next, sheet, styles, ctx);
    if next.columns.iter().any(|c| c.other) {
        // A hidden row that passes all we can evaluate is hidden by a criterion we cannot: it stays so.
        let before = sheet_evaluator(&before, sheet, ctx);
        show.retain(|r| !before.passes(|c| filter_cell(styles, sheet, r - 1, c)));
    }
    let set: Vec<FilterColumn> = new_col
        .and_then(|c| eval.written(c.col))
        .into_iter()
        .collect();
    let clear = if set.is_empty() { vec![col] } else { vec![] };
    Ok(target.op(Some(next.range), set, clear, hide, show))
}

#[cfg(test)]
#[path = "tests_filter_plan.rs"]
mod tests;
