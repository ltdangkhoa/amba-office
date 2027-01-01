use serde_json::{json, Value};

use super::*;
use crate::edit::edit_xlsx_bytes;
use crate::gate::verify_xlsx_edit;
use crate::gate_sizes::verify_hidden_patch;
use crate::verifier::package::Package;
use crate::xlsx::ops::parse_ops;
use crate::xlsx::view::ViewWorkbook;

const PART: &str = "xl/worksheets/sheet1.xml";
const HEAD: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">"#;
/// Widths of A to C and E, a row of 30 points, no row 3, and a total that leaves hidden rows out.
const BODY: &str = r#"<sheetFormatPr defaultColWidth="11" defaultRowHeight="15"/><cols><col min="1" max="3" width="20" style="1" customWidth="1"/><col min="5" max="5" width="0" hidden="1" customWidth="1"/></cols><sheetData><row r="1"><c r="A1"><v>1</v></c></row><row r="2" ht="30" customHeight="1"><c r="A2"><v>2</v></c></row><row r="4"><c r="A4"><v>4</v></c></row><row r="5"><c r="A5"><f>FN</f><v>7</v></c></row></sheetData></worksheet>"#;

fn book(body: &str) -> Vec<u8> {
    let mut wb = rust_xlsxwriter::Workbook::new();
    let bold = rust_xlsxwriter::Format::new().set_bold();
    wb.add_worksheet()
        .set_name("S")
        .unwrap()
        .write_with_format(0, 0, "x", &bold)
        .unwrap();
    let mut p = Package::open(wb.save_to_buffer().unwrap()).unwrap();
    p.write(PART, format!("{HEAD}{body}").into_bytes());
    let xml = p.read_str("xl/workbook.xml").unwrap();
    let xml = xml.replace("calcId=\"124519\"", "calcId=\"191029\"");
    p.write("xl/workbook.xml", xml.into_bytes());
    p.save().unwrap()
}

fn plain() -> Vec<u8> {
    book(&BODY.replace("FN", "SUM(A1:A4)"))
}

fn sheet(bytes: &[u8]) -> String {
    Package::open(bytes.to_vec())
        .unwrap()
        .read_str(PART)
        .unwrap()
}

/// The book after `ops`, which the full gate lets through, and how many formulas were calculated.
fn edited(book: &[u8], ops: Value) -> (Vec<u8>, usize) {
    let e = edit_xlsx_bytes(book, &parse_ops(&ops).unwrap()).unwrap();
    let gate = verify_xlsx_edit(book, &e.bytes, &e.scope);
    assert!(gate.ok, "{:?}", gate.problems);
    (e.bytes, e.recalc.evaluated)
}

fn op(rows: Option<&str>, cols: Option<&str>, hidden: bool) -> Value {
    json!([{ "op": "set_lines_hidden", "sheet": "S", "rows": rows, "cols": cols, "hidden": hidden }])
}

/// Which of the first 7 columns and rows are hidden, and the sizes of all of them.
fn shown(bytes: &[u8]) -> (String, String, Vec<f64>, Vec<f64>) {
    let wb = ViewWorkbook::from_bytes(bytes.to_vec()).unwrap();
    let s = wb.sheet("S").unwrap();
    let marks =
        |hidden: &dyn Fn(u32) -> bool| (0..7).map(|i| if hidden(i) { '-' } else { 'o' }).collect();
    (
        marks(&|c| s.col_hidden(c)),
        marks(&|r| s.row_hidden(r)),
        (0..7).map(|c| s.col_width(c)).collect(),
        (0..7).map(|r| s.row_height(r)).collect(),
    )
}

#[test]
fn hidden_lines_come_back_with_the_size_they_had() {
    let file = plain();
    let before = shown(&file);
    assert_eq!(
        (before.0.as_str(), before.1.as_str()),
        ("oooo-oo", "ooooooo")
    );
    let (hid, n) = edited(&file, op(Some("2:3"), Some("B:D"), true));
    assert_eq!(n, 0, "nothing is calculated");
    let now = shown(&hid);
    assert_eq!((now.0.as_str(), now.1.as_str()), ("o----oo", "o--oooo"));
    let (back, _) = edited(&hid, op(Some("1:5"), Some("A:F"), false));
    let after = shown(&back);
    assert_eq!((after.0.as_str(), after.1.as_str()), ("ooooooo", "ooooooo"));
    assert_eq!(
        (after.2[..4].to_vec(), after.3),
        (before.2[..4].to_vec(), before.3)
    );
    assert_eq!(after.2[4], 11.0, "a width of 0 is none");
    assert!(!sheet(&back).contains("<row r=\"3\""), "{}", sheet(&back));
}

#[test]
fn the_text_of_the_sheet_is_changed_as_the_engine_changes_it() {
    let file = plain();
    let xml = sheet(&file);
    let cases = [
        (HiddenLines::Cols(1..=3), true, op(None, Some("B:D"), true)),
        (HiddenLines::Cols(4..=4), false, op(None, Some("E"), false)),
        (
            HiddenLines::Cols(0..=16_383),
            true,
            op(None, Some("A:XFD"), true),
        ),
        (HiddenLines::Rows(0..=1), true, op(Some("1:2"), None, true)),
        (HiddenLines::Rows(3..=3), true, op(Some("4"), None, true)),
        (
            HiddenLines::Rows(0..=9),
            false,
            op(Some("1:10"), None, false),
        ),
    ];
    for (lines, hidden, ops) in cases {
        let p = patch_hidden(xml.as_bytes(), &lines, hidden)
            .unwrap()
            .unwrap();
        let text = String::from_utf8(p.xml.clone()).unwrap();
        let mut made = Package::open(file.clone()).unwrap();
        made.write(PART, p.xml.clone());
        let made = made.save().unwrap();
        assert_eq!(shown(&made), shown(&edited(&file, ops).0), "{lines:?}");
        let check = |out: &str, lines: &HiddenLines, hidden: bool| {
            let mut z = Package::open(file.clone()).unwrap();
            z.write(PART, out.as_bytes().to_vec());
            let z = z.save().unwrap();
            verify_hidden_patch(
                &file,
                &z,
                PART,
                xml.as_bytes(),
                out.as_bytes(),
                lines,
                hidden,
            )
        };
        let gate = check(&text, &lines, hidden);
        assert!(gate.ok, "{lines:?} {:?}", gate.problems);
        // The gate tells a change that was not asked for, and one that is missing.
        assert!(!check(&text.replace("<v>4</v>", "<v>5</v>"), &lines, hidden).ok);
        if text != xml {
            assert!(!check(&text, &lines, !hidden).ok, "{lines:?}");
            assert!(
                !check(&text, &HiddenLines::Cols(9..=9), hidden).ok,
                "{lines:?}"
            );
            assert!(
                !check(&text, &HiddenLines::Rows(8..=8), hidden).ok,
                "{lines:?}"
            );
        }
    }
    // Row 3 is not in the sheet.
    for rows in [1..=2, 2..=2, 4..=5, 1..=MAX_ROW] {
        let p = patch_hidden(xml.as_bytes(), &HiddenLines::Rows(rows.clone()), true).unwrap();
        assert!(p.is_none(), "{rows:?}");
    }
}

#[test]
fn rows_down_to_the_end_are_hidden_by_the_sheet() {
    let file = plain();
    let before = shown(&file);
    let (hid, _) = edited(&file, op(Some("4:1048576"), None, true));
    assert_eq!(shown(&hid).1, "ooo----");
    let text = sheet(&hid);
    assert!(
        text.contains("zeroHeight=\"1\"") && text.contains("<row r=\"3\" hidden=\"0\"/>"),
        "{text}"
    );
    assert!(text.len() < BODY.len() + 400, "{text}");
    // Some of them again, one that the sheet does not list among them.
    let (some, _) = edited(&hid, op(Some("5:6"), None, false));
    assert_eq!(shown(&some).1, "ooo-oo-");
    assert!(
        patch_hidden(text.as_bytes(), &HiddenLines::Rows(4..=5), false)
            .unwrap()
            .is_none()
    );
    let (all, _) = edited(&some, op(Some("1:1048576"), None, false));
    assert_eq!(
        (shown(&all).1.as_str(), shown(&all).3),
        ("ooooooo", before.3)
    );
    assert!(!sheet(&all).contains("zeroHeight"), "{}", sheet(&all));
    // Shown to the end only: what was hidden above stays so.
    let (end, _) = edited(&hid, op(Some("6:1048576"), None, false));
    assert_eq!(shown(&end).1, "ooo--oo");
}

#[test]
fn a_total_of_the_rows_shown_is_calculated_again() {
    let (hid, _) = edited(
        &book(&BODY.replace("FN", "SUBTOTAL(109,A1:A4)")),
        op(Some("2"), None, true),
    );
    assert!(sheet(&hid).contains("<v>5</v>"), "{}", sheet(&hid));
    let (back, _) = edited(&hid, op(Some("2"), None, false));
    assert!(sheet(&back).contains("<v>7</v>"), "{}", sheet(&back));
    // Columns hide nothing from it.
    assert_eq!(edited(&hid, op(None, Some("A"), true)).1, 0);
    // One that is not calculated here is left for the program that opens the file.
    let (hid, _) = edited(
        &book(&BODY.replace("FN", "AGGREGATE(9,5,A1:A4)")),
        op(Some("2"), None, true),
    );
    assert!(
        sheet(&hid).contains("<f ca=\"1\">AGGREGATE"),
        "{}",
        sheet(&hid)
    );
}

#[test]
fn what_is_no_row_or_column_is_refused() {
    let bad = [
        op(None, None, true),
        op(Some("0"), None, true),
        op(Some("1:1048577"), None, true),
        op(None, Some("A:XFE"), true),
        op(None, Some("3"), true),
        // Too many rows that are not there.
        op(Some("10:900000"), None, true),
    ];
    for ops in bad {
        assert!(
            edit_xlsx_bytes(&plain(), &parse_ops(&ops).unwrap()).is_err(),
            "{ops}"
        );
    }
    assert_eq!((cols_of("$D:b"), rows_of("7:3")), (Ok(1..=3), Ok(2..=6)));
}
