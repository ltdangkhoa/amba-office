//! Find and replace (X2): case, entire cell, formulas against values, the number round trip,
//! the skip when a formula would no longer parse, the workbook scope and the cap.

use rust_xlsxwriter::{Format, Formula, Workbook as Writer};

use super::*;
use crate::numfmt::Locale;
use crate::xlsx::view::ViewWorkbook;

fn book() -> ViewWorkbook {
    let mut wb = Writer::new();
    let money = Format::new().set_num_format("#,##0");
    let d = wb.add_worksheet().set_name("Data").unwrap();
    d.write_string(0, 0, "Doanh thu").unwrap();
    d.write_string(1, 0, "doanh thu cuối").unwrap();
    d.write_string(2, 0, "DOANH").unwrap();
    d.write_number_with_format(0, 1, 1_234_567.0, &money)
        .unwrap();
    d.write_number(1, 1, 120.0).unwrap();
    d.write_formula(2, 1, Formula::new("=SUM(B1:B2)").set_result("1234687"))
        .unwrap();
    d.write_formula(
        0,
        2,
        Formula::new("=Other!A1&\"x\"").set_result("doanh thux"),
    )
    .unwrap();
    d.write_boolean(0, 3, true).unwrap();
    let o = wb.add_worksheet().set_name("Other").unwrap();
    o.write_string(0, 0, "doanh thu").unwrap();
    o.write_string(1, 0, "100").unwrap();
    ViewWorkbook::from_bytes(wb.save_to_buffer().unwrap()).unwrap()
}

fn run(
    wb: &ViewWorkbook,
    find: &str,
    with: &str,
    o: Options,
    only: Option<(u32, u32)>,
    limit: usize,
) -> Scan {
    let table = wb.style_table(Locale::ViVn).unwrap();
    scan(wb, &table, "Data", find, with, &o, only, limit).unwrap()
}

fn cells(s: &Scan) -> Vec<(&str, u32, u32)> {
    s.hits
        .iter()
        .map(|h| (h.sheet.as_str(), h.row, h.col))
        .collect()
}

fn replaced(s: &Scan, row: u32, col: u32) -> Option<&str> {
    s.hits
        .iter()
        .find(|h| h.row == row && h.col == col)
        .and_then(|h| match &h.outcome {
            Outcome::Replace(t) => Some(t.as_str()),
            Outcome::Skipped => None,
        })
}

#[test]
fn text_replacement_ignores_case_unless_asked_and_keeps_the_rest() {
    let o = Options::default();
    assert_eq!(
        replace_in_text("Doanh thu, doanh THU", "doanh thu", "DT", &o).as_deref(),
        Some("DT, DT")
    );
    assert_eq!(
        replace_in_text(
            "Doanh thu, doanh thu",
            "doanh thu",
            "DT",
            &Options {
                match_case: true,
                ..o
            }
        )
        .as_deref(),
        Some("Doanh thu, DT")
    );
    assert_eq!(replace_in_text("abc", "x", "y", &o), None);
    assert_eq!(replace_in_text("abc", "", "y", &o), None);
    // Vietnamese letters fold per character, so offsets hold.
    assert_eq!(
        replace_in_text("ĐỒNG đồng", "đồng", "VND", &o).as_deref(),
        Some("VND VND")
    );
    assert_eq!(replace_in_text("aaa", "aa", "b", &o).as_deref(), Some("ba"));
}

#[test]
fn match_case_narrows_the_cells() {
    let wb = book();
    let any = run(&wb, "doanh", "x", Options::default(), None, 100);
    assert_eq!(
        cells(&any),
        vec![("Data", 0, 0), ("Data", 1, 0), ("Data", 2, 0)]
    );
    let exact = run(
        &wb,
        "doanh",
        "x",
        Options {
            match_case: true,
            ..Default::default()
        },
        None,
        100,
    );
    // "Doanh thu" and "DOANH" no longer match; the formula text has no "doanh".
    assert_eq!(cells(&exact), vec![("Data", 1, 0)]);
}

#[test]
fn entire_cell_matches_only_the_whole_text() {
    let wb = book();
    let o = Options {
        entire_cell: true,
        ..Default::default()
    };
    let s = run(&wb, "doanh", "Doanh số", o, None, 100);
    assert_eq!(cells(&s), vec![("Data", 2, 0)]);
    assert_eq!(replaced(&s, 2, 0), Some("'Doanh số"));
    let s = run(&wb, "doanh thu", "x", o, None, 100);
    assert_eq!(cells(&s), vec![("Data", 0, 0)]);
    assert_eq!(replace_in_text("a b", "a", "x", &o), None);
}

#[test]
fn formulas_are_replaced_inside_their_text_and_values_leave_them_alone() {
    let wb = book();
    let f = run(&wb, "SUM", "AVERAGE", Options::default(), None, 100);
    assert_eq!(cells(&f), vec![("Data", 2, 1)]);
    assert_eq!(replaced(&f, 2, 1), Some("=AVERAGE(B1:B2)"));
    // Values: a formula cell is never replaced, even when its shown result matches.
    let v = run(
        &wb,
        "1234687",
        "x",
        Options {
            look_in: LookIn::Values,
            ..Default::default()
        },
        None,
        100,
    );
    assert!(v.hits.is_empty());
    let v = run(
        &wb,
        "SUM",
        "x",
        Options {
            look_in: LookIn::Values,
            ..Default::default()
        },
        None,
        100,
    );
    assert!(v.hits.is_empty());
    // Values match the shown text of a number (vi-VN groups with dots); formulas its editor text.
    let shown = run(
        &wb,
        "1.234.567",
        "5",
        Options {
            look_in: LookIn::Values,
            ..Default::default()
        },
        None,
        100,
    );
    assert_eq!(cells(&shown), vec![("Data", 0, 1)]);
    assert!(run(&wb, "1.234.567", "5", Options::default(), None, 100)
        .hits
        .is_empty());
    assert_eq!(
        cells(&run(&wb, "1234567", "5", Options::default(), None, 100)),
        vec![("Data", 0, 1)]
    );
    // The text of a formula that shows text is not "text": values skip it too.
    assert!(run(
        &wb,
        "thux",
        "x",
        Options {
            look_in: LookIn::Values,
            ..Default::default()
        },
        None,
        100
    )
    .hits
    .is_empty());
}

#[test]
fn a_number_that_still_parses_stays_a_number() {
    let wb = book();
    let f = Options::default();
    // 120 -> 190 and 1234567 -> 1999567 read as numbers: no text marker.
    assert_eq!(
        replaced(&run(&wb, "2", "9", f, Some((1, 1)), 100), 1, 1),
        Some("190")
    );
    assert_eq!(
        replaced(&run(&wb, "234", "999", f, Some((0, 1)), 100), 0, 1),
        Some("1999567")
    );
    // A shown grouped number: 1.234.567 -> 1.234.000 is still a number in vi-VN.
    let v = Options {
        look_in: LookIn::Values,
        ..Default::default()
    };
    assert_eq!(
        replaced(&run(&wb, "567", "000", v, Some((0, 1)), 100), 0, 1),
        Some("1.234.000")
    );
    // A percentage-like or decimal result is a number too.
    assert_eq!(
        replaced(&run(&wb, "2", "5.5", f, Some((1, 1)), 100), 1, 1),
        Some("15.50")
    );
    // Letters make it text, as in Excel; the marker keeps the edit from guessing again.
    assert_eq!(
        replaced(&run(&wb, "2", "x", f, Some((1, 1)), 100), 1, 1),
        Some("'1x0")
    );
    // Replacing with nothing from a whole number clears the cell.
    assert_eq!(
        replaced(
            &run(
                &wb,
                "120",
                "",
                Options {
                    entire_cell: true,
                    ..f
                },
                Some((1, 1)),
                100
            ),
            1,
            1
        ),
        Some("")
    );
    // A boolean stays one only when the new text is TRUE or FALSE.
    assert_eq!(
        replaced(&run(&wb, "TRUE", "false", f, Some((0, 3)), 100), 0, 3),
        Some("false")
    );
    assert_eq!(
        replaced(&run(&wb, "TRUE", "yes", f, Some((0, 3)), 100), 0, 3),
        Some("'yes")
    );
    // Text that looks like a number stays text.
    let o = Options {
        within: Within::Workbook,
        ..f
    };
    let table = wb.style_table(Locale::ViVn).unwrap();
    let s = scan(&wb, &table, "Other", "1", "2", &o, Some((1, 0)), 100).unwrap();
    assert_eq!(replaced(&s, 1, 0), Some("'200"));
}

#[test]
fn a_formula_that_would_not_parse_is_skipped_and_counted() {
    let wb = book();
    let f = Options::default();
    let s = run(&wb, "(", "", f, None, 100);
    assert_eq!(cells(&s), vec![("Data", 2, 1)]);
    assert_eq!(s.skipped(), 1);
    assert_eq!(s.replaced(), 0);
    // A sheet that does not exist is as bad as a syntax error.
    let s = run(&wb, "Other", "Missing", f, None, 100);
    assert_eq!((s.replaced(), s.skipped()), (0, 1));
    let s = run(&wb, "Other", "Data", f, None, 100);
    assert_eq!(replaced(&s, 0, 2), Some("=Data!A1&\"x\""));
    // Replacing the leading = makes it text, not a formula: skipped.
    let s = run(&wb, "=SUM", "SUM", f, None, 100);
    assert_eq!((s.replaced(), s.skipped()), (0, 1));
}

#[test]
fn the_workbook_scope_visits_every_sheet_and_the_sheet_scope_one() {
    let wb = book();
    let o = Options {
        match_case: true,
        ..Default::default()
    };
    let sheet = run(&wb, "doanh thu", "DT", o, None, 100);
    assert_eq!(cells(&sheet), vec![("Data", 1, 0)]);
    let book_wide = run(
        &wb,
        "doanh thu",
        "DT",
        Options {
            within: Within::Workbook,
            ..o
        },
        None,
        100,
    );
    assert_eq!(cells(&book_wide), vec![("Data", 1, 0), ("Other", 0, 0)]);
    // The formula in C1 matches the lower-case text only through its result, which Formulas ignores.
    assert_eq!(book_wide.skipped(), 0);
}

#[test]
fn the_limit_stops_the_scan_and_says_so() {
    let wb = book();
    let o = Options {
        within: Within::Workbook,
        ..Default::default()
    };
    let all = run(&wb, "doanh", "x", o, None, 100);
    assert_eq!(all.replaced(), 4);
    assert!(!all.capped);
    let cut = run(&wb, "doanh", "x", o, None, 2);
    assert_eq!(cut.replaced(), 2);
    assert!(cut.capped);
    // Exactly at the limit is not capped.
    assert!(!run(&wb, "doanh", "x", o, None, 4).capped);
}

#[test]
fn only_looks_at_one_cell_of_the_shown_sheet() {
    let wb = book();
    let o = Options {
        within: Within::Workbook,
        ..Default::default()
    };
    let s = run(&wb, "doanh", "x", o, Some((1, 0)), 100);
    assert_eq!(cells(&s), vec![("Data", 1, 0)]);
    assert_eq!(replaced(&s, 1, 0), Some("'x thu cuối"));
    assert!(run(&wb, "doanh", "x", o, Some((5, 5)), 100).hits.is_empty());
}

/// Decimal numbers in Vietnamese, where `12.345` is typed for 12345.
#[test]
fn a_decimal_number_stays_one_when_a_part_of_it_is_replaced() {
    let mut wb = Writer::new();
    let d = wb.add_worksheet().set_name("Data").unwrap();
    let percent = Format::new().set_num_format("0.000%");
    d.write_number(0, 0, 12.345).unwrap();
    d.write_number(1, 0, -999.125).unwrap();
    d.write_number_with_format(2, 0, 0.12345, &percent).unwrap();
    d.write_number(3, 0, 12.0).unwrap();
    let text = Format::new().set_num_format("@");
    d.write_number_with_format(4, 0, 12.345, &text).unwrap();
    let wb = ViewWorkbook::from_bytes(wb.save_to_buffer().unwrap()).unwrap();
    let one = |row, find, with, o| {
        let s = run(&wb, find, with, o, Some((row, 0)), 100);
        replaced(&s, row, 0).map(str::to_string)
    };
    let part = Options::default();
    let whole = Options {
        entire_cell: true,
        ..part
    };
    assert_eq!(one(0, "12", "13", part).as_deref(), Some("13.3450"));
    assert_eq!(one(0, "45", "4", part).as_deref(), Some("12.34"));
    assert_eq!(one(1, "999", "998", part).as_deref(), Some("-998.1250"));
    assert_eq!(one(2, "12", "13", part).as_deref(), Some("13.3450%"));
    // Found by its own digits, and replaced by a number written the same way.
    assert_eq!(
        one(0, "12.345", "13.345", whole).as_deref(),
        Some("13.3450")
    );
    // With a comma, the decimal sign of the language.
    assert_eq!(one(0, ".", ",", part).as_deref(), Some("12,3450"));
    // A whole number has no decimal point: the new text is read as typed.
    assert_eq!(one(3, "12", "1.234", whole).as_deref(), Some("1.234"));
    // In a text cell the result is a text, without a zero more.
    assert_eq!(one(4, "12", "13", part).as_deref(), Some("13.345"));
    // By the text the cell shows: `12,345`.
    let shown = Options {
        look_in: LookIn::Values,
        ..part
    };
    assert_eq!(one(0, "12", "13", shown).as_deref(), Some("13.3450"));
    assert_eq!(one(1, "999", "998", shown).as_deref(), Some("-998.1250"));
    assert_eq!(one(2, "12", "13", shown).as_deref(), Some("13.3450%"));
    assert_eq!(one(3, "12", "1.234", shown).as_deref(), Some("1.234"));
    assert_eq!(one(4, "12", "13", shown).as_deref(), Some("13,345"));
}

/// In what a cell shows, `1.200` is 1200 in vi-VN and `1,2` is 1.2, whatever stands around it.
#[test]
fn a_shown_number_is_replaced_by_the_signs_it_is_shown_with() {
    let mut wb = Writer::new();
    let d = wb.add_worksheet().set_name("Data").unwrap();
    let cells = [
        (1200.0, "#,##0 \"₫\""),
        (-1234.0, "#,##0;(#,##0)"),
        (1234.5, "#,##0.0"),
        (1234.0, "#,##0"),
        (1.2, "0.0"),
        (46_027.0, "dd/mm/yyyy"),
    ];
    for (row, (n, code)) in cells.iter().enumerate() {
        let f = Format::new().set_num_format(*code);
        d.write_number_with_format(row as u32, 0, *n, &f).unwrap();
    }
    let wb = ViewWorkbook::from_bytes(wb.save_to_buffer().unwrap()).unwrap();
    let shown = Options {
        look_in: LookIn::Values,
        ..Options::default()
    };
    let one = |row, find, with| {
        let s = run(&wb, find, with, shown, Some((row, 0)), 100);
        replaced(&s, row, 0).map(str::to_string)
    };
    // Typed, these are the numbers they show.
    // The unit is the format's, not the cell's.
    assert_eq!(one(0, " ₫", ""), None);
    assert_eq!(one(0, "1.200 ₫", "1.500").as_deref(), Some("1.500"));
    assert_eq!(one(0, "1.200", "1.500").as_deref(), Some("1.500 ₫"));
    assert_eq!(one(1, "234", "500").as_deref(), Some("(1.500)"));
    assert_eq!(one(1, "(1.234)", "1.500").as_deref(), Some("1.500"));
    assert_eq!(one(2, "1.", "2.").as_deref(), Some("2.234,5"));
    assert_eq!(one(2, ",5", "").as_deref(), Some("1.234"));
    assert_eq!(one(3, "1.", "2.").as_deref(), Some("2.234"));
    // This one is typed for 1234.
    assert_eq!(one(4, "2", "234").as_deref(), Some("1.2340"));
    // A date is typed as it is shown.
    assert_eq!(one(5, "2026", "2027").as_deref(), Some("05/01/2027"));
}

/// Digits that no longer stand as a cell shows a number say nothing safe: the cell is left alone.
#[test]
fn a_shown_number_that_would_be_none_is_skipped() {
    let mut wb = Writer::new();
    let d = wb.add_worksheet().set_name("Data").unwrap();
    let cells = [
        (1234.0, "#,##0"),
        (12_500.0, "#,##0 \"₫\""),
        (1_234_567.0, "0 000\" \"000"),
        (1200.0, "#,##0 \"kg\""),
        (46_027.5, "dd/mm/yyyy hh:mm"),
        (46_027.0, "mm/yyyy"),
    ];
    for (row, (n, code)) in cells.iter().enumerate() {
        let f = Format::new().set_num_format(*code);
        d.write_number_with_format(row as u32, 0, *n, &f).unwrap();
    }
    d.write_string(6, 0, "1.234").unwrap();
    let wb = ViewWorkbook::from_bytes(wb.save_to_buffer().unwrap()).unwrap();
    let shown = Options {
        look_in: LookIn::Values,
        ..Options::default()
    };
    let one = |row, find, with| {
        let s = run(&wb, find, with, shown, Some((row, 0)), 100);
        assert_eq!(s.hits.len(), 1, "{find} is found in row {row}");
        replaced(&s, row, 0).map(str::to_string)
    };
    let skipped = [
        (0, "34", "3x"),
        (0, "1.234", "1.2340"),
        (0, "1.", "1.2"),
        (2, "567", "568"),
        (3, "kg", "g"),
        (3, " kg", ""),
        (0, "1.2", "10.20"),
        (5, "2026", "2027"),
    ];
    let written: Vec<_> = skipped
        .iter()
        .filter_map(|&(row, find, with)| Some((find, with, one(row, find, with)?)))
        .collect();
    assert_eq!(written, []);
    // The number itself is changed; the signs between thousands do not count.
    assert_eq!(one(0, "4", "40").as_deref(), Some("12340"));
    assert_eq!(one(0, "3", "").as_deref(), Some("124"));
    assert_eq!(one(1, "500", "50").as_deref(), Some("1250"));
    assert_eq!(one(3, "200", "300").as_deref(), Some("1300"));
    // Still a number: the same cell with `2` for `1`, whole groups, and dates with their time.
    assert_eq!(one(0, "1", "2").as_deref(), Some("2.234"));
    assert_eq!(one(0, "1.234", "12.340").as_deref(), Some("12.340"));
    assert_eq!(one(0, "1.", "").as_deref(), Some("234"));
    assert_eq!(one(1, "500", "600").as_deref(), Some("12.600 ₫"));
    let later = one(4, "2026", "2027");
    assert_eq!(later.as_deref(), Some("05/01/2027 12:00"));
    // Without a digit it is a text or nothing, and a text stays one.
    assert_eq!(one(0, "1.234", "abc").as_deref(), Some("'abc"));
    assert_eq!(one(0, "1.234", "").as_deref(), Some(""));
    assert_eq!(one(6, "4", "40").as_deref(), Some("'1.2340"));
}

/// A format can hide digits or a time: a replace changes the number and keeps them.
#[test]
fn a_part_of_a_shown_number_keeps_the_digits_it_hides() {
    let mut wb = Writer::new();
    let d = wb.add_worksheet().set_name("Data").unwrap();
    let cells = [
        (1234.5678, "#,##0.00"),
        (-1234.5678, "#,##0.00"),
        (0.123456, "0.00%"),
        (46_027.75, "dd/mm/yyyy"),
        (1_234_567.0, "#,##0,"),
        (-155.0, "0;0"),
        (0.1 + 0.2, "0.0"),
        (1234.5678, "#,##0.00 \"kg\""),
        (12_345.0, "0.00E+00"),
        (1.5, "# ?/?"),
    ];
    for (row, (n, code)) in cells.iter().enumerate() {
        let f = Format::new().set_num_format(*code);
        d.write_number_with_format(row as u32, 0, *n, &f).unwrap();
    }
    let wb = ViewWorkbook::from_bytes(wb.save_to_buffer().unwrap()).unwrap();
    let shown = Options {
        look_in: LookIn::Values,
        ..Options::default()
    };
    let one = |row, find, with| {
        let s = run(&wb, find, with, shown, Some((row, 0)), 100);
        assert_eq!(s.hits.len(), 1, "{find} is found in row {row}");
        replaced(&s, row, 0).map(str::to_string)
    };
    assert_eq!(one(0, "1", "2").as_deref(), Some("2234.5678"));
    assert_eq!(one(0, "1.", "2.").as_deref(), Some("2234.5678"));
    assert_eq!(one(0, "23", "").as_deref(), Some("14.5678"));
    assert_eq!(one(1, "1", "2").as_deref(), Some("-2234.5678"));
    assert_eq!(one(1, "-", "").as_deref(), Some("1234.5678"));
    assert_eq!(
        one(3, "2026", "2027").as_deref(),
        Some("05/01/2027 18:00:00")
    );
    assert_eq!(one(6, "3", "4").as_deref(), Some("0,4"));
    assert_eq!(one(7, "1", "2").as_deref(), Some("2234.5678"));
    // The last digit is a rounded one; and what is shown can be another number than the cell's.
    assert_eq!(one(0, "57", "60"), None);
    assert_eq!(one(0, ",57", ""), None);
    assert_eq!(one(2, "12", "13"), None);
    assert_eq!(one(4, "1", "2"), None);
    assert_eq!(one(5, "1", "2"), None);
    // Exponents and fractions are read by nobody.
    assert_eq!(one(8, "1", "2"), None);
    assert_eq!(one(9, "1", "2"), None);
    // All of it, by a number as it is shown.
    assert_eq!(one(0, "1.234,57", "1.500").as_deref(), Some("1.500"));
}
