//! Defined names in every calculation of a formula, on synthetic workbooks. Expected numbers are
//! worked out by hand.

use rust_xlsxwriter::{Formula, Table, TableColumn, Workbook as Writer};
use serde_json::json;

use super::*;
use crate::xlsx::recalc::recalc_package;
use crate::xlsx::test_support::*;
use crate::xlsx::view::{CellValue, ViewWorkbook};

/// Sheet `Inputs`: B2 is 0.1, B3:B5 are 1, 2, 3, C3:C5 are north, south, north. Sheet `Report` has
/// `formulas` in A1, A2, … with the saved value 777, `Other` reads Report!A1 in A1 (777 too).
fn book(names: &[(&str, &str)], formulas: &[&str]) -> Vec<u8> {
    let mut wb = Writer::new();
    let s = wb.add_worksheet().set_name("Inputs").unwrap();
    s.write_number(1, 1, 0.1).unwrap();
    for (r, text) in ["north", "south", "north"].iter().enumerate() {
        let r = r as u32;
        s.write_number(r + 2, 1, f64::from(r + 1)).unwrap();
        s.write_string(r + 2, 2, *text).unwrap();
    }
    let s = wb.add_worksheet().set_name("Report").unwrap();
    for (r, f) in formulas.iter().enumerate() {
        let f = Formula::new(*f).set_result("777");
        s.write_formula(r as u32, 0, f).unwrap();
    }
    let s = wb.add_worksheet().set_name("Other").unwrap();
    s.write_formula(0, 0, Formula::new("Report!A1").set_result("777"))
        .unwrap();
    for (name, text) in names {
        wb.define_name(*name, text).unwrap();
    }
    wb.save_to_buffer().unwrap()
}

fn report(bytes: &[u8], at: &str) -> String {
    saved_value(bytes, "xl/worksheets/sheet2.xml", at)
}

/// The saved value of a formula on `Report` after the whole workbook was calculated.
fn calculated(names: &[(&str, &str)], formula: &str) -> String {
    let (bytes, _) = recalc_package(book(names, &[formula])).unwrap();
    report(&bytes, "A1")
}

/// Whether the cell `at` of `Report` is marked: its value may be out of date.
fn marked(bytes: &[u8], at: &str) -> bool {
    let at = crate::verifier::refs::parse_cell(at).unwrap();
    let wb = ViewWorkbook::from_bytes(bytes.to_vec()).unwrap();
    let sheet = wb.sheet("Report").unwrap();
    sheet.is_outdated(at.row, at.col)
}

const RATE: (&str, &str) = ("Rate", "=Inputs!$B$2");

#[test]
fn a_name_is_calculated_as_what_it_stands_for() {
    for (text, formula, expected) in [
        ("=Inputs!$B$2", "=Rate*20", "2"),
        ("=Inputs!$B$3:$B$5", "=SUM(Rate)", "6"),
        (
            "=Inputs!$B$3:$B$5",
            "=SUMIF(Inputs!C3:C5,\"north\",Rate)",
            "4",
        ),
        (
            "=Inputs!$C$3:$C$5",
            "=SUMIF(Rate,\"north\",Inputs!B3:B5)",
            "4",
        ),
        ("=Inputs!$B:$B", "=MAX(Rate)", "3"),
        ("=0.08", "=1000*Rate", "80"),
        ("=8%", "=1000*Rate", "80"),
        ("=1E+3", "=Rate+1", "1001"),
        ("=\"a \"\"b\"\"\"", "=LEN(Rate)", "5"),
        ("=TRUE", "=IF(Rate,3,4)", "3"),
    ] {
        assert_eq!(
            calculated(&[("Rate", text)], formula),
            expected,
            "{text} {formula}"
        );
    }
}

#[test]
fn a_number_is_read_as_a_whole() {
    let names = [("Rate", "=-1")];
    for (formula, expected) in [
        ("=2^Rate", "0.5"),
        ("=-Rate", "1"),
        ("=Rate^2", "1"),
        ("=5-Rate", "6"),
        ("=SUM(Rate,3)", "2"),
    ] {
        assert_eq!(calculated(&names, formula), expected, "{formula}");
    }
}

#[test]
fn upper_and_lower_case_count_as_equal() {
    assert_eq!(calculated(&[RATE], "=rAtE*20"), "2");
    assert_eq!(calculated(&[("Tỷ_Lệ", "=Inputs!$B$2")], "=tỷ_lệ*20"), "2");
}

#[test]
fn a_name_of_the_sheet_goes_before_one_of_the_workbook() {
    let names = [
        ("Rate", "=5"),
        ("Report!Rate", "=7"),
        ("Inputs!Rate", "=Inputs!$B$2"),
    ];
    assert_eq!(calculated(&names, "=Rate*2"), "14");
    assert_eq!(calculated(&names, "=Inputs!Rate*20"), "2");
    assert_eq!(calculated(&names, "='Inputs'!Rate*20"), "2");
    // Without one of its own the sheet reads the workbook's.
    assert_eq!(calculated(&names[..1], "=Rate*2"), "10");
    // One that is not resolved still hides it.
    let names = [("Rate", "=5"), ("Report!Rate", "=Inputs!B2")];
    assert_eq!(calculated(&names, "=Rate*2"), "777");
    // A name of another sheet is not this sheet's, and `Other!Rate` is none.
    let names = [("Inputs!Rate", "=5")];
    assert_eq!(calculated(&names, "=Rate*2"), "777");
    assert_eq!(calculated(&names, "=Other!Rate*2"), "777");
}

#[test]
fn a_relative_reference_is_not_calculated() {
    for text in [
        "=Inputs!B2",
        "=Inputs!$B2",
        "=Inputs!B$2",
        "=Inputs!$B$2:B5",
        "=Inputs!B:B",
    ] {
        assert_eq!(calculated(&[("Rate", text)], "=SUM(Rate)"), "777", "{text}");
    }
}

#[test]
fn what_is_not_resolved_keeps_the_saved_value_and_is_marked() {
    for text in [
        "=#REF!",
        "=Inputs!#REF!",
        "=Inputs!$B$2,Inputs!$B$4",
        "=[1]Sheet1!$B$2",
        "='[Other.xlsx]Inputs'!$B$2",
        "=Missing!$B$2",
        "=Inputs!$2:$4",
        "=Inputs!$B$2*2",
        "=Second",
        "=$B$2",
    ] {
        let names = [("Rate", text), ("Second", "=Inputs!$B$2")];
        let (bytes, _) = recalc_package(book(&names, &["=Rate*2", "=Second*20"])).unwrap();
        assert_eq!(report(&bytes, "A1"), "777", "{text}");
        assert_eq!(report(&bytes, "A2"), "2", "{text}");
        assert!(marked(&bytes, "A1") && !marked(&bytes, "A2"), "{text}");
    }
}

#[test]
fn only_a_name_is_taken_for_one() {
    let sheets = ["Inputs".to_string(), "It's".to_string()];
    let names = Names::new(
        [
            ("Rate", None, "Inputs!$B$2"),
            ("Sum", None, "5"),
            ("Tax2024", None, "6"),
            ("Start", None, "Inputs!$B$2"),
            ("End", None, "Inputs!$B$5"),
            ("Here", None, "'It''s'!$A$1"),
        ],
        &sheets,
        &[],
        false,
    );
    for (formula, expected) in [
        // In a text, a sheet's name, a table, a function, another file.
        ("\"Rate\"&Rate", "\"Rate\"&'Inputs'!$B$2"),
        ("\"\"\"Rate\"&A1", "\"\"\"Rate\"&A1"),
        ("Rate!A1+'Rate'!A1", "Rate!A1+'Rate'!A1"),
        (
            "Rate[Rate]+Sales[[Rate]:[Sum]]",
            "Rate[Rate]+Sales[[Rate]:[Sum]]",
        ),
        ("Rate(1)+Rate (1)", "Rate(1)+Rate (1)"),
        ("[1]Sheet1!Rate+[1]!Rate", "[1]Sheet1!Rate+[1]!Rate"),
        ("'[1]My sheet'!Rate", "'[1]My sheet'!Rate"),
        ("Sum(A1)*sum", "Sum(A1)*5"),
        // This is a cell.
        ("Tax2024+1", "Tax2024+1"),
        ("Rates+MyRate+Rate.1+_Rate", "Rates+MyRate+Rate.1+_Rate"),
        // Beside a colon or before the sign of a spill, and over several sheets.
        ("SUM(Start:End)", "SUM(Start:End)"),
        ("SUM(A1 : End)+Rate", "SUM(A1 : End)+'Inputs'!$B$2"),
        ("Rate#", "Rate#"),
        ("SUM(Jan:Dec!Rate)", "SUM(Jan:Dec!Rate)"),
        // Its variable may be called like a name.
        ("_xlfn.LET(Rate,2,Rate*3)", "(2*3)"),
        ("LET(x,Rate,x*3)", "('Inputs'!$B$2*3)"),
        ("LAMBDA(Rate,Rate*3)(2)", "LAMBDA(Rate,Rate*3)(2)"),
        ("1.5E-3*Rate%+#N/A", "1.5E-3*'Inputs'!$B$2%+#N/A"),
        ("Here+Rate", "'It''s'!$A$1+'Inputs'!$B$2"),
    ] {
        assert_eq!(names.resolve(formula, "Inputs"), expected, "{formula}");
    }
    assert!(matches!(
        Names::default().resolve("Rate", "Inputs"),
        Cow::Borrowed("Rate")
    ));
}

#[test]
fn a_range_between_two_names_is_not_half_calculated() {
    let names = [("Start", "=Inputs!$B$3"), ("End", "=Inputs!$B$5")];
    assert_eq!(calculated(&names, "=SUM(Start:End)"), "777");
    assert_eq!(calculated(&names, "=SUM(Inputs!B3:End)"), "777");
}

#[test]
fn the_cell_behind_a_name_reaches_the_formulas_of_other_sheets() {
    let input = book(&[RATE], &["=Rate*20", "=PROB(Rate,Inputs!B3:B5)"]);
    let edit =
        json!([{"op": "set_cells", "sheet": "Inputs", "cells": [{"ref": "B2", "value": 0.5}]}]);
    let (out, _) = run(&input, edit.clone());
    assert_eq!(report(&out.bytes, "A1"), "10");
    assert_eq!(
        saved_value(&out.bytes, "xl/worksheets/sheet3.xml", "A1"),
        "10",
        "what reads that formula follows"
    );
    // One that cannot be calculated keeps its value and says so.
    assert_eq!(report(&out.bytes, "A2"), "777");
    assert!(!marked(&out.bytes, "A1") && marked(&out.bytes, "A2"));
    // The mark goes through a name as well.
    let through = book(&[("Rate", "=Report!$A$2")], &["=Rate*20", "=PROB(1,A3:A4)"]);
    let (out, _) = run(&through, edit.clone());
    assert!(marked(&out.bytes, "A1") && marked(&out.bytes, "A2"));

    // The splice leaves the edit to this way, or gives the same.
    let ops = crate::xlsx::ops::parse_ops(&edit).unwrap();
    if let Some(fast) = crate::xlsx::cell_patch::edit_cells_fast(&input, &ops).unwrap() {
        assert_eq!(report(&fast.bytes, "A1"), "10");
    }
}

fn set_name(text: &str) -> serde_json::Value {
    json!([{"op": "set_defined_name", "name": "RATE", "refers_to": text}])
}

#[test]
fn a_changed_name_is_calculated_and_changed_back_again() {
    let (before, _) = recalc_package(book(&[RATE], &["=Rate*20", "=1+1"])).unwrap();
    assert_eq!(report(&before, "A1"), "2");
    let (out, _) = run(&before, set_name("=Inputs!$B$5"));
    assert_eq!(report(&out.bytes, "A1"), "60");
    assert_eq!(
        saved_value(&out.bytes, "xl/worksheets/sheet3.xml", "A1"),
        "60"
    );
    assert!(!marked(&out.bytes, "A1"));
    let (back, _) = run(&out.bytes, set_name("=Inputs!$B$2"));
    for part in ["xl/worksheets/sheet2.xml", "xl/worksheets/sheet3.xml"] {
        assert_eq!(part_text(&back.bytes, part), part_text(&before, part));
    }
    // Now a formula: the value stays and is marked.
    let (out, _) = run(&before, set_name("=Inputs!$B$5*2"));
    assert_eq!(report(&out.bytes, "A1"), "2");
    assert!(marked(&out.bytes, "A1"));
}

#[test]
fn a_deleted_name_leaves_the_value_and_a_mark() {
    let before = book(&[RATE], &["=Rate*20", "=1+1"]);
    let (out, _) = run(
        &before,
        json!([{"op": "delete_defined_name", "name": "Rate"}]),
    );
    assert_eq!(report(&out.bytes, "A1"), "777");
    let xml = part_text(&out.bytes, "xl/worksheets/sheet2.xml");
    assert!(!xml.contains("#NAME?") && xml.contains("Rate*20"));
    assert!(marked(&out.bytes, "A1") && !marked(&out.bytes, "A2"));
}

#[test]
fn a_name_no_formula_reads_calculates_nothing() {
    let before = book(&[RATE], &["=1+1"]);
    let (out, _) = run(&before, set_name("=Inputs!$B$5"));
    assert_eq!(out.recalc.evaluated, 0);
    assert_eq!(report(&out.bytes, "A1"), "777");
    assert!(asks_to_be_calculated(&out.bytes));
}

fn asks_to_be_calculated(bytes: &[u8]) -> bool {
    part_text(bytes, "xl/workbook.xml").contains(r#"fullCalcOnLoad="1""#)
}

/// `INDIRECT` finds the name by its text.
#[test]
fn indirect_reads_the_cells_of_a_name() {
    let names = [
        RATE,
        ("North_1", "=Inputs!$B$3:$B$5"),
        ("All", "=Inputs!$B:$B"),
        ("Inputs!Mine", "=Inputs!$B$5"),
        ("Fixed", "=0.5"),
        ("Moving", "=OFFSET(Inputs!$B$3,0,0,2,1)"),
    ];
    for (formula, expected) in [
        ("=INDIRECT(\"rate\")*20", "2"),
        ("=SUM(INDIRECT(\"North_\"&1))", "6"),
        ("=MAX(INDIRECT(\"All\"))", "3"),
        ("=SUM(OFFSET(INDIRECT(\"North_1\"),1,0,2))", "5"),
        ("=INDIRECT(\"Inputs!Mine\")", "3"),
        // Not a name here, no cells, or a formula: the saved value stays.
        ("=INDIRECT(\"Mine\")", "777"),
        ("=INDIRECT(\"Fixed\")", "777"),
        ("=SUM(INDIRECT(\"Moving\"))", "777"),
        ("=INDIRECT(\"Nothing\")", "777"),
        ("=INDIRECT(\"Rate+1\")", "777"),
    ] {
        assert_eq!(calculated(&names, formula), expected, "{formula}");
    }
    // Another place for the name, and another value there.
    let before = book(&[RATE], &["=INDIRECT(\"Rate\")*20"]);
    let (moved, _) = run(&before, set_name("=Inputs!$B$5"));
    assert_eq!(report(&moved.bytes, "A1"), "60");
    let set = json!([{"op": "set_cells", "sheet": "Inputs", "cells": [{"ref": "B5", "value": 4}]}]);
    let (edited, _) = run(&moved.bytes, set);
    assert_eq!(report(&edited.bytes, "A1"), "80");
}

/// A formula reaches the name through another one, a variable or a text. It keeps its value, is
/// marked with what reads it, and a spreadsheet calculates it on opening.
#[test]
fn a_changed_name_behind_another_one_leaves_a_mark() {
    let names = [RATE, ("Total", "=Inputs!$B$3*Rate")];
    let formulas = [
        "=Total+1",
        "=LAMBDA(x,x*2)(Rate)",
        "=INDIRECT(\"Rate\")",
        "=A1*2",
        "=1+1",
    ];
    let before = part_replaced(
        book(&names, &formulas),
        "xl/workbook.xml",
        r#" fullCalcOnLoad="1""#,
        "",
    );
    assert!(!asks_to_be_calculated(&before) && !marked(&before, "A1"));
    let delete = json!([{"op": "delete_defined_name", "name": "Rate"}]);
    for ops in [set_name("=0.2"), delete] {
        let (out, _) = run(&before, ops);
        assert!(asks_to_be_calculated(&out.bytes));
        for at in ["A1", "A2", "A3", "A4"] {
            assert_eq!(report(&out.bytes, at), "777", "{at}");
            assert!(marked(&out.bytes, at), "{at}");
        }
        assert!(!marked(&out.bytes, "A5"));
    }
}

/// `Inputs!Rate` stands for a cell of the sheet that is edited: not for the splice.
#[test]
fn a_name_of_another_sheet_is_followed_by_an_edit_of_one_cell() {
    let names = [("Inputs!Rate", "=Other!$B$2")];
    let before = book(&names, &["=Inputs!Rate*2"]);
    let ops = json!([{"op": "set_cells", "sheet": "Other", "cells": [{"ref": "B2", "value": 4}]}]);
    let (out, _) = run(&before, ops.clone());
    assert_eq!(report(&out.bytes, "A1"), "8");
    let ops = crate::xlsx::ops::parse_ops(&ops).unwrap();
    let fast = crate::xlsx::cell_patch::edit_cells_fast(&before, &ops).unwrap();
    assert!(fast.is_none());
}

/// A name for a range where one value is needed: the cell of the own row, and a mark where there is
/// none, or where a total of what is calculated from the range has two readings.
#[test]
fn a_name_for_a_range_is_the_cell_of_the_own_row_in_a_plain_formula() {
    let names = [("Qtys", "=Inputs!$B$2:$B$4")];
    let formulas = [
        "=Qtys*20",
        "=Qtys*20",
        "=SUM(Qtys*20)",
        "=SUM(Qtys)*20",
        "=A1+1",
    ];
    let (bytes, _) = recalc_package(book(&names, &formulas)).unwrap();
    // B2 is 0.1, B3 is 1, B4 is 2. Row 1 is beside no cell of the range.
    let values = ["A1", "A2", "A3", "A4", "A5"].map(|at| report(&bytes, at));
    assert_eq!(values, ["777", "2", "777", "62", "777"]);
    let marks = ["A1", "A2", "A3", "A4", "A5"].map(|at| marked(&bytes, at));
    assert_eq!(marks, [true, false, true, false, true]);
}

fn part_replaced(bytes: Vec<u8>, part: &str, from: &str, to: &str) -> Vec<u8> {
    let mut package = crate::verifier::package::Package::open(bytes).unwrap();
    let text = String::from_utf8(package.read(part).unwrap()).unwrap();
    assert!(text.contains(from), "{text}");
    package.write(part, text.replace(from, to).into_bytes());
    package.save().unwrap()
}

#[test]
fn the_name_is_read_as_it_is_after_the_edit() {
    let before = book(&[RATE], &["=Rate*20"]);
    let (out, _) = run(
        &before,
        json!([
            {"op": "insert_rows", "sheet": "Inputs", "before": 1, "count": 2},
            {"op": "set_cells", "sheet": "Inputs", "cells": [{"ref": "B4", "value": 0.5}]}
        ]),
    );
    assert_eq!(report(&out.bytes, "A1"), "10", "B2 is B4 now");
    let (out, _) = run(
        &before,
        json!([
            {"op": "rename_sheet", "from": "Inputs", "to": "It's new"},
            {"op": "set_cells", "sheet": "It's new", "cells": [{"ref": "B2", "value": 0.5}]}
        ]),
    );
    assert_eq!(report(&out.bytes, "A1"), "10");
}

#[test]
fn a_deleted_sheet_behind_a_name_leaves_the_value_and_a_mark() {
    let before = book(&[RATE], &["=Rate*20", "=1+1"]);
    let ops = json!([{"op": "delete_sheet", "name": "Inputs", "allow_ref_errors": true}]);
    let (out, _) = run(&before, ops);
    assert_eq!(report(&out.bytes, "A1"), "777");
    assert!(marked(&out.bytes, "A1") && !marked(&out.bytes, "A2"));
}

#[test]
fn a_formula_without_a_saved_value_is_shown_calculated() {
    let bytes = book(&[RATE, ("Bad", "=Inputs!B2")], &["=Rate*20", "=Bad*20"]);
    let mut package = crate::verifier::package::Package::open(bytes).unwrap();
    let part = "xl/worksheets/sheet2.xml";
    let xml = String::from_utf8(package.read(part).unwrap()).unwrap();
    package.write(part, xml.replace("<v>777</v>", "").into_bytes());
    let wb = ViewWorkbook::from_bytes(package.save().unwrap()).unwrap();
    let sheet = wb.sheet("Report").unwrap();
    assert_eq!(sheet.cell(0, 0).unwrap().value, CellValue::Number(2.0));
    assert!(sheet.computed_cell(0, 0).unwrap().note.is_none());
    assert!(sheet.computed_cell(1, 0).unwrap().note.is_some());
}

/// Sheet `Report` as in [`book`], and sheet `Data` with the table `Sales` in A1:B4: Item, and Qty with
/// 1, 2 and 3. B3 holds the formula `second` when there is one, with the saved value 2.
fn table_book(names: &[(&str, &str)], formulas: &[&str], second: Option<&str>) -> Vec<u8> {
    let mut wb = Writer::new();
    let s = wb.add_worksheet().set_name("Report").unwrap();
    for (r, f) in formulas.iter().enumerate() {
        let f = Formula::new(*f).set_result("777");
        s.write_formula(r as u32, 0, f).unwrap();
    }
    let s = wb.add_worksheet().set_name("Data").unwrap();
    let columns = [
        TableColumn::new().set_header("Item"),
        TableColumn::new().set_header("Qty"),
    ];
    let table = Table::new().set_name("Sales").set_columns(&columns);
    s.add_table(0, 0, 3, 1, &table).unwrap();
    for r in 1..4u32 {
        s.write_string(r, 0, format!("item {r}")).unwrap();
        s.write_number(r, 1, f64::from(r)).unwrap();
    }
    if let Some(f) = second {
        let f = Formula::new(f).set_result("2");
        s.write_formula(2, 1, f).unwrap();
    }
    for (name, text) in names {
        wb.define_name(*name, text).unwrap();
    }
    wb.save_to_buffer().unwrap()
}

const FIRST: &str = "xl/worksheets/sheet1.xml";
const QTYS: (&str, &str) = ("Qtys", "=Sales[Qty]");

#[test]
fn a_name_for_a_part_of_a_table_is_calculated() {
    let calculated = |text: &str, formula: &str| {
        let bytes = table_book(&[("Part", text)], &[formula], None);
        let (bytes, _) = recalc_package(bytes).unwrap();
        saved_value(&bytes, FIRST, "A1")
    };
    for (text, formula, expected) in [
        ("=Sales[Qty]", "=SUM(Part)", "6"),
        ("=sales[qty]", "=SUM(Part)", "6"),
        ("=Sales[[#All],[Qty]]", "=ROWS(Part)", "4"),
        ("=Sales[[Item]:[Qty]]", "=SUM(Part)", "6"),
        ("=Sales[]", "=SUM(Part)", "6"),
        ("=Sales[[#Headers],[Qty]]", "=LEN(Part)", "3"),
        // Not a part with a fixed place, or not there.
        ("=Sales[@Qty]", "=SUM(Part)", "777"),
        ("=Sales[[#This Row],[Qty]]", "=SUM(Part)", "777"),
        ("=Sales[Gone]", "=SUM(Part)", "777"),
        ("=Gone[Qty]", "=SUM(Part)", "777"),
        ("=Sales[Qty],Sales[Item]", "=SUM(Part)", "777"),
        ("=SUM(Sales[Qty])", "=Part+0", "777"),
        ("=[1]!Sales[Qty]", "=SUM(Part)", "777"),
    ] {
        assert_eq!(calculated(text, formula), expected, "{text} {formula}");
    }
}

#[test]
fn a_change_in_the_table_reaches_what_reads_the_name() {
    let input = table_book(&[QTYS], &["=SUM(Qtys)"], None);
    let (out, _) = run(
        &input,
        json!([{"op": "set_cells", "sheet": "Data", "cells": [{"ref": "B2", "value": 11}]}]),
    );
    assert_eq!(saved_value(&out.bytes, FIRST, "A1"), "16");
    assert!(!marked(&out.bytes, "A1"));
    // A new row belongs to the table, and so to the name.
    let (out, _) = run(
        &input,
        json!([
            {"op": "add_table_row", "table": "Sales"},
            {"op": "set_cells", "sheet": "Data", "cells": [{"ref": "B5", "value": 4}]}
        ]),
    );
    assert_eq!(saved_value(&out.bytes, FIRST, "A1"), "10");
    // As a plain range the name stands for the same cells.
    let (out, _) = run(
        &input,
        json!([
            {"op": "convert_table_to_range", "table": "Sales"},
            {"op": "set_cells", "sheet": "Data", "cells": [{"ref": "B2", "value": 11}]}
        ]),
    );
    assert_eq!(saved_value(&out.bytes, FIRST, "A1"), "16");
}

#[test]
fn a_mark_goes_through_the_name_and_the_table() {
    let input = table_book(&[QTYS], &["=SUM(Qtys)", "=1+1"], Some("=PROB(1,A2:A4)"));
    let (out, _) = run(
        &input,
        json!([{"op": "set_cells", "sheet": "Data", "cells": [{"ref": "B2", "value": 11}]}]),
    );
    assert_eq!(
        saved_value(&out.bytes, FIRST, "A1"),
        "777",
        "what reads a value that cannot be calculated keeps its own"
    );
    assert!(marked(&out.bytes, "A1") && !marked(&out.bytes, "A2"));
}

#[test]
fn a_deleted_column_behind_a_name_leaves_the_value_and_a_mark() {
    let input = table_book(&[QTYS], &["=SUM(Qtys)"], None);
    let ops = json!([
        {"op": "delete_table_columns", "table": "Sales", "range": "B1", "allow_ref_errors": true}
    ]);
    let (out, _) = run(&input, ops);
    assert_eq!(saved_value(&out.bytes, FIRST, "A1"), "777");
    assert!(marked(&out.bytes, "A1"));
}

#[test]
fn a_name_for_a_table_of_another_sheet_is_shown_calculated() {
    let bytes = table_book(&[QTYS], &["=SUM(Qtys)"], None);
    let mut package = crate::verifier::package::Package::open(bytes).unwrap();
    let xml = String::from_utf8(package.read(FIRST).unwrap()).unwrap();
    package.write(FIRST, xml.replace("<v>777</v>", "").into_bytes());
    let wb = ViewWorkbook::from_bytes(package.save().unwrap()).unwrap();
    let sheet = wb.sheet("Report").unwrap();
    assert_eq!(sheet.cell(0, 0).unwrap().value, CellValue::Number(6.0));
    assert!(sheet.computed_cell(0, 0).unwrap().note.is_none());
}

#[test]
fn a_table_of_another_sheet_is_followed_without_a_name() {
    let direct = ["=SUM(Sales[Qty])", "=1+1", "=SUM(Sales[Gone])"];
    let change =
        json!([{"op": "set_cells", "sheet": "Data", "cells": [{"ref": "B2", "value": 11}]}]);
    let input = table_book(&[], &direct, None);
    let (out, _) = run(&input, change.clone());
    assert_eq!(saved_value(&out.bytes, FIRST, "A1"), "16");
    assert!(!marked(&out.bytes, "A1") && !marked(&out.bytes, "A2"));
    assert!(marked(&out.bytes, "A3"), "a column that is not there");
    let row = json!([
        {"op": "add_table_row", "table": "Sales"},
        {"op": "set_cells", "sheet": "Data", "cells": [{"ref": "B5", "value": 4}]}
    ]);
    let (out, _) = run(&input, row);
    assert_eq!(saved_value(&out.bytes, FIRST, "A1"), "10");
    // A formula of the column that cannot be calculated.
    let (out, _) = run(&table_book(&[], &direct, Some("=PROB(1,A2:A4)")), change);
    assert_eq!(saved_value(&out.bytes, FIRST, "A1"), "777", "it is kept");
    assert!(marked(&out.bytes, "A1") && !marked(&out.bytes, "A2"));
}

#[test]
fn a_view_after_an_edit_follows_the_table_as_it_is_now() {
    let input = table_book(&[], &["=SUM(Sales[Qty])"], None);
    let path = std::env::temp_dir().join(format!("amba-table-marks-{}.xlsx", std::process::id()));
    let (before, _) = recalc_package(input).unwrap();
    std::fs::write(&path, &before).unwrap();
    let wb = ViewWorkbook::open(&path).unwrap();
    assert!(!wb.sheet("Report").unwrap().is_outdated(0, 0));
    // The new last row holds a formula that cannot be calculated.
    let (out, _) = run(
        &before,
        json!([
            {"op": "add_table_row", "table": "Sales"},
            {"op": "set_cells", "sheet": "Data", "cells": [{"ref": "B5", "formula": "=PROB(1,A2:A4)"}]}
        ]),
    );
    std::fs::write(&path, &out.bytes).unwrap();
    let after = wb.with_sheet_cells_at(&path, 1).unwrap();
    assert!(after.sheet("Report").unwrap().is_outdated(0, 0));
    drop((wb, after));
    std::fs::remove_file(&path).unwrap();
}

#[test]
fn a_formula_on_a_table_of_another_sheet_is_shown_calculated() {
    let bytes = table_book(&[], &["=SUM(Sales[Qty])", "=SUM(Sales[Gone])"], None);
    let mut package = crate::verifier::package::Package::open(bytes).unwrap();
    let xml = String::from_utf8(package.read(FIRST).unwrap()).unwrap();
    package.write(FIRST, xml.replace("<v>777</v>", "").into_bytes());
    let wb = ViewWorkbook::from_bytes(package.save().unwrap()).unwrap();
    let sheet = wb.sheet("Report").unwrap();
    assert_eq!(sheet.cell(0, 0).unwrap().value, CellValue::Number(6.0));
    assert!(sheet.computed_cell(1, 0).unwrap().note.is_some());
}

#[test]
fn a_name_in_a_let_is_followed() {
    let names = [RATE];
    assert_eq!(calculated(&names, "=LET(x,Rate,x*20)"), "2");
    let input = book(&names, &["=LET(x,Rate,x*20)"]);
    let (out, _) = run(&input, set_name("=0.2"));
    assert_eq!(report(&out.bytes, "A1"), "4");
}
