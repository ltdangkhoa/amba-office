//! Pastes as operations, and the codes and texts of their refusals, which apps show and choose
//! messages by.

use amba_office::xlsx::test_support::small_book;
use amba_office::xlsx::view::CellValue;
use serde_json::json;

use super::*;
use crate::test_store::{refusal, Desk};

fn area(first_row: u32, first_col: u32, last_row: u32, last_col: u32) -> CellArea {
    CellArea {
        first_row,
        first_col,
        last_row,
        last_col,
    }
}

fn cell(row: u32, col: u32, value: &str) -> PasteCell {
    PasteCell::new(row, col, value)
}

fn cut(sheet: &str, a: CellArea) -> CutSource {
    CutSource {
        sheet: sheet.into(),
        first_row: a.first_row,
        first_col: a.first_col,
        last_row: a.last_row,
        last_col: a.last_col,
    }
}

fn number(wb: &ViewWorkbook, row: u32, col: u32) -> Option<f64> {
    match wb.sheet("Data").unwrap().cell(row, col)?.value {
        CellValue::Number(n) => Some(n),
        _ => None,
    }
}

/// More cells than a session lets a person type at once: operations have no such limit.
#[test]
fn a_paste_with_formats_and_merges_is_one_write_and_undone_in_one_step() {
    let d = Desk::new("a.xlsx", small_book());
    let mut cells: Vec<PasteCell> = (0..1_200)
        .map(|i| cell(20 + i / 10, i % 10, &i.to_string()))
        .collect();
    assert!(cells.len() > crate::Limits::default().edit_cells);
    cells[0].style = Some(serde_json::from_value(json!({ "bold": true })).unwrap());
    cells[5] = PasteCell {
        from: Some([1, 3]),
        style_from: Some("Data!D2".into()),
        ..cell(20, 5, "=B2*C2")
    };
    cells[11].value = String::new();
    let merges = [area(21, 0, 21, 1)];
    let p = Paste::new("Data", &cells, Locale::EnUs).with_merges(&merges);
    let plan = plan_paste(&d.view(), &p).unwrap();
    assert_eq!(plan.area, area(20, 0, 139, 9));
    let saved = d.apply_and_undo(&plan.ops);
    let s = saved.sheet("Data").unwrap();
    assert_eq!(number(&saved, 139, 9), Some(1_199.0));
    let styles = saved.style_table(Locale::EnUs).unwrap();
    assert!(styles.style(s.cell(20, 0).unwrap().style).font.bold);
    let formula = s.cell(20, 5).unwrap();
    assert_eq!(formula.formula.as_deref(), Some("D21*E21"));
    assert_eq!(formula.style, s.cell(1, 3).unwrap().style);
    assert!(s.merges().iter().any(|m| m.to_a1() == "A22:B22"));
}

/// `Data!B2:B3` moved to F2: the sum follows, the source is empty, one step undoes it.
#[test]
fn a_cut_moves_and_is_undone_in_one_step() {
    let d = Desk::new("a.xlsx", small_book());
    let cells = [cell(1, 5, "10"), cell(2, 5, "20")];
    let from = cut("Data", area(1, 1, 2, 1));
    let p = Paste::new("Data", &cells, Locale::EnUs).with_cut(Some(&from));
    let saved = d.apply_and_undo(&plan_paste(&d.view(), &p).unwrap().ops);
    assert_eq!(
        (number(&saved, 1, 5), number(&saved, 1, 1)),
        (Some(10.0), None)
    );
    let amount = saved
        .sheet("Data")
        .unwrap()
        .cell(1, 3)
        .unwrap()
        .formula
        .map(|f| f.into_owned());
    assert_eq!(amount.as_deref(), Some("F2*C2"));
    // Values only: nothing moves.
    let p = p.with_values_only(true);
    assert!(p.moved().unwrap().is_none());
    let ops = plan_paste(&d.view(), &p).unwrap().ops;
    assert!(matches!(ops[..], [Op::SetCells { .. }]), "{ops:?}");
}

#[test]
fn a_copied_formula_moves_its_references() {
    assert_eq!(
        shift_formula("SUM(D$2:D5)+$A$1", [5, 3], 5, 4),
        "SUM(E$2:E5)+$A$1"
    );
    assert_eq!(shift_formula("A1+1", [1, 1], 0, 1), "#REF!");
}

#[test]
fn subtract_leaves_the_parts_outside_the_target() {
    let a = |r0, c0, r1, c1| CellArea {
        first_row: r0,
        first_col: c0,
        last_row: r1,
        last_col: c1,
    };
    assert_eq!(
        subtract(a(0, 0, 3, 3), a(10, 10, 12, 12)),
        vec![a(0, 0, 3, 3)]
    );
    assert_eq!(
        subtract(a(0, 0, 3, 3), a(0, 0, 3, 3)),
        Vec::<CellArea>::new()
    );
    let parts = subtract(a(0, 0, 3, 3), a(1, 1, 2, 2));
    let cells: u32 = parts
        .iter()
        .map(|p| (p.last_row - p.first_row + 1) * (p.last_col - p.first_col + 1))
        .sum();
    assert_eq!(cells, 16 - 4, "the ring around the target");
}

#[test]
fn refusals_have_their_code_and_text() {
    let wb = ViewWorkbook::from_bytes(small_book()).unwrap();
    let one = [cell(0, 0, "1")];
    let many = vec![cell(0, 0, "1"); MAX_PASTE_CELLS + 1];
    let (below, right) = ([cell(MAX_ROWS, 0, "1")], [cell(0, MAX_COLS, "1")]);
    let in_merge = [cell(7, 1, "1")];
    let outside = [area(0, 0, 1, 0)];
    let (size, no_sheet) = (cut("Data", area(0, 0, 2, 0)), cut("None", area(0, 0, 0, 0)));
    let paste = |sheet, cells| Paste::new(sheet, cells, Locale::EnUs);
    let end = (
        "outside_sheet",
        "the pasted cells run past the end of the sheet",
    );
    for (p, want) in [
        (paste("Data", &[]), ("no_cells", "nothing to paste")),
        (paste("Data", &many), ("too_many_cells", "at most 200000 cells per paste")),
        (paste("Data", &below), end),
        (paste("Data", &right), end),
        (paste("None", &one), ("no_sheet", "no sheet named None")),
        (
            paste("Data", &in_merge),
            ("merged_part", "cannot paste over part of the merged cells A8:C8: select all of them or unmerge them first"),
        ),
        (paste("Data", &one).with_merges(&outside), ("merge_outside", "merged area A1:A2 is outside the pasted cells")),
        (paste("Data", &one).with_cut(Some(&size)), ("cut_size", "cut refused [size]: the pasted cells are not the size of the cut cells A1:A3")),
        // A failure without a code, as the engine says it.
        (paste("Data", &one).with_cut(Some(&no_sheet)), ("-", "no sheet named 'None'")),
    ] {
        let (code, text) = refusal(plan_paste(&wb, &p));
        assert_eq!((code.as_str(), text.as_str()), want);
    }
}

/// What `text` with the number `raw` pastes over the General cell B2, and the format it brings.
fn copied(text: &str, raw: f64) -> (Option<f64>, Option<String>) {
    let wb = ViewWorkbook::from_bytes(small_book()).unwrap();
    let cells = [PasteCell {
        raw: Some(raw),
        ..cell(1, 1, text)
    }];
    let paste = Paste::new("Data", &cells, Locale::ViVn).with_values_only(true);
    let plan = plan_paste(&wb, &paste).unwrap();
    match &plan.ops[..] {
        [Op::SetCells { cells, style, .. }] => (
            cells[0].value.as_ref().and_then(Value::as_f64),
            style.as_ref().and_then(|s| s.num_format.clone()),
        ),
        ops => panic!("{ops:?}"),
    }
}

#[test]
fn a_copied_number_brings_the_format_of_its_own_text_only() {
    let format = |f: &str| Some(f.to_string());
    assert_eq!(copied("12.345", 12.345), (Some(12.345), None));
    assert_eq!(copied("12.3450", 12.345), (Some(12.345), None));
    assert_eq!(
        copied("12.3450%", 0.12345),
        (Some(0.12345), format("0.00%"))
    );
    assert_eq!(
        copied("09/12/2025", 46_000.0),
        (Some(46_000.0), format("dd/mm/yyyy"))
    );
    // Copied in a workbook that counts its days from 1904.
    assert_eq!(
        copied("09/12/2025", 44_538.0),
        (Some(46_000.0), format("dd/mm/yyyy"))
    );
    // Text without a number is read as typed, and a formula stays one.
    let wb = ViewWorkbook::from_bytes(small_book()).unwrap();
    let cells = [
        cell(1, 1, "12.345"),
        PasteCell {
            raw: Some(5.0),
            ..cell(2, 1, "=C2*2")
        },
    ];
    let paste = Paste::new("Data", &cells, Locale::ViVn);
    let plan = plan_paste(&wb, &paste).unwrap();
    let written: Vec<CellSpec> = plan
        .ops
        .iter()
        .flat_map(|op| match op {
            Op::SetCells { cells, .. } => cells.clone(),
            _ => Vec::new(),
        })
        .collect();
    assert_eq!(written[0].value, Some(json!(12_345.0)));
    assert_eq!(written[1].formula.as_deref(), Some("C2*2"));
}

#[test]
fn a_cell_for_texts_takes_the_text_of_a_copied_number() {
    let mut book = rust_xlsxwriter::Workbook::new();
    let text = rust_xlsxwriter::Format::new().set_num_format("@");
    let s = book.add_worksheet().set_name("Data").unwrap();
    s.write_blank(0, 0, &text).unwrap();
    let wb = ViewWorkbook::from_bytes(book.save_to_buffer().unwrap()).unwrap();
    let written = |c: PasteCell, values_only: bool| {
        let cells = [c];
        let paste = Paste::new("Data", &cells, Locale::ViVn).with_values_only(values_only);
        match &plan_paste(&wb, &paste).unwrap().ops[..] {
            [Op::SetCells { cells, .. }] => cells[0].value.clone().unwrap(),
            ops => panic!("{ops:?}"),
        }
    };
    let copy = |text: &str, raw: f64| PasteCell {
        raw: Some(raw),
        ..cell(0, 0, text)
    };
    for (text, raw, want) in [
        ("0912345678", 912_345_678.0, "0912345678"),
        ("1.234", 1_234.0, "1.234"),
        ("12,345", 12.345, "12,345"),
        ("09/12/2025", 46_000.0, "09/12/2025"),
        // With the point of its source it would read as 12345, and shortened as 12.35.
        ("12.345", 12.345, "12,345"),
        ("12,35", 12.345, "12,345"),
    ] {
        for values_only in [false, true] {
            assert_eq!(written(copy(text, raw), values_only), json!(want), "{text}");
        }
    }
    // A cell that comes with its own format has the number it had.
    let mut own = copy("12,345", 12.345);
    own.style = Some(serde_json::from_value(json!({ "bold": true })).unwrap());
    assert_eq!(written(own, false), json!(12.345));
}

/// A copy of a formula of the file is stored as its source is. One whose source has another formula by
/// now is read as typed, and so is one from elsewhere.
#[test]
fn a_pasted_formula_keeps_the_form_of_its_source() {
    let wb = ViewWorkbook::from_bytes(crate::test_store::formulas_book()).unwrap();
    let copy = |row: u32, value: &str, source: Option<&str>| {
        let mut c = cell(row, 6, value);
        c.style_from = source.map(str::to_string);
        c
    };
    let (own, total) = ("=$A$1:$A$9*2", "=SUM($A$1:$A$9*2)");
    let cells = [
        copy(3, own, Some("'S'!C2")),
        copy(4, total, Some("'S'!D2")),
        copy(5, total, Some("'S'!C2")),
        copy(6, total, None),
    ];
    let plan = plan_paste(&wb, &Paste::new("S", &cells, Locale::EnUs)).unwrap();
    let written = plan.ops.iter().flat_map(|op| match op {
        Op::SetCells { cells, .. } => cells.clone(),
        _ => Vec::new(),
    });
    let mut plain: Vec<_> = written.map(|c| (c.cell, c.plain)).collect();
    plain.sort();
    let expected = [("G4", true), ("G5", false), ("G6", false), ("G7", false)];
    assert_eq!(plain, expected.map(|(at, p)| (at.to_string(), p)));
}
