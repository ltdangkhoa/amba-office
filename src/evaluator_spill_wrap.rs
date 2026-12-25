//! Arrays through the functions that wrap them: `IFERROR(FILTER(…),"none")`,
//! `IFNA(XLOOKUP(…),"")` and `IF(A1:A3>1,"y","n")` keep the array and spill, element by
//! element, as in Excel 365; aggregates over array arithmetic (`SUM(A1:A3*2)`,
//! `MAX(IF(A1:A3>1,A1:A3))`) read the array the expression makes.

use super::super::{Token, Val};
use super::spill::{base_name, is_dynamic, Arr, Cell};
use super::Parser;

/// Aggregates that read an array expression argument as a list of numbers.
const ARRAY_AGGREGATES: &[&str] = &[
    "SUM", "AVERAGE", "AVG", "COUNT", "MIN", "MAX", "PRODUCT", "AND", "OR", "XOR", "MEDIAN",
    "STDEV", "STDEV.S", "STDEV.P", "VAR", "VAR.S", "VAR.P", "SUMSQ",
];

/// Whether `IF` takes a value as true: a number other than 0, or the text TRUE.
fn truth(v: &Val) -> Result<bool, &'static str> {
    match v {
        Val::Num(n) => Ok(*n != 0.0),
        Val::Bool(b) => Ok(*b),
        Val::Empty => Ok(false),
        Val::Text(t) if t.eq_ignore_ascii_case("TRUE") => Ok(true),
        Val::Text(t) if t.eq_ignore_ascii_case("FALSE") => Ok(false),
        Val::Text(_) => Err("#VALUE!"),
    }
}

impl Parser<'_> {
    /// `IF(test, yes, no)` over arrays. A single test picks a whole branch; an array test
    /// picks per element (`no` left out is FALSE, an empty `yes` or `no` is 0).
    pub(super) fn a_if(&mut self, args: Vec<Option<Arr>>) -> Option<Arr> {
        if !(2..=3).contains(&args.len()) {
            self.note("IF takes two or three arguments");
            return None;
        }
        let zero = || Arr::scalar(Val::Num(0.0));
        // `IF(test, yes)` answers FALSE; `IF(test, yes, )` answers 0.
        let no_default = if args.len() == 2 {
            Arr::logical(false)
        } else {
            zero()
        };
        let mut args = args.into_iter();
        let Some(Some(test)) = args.next() else {
            self.note("IF: the test is missing");
            return None;
        };
        let yes = args.next().flatten().unwrap_or_else(zero);
        let no = args.next().flatten().unwrap_or(no_default);
        if test.rows * test.cols == 1 {
            return match test.cell(0, 0).and_then(|v| truth(&v)) {
                Ok(true) => Some(yes),
                Ok(false) => Some(no),
                Err(e) => Some(Arr::error(e)),
            };
        }
        let pick = |c: &Cell| c.as_ref().map_err(|e| *e).and_then(truth);
        // An array has no empty places: an empty cell is 0 there, for `MIN` and `AVERAGE` too.
        let filled = |c: &Cell| match c {
            Ok(Val::Empty) => Ok(Val::Num(0.0)),
            c => c.clone(),
        };
        self.zip_cells(&[&test, &yes, &no], |_, c| {
            Some(match pick(&c[0]) {
                Ok(true) => filled(&c[1]),
                Ok(false) => filled(&c[2]),
                Err(e) => Err(e),
            })
        })
    }

    /// `IFERROR(value, fallback)` and `IFNA` (`only_na`) over arrays: each error element of
    /// the value (only `#N/A` for `IFNA`) is replaced by the fallback; a value that is one
    /// error (a `FILTER` with no match) gives the whole fallback.
    pub(super) fn a_iferror(&mut self, only_na: bool, args: Vec<Option<Arr>>) -> Option<Arr> {
        if args.len() != 2 {
            self.note("IFERROR takes two arguments");
            return None;
        }
        let mut args = args.into_iter();
        let (value, fallback) = (args.next().flatten(), args.next().flatten());
        let Some(value) = value else {
            self.note("IFERROR: the value is missing");
            return None;
        };
        let fallback = fallback.unwrap_or_else(|| Arr::scalar(Val::Num(0.0)));
        let caught = |c: &Cell| matches!(c, Err(e) if !only_na || *e == "#N/A");
        let doubtful = |c: &Cell| caught(c) && matches!(c, Err(e) if self.gap_elements.contains(e));
        let any = (0..value.rows).any(|i| (0..value.cols).any(|j| doubtful(&value.cell(i, j))));
        if any {
            return self.unknown("IFERROR: an element may have a value in a spreadsheet");
        }
        if value.rows * value.cols == 1 {
            return Some(if caught(&value.cell(0, 0)) {
                fallback
            } else {
                value
            });
        }
        self.zip_cells(&[&value, &fallback], |_, c| {
            Some(if caught(&c[0]) {
                c[1].clone()
            } else {
                c[0].clone()
            })
        })
    }

    /// Whether the argument starting here is an array expression an aggregate reads through
    /// the array parser (`A1:A3*2`, `IF(A1:A3>1,A1:A3)`); a plain range or `A1#` is not.
    fn arg_is_array_expr(&self) -> bool {
        let rest = &self.tokens[self.pos.min(self.tokens.len())..];
        let mut depth = 0usize;
        let mut end = rest.len();
        for (i, t) in rest.iter().enumerate() {
            match t {
                Token::LParen => depth += 1,
                Token::RParen if depth == 0 => {
                    end = i;
                    break;
                }
                Token::RParen => depth -= 1,
                Token::Comma if depth == 0 => {
                    end = i;
                    break;
                }
                _ => {}
            }
        }
        let arg = &rest[..end];
        let bare = matches!(
            arg,
            [Token::Ident(_), Token::Colon, Token::Ident(_)] | [Token::Ident(_), Token::Hash]
        );
        !bare && is_dynamic(arg)
    }

    /// For an aggregate (`SUM`, `COUNT`, …) whose next argument is an array expression or
    /// holds an array function: the numbers of that array (errors travel, except for
    /// `COUNT`, which skips them; logicals count only for `AND` and `OR`). `None` when the
    /// argument is not one.
    pub(crate) fn aggregate_array_arg(&mut self, name: &str) -> Option<Option<Vec<f64>>> {
        let name = base_name(name);
        let wanted = self.arg_has_array_fn()
            || (ARRAY_AGGREGATES.contains(&name) && self.arg_is_array_expr());
        if !wanted {
            return None;
        }
        let logicals = matches!(name, "AND" | "OR" | "XOR");
        Some(
            self.a_cmp()
                .and_then(|arr| self.arr_numbers(&arr, name == "COUNT", logicals)),
        )
    }

    /// For a function that takes ranges (`INDEX`, `MATCH`, `XLOOKUP`): whether the argument
    /// starting here is an array the array parser must make (`(A1:A3=x)*(B1:B3=y)`).
    pub(crate) fn arg_is_array(&self) -> bool {
        self.arg_has_array_fn() || self.arg_is_array_expr()
    }
}

#[cfg(test)]
#[path = "evaluator_spill_wrap_tests.rs"]
mod tests;
