//! TASK-543: `set_range` patches a block of a workbook in place; other sheets, styles and
//! formulas stay intact and dependent formulas are recalculated (ADR-054).

use serde_json::json;

use super::test_support::*;

#[test]
fn set_range_patches_a_block_and_keeps_the_rest() {
    let input = small_book();
    let (out, gate) = run(
        &input,
        json!([{ "op": "set_range", "sheet": "Data", "start": "B2", "rows": [
            [100, null],
            [200, 3],
            ["=B2+B3", null]
        ] }]),
    );
    assert!(gate.ok);
    let (o, m) = (model(&input), model(&out.bytes));
    assert_eq!(value(&m, "Data", "B2"), "100");
    assert_eq!(value(&m, "Data", "C3"), "3");
    assert_eq!(
        value(&m, "Data", "C2"),
        value(&o, "Data", "C2"),
        "null keeps the cell"
    );
    assert_eq!(formula(&m, "Data", "B4"), "B2+B3");
    assert_eq!(
        formula(&m, "Data", "D2"),
        "B2*C2",
        "untouched formulas stay"
    );
    assert_eq!(
        cell(&m, "Data", "C3").unwrap().style,
        cell(&o, "Data", "C3").unwrap().style,
        "the cell keeps its format"
    );
    assert!(out.recalc.updated >= 1, "{:?}", out.recalc);
    let data = part_text(&out.bytes, "xl/worksheets/sheet1.xml");
    assert!(
        data.contains("<v>250</v>"),
        "dependent D2 recalculated to 100 × 2.5: {data}"
    );
    let (pi, po) = (parts(&input), parts(&out.bytes));
    for part in [
        "xl/worksheets/sheet3.xml",
        "xl/worksheets/sheet4.xml",
        "xl/styles.xml",
    ] {
        assert_eq!(pi.get(part), po.get(part), "{part} must be byte-identical");
    }
}

#[test]
fn set_range_fills_a_new_sheet() {
    let input = small_book();
    let (out, _) = run(
        &input,
        json!([
            { "op": "add_sheet", "name": "Đối chiếu" },
            { "op": "set_range", "sheet": "Đối chiếu", "rows": [["Khoản", "Số tiền"], ["Tổng SL", "=SUM(Data!B2:B5)"]] }
        ]),
    );
    let m = model(&out.bytes);
    assert_eq!(value(&m, "Đối chiếu", "A1"), "Khoản");
    assert_eq!(formula(&m, "Đối chiếu", "B2"), "SUM(Data!B2:B5)");
    assert!(out.recalc.evaluated >= 1, "{:?}", out.recalc);
    assert!(try_run(
        &input,
        json!([{ "op": "set_range", "sheet": "Data", "start": "ZZZZ1", "rows": [[1]] }])
    )
    .is_err());
}
