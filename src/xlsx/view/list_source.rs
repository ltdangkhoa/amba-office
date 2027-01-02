//! Where the values of a list rule stand when its source is not written out: a list that depends on
//! another cell (`INDIRECT($A2)`, `IF($A2="Fruit",Fruits,Tools)`) or grows with its values
//! (`OFFSET(Lists!$A$2,0,0,COUNTA(Lists!$A:$A)-1)`, `Lists!$A$2:INDEX(Lists!$A:$A,9)`), itself or behind a
//! name.
//!
//! [`ViewWorkbook::source_for`] makes the plain range of it for one cell. What is not certain stays as it is
//! written, and offers no list.

use super::compute::AllTables;
use super::validation::{find_name, inline_items, parse_ref, Typed};
use super::{CellRange, ViewWorkbook};
use crate::a1::{EXCEL_MAX_COL, EXCEL_MAX_ROW};
use crate::evaluator::Val;
use crate::verifier::refs::quote_sheet;
use crate::xlsx::names::Names;
use crate::xlsx::rule_cells::{eval, is_read, moved};
use crate::xlsx::EResult;

/// How deep names, `IF` and the others may stand in one another.
const MAX_DEPTH: u8 = 8;

/// A block of cells on a sheet, by its place in the workbook.
type Place = (usize, CellRange);

struct Finder<'a> {
    workbook: &'a ViewWorkbook,
    cells: Typed<'a>,
    tables: &'a AllTables<'a>,
    names: &'a Names,
    sheet: &'a str,
    index: usize,
    /// The cell whose list it is, from 0.
    at: (u32, u32),
}

impl ViewWorkbook {
    /// The source of a list on sheet `index`, written for the cell `anchor`, as it is for the cell `at` (rows and
    /// columns from 0).
    pub(super) fn source_for(
        &self,
        index: usize,
        source: &str,
        anchor: (u32, u32),
        at: (u32, u32),
    ) -> EResult<String> {
        if inline_items(source).is_some() {
            return Ok(source.to_string());
        }
        let by = |a: u32, b: u32| i64::from(a) - i64::from(b);
        let text = source.trim().trim_start_matches('=').trim();
        let text = moved(text, (by(at.0, anchor.0), by(at.1, anchor.1)));
        let calls = |t: &str| t.contains('(') || t.contains('[');
        if !calls(&text) && parse_ref(&text).is_some() {
            return Ok(text);
        }
        let name = find_name(&self.defined_names, index, &text);
        if !calls(&text) && !name.is_some_and(calls) {
            return Ok(text);
        }
        let view = self.sheet_at(index)?;
        let tables = AllTables::of(self);
        let names = self.names(&tables);
        let finder = Finder {
            workbook: self,
            cells: Typed {
                workbook: self,
                index,
                sheet: &view,
                typed: None,
            },
            tables: &tables,
            names: &names,
            sheet: &self.sheets[index].name,
            index,
            at,
        };
        let Some((on, r)) = finder.find(&text, 0) else {
            return Ok(text);
        };
        let sheet = quote_sheet(&self.sheets[on].name);
        Ok(format!("{sheet}!{}", r.to_a1()))
    }
}

impl Finder<'_> {
    /// The cells that `text` refers to.
    fn find(&self, text: &str, depth: u8) -> Option<Place> {
        if depth > MAX_DEPTH {
            return None;
        }
        let text = unwrapped(text);
        if let Some((sheet, range)) = parse_ref(text) {
            let on = match sheet {
                Some(name) => self.workbook.sheet_index(&name)?,
                None => self.index,
            };
            return Some((on, range));
        }
        if let [from, to] = split(text, b':')[..] {
            let (on, a) = self.find(from, depth + 1)?;
            // The sheet stands before the first one only.
            let (_, b) = self.find(to, depth + 1)?;
            return Some((
                on,
                CellRange {
                    first_row: a.first_row.min(b.first_row),
                    first_col: a.first_col.min(b.first_col),
                    last_row: a.last_row.max(b.last_row),
                    last_col: a.last_col.max(b.last_col),
                },
            ));
        }
        if let Some((name, args)) = call(text) {
            return self.call(&name, &args, depth);
        }
        if text.contains('[') {
            let plain = self.tables.resolve(text.into(), self.sheet, self.at);
            return match &*plain == text {
                true => None,
                false => self.find(&plain, depth + 1),
            };
        }
        let value = find_name(&self.workbook.defined_names, self.index, text)?;
        self.find(value.trim().trim_start_matches('='), depth + 1)
    }

    fn call(&self, name: &str, args: &[&str], depth: u8) -> Option<Place> {
        let deeper = |t: &str| self.find(t, depth + 1);
        match (name, args) {
            ("IF", [test, yes, no]) => match self.value(test)? {
                Val::Bool(b) => deeper(if b { yes } else { no }),
                Val::Num(n) => deeper(if n != 0.0 { yes } else { no }),
                _ => None,
            },
            ("CHOOSE", [n, all @ ..]) => {
                let n = usize::try_from(self.whole(n)?).ok()?;
                deeper(all.get(n.checked_sub(1)?)?)
            }
            ("INDIRECT", [text]) => match self.value(text)? {
                Val::Text(t) if t.trim() == t && !t.contains(['(', '"']) => deeper(&t)
                    // The name of a table stands for its rows.
                    .or_else(|| deeper(&format!("{t}[#Data]"))),
                _ => None,
            },
            ("OFFSET", [base, down, right, size @ ..]) if size.len() <= 2 => {
                let (on, r) = deeper(base)?;
                let rows = i64::from(r.last_row - r.first_row) + 1;
                let cols = i64::from(r.last_col - r.first_col) + 1;
                let size = |i: usize, own: i64| match size.get(i).filter(|t| !t.is_empty()) {
                    Some(t) => self.whole(t),
                    None => Some(own),
                };
                let (rows, cols) = (size(0, rows)?, size(1, cols)?);
                // A negative size goes up, or to the left.
                let from = |at: i64, count: i64| if count < 0 { at + count + 1 } else { at };
                let row = from(i64::from(r.first_row) + self.whole(down)?, rows);
                let col = from(i64::from(r.first_col) + self.whole(right)?, cols);
                Some((on, block(row, col, rows.abs(), cols.abs())?))
            }
            ("INDEX", [base, row, rest @ ..]) if rest.len() <= 1 => {
                let (on, r) = deeper(base)?;
                let (mut row, mut col) = (self.whole(row)?, 0);
                match rest {
                    [c] => col = self.whole(c)?,
                    // One number goes along a single row.
                    _ if r.first_row == r.last_row => (row, col) = (0, row),
                    _ if r.first_col != r.last_col => return None,
                    _ => {}
                }
                let part = |n: i64, first: u32, last: u32| match n {
                    0 => Some((first, last)),
                    _ => {
                        let at = u32::try_from(i64::from(first) + n - 1).ok()?;
                        (first..=last).contains(&at).then_some((at, at))
                    }
                };
                let (first_row, last_row) = part(row, r.first_row, r.last_row)?;
                let (first_col, last_col) = part(col, r.first_col, r.last_col)?;
                Some((
                    on,
                    CellRange {
                        first_row,
                        first_col,
                        last_row,
                        last_col,
                    },
                ))
            }
            _ => None,
        }
    }

    fn value(&self, text: &str) -> Option<Val> {
        let text = self.tables.resolve(text.into(), self.sheet, self.at);
        let text = self.names.resolve(&text, self.sheet);
        let (row, col) = (self.at.0 + 1, self.at.1 + 1);
        match is_read(&text, true) {
            true => eval(&text, (row, col), row, col, &self.cells),
            false => None,
        }
    }

    /// A distance, a size or a place. One left out is 0, and a part of a number is cut off.
    fn whole(&self, text: &str) -> Option<i64> {
        if text.is_empty() {
            return Some(0);
        }
        match self.value(text)? {
            Val::Empty => Some(0),
            Val::Num(n) if n.abs() < 1e9 && (n >= 0.0 || n.fract() == 0.0) => Some(n as i64),
            _ => None,
        }
    }
}

/// The block of `rows` and `cols` from (`row`, `col`), from 0; `None` when it is empty or not on a sheet.
fn block(row: i64, col: i64, rows: i64, cols: i64) -> Option<CellRange> {
    let on = |at: i64, count: i64, most: usize| at >= 0 && count >= 1 && at + count <= most as i64;
    if !on(row, rows, EXCEL_MAX_ROW) || !on(col, cols, EXCEL_MAX_COL) {
        return None;
    }
    Some(CellRange {
        first_row: row as u32,
        first_col: col as u32,
        last_row: (row + rows - 1) as u32,
        last_col: (col + cols - 1) as u32,
    })
}

/// `text` without brackets around all of it.
fn unwrapped(text: &str) -> &str {
    let t = text.trim();
    match t.strip_prefix('(').and_then(|t| t.strip_suffix(')')) {
        Some(inner) if closing(t, 0) == Some(t.len() - 1) => unwrapped(inner),
        _ => t,
    }
}

/// The place of the bracket that closes the one at `open`.
fn closing(text: &str, open: usize) -> Option<usize> {
    let mut depth = 0usize;
    walk(text, |i, c| {
        if i >= open {
            match c {
                b'(' => depth += 1,
                b')' => depth = depth.saturating_sub(1),
                _ => {}
            }
        }
        i >= open && depth == 0
    })
}

/// The first place outside quotes at which `f` says so.
fn walk(text: &str, mut f: impl FnMut(usize, u8) -> bool) -> Option<usize> {
    let mut quote = None;
    for (i, c) in text.bytes().enumerate() {
        match quote {
            Some(q) => {
                if c == q {
                    quote = None;
                }
            }
            None if matches!(c, b'"' | b'\'') => quote = Some(c),
            None => {
                if f(i, c) {
                    return Some(i);
                }
            }
        }
    }
    None
}

/// The parts of `text` between the signs `at` that stand in no bracket.
fn split(text: &str, at: u8) -> Vec<&str> {
    let (mut out, mut from, mut depth) = (Vec::new(), 0, 0i32);
    walk(text, |i, c| {
        match c {
            b'(' | b'{' | b'[' => depth += 1,
            b')' | b'}' | b']' => depth -= 1,
            _ if c == at && depth == 0 => {
                out.push(text[from..i].trim());
                from = i + 1;
            }
            _ => {}
        }
        false
    });
    out.push(text[from..].trim());
    out
}

/// The function and the arguments when `text` is one call.
fn call(text: &str) -> Option<(String, Vec<&str>)> {
    let open = text.find('(')?;
    let name = &text[..open];
    let is_name = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '_');
    if name.is_empty() || !name.chars().all(is_name) || closing(text, open)? + 1 != text.len() {
        return None;
    }
    let args = split(&text[open + 1..text.len() - 1], b',');
    Some((name.to_ascii_uppercase(), args))
}

#[cfg(test)]
#[path = "tests_list_source.rs"]
mod tests;
