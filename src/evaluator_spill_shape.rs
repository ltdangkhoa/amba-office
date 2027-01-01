//! The array functions that cut, join and fold arrays: `TAKE`, `DROP`, `CHOOSECOLS`, `CHOOSEROWS`,
//! `VSTACK`, `HSTACK`, `TOCOL`, `TOROW`, `WRAPROWS`, `WRAPCOLS`, `EXPAND` and `TEXTSPLIT`, over the arrays
//! of [`super::spill`].
//!
//! `TEXTSPLIT` has a value for one text and one delimiter each way.

use super::super::text_fns::forms_differ;
use super::super::{text_of, Parser, Val};
use super::spill::{Arr, Cell, MAX_ARRAY_CELLS};

/// The array functions of this file.
pub(super) const SHAPE_FNS: &[&str] = &[
    "TAKE",
    "DROP",
    "CHOOSECOLS",
    "CHOOSEROWS",
    "VSTACK",
    "HSTACK",
    "TOCOL",
    "TOROW",
    "WRAPROWS",
    "WRAPCOLS",
    "EXPAND",
    "TEXTSPLIT",
];

/// Whether an error in argument `k` is the result, and not one element of it.
fn is_setting(name: &str, k: usize) -> bool {
    match name {
        "VSTACK" | "HSTACK" => false,
        "WRAPROWS" | "WRAPCOLS" => k == 1,
        "EXPAND" => k == 1 || k == 2,
        "TEXTSPLIT" => k < 5,
        _ => k > 0,
    }
}

/// The lines of `len` that `TAKE` (or `DROP`) leaves for a count, from the end when it is below 0.
fn kept(len: usize, count: Option<f64>, drop: bool) -> std::ops::Range<usize> {
    let Some(count) = count else {
        return 0..len;
    };
    let n = (count.abs() as usize).min(len);
    match (drop, count < 0.0) {
        (false, false) => 0..n,
        (false, true) => len - n..len,
        (true, false) => n..len,
        (true, true) => 0..len - n,
    }
}

/// A text without the parts that are `by`. Letters are the same in either case with `any_case`.
fn split(text: &str, by: &str, any_case: bool) -> Vec<String> {
    let fold = |c: char| {
        let mut low = c.to_lowercase();
        match (any_case, low.next(), low.next()) {
            (true, Some(one), None) => one,
            _ => c,
        }
    };
    let chars: Vec<char> = text.chars().collect();
    let folded: Vec<char> = chars.iter().map(|c| fold(*c)).collect();
    let by: Vec<char> = by.chars().map(fold).collect();
    let (mut out, mut from, mut at) = (Vec::new(), 0, 0);
    while at < chars.len() {
        if folded[at..].starts_with(&by) {
            out.push(chars[from..at].iter().collect());
            at += by.len();
            from = at;
        } else {
            at += 1;
        }
    }
    out.push(chars[from..].iter().collect());
    out
}

impl Parser<'_> {
    pub(super) fn shape_function(&mut self, name: &str, args: &[Option<Arr>]) -> Option<Arr> {
        let (least, most) = match name {
            "TAKE" | "DROP" | "WRAPROWS" | "WRAPCOLS" => (2, 3),
            "TOCOL" | "TOROW" => (1, 3),
            "EXPAND" => (2, 4),
            "TEXTSPLIT" => (2, 6),
            "CHOOSECOLS" | "CHOOSEROWS" => (2, 255),
            _ => (1, 255),
        };
        if !self.takes(name, args.len(), least, most) {
            return None;
        }
        let bad = args
            .iter()
            .enumerate()
            .filter(|(k, _)| is_setting(name, *k))
            .find_map(|(_, a)| a.as_ref().and_then(Arr::first_err));
        if let Some(e) = bad {
            return self.element_error(e, &format!("{name}: an argument holds an error"));
        }
        match name {
            "VSTACK" => self.stack(args),
            "HSTACK" => {
                let turned: Vec<_> = args
                    .iter()
                    .map(|a| a.as_ref().map(Arr::transpose))
                    .collect();
                Some(self.stack(&turned)?.transpose())
            }
            "TEXTSPLIT" => self.text_split(args),
            _ => {
                let Some(a) = args[0].as_ref() else {
                    return self.unknown(&format!("{name}: the array is missing"));
                };
                match name {
                    "TAKE" | "DROP" => self.take_or_drop(name, a, args),
                    "CHOOSEROWS" => self.choose_rows(name, a, args),
                    "CHOOSECOLS" => Some(self.choose_rows(name, &a.transpose(), args)?.transpose()),
                    "TOCOL" => self.one_column(name, a, args),
                    "TOROW" => Some(self.one_column(name, a, args)?.transpose()),
                    "WRAPROWS" => self.wrap(name, a, args),
                    "WRAPCOLS" => Some(self.wrap(name, a, args)?.transpose()),
                    _ => self.expand(a, args),
                }
            }
        }
    }

    /// A setting as a number, without what is behind its decimal sign; `None` when it is left out.
    fn setting(&mut self, name: &str, args: &[Option<Arr>], at: usize) -> Option<Option<f64>> {
        match args.get(at) {
            Some(Some(a)) if (a.rows, a.cols) == (1, 1) => {
                let v = a.get(0, 0).clone();
                Some(Some(self.num(v)?.trunc()))
            }
            Some(Some(_)) => self.unknown(&format!("{name}: an array for a setting")),
            _ => Some(None),
        }
    }

    fn take_or_drop(&mut self, name: &str, a: &Arr, args: &[Option<Arr>]) -> Option<Arr> {
        let (rows, cols) = (self.setting(name, args, 1)?, self.setting(name, args, 2)?);
        let drop = name == "DROP";
        let rows: Vec<usize> = kept(a.rows, rows, drop).collect();
        let cols: Vec<usize> = kept(a.cols, cols, drop).collect();
        if rows.is_empty() || cols.is_empty() {
            return self.excel_error_as("#CALC!", &format!("{name}: nothing is left"));
        }
        let lines = a.take_rows(&rows);
        Some(match cols.len() == a.cols {
            true => lines,
            false => lines.transpose().take_rows(&cols).transpose(),
        })
    }

    fn choose_rows(&mut self, name: &str, a: &Arr, args: &[Option<Arr>]) -> Option<Arr> {
        let mut lines = Vec::new();
        for by in &args[1..] {
            let Some(by) = by else {
                return self.unknown(&format!("{name}: an argument is missing"));
            };
            for (i, j) in (0..by.rows).flat_map(|i| (0..by.cols).map(move |j| (i, j))) {
                let n = self.num(by.get(i, j).clone())?.trunc();
                if n == 0.0 || n.abs() > a.rows as f64 {
                    return self.excel_error(&format!("{name}: no such line"));
                }
                lines.push(match n > 0.0 {
                    true => n as usize - 1,
                    false => a.rows - n.abs() as usize,
                });
            }
        }
        if lines.len().saturating_mul(a.cols) > MAX_ARRAY_CELLS {
            return self.unknown("array too large");
        }
        Some(a.take_rows(&lines))
    }

    fn stack(&mut self, args: &[Option<Arr>]) -> Option<Arr> {
        let Some(all) = args.iter().map(Option::as_ref).collect::<Option<Vec<_>>>() else {
            return self.unknown("an array is missing");
        };
        let rows: usize = all.iter().map(|a| a.rows).sum();
        let cols = all.iter().map(|a| a.cols).max().unwrap_or(1);
        if rows.saturating_mul(cols) > MAX_ARRAY_CELLS {
            return self.unknown("array too large");
        }
        let mut cells: Vec<Cell> = Vec::with_capacity(rows * cols);
        for a in all {
            for i in 0..a.rows {
                cells.extend((0..cols).map(|j| match j < a.cols {
                    true => a.cell(i, j),
                    false => Err("#N/A"),
                }));
            }
        }
        Some(Arr::from_cells(rows, cols, cells))
    }

    /// `TOCOL(array, [ignore], [scan_by_column])`.
    fn one_column(&mut self, name: &str, a: &Arr, args: &[Option<Arr>]) -> Option<Arr> {
        let ignore = self.setting(name, args, 1)?.unwrap_or(0.0);
        let by_col = self.setting(name, args, 2)?.unwrap_or(0.0) != 0.0;
        if !(0.0..=3.0).contains(&ignore) {
            return self.excel_error(&format!("{name}: no such way to leave cells out"));
        }
        let (blanks, errors) = (ignore == 1.0 || ignore == 3.0, ignore >= 2.0);
        let a = if by_col { a.transpose() } else { a.clone() };
        let cells: Vec<Cell> = (0..a.rows)
            .flat_map(|i| (0..a.cols).map(move |j| (i, j)))
            .map(|(i, j)| a.cell(i, j))
            .filter(|c| match c {
                Ok(Val::Empty) => !blanks,
                Ok(_) => true,
                Err(_) => !errors,
            })
            .collect();
        if cells.is_empty() {
            return self.excel_error_as("#CALC!", &format!("{name}: nothing is left"));
        }
        Some(Arr::from_cells(cells.len(), 1, cells))
    }

    /// The element that fills a place with nothing in it.
    fn filler(&mut self, name: &str, args: &[Option<Arr>], at: usize) -> Option<Cell> {
        match args.get(at) {
            Some(Some(a)) if (a.rows, a.cols) == (1, 1) => Some(a.cell(0, 0)),
            Some(Some(_)) => self.unknown(&format!("{name}: an array to fill up with")),
            _ => Some(Err("#N/A")),
        }
    }

    /// `WRAPROWS(vector, count, [pad])`.
    fn wrap(&mut self, name: &str, a: &Arr, args: &[Option<Arr>]) -> Option<Arr> {
        let Some(count) = self.setting(name, args, 1)? else {
            return self.unknown(&format!("{name}: the count is missing"));
        };
        let pad = self.filler(name, args, 2)?;
        if a.rows > 1 && a.cols > 1 {
            return self.excel_error(&format!("{name} of more than one line"));
        }
        if count < 1.0 {
            return self.excel_error_as("#NUM!", &format!("{name}: a count below 1"));
        }
        let all = a.rows * a.cols;
        // A line that is not filled is as long as the vector, no longer.
        let cols = (count as usize).min(all);
        let rows = all.div_ceil(cols);
        let mut cells: Vec<Cell> = (0..all).map(|k| a.cell(k / a.cols, k % a.cols)).collect();
        cells.resize(rows * cols, pad);
        Some(Arr::from_cells(rows, cols, cells))
    }

    /// `EXPAND(array, rows, [columns], [pad])`.
    fn expand(&mut self, a: &Arr, args: &[Option<Arr>]) -> Option<Arr> {
        let rows = self.setting("EXPAND", args, 1)?.unwrap_or(a.rows as f64);
        let cols = self.setting("EXPAND", args, 2)?.unwrap_or(a.cols as f64);
        let pad = self.filler("EXPAND", args, 3)?;
        if rows < a.rows as f64 || cols < a.cols as f64 {
            return self.excel_error("EXPAND to less than there is");
        }
        if rows * cols > MAX_ARRAY_CELLS as f64 {
            return self.excel_error_as("#NUM!", "EXPAND: too many cells");
        }
        let (rows, cols) = (rows as usize, cols as usize);
        let cells = (0..rows)
            .flat_map(|i| (0..cols).map(move |j| (i, j)))
            .map(|(i, j)| match i < a.rows && j < a.cols {
                true => a.cell(i, j),
                false => pad.clone(),
            })
            .collect();
        Some(Arr::from_cells(rows, cols, cells))
    }

    /// One text of an argument; `None` in it when it is left out.
    fn one_text(&mut self, args: &[Option<Arr>], at: usize) -> Option<Option<String>> {
        match args.get(at) {
            Some(Some(a)) if (a.rows, a.cols) == (1, 1) => Some(Some(text_of(a.get(0, 0)))),
            Some(Some(_)) => self.unknown("TEXTSPLIT with several texts or delimiters"),
            _ => Some(None),
        }
    }

    /// `TEXTSPLIT(text, col_delimiter, [row_delimiter], [ignore_empty], [match_mode], [pad])`.
    fn text_split(&mut self, args: &[Option<Arr>]) -> Option<Arr> {
        let Some(text) = self.one_text(args, 0)? else {
            return self.unknown("TEXTSPLIT: the text is missing");
        };
        let (by_col, by_row) = (self.one_text(args, 1)?, self.one_text(args, 2)?);
        let no_empty = self.setting("TEXTSPLIT", args, 3)?.unwrap_or(0.0) != 0.0;
        let any_case = self.setting("TEXTSPLIT", args, 4)?.unwrap_or(0.0) != 0.0;
        let pad = self.filler("TEXTSPLIT", args, 5)?;
        let given: Vec<&String> = [&by_col, &by_row].into_iter().flatten().collect();
        if given.is_empty() {
            return self.unknown("TEXTSPLIT: the delimiter is missing");
        }
        if given.iter().any(|d| d.is_empty()) {
            return self.excel_error("TEXTSPLIT: an empty delimiter");
        }
        if text.is_empty() || given.iter().any(|d| forms_differ(&text, d)) {
            return self.unknown("TEXTSPLIT of a text that is not certain");
        }
        let parts = |text: &str, by: &Option<String>| -> Vec<String> {
            let mut all = match by {
                Some(by) => split(text, by, any_case),
                None => vec![text.to_string()],
            };
            all.retain(|p| !no_empty || !p.is_empty());
            all
        };
        let lines: Vec<Vec<String>> = parts(&text, &by_row)
            .iter()
            .map(|line| parts(line, &by_col))
            .filter(|line| !line.is_empty())
            .collect();
        let cols = lines.iter().map(Vec::len).max().unwrap_or(0);
        if cols == 0 {
            return self.unknown("TEXTSPLIT: nothing is left");
        }
        if lines.len().saturating_mul(cols) > MAX_ARRAY_CELLS {
            return self.unknown("array too large");
        }
        let mut cells: Vec<Cell> = Vec::with_capacity(lines.len() * cols);
        let rows = lines.len();
        for line in lines {
            let short = cols - line.len();
            cells.extend(line.into_iter().map(|p| Ok(Val::Text(p))));
            cells.extend(std::iter::repeat_n(pad.clone(), short));
        }
        Some(Arr::from_cells(rows, cols, cells))
    }
}

#[cfg(test)]
#[path = "evaluator_spill_shape_tests.rs"]
mod tests;
