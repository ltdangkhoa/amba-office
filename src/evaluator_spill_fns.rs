//! The array functions of dynamic arrays (F-spill): `SEQUENCE`, `FILTER`, `SORT`, `SORTBY`,
//! `UNIQUE` and `TRANSPOSE`, over the arrays of [`super::spill`].

use std::cmp::Ordering;
use std::collections::HashSet;

use super::super::{compare, Parser, Val};
use super::spill::{Arr, MAX_ARRAY_CELLS};

/// The key under which `UNIQUE` sees two elements as the same (texts without regard to
/// case; a logical is not its number, an error is its kind).
fn key(a: &Arr, i: usize, j: usize) -> String {
    match a.cell(i, j) {
        Err(e) => format!("x{e}"),
        Ok(Val::Bool(b)) => format!("b{b}"),
        Ok(Val::Num(n)) => format!("n{n}"),
        Ok(Val::Text(t)) => format!("t{}", t.to_lowercase()),
        Ok(Val::Empty) => "e".to_string(),
    }
}

/// Excel's sort order of one element: numbers, texts, logicals, then errors; errors stay
/// last in a descending sort too.
fn sort_cmp(a: &Arr, x: (usize, usize), b: &Arr, y: (usize, usize), desc: bool) -> Ordering {
    match (a.err(x.0, x.1), b.err(y.0, y.1)) {
        (Some(_), Some(_)) => Ordering::Equal,
        (Some(_), None) => Ordering::Greater,
        (None, Some(_)) => Ordering::Less,
        // `compare` puts logicals after texts; an empty place sorts as 0.
        _ => {
            const ZERO: Val = Val::Num(0.0);
            fn at(a: &Arr, (i, j): (usize, usize)) -> &Val {
                match a.get(i, j) {
                    Val::Empty => &ZERO,
                    v => v,
                }
            }
            order(compare(at(a, x), at(b, y)), desc)
        }
    }
}

/// The lines `idx` of `a`: rows, or columns when `by_col`.
fn take_lines(a: &Arr, idx: &[usize], by_col: bool) -> Arr {
    if by_col {
        a.transpose().take_rows(idx).transpose()
    } else {
        a.take_rows(idx)
    }
}

impl Parser<'_> {
    /// The first value of an argument as a number, `default` when it is left out.
    fn a_number(&mut self, args: &[Option<Arr>], at: usize, default: f64) -> Option<f64> {
        match args.get(at) {
            Some(Some(a)) => {
                let v = a.get(0, 0).clone();
                self.num(v)
            }
            _ => Some(default),
        }
    }

    fn a_flag(&mut self, args: &[Option<Arr>], at: usize) -> Option<bool> {
        Some(self.a_number(args, at, 0.0)? != 0.0)
    }

    fn a_required<'x>(&mut self, args: &'x [Option<Arr>], at: usize) -> Option<&'x Arr> {
        match args.get(at) {
            Some(Some(a)) => Some(a),
            _ => {
                self.note("an argument is missing");
                None
            }
        }
    }

    pub(super) fn array_function(&mut self, name: &str, args: Vec<Option<Arr>>) -> Option<Arr> {
        // An error in the array an array function reorders stays in its element, as in
        // Excel; an error in a setting (`FILTER`'s include, a sort index or order, every
        // `SEQUENCE` argument) is the result. `SORTBY` sorts error keys last.
        let whole = |k: usize| match name {
            "SEQUENCE" => true,
            "FILTER" => k == 1,
            "SORTBY" => k > 0 && k.is_multiple_of(2),
            "SORT" | "UNIQUE" => k > 0,
            _ => false,
        };
        let bad = args
            .iter()
            .enumerate()
            .filter(|(k, _)| whole(*k))
            .find_map(|(_, a)| a.as_ref().and_then(Arr::first_err));
        if let Some(e) = bad {
            return self.excel_error_as(e, &format!("{name}: an argument holds an error"));
        }
        match name {
            "SEQUENCE" => self.sequence(&args),
            "FILTER" => self.filter(&args),
            "SORT" => self.sort(&args),
            "SORTBY" => self.sortby(&args),
            "UNIQUE" => self.unique(&args),
            _ => Some(self.a_required(&args, 0)?.transpose()),
        }
    }

    fn sequence(&mut self, args: &[Option<Arr>]) -> Option<Arr> {
        let rows = self.a_number(args, 0, 1.0)?.trunc();
        let cols = self.a_number(args, 1, 1.0)?.trunc();
        let (start, step) = (self.a_number(args, 2, 1.0)?, self.a_number(args, 3, 1.0)?);
        if rows < 1.0 || cols < 1.0 {
            return self.excel_error_as("#CALC!", "SEQUENCE: rows and columns must be at least 1");
        }
        if rows * cols > MAX_ARRAY_CELLS as f64 {
            return self.excel_error_as("#NUM!", "SEQUENCE: too many cells");
        }
        let (rows, cols) = (rows as usize, cols as usize);
        let vals = (0..rows * cols)
            .map(|k| Val::Num(start + step * k as f64))
            .collect();
        Some(Arr::new(rows, cols, vals))
    }

    fn filter(&mut self, args: &[Option<Arr>]) -> Option<Arr> {
        let a = self.a_required(args, 0)?.clone();
        let inc = self.a_required(args, 1)?.clone();
        let by_rows = inc.cols == 1 && inc.rows == a.rows;
        let by_cols = inc.rows == 1 && inc.cols == a.cols;
        if !by_rows && !by_cols {
            return self.excel_error("FILTER: include does not fit the array");
        }
        let mut keep = Vec::new();
        for (k, v) in (0..inc.rows * inc.cols).map(|k| (k, inc.get(k / inc.cols, k % inc.cols))) {
            match v {
                Val::Num(n) if *n != 0.0 => keep.push(k),
                Val::Bool(true) => keep.push(k),
                Val::Num(_) | Val::Bool(false) | Val::Empty => {}
                Val::Text(_) => return self.excel_error("FILTER: include holds a text"),
            }
        }
        if keep.is_empty() {
            return match args.get(2) {
                Some(Some(e)) => Some(e.clone()),
                _ => self.excel_error_as("#CALC!", "FILTER: nothing matches"),
            };
        }
        Some(take_lines(&a, &keep, !by_rows))
    }

    fn sort(&mut self, args: &[Option<Arr>]) -> Option<Arr> {
        let a = self.a_required(args, 0)?.clone();
        let index = self.a_number(args, 1, 1.0)?.trunc();
        let desc = self.a_number(args, 2, 1.0)? < 0.0;
        let by_col = self.a_flag(args, 3)?;
        let src = if by_col { a.transpose() } else { a };
        if index < 1.0 || index as usize > src.cols {
            return self.excel_error("SORT: sort_index outside the array");
        }
        let at = index as usize - 1;
        let mut idx: Vec<usize> = (0..src.rows).collect();
        idx.sort_by(|&x, &y| sort_cmp(&src, (x, at), &src, (y, at), desc));
        let sorted = src.take_rows(&idx);
        Some(if by_col { sorted.transpose() } else { sorted })
    }

    fn sortby(&mut self, args: &[Option<Arr>]) -> Option<Arr> {
        let a = self.a_required(args, 0)?.clone();
        if args.len() < 2 {
            self.note("SORTBY: a sort array is missing");
            return None;
        }
        // (keys as one column, descending) pairs.
        let mut keys: Vec<(Arr, bool)> = Vec::new();
        let mut by_col = None;
        let mut k = 1;
        while k < args.len() {
            let by = self.a_required(args, k)?.clone();
            let desc = self.a_number(args, k + 1, 1.0)? < 0.0;
            let cols = by.rows == 1 && by.cols == a.cols && a.cols > 1;
            let rows = by.cols == 1 && by.rows == a.rows;
            if !rows && !cols {
                return self.excel_error("SORTBY: a sort array does not fit the array");
            }
            if by_col.is_some_and(|c| c != !rows) {
                return self.excel_error("SORTBY: sort arrays of different directions");
            }
            by_col = Some(!rows);
            keys.push((if rows { by } else { by.transpose() }, desc));
            k += 2;
        }
        let by_col = by_col.unwrap_or(false);
        let src = if by_col { a.transpose() } else { a };
        let mut idx: Vec<usize> = (0..src.rows).collect();
        idx.sort_by(|&x, &y| {
            keys.iter()
                .map(|(v, desc)| sort_cmp(v, (x, 0), v, (y, 0), *desc))
                .find(|o| o.is_ne())
                .unwrap_or(Ordering::Equal)
        });
        let sorted = src.take_rows(&idx);
        Some(if by_col { sorted.transpose() } else { sorted })
    }

    fn unique(&mut self, args: &[Option<Arr>]) -> Option<Arr> {
        let a = self.a_required(args, 0)?.clone();
        let by_col = self.a_flag(args, 1)?;
        let once = self.a_flag(args, 2)?;
        let src = if by_col { a.transpose() } else { a };
        let keys: Vec<String> = (0..src.rows)
            .map(|i| {
                (0..src.cols)
                    .map(|j| key(&src, i, j))
                    .collect::<Vec<_>>()
                    .join("\u{1}")
            })
            .collect();
        let mut seen = HashSet::new();
        let mut count = std::collections::HashMap::new();
        for k in &keys {
            *count.entry(k.as_str()).or_insert(0usize) += 1;
        }
        let idx: Vec<usize> = (0..src.rows)
            .filter(|&i| seen.insert(keys[i].as_str()) && (!once || count[keys[i].as_str()] == 1))
            .collect();
        if idx.is_empty() {
            return self.excel_error_as("#CALC!", "UNIQUE: nothing is left");
        }
        let lines = src.take_rows(&idx);
        Some(if by_col { lines.transpose() } else { lines })
    }
}

fn order(o: Ordering, desc: bool) -> Ordering {
    if desc {
        o.reverse()
    } else {
        o
    }
}
