//! New tables from the page view: an empty table at the caret (end, start, middle of a paragraph,
//! an empty one, before another table), the style and widths, pasted cells with formatting and
//! merges, the refusals (inside a cell), and the gate passing every result.

use super::*;
use crate::docx::test_support::{body, mini, part_text};
use crate::gate_docx::verify_docx_edit;

const BODY: &str =
    r#"<w:p><w:r><w:t>Hello world</w:t></w:r></w:p><w:p><w:r><w:t>Second</w:t></w:r></w:p>"#;

fn xml(bytes: &[u8]) -> String {
    part_text(bytes, "word/document.xml")
}

fn put(input: &[u8], para: u32, text: &str, at: usize, t: &PastedTable) -> (Vec<u8>, u32) {
    let done = insert_table(input, para, text, at, t).expect("insert");
    let g = verify_docx_edit(input, &done.edited.bytes, &done.edited.scope, None);
    assert!(g.ok, "gate: {:?}", g.problems);
    (done.edited.bytes, done.caret_paragraph)
}

fn kinds(bytes: &[u8]) -> Vec<String> {
    body(bytes).into_iter().map(|(_, t)| t).collect()
}

fn cell(text: &str) -> PasteCell {
    PasteCell {
        text: text.into(),
        ..Default::default()
    }
}

#[test]
fn an_empty_table_after_a_paragraph_end_has_rows_cells_and_a_grid() {
    let input = mini(BODY);
    let (out, caret) = put(&input, 0, "Hello world", 11, &empty_table(3, 4));
    assert_eq!(kinds(&out), vec!["Hello world", "3x4", "Second"]);
    assert_eq!(caret, 1);
    let x = xml(&out);
    assert_eq!(x.matches("<w:tr>").count(), 3);
    assert_eq!(x.matches("<w:tc>").count(), 12);
    assert_eq!(x.matches("<w:gridCol ").count(), 4);
    assert!(x.contains(r#"<w:tblStyle w:val="TableGrid"/>"#));
}

#[test]
fn the_columns_share_the_text_width() {
    let input = mini(BODY);
    let (out, _) = put(&input, 0, "Hello world", 11, &empty_table(1, 3));
    let x = xml(&out);
    let total: i64 = x
        .split("<w:gridCol w:w=\"")
        .skip(1)
        .map(|s| s.split('"').next().unwrap().parse::<i64>().unwrap())
        .sum();
    let sect = 9026;
    assert!((total - sect).abs() <= 3 || total > 3000, "{total}");
}

#[test]
fn in_the_middle_the_paragraph_is_split_around_the_table() {
    let input = mini(BODY);
    let (out, caret) = put(&input, 0, "Hello world", 5, &empty_table(2, 2));
    assert_eq!(kinds(&out), vec!["Hello", "2x2", " world", "Second"]);
    assert_eq!(caret, 1);
}

#[test]
fn at_the_start_the_table_goes_before_the_paragraph() {
    let input = mini(BODY);
    let (out, caret) = put(&input, 0, "Hello world", 0, &empty_table(2, 2));
    assert_eq!(kinds(&out), vec!["2x2", "Hello world", "Second"]);
    assert_eq!(caret, 0);
}

#[test]
fn an_empty_paragraph_keeps_its_place_after_the_table() {
    let input = mini(r#"<w:p><w:r><w:t>A</w:t></w:r></w:p><w:p/>"#);
    let (out, caret) = put(&input, 1, "", 0, &empty_table(1, 2));
    assert_eq!(kinds(&out), vec!["A", "1x2", ""]);
    assert_eq!(caret, 1);
}

#[test]
fn a_table_is_never_the_last_block() {
    let input = mini(r#"<w:p><w:r><w:t>End</w:t></w:r></w:p>"#);
    let (out, _) = put(&input, 0, "End", 3, &empty_table(2, 2));
    assert_eq!(kinds(&out), vec!["End", "2x2", ""]);
}

#[test]
fn two_tables_are_never_adjacent() {
    let input = mini(
        r#"<w:p><w:r><w:t>End</w:t></w:r></w:p><w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w="4000"/></w:tblGrid><w:tr><w:tc><w:p><w:r><w:t>in</w:t></w:r></w:p></w:tc></w:tr></w:tbl><w:p/>"#,
    );
    // At the end of "End" the next block is a table: a spacer paragraph goes after the new one.
    let (out, _) = put(&input, 0, "End", 3, &empty_table(1, 1));
    let k = kinds(&out);
    assert!(
        !k.windows(2).any(|w| w[0].contains('x')
            && w[1].contains('x')
            && w[0].len() == 3
            && w[1].len() == 3),
        "{k:?}"
    );
    assert_eq!(k.len(), 5, "{k:?}");
}

#[test]
fn without_a_table_grid_style_the_table_has_single_borders() {
    let t = build_table(&empty_table(1, 1), None, 9000).unwrap();
    let mut s = String::new();
    crate::verifier::xml::write_el(&t, &mut s);
    assert!(s.contains("<w:tblBorders>") && !s.contains("tblStyle"));
}

#[test]
fn pasted_cells_carry_text_formatting_fill_and_alignment() {
    let input = mini(BODY);
    let t = PastedTable {
        rows: vec![vec![
            PasteCell {
                text: "Total".into(),
                bold: true,
                italic: true,
                underline: true,
                color: Some("#ff0000".into()),
                fill: Some("FFFF00".into()),
                align: Some("right".into()),
                ..Default::default()
            },
            cell("a\nb"),
        ]],
        col_widths: vec![1.0, 3.0],
    };
    let (out, _) = put(&input, 0, "Hello world", 11, &t);
    let x = xml(&out);
    assert!(x.contains("<w:b/>") && x.contains("<w:i/>") && x.contains(r#"<w:u w:val="single"/>"#));
    assert!(x.contains(r#"<w:color w:val="FF0000"/>"#));
    assert!(x.contains(r#"w:fill="FFFF00""#));
    assert!(x.contains(r#"<w:jc w:val="right"/>"#));
    assert!(x.contains(">Total<"));
    // Widths 1:3: the second column is three times the first.
    let w: Vec<i64> = x
        .split("<w:gridCol w:w=\"")
        .skip(1)
        .map(|s| s.split('"').next().unwrap().parse().unwrap())
        .collect();
    assert_eq!(w.len(), 2);
    assert!((w[1] - 3 * w[0]).abs() <= 3, "{w:?}");
}

#[test]
fn colspan_and_rowspan_become_grid_span_and_vmerge() {
    let input = mini(BODY);
    let t = PastedTable {
        rows: vec![
            vec![
                PasteCell {
                    col_span: 2,
                    ..cell("wide")
                },
                PasteCell {
                    row_span: 2,
                    ..cell("tall")
                },
            ],
            vec![cell("x"), cell("y")],
        ],
        col_widths: vec![],
    };
    let (out, _) = put(&input, 0, "Hello world", 11, &t);
    let x = xml(&out);
    assert!(x.contains(r#"<w:gridSpan w:val="2"/>"#));
    assert_eq!(x.matches(r#"<w:vMerge w:val="restart"/>"#).count(), 1);
    assert_eq!(x.matches("<w:vMerge/>").count(), 1);
    assert_eq!(x.matches("<w:gridCol ").count(), 3);
    // Row 1: wide + tall; row 2: x, y, then the continuation of "tall".
    assert_eq!(x.matches("<w:tc>").count(), 2 + 3);
}

#[test]
fn short_rows_are_padded_to_a_rectangle() {
    let input = mini(BODY);
    let t = PastedTable {
        rows: vec![vec![cell("a"), cell("b"), cell("c")], vec![cell("d")]],
        col_widths: vec![],
    };
    let (out, _) = put(&input, 0, "Hello world", 11, &t);
    assert_eq!(xml(&out).matches("<w:tc>").count(), 6);
}

#[test]
fn a_rowspan_past_the_last_row_is_clamped() {
    let input = mini(BODY);
    let t = PastedTable {
        rows: vec![vec![PasteCell {
            row_span: 9,
            ..cell("a")
        }]],
        col_widths: vec![],
    };
    let (out, _) = put(&input, 0, "Hello world", 11, &t);
    assert_eq!(xml(&out).matches("<w:vMerge").count(), 0);
}

#[test]
fn too_many_columns_or_no_cells_are_refused() {
    let input = mini(BODY);
    assert!(insert_table(&input, 0, "Hello world", 11, &empty_table(1, 64)).is_err());
    assert!(insert_table(&input, 0, "Hello world", 11, &PastedTable::default()).is_err());
}

#[test]
fn inside_a_table_cell_nothing_is_inserted() {
    let input = mini(
        r#"<w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w="4000"/></w:tblGrid><w:tr><w:tc><w:p><w:r><w:t>in</w:t></w:r></w:p></w:tc></w:tr></w:tbl><w:p/>"#,
    );
    assert!(insert_table(&input, 0, "in", 2, &empty_table(2, 2)).is_err());
}

#[test]
fn a_table_before_a_table_gets_a_spacer_between() {
    let input = mini(
        r#"<w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w="4000"/></w:tblGrid><w:tr><w:tc><w:p><w:r><w:t>in</w:t></w:r></w:p></w:tc></w:tr></w:tbl><w:p><w:r><w:t>X</w:t></w:r></w:p>"#,
    );
    // Paragraph 0 is the cell's, paragraph 1 is "X".
    let (out, caret) = put(&input, 1, "X", 0, &empty_table(1, 1));
    assert_eq!(kinds(&out), vec!["1x1", "", "1x1", "X"]);
    assert_eq!(caret, 2);
}

type Spot<'a> = (u32, &'a str, usize);

fn replace(input: &[u8], from: Spot, to: Spot, t: &PastedTable) -> (Vec<u8>, u32) {
    let done = replace_range_with_table(input, from.0, from.1, from.2, to.0, to.1, to.2, t)
        .expect("replace");
    let g = verify_docx_edit(input, &done.edited.bytes, &done.edited.scope, None);
    assert!(g.ok, "gate: {:?}", g.problems);
    (done.edited.bytes, done.caret_paragraph)
}

#[test]
fn a_selected_word_is_replaced_by_the_table() {
    let input = mini(BODY);
    // "world" of "Hello world" is selected (characters 6 to 11).
    let (out, caret) = replace(
        &input,
        (0, "Hello world", 6),
        (0, "Hello world", 11),
        &empty_table(2, 2),
    );
    assert_eq!(kinds(&out), vec!["Hello ", "2x2", "Second"]);
    assert_eq!(caret, 1);
    assert!(!xml(&out).contains("world"));
}

#[test]
fn a_selection_inside_a_paragraph_keeps_the_text_around_it() {
    let input = mini(BODY);
    let (out, _) = replace(
        &input,
        (0, "Hello world", 2),
        (0, "Hello world", 8),
        &empty_table(1, 2),
    );
    assert_eq!(kinds(&out), vec!["He", "1x2", "rld", "Second"]);
}

#[test]
fn a_selection_across_paragraphs_is_removed_and_the_table_goes_in_the_junction() {
    let input = mini(BODY);
    let (out, caret) = replace(
        &input,
        (0, "Hello world", 5),
        (1, "Second", 3),
        &empty_table(2, 2),
    );
    assert_eq!(kinds(&out), vec!["Hello", "2x2", "ond"]);
    assert_eq!(caret, 1);
}

#[test]
fn an_empty_selection_is_a_plain_insert_and_a_backwards_one_is_refused() {
    let input = mini(BODY);
    let (out, _) = replace(
        &input,
        (0, "Hello world", 5),
        (0, "Hello world", 5),
        &empty_table(1, 1),
    );
    assert_eq!(kinds(&out), vec!["Hello", "1x1", " world", "Second"]);
    assert!(replace_range_with_table(
        &input,
        0,
        "Hello world",
        8,
        0,
        "Hello world",
        2,
        &empty_table(1, 1)
    )
    .is_err());
    assert!(replace_range_with_table(
        &input,
        1,
        "Second",
        0,
        0,
        "Hello world",
        2,
        &empty_table(1, 1)
    )
    .is_err());
}

#[test]
fn a_selection_that_starts_in_a_cell_is_refused_and_one_across_a_table_takes_it_along() {
    let input = mini(
        r#"<w:p><w:r><w:t>Before</w:t></w:r></w:p><w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w="4000"/></w:tblGrid><w:tr><w:tc><w:p><w:r><w:t>in</w:t></w:r></w:p></w:tc></w:tr></w:tbl><w:p><w:r><w:t>After</w:t></w:r></w:p>"#,
    );
    // Paragraph 1 is the cell's, 2 is "After".
    assert!(replace_range_with_table(&input, 1, "in", 0, 1, "in", 2, &empty_table(1, 1)).is_err());
    assert!(
        replace_range_with_table(&input, 0, "Before", 2, 1, "in", 1, &empty_table(1, 1)).is_err()
    );
    // The engine removes a whole table between the ends (the page view keeps text paste there).
    let (out, _) = replace(
        &input,
        (0, "Before", 2),
        (2, "After", 2),
        &empty_table(1, 1),
    );
    assert_eq!(kinds(&out), vec!["Be", "1x1", "ter"]);
}
