//! What a view shows of formulas that depend on the time, on synthetic workbooks whose saved values
//! are of another day.

use std::sync::Arc;

use super::super::tests::raw_book;
use super::*;
use crate::xlsx::tile_codec::{decode_tile, encode_tile};
use crate::xlsx::view::SheetRefresh;

/// Some writers escape the quotes of a sheet's name.
#[test]
fn a_sheet_named_in_escaped_quotes_is_followed() {
    let bytes = book(&[
        page(&[("A1", "><f>T!A1+1</f><v>1</v>")]),
        page(&[("A1", "><f>&apos;U&apos;!A1*2</f><v>2</v>")]),
        page(&[("A1", "><f>TODAY()-46000</f><v>3</v>")]),
    ]);
    let wb = open(&bytes, noon());
    assert_eq!(shown(&wb, "S", &["A1"]), ["193"]);
}

/// Noon of 2026-03-15.
pub(in crate::xlsx) fn noon() -> Option<LocalTime> {
    LocalTime::new(2026, 3, 15, 12, 0, 0)
}
const TODAY: f64 = 46_096.0;

/// `cells`: reference and all that follows it in `<c r="A1"`, by rows.
pub(in crate::xlsx) fn page(cells: &[(&str, &str)]) -> String {
    let mut rows: std::collections::BTreeMap<u32, String> = Default::default();
    for (at, inner) in cells {
        let row = at.trim_start_matches(|c: char| c.is_ascii_alphabetic());
        let cell = format!(r#"<c r="{at}"{inner}</c>"#);
        *rows.entry(row.parse().unwrap()).or_default() += &cell;
    }
    let rows: String = rows
        .iter()
        .map(|(r, c)| format!(r#"<row r="{r}">{c}</row>"#))
        .collect();
    format!("<sheetData>{rows}</sheetData>")
}

/// A workbook of `bodies`, on sheets `S`, `T` and `U`, with `extra` in the workbook part. A
/// spreadsheet has calculated it: it does not ask to be calculated.
pub(in crate::xlsx) fn book_with(bodies: &[String], extra: &str) -> Vec<u8> {
    let bodies: Vec<&str> = bodies.iter().map(String::as_str).collect();
    raw_book(&["S", "T", "U"][..bodies.len()], &bodies, |x| {
        let x = x.replace(r#" fullCalcOnLoad="1""#, "");
        x.replace("</sheets>", &format!("</sheets>{extra}"))
    })
}

/// A workbook of one sheet that counts its days from 1904.
pub(in crate::xlsx) fn book_1904(body: String) -> Vec<u8> {
    raw_book(&["S"], &[&body], |x| {
        assert!(!x.contains("date1904"));
        let (from, to) = match x.contains("<workbookPr ") {
            true => ("<workbookPr ", r#"<workbookPr date1904="1" "#),
            false => ("<sheets>", r#"<workbookPr date1904="1"/><sheets>"#),
        };
        x.replace(from, to)
    })
}

pub(in crate::xlsx) fn book(bodies: &[String]) -> Vec<u8> {
    book_with(bodies, "")
}

fn open(bytes: &[u8], clock: Option<LocalTime>) -> ViewWorkbook {
    let wb = ViewWorkbook::from_bytes(bytes.to_vec()).unwrap();
    wb.with_clock(clock)
}

/// What the cells of a sheet show, `?` behind one that may be out of date.
fn shown(wb: &ViewWorkbook, name: &str, cells: &[&str]) -> Vec<String> {
    let page = wb.sheet(name).unwrap();
    let show = |at: &&str| {
        let at = CellRange::parse(at).unwrap();
        let (row, col) = (at.first_row, at.first_col);
        let value = match page.cell(row, col).map(|c| c.value) {
            Some(CellValue::Number(n)) => n.to_string(),
            Some(CellValue::Text(t) | CellValue::Error(t)) => t.to_string(),
            Some(CellValue::Bool(b)) => b.to_string(),
            Some(CellValue::Empty) | None => "-".to_string(),
        };
        let mark = if page.is_outdated(row, col) { "?" } else { "" };
        format!("{value}{mark}")
    };
    cells.iter().map(show).collect()
}

fn due() -> Vec<u8> {
    book(&[page(&[
        ("A1", "><v>46090</v>"),
        ("B1", "><f>TODAY()-A1</f><v>1</v>"),
        (
            "C1",
            r#" t="str"><f>IF(A1&lt;TODAY(),"late","ok")</f><v>ok</v>"#,
        ),
        ("D1", "><f>YEAR(TODAY())</f><v>2025</v>"),
        ("E1", "><f>NOW()</f><v>46000.25</v>"),
        ("F1", r#" t="b"><f>TODAY()&gt;A1</f><v>0</v>"#),
        ("A2", "><f>SUM(B1:B1)*2</f><v>2</v>"),
        ("B2", "><f>A1+1</f><v>7</v>"),
        ("C2", "><f>RAND()</f><v>0.5</v>"),
    ])])
}

const DUE: [&str; 9] = ["A1", "B1", "C1", "D1", "E1", "F1", "A2", "B2", "C2"];

#[test]
fn a_view_shows_the_day_it_was_told() {
    let bytes = due();
    let wb = open(&bytes, noon());
    // B2 does not depend on the time: what the file says, although the evaluator has 46091.
    assert_eq!(
        shown(&wb, "S", &DUE),
        ["46090", "6", "late", "2026", "46096.5", "true", "12", "7", "0.5"]
    );
    // Without a clock, the file.
    let saved = [
        "46090", "1", "ok", "2025", "46000.25", "false", "2", "7", "0.5",
    ];
    assert_eq!(shown(&open(&bytes, None), "S", &DUE), saved);
    let told = open(&bytes, noon()).with_clock(None);
    assert_eq!(shown(&told, "S", &DUE), saved);
}

/// The note of a computed cell says that the file has no value. That is not so here.
#[test]
fn a_new_value_is_no_computed_one() {
    let wb = open(&due(), noon());
    let sheet = wb.sheet("S").unwrap();
    assert!((0..6).all(|col| sheet.computed_cell(0, col).is_none()));
    let table = wb.style_table(Default::default()).unwrap();
    let tile = decode_tile(&encode_tile(&sheet, &table, 0, 0..2, 0..6)).unwrap();
    assert!(tile.computed.is_empty() && tile.outdated.is_empty());
    // Find and the sums under a selection see what the grid shows.
    let scanned: Vec<_> = sheet.scan_values(0..1, 1..2).map(|c| c.value).collect();
    assert_eq!(scanned, [CellValue::Number(6.0)]);
}

#[test]
fn other_sheets_follow_at_the_same_moment() {
    let bytes = book(&[
        page(&[("A1", "><f>T!A1+1</f><v>1</v>")]),
        page(&[("A1", "><f>'U'!A1*2</f><v>2</v>"), ("B1", "><v>5</v>")]),
        page(&[
            ("A1", "><f>TODAY()-46000</f><v>3</v>"),
            ("B1", "><f>NOW()</f><v>46000</v>"),
        ]),
    ]);
    let wb = open(&bytes, noon());
    assert_eq!(shown(&wb, "S", &["A1"]), ["193"]);
    assert_eq!(shown(&wb, "T", &["A1", "B1"]), ["192", "5"]);
    assert_eq!(shown(&wb, "U", &["A1", "B1"]), ["96", "46096.5"]);
    // In the other order of reading.
    let wb = open(&bytes, noon());
    assert_eq!(shown(&wb, "U", &["A1"]), ["96"]);
    assert_eq!(shown(&wb, "T", &["A1"]), ["192"]);
    assert_eq!(shown(&wb, "S", &["A1"]), ["193"]);
}

#[test]
fn midnight_and_the_1904_system() {
    let body = page(&[
        ("A1", "><f>NOW()</f><v>1</v>"),
        ("B1", "><f>INT(A1)-TODAY()</f><v>1</v>"),
        ("C1", "><f>DAY(TODAY())</f><v>1</v>"),
    ]);
    let cells = ["A1", "B1", "C1"];
    let bytes = book(std::slice::from_ref(&body));
    let before = LocalTime::new(2026, 3, 15, 23, 59, 59);
    let last = shown(&open(&bytes, before), "S", &cells);
    assert_eq!(last[1..], ["0", "15"]);
    assert!(last[0].starts_with("46096.99998"), "{last:?}");
    let after = LocalTime::new(2026, 3, 16, 0, 0, 0);
    let next = shown(&open(&bytes, after), "S", &cells);
    assert_eq!(next, ["46097", "0", "16"]);

    let bytes = book_1904(body);
    let wb = open(&bytes, noon());
    assert!(wb.date1904());
    assert_eq!(shown(&wb, "S", &cells), ["44634.5", "0", "15"]);
}

#[test]
fn names_shared_formulas_and_tables() {
    let names = "<definedNames>\
        <definedName name=\"Day\">T!$A$1</definedName>\
        <definedName name=\"Now_\">TODAY()</definedName>\
        <definedName name=\"Limit\">TODAY()-30</definedName>\
        <definedName name=\"Moving\">OFFSET(T!$A$1,0,0)</definedName>\
        <definedName name=\"Apart\">OFFSET(U!$A$1,0,0)</definedName>\
        </definedNames>";
    let bytes = book_with(
        &[
            page(&[
                ("A1", "><v>1</v>"),
                ("A2", "><v>2</v>"),
                ("A3", "><v>3</v>"),
                (
                    "B1",
                    r#"><f t="shared" ref="B1:B3" si="0">TODAY()-A1</f><v>1</v>"#,
                ),
                ("B2", r#"><f t="shared" si="0"/><v>1</v>"#),
                ("B3", r#"><f t="shared" si="0"/><v>1</v>"#),
                ("C1", "><f>Day+1</f><v>1</v>"),
                ("C2", "><f>Now_-46000</f><v>1</v>"),
                // Not resolved here: they may be of another day. The last one reads no such cell.
                ("D1", "><f>Limit+1</f><v>7</v>"),
                ("D2", "><f>SUM(Moving)</f><v>8</v>"),
                ("D3", "><f>SUM(Apart)</f><v>9</v>"),
                ("E1", "><f>D1*2</f><v>14</v>"),
            ]),
            page(&[("A1", "><f>TODAY()</f><v>46000</v>")]),
            page(&[("A1", "><v>4</v>")]),
        ],
        names,
    );
    let wb = open(&bytes, noon());
    assert_eq!(
        shown(&wb, "S", &["B1", "B2", "B3", "C1", "C2"]),
        ["46095", "46094", "46093", "46097", "96"]
    );
    assert_eq!(
        shown(&wb, "S", &["D1", "D2", "D3", "E1"]),
        ["7?", "8?", "9", "14?"]
    );
    assert!(!shown(&open(&bytes, None), "S", &["D1", "D2", "E1"])
        .iter()
        .any(|s| s.contains('?')));

    // A column of a table on another sheet.
    let mut out = rust_xlsxwriter::Workbook::new();
    let data = out.add_worksheet().set_name("Data").unwrap();
    data.write(0, 0, "Age").unwrap();
    for row in 1..4 {
        let age = rust_xlsxwriter::Formula::new("=TODAY()-46000").set_result("5");
        data.write_formula(row, 0, age).unwrap();
    }
    let table = rust_xlsxwriter::Table::new().set_name("Bills");
    data.add_table(0, 0, 3, 0, &table).unwrap();
    let sum = out.add_worksheet().set_name("Sum").unwrap();
    let total = rust_xlsxwriter::Formula::new("=SUM(Bills[Age])").set_result("15");
    sum.write_formula(0, 0, total).unwrap();
    let wb = open(&out.save_to_buffer().unwrap(), noon());
    assert_eq!(shown(&wb, "Sum", &["A1"]), ["288"]);
}

#[test]
fn a_value_that_is_not_sure_stays_and_is_marked() {
    let bytes = book(&[page(&[
        ("A1", "><f>TODAY()</f><v>46000</v>"),
        // A function the evaluator does not have.
        ("B1", "><f>PROB(A1,C5:C7,D5:D7)</f><v>3</v>"),
        ("C1", "><f>B1+1</f><v>4</v>"),
        ("D1", "><f>IFERROR(B1,0)+A1</f><v>46003</v>"),
        ("E1", "><f>SUM(A1:B1)</f><v>46003</v>"),
        // No saved value: from the one that is kept, as in a view without a clock.
        ("A2", "><f>B1*2</f><v/>"),
        ("B2", "><f>A1*2</f><v/>"),
        ("C2", "><f>PROB(A1,1,1)</f><v/>"),
        // Surely an error now, and perhaps one.
        ("D2", "><f>1/(A1-46096)</f><v>2</v>"),
        ("E2", "><f>MATCH(A1,C5:C7,0)</f><v>1</v>"),
        // What it reads is found in a text; a name is not calculated here, and may be the cell.
        ("A3", r#"><f>INDIRECT("A1")</f><v>46000</v>"#),
        ("E3", r#"><f>INDIRECT("Name")</f><v>46000</v>"#),
        ("B3", "><f>PROB(1,C5:C7,D5:D7)</f><v>3</v>"),
        // Reads itself.
        ("C3", "><f>D3+A1</f><v>1</v>"),
        ("D3", "><f>C3</f><v>1</v>"),
    ])]);
    let wb = open(&bytes, noon());
    assert_eq!(
        shown(&wb, "S", &["A1", "B1", "C1", "D1", "E1"]),
        ["46096", "3?", "4?", "46003?", "46003?"]
    );
    assert_eq!(
        shown(&wb, "S", &["A2", "B2", "C2", "D2", "E2"]),
        ["6?", "92192", NOT_COMPUTED, "2?", "1?"]
    );
    assert_eq!(
        shown(&wb, "S", &["A3", "B3", "C3", "D3", "E3"]),
        ["46096", "3", "1?", "1?", "46000?"]
    );
    let sheet = wb.sheet("S").unwrap();
    let noted: Vec<bool> = (0..5)
        .map(|c| sheet.computed_cell(1, c).is_some())
        .collect();
    assert_eq!(noted, [true, true, true, false, false]);
}

#[test]
fn an_error_that_is_sure_replaces_a_value() {
    let bytes = book(&[page(&[
        ("A1", "><f>1/(TODAY()-46096)</f><v>2</v>"),
        ("B1", r#" t="e"><f>1/(TODAY()-46000)</f><v>#DIV/0!</v>"#),
    ])]);
    let wb = open(&bytes, noon());
    assert_eq!(shown(&wb, "S", &["A1"]), ["#DIV/0!"]);
    assert_eq!(shown(&wb, "S", &["B1"]), [(1.0 / 96.0).to_string()]);
}

#[test]
fn arrays_keep_their_size() {
    let array = |range: &str, f: &str, v: &str| {
        format!(r#" cm="1"><f t="array" ref="{range}">{f}</f><v>{v}</v>"#)
    };
    let (days, more, entered) = (
        array("B1:B3", "TODAY()-A1:A3", "1"),
        array("D1:D2", "SEQUENCE(DAY(TODAY()))", "1"),
        r#"><f t="array" ref="F1:F2">A1:A2+TODAY()</f><v>5</v>"#,
    );
    let bytes = book(&[page(&[
        ("A1", "><v>1</v>"),
        ("B1", &days),
        ("C1", "><f>SUM(B1:B3)</f><v>3</v>"),
        ("D1", &more),
        ("F1", entered),
        ("G1", "><f>F2+1</f><v>7</v>"),
        ("A2", "><v>2</v>"),
        ("B2", "><v>1</v>"),
        ("D2", "><v>2</v>"),
        ("F2", "><v>6</v>"),
        ("A3", "><v>3</v>"),
        ("B3", "><v>1</v>"),
    ])]);
    let wb = open(&bytes, noon());
    assert_eq!(
        shown(&wb, "S", &["B1", "B2", "B3", "C1"]),
        ["46095", "46094", "46093", "138282"]
    );
    // 15 days would not fit in the two cells of the file, and an array that was entered as one is
    // never calculated.
    assert_eq!(
        shown(&wb, "S", &["D1", "D2", "F1", "F2", "G1"]),
        ["1?", "2?", "5?", "6?", "7?"]
    );
    let sheet = wb.sheet("S").unwrap();
    assert!(sheet.computed_cell(1, 1).is_none());
}

/// A sheet that asks to be calculated: `TODAY` is no reason for a mark in a view that knows it.
#[test]
fn marks_of_a_workbook_that_was_edited() {
    let body = page(&[
        ("A1", "><f>TODAY()</f><v>46000</v>"),
        ("B1", "><f>A1+1</f><v>46001</v>"),
        ("C1", "><f>PROB(1,A2:A3,A2:A3)</f><v>1</v>"),
        ("D1", "><f>C1+A1</f><v>46001</v>"),
    ]);
    let bytes = raw_book(&["S"], &[&body], |x| x);
    let cells = ["A1", "B1", "C1", "D1"];
    let old = open(&bytes, None);
    assert_eq!(
        shown(&old, "S", &cells),
        ["46000?", "46001?", "1?", "46001?"]
    );
    assert_eq!(
        shown(&open(&bytes, noon()), "S", &cells),
        ["46096", "46097", "1?", "46097?"]
    );
    // The view is told while a sheet of it is held.
    let held = old.sheet("S").unwrap();
    let told = old.with_clock(noon());
    assert_eq!(
        shown(&told, "S", &cells),
        ["46096", "46097", "1?", "46097?"]
    );
    assert_eq!(held.cell(0, 0).unwrap().value, CellValue::Number(46_000.0));
}

/// What a sheet names is only looked at, not read, when nothing asks for the time.
#[test]
fn a_workbook_without_the_time_is_not_calculated() {
    let bytes = book(&[
        page(&[
            ("A1", "><f>T!A1+1</f><v>9</v>"),
            ("B1", r#" t="str"><f>"TODAY"&amp;"NOW"</f><v>TODAY(</v>"#),
        ]),
        page(&[("A1", "><v>1</v>")]),
    ]);
    let wb = open(&bytes, noon());
    // The evaluator would have 2.
    assert_eq!(shown(&wb, "S", &["A1", "B1"]), ["9", "TODAY("]);
    let sheet = wb.sheet("S").unwrap();
    assert!(!sheet.is_calculated());
    // Only the text of `B1` sent it to the second sheet.
    let quiet = book(&[
        page(&[("A1", "><f>T!A1+1</f><v>9</v>")]),
        page(&[("A1", "><v>1</v>")]),
    ]);
    let wb = open(&quiet, noon());
    assert_eq!(shown(&wb, "S", &["A1"]), ["9"]);
    assert_eq!(wb.parsed_sheet_count(), 1);
}

/// A sheet that names another whose own formulas reach the time only through a third one, a quoted
/// name or a name.
#[test]
fn what_a_sheet_names_is_found_in_its_text() {
    let look = |text: &str| {
        let mut seen = Seen::default();
        seen.look(text.as_bytes());
        (
            seen.time,
            seen.any,
            seen.sheets.into_iter().collect::<Vec<_>>(),
        )
    };
    let named = |names: &[&str]| (false, false, names.iter().map(|n| n.to_string()).collect());
    assert_eq!(look("SUM(A1:B2)"), named(&[]));
    assert_eq!(look("T!A1+'My Sheet'!B2+T!C1"), named(&["MY SHEET", "T"]));
    assert_eq!(look("'It''s'!A1"), named(&["IT'S"]));
    assert_eq!(look("Größe!A1"), named(&["GRÖSSE"]));
    assert!(look("Jan:Dec!A1").1 && look("Sales[Qty]").1 && look("'a &amp; b'!A1").1);
    assert!(look("&apos;My Sheet&apos;!B2").1 && look("&#39;My Sheet&#39;!B2").1);
    assert!(look("1+Today()").0);
    // A name may be cut by the end of a piece: the next one starts before it.
    const { assert!(AGAIN > 4 * 31 * 6) };
}

#[test]
fn a_large_part_is_searched_in_pieces() {
    let mut rows = String::new();
    for r in 1..=60_000 {
        rows += &format!(r#"<row r="{r}"><c r="A{r}"><v>{r}</v></c></row>"#);
    }
    let last = r#"<row r="60001"><c r="A60001"><f>TODAY()-A1</f><v>1</v></c></row>"#;
    let bytes = book(&[
        page(&[("A1", "><f>SUM(T!A60000:A60001)</f><v>1</v>")]),
        format!("<sheetData>{rows}{last}</sheetData>"),
    ]);
    let wb = open(&bytes, noon());
    assert!(wb.search(1).unwrap().time);
    assert_eq!(
        shown(&wb, "S", &["A1"]),
        [(60_000.0 + TODAY - 1.0).to_string()]
    );
}

/// The head of a large sheet does not show another day until the rest is read.
#[test]
fn a_head_with_the_time_is_the_whole_sheet() {
    let mut rows = r#"<row r="1"><c r="A1"><f>TODAY()</f><v>46000</v></c></row>"#.to_string();
    for r in 2..=400 {
        rows += &format!(r#"<row r="{r}"><c r="A{r}"><v>{r}</v></c></row>"#);
    }
    let bytes = book(&[format!("<sheetData>{rows}</sheetData>")]);
    let head = |clock| open(&bytes, clock).sheet_head_with(0, 10, 10).unwrap();
    assert!(!head(None).complete());
    let whole = head(noon());
    assert!(whole.complete());
    assert_eq!(
        whole.sheet.cell(0, 0).unwrap().value,
        CellValue::Number(TODAY)
    );
}

/// The view after an edit takes its own moment, also for the sheets it shares with the one before.
#[test]
fn the_view_after_an_edit_has_its_own_moment() {
    let dir = std::env::temp_dir().join(format!("amba-live-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("a.xlsx");
    let body = page(&[("A1", "><v>1</v>")]);
    let dated = page(&[("A1", "><v>2</v>")]);
    let input = book(&[body, dated]);
    std::fs::write(&path, &input).unwrap();
    let wb = ViewWorkbook::open(&path).unwrap().with_clock(noon());
    let (first, second) = (wb.sheet_at(0).unwrap(), wb.sheet_at(1).unwrap());

    // The first formula that asks for the time is spliced in.
    let ops = serde_json::json!([{ "op": "set_cells", "sheet": "S",
        "cells": [{ "ref": "B1", "formula": "TODAY()-A1" }] }]);
    let ops = crate::xlsx::ops::parse_ops(&ops).unwrap();
    let later = LocalTime::new(2026, 3, 16, 8, 0, 0);
    let made = crate::xlsx::cell_patch::edit_cells_fast_at(&input, &ops, later).unwrap();
    let made = made.expect("such an edit is spliced");
    std::fs::write(&path, &made.bytes).unwrap();
    let (next, how) = wb
        .with_sheet_cells_patched(&path, &made.patch, Some(&first))
        .unwrap();
    assert_eq!(how, SheetRefresh::Patched);
    assert_eq!(next.clock(), noon());
    let next = next.with_clock(later);
    assert_eq!(shown(&next, "S", &["B1"]), ["46096"]);
    // Nothing on it depends on the time: it was not read again.
    assert!(Arc::ptr_eq(&second, &next.sheet_at(1).unwrap()));

    let held = next.sheet_at(0).unwrap();
    let resized = next.with_sheet_sizes_at(&path, 1, None, &[]).unwrap();
    let resized = resized.with_clock(LocalTime::new(2026, 3, 20, 8, 0, 0));
    assert_eq!(shown(&resized, "S", &["B1"]), ["46100"]);
    assert_eq!(held.cell(0, 1).unwrap().value, CellValue::Number(TODAY));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_format_for_a_period_goes_by_the_moment_of_the_view() {
    let body = page(&[("A1", "><v>46096</v>"), ("B1", "><v>46000</v>")])
        + r#"<conditionalFormatting sqref="A1:B1"><cfRule type="timePeriod" timePeriod="today" priority="1" dxfId="0"><formula>FLOOR(A1,1)=TODAY()</formula></cfRule></conditionalFormatting>"#;
    let wb = open(&book(&[body]), noon());
    let sheet = wb.sheet("S").unwrap();
    let format = &sheet.conditional_formats()[0];
    let hit = |col| format.rules[0].evaluate((1, 1), 1, col, &*sheet);
    assert_eq!((hit(1), hit(2)), (Some(true), Some(false)));
}

/// What a clock costs, for `cargo test --lib live::tests::cost -- --ignored --nocapture`: 400,000 cells
/// on two sheets, a quarter of them formulas, without the time and with it.
#[test]
#[ignore = "a measurement"]
fn cost_of_a_clock() {
    let rows = 100_000u32;
    let body = |due: &str, total: &str| {
        let mut out = String::from("<sheetData>");
        for r in 1..=rows {
            out += &format!(
                r#"<row r="{r}"><c r="A{r}"><v>{}</v></c><c r="B{r}"><v>{r}</v></c><c r="C{r}"><f>{}</f><v>1</v></c><c r="D{r}"><v>7</v></c></row>"#,
                45_000 + r % 2_000,
                due.replace("A1", &format!("A{r}")),
            );
        }
        out += &format!(
            r#"<row r="{}"><c r="A{0}"><f>{total}</f><v>1</v></c></row>"#,
            rows + 1
        );
        out + "</sheetData>"
    };
    let other = "SUM(S!C1:C100)";
    let without = book(&[body("B1+A1", "SUM(T!C1:C100000)"), body("B1*2", other)]);
    let with = book(&[body("TODAY()-A1", "SUM(T!C1:C100000)"), body("B1*2", other)]);
    for (name, bytes) in [("without TODAY", &without), ("100,000 TODAY()-A1", &with)] {
        for clock in [None, noon(), None, noon()] {
            let wb = open(bytes, clock);
            let t = std::time::Instant::now();
            let sheet = wb.sheet_at(0).unwrap();
            let first = t.elapsed();
            let t = std::time::Instant::now();
            wb.sheet_at(1).unwrap();
            println!(
                "{name}, clock {}: first sheet {first:?}, second {:?}, calculated {}",
                clock.is_some(),
                t.elapsed(),
                sheet.is_calculated()
            );
        }
        let ops = serde_json::json!([{ "op": "set_cells", "sheet": "S",
            "cells": [{ "ref": "F1", "value": 1 }] }]);
        let ops = crate::xlsx::ops::parse_ops(&ops).unwrap();
        for clock in [None, noon()] {
            let t = std::time::Instant::now();
            let fast = crate::xlsx::cell_patch::edit_cells_fast_at(bytes, &ops, clock).unwrap();
            let splice = fast.is_some();
            if !splice {
                crate::edit::edit_at(bytes, &ops, false, clock, |_| Ok(())).unwrap();
            }
            println!(
                "{name}, clock {}: edit {:?}, spliced {splice}",
                clock.is_some(),
                t.elapsed()
            );
        }
    }
}

/// A subtotal leaves the subtotals in its range out and the rows that are hidden, on its own sheet and on
/// another one.
#[test]
fn subtotals_are_not_counted_twice() {
    let of = |f: &str| format!("><f>{f}</f><v>1</v>");
    let none = |f: &str| format!("><f>{f}</f>");
    let data = page(&[
        ("A1", "><f>TODAY()-46000</f><v>3</v>"),
        ("A2", "><f>SUBTOTAL(9,A3:A4)</f><v>5</v>"),
        ("A3", "><v>2</v>"),
        ("A4", "><v>3</v>"),
        ("B1", &of("SUBTOTAL(9,A1:A4)")),
        ("B2", &none("SUBTOTAL(9,A1:A4)")),
    ]);
    let data = data.replace(r#"<row r="4">"#, r#"<row r="4" hidden="1">"#);
    let sums = page(&[
        ("A1", &of("SUBTOTAL(9,S!A1:A4)")),
        ("A2", &none("SUBTOTAL(9,S!A1:A4)")),
        ("A3", &of("SUBTOTAL(109,S!A1:A4)")),
        ("A4", &none("SUBTOTAL(109,S!A2:A4)")),
    ]);
    let wb = open(&book(&[data, sums]), noon());
    assert_eq!(shown(&wb, "S", &["A1", "B1", "B2"]), ["96", "101", "101"]);
    let all = shown(&wb, "T", &["A1", "A2", "A3", "A4"]);
    assert_eq!(all, ["101", "101", "98", "2"]);
}

/// The view reads only the rows that the formulas name: not so where they find their cells.
#[test]
fn cells_that_a_formula_finds_are_read() {
    let wb = open(
        &book(&[page(&[
            ("A1", "><f>TODAY()</f><v>46000</v>"),
            ("B1", "><f>OFFSET(A1,30,0)+A1*0</f><v>7</v>"),
            ("C1", r#"><f>INDIRECT("A"&amp;31)+A1*0</f><v>7</v>"#),
            ("A31", "><v>7</v>"),
        ])]),
        noon(),
    );
    assert_eq!(shown(&wb, "S", &["A1", "B1", "C1"]), ["46096", "7", "7"]);
}
