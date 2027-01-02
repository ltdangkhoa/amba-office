//! Fixtures and helpers for engine tests: the synthetic workbooks in `tests/corpus`
//! plus a small workbook built here with every object family the ops touch.

use std::collections::BTreeMap;

use crate::verifier::model_xlsx::{self, Cell, Workbook as Model};
use crate::verifier::package::read_all;
use crate::verifier::refs;
use rust_xlsxwriter::{
    Chart, ChartType, ConditionalFormatCell, ConditionalFormatCellRule, ConditionalFormatFormula,
    DataValidation, DocProperties, ExcelDateTime, Format, Formula, Workbook as Writer,
};
use serde_json::Value;

use crate::edit::{edit_xlsx_bytes, Edited};
use crate::gate::{verify_xlsx_edit, GateReport};
use crate::xlsx::ops::parse_ops;

pub fn corpus(name: &str) -> Vec<u8> {
    crate::host_corpus::fixture(name)
}

/// Data (values, formulas, CF, DV, merge, chart), Summary (cross-sheet formulas),
/// Việt Nam and 日本 (non-ASCII names referencing each other), a defined name.
/// Always the same bytes: the creation time is fixed, so two calls compare equal.
pub fn small_book() -> Vec<u8> {
    let mut wb = Writer::new();
    let created = ExcelDateTime::from_ymd(2026, 1, 1).unwrap();
    wb.set_properties(&DocProperties::new().set_creation_datetime(&created));
    let money = Format::new().set_num_format("#,##0.00");
    let bold = Format::new().set_bold();
    let d = wb.add_worksheet().set_name("Data").unwrap();
    for (c, h) in ["Item", "Qty", "Price", "Amount"].iter().enumerate() {
        d.write_string_with_format(0, c as u16, *h, &bold).unwrap();
    }
    for r in 1..=4u32 {
        d.write_string(r, 0, format!("Item {r}").as_str()).unwrap();
        d.write_number(r, 1, r as f64 * 10.0).unwrap();
        d.write_number_with_format(r, 2, 2.5, &money).unwrap();
        d.write_formula_with_format(r, 3, format!("=B{0}*C{0}", r + 1).as_str(), &money)
            .unwrap();
    }
    d.write_string_with_format(5, 0, "Total", &bold).unwrap();
    d.write_formula_with_format(5, 3, "=SUM(D2:D5)", &money)
        .unwrap();
    d.merge_range(7, 0, 7, 2, "Note", &bold).unwrap();
    d.set_column_width(0, 18).unwrap();
    d.set_column_width(3, 14).unwrap();
    d.add_conditional_format(
        1,
        1,
        4,
        1,
        &ConditionalFormatCell::new()
            .set_rule(ConditionalFormatCellRule::GreaterThan(25))
            .set_format(Format::new().set_bold()),
    )
    .unwrap();
    d.add_data_validation(
        1,
        2,
        4,
        2,
        &DataValidation::new()
            .allow_list_strings(&["2.5", "3"])
            .unwrap(),
    )
    .unwrap();
    let mut chart = Chart::new(ChartType::Column);
    chart
        .add_series()
        .set_categories("Data!$A$2:$A$5")
        .set_values("Data!$D$2:$D$5");
    d.insert_chart(1, 6, &chart).unwrap();
    let s = wb.add_worksheet().set_name("Summary").unwrap();
    s.write_string(0, 0, "Total qty").unwrap();
    s.write_formula(0, 1, "=SUM(Data!B2:B5)").unwrap();
    s.write_string(1, 0, "Amount").unwrap();
    s.write_formula(1, 1, "=Data!D6").unwrap();
    s.write_formula(2, 1, "=Data!B4*2").unwrap();
    let v = wb.add_worksheet().set_name("Việt Nam").unwrap();
    v.write_string(0, 0, "Doanh thu").unwrap();
    v.write_number(0, 1, 1200.0).unwrap();
    let j = wb.add_worksheet().set_name("日本").unwrap();
    j.write_string(0, 0, "売上").unwrap();
    j.write_formula(0, 1, "='Việt Nam'!B1*2").unwrap();
    wb.define_name("Rate", "=Data!$C$2").unwrap();
    wb.define_name("VN_Revenue", "='Việt Nam'!$B$1").unwrap();
    wb.save_to_buffer().unwrap()
}

/// Sheet1 (values, a style, a merge, print titles), Sheet2 (formulas, validation, a
/// conditional format and a chart on Sheet1), Sheet3 (a print area); `Total` names
/// Sheet1's values; Sheet2 is the active tab.
pub fn tabs_book() -> Vec<u8> {
    let mut wb = Writer::new();
    let created = ExcelDateTime::from_ymd(2026, 1, 1).unwrap();
    wb.set_properties(&DocProperties::new().set_creation_datetime(&created));
    let bold = Format::new().set_bold();
    let s1 = wb.add_worksheet().set_name("Sheet1").unwrap();
    for r in 0..3u32 {
        s1.write_number(r, 0, (r + 1) as f64 * 10.0).unwrap();
    }
    s1.write_string_with_format(0, 1, "Head", &bold).unwrap();
    s1.merge_range(0, 2, 0, 3, "Merged", &bold).unwrap();
    s1.set_repeat_rows(0, 0).unwrap();
    let s2 = wb.add_worksheet().set_name("Sheet2").unwrap();
    s2.write_formula(0, 0, "=Sheet1!A1*2").unwrap();
    s2.write_formula(1, 0, "=SUM(Sheet1!A1:A3)").unwrap();
    s2.add_data_validation(
        0,
        1,
        0,
        1,
        &DataValidation::new().allow_list_formula(Formula::new("=Sheet1!$A$1:$A$3")),
    )
    .unwrap();
    s2.add_conditional_format(
        0,
        2,
        2,
        2,
        &ConditionalFormatFormula::new()
            .set_rule("=Sheet1!$A$1>0")
            .set_format(Format::new().set_bold()),
    )
    .unwrap();
    let mut chart = Chart::new(ChartType::Column);
    chart.add_series().set_values("Sheet1!$A$1:$A$3");
    s2.insert_chart(4, 4, &chart).unwrap();
    s2.set_active(true);
    let s3 = wb.add_worksheet().set_name("Sheet3").unwrap();
    s3.write_string(0, 0, "x").unwrap();
    s3.set_print_area(0, 0, 9, 3).unwrap();
    wb.define_name("Total", "=Sheet1!$A$1:$A$3").unwrap();
    wb.save_to_buffer().unwrap()
}

/// Apply an op batch (JSON array) and run the gate; panics with the gate's findings.
pub fn run(input: &[u8], ops: Value) -> (Edited, GateReport) {
    let ops = parse_ops(&ops).unwrap_or_else(|e| panic!("ops: {e}"));
    let edited = edit_xlsx_bytes(input, &ops).unwrap_or_else(|e| panic!("edit: {e}"));
    let gate = verify_xlsx_edit(input, &edited.bytes, &edited.scope);
    assert!(gate.ok, "gate rejected: {:#?}", gate.problems);
    (edited, gate)
}

pub fn try_run(input: &[u8], ops: Value) -> Result<Edited, String> {
    edit_xlsx_bytes(input, &parse_ops(&ops)?)
}

pub fn model(bytes: &[u8]) -> Model {
    model_xlsx::load(&read_all(bytes).unwrap()).unwrap()
}

pub fn cell<'a>(m: &'a Model, sheet: &str, at: &str) -> Option<&'a Cell> {
    let c = refs::parse_cell(at).unwrap();
    m.sheet(sheet)
        .unwrap_or_else(|| panic!("no sheet {sheet}"))
        .cells
        .get(&(c.row, c.col))
}

pub fn formula(m: &Model, sheet: &str, at: &str) -> String {
    cell(m, sheet, at)
        .and_then(|c| c.formula.clone())
        .unwrap_or_else(|| panic!("{sheet}!{at} has no formula"))
}

pub fn value(m: &Model, sheet: &str, at: &str) -> String {
    cell(m, sheet, at)
        .map(|c| c.value.clone())
        .unwrap_or_default()
}

/// The saved value (`<v>`) of a cell in the worksheet part `part`, a formula's too: [`value`] has none
/// for a formula.
pub fn saved_value(bytes: &[u8], part: &str, at: &str) -> String {
    let xml = part_text(bytes, part);
    let cell = xml
        .split("<c ")
        .find(|c| c.starts_with(&format!("r=\"{at}\"")))
        .and_then(|c| c.split("</c>").next())
        .unwrap_or_else(|| panic!("no cell {at}"));
    let v = cell
        .split("<v>")
        .nth(1)
        .and_then(|v| v.split("</v>").next());
    v.unwrap_or_default().to_string()
}

/// The workbook of the test writer with the number of a spreadsheet that calculates. The writer's own
/// says that no formula was calculated, and then an edit calculates all of them.
pub fn as_saved(book: Vec<u8>) -> Vec<u8> {
    with_calc_id(book, "124519", "191029")
}

/// The opposite of [`as_saved`].
pub fn as_written(book: Vec<u8>) -> Vec<u8> {
    with_calc_id(book, "191029", "124519")
}

fn with_calc_id(book: Vec<u8>, from: &str, to: &str) -> Vec<u8> {
    let mut p = crate::verifier::package::Package::open(book).unwrap();
    let xml = p.read_str("xl/workbook.xml").unwrap();
    let id = |n: &str| format!("calcId=\"{n}\"");
    assert!(xml.contains(&id(from)), "{xml}");
    p.write(
        "xl/workbook.xml",
        xml.replace(&id(from), &id(to)).into_bytes(),
    );
    p.save().unwrap()
}

pub fn parts(bytes: &[u8]) -> BTreeMap<String, Vec<u8>> {
    read_all(bytes).unwrap()
}

pub fn part_text(bytes: &[u8], name: &str) -> String {
    String::from_utf8(
        parts(bytes)
            .remove(name)
            .unwrap_or_else(|| panic!("no part {name}")),
    )
    .unwrap()
}

/// Names of parts whose bytes differ between two packages (including added/removed).
pub fn changed_parts(a: &[u8], b: &[u8]) -> Vec<String> {
    let (pa, pb) = (parts(a), parts(b));
    let mut out: Vec<String> = pa
        .iter()
        .filter(|(k, v)| pb.get(*k) != Some(v))
        .map(|(k, _)| k.clone())
        .collect();
    out.extend(pb.keys().filter(|k| !pa.contains_key(*k)).cloned());
    out
}

pub fn part_replaced(bytes: Vec<u8>, part: &str, from: &str, to: &str) -> Vec<u8> {
    let mut package = crate::verifier::package::Package::open(bytes).unwrap();
    let text = String::from_utf8(package.read(part).unwrap()).unwrap();
    assert!(text.contains(from), "{text}");
    package.write(part, text.replace(from, to).into_bytes());
    package.save().unwrap()
}

#[cfg(test)]
mod tests {
    #[test]
    fn small_book_is_the_same_bytes_a_second_later() {
        let first = super::small_book();
        std::thread::sleep(std::time::Duration::from_millis(1100));
        assert_eq!(super::small_book(), first);
    }
}
