//! A range pasted into an existing table: filled from the caret cell, rows added at the bottom,
//! extra columns clipped, merges flattened, formatting and fill from the source, the cell's font
//! kept, the refusals, and the gate passing every result. Undo of the host write is tested with
//! the host's owner write (`office/docx_table_tests.rs`).

use super::*;
use crate::docx::owner_table::{insert_table, PasteCell};
use crate::docx::test_support::{mini, part_text, table_cells};
use crate::gate_docx::verify_docx_edit;

fn tc(w: i64, extra: &str, run_pr: &str, text: &str) -> String {
    format!(
        r#"<w:tc><w:tcPr><w:tcW w:w="{w}" w:type="dxa"/>{extra}</w:tcPr><w:p><w:r>{run_pr}<w:t>{text}</w:t></w:r></w:p></w:tc>"#
    )
}

/// A 3 x 3 table (a1..c3) between two paragraphs; cells carry a 14 pt font in the runs.
fn three() -> Vec<u8> {
    let font = r#"<w:rPr><w:sz w:val="28"/></w:rPr>"#;
    let rows: String = (1..=3)
        .map(|r| {
            let cells: String = ["a", "b", "c"]
                .iter()
                .map(|c| tc(3000, "", font, &format!("{c}{r}")))
                .collect();
            format!("<w:tr>{cells}</w:tr>")
        })
        .collect();
    mini(&format!(
        r#"<w:p><w:r><w:t>Before</w:t></w:r></w:p><w:tbl><w:tblPr><w:tblW w:w="9000" w:type="dxa"/></w:tblPr><w:tblGrid><w:gridCol w:w="3000"/><w:gridCol w:w="3000"/><w:gridCol w:w="3000"/></w:tblGrid>{rows}</w:tbl><w:p><w:r><w:t>After</w:t></w:r></w:p>"#
    ))
}

fn cell(text: &str) -> PasteCell {
    PasteCell {
        text: text.into(),
        ..Default::default()
    }
}

fn range(rows: &[&[&str]]) -> PastedTable {
    PastedTable {
        rows: rows
            .iter()
            .map(|r| r.iter().map(|t| cell(t)).collect())
            .collect(),
        col_widths: Vec::new(),
    }
}

fn xml(bytes: &[u8]) -> String {
    part_text(bytes, "word/document.xml")
}

fn fill(input: &[u8], row: usize, col: usize, t: &PastedTable) -> CellsFilled {
    let done = fill_cells(input, 0, row, col, t).expect("fill");
    let g = verify_docx_edit(input, &done.edited.bytes, &done.edited.scope, None);
    assert!(g.ok, "gate: {:?}", g.problems);
    done
}

fn grid_of(rows: &[&[&str]]) -> Vec<Vec<String>> {
    rows.iter()
        .map(|r| r.iter().map(|s| s.to_string()).collect())
        .collect()
}

#[test]
fn a_range_fills_from_the_caret_cell_and_adds_the_rows_it_needs() {
    let input = three();
    let mut t = range(&[&["x1", "y1"], &["x2", "y2"], &["x3", "y3"], &["x4", "y4"]]);
    t.rows[0][0].bold = true;
    // A 2 x 4 paste (2 columns, 4 rows) with the caret in B2.
    let done = fill(&input, 1, 1, &t);
    assert_eq!((done.rows, done.cols, done.added_rows), (5, 3, 2));
    assert_eq!((done.clipped_cols, done.clipped_rows), (0, 0));
    assert_eq!(
        table_cells(&done.edited.bytes, 0),
        grid_of(&[
            &["a1", "b1", "c1"],
            &["a2", "x1", "y1"],
            &["a3", "x2", "y2"],
            &["", "x3", "y3"],
            &["", "x4", "y4"],
        ])
    );
    let x = xml(&done.edited.bytes);
    assert_eq!(x.matches("<w:tr>").count(), 5);
    assert_eq!(x.matches("<w:b/>").count(), 1);
    // The cell's own font size stays under the pasted formatting.
    assert!(x.contains(r#"<w:b/><w:sz w:val="28"/>"#), "{x}");
    // Outside the table nothing moved.
    assert!(x.contains("Before") && x.contains("After"));
}

#[test]
fn a_paste_that_fits_adds_no_rows() {
    let input = three();
    let done = fill(&input, 0, 0, &range(&[&["p", "q"], &["r", "s"]]));
    assert_eq!(done.added_rows, 0);
    assert_eq!(
        table_cells(&done.edited.bytes, 0),
        grid_of(&[&["p", "q", "c1"], &["r", "s", "c2"], &["a3", "b3", "c3"]])
    );
}

#[test]
fn columns_past_the_right_edge_are_clipped_and_counted() {
    let input = three();
    let done = fill(&input, 0, 1, &range(&[&["p", "q", "r", "s"]]));
    assert_eq!((done.cols, done.clipped_cols), (3, 2));
    assert_eq!(
        table_cells(&done.edited.bytes, 0)[0],
        vec!["a1".to_string(), "p".into(), "q".into()]
    );
    assert_eq!(xml(&done.edited.bytes).matches("<w:gridCol ").count(), 3);
}

#[test]
fn source_merges_are_flattened_into_the_top_left_cell() {
    let input = three();
    let mut t = range(&[&["wide", "z"], &["u", "v"]]);
    t.rows[0][0].col_span = 2;
    // `z` is the source cell after the span: it lands in column 3 of the destination.
    t.rows[1][0].row_span = 1;
    let done = fill(&input, 0, 0, &t);
    let x = xml(&done.edited.bytes);
    assert!(!x.contains("w:gridSpan") && !x.contains("w:vMerge"), "{x}");
    let cells = table_cells(&done.edited.bytes, 0);
    // "wide" is in A1, B1 (covered by the merge) is untouched, "z" is in C1.
    assert_eq!(cells[0], vec!["wide".to_string(), "b1".into(), "z".into()]);
    assert_eq!(cells[1], vec!["u".to_string(), "v".into(), "c2".into()]);
}

#[test]
fn a_vertical_source_merge_keeps_its_text_in_the_first_row() {
    let input = three();
    let mut t = range(&[&["tall", "p"], &["q"]]);
    t.rows[0][0].row_span = 2;
    let done = fill(&input, 0, 0, &t);
    let cells = table_cells(&done.edited.bytes, 0);
    assert_eq!(cells[0][..2], ["tall".to_string(), "p".into()]);
    // Row 2: the covered cell is left alone; `q` sits in the second column.
    assert_eq!(cells[1][..2], ["a2".to_string(), "q".into()]);
}

#[test]
fn text_formatting_fill_and_alignment_come_from_the_source() {
    let input = three();
    let mut t = range(&[&["hi", "yo"], &["a\nb", ""]]);
    t.rows[0][0].italic = true;
    t.rows[0][0].underline = true;
    t.rows[0][0].color = Some("#ff0000".into());
    t.rows[0][0].fill = Some("FFE699".into());
    t.rows[0][0].align = Some("center".into());
    let done = fill(&input, 0, 0, &t);
    let x = xml(&done.edited.bytes);
    assert!(x.contains(r#"<w:shd w:val="clear" w:color="auto" w:fill="FFE699"/>"#));
    assert!(x.contains(r#"<w:jc w:val="center"/>"#));
    assert!(x.contains(r#"<w:color w:val="FF0000"/>"#) && x.contains("<w:i/>"));
    assert!(x.contains(r#"<w:u w:val="single"/>"#));
    let cells = table_cells(&done.edited.bytes, 0);
    // A line break is a new paragraph; an empty source cell clears the cell.
    assert_eq!(cells[1][0], "a\nb");
    assert_eq!(cells[1][1], "");
}

#[test]
fn a_pasted_cell_without_a_fill_keeps_the_cells_shading() {
    let shaded = format!(
        r#"<w:p><w:r><w:t>x</w:t></w:r></w:p><w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w="3000"/></w:tblGrid><w:tr>{}</w:tr></w:tbl><w:p/>"#,
        tc(
            3000,
            r#"<w:shd w:val="clear" w:color="auto" w:fill="C6E0B4"/>"#,
            "",
            "old"
        )
    );
    let input = mini(&shaded);
    let done = fill(&input, 0, 0, &range(&[&["new"]]));
    assert!(xml(&done.edited.bytes).contains(r#"w:fill="C6E0B4""#));
    assert_eq!(table_cells(&done.edited.bytes, 0)[0][0], "new");
}

#[test]
fn merged_destination_cells_take_the_first_source_cell_and_new_rows_keep_the_grid() {
    let merged = format!(
        r#"<w:p><w:r><w:t>x</w:t></w:r></w:p><w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w="3000"/><w:gridCol w:w="3000"/></w:tblGrid><w:tr>{}</w:tr><w:tr>{}{}</w:tr></w:tbl><w:p/>"#,
        tc(6000, r#"<w:gridSpan w:val="2"/>"#, "", "top"),
        tc(3000, "", "", "l"),
        tc(3000, "", "", "r"),
    );
    // The last row is the merged one in the second table below; the merged row is first here.
    let input = mini(&merged);
    let done = fill(&input, 0, 0, &range(&[&["one", "two"], &["three", "four"]]));
    let cells = table_cells(&done.edited.bytes, 0);
    assert_eq!(cells[0], vec!["one".to_string()]);
    assert_eq!(cells[1], vec!["three".to_string(), "four".into()]);

    // Growing past a merged last row keeps its span in the new rows.
    let tail = format!(
        r#"<w:p><w:r><w:t>x</w:t></w:r></w:p><w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w="3000"/><w:gridCol w:w="3000"/></w:tblGrid><w:tr>{}</w:tr></w:tbl><w:p/>"#,
        tc(6000, r#"<w:gridSpan w:val="2"/>"#, "", "only"),
    );
    let input = mini(&tail);
    let done = fill(&input, 0, 0, &range(&[&["a"], &["b"], &["c"]]));
    assert_eq!(done.added_rows, 2);
    assert_eq!(xml(&done.edited.bytes).matches("w:gridSpan").count(), 3);
}

#[test]
fn the_lower_part_of_a_destination_merge_is_skipped() {
    let tall = format!(
        r#"<w:p><w:r><w:t>x</w:t></w:r></w:p><w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w="3000"/><w:gridCol w:w="3000"/></w:tblGrid><w:tr>{}{}</w:tr><w:tr>{}{}</w:tr></w:tbl><w:p/>"#,
        tc(3000, r#"<w:vMerge w:val="restart"/>"#, "", "m"),
        tc(3000, "", "", "r1"),
        tc(3000, "<w:vMerge/>", "", ""),
        tc(3000, "", "", "r2"),
    );
    let input = mini(&tall);
    let done = fill(&input, 0, 0, &range(&[&["A", "B"], &["C", "D"]]));
    let cells = table_cells(&done.edited.bytes, 0);
    assert_eq!(cells[0], vec!["A".to_string(), "B".into()]);
    assert_eq!(cells[1][1], "D");
    assert_eq!(cells[1][0], "");
}

#[test]
fn a_table_that_does_not_exist_or_a_cell_outside_it_is_refused() {
    let input = three();
    let t = range(&[&["a", "b"]]);
    assert!(matches!(
        fill_cells(&input, 1, 0, 0, &t),
        Err(ParaError::Failed(_))
    ));
    assert!(matches!(
        fill_cells(&input, 0, 3, 0, &t),
        Err(ParaError::Failed(_))
    ));
    assert!(matches!(
        fill_cells(&input, 0, 0, 3, &t),
        Err(ParaError::Failed(_))
    ));
    assert!(fill_cells(&input, 0, 0, 0, &PastedTable::default()).is_err());
}

#[test]
fn a_cell_with_tracked_changes_is_refused_and_nothing_is_written() {
    let tracked = r#"<w:p><w:r><w:t>x</w:t></w:r></w:p><w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w="3000"/></w:tblGrid><w:tr><w:tc><w:tcPr><w:tcW w:w="3000" w:type="dxa"/></w:tcPr><w:p><w:ins w:id="1" w:author="A" w:date="2026-01-01T00:00:00Z"><w:r><w:t>new</w:t></w:r></w:ins></w:p></w:tc></w:tr></w:tbl><w:p/>"#;
    let input = mini(tracked);
    assert!(matches!(
        fill_cells(&input, 0, 0, 0, &range(&[&["z"]])),
        Err(ParaError::Refused(ParaRefusal::TrackedRow))
    ));
}

#[test]
fn a_table_made_by_the_insert_is_filled_the_same_way() {
    // The pasted table of an earlier paste, then a second range over it.
    let input = mini(r#"<w:p><w:r><w:t>Hello</w:t></w:r></w:p>"#);
    let first = insert_table(&input, 0, "Hello", 5, &range(&[&["1", "2"], &["3", "4"]])).unwrap();
    let done = fill(
        &first.edited.bytes,
        1,
        0,
        &range(&[&["a", "b"], &["c", "d"]]),
    );
    assert_eq!(done.added_rows, 1);
    assert_eq!(
        table_cells(&done.edited.bytes, 0),
        grid_of(&[&["1", "2"], &["a", "b"], &["c", "d"]])
    );
}
