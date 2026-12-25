//! Cell-level difference of two versions of a workbook: what an agent's write
//! changed, so a reader can show it and take it back cell by cell.
//!
//! [`cell_diff`] takes the bytes of the workbook before and after; [`cell_diff_workbooks`]
//! takes two opened [`ViewWorkbook`]s (a caller that also formats the cells opens them once).
//! Both read through the streaming view ([`crate::xlsx::view`]): only cells present in
//! either file are visited, row-major, so an untouched million-row sheet costs one pass.
//!
//! What is compared, per cell: the typed value (the cached result for a formula cell), the
//! formula, and the resolved style (font, fill, borders, number format, alignment). Style
//! indexes are not comparable across two files, so two cells have the same style when their
//! resolved [`crate::xlsx::style_table::CellStyle`]s are equal; a missing cell has the
//! default style. Cells equal in all three are not reported. [`CellSnap::style`] is the
//! cell's own `cellXfs` index in its own file; for the old side it is only meaningful
//! against the `pre` file.
//!
//! Sheets are matched by name. A sheet only in `post` is [`SheetChange::Added`], only in
//! `pre` [`SheetChange::Removed`]; a removed and an added sheet that sit in the same package
//! part are one [`SheetChange::Renamed`] (a rename keeps the part), and their cells are
//! diffed under the new name. Cells of added and removed sheets are not listed.
//!
//! The result is bounded: after [`MAX_CHANGES`] cell changes the walk stops and
//! [`CellDiff::truncated`] is set.
//!
//! ```ignore
//! let diff = amba_office::xlsx::cell_diff::cell_diff(&before, &after)?;
//! for c in &diff.cells {
//!     println!("{}!{}:{} {:?} -> {:?}", c.sheet, c.row, c.col, c.old.value, c.new.value);
//! }
//! ```

use serde::{Deserialize, Serialize};

use super::view::{CellValue, SheetKind, TileCell, ViewSheet, ViewWorkbook};
use crate::numfmt::Locale;
use crate::xlsx::style_table::StyleTable;

type EResult<T> = Result<T, String>;

/// Most cell changes one diff reports.
pub const MAX_CHANGES: usize = 50_000;

/// A typed cell value, owned.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum SnapValue {
    /// No cell, or a cell without a value.
    Empty,
    /// A number or a date serial.
    Number(f64),
    /// Text, shared or inline.
    Text(String),
    /// A boolean.
    Bool(bool),
    /// An error literal such as `#DIV/0!`.
    Error(String),
}

impl SnapValue {
    /// The owned value of a view cell value.
    pub fn of_view(v: CellValue<'_>) -> Self {
        match v {
            CellValue::Empty => Self::Empty,
            CellValue::Number(n) => Self::Number(n),
            CellValue::Text(t) => Self::Text(t.to_string()),
            CellValue::Bool(b) => Self::Bool(b),
            CellValue::Error(e) => Self::Error(e.to_string()),
        }
    }
}

/// One side of a changed cell.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct CellSnap {
    /// The typed value (a formula cell's cached result).
    pub value: SnapValue,
    /// The formula without the leading `=`.
    pub formula: Option<String>,
    /// The cell's `cellXfs` index in its own file (0 for a missing cell).
    pub style: u32,
}

impl CellSnap {
    fn of(c: Option<&TileCell<'_>>) -> Self {
        match c {
            Some(c) => Self {
                value: SnapValue::of_view(c.value),
                formula: c.formula.as_ref().map(|f| f.to_string()),
                style: c.style,
            },
            None => Self {
                value: SnapValue::Empty,
                formula: None,
                style: 0,
            },
        }
    }
}

/// A cell that differs. `row` and `col` are 0-based; `sheet` is the name in `post`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct CellChange {
    /// Sheet name in `post`.
    pub sheet: String,
    /// 0-based row.
    pub row: u32,
    /// 0-based column.
    pub col: u32,
    /// The cell in `pre` (empty when it did not exist).
    pub old: CellSnap,
    /// The cell in `post` (empty when it no longer exists).
    pub new: CellSnap,
}

/// A change of the sheet list.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum SheetChange {
    /// A sheet only `post` has.
    Added {
        /// Its name.
        sheet: String,
    },
    /// A sheet only `pre` has.
    Removed {
        /// Its name.
        sheet: String,
    },
    /// The same sheet under another name.
    Renamed {
        /// Name in `pre`.
        from: String,
        /// Name in `post`.
        to: String,
    },
}

/// The difference of two workbooks.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CellDiff {
    /// Changed cells, sheet by sheet in `post`'s tab order, row-major.
    pub cells: Vec<CellChange>,
    /// Sheets added, removed or renamed.
    pub sheets: Vec<SheetChange>,
    /// More than [`MAX_CHANGES`] cells changed; `cells` holds the first ones.
    pub truncated: bool,
}

/// The difference between the workbooks `pre` and `post` (see the module docs).
pub fn cell_diff(pre: &[u8], post: &[u8]) -> EResult<CellDiff> {
    let a = ViewWorkbook::from_bytes(pre.to_vec())?;
    let b = ViewWorkbook::from_bytes(post.to_vec())?;
    cell_diff_workbooks(&a, &b)
}

/// [`cell_diff`] of two opened workbooks.
pub fn cell_diff_workbooks(pre: &ViewWorkbook, post: &ViewWorkbook) -> EResult<CellDiff> {
    let ta = pre.style_table(Locale::default())?;
    let tb = post.style_table(Locale::default())?;
    let mut out = CellDiff::default();

    let worksheets = |w: &ViewWorkbook| -> Vec<(String, Option<String>)> {
        w.sheets()
            .iter()
            .filter(|s| s.kind == SheetKind::Worksheet)
            .map(|s| (s.name.clone(), s.part.clone()))
            .collect()
    };
    let before = worksheets(pre);
    let after = worksheets(post);
    let mut removed: Vec<&(String, Option<String>)> = before
        .iter()
        .filter(|(n, _)| !after.iter().any(|(m, _)| m == n))
        .collect();
    let mut renames: Vec<(&str, &str)> = Vec::new();
    for (name, part) in &after {
        if before.iter().any(|(n, _)| n == name) {
            continue;
        }
        let twin = part
            .as_ref()
            .and_then(|p| removed.iter().position(|(_, q)| q.as_ref() == Some(p)));
        match twin {
            Some(i) => {
                let (from, _) = removed.remove(i);
                out.sheets.push(SheetChange::Renamed {
                    from: from.clone(),
                    to: name.clone(),
                });
                renames.push((from, name));
            }
            None => out.sheets.push(SheetChange::Added {
                sheet: name.clone(),
            }),
        }
    }
    for (name, _) in removed {
        out.sheets.push(SheetChange::Removed {
            sheet: name.clone(),
        });
    }

    for (name, _) in &after {
        let old_name = renames
            .iter()
            .find(|(_, to)| to == name)
            .map_or(name.as_str(), |(from, _)| *from);
        if !before.iter().any(|(n, _)| n == old_name) {
            continue;
        }
        let (Some(i), Some(j)) = (pre.sheet_index(old_name), post.sheet_index(name)) else {
            continue;
        };
        let (sa, sb) = (pre.sheet_at(i)?, post.sheet_at(j)?);
        if diff_sheet(name, &sa, &sb, &ta, &tb, &mut out) {
            break;
        }
    }
    Ok(out)
}

/// Appends the changes of one sheet; true when the cap was hit.
fn diff_sheet(
    name: &str,
    a: &ViewSheet,
    b: &ViewSheet,
    ta: &StyleTable,
    tb: &StyleTable,
    out: &mut CellDiff,
) -> bool {
    let all = 0..u32::MAX;
    let mut left = a.cells_in(all.clone(), all.clone()).peekable();
    let mut right = b.cells_in(all.clone(), all).peekable();
    loop {
        let key = |c: &TileCell<'_>| (c.row, c.col);
        let (old, new) = match (left.peek(), right.peek()) {
            (None, None) => return false,
            (Some(_), None) => (left.next(), None),
            (None, Some(_)) => (None, right.next()),
            (Some(x), Some(y)) => match key(x).cmp(&key(y)) {
                std::cmp::Ordering::Less => (left.next(), None),
                std::cmp::Ordering::Greater => (None, right.next()),
                std::cmp::Ordering::Equal => (left.next(), right.next()),
            },
        };
        let (row, col) = old
            .as_ref()
            .or(new.as_ref())
            .map(|c| (c.row, c.col))
            .unwrap_or_default();
        let (o, n) = (CellSnap::of(old.as_ref()), CellSnap::of(new.as_ref()));
        if o.value == n.value && o.formula == n.formula && ta.style(o.style) == tb.style(n.style) {
            continue;
        }
        if out.cells.len() >= MAX_CHANGES {
            out.truncated = true;
            return true;
        }
        out.cells.push(CellChange {
            sheet: name.to_string(),
            row,
            col,
            old: o,
            new: n,
        });
    }
}

#[cfg(test)]
#[path = "cell_diff_tests.rs"]
mod tests;
