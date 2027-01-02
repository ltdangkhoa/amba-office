//! An edit calculates the formulas that read what it changed, on every sheet, and no others. Whether it
//! found them all is told by calculating the whole workbook after it: no value may be another one then.
//!
//! The times at full size, to be read by a person:
//! `cargo test --release --lib linked_workbook -- --ignored --nocapture`.

use std::time::Instant;

use rust_xlsxwriter::{Table, Workbook as Writer, Worksheet};
use serde_json::{json, Value};

use super::recalc_package;
use super::scope::ALL_AT_ONCE;
use crate::edit::{edit_xlsx_bytes, Edited};
use crate::verifier::package::Package;
use crate::xlsx::ops::parse_ops;
use crate::xlsx::test_support::part_text;

fn edit(book: &[u8], ops: Value) -> Edited {
    edit_xlsx_bytes(book, &parse_ops(&ops).unwrap()).unwrap()
}

fn set(sheet: &str, cell: &str, value: Value) -> Value {
    json!([{ "op": "set_cells", "sheet": sheet, "cells": [{ "ref": cell, "value": value }] }])
}

/// No formula of the workbook has another value when all are calculated.
fn assert_current(book: &[u8], what: &str) {
    let (_, stats) = recalc_package(book.to_vec()).unwrap();
    let changed = &stats.changed_sheets;
    assert_eq!(stats.updated, 0, "{what}: old values on {changed:?}");
}

/// The workbook with the values of all formulas, as a spreadsheet saves it.
fn calculated(mut wb: Writer) -> Vec<u8> {
    let book = recalc_package(wb.save_to_buffer().unwrap()).unwrap().0;
    crate::xlsx::test_support::as_saved(book)
}

/// A workbook of ten sheets that read each other, its number of rows divided by `part`: a small list,
/// goods, three logs that look the goods up, a grid that sums the logs by a key of code and month, and
/// four reports that look up the grid. The goods sum an input of the grid, so both read each other.
fn linked(part: usize) -> Vec<u8> {
    let mut wb = Writer::new();
    let (goods, grid) = (3_690 / part, 12_120 / part);
    let logs = [
        ("In", 3_160 / part),
        ("Out", 4_570 / part),
        ("Back", 760 / part),
    ];
    let code = |i: usize| format!("G{:04}", i % goods);
    let day = |i: usize| (45_292 + i % 360) as f64;
    let last = goods + 1;
    let row = |i: usize| i as u32 + 1;
    fn formula(ws: &mut Worksheet, r: u32, c: u16, f: String) {
        ws.write_formula(r, c, f.as_str()).unwrap();
    }

    let ws = wb.add_worksheet().set_name("Goods").unwrap();
    for i in 0..goods {
        let (r, n) = (row(i), i + 2);
        ws.write(r, 0, code(i)).unwrap();
        ws.write(r, 1, format!("Article {i}")).unwrap();
        ws.write(r, 2, format!("L{:02}", i * 7 % 40)).unwrap();
        ws.write(r, 3, (100 + i % 900) as f64).unwrap();
        formula(ws, r, 4, format!("VLOOKUP(C{n},List!$A$2:$C$41,2,0)"));
        formula(ws, r, 5, format!("VLOOKUP(C{n},List!$A$2:$C$41,3,0)"));
        formula(ws, r, 6, format!("D{n}*F{n}"));
        let to = grid + 1;
        formula(
            ws,
            r,
            7,
            format!("SUMIF(Grid!$A$2:$A${to},A{n},Grid!$C$2:$C${to})"),
        );
    }
    let ws = wb.add_worksheet().set_name("Grid").unwrap();
    for i in 0..grid {
        let (r, n) = (row(i), i + 2);
        ws.write(r, 0, code(i * 13)).unwrap();
        ws.write(r, 1, day(i * 31)).unwrap();
        ws.write(r, 2, (1 + i % 12) as f64).unwrap();
        formula(ws, r, 3, format!("VLOOKUP(A{n},Goods!$A$2:$H${last},2,0)"));
        formula(ws, r, 4, format!("VLOOKUP(A{n},Goods!$A$2:$H${last},7,0)"));
        formula(
            ws,
            r,
            5,
            format!("CONCATENATE(A{n},\"-\",TEXT(B{n},\"mm/yyyy\"))"),
        );
        formula(ws, r, 6, format!("CONCATENATE(D{n},\" \",E{n})"));
        for (c, (log, rows)) in [7, 8].into_iter().zip(&logs) {
            let to = rows + 1;
            formula(
                ws,
                r,
                c,
                format!("SUMIF({log}!$G$2:$G${to},F{n},{log}!$F$2:$F${to})"),
            );
        }
        formula(ws, r, 9, format!("IF(H{n}>I{n},H{n}-I{n},0)*E{n}"));
        formula(ws, r, 10, format!("CONCATENATE(F{n},\"/\",J{n})"));
    }
    for (k, (name, rows)) in logs.iter().enumerate() {
        let ws = wb.add_worksheet().set_name(*name).unwrap();
        for i in 0..*rows {
            let (r, n) = (row(i), i + 2);
            // Some goods are not in the list of goods.
            let known = i % 50 != 7;
            ws.write(
                r,
                0,
                if known {
                    code(i * 13 + k)
                } else {
                    "none".into()
                },
            )
            .unwrap();
            ws.write(r, 1, day(i * 31 + k)).unwrap();
            ws.write(r, 2, (1 + i % 30) as f64).unwrap();
            formula(ws, r, 3, format!("VLOOKUP(A{n},Goods!$A$2:$H${last},2,0)"));
            formula(ws, r, 4, format!("VLOOKUP(A{n},Goods!$A$2:$H${last},7,0)"));
            formula(ws, r, 5, format!("IFERROR(C{n}*E{n},0)"));
            formula(
                ws,
                r,
                6,
                format!("CONCATENATE(A{n},\"-\",TEXT(B{n},\"mm/yyyy\"))"),
            );
        }
    }
    for (name, rows, column) in [
        ("R1", 625, 5),
        ("R2", 1_836, 2),
        ("R3", 3_817, 6),
        ("R4", 1_133, 1),
    ] {
        let ws = wb.add_worksheet().set_name(name).unwrap();
        for i in 0..rows / part {
            let (r, n) = (row(i), i + 2);
            let line = i * 3 % grid;
            let month = chrono::NaiveDate::from_ymd_opt(1899, 12, 30).unwrap()
                + chrono::Duration::days(day(line * 31) as i64);
            ws.write(
                r,
                0,
                format!("{}-{}", code(line * 13), month.format("%m/%Y")),
            )
            .unwrap();
            let to = grid + 1;
            formula(
                ws,
                r,
                1,
                format!("VLOOKUP(A{n},Grid!$F$2:$K${to},{column},0)"),
            );
            formula(ws, r, 2, format!("IF(ISNUMBER(B{n}),B{n}*2,B{n})"));
        }
        formula(ws, 0, 5, "SUM(B:B)".into());
    }
    let ws = wb.add_worksheet().set_name("List").unwrap();
    for i in 0..40 {
        let r = row(i);
        ws.write(r, 0, format!("L{i:02}")).unwrap();
        ws.write(r, 1, format!("Kind {i}")).unwrap();
        ws.write(r, 2, 1.0 + i as f64 / 10.0).unwrap();
        formula(ws, r, 3, format!("LEFT(A{},1)", i + 2));
    }
    calculated(wb)
}

#[test]
fn an_edit_of_linked_sheets_leaves_no_old_value_and_calculates_what_it_reaches() {
    let part = 30;
    let book = linked(part);
    assert_current(&book, "the file");
    // Formulas with an error for a value are calculated at every edit.
    let errors: usize = (1..=10)
        .map(|i| part_text(&book, &format!("xl/worksheets/sheet{i}.xml")))
        .map(|xml| xml.matches("t=\"e\"").count())
        .sum();
    let mut many = vec![];
    // Cells of every sheet, with the most formulas each may need of the 4,900.
    for (sheet, cell, value, most) in [
        ("List", "C5", json!(9.5), 1_900),
        ("List", "B5", json!("Other"), 200),
        ("Goods", "D7", json!(5), 1_800),
        ("Goods", "B7", json!("Renamed"), 1_000),
        ("Goods", "A7", json!("none"), 2_500),
        ("Grid", "C9", json!(500), 200),
        ("Grid", "A9", json!("G0001"), 1_200),
        ("In", "C12", json!(1_000), 700),
        ("Out", "B12", json!(45_300), 700),
        ("Back", "C5", json!(4), 10),
        ("R1", "A3", json!("G0000-01/2024"), 10),
        ("R1", "E9", json!("a note"), 5),
    ] {
        let out = edit(&book, set(sheet, cell, value.clone()));
        let n = out.recalc.evaluated;
        assert_current(&out.bytes, &format!("{sheet}!{cell}"));
        ALL_AT_ONCE.set(true);
        let all = edit(&book, set(sheet, cell, value));
        ALL_AT_ONCE.set(false);
        let sheets = 1..=10;
        for part in sheets.map(|i| format!("xl/worksheets/sheet{i}.xml")) {
            let same = part_text(&out.bytes, &part) == part_text(&all.bytes, &part);
            assert!(same, "{sheet}!{cell}: {part} is another one");
        }
        println!("{sheet}!{cell}: {n} of {}", all.recalc.evaluated);
        if n > most + errors {
            many.push(format!("{sheet}!{cell}: {n}"));
        }
    }
    assert!(many.is_empty(), "{many:?}, {errors} errors");
}

/// One sheet with the formulas in column B, calculated, and numbers in A1:A9.
fn one_sheet(formulas: &[&str]) -> Vec<u8> {
    let mut wb = Writer::new();
    let ws = wb.add_worksheet().set_name("Own").unwrap();
    for i in 0..9 {
        ws.write(i, 0, f64::from(i + 1)).unwrap();
    }
    for (i, f) in formulas.iter().enumerate() {
        ws.write_formula(i as u32, 1, *f).unwrap();
    }
    calculated(wb)
}

#[test]
fn a_formula_whose_inputs_came_to_the_same_value_is_not_calculated() {
    let book = one_sheet(&["A1>0", "IF(B1,A2,A3)", "B2*2", "B1+B3"]);
    let out = edit(&book, set("Own", "A1", json!(5)));
    assert_eq!(out.recalc.evaluated, 1);
    // The last one is reached first by B1 and then by B3.
    let out = edit(&book, set("Own", "A1", json!(-5)));
    assert_eq!(out.recalc.evaluated, 4);
    assert_current(&out.bytes, "A1 is negative");
    let long: Vec<String> = (1..200).map(|i| format!("B{i}+1")).collect();
    let long: Vec<&str> = std::iter::once("A1")
        .chain(long.iter().map(String::as_str))
        .collect();
    let out = edit(&one_sheet(&long), set("Own", "A1", json!(100)));
    assert_eq!(out.recalc.evaluated, 200);
    assert_current(&out.bytes, "a chain of more than the rounds");
}

/// Hidden rows are read by `SUBTOTAL` alone, whether the filter is of the sheet or of a table.
#[test]
fn a_filter_calculates_the_subtotals_alone() {
    for table in [false, true] {
        let mut wb = Writer::new();
        let ws = wb.add_worksheet().set_name("Own").unwrap();
        ws.write_string(0, 0, "Amount").unwrap();
        for r in 1..=20u32 {
            ws.write_number(r, 0, f64::from(r)).unwrap();
            ws.write_formula(r, 2, format!("=A{}*2", r + 1).as_str())
                .unwrap();
        }
        ws.write_formula(0, 4, "=SUBTOTAL(9,A2:A21)").unwrap();
        ws.write_formula(1, 4, "=E1+1").unwrap();
        ws.write_formula(2, 4, "=SUM(A2:A21)").unwrap();
        if table {
            let t = Table::new().set_name("Sales");
            ws.add_table(0, 0, 20, 0, &t).unwrap();
        }
        let book = calculated(wb);
        let mut op = json!({ "op": "set_auto_filter", "sheet": "Own", "range": "A1:A21",
            "set": [{ "col": 0, "values": ["1", "2"], "blank": false }], "hide": (4..=21).collect::<Vec<u32>>() });
        if table {
            op["table"] = json!("Sales");
        }
        let out = edit(&book, json!([op]));
        assert_eq!(out.recalc.evaluated, 2, "table: {table}");
        assert_eq!(out.recalc.updated, 2, "table: {table}");
        let xml = part_text(&out.bytes, "xl/worksheets/sheet1.xml");
        let cell = &xml[xml.find("<c r=\"E1\"").unwrap()..];
        assert!(
            cell[..cell.find("</c>").unwrap()].contains("<v>3</v>"),
            "{cell}"
        );
        assert_current(&out.bytes, "a filter");
    }
}

/// The file has a value for a function that is not known here. It holds until an input of it changes.
#[test]
fn a_value_that_cannot_be_calculated_here_is_read_while_it_holds() {
    let book = one_sheet(&["A9*2", "B1+A1"]);
    let mut p = Package::open(book).unwrap();
    let part = "xl/worksheets/sheet1.xml";
    let xml = p.read_str(part).unwrap();
    assert!(xml.contains("<f>A9*2</f>"), "{xml}");
    p.write(part, xml.replace("A9*2", "NOSUCH(A9)").into_bytes());
    let book = p.save().unwrap();
    let value = |bytes: &[u8]| {
        let xml = part_text(bytes, part);
        let cell = &xml[xml.find("<c r=\"B2\"").unwrap()..];
        let cell = &cell[..cell.find("</c>").unwrap()];
        let v = cell.split("<v>").nth(1).unwrap();
        (
            v.split('<').next().unwrap().to_string(),
            cell.contains("ca=\"1\""),
        )
    };
    let out = edit(&book, set("Own", "A1", json!(5)));
    assert_eq!(value(&out.bytes), ("23".into(), false));
    let out = edit(&book, set("Own", "A9", json!(5)));
    assert_eq!(value(&out.bytes), ("19".into(), true));
}

#[test]
fn a_formula_that_reads_itself_is_seen() {
    let book = one_sheet(&["A1*2", "B1+1", "B2+1"]);
    for formula in ["B3+1", "B2+B3*0"] {
        let ops = json!([{ "op": "set_cells", "sheet": "Own",
            "cells": [{ "ref": "B1", "formula": formula }] }]);
        let out = edit(&book, ops);
        let why = &out.recalc.unresolved;
        assert!(why.iter().any(|w| w.contains("circular")), "{why:?}");
    }
}

/// The values of a file that nothing calculated are not taken for inputs.
#[test]
fn all_is_calculated_where_the_saved_values_do_not_hold() {
    let book = one_sheet(&["A1*2", "A2*2"]);
    let with = |attributes: &str| {
        let mut p = Package::open(book.clone()).unwrap();
        let xml = p.read_str("xl/workbook.xml").unwrap();
        let from = xml.find("<calcPr").unwrap();
        let to = from + xml[from..].find("/>").unwrap() + 2;
        let xml = format!("{}{attributes}{}", &xml[..from], &xml[to..]);
        p.write("xl/workbook.xml", xml.into_bytes());
        let out = edit(&p.save().unwrap(), set("Own", "A1", json!(5)));
        out.recalc.evaluated
    };
    for trusted in [
        "",
        r#"<calcPr calcId="191029"/>"#,
        r#"<calcPr calcId="191029" fullCalcOnLoad="1"/>"#,
    ] {
        assert_eq!(with(trusted), 1, "{trusted}");
    }
    for not in [
        r#"<calcPr calcId="124519"/>"#,
        r#"<calcPr fullCalcOnLoad="1"/>"#,
        r#"<calcPr calcId="0" fullCalcOnLoad="true"/>"#,
        r#"<calcPr calcId="191029" calcCompleted="0"/>"#,
    ] {
        assert_eq!(with(not), 2, "{not}");
    }
    // Calculated by hand: nothing but what is typed, whatever the values are.
    for hand in [
        r#"<calcPr calcId="191029" calcMode="manual"/>"#,
        r#"<calcPr calcId="124519" calcMode="manual" calcOnSave="0"/>"#,
    ] {
        assert_eq!(with(hand), 0, "{hand}");
    }
}

#[test]
fn edits_that_move_cells_leave_no_old_value() {
    let book = linked(60);
    for ops in [
        json!([{ "op": "insert_rows", "sheet": "Goods", "before": 5, "count": 2 }]),
        json!([{ "op": "delete_rows", "sheet": "In", "from": 5, "count": 3,
            "allow_ref_errors": true }]),
        json!([{ "op": "delete_cols", "sheet": "List", "from": "B",
            "allow_ref_errors": true }]),
        json!([{ "op": "rename_sheet", "from": "Goods", "to": "Articles" }]),
        json!([{ "op": "clear_cells", "sheet": "Goods", "range": "A5:D9" }]),
        json!([{ "op": "set_cells", "sheet": "Grid", "cells": [
            { "ref": "C3", "formula": "In!C4*2" }, { "ref": "D8", "value": "typed" } ] }]),
    ] {
        let out = edit(&book, ops.clone());
        assert_current(&out.bytes, &ops.to_string());
    }
}

/// `A1:A9` with 1 to 9 on `Data`, the formula on `Own`, and one that reads its result.
fn two_sheets(formula: &str) -> Vec<u8> {
    let mut wb = Writer::new();
    let ws = wb.add_worksheet().set_name("Data").unwrap();
    for i in 0..9 {
        ws.write(i, 0, f64::from(i + 1)).unwrap();
        ws.write(i, 1, f64::from(i + 1) * 10.0).unwrap();
        ws.write(i, 2, f64::from(i + 1) * 100.0).unwrap();
    }
    let ws = wb.add_worksheet().set_name("Own").unwrap();
    ws.write_formula(0, 0, formula).unwrap();
    ws.write_formula(0, 1, "A1*2").unwrap();
    calculated(wb)
}

#[test]
fn what_a_formula_reads_beyond_its_text_is_seen() {
    for (formula, cell) in [
        // As many cells to add as there are to test.
        ("SUMIF(Data!A1:A9,\">0\",Data!B1)", "B6"),
        ("SUM(Data!A1:INDEX(Data!B1:B9,5))", "A3"),
        ("SUM(OFFSET(Data!A1,3,0,2,1))", "A4"),
        ("SUM(INDIRECT(\"Data!A\"&1&\":A9\"))+Data!C1*0", "A4"),
        ("VLOOKUP(3,Data!A1:C9,3,0)", "C3"),
        ("VLOOKUP(3,Data!A1:C9,1+1,0)", "B3"),
        ("SUBTOTAL(9,Data!A1:A9)", "A3"),
    ] {
        let book = two_sheets(formula);
        let out = edit(&book, set("Data", cell, json!(77)));
        assert_current(&out.bytes, formula);
    }
    // Not read: the second column of three.
    let book = two_sheets("VLOOKUP(3,Data!A1:C9,3,0)");
    let out = edit(&book, set("Data", "B3", json!(77)));
    assert_eq!(out.recalc.evaluated, 0);
}

/// A chain down column A of `Data`, each cell one more than the one above, and the formula on `Own`.
fn chain_and(formula: &str) -> Vec<u8> {
    let mut wb = Writer::new();
    let ws = wb.add_worksheet().set_name("Data").unwrap();
    ws.write(0, 0, 1.0).unwrap();
    for i in 1..9 {
        ws.write_formula(i, 0, &*format!("A{i}+1")).unwrap();
        ws.write(i, 2, 0.0).unwrap();
    }
    ws.write(0, 4, "Data").unwrap();
    let ws = wb.add_worksheet().set_name("Own").unwrap();
    ws.write_formula(0, 0, formula).unwrap();
    ws.write_formula(0, 1, "A1*2").unwrap();
    let ws = wb.add_worksheet().set_name("Apart").unwrap();
    ws.write(0, 0, "Data!A9").unwrap();
    ws.write_formula(1, 0, "INDIRECT(A1)+1").unwrap();
    calculated(wb)
}

#[test]
fn a_formula_that_finds_its_cells_waits_for_them() {
    for formula in [
        "SUM(Data!A5:INDEX(Data!C1:C9,9))",
        "OFFSET(Data!A1,8,0)",
        "SUM(OFFSET(Data!A1,5,0,3))",
        "SUM(INDIRECT(\"Data!A7:A9\"))",
        "SUM(OFFSET(Data!A1,0,0,Data!A5))",
    ] {
        let book = chain_and(formula);
        let out = edit(&book, set("Data", "A1", json!(3)));
        assert_current(&out.bytes, formula);
    }
}

#[test]
#[ignore = "measures times, in a release build"]
fn times_of_a_linked_workbook() {
    let t = Instant::now();
    let book = linked(1);
    println!("{} KB, made in {:?}", book.len() / 1024, t.elapsed());
    for (sheet, cell, value) in [
        ("List", "C5", json!(9.5)),
        ("List", "B5", json!("Other")),
        ("Goods", "D7", json!(5)),
        ("Grid", "C9", json!(500)),
        ("In", "C12", json!(1_000)),
        ("R1", "A3", json!("G0000-01/2024")),
    ] {
        ALL_AT_ONCE.set(true);
        let t = Instant::now();
        let all = edit(&book, set(sheet, cell, value.clone()));
        let before = t.elapsed();
        ALL_AT_ONCE.set(false);
        println!(
            "  all at once: {before:?}, {} formulas",
            all.recalc.evaluated
        );
        let t = Instant::now();
        let out = edit(&book, set(sheet, cell, value));
        let edited = t.elapsed();
        let t = Instant::now();
        let gate = crate::gate::verify_xlsx_edit(&book, &out.bytes, &out.scope);
        let checked = t.elapsed();
        assert!(gate.problems.is_empty(), "{:?}", gate.problems);
        let n = out.recalc.evaluated;
        println!("{sheet}!{cell}: edit {edited:?}, check {checked:?}, {n} formulas");
    }
}

/// A library stores 0 for every formula and says so. The first edit gives all of them their value.
#[test]
fn a_calculated_column_of_a_library_gets_all_its_values() {
    let mut wb = Writer::new();
    wb.add_worksheet().set_name("Other").unwrap();
    let ws = wb.add_worksheet().set_name("Calc").unwrap();
    for r in 1..=3u32 {
        ws.write(r, 0, r).unwrap();
        ws.write(r, 1, 10).unwrap();
    }
    let amount = rust_xlsxwriter::TableColumn::new()
        .set_header("Amount")
        .set_formula("[@Qty]*[@[Unit price]]");
    let column = |h: &str| rust_xlsxwriter::TableColumn::new().set_header(h);
    let table = Table::new().set_name("CalcTbl").set_columns(&[
        column("Qty"),
        column("Unit price"),
        amount,
    ]);
    ws.add_table(0, 0, 3, 2, &table).unwrap();
    let book = wb.save_to_buffer().unwrap();
    let after = edit(&book, set("Calc", "A2", json!(7)));
    let values = |bytes: &[u8]| {
        ["C2", "C3", "C4"]
            .map(|at| crate::xlsx::test_support::saved_value(bytes, "xl/worksheets/sheet2.xml", at))
    };
    assert_eq!(values(&after.bytes), ["70", "20", "30"]);

    // The fast edit leaves the first one to the engine, and takes the next.
    let ops = |v: u32| parse_ops(&set("Calc", "A3", json!(v))).unwrap();
    let fast = crate::xlsx::cell_patch::edit_linked_cells_fast;
    assert!(fast(&book, &ops(5), None).unwrap().is_none());
    let next = fast(&after.bytes, &ops(5), None).unwrap().unwrap();
    assert_eq!(values(&next.bytes), ["70", "50", "30"]);
    assert!(fast(&next.bytes, &ops(6), None).unwrap().is_some());
}
