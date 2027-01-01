//! One-value functions over arrays: `=ROUND(A1:A3,0)`, `=LEN(A1:A5)`,
//! `=YEAR(A2:A9)` apply to each element, as in Excel 365. At the top of a formula the result
//! spills; inside an aggregate (`SUM(ROUND(A1:A3,0))`) it is read element by element. Which
//! functions lift is decided by [`ELEMENTWISE`], shared with `SUMPRODUCT`
//! (`evaluator_arrays.rs`).

use super::super::functions::empty_counts;
use super::super::{FnArg, Token, Val};
use super::spill::{Arr, Cell};
use super::Parser;

/// One-value functions applied element by element when an argument is an array: every
/// argument lifts (`ROUND(A1:A3,{0,1})` pairs them as arithmetic does).
pub(crate) const ELEMENTWISE: &[&str] = &[
    "ROUND",
    "ROUNDUP",
    "ROUNDDOWN",
    "ABS",
    "INT",
    "MOD",
    "SQRT",
    "POWER",
    "LEN",
    "LEFT",
    "RIGHT",
    "MID",
    "UPPER",
    "LOWER",
    "TRIM",
    "TEXT",
    "VALUE",
    "NOT",
    "YEAR",
    "MONTH",
    "DAY",
    "WEEKDAY",
    "N",
    "EXACT",
    "SUBSTITUTE",
    "REPLACE",
    "SEARCH",
    "FIND",
    "PROPER",
    "REPT",
    "CLEAN",
    "CHAR",
    "CODE",
    "UNICHAR",
    "UNICODE",
    "CEILING",
    "CEILING.MATH",
    "FLOOR",
    "FLOOR.MATH",
    "TRUNC",
    "SIGN",
    "EXP",
    "LN",
    "LOG",
    "LOG10",
    "EVEN",
    "ODD",
    "PMT",
    "PV",
    "FV",
    "NPER",
    "SLN",
    "IPMT",
    "PPMT",
    "TIME",
    "HOUR",
    "MINUTE",
    "SECOND",
    "DAYS360",
    "SIN",
    "COS",
    "TAN",
    "ASIN",
    "ACOS",
    "ATAN",
    "ATAN2",
    "SINH",
    "COSH",
    "TANH",
    "DEGREES",
    "RADIANS",
    "FACT",
    "COMBIN",
    "PERMUT",
    "BASE",
    "DECIMAL",
    "ROMAN",
    "ARABIC",
    "SYD",
    "DB",
    "DDB",
    "RATE",
    "RRI",
    "PDURATION",
    "FIXED",
    "NUMBERVALUE",
    "ADDRESS",
    "DATEVALUE",
    "TIMEVALUE",
    "TEXTBEFORE",
    "TEXTAFTER",
];

/// Those of [`ELEMENTWISE`] that take an argument left empty for an empty one, and an error that may be
/// a value in a spreadsheet for that error.
const LENIENT: &[&str] = &[
    "ROUND",
    "ROUNDUP",
    "ROUNDDOWN",
    "ABS",
    "INT",
    "MOD",
    "SQRT",
    "POWER",
    "LEN",
    "LEFT",
    "RIGHT",
    "MID",
    "UPPER",
    "LOWER",
    "TRIM",
    "TEXT",
    "VALUE",
    "NOT",
    "YEAR",
    "MONTH",
    "DAY",
    "WEEKDAY",
    "N",
    "EXACT",
];

/// The `IS*` tests: they lift too, but an error element is a value to them
/// (`ISERROR(#N/A)` is TRUE, `ISNUMBER(#N/A)` FALSE), not a result that travels.
pub(crate) const IS_FNS: &[&str] = &[
    "ISBLANK",
    "ISNUMBER",
    "ISTEXT",
    "ISLOGICAL",
    "ISNONTEXT",
    "ISERROR",
    "ISERR",
    "ISNA",
];

/// Whether a one-value function applies to each element of an array argument.
pub(crate) fn lifts(name: &str) -> bool {
    ELEMENTWISE.contains(&name) || IS_FNS.contains(&name)
}

/// What an `IS*` test says about an Excel error of kind `kind`.
pub(crate) fn is_of_error(name: &str, kind: &str) -> bool {
    match name {
        "ISERROR" | "ISNONTEXT" => true,
        "ISERR" => kind != "#N/A",
        "ISNA" => kind == "#N/A",
        _ => false,
    }
}

/// What an `IS*` test says about a value.
pub(crate) fn is_of_value(name: &str, v: &Val) -> bool {
    match name {
        "ISBLANK" => matches!(v, Val::Empty),
        "ISNUMBER" => matches!(v, Val::Num(_)),
        "ISTEXT" => matches!(v, Val::Text(_)),
        "ISLOGICAL" => matches!(v, Val::Bool(_)),
        "ISNONTEXT" => !matches!(v, Val::Text(_)),
        _ => false,
    }
}

impl Parser<'_> {
    /// A lifted function over its array arguments: one call per element of their stretched
    /// shape; an error element or an error of the call stays in its place.
    pub(super) fn lift(&mut self, name: &str, args: Vec<Option<Arr>>) -> Option<Arr> {
        let strict = !LENIENT.contains(&name);
        let left_empty = |(i, a): (usize, &Option<Arr>)| a.is_none() && !empty_counts(name, i);
        if strict && args.iter().enumerate().any(left_empty) {
            return self.unknown(&format!("{name}: an argument is empty"));
        }
        let empty = Arr::scalar(Val::Empty);
        let arrs: Vec<&Arr> = args.iter().map(|a| a.as_ref().unwrap_or(&empty)).collect();
        self.zip_cells(&arrs, |p, cells: &[Cell]| {
            if let Some(e) = cells.iter().find_map(|c| c.as_ref().err()) {
                return Some(Err(*e));
            }
            let scalars = cells
                .iter()
                .map(|c| FnArg::Scalar(c.clone().unwrap_or(Val::Empty)))
                .collect();
            let mut gap = false;
            let cell = p.catch(|p| {
                let v = p.evaluate_function(name, scalars);
                gap = v.is_none() && p.error_value && p.gap;
                v
            });
            // An element that a spreadsheet may have a value for.
            cell.filter(|_| !(strict && gap))
        })
    }

    /// A scalar `IS*` test after its `(`: an Excel error in the argument is a value to the
    /// test (`ISNUMBER(1/0)` is FALSE, `ISERROR(1/0)` TRUE), not the formula's error.
    pub(super) fn is_function(&mut self, name: &str) -> Option<Val> {
        let start = self.pos;
        let issue = self.issue.take();
        let mut gap = false;
        let tested = self.catch(|p| {
            let v = p.parse_expression();
            gap = v.is_none() && p.error_value && p.gap;
            v
        });
        if gap {
            // Whether a spreadsheet has an error there is not known.
            return None;
        }
        let caught = matches!(tested, Some(Err(_)));
        // A caught error is not why the formula has no value.
        if caught {
            self.issue = issue;
            self.pos = start;
            self.skip_arg();
        } else if self.issue.is_none() {
            self.issue = issue;
        }
        if self.next_token() != Some(&Token::RParen) {
            self.note(format!("{name} takes one value"));
            return None;
        }
        match tested? {
            Ok(v) => Some(Val::Bool(is_of_value(name, &v))),
            Err(kind) => Some(Val::Bool(is_of_error(name, kind))),
        }
    }

    /// An `IS*` test over its one array argument: a logical per element, errors included.
    pub(super) fn lift_is(&mut self, name: &str, args: Vec<Option<Arr>>) -> Option<Arr> {
        let [Some(arr)] = args.as_slice() else {
            self.note(format!("{name} takes one value"));
            return None;
        };
        let mut cells = Vec::with_capacity(arr.rows * arr.cols);
        for i in 0..arr.rows {
            for j in 0..arr.cols {
                cells.push(Ok(Val::Bool(match arr.cell(i, j) {
                    Ok(v) => is_of_value(name, &v),
                    Err(kind) if self.gap_elements.contains(&kind) => {
                        return self.unknown("an element may have a value in a spreadsheet");
                    }
                    Err(kind) => is_of_error(name, kind),
                })));
            }
        }
        Some(Arr::from_cells(arr.rows, arr.cols, cells))
    }
}

#[cfg(test)]
#[path = "evaluator_spill_lift_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "evaluator_fn_tests.rs"]
mod fn_tests;
