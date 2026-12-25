//! `LOOKUP` in a list, and the place of a cell: `ROW` and `COLUMN`.
//!
//! `LOOKUP` halves its way through the list. What it finds in one that is not in order depends on how
//! that is done, so there is a value only where every way comes to the same place: behind the last cell
//! that is not above the value looked for there is none that is not above it either. The form with a
//! block of several rows and columns has no value.

use std::cmp::Ordering;

use super::super::decimal::same_number;
use super::super::parser::may_be_gap;
use super::super::text_fns::{forms_differ, is_mark};
use super::super::{compare, Token, Val};
use super::lookup::same_kind;
use super::spill::{base_name, Arr, Cell};
use super::{Arg, Parser, Rect, MAX_RANGE_CELLS};

/// Rows or columns that `ROW` and `COLUMN` number in one array.
const MAX_LINES: usize = 100_000;

/// The order of two values of a kind; `None` where spreadsheets sort by rules that are not known here:
/// letters beyond ASCII, signs, two numbers that are nearly the same.
fn certain_order(a: &Val, b: &Val) -> Option<Ordering> {
    match (a, b) {
        (Val::Num(x), Val::Num(y)) => {
            let near = x != y && same_number(*x, *y);
            (!near).then(|| x.total_cmp(y))
        }
        (Val::Text(x), Val::Text(y)) => {
            // Some signs count only where all the letters are the same.
            if forms_differ(x, y) || [x, y].iter().any(|t| t.contains(['-', '\''])) {
                return None;
            }
            let (x, y) = (x.to_lowercase(), y.to_lowercase());
            let mut pairs = (x.chars(), y.chars());
            loop {
                let (p, q) = (pairs.0.next(), pairs.1.next());
                if p == q {
                    if p.is_none() {
                        return Some(Ordering::Equal);
                    }
                    continue;
                }
                let plain =
                    |c: Option<char>| c.is_none_or(|c| c.is_ascii_alphanumeric() || c == ' ');
                let marked = |rest: &str| rest.starts_with(is_mark);
                let after = marked(pairs.0.as_str()) || marked(pairs.1.as_str());
                return (plain(p) && plain(q) && !after).then(|| p.cmp(&q));
            }
        }
        _ => Some(compare(a, b)),
    }
}

/// The cells of a block that is one row or one column: how many, and whether it is a column.
fn line(rect: &Rect) -> Option<(usize, bool)> {
    match (rect.rows, rect.cols) {
        (n, 1) => Some((n, true)),
        (1, n) => Some((n, false)),
        _ => None,
    }
}

fn at_line(column: bool, i: usize) -> (usize, usize) {
    if column {
        (i, 0)
    } else {
        (0, i)
    }
}

impl Parser<'_> {
    /// A cell of the list: `Some(None)` for an error that it surely has, which is passed over.
    fn listed(&mut self, rect: &Rect, r: usize, c: usize) -> Option<Option<Val>> {
        if !Self::is_scratch(rect) {
            return Some(self.cell_or_error(rect, r, c)?.ok());
        }
        let key = rect.target.as_ref()?;
        let at = (rect.r1 + r, rect.c1 + c);
        match self.grid.external.get(key)?.errors.get(&at).copied() {
            Some(e) if may_be_gap(e) => self.element_error(e, "an element that is an error"),
            Some(_) => Some(None),
            None => self.cell_in(rect, r, c).map(Some),
        }
    }

    /// `LOOKUP(value, list, [results])` with its arguments already read.
    pub(super) fn lookup_in_line(&mut self, args: &[Arg]) -> Option<Val> {
        let (want, list, results) = match args {
            [want, Arg::Range(list)] => (want, list, list),
            [want, Arg::Range(list), Arg::Range(results)] => (want, list, results),
            _ => return self.unknown("LOOKUP: arguments not understood"),
        };
        let (Some((n, column)), Some((m, along))) = (line(list), line(results)) else {
            return self.unknown("LOOKUP in a block of several rows and columns");
        };
        if n != m {
            return self.unknown("LOOKUP: a list and results of different sizes");
        }
        let want = match want {
            Arg::Omitted => Val::Empty,
            a => self.arg_value(a)?,
        };
        if matches!(want, Val::Empty) {
            return self.unknown("LOOKUP of an empty value");
        }
        let live = if column { self.live_rows(list) } else { n };
        if live > MAX_RANGE_CELLS {
            return self.unknown("range too large");
        }
        // The last cell that is not above the value, and whether one above it came first.
        let (mut found, mut above) = (None, false);
        // A cell that is passed over, and a value of the list behind it.
        let (mut hole, mut mixed) = (false, false);
        for i in 0..live {
            let (r, c) = at_line(column, i);
            let v = self.listed(list, r, c)?.filter(|v| same_kind(v, &want));
            let Some(v) = v else {
                hole = true;
                continue;
            };
            mixed |= hole;
            match certain_order(&v, &want) {
                None => return self.unknown("LOOKUP: the order of two values is not certain"),
                Some(Ordering::Greater) => above = true,
                Some(_) if above => return self.unknown("LOOKUP in a list that is not in order"),
                Some(_) => found = Some(i),
            }
        }
        // A value above all there is comes to the last one, whatever is between; any other way is
        // certain only through a list without holes.
        if above && mixed {
            return self.unknown("LOOKUP in a list with other cells between its values");
        }
        let Some(i) = found else {
            return self.excel_error_as("#N/A", "LOOKUP: no match");
        };
        let (r, c) = at_line(along, i);
        self.cell_in(results, r, c)
    }

    /// The reference in the parentheses of `ROW` or `COLUMN`, through its `)`; `Some(None)` when there
    /// is none.
    fn reference(&mut self, name: &str) -> Option<Option<Rect>> {
        let rest = &self.tokens[self.pos.min(self.tokens.len())..];
        let (len, rect) = match rest {
            [Token::RParen, ..] => (1, None),
            [Token::Ident(a), Token::RParen, ..] => (2, Some(self.rect(a, a))),
            [Token::Ident(a), Token::Colon, Token::Ident(b), Token::RParen, ..] => {
                (4, Some(self.rect(a, b)))
            }
            _ => return self.unknown(&format!("{name} needs a cell")),
        };
        self.pos += len;
        match rect {
            Some(None) => self.unknown(&format!("{name}: a cell that is not known")),
            Some(some) => Some(some),
            None => Some(None),
        }
    }

    /// `ROW` or `COLUMN` after its `(`, through its `)`, as one number.
    pub(super) fn place(&mut self, name: &str) -> Option<Val> {
        let (row, col) = match self.reference(name)? {
            Some(r) if r.rows == 1 && r.cols == 1 => (r.r1, r.c1),
            Some(_) => return self.unknown(&format!("{name} of a range")),
            None => match self.at {
                Some(at) => at,
                None => return self.unknown(&format!("{name} of a formula without a cell")),
            },
        };
        let n = if name == "ROW" { row } else { col };
        Some(Val::Num(n as f64))
    }

    /// `ROW` or `COLUMN` where arrays are calculated: a range has the numbers of its rows, one below the
    /// other, or of its columns, side by side.
    pub(super) fn places(&mut self, name: &str) -> Option<Arr> {
        let name = base_name(name);
        let start = self.pos;
        let (from, n) = match self.reference(name)? {
            Some(r) if name == "ROW" && r.rows > 1 => (r.r1, r.rows),
            Some(r) if name == "COLUMN" && r.cols > 1 => (r.c1, r.cols),
            Some(r) => {
                let n = if name == "ROW" { r.r1 } else { r.c1 };
                return Some(Arr::scalar(Val::Num(n as f64)));
            }
            None => {
                self.pos = start;
                return self.place(name).map(Arr::scalar);
            }
        };
        if n > MAX_LINES {
            return self.unknown(&format!("{name} of whole columns"));
        }
        let cells: Vec<Cell> = (from..from + n).map(|k| Ok(Val::Num(k as f64))).collect();
        Some(match name {
            "ROW" => Arr::from_cells(n, 1, cells),
            _ => Arr::from_cells(1, n, cells),
        })
    }
}

#[cfg(test)]
#[path = "evaluator_place_tests.rs"]
mod tests;
