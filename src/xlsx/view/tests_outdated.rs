//! Marks of values that may be out of date, on synthetic workbooks.

use super::super::tests::raw_book;
use super::*;

/// `cells`: reference, formula and saved value (empty: none); without a formula a number.
fn sheet(cells: &[(&str, &str, &str)]) -> String {
    let mut rows: BTreeMap<u32, String> = BTreeMap::new();
    for (at, formula, value) in cells {
        let row: u32 = at
            .trim_start_matches(|c: char| c.is_ascii_alphabetic())
            .parse()
            .unwrap();
        let formula = if formula.is_empty() {
            String::new()
        } else {
            format!("<f>{formula}</f>")
        };
        *rows.entry(row).or_default() += &format!(r#"<c r="{at}">{formula}<v>{value}</v></c>"#);
    }
    let rows: String = rows
        .iter()
        .map(|(r, c)| format!(r#"<row r="{r}">{c}</row>"#))
        .collect();
    format!("<sheetData>{rows}</sheetData>")
}

/// The test writer sets `fullCalcOnLoad` as the engine does; without `recalculates` it is removed.
fn book(names: &[&str], bodies: &[String], recalculates: bool) -> Vec<u8> {
    let bodies: Vec<&str> = bodies.iter().map(String::as_str).collect();
    raw_book(names, &bodies, |x| {
        assert!(x.contains(r#" fullCalcOnLoad="1""#), "{x}");
        if recalculates {
            x
        } else {
            x.replace(r#" fullCalcOnLoad="1""#, "")
        }
    })
}

/// The marked cells of sheet `name` within A1:J40.
fn marked(wb: &ViewWorkbook, name: &str) -> Vec<String> {
    let sheet = wb.sheet(name).unwrap();
    let mut out = Vec::new();
    for row in 0..40 {
        for col in 0..10u32 {
            if sheet.is_outdated(row, col) {
                out.push(format!("{}{}", char::from(b'A' + col as u8), row + 1));
            }
        }
    }
    out
}

/// PROB stands for a function the evaluator does not have.
const UNKNOWN: &str = "PROB(1,A1:A2)";

#[test]
fn a_formula_that_cannot_be_calculated_and_all_that_read_it_are_marked() {
    let body = sheet(&[
        ("A1", "", "1"),
        ("B1", "C1*2", "4"),
        ("C1", UNKNOWN, "2"),
        ("D1", "SUM(B1:B9)", "4"),
        ("E1", "A1+1", "2"),
        ("F1", "SUM(D:D)", "4"),
        ("G1", "SUM(1:1)+0", "9"),
        ("H1", "\"C1\"&amp;A1", "3"),
        ("A2", "SUM($C$1)", "2"),
        // Without a saved value it is explained, not marked.
        ("B2", UNKNOWN, ""),
        ("C2", "B2", "7"),
        // Computed, from one that is marked, and from that.
        ("D2", "C1+1", ""),
        ("E2", "D2*2", ""),
        ("F2", "A1+5", ""),
        // Reads itself through another cell.
        ("A3", "B3+C1", "1"),
        ("B3", "A3", "1"),
        ("C3", "D3", "1"),
        ("D3", "C3", "1"),
    ]);
    let wb = ViewWorkbook::from_bytes(book(&["S"], std::slice::from_ref(&body), true)).unwrap();
    assert_eq!(
        marked(&wb, "S"),
        ["B1", "C1", "D1", "F1", "G1", "A2", "C2", "D2", "E2", "A3", "B3"]
    );
    let sheet = wb.sheet("S").unwrap();
    assert!(sheet.computed_cell(1, 1).unwrap().note.is_some());
    assert_eq!(
        sheet.cell(1, 4).unwrap().value,
        super::super::CellValue::Number(6.0),
        "computed from the saved 2"
    );
    // Both kinds are in the tile, the computed one first.
    let table = wb.style_table(crate::numfmt::Locale::default()).unwrap();
    let tile = crate::xlsx::tile_codec::encode_tile(&sheet, &table, 0, 1..2, 0..10);
    let tile = crate::xlsx::tile_codec::decode_tile(&tile).unwrap();
    assert_eq!(tile.outdated, [(1, 0), (1, 2), (1, 3), (1, 4)]);
    let computed: Vec<_> = tile
        .computed
        .iter()
        .map(|c| (c.1, c.2.is_empty()))
        .collect();
    assert_eq!(computed, [(1, false), (3, true), (4, true), (5, true)]);
    // The saved value stays.
    let sheet = wb.sheet("S").unwrap();
    assert_eq!(
        sheet.cell(0, 2).unwrap().value,
        super::super::CellValue::Number(2.0)
    );
    // A spreadsheet has calculated this one: nothing is out of date.
    let wb = ViewWorkbook::from_bytes(book(&["S"], &[body], false)).unwrap();
    assert!(marked(&wb, "S").is_empty());
}

#[test]
fn nothing_is_marked_when_every_formula_can_be_calculated() {
    let body = sheet(&[
        ("A1", "", "1"),
        ("B1", "IF(TRUE,ROUND(A1*1.5E-3,2),#N/A)", "0"),
        ("C1", "IFERROR(VLOOKUP(A1,A1:B1,2,0),\"no [x] {y}\")", "0"),
        ("D1", "SUMPRODUCT((A1:A9=1)*(B1:B9))", "0"),
        ("E1", "_xlfn.CONCAT(A1,B1)", "10"),
    ]);
    let wb = ViewWorkbook::from_bytes(book(&["S"], &[body], true)).unwrap();
    assert!(marked(&wb, "S").is_empty(), "{:?}", marked(&wb, "S"));
}

#[test]
fn signs_that_are_not_read_are_marked_and_the_others_are_not() {
    let not_read = [
        "Rate*2",
        "[1]Sheet1!A1",
        "'[2]Other sheet'!A1",
        "SUM({1,2}*A5)",
        "SUM(Jan:Dec!A5)",
        "SUM('Jan:Dec'!A5)",
        "SUM(A5:A6 A6:A7)",
        "SUM(A5:INDEX(A5:A9,2))",
        "SUM(5:5)",
    ];
    let read = [
        "SUM({1,2,3},A5)",
        "@A5+1",
        "A5%",
        "SUM($A$5:A9)",
        "SUM(S!A5:A9)",
        "SUM(A:A)",
        "(A5+1)*(A6-1)",
    ];
    for (formulas, expected) in [(&not_read[..], true), (&read[..], false)] {
        for formula in formulas {
            let body = sheet(&[("B1", formula, "1")]);
            let wb = ViewWorkbook::from_bytes(book(&["S"], &[body], true)).unwrap();
            assert_eq!(!marked(&wb, "S").is_empty(), expected, "{formula}");
        }
    }
}

/// The attribute says that a value was kept, on the cell itself in a shared formula. On a volatile
/// function a spreadsheet writes it too: the marks are the same with it and without.
#[test]
fn a_formula_to_be_calculated_is_marked_unless_it_is_volatile() {
    let body = |ca: &str| {
        format!(
            r#"<sheetData><row r="1"><c r="A1"><v>1</v></c><c r="B1"><f t="shared" ref="B1:B2" si="0">A1+1</f><v>2</v></c><c r="C1"><f>B1</f><v>2</v></c><c r="D1"><f{ca}>A1*2</f><v>2</v></c></row><row r="2"><c r="A2"><v>1</v></c><c r="B2"><f t="shared" si="0"{ca}/><v>2</v></c><c r="C2"><f>B2</f><v>2</v></c></row></sheetData>"#
        )
    };
    let seen = |body: String, flag| {
        let wb = ViewWorkbook::from_bytes(book(&["S"], &[body], flag)).unwrap();
        marked(&wb, "S")
    };
    assert_eq!(seen(body(r#" ca="1""#), true), ["D1", "B2", "C2"]);
    assert!(seen(body(r#" ca="1""#), false).is_empty());
    assert!(seen(body(r#" ca="0""#), true).is_empty());

    for f in [
        "NOW()",
        "SUM(OFFSET(A1,0,0))",
        "INDIRECT(\"A1\")",
        "RAND()*2",
    ] {
        let moves = f.contains("OFFSET") || f.contains("INDIRECT");
        let volatile = |ca: &str| {
            format!(
                r#"<sheetData><row r="1"><c r="A1"><v>1</v></c><c r="B1"><f{ca}>{f}</f><v>2</v></c><c r="C1"><f>B1</f><v>2</v></c><c r="D1"><f>A1</f><v>1</v></c></row></sheetData>"#
            )
        };
        let with = seen(volatile(r#" ca="1""#), true);
        if moves {
            // An edit takes the attribute away with a new value.
            assert_eq!(with, ["B1", "C1"], "{f}");
            assert!(seen(volatile(""), true).is_empty(), "{f}");
            continue;
        }
        assert_eq!(with, seen(volatile(""), true), "{f}");
    }
}

/// 100,000 formulas that all read the one that cannot be calculated: time to mark, and again after
/// an edit of the sheet.
#[test]
#[ignore = "timing report; run on demand"]
fn many_formulas_are_marked_in_time() {
    use std::fmt::Write as _;
    use std::time::Instant;
    for (kind, chain, ca) in [
        ("side by side", false, ""),
        ("a chain", true, ""),
        ("each with the attribute", false, r#" ca="1""#),
    ] {
        let mut body = format!(
            r#"<sheetData><row r="1"><c r="A1"><f>{UNKNOWN}</f><v>1</v></c><c r="B1"><f>A1</f><v>1</v></c></row>"#
        );
        for r in 2..=100_000 {
            let reads = if chain {
                format!("B{}+1", r - 1)
            } else {
                format!("$A$1*{r}")
            };
            write!(
                body,
                r#"<row r="{r}"><c r="B{r}"><f{ca}>{reads}</f><v>1</v></c></row>"#
            )
            .unwrap();
        }
        body += "</sheetData>";
        for flag in [false, true] {
            let wb = ViewWorkbook::from_bytes(book(&["S"], &[body.clone()], flag)).unwrap();
            let t = Instant::now();
            let sheet = wb.loaded_sheet(0).unwrap();
            let read = t.elapsed();
            let t = Instant::now();
            wb.mark_outdated(0, &sheet);
            let first = t.elapsed();
            assert_eq!(sheet.is_outdated(99_999, 1), flag);
            let again = ViewWorkbook {
                outdated: wb.outdated.again(),
                ..wb
            };
            again.outdated.kept().clear();
            let t = Instant::now();
            again.mark_outdated(0, &sheet);
            eprintln!(
                "{kind}, flag {flag}: read {read:.1?}, marks {first:.1?}, after an edit {:.1?}",
                t.elapsed()
            );
        }
    }
}

/// The first look at a sheet after an edit, with other sheets just under [`MAX_OTHER_BYTES`]: how
/// long the marks take beside reading the sheet.
#[test]
#[ignore = "timing report; run on demand"]
fn marks_with_large_other_sheets_in_time() {
    use std::fmt::Write as _;
    use std::time::Instant;
    let first = sheet(&[("A1", "Two!B9", "1"), ("B1", UNKNOWN, "1")]);
    for formulas in [false, true] {
        let mut second = String::from("<sheetData>");
        let mut r = 0;
        while second.len() < MAX_OTHER_BYTES as usize - 4096 {
            r += 1;
            let f = if formulas {
                format!("<f>A{r}*2+$A$1</f>")
            } else {
                String::new()
            };
            write!(
                second,
                r#"<row r="{r}"><c r="A{r}"><v>{r}</v></c><c r="B{r}">{f}<v>1</v></c></row>"#
            )
            .unwrap();
        }
        second += "</sheetData>";
        let bytes = book(&["One", "Two"], &[first.clone(), second], true);
        let wb = ViewWorkbook::from_bytes(bytes).unwrap();
        let t = Instant::now();
        let sheet = wb.loaded_sheet(0).unwrap();
        let read = t.elapsed();
        let t = Instant::now();
        wb.mark_outdated(0, &sheet);
        let marks = t.elapsed();
        assert_eq!(wb.outdated.kept().len(), 2, "the other sheet was read");
        eprintln!("{r} rows, formulas {formulas}: read {read:.1?}, marks {marks:.1?}");
    }
}

#[test]
fn marks_follow_references_through_other_sheets() {
    let first = sheet(&[
        ("A1", "'It''s two'!B1", "1"),
        ("B1", "Three!A1", "1"),
        ("C1", "Missing!A1", "1"),
    ]);
    let second = sheet(&[("B1", "Three!C4", "1"), ("C1", "B2", "1")]);
    let third = sheet(&[("A1", "", "1"), ("C4", UNKNOWN, "1")]);
    let bytes = book(&["One", "It's two", "Three"], &[first, second, third], true);
    let wb = ViewWorkbook::from_bytes(bytes).unwrap();
    assert_eq!(
        marked(&wb, "One"),
        ["A1", "C1"],
        "a sheet that is not there"
    );
    assert_eq!(wb.parsed_sheet_count(), 1, "the other sheets are not kept");
    assert_eq!(marked(&wb, "It's two"), ["B1"]);
}

#[test]
fn a_shared_formula_is_moved_with_each_of_its_cells() {
    let body = format!(
        r#"<sheetData><row r="1"><c r="A1"><v>1</v></c><c r="B1"><f t="shared" ref="B1:B4" si="0">A1+$D$9</f><v>1</v></c></row><row r="2"><c r="A2"><v>1</v></c><c r="B2"><f t="shared" si="0"/><v>1</v></c></row><row r="3"><c r="A3"><f>{UNKNOWN}</f><v>1</v></c><c r="B3"><f t="shared" si="0"/><v>1</v></c></row><row r="4"><c r="A4"><v>1</v></c><c r="B4"><f t="shared" si="0"/><v>1</v></c></row></sheetData>"#
    );
    let wb = ViewWorkbook::from_bytes(book(&["S"], &[body], true)).unwrap();
    assert_eq!(marked(&wb, "S"), ["A3", "B3"]);
}

#[test]
fn an_edit_brings_the_marks_and_the_other_sheets_have_them() {
    let first = |a1| {
        sheet(&[
            ("A1", "", a1),
            ("A2", "", "2"),
            ("B1", UNKNOWN, "1"),
            ("C1", "A1*2", "2"),
        ])
    };
    let second = sheet(&[("A1", "One!B1", "1"), ("B1", "One!A2", "2")]);
    let before = book(&["One", "Two"], &[first("1"), second.clone()], false);
    let path = std::env::temp_dir().join(format!("amba-outdated-{}.xlsx", std::process::id()));
    std::fs::write(&path, &before).unwrap();
    let wb = ViewWorkbook::open(&path).unwrap();
    assert!(marked(&wb, "One").is_empty() && marked(&wb, "Two").is_empty());

    // As an edit of A1 writes it: with the flag.
    std::fs::write(&path, book(&["One", "Two"], &[first("5"), second], true)).unwrap();
    // The sheet that was not edited keeps its parsed cells, and is marked for the new view.
    let after = wb.with_sheet_cells_at(&path, 0).unwrap();
    assert_eq!(marked(&after, "Two"), ["A1"]);
    assert_eq!(marked(&after, "One"), ["B1"]);
    drop((wb, after));
    std::fs::remove_file(&path).unwrap();
}

/// `One` reads `Two`, and `Two` the formula that cannot be calculated.
fn chained() -> Vec<u8> {
    let first = sheet(&[
        ("A1", "Two!A1", "1"),
        ("B1", UNKNOWN, "1"),
        ("C1", "Three!A1", "1"),
    ]);
    let second = sheet(&[("A1", "Three!B1", "1")]);
    let third = sheet(&[("A1", "", "1"), ("B1", UNKNOWN, "1")]);
    book(&["One", "Two", "Three"], &[first, second, third], true)
}

#[test]
fn late_marks_are_those_of_the_sheet_first_and_all_of_them_then() {
    let wb = ViewWorkbook::from_bytes(chained()).unwrap();
    assert_eq!(marked(&wb, "One"), ["A1", "B1"]);
    assert!(!wb.marks_open(0) && !wb.finish_marks(0), "nothing is late");

    let wb = ViewWorkbook::from_bytes(chained()).unwrap();
    wb.marks_later();
    assert!(!wb.marks_open(0), "not given out yet");
    assert_eq!(marked(&wb, "One"), ["B1"]);
    assert!(wb.marks_open(0) && wb.finish_marks(0));
    assert_eq!(marked(&wb, "One"), ["A1", "B1"]);
    assert!(!wb.marks_open(0) && !wb.finish_marks(0));
    // `Three` needs no other sheet.
    assert_eq!(marked(&wb, "Three"), ["B1"]);
    assert!(!wb.marks_open(2));
}

#[test]
fn an_old_look_never_replaces_the_marks_of_a_later_view() {
    let path = std::env::temp_dir().join(format!("amba-late-marks-{}.xlsx", std::process::id()));
    std::fs::write(&path, chained()).unwrap();
    let old = ViewWorkbook::open(&path).unwrap();
    old.marks_later();
    let one = old.sheet("One").unwrap();
    let view = one.marks.get().0;
    // The old look has read its sheets when `Two` is edited: it reads no other sheet now.
    let late = old.outdated_cells(0, &one, &mut Look::default());
    assert!(late.contains(&(0, 0)));
    let first = sheet(&[
        ("A1", "Two!A1", "1"),
        ("B1", UNKNOWN, "1"),
        ("C1", "Three!A1", "1"),
    ]);
    let second = sheet(&[("A1", "1+1", "2")]);
    let third = sheet(&[("A1", "", "1"), ("B1", UNKNOWN, "1")]);
    let bytes = book(&["One", "Two", "Three"], &[first, second, third], true);
    std::fs::write(&path, bytes).unwrap();
    let new = old.with_sheet_cells_at(&path, 1).unwrap();
    assert!(
        Arc::ptr_eq(&one, &new.sheet("One").unwrap()),
        "one sheet for both views"
    );
    new.finish_marks(0);
    assert_eq!(marked(&new, "One"), ["B1"]);

    assert!(!one.marks.set(view, late, false));
    assert!(!old.finish_marks(0));
    assert_eq!(marked(&new, "One"), ["B1"]);
    drop((old, new));
    std::fs::remove_file(&path).unwrap();
}

#[test]
fn the_marks_of_cells_an_edit_did_not_write_stay() {
    let marks = Marks::default();
    marks.set(7, HashSet::from([(0, 0), (4, 2)]), false);
    let after = marks.carried(|at| *at != (4, 2));
    assert!(after.contains(0, 0) && !after.contains(4, 2));
    assert_eq!(after.get().0, 0, "any look replaces them");
}

#[test]
fn what_reads_a_sheet_that_cannot_be_read_is_marked() {
    let first = sheet(&[
        ("A1", "Two!Z99", "1"),
        ("B1", "SUM(A1:A2)", "1"),
        ("C1", "1+1", "2"),
        ("D1", "SUM(Two!C:C)", "2"),
    ]);
    let broken = r#"<sheetData><row r="1"><c r="A1"><v>1</v></row></sheetData>"#.to_string();
    for late in [false, true] {
        let bytes = book(&["One", "Two"], &[first.clone(), broken.clone()], true);
        let wb = ViewWorkbook::from_bytes(bytes).unwrap();
        assert!(wb.values_sheet(1).is_err());
        if late {
            wb.marks_later();
            assert!(marked(&wb, "One").is_empty());
            assert!(wb.finish_marks(0));
        }
        assert_eq!(marked(&wb, "One"), ["A1", "B1", "D1"]);
        assert_eq!(wb.outdated.kept().len(), 1, "a later view tries it again");
    }
}

/// The file is resized while a look at the view before it runs: that look cannot read it any more.
#[test]
fn what_an_old_look_could_not_read_is_read_by_the_view_after_a_resize() {
    let path = std::env::temp_dir().join(format!("amba-late-unread-{}.xlsx", std::process::id()));
    let first = sheet(&[("A1", "Two!A1", "1")]);
    let second = |rows: &str| format!("{rows}{}", sheet(&[("A1", "", "1")]));
    let file = |rows| book(&["One", "Two"], &[first.clone(), second(rows)], true);
    std::fs::write(&path, file("")).unwrap();
    let old = ViewWorkbook::open(&path).unwrap();
    old.marks_later();
    assert!(marked(&old, "One").is_empty() && old.marks_open(0));

    let wide = r#"<cols><col min="1" max="1" width="30" customWidth="1"/></cols>"#;
    std::fs::write(&path, file(wide)).unwrap();
    assert!(old.finish_marks(0));
    assert_eq!(
        marked(&old, "One"),
        ["A1"],
        "nothing is known of the other sheet"
    );

    let new = old.with_sheet_sizes_at(&path, 1, None, &[]).unwrap();
    assert_eq!(marked(&new, "One"), ["A1"], "until its own look");
    assert!(new.marks_open(0) && new.finish_marks(0));
    assert!(marked(&new, "One").is_empty());
    drop((old, new));
    std::fs::remove_file(&path).unwrap();
}

#[test]
fn a_bound_leaves_cells_without_a_mark() {
    let cells: Vec<Formula> = (0..50u32)
        .map(|row| Formula {
            row,
            col: 0,
            known: row != 0,
            areas: (row, row + 1),
            calls: Calls::default(),
        })
        .collect();
    let areas = (0..50u32)
        .map(|row| Area {
            sheet: OWN,
            rows: (row.saturating_sub(1), row.saturating_sub(1)),
            cols: (0, 0),
        })
        .collect();
    let f = Formulas {
        cells,
        areas,
        fills: HashMap::new(),
        sheets: Vec::new(),
        open: HashMap::new(),
        in_tables: false,
    };
    let count = |checks| {
        follow(&[&f], &[Vec::new()], |_, _, c| !c.known, checks).0[0]
            .iter()
            .filter(|m| **m)
            .count()
    };
    assert_eq!(count(MAX_CHECKS), 50);
    assert_eq!(count(10), 11);
}

/// An array formula entered as one and a data table keep what the file has, in every cell they fill.
#[test]
fn saved_arrays_and_data_tables_are_marked_with_all_their_cells() {
    let body = concat!(
        r#"<sheetData><row r="1"><c r="A1"><v>1</v></c><c r="B1"><v>2</v></c>"#,
        r#"<c r="C1"><f t="array" ref="C1">SUM(A1:A3*B1:B3)</f><v>2</v></c><c r="D1"><f>C1*2</f><v>4</v></c>"#,
        r#"<c r="E1"><f>A1*2</f><v>2</v></c></row>"#,
        r#"<row r="2"><c r="A2"><f t="array" ref="A2:A3">B1:B2*1</f><v>2</v></c><c r="C2"><f>A3+1</f><v>1</v></c></row>"#,
        r#"<row r="3"><c r="A3"><v>0</v></c></row>"#,
        r#"<row r="4"><c r="A4"><f t="dataTable" ref="A4:B5" dt2D="1" dtr="1" r1="A1" r2="B1"/><v>5</v></c><c r="B4"><v>6</v></c><c r="C4"><f>SUM(B5:B9)</f><v>7</v></c></row>"#,
        r#"<row r="5"><c r="A5"><v>5</v></c><c r="B5"><v>7</v></c><c r="C5"><f>B6</f><v>0</v></c></row>"#,
        // One that spills is calculated.
        r#"<row r="6"><c r="D6" cm="1"><f t="array" ref="D6:D7">A1:B1*2</f><v>2</v></c><c r="E6"><f>D7</f><v>4</v></c></row>"#,
        r#"<row r="7"><c r="D7"><v>4</v></c></row></sheetData>"#,
    );
    let other = sheet(&[("A1", "S!A3", "0"), ("B1", "S!D7", "4")]);
    let bytes = book(&["S", "T"], &[body.to_string(), other], true);
    let wb = ViewWorkbook::from_bytes(bytes).unwrap();
    assert_eq!(
        marked(&wb, "S"),
        ["C1", "D1", "A2", "C2", "A3", "A4", "B4", "C4", "A5", "B5"]
    );
    assert_eq!(marked(&wb, "T"), ["A1"]);
    // The cells without a formula of their own have the mark in the tile too.
    let s = wb.sheet("S").unwrap();
    let table = wb.style_table(crate::numfmt::Locale::default()).unwrap();
    let tile = crate::xlsx::tile_codec::encode_tile(&s, &table, 0, 4..5, 0..10);
    let tile = crate::xlsx::tile_codec::decode_tile(&tile).unwrap();
    assert_eq!(tile.outdated, [(4, 0), (4, 1)]);
}

/// One that spills and reads a value that may be out of date passes it on with its cells.
#[test]
fn a_spill_over_a_marked_value_is_marked_with_all_its_cells() {
    let body = format!(
        r#"<sheetData><row r="1"><c r="A1"><f>{UNKNOWN}</f><v>1</v></c><c r="B1" cm="1"><f t="array" ref="B1:B2">A1:A2*2</f><v>2</v></c><c r="C1"><f>B2</f><v>4</v></c></row><row r="2"><c r="A2"><v>2</v></c><c r="B2"><v>4</v></c></row></sheetData>"#
    );
    let wb = ViewWorkbook::from_bytes(book(&["S"], &[body], true)).unwrap();
    assert_eq!(marked(&wb, "S"), ["A1", "B1", "C1", "B2"]);
}

/// Stored for one value: a range beside the formula is its cell in the same row, any other is not
/// certain, for each cell of a shared formula too. Without a saved value it shows none, so there is
/// nothing to mark, but what reads it is marked.
#[test]
fn a_plain_formula_is_marked_where_its_cell_of_the_range_is_not_certain() {
    let body = concat!(
        r#"<sheetData><row r="1"><c r="A1"><v>1</v></c><c r="B1"><f t="shared" ref="B1:B3" si="0">$A$1:$A$2*2</f><v>2</v></c><c r="C1"><f>SUM($A$1:$A$2*2)</f><v>2</v></c><c r="D1"><f>SUM(A1:A2)</f><v>3</v></c></row>"#,
        r#"<row r="2"><c r="A2"><v>2</v></c><c r="B2"><f t="shared" si="0"/><v>4</v></c></row>"#,
        r#"<row r="3"><c r="B3"><f t="shared" si="0"/><v>9</v></c><c r="C3"><f>SUM($A$1:$A$2*2)</f><v>6</v></c><c r="D3"><f>B3+1</f><v>10</v></c><c r="E3" cm="1"><f t="array" ref="E3">SUM($A$1:$A$2*2)</f><v>6</v></c><c r="F3"><f>SUM($A$1:$A$2*2)</f><v/></c><c r="G3"><f>F3+1</f><v>7</v></c></row></sheetData>"#,
    );
    let bytes = book(&["S"], &[body.to_string()], true);
    let wb = ViewWorkbook::from_bytes(bytes).unwrap();
    assert_eq!(marked(&wb, "S"), ["C1", "B3", "C3", "D3", "G3"]);
    let f3 = wb.sheet("S").unwrap().computed_cell(2, 5).cloned();
    assert!(f3.unwrap().note.is_some());
}
