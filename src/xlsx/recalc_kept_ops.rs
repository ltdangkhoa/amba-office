//! Edits after which every formula has the value it had, so that nothing is calculated: a sheet's frozen
//! rows and columns, ignored error marks, hidden columns, hidden rows unless a formula leaves them out, and the name of a sheet or of cells,
//! unless something reads it as a text.

use super::scope::saved_values_hold;
use super::{EResult, Workbook};
use crate::xlsx::ops::Op;
use crate::xlsx::sheets::clean_sheet_name;
use crate::xlsx::WORKBOOK;

/// What a formula calls to read the name of a sheet, or a cell by it.
const BY_NAME: [&str; 4] = ["indirect", "cell(", "sheet(", "formulatext"];

/// Whether no formula has another value after `ops`. To be asked before they are applied.
pub(crate) fn keep_all_values(wb: &mut Workbook, ops: &[Op]) -> EResult<bool> {
    let (mut names, mut rows_hide) = (vec![], false);
    // A name that a formula asked for in vain, and now finds.
    let mut found: Vec<String> = vec![];
    for op in ops {
        match op {
            Op::SetFreeze { .. }
            | Op::IgnoreNumberText { .. }
            | Op::EditConditionalFormats { .. }
            | Op::SetDataValidation { .. } => {}
            // `CELL("width")` is only as new as the last calculation in a spreadsheet too.
            Op::SetLinesHidden { rows, .. } => rows_hide |= rows.is_some(),
            Op::RenameSheet { to, .. } => {
                let name = clean_sheet_name(to);
                // These are written in several ways.
                if name.contains(['\'', '"', '&', '<', '>']) {
                    return Ok(false);
                }
                names.push(name.to_lowercase());
            }
            Op::RenameDefinedName { to, .. } => found.push(to.to_lowercase()),
            _ => return Ok(false),
        }
    }
    // A workbook that was never calculated gets its values with any edit, and one that asks for the
    // time those of the moment.
    if ops.is_empty() || !saved_values_hold(wb)? {
        return Ok(false);
    }
    if wb.clock.is_some() && wb.may_ask_for_time()? {
        return Ok(false);
    }
    if rows_hide && wb.may_read_hidden_rows()? {
        return Ok(false);
    }
    if names.is_empty() && found.is_empty() {
        return Ok(true);
    }
    // A reference to a sheet that was missing finds the one that takes its name.
    let taken: Vec<[String; 2]> = names
        .iter()
        .map(|n| [format!("{n}!"), format!("{n}'!")])
        .collect();
    let mut parts = vec![WORKBOOK.to_string()];
    parts.extend(wb.sheets()?.into_iter().map(|s| s.part));
    for part in parts {
        if part.is_empty() || !wb.has_part(&part) {
            continue;
        }
        if wb.over_part_cap(&part) {
            return Ok(false);
        }
        let raw = wb.pkg.read_uncached(&part)?;
        let Ok(text) = std::str::from_utf8(&raw) else {
            return Ok(false);
        };
        let text = text.to_lowercase();
        let has = |word: &str| text.contains(word);
        if BY_NAME.into_iter().any(has) || taken.iter().flatten().chain(&found).any(|n| has(n)) {
            return Ok(false);
        }
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use rust_xlsxwriter::Workbook as Writer;
    use serde_json::{json, Value};

    use super::*;
    use crate::clock::LocalTime;
    use crate::edit::edit_xlsx_bytes;
    use crate::gate::verify_xlsx_edit;
    use crate::verifier::package::Package;
    use crate::xlsx::ops::parse_ops;
    use crate::xlsx::recalc::recalc_package;

    /// Two sheets, one with a formula over the other and `formula`; with the values a spreadsheet saves.
    fn book(formula: &str) -> Vec<u8> {
        let mut wb = Writer::new();
        let data = wb.add_worksheet().set_name("Data").unwrap();
        data.write_number(0, 0, 4.0).unwrap();
        let sum = wb.add_worksheet().set_name("Sum").unwrap();
        sum.write_formula(0, 0, "=Data!A1*2").unwrap();
        sum.write_formula(1, 0, formula).unwrap();
        let bytes = recalc_package(wb.save_to_buffer().unwrap()).unwrap().0;
        let mut p = Package::open(bytes).unwrap();
        let xml = p.read_str("xl/workbook.xml").unwrap();
        let xml = xml.replace("calcId=\"124519\"", "calcId=\"191029\"");
        p.write("xl/workbook.xml", xml.into_bytes());
        p.save().unwrap()
    }

    fn keeps(book: &[u8], ops: Value, clock: Option<LocalTime>) -> bool {
        let mut wb = Workbook::open(book.to_vec()).unwrap();
        wb.set_clock(clock);
        keep_all_values(&mut wb, &parse_ops(&ops).unwrap()).unwrap()
    }

    fn rename(to: &str) -> Value {
        json!([{ "op": "rename_sheet", "from": "Data", "to": to }])
    }

    #[test]
    fn freezing_and_renaming_calculate_nothing() {
        let plain = book("=A1+1");
        let freeze = json!([{ "op": "set_freeze", "sheet": "Data", "rows": 1, "cols": 0 }]);
        for ops in [freeze, rename("Other")] {
            assert!(keeps(&plain, ops.clone(), None), "{ops}");
            let e = edit_xlsx_bytes(&plain, &parse_ops(&ops).unwrap()).unwrap();
            assert_eq!(e.recalc.evaluated, 0, "{ops}");
            let gate = verify_xlsx_edit(&plain, &e.bytes, &e.scope);
            assert!(gate.ok, "{:?}", gate.problems);
            // Calculated all the same, every formula has the value that was kept.
            assert_eq!(recalc_package(e.bytes).unwrap().1.updated, 0, "{ops}");
        }
        let both = json!([{ "op": "rename_sheet", "from": "Data", "to": "Other" },
            { "op": "set_cells", "sheet": "Other", "cells": [{ "ref": "A1", "value": 5 }] }]);
        assert!(!keeps(&plain, both, None));
    }

    #[test]
    fn a_name_that_is_read_as_a_text_is_calculated() {
        for formula in [
            "=INDIRECT(\"Data!A1\")",
            "=CELL(\"address\",Data!A1)",
            "=IFERROR(Other!A1,0)",
            "=IFERROR('Tháng 1'!A1,0)",
        ] {
            let to = if formula.contains("Tháng") {
                "THÁNG 1"
            } else {
                "OTHER"
            };
            assert!(!keeps(&book(formula), rename(to), None), "{formula}");
        }
        let e = edit_xlsx_bytes(
            &book("=INDIRECT(\"Other!A1\")"),
            &parse_ops(&rename("Other")).unwrap(),
        );
        assert!(e.unwrap().recalc.evaluated > 0);
    }

    #[test]
    fn a_workbook_that_asks_for_the_time_is_calculated() {
        let now = LocalTime::new(2026, 12, 29, 8, 0, 0);
        assert!(keeps(&book("=A1+1"), rename("Other"), now));
        assert!(!keeps(&book("=TODAY()"), rename("Other"), now));
    }
}
