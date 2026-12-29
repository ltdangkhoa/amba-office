//! A sheet past the per-part cap, edited without its blank cells: the file is the one the engine
//! makes when it reads the sheet whole.

use std::io::{Cursor, Read, Write};

use serde_json::{json, Value};

use super::*;
use crate::edit::{edit_xlsx_bytes, edit_xlsx_bytes_with, Edited};
use crate::gate::{verify_xlsx_edit, verify_xlsx_edit_with};
use crate::verifier::xml::{self, El};
use crate::xlsx::ops::parse_ops;

const WIDE: &str = "xl/worksheets/sheet1.xml";
const OTHER: &str = "xl/worksheets/sheet2.xml";

/// "Wide": rows 1–40 formatted out to column 300, with a few values, a formula on them, a row
/// without cells and one that is missing. "Other" reads it.
fn book() -> Vec<u8> {
    let mut wb = rust_xlsxwriter::Workbook::new();
    let grey = rust_xlsxwriter::Format::new().set_background_color("DDDDDD");
    let red = rust_xlsxwriter::Format::new().set_font_color("FF0000");
    let ws = wb.add_worksheet();
    ws.set_name("Wide").unwrap();
    for r in (0..40u32).filter(|r| *r != 20) {
        for c in 0..300u16 {
            let f = if (r + u32::from(c)).is_multiple_of(7) {
                &red
            } else {
                &grey
            };
            ws.write_blank(r, c, f).unwrap();
        }
    }
    for r in 0..5u32 {
        ws.write_number_with_format(r, 2, f64::from(r + 1), &grey)
            .unwrap();
        ws.write_string_with_format(r, 5, format!("t{r}"), &red)
            .unwrap();
    }
    let sum = rust_xlsxwriter::Formula::new("=SUM(C1:C5)").set_result("15");
    ws.write_formula_with_format(9, 2, sum, &grey).unwrap();
    let other = wb.add_worksheet();
    other.set_name("Other").unwrap();
    let twice = rust_xlsxwriter::Formula::new("=Wide!C10*2").set_result("30");
    other.write_formula(0, 0, twice).unwrap();
    other.write_number(1, 0, 4).unwrap();
    wb.save_to_buffer().unwrap()
}

/// The sheet of [`book`] is over it, what it holds is not.
fn limits() -> Limits {
    Limits::default().with_max_part_bytes(60_000)
}

fn part(bytes: &[u8], name: &str) -> String {
    let mut z = ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut s = String::new();
    z.by_name(name).unwrap().read_to_string(&mut s).unwrap();
    s
}

fn root(bytes: &[u8], name: &str) -> El {
    xml::parse(part(bytes, name).as_bytes()).unwrap().root
}

fn ops(v: Value) -> Vec<Op> {
    parse_ops(&v).unwrap()
}

fn cut(input: &[u8], v: Value) -> Edited {
    edit_xlsx_bytes_with(input, &ops(v), &limits()).unwrap()
}

fn text_of(e: &El) -> String {
    let mut s = String::new();
    xml::write_el(e, &mut s);
    s
}

/// What the engine makes of the sheet read whole, and the gate lets both through.
fn same_as_whole(v: Value) -> Edited {
    let input = book();
    assert_eq!(large_parts(&input, &limits()), [WIDE.to_string()].into());
    let thin = cut(&input, v.clone());
    let whole = edit_xlsx_bytes(&input, &ops(v.clone())).unwrap();
    for name in [
        WIDE,
        OTHER,
        "xl/workbook.xml",
        "xl/styles.xml",
        "xl/sharedStrings.xml",
    ] {
        let (a, b) = (root(&thin.bytes, name), root(&whole.bytes, name));
        assert_eq!(text_of(&a), text_of(&b), "{name} after {v}");
    }
    let small = verify_xlsx_edit_with(&input, &thin.bytes, &thin.scope, &limits());
    assert!(small.ok, "{v}: {:?}", small.problems);
    let full = verify_xlsx_edit(&input, &thin.bytes, &thin.scope);
    assert!(full.ok, "{v}: {:?}", full.problems);
    let places = |g: &crate::gate::GateReport| -> Vec<(String, u32, u32)> {
        let c = g.changed_cells.iter();
        c.map(|c| (c.sheet.clone(), c.row, c.col)).collect()
    };
    assert_eq!(places(&small), places(&full), "{v}");
    thin
}

#[test]
fn an_edit_of_a_sheet_past_the_cap_is_the_engines() {
    let set = |cells: Value| json!([{ "op": "set_cells", "sheet": "Wide", "cells": cells }]);
    // Over a value: the formulas on it follow, on the other sheet too.
    let e = same_as_whole(set(json!([{ "ref": "C1", "value": 101 }])));
    assert!(part(&e.bytes, WIDE).contains("<v>115</v>"));
    assert!(part(&e.bytes, OTHER).contains("<v>230</v>"));
    for v in [
        // Into blank cells with a format, past the last column, in the missing row, below all.
        set(json!([{ "ref": "B2", "value": "new" }, { "ref": "KN40", "value": 1 }])),
        set(
            json!([{ "ref": "KZ3", "value": 7 }, { "ref": "D21", "value": 8 }, { "ref": "A90", "value": 9 }]),
        ),
        set(json!([{ "ref": "H4", "formula": "=C10+1" }, { "ref": "C2", "value": null }])),
        json!([{ "op": "set_range", "sheet": "wide", "start": "J5", "rows": [[1, 2], ["x", null]] }]),
        json!([{ "op": "clear_cells", "sheet": "Wide", "range": "A1:J6" }]),
        json!([{ "op": "set_format", "sheet": "Wide", "range": "A3:M8", "style": { "bold": true } }]),
        json!([{ "op": "set_format", "sheet": "Wide", "range": "A3:A5", "style_from": "G1" }]),
        json!([{ "op": "merge_cells", "sheet": "Wide", "range": "J30:K31" }]),
        json!([{ "op": "set_col_width", "sheet": "Wide", "cols": { "B": 30.0 } }]),
        json!([{ "op": "set_freeze", "sheet": "Wide", "rows": 1, "cols": 2 }]),
        json!([{ "op": "rename_sheet", "from": "Wide", "to": "Rộng" }]),
    ] {
        same_as_whole(v);
    }
}

#[test]
fn an_edit_of_another_sheet_copies_the_large_one_and_calculates() {
    let input = book();
    let e = same_as_whole(json!([
        { "op": "set_cells", "sheet": "Other", "cells": [{ "ref": "A2", "formula": "=Wide!C10+1" }] }
    ]));
    assert!(part(&e.bytes, OTHER).contains("<v>16</v>"));
    assert_eq!(part(&e.bytes, WIDE), part(&input, WIDE));
    let raw = |b: &[u8]| {
        let mut z = ZipArchive::new(Cursor::new(b)).unwrap();
        let mut v = Vec::new();
        z.by_index_raw(z.index_for_name(WIDE).unwrap())
            .unwrap()
            .read_to_end(&mut v)
            .unwrap();
        v
    };
    assert_eq!(raw(&e.bytes), raw(&input));
}

/// Rows the edit leaves alone keep their bytes.
#[test]
fn only_the_edited_rows_are_written_again() {
    let input = book();
    let e = cut(
        &input,
        json!([{ "op": "set_cells", "sheet": "Wide", "cells": [{ "ref": "B7", "value": 3 }] }]),
    );
    let rows = |s: &str| -> Vec<String> { s.split("<row ").map(str::to_string).collect() };
    let (a, b) = (rows(&part(&input, WIDE)), rows(&part(&e.bytes, WIDE)));
    assert_eq!(a.len(), b.len());
    let changed: Vec<usize> = (1..a.len()).filter(|&i| a[i] != b[i]).collect();
    assert_eq!(changed, [7]);
}

fn tampered(bytes: &[u8], from: &str, to: &str) -> Vec<u8> {
    let xml = part(bytes, WIDE);
    assert!(xml.contains(from), "{from}");
    let mut src = ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut w = ZipWriter::new(Cursor::new(Vec::new()));
    for i in 0..src.len() {
        let f = src.by_index_raw(i).unwrap();
        if f.name().unwrap() == WIDE {
            w.start_file(WIDE, options(CompressionMethod::Deflated))
                .unwrap();
            w.write_all(xml.replacen(from, to, 1).as_bytes()).unwrap();
        } else {
            w.raw_copy_file(f).unwrap();
        }
    }
    w.finish().unwrap().into_inner()
}

#[test]
fn the_check_sees_a_change_of_the_cells_left_out() {
    let input = book();
    let e = cut(
        &input,
        json!([{ "op": "set_cells", "sheet": "Wide", "cells": [{ "ref": "B7", "value": 3 }] }]),
    );
    let sheet = part(&e.bytes, WIDE);
    let blank = |r: &str| {
        let at = sheet.find(&format!("<c r=\"{r}\"")).unwrap();
        sheet[at..at + sheet[at..].find("/>").unwrap() + 2].to_string()
    };
    for (from, to) in [
        // A format, a blank cell gone, one in the row that was edited, a value changed.
        (blank("AB12"), "<c r=\"AB12\" s=\"0\"/>".to_string()),
        (blank("AB12"), String::new()),
        (blank("AB7"), String::new()),
        ("<v>4</v>".to_string(), "<v>5</v>".to_string()),
    ] {
        let bad = tampered(&e.bytes, &from, &to);
        let g = verify_xlsx_edit_with(&input, &bad, &e.scope, &limits());
        assert!(!g.ok, "{from} -> {to}");
        assert!(
            g.problems[0].starts_with("outside the requested change"),
            "{:?}",
            g.problems
        );
    }
}

#[test]
fn what_a_thin_sheet_cannot_take_is_refused() {
    let input = book();
    for v in [
        json!([{ "op": "insert_rows", "sheet": "Wide", "before": 3, "count": 1 }]),
        json!([{ "op": "copy_sheet", "from": "Wide", "to": "Copy" }]),
    ] {
        let e = edit_xlsx_bytes_with(&input, &ops(v.clone()), &limits());
        assert!(e.err().is_some_and(|e| e.contains("too_large")), "{v}");
    }
    // A result that spills over formatted cells nobody named.
    let v = json!([{ "op": "set_cells", "sheet": "Wide", "cells": [{ "ref": "H20", "formula": "=SEQUENCE(3)" }] }]);
    let e = edit_xlsx_bytes_with(&input, &ops(v), &limits())
        .err()
        .unwrap();
    assert!(e.contains("not named"), "{e}");
    // Full of values: past the cap without its blank cells as well.
    let tight = Limits::default().with_max_part_bytes(1_000);
    let v = json!([{ "op": "set_cells", "sheet": "Wide", "cells": [{ "ref": "C1", "value": 1 }] }]);
    assert!(edit_xlsx_bytes_with(&input, &ops(v), &tight).is_err());
}

#[test]
fn a_blank_cell_is_one_with_nothing_but_a_format() {
    let blank = |s: &str| plain_blank(s.as_bytes(), 0, 12).map(|(c, _)| c);
    assert_eq!(blank(r#"<c r="A12" s="3"/>"#), Some(0));
    assert_eq!(blank(r#"<c r="XFD12"/>"#), Some(16_383));
    for s in [
        r#"<c r="A13" s="3"/>"#,
        r#"<c r="A12" s="3" cm="1"/>"#,
        r#"<c r="A12" s="3"><v>1</v></c>"#,
        r#"<c r="XFE12" s="3"/>"#,
        r#"<c r="A12" s=""/>"#,
        r#"<c r="A12" s="3""#,
    ] {
        assert_eq!(blank(s), None, "{s}");
    }
}
