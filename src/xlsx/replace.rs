//! Find and replace over a workbook as the owner sees it, the pure part (X2): which cells a
//! query matches and what each would hold afterwards, as the typed input the owner's cell edit
//! writes (`=formula`, text with a leading `'`, a number as typed, `""` to clear).
//!
//! - **Look in** (Excel's choice): `Formulas` matches the stored input of every cell (the
//!   formula text with its `=`, a number as the editor shows it, text as it is); `Values`
//!   matches what the cell shows and leaves formula cells alone.
//! - **Entire cell** matches only when the whole text equals the query; **match case** is
//!   off by default and folds per character, so offsets never move.
//! - A formula whose new text no longer parses, or names a sheet that does not exist, is
//!   [`Outcome::Skipped`]: it is listed as a match but never written.
//! - A number whose new text still reads as a number (as typing it would) is written as one;
//!   otherwise the cell becomes text, as in Excel. Text cells stay text.
//!
//! Coordinates are 0-based sheet rows and columns, row-major.

use crate::verifier::refs;
use serde::{Deserialize, Serialize};

use crate::numfmt::{parse_grouped_number, parse_input, FormatOptions};
use crate::xlsx::paint::paint_cell;
use crate::xlsx::style_table::StyleTable;
use crate::xlsx::view::{CellValue, TileCell, ViewSheet, ViewWorkbook};

/// Which text of a cell the query is matched against.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LookIn {
    /// The stored input: formulas with their `=`, numbers as the editor shows them.
    #[default]
    Formulas,
    /// What the cell shows; formula cells are not replaced.
    Values,
    /// Find only ([`crate::preview::FindOptions::look_in`]): a cell matches when its shown
    /// text or, for a formula cell, `=` and its formula matches; each cell counts once.
    /// JSON `"both"`. A replace has no single text to rewrite for it: [`scan`] refuses it,
    /// and so does a find with [`crate::preview::FindOptions::for_replace`].
    Both,
}

/// Why [`scan`] (and a find for replace) refuses [`LookIn::Both`].
pub const BOTH_NOT_FOR_REPLACE: &str =
    "lookIn \"both\" is for find only: a replace needs one text per cell (\"values\" or \"formulas\")";

/// Where to look.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Within {
    /// The shown sheet.
    #[default]
    Sheet,
    /// Every sheet, in tab order.
    Workbook,
}

/// The dialog's choices.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Options {
    /// Upper and lower case differ.
    pub match_case: bool,
    /// The whole text of the cell must equal the query.
    pub entire_cell: bool,
    /// Which text is matched.
    pub look_in: LookIn,
    /// Which sheets are visited.
    pub within: Within,
}

/// What a match would become.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// The typed input to write.
    Replace(String),
    /// A formula whose result would not parse.
    Skipped,
}

/// One matching cell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hit {
    /// Name of its sheet.
    pub sheet: String,
    /// Row, 0-based.
    pub row: u32,
    /// Column, 0-based.
    pub col: u32,
    /// What it would become.
    pub outcome: Outcome,
}

/// The matches of one scan.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Scan {
    /// Matches, sheet by sheet, row-major.
    pub hits: Vec<Hit>,
    /// More cells would be replaced than the limit allowed; the rest were not scanned.
    pub capped: bool,
}

impl Scan {
    /// Cells that would be written.
    pub fn replaced(&self) -> usize {
        self.hits
            .iter()
            .filter(|h| matches!(h.outcome, Outcome::Replace(_)))
            .count()
    }

    /// Formula cells left alone because their result would not parse.
    pub fn skipped(&self) -> usize {
        self.hits.len() - self.replaced()
    }
}

/// Lowercase of `c` when it is one char, so folding keeps every offset.
pub(crate) fn fold(c: char) -> char {
    let mut l = c.to_lowercase();
    match (l.next(), l.next()) {
        (Some(a), None) => a,
        _ => c,
    }
}

/// `text` with `find` replaced by `with`, or `None` when there is no match (or `find` is empty).
pub fn replace_in_text(text: &str, find: &str, with: &str, o: &Options) -> Option<String> {
    if find.is_empty() {
        return None;
    }
    let t: Vec<char> = text.chars().collect();
    let f: Vec<char> = find.chars().collect();
    let eq = |a: char, b: char| {
        if o.match_case {
            a == b
        } else {
            fold(a) == fold(b)
        }
    };
    let at =
        |i: usize| t.len() - i >= f.len() && f.iter().enumerate().all(|(k, c)| eq(t[i + k], *c));
    if o.entire_cell {
        return (t.len() == f.len() && at(0)).then(|| with.to_string());
    }
    let (mut out, mut i, mut found) = (String::with_capacity(text.len()), 0, false);
    while i < t.len() {
        if at(i) {
            out.push_str(with);
            i += f.len();
            found = true;
        } else {
            out.push(t[i]);
            i += 1;
        }
    }
    found.then_some(out)
}

/// Whether typing `s` into a cell stores a number or a boolean (the owner edit's own reading).
fn reads_as_typed(s: &str, opts: &FormatOptions) -> bool {
    let t = s.trim();
    if t.eq_ignore_ascii_case("true")
        || t.eq_ignore_ascii_case("false")
        || parse_grouped_number(t, opts).is_some()
    {
        return true;
    }
    let plain = !t.is_empty()
        && t.chars()
            .all(|c| c.is_ascii_digit() || matches!(c, '-' | '+' | '.' | 'e' | 'E'));
    (plain && t.parse::<f64>().is_ok_and(f64::is_finite)) || parse_input(t, opts).is_some()
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Formula,
    Text,
    Typed,
}

/// The text of `cell` to match, and what kind of input it is; `None` when the cell is not
/// looked at (empty, an error, a formula in `Values`).
fn candidate(
    cell: &TileCell<'_>,
    sheet: &ViewSheet,
    table: &StyleTable,
    look_in: LookIn,
) -> Option<(String, Kind)> {
    if let Some(f) = cell.formula.as_deref() {
        return (look_in == LookIn::Formulas).then(|| (format!("={f}"), Kind::Formula));
    }
    match cell.value {
        CellValue::Text(s) => Some((s.to_string(), Kind::Text)),
        CellValue::Number(n) => match look_in {
            LookIn::Formulas => Some((
                table
                    .edit_text(cell.style, n)
                    .unwrap_or_else(|| format!("{n}")),
                Kind::Typed,
            )),
            LookIn::Values | LookIn::Both => paint_cell(table, sheet, cell)
                .formatted
                .map(|f| (f.text, Kind::Typed)),
        },
        CellValue::Bool(b) => Some((if b { "TRUE" } else { "FALSE" }.to_string(), Kind::Typed)),
        CellValue::Empty | CellValue::Error(_) => None,
    }
}

/// What `new` (the replaced text of a cell of `kind`) is written as.
fn outcome(new: String, kind: Kind, opts: &FormatOptions, wb: &ViewWorkbook) -> Outcome {
    match kind {
        Kind::Formula => {
            let f = new.strip_prefix('=').filter(|f| !f.trim().is_empty());
            let valid = f.is_some_and(|f| {
                refs::formula_looks_valid(f).is_ok()
                    && refs::referenced_sheets(f)
                        .iter()
                        .all(|s| wb.sheet_index(s).is_some())
            });
            if valid {
                Outcome::Replace(new)
            } else {
                Outcome::Skipped
            }
        }
        _ if new.is_empty() => Outcome::Replace(new),
        Kind::Typed if reads_as_typed(&new, opts) => Outcome::Replace(new),
        _ => Outcome::Replace(format!("'{new}")),
    }
}

/// Every cell `find` matches, with what it would become. `current` is the shown sheet (the
/// only one unless `o.within` is the workbook); `only` limits the scan to one cell of it; the
/// scan stops once `limit` cells would be replaced and another one matches (`capped`).
#[allow(clippy::too_many_arguments)]
pub fn scan(
    wb: &ViewWorkbook,
    table: &StyleTable,
    current: &str,
    find: &str,
    with: &str,
    o: &Options,
    only: Option<(u32, u32)>,
    limit: usize,
) -> Result<Scan, String> {
    let mut out = Scan::default();
    if o.look_in == LookIn::Both {
        return Err(BOTH_NOT_FOR_REPLACE.to_string());
    }
    if find.is_empty() {
        return Ok(out);
    }
    let names = match (o.within, only) {
        (Within::Workbook, None) => wb.sheet_names(),
        _ => vec![current.to_string()],
    };
    let fo = table.format_options();
    let mut replaced = 0;
    for name in names {
        let sheet = wb.sheet(&name)?;
        let (rows, cols) = only.map_or((0..u32::MAX, 0..u32::MAX), |(r, c)| (r..r + 1, c..c + 1));
        for cell in sheet.cells_in(rows, cols) {
            let Some((text, kind)) = candidate(&cell, &sheet, table, o.look_in) else {
                continue;
            };
            let Some(new) = replace_in_text(&text, find, with, o) else {
                continue;
            };
            let outcome = outcome(new, kind, &fo, wb);
            if matches!(outcome, Outcome::Replace(_)) {
                if replaced >= limit {
                    out.capped = true;
                    return Ok(out);
                }
                replaced += 1;
            }
            out.hits.push(Hit {
                sheet: name.clone(),
                row: cell.row,
                col: cell.col,
                outcome,
            });
        }
    }
    Ok(out)
}

#[cfg(test)]
#[path = "replace_tests.rs"]
mod tests;
