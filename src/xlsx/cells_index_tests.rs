//! The row index of a batch write puts cells and rows exactly where the plain walk puts them.

use super::*;
use crate::verifier::xml::{parse, write_el};

const SHEET: &str = r#"<worksheet><sheetData>
<row r="2" spans="1:3"><c r="A2"><v>1</v></c><c r="C2"><v>3</v></c></row>
<row r="5"><c r="B5"><v>5</v></c></row>
<row r="9" customFormat="1" s="4"><c r="A9"><v>9</v></c></row>
</sheetData></worksheet>"#;

fn xml(root: &El) -> String {
    let mut out = String::new();
    write_el(root, &mut out);
    out
}

/// Writes `v` into every cell of `cells` with the plain walk and with the index, and compares.
fn same(sheet: &str, cells: &[(u32, u32)]) -> String {
    let mut plain = parse(sheet.as_bytes()).unwrap().root;
    let mut fast = plain.clone();
    let mut index = RowIndex::of(&fast);
    for (i, &(r, c)) in cells.iter().enumerate() {
        let style = |row: &El| row.get("s").map(str::to_string);
        cell_mut(&mut plain, r, c, style)
            .unwrap()
            .children
            .push(Node::El(El::new("v").with_text(&i.to_string())));
        cell_mut_indexed(&mut fast, &mut index, r, c, style)
            .unwrap()
            .children
            .push(Node::El(El::new("v").with_text(&i.to_string())));
    }
    let (a, b) = (xml(&plain), xml(&fast));
    assert_eq!(a, b);
    a
}

#[test]
fn rows_and_cells_land_where_the_walk_puts_them() {
    // Existing rows, new rows before, between and after them, any order, repeats.
    let out = same(
        SHEET,
        &[
            (1, 1),
            (0, 0),
            (3, 2),
            (11, 0),
            (8, 1),
            (4, 0),
            (6, 3),
            (0, 2),
            (1, 1),
            (10, 0),
        ],
    );
    let rows: Vec<&str> = out
        .match_indices("<row r=\"")
        .map(|(i, _)| &out[i + 8..i + 10])
        .collect();
    assert_eq!(rows, ["1\"", "2\"", "4\"", "5\"", "7\"", "9\"", "11", "12"]);
    assert!(out.contains(r#"<c r="B2"><v>0</v><v>8</v></c>"#), "{out}");
    assert!(!out.contains("spans"), "a written row drops its spans");
}

#[test]
fn an_unordered_or_unnumbered_sheet_takes_the_plain_walk() {
    let unordered = SHEET.replace(r#"<row r="5">"#, r#"<row r="1">"#);
    assert!(RowIndex::of(&parse(unordered.as_bytes()).unwrap().root).is_none());
    same(&unordered, &[(0, 0), (6, 1), (3, 3)]);
    let unnumbered = SHEET.replace(r#"<row r="5">"#, "<row>");
    assert!(RowIndex::of(&parse(unnumbered.as_bytes()).unwrap().root).is_none());
    same(&unnumbered, &[(4, 0), (6, 1)]);
    let empty = "<worksheet><sheetData/></worksheet>";
    assert!(RowIndex::of(&parse(empty.as_bytes()).unwrap().root).is_some());
    same(empty, &[(3, 0), (0, 0), (3, 1), (1, 5)]);
}

/// The formats read for a batch are the ones read cell by cell, whatever the rows look like.
#[test]
fn formats_read_in_one_go_are_those_of_each_cell() {
    let part = "xl/worksheets/sheet1.xml";
    let row = |r: &str, cells: &str| format!("<row{r}>{cells}</row>");
    let two = row(
        r#" r="2""#,
        r#"<c r="A2" s="1"/><c r="B2"/><c r="C2" s="2"><v>3</v></c>"#,
    );
    let five = row(r#" r="5""#, r#"<c r="B5" s="4"/>"#);
    let seven = row(r#" r="7" s="9""#, r#"<c r="A7" s="x"/><c r="C7" s="5"/>"#);
    // (what, rows, whether the index takes them, formats of A2, C2, B5 and C7)
    let sheets = [
        (
            "in order",
            [two.clone(), five.clone(), seven.clone()].concat(),
            true,
            [1, 2, 4, 5],
        ),
        (
            "a row without a number",
            [two.clone(), row("", r#"<c r="B5" s="4"/>"#), seven.clone()].concat(),
            false,
            [1, 2, 0, 5],
        ),
        (
            "rows out of order",
            [five.clone(), two.clone(), seven.clone()].concat(),
            false,
            [1, 2, 4, 5],
        ),
        (
            "a row twice",
            [
                two.clone(),
                five.clone(),
                row(r#" r="5""#, r#"<c r="B5" s="8"/>"#),
                seven.clone(),
            ]
            .concat(),
            false,
            [1, 2, 4, 5],
        ),
        (
            "cells out of order",
            [
                row(r#" r="2""#, r#"<c r="C2" s="2"/><c r="A2" s="1"/>"#),
                five,
                seven,
            ]
            .concat(),
            true,
            [1, 2, 4, 5],
        ),
        (
            "a cell twice",
            row(r#" r="2""#, r#"<c r="A2" s="3"/><c r="A2" s="6"/>"#),
            true,
            [3, 0, 0, 0],
        ),
        ("an empty sheet", String::new(), true, [0; 4]),
    ];
    // Several cells of a row, going back and forth, repeats, cells and rows that are missing.
    let mut cells: Vec<(u32, u32)> = vec![(1, 0), (1, 2), (4, 1), (6, 2)];
    cells.extend([
        (1, 1),
        (6, 0),
        (1, 0),
        (0, 0),
        (2, 1),
        (4, 0),
        (4, 9),
        (30, 3),
        (1, 2),
    ]);
    for (what, rows, indexed, expected) in sheets {
        let sheet = format!("<worksheet><sheetData>{rows}</sheetData></worksheet>");
        let doc = parse(sheet.as_bytes()).unwrap();
        assert_eq!(RowIndex::of(&doc.root).is_some(), indexed, "{what}");
        let mut wb = Workbook::open(crate::xlsx::test_support::small_book()).unwrap();
        wb.put_parsed(part, doc);
        let each: Vec<u32> = cells
            .iter()
            .map(|&(r, c)| wb.style_index(part, r, c).unwrap())
            .collect();
        assert_eq!(each[..4], expected, "{what}");
        assert_eq!(wb.style_indexes(part, &cells).unwrap(), each, "{what}");
        assert!(wb.style_indexes(part, &[]).unwrap().is_empty());
    }
}

/// 20 000 cells, one per row, in one batch: the index keeps it linear.
#[test]
fn a_long_batch_stays_fast() {
    let rows: String = (1..=20_000)
        .map(|r| format!(r#"<row r="{r}"><c r="A{r}"><v>{r}</v></c></row>"#))
        .collect();
    let sheet = format!("<worksheet><sheetData>{rows}</sheetData></worksheet>");
    let mut root = parse(sheet.as_bytes()).unwrap().root;
    let mut index = RowIndex::of(&root);
    let t = std::time::Instant::now();
    for r in 0..20_000 {
        cell_mut_indexed(&mut root, &mut index, r, 1, |_| None).unwrap();
    }
    let took = t.elapsed();
    assert!(took.as_secs() < 5, "20 000 indexed writes took {took:?}");
    assert!(xml(&root)
        .contains(r#"<row r="20000"><c r="A20000"><v>20000</v></c><c r="B20000"/></row>"#));
}
