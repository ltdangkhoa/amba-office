//! Array functions inside scalar functions (F-spill): `=SUM(SEQUENCE(3))`,
//! `=COUNTA(UNIQUE(A1:A10))`, `=INDEX(SORT(A1:A5),1)`, `=IFERROR(FILTER(…),"none")`,
//! `=ROWS(A1#)`. The argument is read by the array parser of [`super::spill`]; a function that
//! wants positions (`INDEX`, `COUNTA`, …) gets the array as a small scratch sheet.

use std::sync::Arc;

use super::super::parser::may_be_gap;
use super::super::{ExternalSheet, Token, Val};
use super::spill::{base_name, Arr, ARRAY_FNS};
use super::{Arg, Parser, Rect};

/// Prefix of the scratch sheets (no sheet name can start with it).
const SCRATCH: &str = "\u{0}ARR";

impl Parser<'_> {
    /// Whether the argument starting here holds a call of an array function.
    pub(crate) fn arg_has_array_fn(&self) -> bool {
        let mut depth = 0usize;
        for (i, t) in self.tokens.iter().enumerate().skip(self.pos) {
            match t {
                Token::LParen => depth += 1,
                Token::RParen if depth == 0 => return false,
                Token::RParen => depth -= 1,
                Token::Comma if depth == 0 => return false,
                Token::Ident(n)
                    if self.tokens.get(i + 1) == Some(&Token::LParen)
                        && ARRAY_FNS.contains(&base_name(n)) =>
                {
                    return true
                }
                _ => {}
            }
        }
        false
    }

    /// An array function met where one value is wanted (`IFERROR(FILTER(…),"none")`): its
    /// first value. `None` when `name` is no array function.
    pub(crate) fn array_call_value(&mut self, name: &str) -> Option<Option<Val>> {
        if !ARRAY_FNS.contains(&base_name(name)) {
            return None;
        }
        Some(self.a_call(name).and_then(|a| match a.cell(0, 0) {
            Ok(v) => Some(v),
            Err(e) => self.element_error(e, "the first element is an error"),
        }))
    }

    /// An array argument as a block of a scratch sheet.
    pub(super) fn array_arg_rect(&mut self) -> Option<Rect> {
        let arr = self.a_cmp()?;
        Some(self.scratch_rect(&arr))
    }

    fn scratch_rect(&mut self, arr: &Arr) -> Rect {
        let mut n = self.grid.external.len();
        let key = loop {
            let k = format!("{SCRATCH}{n}");
            if !self.grid.external.contains_key(&k) {
                break k;
            }
            n += 1;
        };
        let mut ext = ExternalSheet {
            max_row: arr.rows,
            max_col: arr.cols,
            ..ExternalSheet::default()
        };
        for i in 0..arr.rows {
            for j in 0..arr.cols {
                match arr.cell(i, j) {
                    Err(e) => {
                        ext.errors.insert((i + 1, j + 1), e);
                    }
                    Ok(Val::Num(v)) => {
                        ext.values.insert((i + 1, j + 1), v);
                    }
                    Ok(Val::Text(t)) => {
                        ext.texts.insert((i + 1, j + 1), t);
                    }
                    Ok(Val::Bool(b)) => {
                        ext.bools.insert((i + 1, j + 1), b);
                    }
                    Ok(Val::Empty) => {}
                }
            }
        }
        self.grid.external.insert(key.clone(), Arc::new(ext));
        self.scratch.push(key.clone());
        Rect {
            target: Some(key),
            r1: 1,
            c1: 1,
            rows: arr.rows,
            cols: arr.cols,
        }
    }

    /// Whether a block was made of an array, and is no range of the workbook.
    pub(super) fn is_scratch(rect: &Rect) -> bool {
        rect.target.as_ref().is_some_and(|t| t.starts_with(SCRATCH))
    }

    /// [`Self::cell_at`]; the error of an array's element is graded as [`Self::element_error`] does.
    pub(super) fn cell_in(&mut self, rect: &Rect, dr: usize, dc: usize) -> Option<Val> {
        let v = self.cell_at(rect, dr, dc).ok();
        if v.is_none() && self.error_value && Self::is_scratch(rect) {
            self.gap = self.error_kind.is_some_and(may_be_gap);
        }
        v
    }

    /// Drops the scratch sheets this formula made.
    pub(crate) fn drop_scratch(&mut self) {
        for k in std::mem::take(&mut self.scratch) {
            self.grid.external.remove(&k);
        }
    }

    /// `ROWS(range)` and `COLUMNS(range)`, after the `(`.
    pub(super) fn rows_cols(&mut self, name: &str) -> Option<Val> {
        let args = self.args_of("ROWS")?;
        let [arg] = args.as_slice() else {
            self.note(format!("{name} takes one argument"));
            return None;
        };
        let n = match arg {
            Arg::Range(r) if name == "ROWS" => r.rows,
            Arg::Range(r) => r.cols,
            Arg::Scalar(_) => 1,
            Arg::Omitted => return None,
        };
        Some(Val::Num(n as f64))
    }
}

#[cfg(test)]
#[path = "evaluator_nested_tests.rs"]
mod tests;
