//! `SUBTOTAL(function_num, ref1, …)`, the function of a table's totals row
//! (`SUBTOTAL(109,[Amount])`). Function numbers 1–11 are AVERAGE, COUNT, COUNTA, MAX, MIN,
//! PRODUCT, STDEV, STDEVP, SUM, VAR and VARP; 101–111 are the same but also skip the rows of
//! the sheet that are hidden by hand ([`super::super::SheetGrid::hidden_rows`]). Both skip
//! the rows a filter hides ([`super::super::SheetGrid::filtered_rows`]). As in Excel, cells
//! of the ranges that hold a `SUBTOTAL` or `AGGREGATE` formula are skipped (no double
//! counting), and texts and logicals of a range are not numbers (COUNTA counts them).
//!
//! `AGGREGATE` is the same with more functions, and with options for what is left out.

use super::super::{is_subtotal, CellEntry, Parser, Val, MAX_RANGE_CELLS};
use super::series::most_often;
use super::{Arg, Rect};

/// What is left out of the cells of a range.
#[derive(Clone, Copy, Default)]
struct Skip {
    /// Rows that are hidden, by hand or by a filter.
    hidden: bool,
    /// Rows that a filter hides.
    filtered: bool,
    /// `SUBTOTAL` and `AGGREGATE` formulas.
    nested: bool,
    errors: bool,
}

impl Parser<'_> {
    pub(super) fn subtotal(&mut self, args: &[Arg]) -> Option<Val> {
        let code = match args.first()? {
            Arg::Scalar(v) => self.num(v.clone())?,
            Arg::Range(rect) if rect.rows == 1 && rect.cols == 1 => {
                let v = self.cell_at(rect, 0, 0).ok()?;
                self.num(v)?
            }
            _ => return self.excel_error("SUBTOTAL needs a function number"),
        }
        .trunc() as i64;
        let hidden = code > 100;
        let f = if hidden { code - 100 } else { code };
        if !(1..=11).contains(&f) || args.len() < 2 {
            return self.excel_error("SUBTOTAL function number out of range");
        }
        let skip = Skip {
            hidden,
            filtered: true,
            nested: true,
            errors: false,
        };
        let (mut numbers, mut filled) = (vec![], 0);
        for a in &args[1..] {
            let Arg::Range(rect) = a else {
                // Excel takes references only after the function number.
                return self.excel_error("SUBTOTAL of a value that is not a reference");
            };
            filled += self.visible(rect, skip, &mut numbers)?;
        }
        self.of_visible("SUBTOTAL", f, numbers, filled)
    }

    /// `AGGREGATE(function_num, options, ref1, …)`, and `AGGREGATE(function_num, options, array, k)` for
    /// the functions 14 to 19. Without a value where a range has rows that a filter hides and the options
    /// do not say to leave hidden rows out.
    pub(super) fn aggregate(&mut self, args: &[Arg]) -> Option<Val> {
        let [code, options, lists @ ..] = args else {
            return self.unknown("AGGREGATE: wrong number of arguments");
        };
        let code = self.arg_value(code).and_then(|v| self.num(v))?.trunc();
        let options = match options {
            Arg::Omitted => 0.0,
            a => self.arg_value(a).and_then(|v| self.num(v))?.trunc(),
        };
        if !(1.0..=19.0).contains(&code) || !(0.0..=7.0).contains(&options) || lists.is_empty() {
            return self.unknown("AGGREGATE: a function or an option that there is not");
        }
        let (code, options) = (code as i64, options as i64);
        let skip = Skip {
            hidden: matches!(options, 1 | 3 | 5 | 7),
            filtered: false,
            nested: options < 4,
            errors: matches!(options, 2 | 3 | 6 | 7),
        };
        let (lists, place) = match (code, lists) {
            (..=13, _) => (lists, None),
            (_, [list, place]) if !matches!(place, Arg::Omitted) => {
                let place = self.arg_value(place).and_then(|v| self.num(v));
                // The numbers may have an error too, that comes first.
                self.sure &= place.is_some();
                (std::slice::from_ref(list), Some(place?))
            }
            _ => return self.unknown("AGGREGATE: wrong number of arguments"),
        };
        let (mut numbers, mut filled) = (vec![], 0);
        for a in lists {
            let Arg::Range(rect) = a else {
                return self.unknown("AGGREGATE of a value that is not a reference");
            };
            let made = Self::is_scratch(rect);
            if made && place.is_none() {
                return self.unknown("AGGREGATE of an array where it takes references");
            }
            let mut rows = rect.r1..rect.r1 + self.live_rows(rect);
            if !skip.hidden && rows.any(|r| self.hides(rect, r).is_some_and(|(_, f)| f)) {
                return self.unknown("AGGREGATE: whether rows that a filter hides count");
            }
            filled += self.visible(rect, skip, &mut numbers)?;
        }
        let name = match code {
            12 | 13 if numbers.is_empty() => {
                return self.unknown("AGGREGATE of no numbers");
            }
            12 => {
                numbers.sort_by(f64::total_cmp);
                let n = numbers.len();
                return Some(Val::Num((numbers[(n - 1) / 2] + numbers[n / 2]) / 2.0));
            }
            13 => {
                return match most_often(&numbers) {
                    Some(n) => Some(Val::Num(n)),
                    None => self.excel_error_as("#N/A", "AGGREGATE: no number is there twice"),
                }
            }
            14 => "LARGE",
            15 => "SMALL",
            16 => "PERCENTILE.INC",
            17 => "QUARTILE.INC",
            18 => "PERCENTILE.EXC",
            19 => "QUARTILE.EXC",
            _ => return self.of_visible("AGGREGATE", code, numbers, filled),
        };
        self.placed(name, numbers, place?)
    }

    /// Whether a row of the sheet of `rect` is hidden, and whether a filter hides it. `None` where nothing is
    /// known of that sheet.
    fn hides(&self, rect: &Rect, row: usize) -> Option<(bool, bool)> {
        let (hidden, filtered) = match &rect.target {
            None => (&self.grid.hidden_rows, &self.grid.filtered_rows),
            Some(_) if Self::is_scratch(rect) => return Some((false, false)),
            Some(key) => {
                let sheet = self.grid.left_outside.get(key)?;
                (&sheet.hidden_rows, &sheet.filtered_rows)
            }
        };
        Some((hidden.contains(&row), filtered.contains(&row)))
    }

    /// Whether the cell is a subtotal itself.
    fn holds_subtotal(&self, rect: &Rect, at: (usize, usize)) -> bool {
        match &rect.target {
            None => {
                matches!(self.grid.get(at.0, at.1), Some(CellEntry::Formula { raw, .. }) if is_subtotal(raw))
            }
            Some(key) => {
                let sheet = self.grid.left_outside.get(key);
                sheet.is_some_and(|s| s.subtotals.contains(&at))
            }
        }
    }

    /// Adds the numbers of a range that count to `numbers`; gives how many cells that count are not empty.
    fn visible(&mut self, rect: &Rect, skip: Skip, numbers: &mut Vec<f64>) -> Option<usize> {
        let rows = self.live_rows(rect);
        if rows.saturating_mul(rect.cols) > MAX_RANGE_CELLS {
            return self.unknown("range too large");
        }
        let mut filled = 0;
        for dr in 0..rows {
            let r = rect.r1 + dr;
            let Some((hidden, filtered)) = self.hides(rect, r) else {
                return self.unknown("a subtotal of a sheet that is not known well enough");
            };
            if (skip.filtered && filtered) || (skip.hidden && hidden) {
                continue;
            }
            for dc in 0..rect.cols {
                if skip.nested && self.holds_subtotal(rect, (r, rect.c1 + dc)) {
                    continue;
                }
                let issue = self.issue.clone();
                match self.cell_in(rect, dr, dc) {
                    Some(Val::Empty) => {}
                    Some(Val::Num(n)) => {
                        numbers.push(n);
                        filled += 1;
                    }
                    Some(Val::Text(_) | Val::Bool(_)) => filled += 1,
                    // An error for certain, which does not count.
                    None if skip.errors && self.error_value && !self.gap => {
                        self.error_value = false;
                        self.error_kind = None;
                        self.issue = issue;
                    }
                    None => return None,
                }
            }
        }
        Some(filled)
    }

    /// One of the functions 1 to 11.
    fn of_visible(&mut self, name: &str, f: i64, numbers: Vec<f64>, filled: usize) -> Option<Val> {
        let n = numbers.len() as f64;
        let sum: f64 = numbers.iter().sum::<f64>() + 0.0;
        let squares = |mean: f64| numbers.iter().map(|x| (x - mean).powi(2)).sum::<f64>();
        let value = match f {
            1 if numbers.is_empty() => {
                return self.excel_error_as("#DIV/0!", &format!("{name} average of no numbers"))
            }
            1 => sum / n,
            2 => n,
            3 => filled as f64,
            4 => numbers.iter().copied().reduce(f64::max).unwrap_or(0.0),
            5 => numbers.iter().copied().reduce(f64::min).unwrap_or(0.0),
            6 => numbers.iter().product(),
            9 => sum,
            7 | 10 if numbers.len() < 2 => {
                return self
                    .excel_error_as("#DIV/0!", &format!("{name} variance of under 2 numbers"))
            }
            8 | 11 if numbers.is_empty() => {
                return self.excel_error_as("#DIV/0!", &format!("{name} variance of no numbers"))
            }
            7 => (squares(sum / n) / (n - 1.0)).sqrt(),
            8 => (squares(sum / n) / n).sqrt(),
            10 => squares(sum / n) / (n - 1.0),
            _ => squares(sum / n) / n,
        };
        Some(Val::Num(value))
    }
}

#[cfg(test)]
mod tests {
    use crate::evaluator::{SheetGrid, Val};

    /// A1:A6 = 2, 4, "x", TRUE, empty, 6 (row 2 hidden), A7 = SUBTOTAL(9,A1:A6); the
    /// value of `formula` in C1.
    fn eval(formula: &str) -> Result<f64, String> {
        let mut g = SheetGrid::named("S");
        g.set_number(1, 1, 2.0);
        g.set_number(2, 1, 4.0);
        g.set_text(3, 1, "x".into());
        g.set_bool(4, 1, true);
        g.set_number(6, 1, 6.0);
        g.set_formula(7, 1, "=SUBTOTAL(9,A1:A6)".into(), None);
        g.hidden_rows.insert(2);
        g.set_formula(1, 3, format!("={formula}"), None);
        g.evaluate_all();
        match g.formula_value(1, 3) {
            Some(Val::Num(n)) => Ok(n),
            v => Err(g
                .formula_error(1, 3)
                .map(String::from)
                .unwrap_or(format!("{v:?}"))),
        }
    }

    #[test]
    fn every_function_number() {
        // Numbers 2, 4, 6 (texts and logicals of a range are not numbers).
        let all = [
            (1, 4.0),                   // AVERAGE 12/3
            (2, 3.0),                   // COUNT
            (3, 5.0),                   // COUNTA: 2, 4, x, TRUE, 6
            (4, 6.0),                   // MAX
            (5, 2.0),                   // MIN
            (6, 48.0),                  // PRODUCT
            (7, 2.0),                   // STDEV: sqrt(8/2)
            (8, (8.0f64 / 3.0).sqrt()), // STDEVP
            (9, 12.0),                  // SUM
            (10, 4.0),                  // VAR 8/2
            (11, 8.0 / 3.0),            // VARP
        ];
        for (code, want) in all {
            let got = eval(&format!("SUBTOTAL({code},A1:A6)")).unwrap();
            assert!((got - want).abs() < 1e-9, "{code}: {got} != {want}");
        }
        // 101–111 skip hidden row 2 (the 4): numbers 2, 6.
        assert_eq!(eval("SUBTOTAL(109,A1:A6)"), Ok(8.0));
        assert_eq!(eval("SUBTOTAL(101,A1:A6)"), Ok(4.0));
        assert_eq!(eval("SUBTOTAL(103,A1:A6)"), Ok(4.0));
        assert_eq!(eval("SUBTOTAL(102,A1:A6)"), Ok(2.0));
    }

    #[test]
    fn filtered_rows_are_skipped_by_every_function_number() {
        // A1:A4 = 1, 2, 4, 8; rows 2 and 3 hidden, row 2 inside a filter's data rows (2..=2).
        let mut g = SheetGrid::named("S");
        for (r, n) in [(1, 1.0), (2, 2.0), (3, 4.0), (4, 8.0)] {
            g.set_number(r, 1, n);
        }
        g.hidden_rows.extend([2, 3]);
        g.filter_rows(2, 2);
        g.set_formula(1, 3, "=SUBTOTAL(9,A1:A4)".into(), None);
        g.set_formula(2, 3, "=SUBTOTAL(109,A1:A4)".into(), None);
        g.evaluate_all();
        // 9: 15 - 2 (filtered) = 13; 109: 13 - 4 (hidden by hand) = 9.
        assert_eq!(g.formula_value(1, 3), Some(Val::Num(13.0)));
        assert_eq!(g.formula_value(2, 3), Some(Val::Num(9.0)));
    }

    #[test]
    fn nested_subtotals_are_not_counted_twice() {
        // A7 holds SUBTOTAL(9,A1:A6) = 12; over A1:A7 the sum stays 12.
        assert_eq!(eval("SUBTOTAL(9,A1:A7)"), Ok(12.0));
        assert_eq!(eval("SUM(A1:A7)"), Ok(24.0));
        // Several ranges.
        assert_eq!(eval("SUBTOTAL(9,A1:A2,A6)"), Ok(12.0));
    }

    #[test]
    fn errors_as_excel_gives_them() {
        assert_eq!(eval("SUBTOTAL(12,A1:A6)"), Err("#VALUE!".into()));
        assert_eq!(eval("SUBTOTAL(9,5)"), Err("#VALUE!".into()));
        assert_eq!(eval("SUBTOTAL(1,A5)"), Err("#DIV/0!".into()));
    }
}

#[cfg(test)]
#[path = "evaluator_aggregate_tests.rs"]
mod aggregate_tests;
