//! What a text typed into a cell means: a formula, a number, a date, a text. The rules of a
//! person typing into a grid, for the numbers and dates of their language.

use amba_office::numfmt::{
    read_input, FormatOptions, InputClass, InputSource, Locale, NumberLocale,
};
use amba_office::xlsx::cells::ERROR_VALUES;
use amba_office::xlsx::kept_runs::KeptRuns;
use amba_office::xlsx::style_table::{Font, StyleTable};
use amba_office::xlsx::view::{CellValue, SpillRange, ViewSheet, ViewWorkbook};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::typed_formula::stored_formula;

/// One typed cell, or one put back by an undo. Rows and columns count from 0.
///
/// Start from [`CellEdit::new`] and set the other fields where they are needed: more may come.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[non_exhaustive]
pub struct CellEdit {
    /// The row.
    pub row: u32,
    /// The column.
    pub col: u32,
    /// The text as typed. `=…` is a formula, also with `;` between its arguments, an empty text clears the cell, `'…` is text as it
    /// stands, a number, `TRUE`/`FALSE` or an error value (`#N/A`) is stored as such, a date, time or percentage in the
    /// person's language is stored as its number. Anything else is text.
    pub value: String,
    /// A number format to set with the value, such as the
    /// [`previous_format`](EditedCell::previous_format) of the edit being undone.
    #[serde(default)]
    pub format: Option<String>,
    /// `value` is a formula that was stored plain, put back by an undo
    /// ([`previous_plain`](EditedCell::previous_plain)): it stays plain. A typed one that needs an
    /// array is stored as one.
    #[serde(default)]
    pub plain: bool,
    /// The signs `value` is written with, when they are not those of the batch: a text typed or
    /// undone after the person changed them. [`EditedCell::previous`] is written with them too.
    #[serde(default)]
    pub numbers: Option<NumberLocale>,
    /// `value` was pasted, not typed: it is read as [`PasteCell::value`](crate::plan_paste::PasteCell::value) is.
    #[serde(default)]
    pub pasted: bool,
}

impl CellEdit {
    /// `value` typed into (`row`, `col`).
    pub fn new(row: u32, col: u32, value: impl Into<String>) -> Self {
        Self {
            row,
            col,
            value: value.into(),
            format: None,
            plain: false,
            numbers: None,
            pasted: false,
        }
    }
}

/// A written cell with what was in it before. Typing `previous` back undoes the edit.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct EditedCell {
    /// The row, from 0.
    pub row: u32,
    /// The column, from 0.
    pub col: u32,
    /// What typing the old content would have been.
    pub previous: String,
    /// The text as typed.
    pub value: String,
    /// The cell's number format before, when the edit changed it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub previous_format: Option<String>,
    /// `previous` is a formula that was stored plain: [`CellEdit::plain`] of the edit that puts it back.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub previous_plain: bool,
}

/// Every edit clears a cell that a dynamic array spilled into, and none its first cell. Excel
/// refuses to change a part of an array. Typing a value there is allowed: it blocks the spill.
#[doc(hidden)]
pub fn clears_part_of_spill(spills: &[SpillRange], edits: &[CellEdit]) -> bool {
    let child = |r: u32, c: u32| {
        spills.iter().any(|s| {
            (s.first_row..=s.last_row).contains(&r)
                && (s.first_col..=s.last_col).contains(&c)
                && (r, c) != (s.first_row, s.first_col)
        })
    };
    !spills.is_empty()
        && !edits.is_empty()
        && edits
            .iter()
            .all(|e| e.value.trim().is_empty() && child(e.row, e.col))
}

/// A text cell. One that starts with `=` is marked, so the engine does not take it for a
/// misplaced formula.
fn literal_text(at: &str, text: &str) -> Value {
    if text.starts_with('=') {
        json!({ "ref": at, "value": text, "text": true })
    } else {
        json!({ "ref": at, "value": text })
    }
}

/// The cell of a `set_cells` operation for `input` typed into `at`, whose number format is of
/// `class`, and the number format a `General` cell takes for it.
#[doc(hidden)]
pub fn cell_spec(
    at: &str,
    input: &str,
    opts: &FormatOptions,
    class: InputClass,
) -> (Value, Option<String>) {
    cell_spec_from(at, input, opts, class, InputSource::Typed)
}

/// [`cell_spec`] of an input that is typed or pasted.
pub(crate) fn cell_spec_from(
    at: &str,
    input: &str,
    opts: &FormatOptions,
    class: InputClass,
    source: InputSource,
) -> (Value, Option<String>) {
    if let Some(f) = input.strip_prefix('=').filter(|f| !f.trim().is_empty()) {
        let f = stored_formula(f, opts.locale.decimal());
        return (json!({ "ref": at, "formula": f }), None);
    }
    if input.is_empty() {
        return (json!({ "ref": at, "value": Value::Null }), None);
    }
    if let Some(text) = input.strip_prefix('\'') {
        return (literal_text(at, text), None);
    }
    if class == InputClass::Text {
        return (literal_text(at, input), None);
    }
    let general = class == InputClass::General;
    let t = input.trim();
    if t.eq_ignore_ascii_case("true") || t.eq_ignore_ascii_case("false") {
        return (
            json!({ "ref": at, "value": t.eq_ignore_ascii_case("true") }),
            None,
        );
    }
    // An error value, which a formula knows from its text.
    let error = t.to_ascii_uppercase();
    if ERROR_VALUES.contains(&error.as_str()) {
        return (json!({ "ref": at, "value": error, "error": true }), None);
    }
    match read_input(t, source, opts) {
        // A plain number leaves the cell its format.
        Some(read) => (
            json!({ "ref": at, "value": read.value }),
            Some(read.format).filter(|f| general && f != "General"),
        ),
        None => (json!({ "ref": at, "value": input }), None),
    }
}

/// `spec`, with the formats inside the text of the cell it writes kept: `runs` says how its text comes
/// from the cell's shared string and the text of that. Only for a text that is written as one.
pub(crate) fn with_runs(
    mut spec: Value,
    shown: Option<(u32, &str)>,
    runs: impl FnOnce(u32, &str, &str) -> Option<KeptRuns>,
) -> Value {
    let new = spec.get("value").and_then(Value::as_str);
    let new = new.filter(|_| spec.get("error").is_none());
    let kept = shown
        .zip(new)
        .and_then(|((string, old), new)| runs(string, old, new));
    if let Some(kept) = kept {
        spec["runs"] = json!(kept);
    }
    spec
}

/// What typing `value` back into its cell (style `xf`) reproduces: `=formula`, the text (with
/// `'` when it would read as something else), the number (a date, time or percentage as the
/// editor shows it), `TRUE`/`FALSE`, or "" for an empty cell.
fn input_of(value: &CellValue<'_>, formula: Option<&str>, table: &StyleTable, xf: u32) -> String {
    use CellValue as V;
    if let Some(f) = formula {
        return format!("={f}");
    }
    match value {
        V::Empty => String::new(),
        V::Number(n) => table.edit_text(xf, *n).unwrap_or_else(|| format!("{n}")),
        V::Bool(b) => if *b { "TRUE" } else { "FALSE" }.into(),
        V::Error(s) => s.to_string(),
        V::Text(s) => {
            let class = table.num_format(xf).input_class();
            let reads_as_other = s.starts_with('=') || s.starts_with('\'') || {
                let (spec, _) = cell_spec("A1", s, &table.format_options(), class);
                spec.get("error").is_some() || spec.get("value").is_some_and(|v| !v.is_string())
            };
            if reads_as_other {
                format!("'{s}")
            } else {
                s.to_string()
            }
        }
    }
}

/// The number format a formula typed into a `General` cell takes, as in Excel: that of its
/// first referenced cell, or a date for `TODAY`, `NOW`, `DATE` and `TIME`. `None` keeps
/// `General`.
fn inherited_format(
    wb: &ViewWorkbook,
    here: &ViewSheet,
    table: &StyleTable,
    formula: &str,
) -> Option<String> {
    use crate::formula_format::{first_format_source, FormatSource};
    let (sheet, row, col) = match first_format_source(formula)? {
        FormatSource::DateFn(f) => return f.code(&table.format_options()),
        FormatSource::Cell { sheet, row, col } => (sheet, row, col),
    };
    let xf = match sheet {
        None => here.cell(row, col)?.style,
        Some(name) => {
            let names = wb.sheet_names();
            let index = names.iter().position(|n| *n == name).or_else(|| {
                names
                    .iter()
                    .position(|n| n.to_lowercase() == name.to_lowercase())
            })?;
            wb.sheet_at(index).ok()?.cell(row, col)?.style
        }
    };
    let format = table.num_format(xf);
    matches!(
        format.input_class(),
        InputClass::Number | InputClass::Percent | InputClass::DateTime
    )
    .then(|| format.code().to_string())
}

/// The height that row `row` grows to for `text` with line breaks typed into (`row`, `col`).
/// `None` when it stays: tall enough already, a height set by hand or hidden (Excel keeps
/// both), or the cell is merged (Excel does not size a row to a merged cell).
fn line_break_height(s: &ViewSheet, row: u32, col: u32, text: &str, font: &Font) -> Option<f64> {
    let metas = s.row_metas();
    let meta = metas
        .binary_search_by_key(&row, |m| m.0)
        .ok()
        .map(|i| &metas[i].1);
    if meta.is_some_and(|m| m.custom_height || m.hidden)
        || s.row_hidden(row)
        || s.merges().iter().any(|m| m.contains(row, col))
    {
        return None;
    }
    let need = s.wrapped_height_pt(col, text, font);
    (need > s.row_height(row)).then_some(need)
}

/// What a typed cell changes besides its value: the number format a `General` cell takes, and
/// wrapping turned on for a line break.
#[derive(Debug, Clone, Default, PartialEq)]
struct Look {
    format: Option<String>,
    wrap: bool,
}

/// Typed cells as operations, and what undoes them.
pub(crate) struct Typed {
    /// `set_cells` operations, as JSON: one for the cells that keep their look and one for each
    /// new look.
    pub ops: Vec<Value>,
    /// The heights of the rows (from 1) that line breaks make taller.
    pub grow: std::collections::BTreeMap<u32, f64>,
    /// The written cells.
    pub cells: Vec<EditedCell>,
    /// A line break turned wrapping on or grew a row.
    pub wrapped: bool,
}

/// Reads `edits` as typed into sheet `s` of `wb`.
pub(crate) fn typed(
    wb: &ViewWorkbook,
    s: &ViewSheet,
    sheet: &str,
    edits: &[CellEdit],
    locale: Locale,
) -> Result<Typed, String> {
    let batch = wb.style_table(locale)?;
    let mut out = Typed {
        ops: Vec::new(),
        grow: Default::default(),
        cells: Vec::with_capacity(edits.len()),
        wrapped: false,
    };
    let mut looks: Vec<(Look, Vec<Value>)> = Vec::new();
    for e in edits {
        let cell = s.cell(e.row, e.col);
        let xf = cell.as_ref().map_or(0, |c| c.style);
        let table = match e.numbers {
            Some(n) if n != locale.numbers() => wb.style_table(locale.with_numbers(n))?,
            _ => batch.clone(),
        };
        let opts = table.format_options();
        let class = table.num_format(xf).input_class();
        let previous_plain =
            cell.as_ref().is_some_and(|c| c.formula.is_some()) && !s.holds_array(e.row, e.col);
        let previous = cell
            .map(|c| input_of(&c.value, c.formula.as_deref(), &table, xf))
            .unwrap_or_default();
        let at = amba_office::xlsx::cell_name(e.row, e.col);
        let source = match e.pasted {
            true => InputSource::Pasted,
            false => InputSource::Typed,
        };
        let (mut spec, taken) = cell_spec_from(&at, &e.value, &opts, class, source);
        if e.plain && spec.get("formula").is_some() {
            spec["plain"] = json!(true);
        }
        let spec = with_runs(spec, s.rich_text(e.row, e.col), KeptRuns::edited);
        let taken = taken.or_else(|| {
            let formula = spec.get("formula").and_then(Value::as_str);
            let f = formula.filter(|_| class == InputClass::General && e.format.is_none())?;
            inherited_format(wb, s, &table, f)
        });
        let format = e.format.clone().or(taken);
        // Only a General cell takes a format from what is typed; undo sets General again.
        let previous_format =
            (e.format.is_none() && format.is_some()).then(|| "General".to_string());
        // Text with a line break turns wrapping on and grows its row, as Alt+Enter does.
        let style = table.style(xf);
        let value = spec.get("value").and_then(Value::as_str);
        let broken = value.filter(|t| t.contains('\n'));
        if let Some(h) = broken.and_then(|t| line_break_height(s, e.row, e.col, t, &style.font)) {
            let at = out.grow.entry(e.row + 1).or_insert(0.0);
            *at = at.max(h);
        }
        let look = Look {
            format,
            wrap: broken.is_some() && !style.alignment.wrap,
        };
        out.wrapped |= look.wrap;
        out.cells.push(EditedCell {
            row: e.row,
            col: e.col,
            previous,
            value: e.value.clone(),
            previous_format,
            previous_plain,
        });
        match looks.iter_mut().find(|(l, _)| *l == look) {
            Some((_, cells)) => cells.push(spec),
            None => looks.push((look, vec![spec])),
        }
    }
    out.wrapped |= !out.grow.is_empty();
    out.ops = looks
        .into_iter()
        .map(|(look, cells)| {
            let mut op = json!({ "op": "set_cells", "sheet": sheet, "cells": cells });
            if let Some(f) = look.format {
                op["style"]["num_format"] = json!(f);
            }
            if look.wrap {
                op["style"]["wrap"] = json!(true);
            }
            op
        })
        .collect();
    Ok(out)
}

#[cfg(test)]
#[path = "typed_formula_tests.rs"]
mod typed_formula_tests;

#[cfg(test)]
#[path = "number_signs_tests.rs"]
mod number_signs_tests;

#[cfg(test)]
#[path = "stored_value_tests.rs"]
mod stored_value_tests;

#[cfg(test)]
#[path = "kept_runs_tests.rs"]
mod kept_runs_tests;
