//! A paste, and a cut and paste, as operations. The app reads the clipboard and places the cells;
//! here each cell is mapped to what the engine writes:
//!
//! - **values**: each cell's text is read as if typed (`=…` a formula, numbers, dates, times
//!   and percentages in the person's language, `'…` text), the same reading as
//!   [`Session::edit_cells`](crate::Session::edit_cells); a copied number that comes with the text
//!   ([`PasteCell::raw`]) is written without that reading;
//! - **formulas copied from the same file** carry their source cell ([`PasteCell::from`]): relative
//!   references move by the offset like Excel; a reference moved off the sheet makes the
//!   formula `#REF!`;
//! - **styles** (not when only values are pasted; a cell without `style` or `style_from`, plain
//!   text, keeps the destination's format like a value): each cell's format is *replaced* by the
//!   pasted one, as Excel's paste does; or copied from a source cell of the same file;
//! - **merges**: merged areas inside the pasted area are removed, the pasted ones are added;
//!   a merged area that crosses the pasted area's edge refuses the paste. A paste of values only
//!   keeps the formats and merges.
//! - **cut** is Excel's move: the block has the size of the cut (the app sends every row, hidden
//!   ones too, and no `from`); every reference in the workbook to the moved cells follows them, one
//!   to the pasted-over cells becomes `#REF!`, and the moved formulas keep pointing at what they
//!   pointed at. Then the source cells the paste did not overwrite are emptied and lose their
//!   format and merges. Rows keep their hidden state, since only cells move.
//!   What sits on the cells (notes, links, rules, a whole table) moves with them. An array wholly
//!   inside the cut is carried by the engine, so its cells are not pasted. Refused when the
//!   operations are applied: part of a table or of an array, and what cannot go to another sheet.

use std::collections::BTreeMap;
use std::sync::Arc;

use amba_office::numfmt::{FormatOptions, InputClass, InputSource, Locale, NumberLocale};
use amba_office::verifier::refs::{self, RefEdit};
use amba_office::xlsx::cell_name;
use amba_office::xlsx::kept_runs::KeptRuns;
use amba_office::xlsx::move_refs::move_edit;
use amba_office::xlsx::ops::{CellSpec, Op, StyleSpec};
use amba_office::xlsx::view::{ViewSheet, ViewWorkbook};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::cell_area::{MAX_COLS, MAX_ROWS};
use crate::cell_input::{cell_spec_from, with_runs};
use crate::edit::refused;
use crate::sheet::unreadable;
use crate::{CellArea, SessionError};

/// Cells one paste writes at most.
pub const MAX_PASTE_CELLS: usize = 200_000;

/// One pasted cell.
///
/// Start from [`PasteCell::new`] and set the other fields where they are needed: more may come.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct PasteCell {
    /// The row, from 0.
    pub row: u32,
    /// The column, from 0.
    pub col: u32,
    /// Read like [`CellEdit::value`](crate::CellEdit::value), but it comes from somewhere else: a group
    /// of three behind a sign that is not the person's stands between thousands ([`InputSource::Pasted`]).
    /// An empty text clears the cell.
    pub value: String,
    /// The number the copied cell has, when it is one: written as it is, and `value` is not read for
    /// it. A formula is pasted as a formula. A cell that keeps its text format (`@`) takes `value` as a text.
    #[serde(default)]
    pub raw: Option<f64>,
    /// The pasted format, in the engine's own field names; ignored when only values are pasted.
    #[serde(default)]
    pub style: Option<StyleSpec>,
    /// A cell of the same file whose format this cell takes (`Sheet!B2`), for cells copied from it.
    /// While that cell still has the copied formula, the copy is stored as it is: plain, or as an array.
    #[serde(default)]
    pub style_from: Option<String>,
    /// The cell a formula was copied from (`[row, col]`): relative references move by the offset.
    #[serde(default)]
    pub from: Option<[u32; 2]>,
    /// The signs `value` is written with, when they are not those of [`Paste::locale`]
    /// ([`CellEdit::numbers`](crate::CellEdit::numbers)).
    #[serde(default)]
    pub numbers: Option<NumberLocale>,
}

impl PasteCell {
    /// `value` pasted into (`row`, `col`).
    pub fn new(row: u32, col: u32, value: impl Into<String>) -> Self {
        Self {
            row,
            col,
            value: value.into(),
            raw: None,
            style: None,
            style_from: None,
            from: None,
            numbers: None,
        }
    }
}

/// The cells a cut paste moves: emptied once the paste has copied them.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CutSource {
    /// Their sheet.
    pub sheet: String,
    /// The top row, from 0.
    pub first_row: u32,
    /// The left column, from 0.
    pub first_col: u32,
    /// The bottom row.
    pub last_row: u32,
    /// The right column.
    pub last_col: u32,
}

impl CutSource {
    fn area(&self) -> CellArea {
        CellArea {
            first_row: self.first_row,
            first_col: self.first_col,
            last_row: self.last_row,
            last_col: self.last_col,
        }
    }
}

/// A paste into one sheet, for [`plan_paste`].
#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub struct Paste<'a> {
    /// The sheet.
    pub sheet: &'a str,
    /// The cells, already placed.
    pub cells: &'a [PasteCell],
    /// The language that numbers and dates are read in.
    pub locale: Locale,
    /// The merged areas among the pasted cells.
    pub merges: &'a [CellArea],
    /// Paste values and formulas only: formats and merges stay, and nothing is moved.
    pub values_only: bool,
    /// The cells to move, for a cut and paste.
    pub cut: Option<&'a CutSource>,
}

/// The operations of a [`Paste`].
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct PastePlan {
    /// What to give [`Session::plan_and_apply`](crate::Session::plan_and_apply), in one call.
    pub ops: Vec<Op>,
    /// The area written, to select afterwards.
    pub area: CellArea,
}

impl<'a> Paste<'a> {
    /// `cells` pasted into `sheet`, copied and without merged areas.
    pub fn new(sheet: &'a str, cells: &'a [PasteCell], locale: Locale) -> Paste<'a> {
        Paste {
            sheet,
            cells,
            locale,
            merges: &[],
            values_only: false,
            cut: None,
        }
    }

    /// With these merged areas.
    pub fn with_merges(mut self, merges: &'a [CellArea]) -> Self {
        self.merges = merges;
        self
    }

    /// With [`values_only`](Paste::values_only) on or off.
    pub fn with_values_only(mut self, values_only: bool) -> Self {
        self.values_only = values_only;
        self
    }

    /// Moving the cells of `cut`, when there is one.
    pub fn with_cut(mut self, cut: Option<&'a CutSource>) -> Self {
        self.cut = cut;
        self
    }

    /// The area the cells take. No cell, more than [`MAX_PASTE_CELLS`] and a cell outside the
    /// sheet are refused. [`plan_paste`] does the same; this needs no file.
    pub fn area(&self) -> Result<CellArea, SessionError> {
        let cells = self.cells;
        if cells.is_empty() {
            return Err(SessionError::invalid("no_cells", "nothing to paste"));
        }
        if cells.len() > MAX_PASTE_CELLS {
            return Err(SessionError::invalid(
                "too_many_cells",
                format!("at most {MAX_PASTE_CELLS} cells per paste"),
            ));
        }
        if cells.iter().any(|c| c.row >= MAX_ROWS || c.col >= MAX_COLS) {
            return Err(SessionError::invalid(
                "outside_sheet",
                "the pasted cells run past the end of the sheet",
            ));
        }
        Ok(CellArea {
            first_row: cells.iter().map(|c| c.row).min().unwrap_or(0),
            first_col: cells.iter().map(|c| c.col).min().unwrap_or(0),
            last_row: cells.iter().map(|c| c.row).max().unwrap_or(0),
            last_col: cells.iter().map(|c| c.col).max().unwrap_or(0),
        })
    }

    /// The move of a cut and paste, `None` for a copy. A cut of another size than the pasted cells
    /// is refused. [`plan_paste`] does the same; this needs no file.
    pub fn moved(&self) -> Result<Option<RefEdit>, SessionError> {
        let area = self.area()?;
        let Some(c) = self.cut.filter(|_| !self.values_only) else {
            return Ok(None);
        };
        check_cut(c, &area)?;
        let to = cell_name(area.first_row, area.first_col);
        move_edit(&c.sheet, &c.area().a1(), self.sheet, &to)
            .map(Some)
            .map_err(refused)
    }
}

/// `src` without `dest`, as up to four rectangles.
fn subtract(src: CellArea, dest: CellArea) -> Vec<CellArea> {
    if !src.meets(&dest) {
        return vec![src];
    }
    let mut out = Vec::new();
    if src.first_row < dest.first_row {
        out.push(CellArea {
            last_row: dest.first_row - 1,
            ..src
        });
    }
    if src.last_row > dest.last_row {
        out.push(CellArea {
            first_row: dest.last_row + 1,
            ..src
        });
    }
    let (r0, r1) = (
        src.first_row.max(dest.first_row),
        src.last_row.min(dest.last_row),
    );
    if src.first_col < dest.first_col {
        out.push(CellArea {
            first_row: r0,
            last_row: r1,
            last_col: dest.first_col - 1,
            ..src
        });
    }
    if src.last_col > dest.last_col {
        out.push(CellArea {
            first_row: r0,
            last_row: r1,
            first_col: dest.last_col + 1,
            ..src
        });
    }
    out
}

/// A cut that would lose cells is refused: the pasted block must be
/// the cut's size (rows hidden by hand or by a filter move like any other).
fn check_cut(cut: &CutSource, dest: &CellArea) -> Result<(), SessionError> {
    let src = cut.area();
    if (src.last_row - src.first_row, src.last_col - src.first_col)
        != (
            dest.last_row - dest.first_row,
            dest.last_col - dest.first_col,
        )
    {
        return Err(SessionError::invalid(
            "cut_size",
            format!(
                "cut refused [size]: the pasted cells are not the size of the cut cells {}",
                src.a1()
            ),
        ));
    }
    Ok(())
}

/// Where the arrays wholly inside the cut land (`dest` is the pasted block).
fn carried_arrays(
    wb: &ViewWorkbook,
    cut: &CutSource,
    dest: &CellArea,
) -> Result<Vec<CellArea>, SessionError> {
    let src = cut.area();
    let (dr, dc) = (
        dest.first_row as i64 - src.first_row as i64,
        dest.first_col as i64 - src.first_col as i64,
    );
    let shift = |v: u32, d: i64| (v as i64 + d) as u32;
    Ok(wb
        .array_ranges(&cut.sheet)
        .map_err(unreadable)?
        .into_iter()
        .map(|a| CellArea {
            first_row: a.first_row,
            first_col: a.first_col,
            last_row: a.last_row,
            last_col: a.last_col,
        })
        .filter(|a| a.inside(&src))
        .map(|a| CellArea {
            first_row: shift(a.first_row, dr),
            first_col: shift(a.first_col, dc),
            last_row: shift(a.last_row, dr),
            last_col: shift(a.last_col, dc),
        })
        .collect())
}

/// The ops that empty the cut source after the paste: merges inside it come off, then each
/// part the paste did not overwrite loses its values and its format.
fn cut_ops(
    wb: &ViewWorkbook,
    cut: &CutSource,
    dest_sheet: &str,
    dest: &CellArea,
) -> Result<Vec<Op>, SessionError> {
    let index = wb.sheet_index(&cut.sheet).ok_or_else(|| {
        SessionError::invalid("no_sheet", format!("no sheet named {}", cut.sheet))
    })?;
    let s = wb.sheet_at(index).map_err(unreadable)?;
    let src = cut.area();
    let same = cut.sheet.eq_ignore_ascii_case(dest_sheet);
    let mut ops = Vec::new();
    for m in s.merges() {
        let m = CellArea {
            first_row: m.first_row,
            first_col: m.first_col,
            last_row: m.last_row,
            last_col: m.last_col,
        };
        if m.inside(&src) && !(same && m.meets(dest)) {
            ops.push(Op::UnmergeCells {
                sheet: cut.sheet.clone(),
                range: m.a1(),
            });
        }
    }
    let rects = if same {
        subtract(src, *dest)
    } else {
        vec![src]
    };
    for r in rects {
        ops.push(Op::ClearCells {
            sheet: cut.sheet.clone(),
            range: r.a1(),
        });
        ops.push(Op::SetFormat {
            sheet: cut.sheet.clone(),
            range: r.a1(),
            style: Some(StyleSpec {
                replace: true,
                ..Default::default()
            }),
            style_from: None,
        });
    }
    Ok(ops)
}

/// `formula` (without `=`) copied from `from` to `(row, col)`: relative references move by
/// the offset; one moved off the sheet makes the whole formula `#REF!`.
pub fn shift_formula(formula: &str, from: [u32; 2], row: u32, col: u32) -> String {
    let (drow, dcol) = (row as i64 - from[0] as i64, col as i64 - from[1] as i64);
    if drow == 0 && dcol == 0 {
        return formula.to_string();
    }
    let moved = refs::edit_formula(formula, &RefEdit::Translate { drow, dcol }, None);
    // Translate clamps at row 1 / column A: a round trip that differs means it clamped.
    let back = refs::edit_formula(
        &moved,
        &RefEdit::Translate {
            drow: -drow,
            dcol: -dcol,
        },
        None,
    );
    if back != formula {
        return "#REF!".into();
    }
    moved
}

/// A text and the number it was made from differ by less: a time is shown in whole seconds.
const SAME_NUMBER: f64 = 1e-5;
/// Days between the two date systems of workbooks.
const DATE_SYSTEMS: f64 = 1462.0;

/// The number to store for a copied `raw`, whose `text` is read here as `read`. A date from a
/// workbook that counts its days from another year has another number here.
fn copied_number(raw: f64, read: Option<f64>, text: &str, signs: NumberLocale) -> f64 {
    let sep = signs.date_sep();
    match read.map(|r| r - raw) {
        Some(by) if text.contains(['/', sep]) && (by.abs() - DATE_SYSTEMS).abs() < SAME_NUMBER => {
            raw + by.round()
        }
        _ => raw,
    }
}

/// The text of a copied number for a cell that holds texts (`@`): as it was copied (`0912`, `1.234`),
/// but all its digits where the copied text reads as another number.
fn text_of_number(raw: f64, text: &str, opts: &FormatOptions) -> String {
    let (spec, _) = cell_spec_from("A1", text, opts, InputClass::General, InputSource::Typed);
    let read = spec.get("value").and_then(Value::as_f64);
    let signs = opts.locale.numbers();
    match read {
        Some(r) if (r - copied_number(raw, read, text, signs)).abs() >= SAME_NUMBER => {
            raw.to_string().replace('.', &signs.decimal().to_string())
        }
        _ => text.to_string(),
    }
}

/// The sheet the cells of a paste come from; most pastes have one.
#[derive(Default)]
struct Sources(Option<(String, Arc<ViewSheet>)>);

impl Sources {
    /// The cell `at` (`'Sheet'!B2`) of the file: its sheet, row and column.
    fn cell(&mut self, wb: &ViewWorkbook, at: &str) -> Option<(Arc<ViewSheet>, u32, u32)> {
        let (sheet, cell) = at.rsplit_once('!')?;
        let cell = refs::parse_cell(cell)?;
        if self.0.as_ref().is_none_or(|(name, _)| name != sheet) {
            let quoted = sheet.strip_prefix('\'').and_then(|s| s.strip_suffix('\''));
            let name = quoted.map_or_else(|| sheet.to_string(), |s| s.replace("''", "'"));
            self.0 = Some((sheet.to_string(), wb.sheet(&name).ok()?));
        }
        let (_, sheet) = self.0.as_ref()?;
        Some((sheet.clone(), cell.row, cell.col))
    }
}

/// The engine ops of a paste of `cells` into `sheet`.
#[allow(clippy::too_many_arguments)]
fn paste_ops(
    wb: &ViewWorkbook,
    sheet: &str,
    cells: &[PasteCell],
    merges: &[CellArea],
    values_only: bool,
    area: &CellArea,
    locale: Locale,
    moved: Option<(&RefEdit, &str)>,
) -> Result<Vec<Op>, SessionError> {
    let index = wb
        .sheet_index(sheet)
        .ok_or_else(|| SessionError::invalid("no_sheet", format!("no sheet named {sheet}")))?;
    let s = wb.sheet_at(index).map_err(unreadable)?;
    let table = wb.style_table(locale).map_err(unreadable)?;
    let mut ops = Vec::new();
    for m in s.merges() {
        let m = CellArea {
            first_row: m.first_row,
            first_col: m.first_col,
            last_row: m.last_row,
            last_col: m.last_col,
        };
        if !m.meets(area) {
            continue;
        }
        if !m.inside(area) {
            return Err(SessionError::invalid("merged_part", format!("cannot paste over part of the merged cells {}: select all of them or unmerge them first", m.a1())));
        }
        if !values_only {
            ops.push(Op::UnmergeCells {
                sheet: sheet.into(),
                range: m.a1(),
            });
        }
    }

    let mut sources = Sources::default();
    // One `set_cells` op per distinct format (in first-seen order).
    let mut groups: Vec<(Option<StyleSpec>, Vec<CellSpec>)> = Vec::new();
    let mut by_key: BTreeMap<String, usize> = BTreeMap::new();
    for c in cells {
        let at = cell_name(c.row, c.col);
        let pasted = c.style.as_ref().filter(|_| !values_only);
        // Plain text (no format, no source cell) keeps the destination's format, as in Excel.
        let keep = values_only || (pasted.is_none() && c.style_from.is_none());
        let class = if keep {
            let xf = s.cell(c.row, c.col).map_or(0, |x| x.style);
            table.num_format(xf).input_class()
        } else if pasted.and_then(|p| p.num_format.as_deref()) == Some("@") {
            InputClass::Text
        } else {
            InputClass::General
        };
        let input = match (c.value.strip_prefix('='), c.from, moved) {
            (Some(f), Some(from), _) if !f.trim().is_empty() => {
                format!("={}", shift_formula(f, from, c.row, c.col))
            }
            // A moved formula keeps pointing at the cells it pointed at, and at the moved ones where they land.
            (Some(f), None, Some((edit, from))) if !f.trim().is_empty() => {
                format!("={}", refs::move_formula(f, edit, from, sheet))
            }
            _ => c.value.clone(),
        };
        let mut opts = table.format_options();
        opts.locale = opts
            .locale
            .with_numbers(c.numbers.unwrap_or(locale.numbers()));
        let (mut spec, mut typed) = cell_spec_from(&at, &input, &opts, class, InputSource::Pasted);
        let raw = c.raw.filter(|n| n.is_finite() && !input.starts_with('='));
        if let Some(raw) = raw.filter(|_| keep && class == InputClass::Text) {
            let text = text_of_number(raw, &input, &opts);
            spec = json!({ "ref": at, "value": text });
        } else if let Some(raw) = raw {
            let read = spec.get("value").and_then(Value::as_f64);
            let value = copied_number(raw, read, &input, opts.locale.numbers());
            spec = json!({ "ref": at, "value": value });
            // The format its text is typed with belongs to that number only.
            typed = typed.filter(|_| read.is_some_and(|r| (r - value).abs() < SAME_NUMBER));
        }
        // A copy of a text takes along the formats inside it.
        let source = c.style_from.as_deref().filter(|_| !keep);
        if let Some((from, row, col)) = source.and_then(|f| sources.cell(wb, f)) {
            // A copy of a plain formula is no typed one. The source may have been written since.
            let copied = c.value.strip_prefix('=');
            let stored = from.cell(row, col).and_then(|x| x.formula);
            if copied.is_some() && stored.as_deref() == copied && !from.holds_array(row, col) {
                spec["plain"] = json!(true);
            }
            spec = with_runs(spec, from.rich_text(row, col), |string, old, new| {
                (old == new).then(|| KeptRuns::whole(string))
            });
        }
        let mut spec: CellSpec =
            serde_json::from_value(spec).map_err(|e| unreadable(e.to_string()))?;
        let style = if keep {
            typed.map(|f| StyleSpec {
                num_format: Some(f),
                ..Default::default()
            })
        } else if let Some(from) = &c.style_from {
            spec.style_from = Some(from.clone());
            None
        } else {
            let mut st = pasted.cloned().unwrap_or_default();
            st.replace = true;
            if st.num_format.is_none() {
                st.num_format = typed;
            }
            Some(st)
        };
        let key = style.as_ref().map(|s| format!("{s:?}")).unwrap_or_default();
        let i = *by_key.entry(key).or_insert_with(|| {
            groups.push((style, Vec::new()));
            groups.len() - 1
        });
        groups[i].1.push(spec);
    }
    for (style, cells) in groups {
        ops.push(Op::SetCells {
            sheet: sheet.into(),
            cells,
            style,
            style_from: None,
        });
    }
    if !values_only {
        for m in merges {
            if !m.inside(area) || (m.first_row == m.last_row && m.first_col == m.last_col) {
                return Err(SessionError::invalid(
                    "merge_outside",
                    format!("merged area {} is outside the pasted cells", m.a1()),
                ));
            }
            ops.push(Op::MergeCells {
                sheet: sheet.into(),
                range: m.a1(),
            });
        }
    }
    Ok(ops)
}

/// The operations of a paste. They belong together: apply them in one call.
pub fn plan_paste(wb: &ViewWorkbook, p: &Paste<'_>) -> Result<PastePlan, SessionError> {
    let area = p.area()?;
    let edit = p.moved()?;
    let cut = p.cut.filter(|_| !p.values_only);
    let mut ops = Vec::new();
    if let Some(c) = cut {
        let to = cell_name(area.first_row, area.first_col);
        ops.push(Op::MoveReferences {
            sheet: c.sheet.clone(),
            range: c.area().a1(),
            to_sheet: p.sheet.into(),
            to,
        });
    }
    let moved = edit.as_ref().zip(cut).map(|(e, c)| (e, c.sheet.as_str()));
    // The engine carries arrays wholly inside the cut itself: their cells are not pasted.
    let carried = match cut {
        Some(c) => carried_arrays(wb, c, &area)?,
        None => Vec::new(),
    };
    let kept: Vec<PasteCell> = p
        .cells
        .iter()
        .filter(|c| !carried.iter().any(|a| a.contains(c.row, c.col)))
        .cloned()
        .collect();
    if !kept.is_empty() {
        ops.extend(paste_ops(
            wb,
            p.sheet,
            &kept,
            p.merges,
            p.values_only,
            &area,
            p.locale,
            moved,
        )?);
    }
    if let Some(cut) = cut {
        ops.extend(cut_ops(wb, cut, p.sheet, &area)?);
    }
    Ok(PastePlan { ops, area })
}

#[cfg(test)]
#[path = "plan_paste_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "plan_paste_spill_tests.rs"]
mod spill_tests;
