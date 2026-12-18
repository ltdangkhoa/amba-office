//! Insert / delete cells, Excel parity: inserted cells take the format of their neighbour,
//! pictures, shapes and charts move with their cells, tables move whole (table columns:
//! `shift_cells_table_tests.rs`), threaded comments follow their cells. Every successful edit passes the verification gate (`run`).

use rust_xlsxwriter::{Format, Workbook as Writer};
use serde_json::json;

use crate::xlsx::test_support::*;

/// Fmt: A1 text, A2 bold text, A3 text; B2 italic "x"; C2:C3 0.00 / 0% figures; D2 bold.
fn format_book() -> Vec<u8> {
    let mut wb = Writer::new();
    let bold = Format::new().set_bold();
    let italic = Format::new().set_italic();
    let s = wb.add_worksheet().set_name("Fmt").unwrap();
    s.write_string(0, 0, "đầu").unwrap();
    s.write_string_with_format(1, 0, "đậm", &bold).unwrap();
    s.write_string(2, 0, "thường").unwrap();
    s.write_string_with_format(1, 1, "x", &italic).unwrap();
    s.write_number_with_format(1, 2, 1.5, &Format::new().set_num_format("0.00").set_bold())
        .unwrap();
    s.write_number_with_format(2, 2, 0.25, &Format::new().set_num_format("0%"))
        .unwrap();
    s.write_string_with_format(1, 3, "d", &bold).unwrap();
    wb.save_to_buffer().unwrap()
}

fn style(m: &crate::verifier::model_xlsx::Workbook, sheet: &str, at: &str) -> String {
    cell(m, sheet, at)
        .map(|c| c.style.clone())
        .unwrap_or_default()
}

#[test]
fn inserted_cells_take_the_format_of_the_cell_above_or_to_the_left() {
    let input = format_book();
    let before = model(&input);
    let bold = style(&before, "Fmt", "A2");
    let plain = style(&before, "Fmt", "A1");
    assert_ne!(bold, plain);
    // Shift down from A3: the new A3:A4 are formatted like A2, values are not copied.
    let (out, _) = run(
        &input,
        json!([{ "op": "insert_cells", "sheet": "Fmt", "range": "A3:A4", "shift": "down" }]),
    );
    let m = model(&out.bytes);
    assert_eq!(style(&m, "Fmt", "A3"), bold);
    assert_eq!(style(&m, "Fmt", "A4"), bold);
    assert_eq!(value(&m, "Fmt", "A3"), "");
    assert_eq!(value(&m, "Fmt", "A5"), "thường");
    // Outside the band nothing was formatted.
    assert!(cell(&m, "Fmt", "B3").is_none() && cell(&m, "Fmt", "D3").is_none());

    // Shift right from B2: the new B2 is formatted like A2; row 3 is untouched.
    let (out, _) = run(
        &input,
        json!([{ "op": "insert_cells", "sheet": "Fmt", "range": "B2", "shift": "right" }]),
    );
    let m = model(&out.bytes);
    assert_eq!(style(&m, "Fmt", "B2"), bold);
    assert_eq!(value(&m, "Fmt", "C2"), "x");
    assert_eq!(style(&m, "Fmt", "C2"), style(&before, "Fmt", "B2"));
    assert!(cell(&m, "Fmt", "B3").is_none());

    // Row 1 has nothing above: nothing is inherited.
    let (out, _) = run(
        &input,
        json!([{ "op": "insert_cells", "sheet": "Fmt", "range": "A1", "shift": "down" }]),
    );
    let a1 = style(&model(&out.bytes), "Fmt", "A1");
    assert!(a1.is_empty() || a1 == plain, "{a1}");
}

#[test]
fn an_inserted_cell_between_other_number_formats_gets_general() {
    // C2 is 0.00 bold, the C3 that moves down is 0%: the new C3 keeps the bold, not the 0.00
    // (the same guard as `insert_rows`).
    let input = format_book();
    let before = model(&input);
    let (out, _) = run(
        &input,
        json!([{ "op": "insert_cells", "sheet": "Fmt", "range": "C3", "shift": "down" }]),
    );
    let m = model(&out.bytes);
    let s = style(&m, "Fmt", "C3");
    assert!(
        !s.is_empty() && s != style(&before, "Fmt", "C2") && s != style(&before, "Fmt", "A1"),
        "{s}"
    );
    assert_eq!(style(&m, "Fmt", "C4"), style(&before, "Fmt", "C3"));
}

/// Obj: values in A1:H14 and three charts, re-anchored (0-based (row, col), from → to):
/// 0 `twoCell` B3:C6, 1 `absolute` B10:C12, 2 `oneCell` E3:G5.
fn objects_book() -> Vec<u8> {
    use rust_xlsxwriter::{Chart, ChartType};
    let mut wb = Writer::new();
    let s = wb.add_worksheet().set_name("Obj").unwrap();
    for r in 0..14u32 {
        for c in 0..8u16 {
            s.write_number(r, c, f64::from(r + u32::from(c))).unwrap();
        }
    }
    for (r, c) in [(2u32, 1u16), (9, 1), (2, 4)] {
        let mut chart = Chart::new(ChartType::Column);
        chart.add_series().set_values("Obj!$A$1:$A$4");
        s.insert_chart(r, c, &chart).unwrap();
    }
    let bytes = wb.save_to_buffer().unwrap();
    let mut wb = crate::xlsx::Workbook::open(bytes).unwrap();
    let part = "xl/drawings/drawing1.xml";
    let d = wb.doc(part).unwrap();
    let spots = [
        (None, (2, 1), (5, 2)),
        (Some("absolute"), (9, 1), (11, 2)),
        (Some("oneCell"), (2, 4), (4, 6)),
    ];
    for (a, (edit_as, from, to)) in d.root.els_mut().zip(spots) {
        a.remove("editAs");
        if let Some(e) = edit_as {
            a.set("editAs", e);
        }
        for (side, (r, c)) in [("from", from), ("to", to)] {
            let p = a.child_mut(side).unwrap();
            p.child_mut("row").unwrap().set_text(&r.to_string());
            p.child_mut("col").unwrap().set_text(&c.to_string());
            for off in ["rowOff", "colOff"] {
                p.child_mut(off).unwrap().set_text("9525");
            }
        }
    }
    wb.touch(part);
    wb.save().unwrap()
}

/// The (from, to) cells of the drawing's anchors, in file order.
fn anchors(bytes: &[u8]) -> Vec<((u32, u32), (u32, u32))> {
    let mut wb = crate::xlsx::Workbook::open(bytes.to_vec()).unwrap();
    let d = wb.doc("xl/drawings/drawing1.xml").unwrap();
    let at = |a: &crate::verifier::xml::El, side: &str| {
        let p = a.child(side).unwrap();
        let n = |k: &str| p.child(k).unwrap().text().trim().parse::<u32>().unwrap();
        (n("row"), n("col"))
    };
    d.root.els().map(|a| (at(a, "from"), at(a, "to"))).collect()
}

fn shifted(input: &[u8], range: &str, shift: &str) -> Vec<((u32, u32), (u32, u32))> {
    let op = if matches!(shift, "down" | "right") {
        "insert_cells"
    } else {
        "delete_cells"
    };
    let mut o = json!({ "op": op, "sheet": "Obj", "range": range, "shift": shift });
    if op == "delete_cells" {
        o["allow_ref_errors"] = json!(true);
    }
    let (out, _) = run(input, json!([o]));
    anchors(&out.bytes)
}

#[test]
fn pictures_shapes_and_charts_move_and_size_with_the_shifted_cells() {
    let input = objects_book();
    let start = anchors(&input);
    assert_eq!(start[0], ((2, 1), (5, 2)));
    // Shift down from row 2 in B:C: the twoCell object moves; the absolute one stays; the
    // object in E:G is outside the band.
    let got = shifted(&input, "B2:C2", "down");
    assert_eq!(got, [((3, 1), (6, 2)), start[1], start[2]]);
    // Inserted cells through the object (row 4 of B:C): it grows.
    let got = shifted(&input, "B4:C5", "down");
    assert_eq!(got, [((2, 1), (7, 2)), start[1], start[2]]);
    // Deleted cells through it: it shrinks; deleting its top row pulls it to the row after.
    let got = shifted(&input, "B4:C4", "up");
    assert_eq!(got[0], ((2, 1), (4, 2)));
    let got = shifted(&input, "B3:C3", "up");
    assert_eq!(got[0], ((2, 1), (4, 2)));
    // Shift right in rows 3-6: the objects in those rows move right (the oneCell one whole).
    let got = shifted(&input, "A3:A6", "right");
    assert_eq!(got, [((2, 2), (5, 3)), start[1], ((2, 5), (4, 7))]);
    // Shift left: back again.
    let got = shifted(&input, "A3:A6", "left");
    assert_eq!(got, [((2, 0), (5, 1)), start[1], ((2, 3), (4, 5))]);
    // The oneCell object only moves with its top-left cell, never grows.
    let got = shifted(&input, "E4:G4", "down");
    assert_eq!(got[2], start[2]);
}

#[test]
fn an_object_reaching_out_of_the_band_moves_whole_or_is_refused() {
    let input = objects_book();
    // E holds the oneCell object's top-left cell, F:G do not: it moves whole.
    let got = shifted(&input, "E2", "down");
    assert_eq!(got[2], ((3, 4), (5, 6)));
    // B alone cuts the twoCell object B3:C6 below its top: refused, nothing written.
    let err = try_run(
        &input,
        json!([{ "op": "insert_cells", "sheet": "Obj", "range": "B4", "shift": "down" }]),
    )
    .err()
    .expect("refused");
    assert!(
        err.contains("inserting cells (shift down) would move only part of the picture, shape or chart at B3:C6"),
        "{err}"
    );
    // Its top-left cell deleted while it reaches outside the band: refused.
    let err = try_run(
        &input,
        json!([{ "op": "delete_cells", "sheet": "Obj", "range": "B3", "shift": "up" }]),
    )
    .err()
    .expect("refused");
    assert!(err.contains("picture, shape or chart at B3:C6"), "{err}");
    // B alone above the object: it moves whole (its top-left cell shifts).
    let got = shifted(&input, "B1", "down");
    assert_eq!(got[0], ((3, 1), (6, 2)));
    // An object ending at the very start of column D (offset 0) lies in B:C: it grows.
    let mut wb = crate::xlsx::Workbook::open(input).unwrap();
    let part = "xl/drawings/drawing1.xml";
    let to = wb
        .doc(part)
        .unwrap()
        .root
        .els_mut()
        .next()
        .unwrap()
        .child_mut("to")
        .unwrap();
    to.child_mut("col").unwrap().set_text("3");
    to.child_mut("colOff").unwrap().set_text("0");
    wb.touch(part);
    let edge = wb.save().unwrap();
    let got = shifted(&edge, "B4:C4", "down");
    assert_eq!(got[0], ((2, 1), (6, 3)));
}

/// T: a table A1:B3 (header Tên / Số, autofilter), C1:C3 outside it, E1 sums the table by
/// name, F1 by cells.
fn table_book() -> Vec<u8> {
    use rust_xlsxwriter::Table;
    let mut wb = Writer::new();
    let s = wb.add_worksheet().set_name("T").unwrap();
    s.write_string(0, 0, "Tên").unwrap();
    s.write_string(0, 1, "Số").unwrap();
    for r in 1..3u32 {
        s.write_string(r, 0, "x").unwrap();
        s.write_number(r, 1, f64::from(r)).unwrap();
        s.write_number(r, 2, 9.0).unwrap();
    }
    s.add_table(0, 0, 2, 1, &Table::new()).unwrap();
    s.write_formula(0, 4, "=SUM(Table1[Số])").unwrap();
    s.write_formula(0, 5, "=SUM(B2:B3)").unwrap();
    wb.save_to_buffer().unwrap()
}

fn table_xml(bytes: &[u8]) -> String {
    part_text(bytes, "xl/tables/table1.xml")
}

#[test]
fn a_table_the_band_holds_whole_moves_grows_or_shrinks() {
    let input = table_book();
    // Shift down with the table's whole width (and more): it moves whole, with its filter.
    for range in ["A1:B1", "A1:C2"] {
        let (out, _) = run(
            &input,
            json!([{ "op": "insert_cells", "sheet": "T", "range": range, "shift": "down" }]),
        );
        let t = table_xml(&out.bytes);
        let rows = if range == "A1:B1" { 1 } else { 2 };
        let want = format!("A{}:B{}", 1 + rows, 3 + rows);
        assert!(t.contains(&format!(r#"ref="{want}""#)), "{t}");
        assert!(t.contains(&format!(r#"<autoFilter ref="{want}""#)), "{t}");
        let m = model(&out.bytes);
        assert_eq!(value(&m, "T", &format!("A{}", 1 + rows)), "Tên");
        assert_eq!(formula(&m, "T", "E1"), "SUM(Table1[Số])");
        assert_eq!(
            formula(&m, "T", "F1"),
            format!("SUM(B{}:B{})", 2 + rows, 3 + rows)
        );
    }
    // Cells inserted in its body: it grows; deleted from it: it shrinks.
    let (out, _) = run(
        &input,
        json!([{ "op": "insert_cells", "sheet": "T", "range": "A3:B3", "shift": "down" }]),
    );
    assert!(table_xml(&out.bytes).contains(r#"ref="A1:B4""#));
    let (out, _) = run(
        &input,
        json!([{ "op": "delete_cells", "sheet": "T", "range": "A3:B3", "shift": "up", "allow_ref_errors": true }]),
    );
    assert!(table_xml(&out.bytes).contains(r#"ref="A1:B2""#));
    // Shift right with the table's whole height: it moves whole, its columns as they were.
    let (out, _) = run(
        &input,
        json!([{ "op": "insert_cells", "sheet": "T", "range": "A1:A3", "shift": "right" }]),
    );
    let t = table_xml(&out.bytes);
    assert!(t.contains(r#"ref="B1:C3""#), "{t}");
    assert!(t.contains(r#"<tableColumn id="1" name="Tên""#), "{t}");
    let m = model(&out.bytes);
    assert_eq!(value(&m, "T", "C1"), "Số");
    // Row 1 is in the band: the formulas moved right too.
    assert_eq!(formula(&m, "T", "F1"), "SUM(Table1[Số])");
    assert_eq!(formula(&m, "T", "G1"), "SUM(C2:C3)");
    // And back: shift left over the empty column before it.
    let (back, _) = run(
        &out.bytes,
        json!([{ "op": "delete_cells", "sheet": "T", "range": "A1:A3", "shift": "left" }]),
    );
    assert!(table_xml(&back.bytes).contains(r#"ref="A1:B3""#));
}

#[test]
fn a_table_the_band_only_partly_holds_is_refused() {
    let input = table_book();
    for (op, range, shift, needle) in [
        (
            "insert_cells",
            "A1",
            "down",
            "would cut table 'Table1' (A1:B3)",
        ),
        ("insert_cells", "A2:A3", "right", "would cut table 'Table1'"),
        (
            "delete_cells",
            "A1:B1",
            "up",
            "would delete the header row of table 'Table1'",
        ),
        (
            "delete_cells",
            "A1:B3",
            "left",
            "would delete every column of table 'Table1'",
        ),
    ] {
        let err = try_run(
            &input,
            json!([{ "op": op, "sheet": "T", "range": range, "shift": shift }]),
        )
        .err()
        .unwrap_or_else(|| panic!("{range} {shift} not refused"));
        assert!(err.contains(needle), "{range} {shift}: {err}");
    }
}

/// Data: numbers in A1:C6, a thread on B3 (a note and one reply).
fn thread_book() -> Vec<u8> {
    let mut wb = Writer::new();
    let s = wb.add_worksheet().set_name("Data").unwrap();
    for r in 0..6u32 {
        for c in 0..3u16 {
            s.write_number(r, c, f64::from(r * 10 + u32::from(c)))
                .unwrap();
        }
    }
    let (noted, _) = run(
        &wb.save_to_buffer().unwrap(),
        json!([{ "op": "set_comment", "sheet": "Data", "cell": "B3", "text": "Kiểm tra", "author": "Owner" }]),
    );
    run(
        &noted.bytes,
        json!([{ "op": "reply_comment", "sheet": "Data", "cell": "B3", "text": "Đã khớp", "author": "Analyst", "at": "2026-12-10T09:00:00.00" }]),
    )
    .0
    .bytes
}

const THREADS: &str = "xl/threadedComments/threadedComment1.xml";

/// (row, col, entries) of every thread on Data.
fn threads(bytes: &[u8]) -> Vec<(u32, u32, usize)> {
    let mut wb = crate::xlsx::Workbook::open(bytes.to_vec()).unwrap();
    let part = wb.sheet_part("Data").unwrap();
    wb.read_threads(&part)
        .unwrap()
        .iter()
        .map(|t| (t.row, t.col, t.entries.len()))
        .collect()
}

#[test]
fn threaded_comments_follow_their_cells() {
    let input = thread_book();
    assert_eq!(threads(&input), [(2, 1, 2)]);
    for (ops, at) in [
        (
            json!([{ "op": "insert_cells", "sheet": "Data", "range": "B2", "shift": "down" }]),
            (3, 1),
        ),
        (
            json!([{ "op": "delete_cells", "sheet": "Data", "range": "B2", "shift": "up", "allow_ref_errors": true }]),
            (1, 1),
        ),
        (
            json!([{ "op": "insert_cells", "sheet": "Data", "range": "A3", "shift": "right" }]),
            (2, 2),
        ),
        // Outside the band the thread stays.
        (
            json!([{ "op": "insert_cells", "sheet": "Data", "range": "C3", "shift": "right" }]),
            (2, 1),
        ),
        // Entire rows and columns move it too.
        (
            json!([{ "op": "insert_rows", "sheet": "Data", "before": 2 }]),
            (3, 1),
        ),
        (
            json!([{ "op": "delete_cols", "sheet": "Data", "from": "A", "allow_ref_errors": true }]),
            (2, 0),
        ),
    ] {
        let (out, _) = run(&input, ops.clone());
        assert_eq!(threads(&out.bytes), [(at.0, at.1, 2)], "{ops}");
        // The legacy note Excel shows to older readers moved the same way.
        let m = model(&out.bytes);
        let cell = crate::xlsx::cell_name(at.0, at.1);
        assert!(
            m.sheet("Data")
                .unwrap()
                .comments
                .iter()
                .any(|c| c.starts_with(&format!("{cell}: "))),
            "{ops}"
        );
    }
}

#[test]
fn a_deleted_cells_thread_goes_with_its_part() {
    let input = thread_book();
    let (out, _) = run(
        &input,
        json!([{ "op": "delete_cells", "sheet": "Data", "range": "B3", "shift": "up", "allow_ref_errors": true }]),
    );
    assert!(threads(&out.bytes).is_empty());
    assert!(!parts(&out.bytes).contains_key(THREADS));
    let rels = part_text(&out.bytes, "xl/worksheets/_rels/sheet1.xml.rels");
    assert!(!rels.contains("threadedComment"), "{rels}");
    let types = part_text(&out.bytes, "[Content_Types].xml");
    assert!(!types.contains("threadedComment1.xml"), "{types}");
    // The persons list stays: it belongs to the workbook.
    assert!(parts(&out.bytes).contains_key("xl/persons/person.xml"));
}
