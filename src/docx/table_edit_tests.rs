//! Table edits and the page break of the Word page view (W3d-A) on synthetic documents:
//! grid widths, `gridSpan`/`vMerge`, merged text, split, refusals, the gate and the layout.

use super::*;
use crate::docx::test_support::{mini, part_text, table_cells};
use crate::gate_docx::verify_docx_edit;

fn cell(w: i64, text: &str) -> String {
    let p = if text.is_empty() {
        "<w:p><w:pPr><w:jc w:val=\"center\"/></w:pPr></w:p>".to_string()
    } else {
        format!("<w:p><w:pPr><w:jc w:val=\"center\"/></w:pPr><w:r><w:rPr><w:b/></w:rPr><w:t>{text}</w:t></w:r></w:p>")
    };
    format!(r#"<w:tc><w:tcPr><w:tcW w:w="{w}" w:type="dxa"/></w:tcPr>{p}</w:tc>"#)
}

/// A 3-column table of 3000/2000/1000 twips; `rows` are cell texts.
fn table(rows: &[[&str; 3]]) -> String {
    let rows: String = rows
        .iter()
        .map(|r| {
            format!(
                "<w:tr>{}{}{}</w:tr>",
                cell(3000, r[0]),
                cell(2000, r[1]),
                cell(1000, r[2])
            )
        })
        .collect();
    format!(
        r#"<w:tbl><w:tblPr><w:tblW w:w="6000" w:type="dxa"/></w:tblPr><w:tblGrid><w:gridCol w:w="3000"/><w:gridCol w:w="2000"/><w:gridCol w:w="1000"/></w:tblGrid>{rows}</w:tbl>"#
    )
}

fn doc(tbl: &str) -> Vec<u8> {
    mini(&format!(
        "<w:p><w:r><w:t>Trước</w:t></w:r></w:p>{tbl}<w:p><w:r><w:t>Sau</w:t></w:r></w:p>"
    ))
}

fn base() -> Vec<u8> {
    doc(&table(&[
        ["a1", "b1", "c1"],
        ["a2", "b2", "c2"],
        ["a3", "b3", "c3"],
    ]))
}

fn layout(bytes: &[u8]) {
    let fonts = crate::text::FontLibrary::bundled();
    crate::docx_layout::layout_docx(bytes, &fonts, &Default::default()).expect("layout");
}

/// Verifies the gate, lays the result out and returns it.
fn run(input: &[u8], e: &TableEdit) -> Vec<u8> {
    let done = edit_table(input, e).unwrap_or_else(|e| panic!("edit: {e:?}"));
    let g = verify_docx_edit(input, &done.edited.bytes, &done.edited.scope, None);
    assert!(g.ok, "gate: {:?}", g.problems);
    layout(&done.edited.bytes);
    done.edited.bytes
}

fn refusal(input: &[u8], e: &TableEdit) -> ParaRefusal {
    match edit_table(input, e) {
        Err(ParaError::Refused(r)) => r,
        Err(ParaError::Failed(m)) => panic!("failed instead of refused: {m}"),
        Ok(_) => panic!("not refused"),
    }
}

fn failed(input: &[u8], e: &TableEdit) -> String {
    match edit_table(input, e) {
        Err(ParaError::Failed(m)) => m,
        Err(e) => panic!("refused instead of failed: {e:?}"),
        Ok(_) => panic!("not failed"),
    }
}

/// Per cell: (span, vmerge, width, text).
type CellShape = (usize, Vm, Option<i64>, String);

/// The first table: grid widths and the cells of each row.
fn shape(bytes: &[u8]) -> (Vec<i64>, Vec<Vec<CellShape>>) {
    let xml = part_text(bytes, "word/document.xml");
    let d = crate::verifier::xml::parse(xml.as_bytes()).unwrap();
    let body = d.root.child("body").unwrap();
    let tbl = body.els().find(|e| e.local() == "tbl").unwrap();
    let grid = tbl
        .child("tblGrid")
        .unwrap()
        .els()
        .map(|g| g.get("w:w").unwrap().parse().unwrap())
        .collect();
    let rows = tbl
        .els()
        .filter(|e| e.local() == "tr")
        .map(|r| {
            r.els()
                .filter(|c| c.local() == "tc")
                .map(|c| {
                    let t: Vec<String> = c
                        .els()
                        .filter(|p| p.local() == "p")
                        .map(crate::docx::text::para_text)
                        .collect();
                    (span_of(c), vm_of(c), width_of(c), t.join("|"))
                })
                .collect()
        })
        .collect();
    (grid, rows)
}

/// Every row adds up to the grid and every dxa width is the sum of its columns.
fn check_shape(bytes: &[u8]) {
    let (grid, rows) = shape(bytes);
    for (r, row) in rows.iter().enumerate() {
        let spans: usize = row.iter().map(|c| c.0).sum();
        assert_eq!(spans, grid.len(), "row {r} spans: {row:?}");
        let mut col = 0;
        for c in row {
            if let Some(w) = c.2 {
                assert_eq!(
                    w,
                    grid[col..col + c.0].iter().sum::<i64>(),
                    "row {r} width {row:?} grid {grid:?}"
                );
            }
            col += c.0;
        }
    }
}

fn texts(bytes: &[u8]) -> Vec<Vec<String>> {
    table_cells(bytes, 0)
}

fn rect(row: usize, col: usize, rows: usize, cols: usize) -> CellRect {
    CellRect {
        row,
        col,
        rows,
        cols,
    }
}

fn ins_rows(at: usize, count: usize, side: RowSide) -> TableEdit {
    TableEdit::InsertRows {
        table: 0,
        at,
        count,
        side,
    }
}

fn merge(r: CellRect) -> TableEdit {
    TableEdit::MergeCells { table: 0, rect: r }
}

#[test]
fn rows_inserted_below_and_above_copy_the_reference_row_with_empty_text() {
    let out = run(&base(), &ins_rows(0, 2, RowSide::Below));
    assert_eq!(
        texts(&out),
        vec![
            vec!["a1", "b1", "c1"],
            vec!["", "", ""],
            vec!["", "", ""],
            vec!["a2", "b2", "c2"],
            vec!["a3", "b3", "c3"]
        ]
    );
    check_shape(&out);
    let xml = part_text(&out, "word/document.xml");
    // Cell and paragraph properties are kept in the new rows; the text and its run are not.
    assert_eq!(
        xml.matches(r#"<w:tcW w:w="3000" w:type="dxa"/>"#).count(),
        5
    );
    assert_eq!(xml.matches(r#"<w:jc w:val="center"/>"#).count(), 15);
    assert_eq!(xml.matches("<w:b/>").count(), 9);
    let up = run(&base(), &ins_rows(2, 1, RowSide::Above));
    assert_eq!(
        texts(&up),
        vec![
            vec!["a1", "b1", "c1"],
            vec!["a2", "b2", "c2"],
            vec!["", "", ""],
            vec!["a3", "b3", "c3"]
        ]
    );
    assert!(failed(&base(), &ins_rows(3, 1, RowSide::Above)).contains("row 3"));
    failed(&base(), &ins_rows(0, 0, RowSide::Above));
    failed(
        &base(),
        &TableEdit::InsertRows {
            table: 1,
            at: 0,
            count: 1,
            side: RowSide::Above,
        },
    );
}

#[test]
fn rows_inserted_inside_a_vertical_merge_stay_merged_through_it() {
    let merged = run(&base(), &merge(rect(0, 2, 3, 1)));
    // Between two rows of the merge: the new cell continues it.
    let mid = run(&merged, &ins_rows(0, 1, RowSide::Below));
    let (_, rows) = shape(&mid);
    assert_eq!(rows.len(), 4);
    assert_eq!(rows[1][2].1, Vm::Continue);
    check_shape(&mid);
    // After the merge's last row: a plain cell.
    let end = run(&merged, &ins_rows(2, 1, RowSide::Below));
    assert_eq!(shape(&end).1[3][2].1, Vm::No);
}

/// The merge mark of cell `k` in every row, and that every row still adds up to the grid.
fn marks(bytes: &[u8], k: usize) -> Vec<Vm> {
    check_shape(bytes);
    shape(bytes).1.iter().map(|r| r[k].1).collect()
}

#[test]
fn one_row_inserted_next_to_each_row_of_a_vertical_merge_follows_word() {
    use Vm::{Continue as C, No as N, Restart as R};
    let four = doc(&table(&[
        ["a1", "b1", "c1"],
        ["a2", "b2", "c2"],
        ["a3", "b3", "c3"],
        ["a4", "b4", "c4"],
    ]));
    // Column 2 merged over rows 0..=2 (first, middle, last); the same with a gridSpan: columns
    // 0..=1 merged over rows 0..=2, one cell (span 2) per row.
    let plain = run(&four, &merge(rect(0, 2, 3, 1)));
    let wide = run(&four, &merge(rect(0, 0, 3, 2)));
    let cases = [
        (0, RowSide::Above, [N, R, C, C, N]),
        (0, RowSide::Below, [R, C, C, C, N]),
        (1, RowSide::Above, [R, C, C, C, N]),
        (1, RowSide::Below, [R, C, C, C, N]),
        (2, RowSide::Above, [R, C, C, C, N]),
        (2, RowSide::Below, [R, C, C, N, N]),
    ];
    for (at, side, want) in cases {
        let out = run(&plain, &ins_rows(at, 1, side));
        assert_eq!(marks(&out, 2), want, "plain, row {at} {side:?}");
        let out = run(&wide, &ins_rows(at, 1, side));
        assert_eq!(marks(&out, 0), want, "gridSpan, row {at} {side:?}");
        // The new row is a copy of a merged row: it keeps the span, merged down or not.
        let spans: Vec<usize> = shape(&out).1.iter().map(|r| r[0].0).collect();
        assert_eq!(spans, [2, 2, 2, 2, 1], "gridSpan, row {at} {side:?}");
    }
    // The merged text stays in the merge's first cell.
    let out = run(&plain, &ins_rows(0, 1, RowSide::Below));
    assert_eq!(shape(&out).1[0][2].3, "c1|c2|c3");
}

#[test]
fn rows_deleted_pass_a_vertical_merge_on_and_the_last_row_stays() {
    let del = |at, count| TableEdit::DeleteRows {
        table: 0,
        at,
        count,
    };
    let out = run(&base(), &del(1, 1));
    assert_eq!(
        texts(&out),
        vec![vec!["a1", "b1", "c1"], vec!["a3", "b3", "c3"]]
    );
    // The merged column's start is deleted: the text and the start move to the next row.
    let merged = run(&base(), &merge(rect(0, 2, 3, 1)));
    let out = run(&merged, &del(0, 1));
    let (_, rows) = shape(&out);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0][2].1, Vm::Restart);
    assert_eq!(rows[0][2].3, "c1|c2|c3");
    assert_eq!(rows[1][2].1, Vm::Continue);
    check_shape(&out);
    // Two rows of the merge go: one plain cell is left.
    let out = run(&merged, &del(0, 2));
    assert_eq!(shape(&out).1[0][2].1, Vm::No);
    assert!(failed(&base(), &del(0, 3)).contains("every row"));
    failed(&base(), &del(2, 2));
}

#[test]
fn one_row_deleted_from_a_vertical_merge_shortens_it_at_the_first_middle_and_last_row() {
    use Vm::{Continue as C, No as N, Restart as R};
    let four = doc(&table(&[
        ["a1", "b1", "c1"],
        ["a2", "b2", "c2"],
        ["a3", "b3", "c3"],
        ["a4", "b4", "c4"],
    ]));
    let del = |at| TableEdit::DeleteRows {
        table: 0,
        at,
        count: 1,
    };
    let merged = run(&four, &merge(rect(0, 2, 3, 1)));
    assert_eq!(marks(&merged, 2), [R, C, C, N]);
    // First row: the merge starts one row lower and keeps the text; middle and last: it is one shorter.
    let out = run(&merged, &del(0));
    assert_eq!(marks(&out, 2), [R, C, N]);
    assert_eq!(shape(&out).1[0][2].3, "c1|c2|c3");
    let out = run(&merged, &del(1));
    assert_eq!(marks(&out, 2), [R, C, N]);
    assert_eq!(shape(&out).1[0][2].3, "c1|c2|c3");
    let out = run(&merged, &del(2));
    assert_eq!(marks(&out, 2), [R, C, N]);
    assert_eq!(texts(&out).len(), 3);
}

#[test]
fn one_column_deleted_from_a_horizontal_merge_narrows_it_at_the_first_middle_and_last_column() {
    let del = |at| TableEdit::DeleteColumns {
        table: 0,
        at,
        count: 1,
    };
    let merged = run(&base(), &merge(rect(0, 0, 1, 3)));
    for (at, grid) in [
        (0, vec![2000, 1000]),
        (1, vec![3000, 1000]),
        (2, vec![3000, 2000]),
    ] {
        let out = run(&merged, &del(at));
        let (g, rows) = shape(&out);
        assert_eq!(g, grid, "column {at}");
        assert_eq!(rows[0].len(), 1, "column {at}");
        assert_eq!(rows[0][0].0, 2, "column {at}");
        assert_eq!(rows[0][0].2, Some(grid.iter().sum()), "column {at}");
        assert_eq!(rows[1].len(), 2, "column {at}");
        check_shape(&out);
    }
}

#[test]
fn columns_inserted_split_the_reference_width_and_keep_the_grid_total() {
    let ins = |at, count, side| TableEdit::InsertColumns {
        table: 0,
        at,
        count,
        side,
    };
    let out = run(&base(), &ins(0, 2, ColSide::Right));
    let (grid, rows) = shape(&out);
    assert_eq!(grid, vec![1000, 1000, 1000, 2000, 1000]);
    assert_eq!(grid.iter().sum::<i64>(), 6000);
    assert!(rows.iter().all(|r| r.len() == 5));
    assert_eq!(texts(&out)[1], vec!["a2", "", "", "b2", "c2"]);
    check_shape(&out);
    let left = run(&base(), &ins(2, 1, ColSide::Left));
    assert_eq!(shape(&left).0, vec![3000, 2000, 500, 500]);
    assert_eq!(texts(&left)[0], vec!["a1", "b1", "", "c1"]);
    check_shape(&left);
    // A width that does not divide: the reference column keeps the remainder.
    let odd = run(&base(), &ins(2, 2, ColSide::Right));
    assert_eq!(shape(&odd).0.iter().sum::<i64>(), 6000);
    check_shape(&odd);
    failed(&base(), &ins(3, 1, ColSide::Left));
}

#[test]
fn a_column_inserted_inside_a_horizontal_merge_widens_it() {
    let ins = |at| TableEdit::InsertColumns {
        table: 0,
        at,
        count: 1,
        side: ColSide::Right,
    };
    let merged = run(&base(), &merge(rect(0, 0, 1, 2)));
    let out = run(&merged, &ins(0));
    let (grid, rows) = shape(&out);
    assert_eq!(grid.len(), 4);
    assert_eq!(rows[0].iter().map(|c| c.0).collect::<Vec<_>>(), vec![3, 1]);
    assert_eq!(
        rows[1].iter().map(|c| c.0).collect::<Vec<_>>(),
        vec![1, 1, 1, 1]
    );
    check_shape(&out);
    // At the merge's edge: new cells outside it.
    let edge = run(&merged, &ins(1));
    assert_eq!(
        shape(&edge).1[0].iter().map(|c| c.0).collect::<Vec<_>>(),
        vec![2, 1, 1]
    );
    check_shape(&edge);
}

#[test]
fn columns_deleted_shrink_the_merged_cells_that_reach_into_them() {
    let del = |at, count| TableEdit::DeleteColumns {
        table: 0,
        at,
        count,
    };
    let out = run(&base(), &del(1, 1));
    assert_eq!(texts(&out)[0], vec!["a1", "c1"]);
    assert_eq!(shape(&out).0, vec![3000, 1000]);
    check_shape(&out);
    let merged = run(&base(), &merge(rect(0, 0, 1, 3)));
    let out = run(&merged, &del(1, 2));
    let (grid, rows) = shape(&out);
    assert_eq!(grid, vec![3000]);
    assert_eq!(
        rows[0],
        vec![(1, Vm::No, Some(3000), "a1|b1|c1".to_string())]
    );
    check_shape(&out);
    // A merged cell reaching into the range from the left shrinks.
    let m2 = run(&base(), &merge(rect(0, 0, 1, 2)));
    let out = run(&m2, &del(1, 1));
    assert_eq!(shape(&out).1[0][0].0, 1);
    check_shape(&out);
    assert!(failed(&base(), &del(0, 3)).contains("every column"));
    failed(&base(), &del(2, 2));
}

#[test]
fn merging_joins_the_text_and_splitting_restores_single_cells() {
    let out = run(&base(), &merge(rect(0, 0, 2, 2)));
    let (grid, rows) = shape(&out);
    assert_eq!(grid, vec![3000, 2000, 1000]);
    assert_eq!(
        rows[0][0],
        (2, Vm::Restart, Some(5000), "a1|b1|a2|b2".to_string())
    );
    assert_eq!(rows[1][0], (2, Vm::Continue, Some(5000), "".to_string()));
    assert_eq!(rows[0].len(), 2);
    assert_eq!(rows[1].len(), 2);
    check_shape(&out);
    // Empty cells of the range add no paragraph; one row merges with gridSpan only.
    let s = doc(&table(&[["x", "", ""], ["", "", "y"]]));
    let out2 = run(&s, &merge(rect(0, 0, 1, 3)));
    assert_eq!(
        shape(&out2).1[0],
        vec![(3, Vm::No, Some(6000), "x".to_string())]
    );
    let out3 = run(&s, &merge(rect(0, 0, 2, 3)));
    assert_eq!(shape(&out3).1[0][0].3, "x|y");
    // An empty top-left cell takes the text of the others only.
    let out4 = run(&s, &merge(rect(1, 0, 1, 3)));
    assert_eq!(shape(&out4).1[1][0].3, "y");
    // Split: any cell of the merge addresses it.
    let back = run(
        &out,
        &TableEdit::SplitCell {
            table: 0,
            row: 1,
            col: 1,
        },
    );
    let (grid2, rows2) = shape(&back);
    assert_eq!(grid2, grid);
    for r in &rows2 {
        assert!(r.iter().all(|c| c.0 == 1 && c.1 == Vm::No), "{r:?}");
        assert_eq!(r.len(), 3);
    }
    assert_eq!(texts(&back)[0], vec!["a1\nb1\na2\nb2", "", "c1"]);
    assert_eq!(texts(&back)[1], vec!["", "", "c2"]);
    check_shape(&back);
    assert!(failed(
        &base(),
        &TableEdit::SplitCell {
            table: 0,
            row: 0,
            col: 0
        }
    )
    .contains("not merged"));
    assert!(failed(&base(), &merge(rect(0, 0, 1, 1))).contains("nothing to merge"));
    failed(&base(), &merge(rect(2, 2, 2, 1)));
    failed(&base(), &merge(rect(0, 0, 0, 1)));
}

#[test]
fn merging_over_whole_merged_cells_works_and_cutting_one_is_refused() {
    let m1 = run(&base(), &merge(rect(0, 0, 1, 2)));
    let m2 = run(&m1, &merge(rect(0, 0, 2, 3)));
    let (_, rows) = shape(&m2);
    assert_eq!(rows[0].len(), 1);
    assert_eq!(rows[0][0].3, "a1|b1|c1|a2|b2|c2");
    check_shape(&m2);
    assert_eq!(
        refusal(&m1, &merge(rect(0, 1, 2, 1))),
        ParaRefusal::CutsMerge
    );
    assert_eq!(
        refusal(&m1, &merge(rect(0, 1, 1, 2))),
        ParaRefusal::CutsMerge
    );
    let v = run(&base(), &merge(rect(0, 1, 2, 1)));
    assert_eq!(
        refusal(&v, &merge(rect(1, 0, 1, 2))),
        ParaRefusal::CutsMerge
    );
}

#[test]
fn nested_tracked_and_odd_grids_are_refused_with_nothing_written() {
    let e = ins_rows(0, 1, RowSide::Below);
    let nested = table(&[["a", "b", "c"]]).replacen(
        "<w:p><w:pPr>",
        "<w:tbl><w:tblGrid><w:gridCol w:w=\"500\"/></w:tblGrid><w:tr><w:tc><w:p/></w:tc></w:tr></w:tbl><w:p><w:pPr>",
        1,
    );
    assert_eq!(refusal(&doc(&nested), &e), ParaRefusal::NestedTable);
    let tracked = table(&[["a", "b", "c"], ["d", "e", "f"]]).replacen(
        "<w:tr>",
        r#"<w:tr><w:trPr><w:ins w:id="1" w:author="x" w:date="2026-01-01T00:00:00Z"/></w:trPr>"#,
        1,
    );
    assert_eq!(refusal(&doc(&tracked), &e), ParaRefusal::TrackedRow);
    let del = table(&[["a", "b", "c"]]).replacen(
        "<w:tr>",
        r#"<w:tr><w:trPr><w:del w:id="1" w:author="x" w:date="2026-01-01T00:00:00Z"/></w:trPr>"#,
        1,
    );
    assert_eq!(refusal(&doc(&del), &e), ParaRefusal::TrackedRow);
    let nogrid = table(&[["a", "b", "c"]]).replace(
        r#"<w:tblGrid><w:gridCol w:w="3000"/><w:gridCol w:w="2000"/><w:gridCol w:w="1000"/></w:tblGrid>"#,
        "",
    );
    assert_eq!(refusal(&doc(&nogrid), &e), ParaRefusal::TableShape);
    let before = table(&[["a", "b", "c"]]).replacen(
        "<w:tr>",
        r#"<w:tr><w:trPr><w:gridBefore w:val="1"/></w:trPr>"#,
        1,
    );
    assert_eq!(refusal(&doc(&before), &e), ParaRefusal::TableShape);
    let short = table(&[["a", "b", "c"]]).replacen(&cell(1000, "c"), "", 1);
    assert_eq!(refusal(&doc(&short), &e), ParaRefusal::TableShape);
    assert_eq!(ParaRefusal::NestedTable.code(), "nestedTable");
    assert_eq!(ParaRefusal::CutsMerge.code(), "cutsMerge");
    assert_eq!(ParaRefusal::TrackedRow.code(), "trackedRow");
    assert_eq!(ParaRefusal::TableShape.code(), "tableShape");
}

#[test]
fn shading_and_borders_are_set_in_schema_order_and_removed() {
    let shade = |r, color: Option<&str>| TableEdit::SetCellShading {
        table: 0,
        rect: r,
        color: color.map(String::from),
    };
    let borders = |r, preset| TableEdit::SetCellBorders {
        table: 0,
        rect: r,
        preset,
    };
    let out = run(&base(), &shade(rect(0, 0, 1, 2), Some("#c00000")));
    let xml = part_text(&out, "word/document.xml");
    assert_eq!(
        xml.matches(r#"<w:shd w:val="clear" w:color="auto" w:fill="C00000"/>"#)
            .count(),
        2
    );
    assert!(
        xml.contains(r#"<w:tcW w:w="3000" w:type="dxa"/><w:shd"#),
        "{xml}"
    );
    let cleared = run(&out, &shade(rect(0, 0, 1, 2), None));
    assert!(!part_text(&cleared, "word/document.xml").contains("<w:shd"));
    failed(&base(), &shade(rect(0, 0, 1, 1), Some("red")));

    let all = run(&base(), &borders(rect(0, 0, 1, 1), BorderPreset::All));
    let x = part_text(&all, "word/document.xml");
    assert!(x.contains(r#"<w:tcBorders><w:top w:val="single" w:sz="4" w:space="0" w:color="auto"/><w:left w:val="single" w:sz="4" w:space="0" w:color="auto"/><w:bottom w:val="single" w:sz="4" w:space="0" w:color="auto"/><w:right w:val="single" w:sz="4" w:space="0" w:color="auto"/></w:tcBorders>"#), "{x}");
    let outer = run(&base(), &borders(rect(0, 0, 2, 2), BorderPreset::Outer));
    let x = part_text(&outer, "word/document.xml");
    // Four cells, each with two outer sides.
    assert_eq!(x.matches(r#"w:val="single""#).count(), 8, "{x}");
    let none = run(&all, &borders(rect(0, 0, 1, 1), BorderPreset::None));
    assert_eq!(
        part_text(&none, "word/document.xml")
            .matches(r#"w:val="nil""#)
            .count(),
        4
    );
    let bottom = run(&base(), &borders(rect(0, 0, 2, 3), BorderPreset::Bottom));
    let x = part_text(&bottom, "word/document.xml");
    assert_eq!(x.matches("<w:bottom ").count(), 3);
    check_shape(&bottom);
}

/// "No borders" acts on the selection, as Word's "No Border" does: over the whole table every
/// cell gets a `nil` override on all four sides, which beats the table's own borders.
#[test]
fn no_borders_over_the_whole_table_overrides_every_cell() {
    let input = base();
    let cells = part_text(&input, "word/document.xml")
        .matches("<w:tc>")
        .count();
    let rows = part_text(&input, "word/document.xml")
        .matches("<w:tr>")
        .count();
    let edit = TableEdit::SetCellBorders {
        table: 0,
        rect: rect(0, 0, rows, cells / rows),
        preset: BorderPreset::None,
    };
    let out = run(&input, &edit);
    let xml = part_text(&out, "word/document.xml");
    assert_eq!(xml.matches("<w:tcBorders>").count(), cells, "{xml}");
    assert_eq!(xml.matches(r#"w:val="nil""#).count(), cells * 4, "{xml}");
    assert_ne!(out, input);
    check_shape(&out);
}

#[test]
fn a_page_break_splits_the_paragraph_at_the_caret() {
    let input = mini("<w:p><w:r><w:t>Một hai</w:t></w:r></w:p><w:p><w:r><w:t>Ba</w:t></w:r></w:p>");
    let done = insert_page_break_at(&input, 0, "Một hai", 4).unwrap();
    assert_eq!(done.caret_paragraph, 2);
    let g = verify_docx_edit(&input, &done.edited.bytes, &done.edited.scope, None);
    assert!(g.ok, "{:?}", g.problems);
    layout(&done.edited.bytes);
    let xml = part_text(&done.edited.bytes, "word/document.xml");
    assert!(xml.contains(r#"<w:br w:type="page"/>"#));
    assert_eq!(xml.matches("<w:p>").count(), 4, "{xml}");
    let at0 = insert_page_break_at(&input, 1, "Ba", 0).unwrap();
    assert_eq!(at0.caret_paragraph, 2);
    assert!(verify_docx_edit(&input, &at0.edited.bytes, &at0.edited.scope, None).ok);
    let xml = part_text(&at0.edited.bytes, "word/document.xml");
    assert!(xml.find("Một hai").unwrap() < xml.find("w:type=\"page\"").unwrap());
    assert!(xml.find("w:type=\"page\"").unwrap() < xml.find(">Ba<").unwrap());
    let end = insert_page_break_at(&input, 1, "Ba", 2).unwrap();
    assert!(verify_docx_edit(&input, &end.edited.bytes, &end.edited.scope, None).ok);
    layout(&end.edited.bytes);
    // Stale text, a bad offset and a table cell are refused.
    assert!(insert_page_break_at(&input, 0, "Khác", 0).is_err());
    assert!(matches!(
        insert_page_break_at(&input, 0, "Một hai", 99),
        Err(ParaError::Refused(ParaRefusal::BadText))
    ));
    let t = doc(&table(&[["a1", "b1", "c1"]]));
    assert!(matches!(
        insert_page_break_at(&t, 1, "a1", 1),
        Err(ParaError::Refused(ParaRefusal::Unsupported(_)))
    ));
}

#[test]
fn the_edit_json_is_tagged_and_camel_case() {
    let e: TableEdit =
        serde_json::from_str(r#"{"kind":"insertRows","table":0,"at":1,"count":2,"side":"below"}"#)
            .unwrap();
    assert_eq!(e, ins_rows(1, 2, RowSide::Below));
    let m: TableEdit = serde_json::from_str(
        r#"{"kind":"mergeCells","table":1,"rect":{"row":0,"col":1,"rows":2,"cols":2}}"#,
    )
    .unwrap();
    assert_eq!(
        m,
        TableEdit::MergeCells {
            table: 1,
            rect: rect(0, 1, 2, 2)
        }
    );
    let s: TableEdit = serde_json::from_str(
        r#"{"kind":"setCellBorders","table":0,"rect":{"row":0,"col":0,"rows":1,"cols":1},"preset":"outer"}"#,
    )
    .unwrap();
    assert!(matches!(
        s,
        TableEdit::SetCellBorders {
            preset: BorderPreset::Outer,
            ..
        }
    ));
    let c: TableEdit = serde_json::from_str(
        r#"{"kind":"setCellShading","table":0,"rect":{"row":0,"col":0,"rows":1,"cols":1},"color":null}"#,
    )
    .unwrap();
    assert!(matches!(c, TableEdit::SetCellShading { color: None, .. }));
}

/// A cell without text may still hold something: a merge keeps it. A blank one is dropped.
#[test]
fn merging_keeps_what_a_cell_without_text_holds() {
    let held = [
        (
            "tracked deletion",
            r#"<w:del w:id="9" w:author="A"><w:r><w:delText>gone</w:delText></w:r></w:del>"#,
            "<w:delText",
        ),
        (
            "comment",
            r#"<w:r><w:commentReference w:id="0"/></w:r>"#,
            "<w:commentReference",
        ),
        (
            "note",
            r#"<w:r><w:footnoteReference w:id="2"/></w:r>"#,
            "<w:footnoteReference",
        ),
        (
            "picture",
            r#"<w:r><w:drawing><wp:inline><wp:extent cx="9525" cy="9525"/></wp:inline></w:drawing></w:r>"#,
            "<w:drawing",
        ),
        (
            "formula",
            r#"<m:oMath><m:r><m:t>x</m:t></m:r></m:oMath>"#,
            "<m:oMath",
        ),
        (
            "empty form field",
            r#"<w:sdt><w:sdtPr><w:tag w:val="f"/></w:sdtPr><w:sdtContent/></w:sdt>"#,
            "<w:sdt>",
        ),
        (
            "blank",
            r#"<w:bookmarkStart w:id="1" w:name="b"/><w:r><w:rPr><w:b/></w:rPr><w:t></w:t></w:r><w:bookmarkEnd w:id="1"/>"#,
            "<w:bookmarkStart",
        ),
    ];
    for (what, inside, mark) in held {
        let c = crate::verifier::xml::parse(
            format!("<w:p><w:pPr><w:rPr><w:b/></w:rPr></w:pPr>{inside}</w:p>").as_bytes(),
        )
        .expect("xml")
        .root;
        assert_eq!(
            crate::docx::text::holds_something(&c),
            what != "blank",
            "{what}"
        );
        let xml = table(&[["a1", "HERE", "c1"], ["a2", "b2", "c2"]])
            .replace(r#"<w:r><w:rPr><w:b/></w:rPr><w:t>HERE</w:t></w:r>"#, inside);
        let input = doc(&xml);
        let done = edit_table(&input, &merge(rect(0, 0, 1, 2)))
            .unwrap_or_else(|e| panic!("{what}: {e:?}"));
        let out = part_text(&done.edited.bytes, "word/document.xml");
        assert_eq!(out.contains(mark), what != "blank", "{what}: {out}");
        assert!(out.contains("a1"), "{what}: {out}");
    }
}
