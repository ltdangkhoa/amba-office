//! A new chart from cells: what its series, their names and their categories are, as Excel reads the cells.

use amba_office::numfmt::Locale;
use amba_office::verifier::refs::{col_to_letters, quote_sheet};
use amba_office::xlsx::ops::{Op, SeriesSpec};
use amba_office::xlsx::sort::current_region;
use amba_office::xlsx::view::{CellValue, ViewSheet, ViewWorkbook};
use serde::Deserialize;

use crate::cell_area::CellArea;
use crate::plan_sort::sheet_of;
use crate::sheet::unreadable;
use crate::SessionError;

/// Most series of a chart, as in Excel.
const MOST_SERIES: usize = 255;

/// A chart to make from cells.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewChart {
    /// The cells it shows; one cell stands for the filled cells around it. Several ranges lie side by side in
    /// the same rows, or below each other in the same columns.
    pub ranges: Vec<CellArea>,
    /// One of [`CHART_TYPES`](amba_office::xlsx::chart_edit::CHART_TYPES).
    #[serde(rename = "type")]
    pub kind: String,
    /// The cells it lies over.
    pub place: CellArea,
}

/// What a cell is for a chart.
#[derive(Clone, Copy, PartialEq)]
enum Is {
    Empty,
    Number,
    /// A text, or a date or time: it names a point.
    Label,
}

/// The cells of a chart, turned so that a series is always a column.
struct Cells<'a> {
    sheet: &'a ViewSheet,
    dates: Vec<bool>,
    area: CellArea,
    /// A series is a row of the sheet.
    turned: bool,
}

impl Cells<'_> {
    /// Points, series.
    fn size(&self) -> (u32, u32) {
        let (a, turned) = (&self.area, self.turned);
        let (rows, cols) = (a.last_row - a.first_row + 1, a.last_col - a.first_col + 1);
        if turned {
            (cols, rows)
        } else {
            (rows, cols)
        }
    }

    fn place(&self, point: u32, series: u32) -> (u32, u32) {
        let (r, c) = if self.turned {
            (series, point)
        } else {
            (point, series)
        };
        (self.area.first_row + r, self.area.first_col + c)
    }

    fn is(&self, point: u32, series: u32) -> Is {
        let (row, col) = self.place(point, series);
        let Some(c) = self.sheet.cell(row, col) else {
            return Is::Empty;
        };
        match c.value {
            CellValue::Empty => Is::Empty,
            CellValue::Text("") => Is::Empty,
            CellValue::Number(_) if self.dates.get(c.style as usize) != Some(&true) => Is::Number,
            CellValue::Error(_) => Is::Number,
            _ => Is::Label,
        }
    }

    /// Of each series, how many numbers and labels it has.
    fn counts(&self) -> Vec<(u32, u32)> {
        let a = &self.area;
        let mut out = vec![(0, 0); self.size().1 as usize];
        let (rows, cols) = (a.first_row..a.last_row + 1, a.first_col..a.last_col + 1);
        for c in self.sheet.cells_in(rows, cols) {
            let (point, series) = match self.turned {
                true => (c.col - a.first_col, c.row - a.first_row),
                false => (c.row - a.first_row, c.col - a.first_col),
            };
            match self.is(point, series) {
                Is::Number => out[series as usize].0 += 1,
                Is::Label => out[series as usize].1 += 1,
                Is::Empty => {}
            }
        }
        out
    }

    /// The points before the data of the series `values`: their headers, and a title over them. A row of
    /// numbers, such as years, is one when its corner is empty.
    fn headers(&self, values: &[u32]) -> u32 {
        let (points, series) = self.size();
        let has = |p: u32, what: Is| values.iter().any(|&s| self.is(p, s) == what);
        if series > 1 && points > 1 && self.is(0, 0) == Is::Empty && self.is(1, 0) != Is::Empty {
            return 1;
        }
        let data = (0..points).find(|&p| has(p, Is::Number)).unwrap_or(0);
        let last = (0..data).rev().find(|&p| has(p, Is::Label));
        last.map_or(0, |p| p + 1)
    }

    /// The cells of a series from point `from` on, as a formula names them.
    fn range(&self, sheet: &str, from: u32, to: u32, series: u32) -> String {
        let (a, b) = (self.place(from, series), self.place(to, series));
        let cell = |(r, c): (u32, u32)| format!("${}${}", col_to_letters(c), r + 1);
        match a == b {
            true => format!("{sheet}!{}", cell(a)),
            false => format!("{sheet}!{}:{}", cell(a), cell(b)),
        }
    }
}

/// The part of `area` with values; the filled cells around it when it is one cell.
fn filled(sheet: &ViewSheet, area: CellArea) -> Option<CellArea> {
    let used = sheet.value_range()?;
    let mut a = area;
    if a.first_row == a.last_row && a.first_col == a.last_col {
        let has = |r: u32, c: u32| {
            let cell = sheet.cell(r, c);
            cell.is_some_and(|c| !c.value.is_empty())
        };
        let (row, col) = (a.first_row, a.first_col);
        let end = (used.last_row.max(row), used.last_col.max(col));
        let r = current_region(has, row, col, end.0, end.1);
        (a.first_row, a.last_row) = (r.first_row, r.last_row);
        (a.first_col, a.last_col) = (r.first_col, r.last_col);
    }
    a.first_row = a.first_row.max(used.first_row);
    a.first_col = a.first_col.max(used.first_col);
    a.last_row = a.last_row.min(used.last_row);
    a.last_col = a.last_col.min(used.last_col);
    (a.first_row <= a.last_row && a.first_col <= a.last_col).then_some(a)
}

/// The box around `ranges`, and whether its series are its rows; no answer for one range. Refused when the ranges
/// have neither the same rows nor the same columns.
fn around(ranges: &[CellArea]) -> Result<(CellArea, Option<bool>), SessionError> {
    let Some((&one, more)) = ranges.split_first() else {
        return Err(SessionError::invalid("chart_no_numbers", "no cells"));
    };
    if more.is_empty() {
        return Ok((one, None));
    }
    let rows = |a: &CellArea| (a.first_row, a.last_row);
    let cols = |a: &CellArea| (a.first_col, a.last_col);
    let turned = match (
        more.iter().all(|a| rows(a) == rows(&one)),
        more.iter().all(|a| cols(a) == cols(&one)),
    ) {
        (true, _) => false,
        (_, true) => true,
        _ => {
            let text = "the ranges have neither the same rows nor the same columns";
            return Err(SessionError::invalid("chart_ranges", text));
        }
    };
    let mut all = one;
    for a in more {
        all.first_row = all.first_row.min(a.first_row);
        all.first_col = all.first_col.min(a.first_col);
        all.last_row = all.last_row.max(a.last_row);
        all.last_col = all.last_col.max(a.last_col);
    }
    Ok((all, Some(turned)))
}

/// The operation that makes `chart` on `sheet`. The longer side of the cells are the points. Texts and dates
/// before the numbers name the points, those above them the series. A scatter chart takes its first numbers as
/// the horizontal ones; a pie shows one series.
pub fn chart_of_cells(
    wb: &ViewWorkbook,
    sheet: &str,
    chart: &NewChart,
) -> Result<Op, SessionError> {
    let shown = sheet_of(wb, sheet)?;
    let none = || SessionError::invalid("chart_no_numbers", "no numbers in these cells");
    let (area, turned) = around(&chart.ranges)?;
    let area = filled(&shown, area).ok_or_else(none)?;
    let styles = wb.style_table(Locale::default()).map_err(unreadable)?;
    let date = |s: u32| styles.num_format(s).is_date_time();
    let mut cells = Cells {
        sheet: &shown,
        dates: (0..styles.styles.len() as u32).map(date).collect(),
        area,
        turned: false,
    };
    let (rows, cols) = cells.size();
    cells.turned = turned.unwrap_or(cols > rows);
    let (points, all) = cells.size();
    let mut counts = cells.counts();
    for (i, n) in counts.iter_mut().enumerate() {
        let (row, col) = cells.place(0, i as u32);
        let inside = |a: &CellArea| match cells.turned {
            true => (a.first_row..=a.last_row).contains(&row),
            false => (a.first_col..=a.last_col).contains(&col),
        };
        if turned.is_some() && !chart.ranges.iter().any(inside) {
            *n = (0, 0);
        }
    }
    let of = |s: u32| counts[s as usize];
    // A word among many numbers leaves a gap; a number among words names a point.
    let mut values: Vec<u32> = (0..all).filter(|&s| of(s).0 >= of(s).1.max(1)).collect();
    if values.is_empty() {
        values = (0..all).filter(|&s| of(s).0 > 0).collect();
    }
    let before = *values.first().ok_or_else(none)?;
    let first = cells.headers(&values);
    let mut names = (0..before).find(|&s| of(s).1 > 0);
    let corner = first > 0 && cells.is(first - 1, 0) == Is::Empty;
    let scatter = chart.kind == "scatter";
    // Numbers under an empty corner, such as years, and the horizontal numbers of a scatter chart.
    if names.is_none() && values.len() > 1 && (corner || scatter) {
        names = Some(values.remove(0));
    }
    if matches!(chart.kind.as_str(), "pie" | "doughnut") {
        values.truncate(1);
    }
    if values.len() > MOST_SERIES {
        let n = values.len();
        let text = format!("{n} series; a chart has at most {MOST_SERIES}");
        return Err(SessionError::invalid("chart_too_many", text));
    }
    let on = quote_sheet(sheet);
    let name = |s: u32| match first > 0 && cells.is(first - 1, s) != Is::Empty {
        true => cells.range(&on, first - 1, first - 1, s),
        false => String::new(),
    };
    let title = match values[..] {
        [one] if first > 0 => {
            let (r, c) = cells.place(first - 1, one);
            match shown.cell(r, c).map(|c| c.value) {
                Some(CellValue::Text(t)) => t.to_string(),
                _ => String::new(),
            }
        }
        _ => String::new(),
    };
    let series = values.iter().map(|&s| SeriesSpec {
        name: name(s),
        categories: names.map_or_else(String::new, |n| cells.range(&on, first, points - 1, n)),
        values: cells.range(&on, first, points - 1, s),
    });
    let p = &chart.place;
    Ok(Op::AddChart {
        sheet: sheet.to_string(),
        kind: chart.kind.clone(),
        title,
        anchor: format!("{}{}", col_to_letters(p.first_col), p.first_row + 1),
        size: Some((
            p.last_col.saturating_sub(p.first_col) + 1,
            p.last_row.saturating_sub(p.first_row) + 1,
        )),
        series: series.collect(),
    })
}

#[cfg(test)]
#[path = "plan_charts_tests.rs"]
mod tests;
