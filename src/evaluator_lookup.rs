//! Lookup functions: `INDEX`, `MATCH`, `VLOOKUP` and `HLOOKUP` over ranges of
//! this sheet or another (`INDEX('04_GTGT'!$E$2:$E$13,MATCH($A2,'04_GTGT'!$A$2:$A$13,0))`).
//! A lookup that finds nothing is Excel's `#N/A`, which is sure for an exact match under the conditions
//! of [`super::super::miss`]; an index outside the range is `#REF!`.
//! A cell of the range that waits for a value leaves the formula without one; a cell whose
//! value is an Excel error never matches (Excel skips it) unless it is the cell returned.

use std::cmp::Ordering;

use super::super::index::Looked;
use super::super::miss::{is_whole, Passed, Sought};
use super::super::{compare, Parser, Val};
use super::{wildcard, Arg, Rect};

/// How a lookup matches (`MATCH` type, `VLOOKUP` range_lookup).
#[derive(Clone, Copy, PartialEq)]
enum Mode {
    /// The first equal value (wildcards in a text).
    Exact,
    /// The largest value not above the one looked for, in an ascending list.
    Ascending,
    /// The smallest value not below it, in a descending list (`MATCH` type -1).
    Descending,
}

pub(super) fn same_kind(a: &Val, b: &Val) -> bool {
    matches!(
        (a, b),
        (Val::Num(_), Val::Num(_)) | (Val::Text(_), Val::Text(_)) | (Val::Bool(_), Val::Bool(_))
    )
}

impl Parser<'_> {
    /// `INDEX`, `MATCH`, `VLOOKUP` or `HLOOKUP` with their arguments already read.
    pub(super) fn lookup(&mut self, name: &str, args: &[Arg]) -> Option<Val> {
        match name {
            "MATCH" => {
                let want = self.arg_value(args.first()?);
                let want = self.looked_for(want)?;
                let Some(Arg::Range(rect)) = args.get(1) else {
                    return self.gap_error("#N/A", "MATCH needs a range");
                };
                let (mode, whole) = match args.get(2) {
                    None => (Mode::Ascending, true),
                    Some(a) => self.match_mode(a)?,
                };
                if rect.rows > 1 && rect.cols > 1 {
                    return self
                        .excel_error_as("#N/A", "MATCH over a block of several rows and columns");
                }
                let along_rows = rect.cols == 1;
                match self.find(rect, along_rows, 0, &want, mode)? {
                    Ok(i) => Some(Val::Num((i + 1) as f64)),
                    Err(sure) => self.no_match(name, sure && whole && !Self::is_array(&args[0])),
                }
            }
            "INDEX" => {
                let Some(Arg::Range(rect)) = args.first() else {
                    return self.gap_error("#VALUE!", "INDEX needs a range");
                };
                let a = self.arg_num(args.get(1))?;
                let b = match args.get(2) {
                    Some(x) => Some(self.arg_num(Some(x))?),
                    None => None,
                };
                // One row or one column: a single index counts along it.
                let (r, c) = match b {
                    Some(b) => (a, b),
                    None if rect.rows == 1 => (1.0, a),
                    None => (a, 1.0),
                };
                if r < 1.0 || c < 1.0 {
                    self.note("INDEX of a whole row or column is not computable here");
                    return None;
                }
                let (r, c) = (r as usize - 1, c as usize - 1);
                if r >= rect.rows || c >= rect.cols {
                    return self.excel_error_as("#REF!", "INDEX outside the range");
                }
                self.cell_at(rect, r, c).ok()
            }
            _ => {
                // VLOOKUP / HLOOKUP(value, table, index, [approximate])
                let vertical = name == "VLOOKUP";
                let want = self.arg_value(args.first()?);
                let want = self.looked_for(want)?;
                let Some(Arg::Range(rect)) = args.get(1) else {
                    return self.gap_error("#VALUE!", &format!("{name} needs a range"));
                };
                let index = self.arg_known(args.get(2))?;
                let mut whole = is_whole(&index);
                let index = self.num(index)?.trunc();
                let mode = match args.get(3) {
                    None => Mode::Ascending,
                    Some(a) => {
                        let v = self.arg_value(a)?;
                        whole &= is_whole(&v);
                        if self.num(v)? == 0.0 {
                            Mode::Exact
                        } else {
                            Mode::Ascending
                        }
                    }
                };
                let width = if vertical { rect.cols } else { rect.rows };
                if index < 1.0 {
                    return self.excel_error(&format!("{name}: index below 1"));
                }
                let index = index as usize - 1;
                if index >= width {
                    return self
                        .excel_error_as("#REF!", &format!("{name}: index outside the table"));
                }
                let at = match self.find(rect, vertical, 0, &want, mode)? {
                    Ok(at) => at,
                    Err(sure) => {
                        return self.no_match(name, sure && whole && !Self::is_array(&args[0]))
                    }
                };
                let (r, c) = if vertical { (at, index) } else { (index, at) };
                self.cell_at(rect, r, c).ok()
            }
        }
    }

    /// One value of an argument: a scalar, or the cell of a one-cell range; an omitted
    /// argument is empty (0 or FALSE, as Excel reads `VLOOKUP(a,b,2,)`).
    pub(super) fn arg_value(&mut self, a: &Arg) -> Option<Val> {
        match a {
            Arg::Scalar(v) => Some(v.clone()),
            Arg::Omitted => Some(Val::Empty),
            Arg::Range(r) if r.rows == 1 && r.cols == 1 => self.cell_at(r, 0, 0).ok(),
            Arg::Range(_) => self.gap_error("#VALUE!", "a range where one value is needed"),
        }
    }

    /// Whether a value comes from an array: what it is taken from is gone.
    pub(super) fn is_array(a: &Arg) -> bool {
        matches!(a, Arg::Range(r) if Self::is_scratch(r))
    }

    /// [`Self::arg_value`] of an argument that has to be there.
    fn arg_known(&mut self, a: Option<&Arg>) -> Option<Val> {
        let Some(a) = a else {
            self.note("an argument is missing");
            return None;
        };
        self.arg_value(a)
    }

    fn arg_num(&mut self, a: Option<&Arg>) -> Option<f64> {
        let v = self.arg_known(a)?;
        Some(self.num(v)?.trunc())
    }

    /// The type of a `MATCH`, and whether it is a whole number for certain.
    fn match_mode(&mut self, a: &Arg) -> Option<(Mode, bool)> {
        let v = self.arg_value(a)?;
        let whole = is_whole(&v);
        let t = self.num(v)?;
        let mode = if t > 0.0 {
            Mode::Ascending
        } else if t < 0.0 {
            Mode::Descending
        } else {
            Mode::Exact
        };
        Some((mode, whole))
    }

    /// Position (0-based) of `want` along the first column (`along_rows`) or first row of a
    /// block, at offset `line` across; `Err` when nothing matches, and whether that is sure; `None`
    /// while a cell waits for a value.
    fn find(
        &mut self,
        rect: &Rect,
        along_rows: bool,
        line: usize,
        want: &Val,
        mode: Mode,
    ) -> Option<Result<usize, bool>> {
        let len = if along_rows {
            self.live_rows(rect)
        } else {
            rect.cols
        };
        let pattern = match (want, mode) {
            (Val::Text(t), Mode::Exact) if t.contains(['*', '?']) => Some(t.to_lowercase()),
            _ => None,
        };
        let sought = Some(mode).filter(|m| *m == Mode::Exact && !Self::is_scratch(rect));
        let mut passed = Passed::new(sought.and_then(|_| Sought::of(want, true)));
        let mut from = 0;
        if mode == Mode::Exact && along_rows && pattern.is_none() && self.may_index(rect) {
            let start = (rect.r1, rect.c1 + line);
            match self
                .grid
                .look_up(&rect.target, start, len, want, passed.sought())?
            {
                Looked::Done(Ok(row)) => return Some(Ok(row)),
                Looked::Done(Err(sure)) => return Some(Err(sure && !self.in_circle(&rect.target))),
                Looked::From(row, sure) => {
                    from = row;
                    passed.cells(sure);
                }
            }
        }
        let mut found = None;
        for i in from..len {
            let (dr, dc) = if along_rows { (i, line) } else { (line, i) };
            let v = self.lookup_cell(rect, dr, dc)?;
            passed.cell(&v);
            let Ok(v) = v else {
                continue;
            };
            if matches!(v, Val::Empty) {
                continue;
            }
            match mode {
                Mode::Exact => {
                    let hit = match (&pattern, &v) {
                        (Some(p), Val::Text(t)) => wildcard(p, &t.to_lowercase()),
                        (Some(_), _) => false,
                        _ => same_kind(&v, want) && compare(&v, want) == Ordering::Equal,
                    };
                    if hit {
                        return Some(Ok(i));
                    }
                }
                Mode::Ascending if same_kind(&v, want) => match compare(&v, want) {
                    Ordering::Greater => break,
                    _ => found = Some(i),
                },
                Mode::Descending if same_kind(&v, want) => match compare(&v, want) {
                    Ordering::Less => break,
                    _ => found = Some(i),
                },
                _ => {}
            }
        }
        Some(found.ok_or_else(|| passed.is_sure() && !self.in_circle(&rect.target)))
    }
}

impl Parser<'_> {
    /// A cell of a lookup range: `Err` when its value is an Excel error (it is skipped, and the
    /// error is not the formula's), and whether that is sure; `None` while it waits for a value.
    pub(super) fn lookup_cell(
        &mut self,
        rect: &Rect,
        dr: usize,
        dc: usize,
    ) -> Option<Result<Val, bool>> {
        let saved = (
            self.error_value,
            self.error_kind,
            self.sure,
            self.gap,
            self.issue.clone(),
        );
        if let Ok(v) = self.cell_at(rect, dr, dc) {
            return Some(Ok(v));
        }
        let at = (rect.r1 + dr, rect.c1 + dc);
        let (errors, sure) = match &rect.target {
            None => (&self.grid.errors, &self.grid.sure_errors),
            Some(k) => {
                let ext = self.grid.external.get(k)?;
                (&ext.errors, &ext.sure_errors)
            }
        };
        if !errors.contains_key(&at) {
            return None;
        }
        let sure = sure.contains(&at);
        (
            self.error_value,
            self.error_kind,
            self.sure,
            self.gap,
            self.issue,
        ) = saved;
        Some(Err(sure))
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::{evaluate_formula_result, SheetGrid, Val};

    fn months() -> SheetGrid {
        let mut g = SheetGrid::new();
        for (i, (m, v)) in [("01/2023", 10.0), ("02/2023", 20.0), ("03/2023", 30.0)]
            .iter()
            .enumerate()
        {
            g.set_text(i + 1, 1, m.to_string());
            g.set_number(i + 1, 2, *v);
        }
        g.set_text(5, 4, "02/2023".into());
        g
    }

    fn eval(f: &str, g: &mut SheetGrid) -> Result<Val, Option<&'static str>> {
        evaluate_formula_result(f, g)
    }

    #[test]
    fn match_index_and_vlookup() {
        let mut g = months();
        assert_eq!(eval("=MATCH(D5,A1:A3,0)", &mut g), Ok(Val::Num(2.0)));
        assert_eq!(eval("=MATCH(\"03*\",A1:A3,0)", &mut g), Ok(Val::Num(3.0)));
        assert_eq!(
            eval("=INDEX(B1:B3,MATCH(D5,A1:A3,0))", &mut g),
            Ok(Val::Num(20.0))
        );
        assert_eq!(eval("=INDEX(A1:B3,3,2)", &mut g), Ok(Val::Num(30.0)));
        assert_eq!(
            eval("=VLOOKUP(\"01/2023\",A1:B3,2,FALSE)", &mut g),
            Ok(Val::Num(10.0))
        );
        assert_eq!(
            eval("=MATCH(25,B1:B3)", &mut g),
            Ok(Val::Num(2.0)),
            "approximate"
        );
        assert_eq!(
            eval("=HLOOKUP(\"02/2023\",D5:D5,1,0)", &mut g),
            Ok(Val::Text("02/2023".into()))
        );
    }

    #[test]
    fn lookups_that_miss_are_excel_errors() {
        let mut g = months();
        assert_eq!(
            eval("=MATCH(\"12/2023\",A1:A3,0)", &mut g),
            Err(Some("#N/A"))
        );
        assert_eq!(eval("=INDEX(B1:B3,7)", &mut g), Err(Some("#REF!")));
        assert_eq!(
            eval("=IFERROR(INDEX(B1:B3,MATCH(\"x\",A1:A3,0)),-1)", &mut g),
            Ok(Val::Num(-1.0))
        );
        g.set_formula(6, 1, "=MATCH(\"x\",A1:A3,0)".into(), None);
        assert_eq!(
            eval("=A6+1", &mut g),
            Err(Some("#N/A")),
            "the error travels"
        );
    }
}
