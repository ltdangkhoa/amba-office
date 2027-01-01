//! Numbers that are stored as text, which a formula leaves out of a sum: written as the numbers they read
//! as, or noted in the file as meant so, as a spreadsheet offers for the cells it marks.

use std::collections::{BTreeMap, HashSet};

use amba_office::numfmt::{InputClass, Locale};
use amba_office::xlsx::cell_name;
use amba_office::xlsx::ops::{CellSpec, Op, StyleSpec};
use amba_office::xlsx::view::ViewWorkbook;

use crate::cell_area::{MAX_COLS, MAX_ROWS};
use crate::plan_clear::MAX_CLEAR_AREAS;
use crate::plan_sort::sheet_of;
use crate::sheet::unreadable;
use crate::{CellArea, SessionError};

/// Cells one change turns into numbers at most.
pub const MAX_NUMBER_TEXTS: usize = 100_000;

fn check(areas: &[CellArea]) -> Result<(), SessionError> {
    if areas.is_empty() || areas.len() > MAX_CLEAR_AREAS {
        let code = match areas.is_empty() {
            true => "no_cells",
            false => "too_many_cells",
        };
        let message = format!("select 1–{MAX_CLEAR_AREAS} areas");
        return Err(SessionError::invalid(code, message));
    }
    let inside = |a: &CellArea| {
        a.first_row <= a.last_row
            && a.first_col <= a.last_col
            && a.last_row < MAX_ROWS
            && a.last_col < MAX_COLS
    };
    if !areas.iter().all(inside) {
        return Err(SessionError::invalid(
            "outside_sheet",
            "the selection is outside the sheet",
        ));
    }
    Ok(())
}

/// Writes the cells of `areas` whose text reads as a number, by the signs of `locale`, as that number
/// ([`ViewSheet::number_stored_as_text`](amba_office::xlsx::view::ViewSheet::number_stored_as_text) says
/// which they are). A cell in the format of texts (`@`) takes the format of the number, one in `General`
/// the format a typed number gives it (`15%`); any other format stays. Refused with `no_number_texts` when
/// there is none.
pub fn plan_to_numbers(
    wb: &ViewWorkbook,
    sheet: &str,
    areas: &[CellArea],
    locale: Locale,
) -> Result<Vec<Op>, SessionError> {
    check(areas)?;
    let view = sheet_of(wb, sheet)?;
    let table = wb.style_table(locale).map_err(unreadable)?;
    let opts = table.format_options();
    let mut seen = HashSet::new();
    let mut by_format: BTreeMap<Option<String>, Vec<CellSpec>> = BTreeMap::new();
    for a in areas {
        for c in view.cells_in(a.first_row..a.last_row + 1, a.first_col..a.last_col + 1) {
            let Some(number) = view.number_stored_as_text(&c, &opts) else {
                continue;
            };
            // Areas may overlap.
            if !seen.insert((c.row, c.col)) {
                continue;
            }
            if seen.len() > MAX_NUMBER_TEXTS {
                return Err(SessionError::invalid(
                    "too_many_cells",
                    format!("at most {MAX_NUMBER_TEXTS} cells can be turned into numbers at once"),
                ));
            }
            let format = match table.num_format(c.style).input_class() {
                InputClass::Text => Some(number.format),
                InputClass::General => Some(number.format).filter(|f| f != "General"),
                _ => None,
            };
            let mut spec = CellSpec::new(cell_name(c.row, c.col));
            spec.value = Some(number.value.into());
            by_format.entry(format).or_default().push(spec);
        }
    }
    if seen.is_empty() {
        return Err(SessionError::invalid(
            "no_number_texts",
            "no number is stored as text there",
        ));
    }
    let write = |(format, cells): (Option<String>, Vec<CellSpec>)| Op::SetCells {
        sheet: sheet.to_string(),
        cells,
        style: format.map(|f| StyleSpec {
            num_format: Some(f),
            ..StyleSpec::default()
        }),
        style_from: None,
    };
    Ok(by_format.into_iter().map(write).collect())
}

/// Notes in the file that the numbers stored as text in `areas` are meant so: no spreadsheet marks them.
/// Only an `.xlsx` holds that.
pub fn plan_ignore_number_texts(
    wb: &ViewWorkbook,
    sheet: &str,
    areas: &[CellArea],
) -> Result<Vec<Op>, SessionError> {
    check(areas)?;
    sheet_of(wb, sheet)?;
    let ignore = |a: &CellArea| Op::IgnoreNumberText {
        sheet: sheet.to_string(),
        range: match (a.first_row, a.first_col) == (a.last_row, a.last_col) {
            true => cell_name(a.first_row, a.first_col),
            false => a.a1(),
        },
    };
    Ok(areas.iter().map(ignore).collect())
}

#[cfg(test)]
#[path = "plan_number_text_tests.rs"]
mod tests;
