//! Column widths, row heights, repeated header rows and deleting a table, on synthetic
//! documents: the file's XML, the gate and the layout.

use super::super::*;
use crate::display::Item;
use crate::docx::test_support::{mini, part_text};
use crate::gate_docx::verify_docx_edit;
use crate::verifier::xml::{parse, El};

fn row(cells: &[(&str, i64, &str)]) -> String {
    let cells: String = cells
        .iter()
        .map(|(attrs, w, t)| {
            format!(
                r#"<w:tc><w:tcPr><w:tcW w:w="{w}" w:type="dxa"/>{attrs}</w:tcPr><w:p><w:r><w:t>{t}</w:t></w:r></w:p></w:tc>"#
            )
        })
        .collect();
    format!("<w:tr>{cells}</w:tr>")
}

/// A 3-column table (3000/2000/1000, fixed width 6000): row 0 has a merged cell across the
/// first two columns.
fn table() -> String {
    format!(
        r#"<w:tbl><w:tblPr><w:tblW w:w="6000" w:type="dxa"/></w:tblPr><w:tblGrid><w:gridCol w:w="3000"/><w:gridCol w:w="2000"/><w:gridCol w:w="1000"/></w:tblGrid>{}{}{}</w:tbl>"#,
        row(&[(r#"<w:gridSpan w:val="2"/>"#, 5000, "a1"), ("", 1000, "c1")]),
        row(&[("", 3000, "a2"), ("", 2000, "b2"), ("", 1000, "c2")]),
        row(&[("", 3000, "a3"), ("", 2000, "b3"), ("", 1000, "c3")]),
    )
}

fn doc_of(tbl: &str) -> Vec<u8> {
    mini(&format!(
        "<w:p><w:r><w:t>Trước</w:t></w:r></w:p>{tbl}<w:p><w:r><w:t>Sau</w:t></w:r></w:p>"
    ))
}

/// Runs `e`, checks the gate and the layout, returns the new file.
fn run(input: &[u8], e: &TableEdit) -> Vec<u8> {
    let done = edit_table(input, e).unwrap_or_else(|e| panic!("edit: {e:?}"));
    let g = verify_docx_edit(input, &done.edited.bytes, &done.edited.scope, None);
    assert!(g.ok, "gate: {:?}", g.problems);
    let fonts = crate::text::FontLibrary::bundled();
    crate::docx_layout::layout_docx(&done.edited.bytes, &fonts, &Default::default())
        .expect("layout");
    done.edited.bytes
}

fn body_of(bytes: &[u8]) -> El {
    let xml = part_text(bytes, "word/document.xml");
    parse(xml.as_bytes())
        .unwrap()
        .root
        .child("body")
        .unwrap()
        .clone()
}

fn first_table(bytes: &[u8]) -> El {
    body_of(bytes)
        .els()
        .find(|e| e.local() == "tbl")
        .unwrap()
        .clone()
}

fn grid(tbl: &El) -> Vec<String> {
    tbl.child("tblGrid")
        .unwrap()
        .els()
        .map(|g| g.get("w:w").unwrap().to_string())
        .collect()
}

/// Per row: (`gridSpan`, `tcW`) of each cell.
fn widths(tbl: &El) -> Vec<Vec<(String, String)>> {
    tbl.els()
        .filter(|e| e.local() == "tr")
        .map(|r| {
            r.els()
                .filter(|c| c.local() == "tc")
                .map(|c| {
                    let pr = c.child("tcPr").unwrap();
                    (
                        pr.child("gridSpan")
                            .and_then(|g| g.get("w:val"))
                            .unwrap_or("1")
                            .to_string(),
                        pr.child("tcW").unwrap().get("w:w").unwrap().to_string(),
                    )
                })
                .collect()
        })
        .collect()
}

fn width_edit(col: usize, width: u32) -> TableEdit {
    TableEdit::SetColumnWidth {
        table: 0,
        col,
        width,
    }
}

fn tr_pr(tbl: &El, row: usize) -> Option<El> {
    tbl.els()
        .filter(|e| e.local() == "tr")
        .nth(row)
        .unwrap()
        .child("trPr")
        .cloned()
}

#[test]
fn a_column_width_updates_the_grid_every_cell_and_the_fixed_table_width() {
    let out = run(&doc_of(&table()), &width_edit(1, 3500));
    let t = first_table(&out);
    assert_eq!(grid(&t), ["3000", "3500", "1000"]);
    let w = widths(&t);
    // The merged cell keeps its span and covers 3000 + 3500.
    assert_eq!(
        w[0],
        [("2".into(), "6500".into()), ("1".into(), "1000".into())]
    );
    for r in &w[1..] {
        assert_eq!(
            r,
            &[
                ("1".to_string(), "3000".to_string()),
                ("1".into(), "3500".into()),
                ("1".into(), "1000".into())
            ]
        );
    }
    assert_eq!(
        t.child("tblPr").unwrap().child("tblW").unwrap().get("w:w"),
        Some("7500")
    );
}

#[test]
fn a_column_width_gives_cells_without_a_width_one_and_leaves_percentages_alone() {
    let t = r#"<w:tbl><w:tblPr><w:tblW w:w="5000" w:type="pct"/></w:tblPr><w:tblGrid><w:gridCol w:w="2000"/><w:gridCol w:w="2000"/></w:tblGrid><w:tr><w:tc><w:p/></w:tc><w:tc><w:tcPr><w:tcW w:w="2500" w:type="pct"/></w:tcPr><w:p/></w:tc></w:tr></w:tbl>"#;
    let out = run(&doc_of(t), &width_edit(0, 3000));
    let t = first_table(&out);
    let cells: Vec<_> = t
        .els()
        .find(|e| e.local() == "tr")
        .unwrap()
        .els()
        .filter(|e| e.local() == "tc")
        .collect();
    let w = cells[0].child("tcPr").unwrap().child("tcW").unwrap();
    assert_eq!((w.get("w:w"), w.get("w:type")), (Some("3000"), Some("dxa")));
    assert_eq!(
        cells[1]
            .child("tcPr")
            .unwrap()
            .child("tcW")
            .unwrap()
            .get("w:w"),
        Some("2500")
    );
    // A percentage table width is not a grid sum.
    let pr = t.child("tblPr").unwrap().child("tblW").unwrap();
    assert_eq!(pr.get("w:w"), Some("5000"));
}

#[test]
fn bad_widths_and_columns_fail_and_change_nothing() {
    let input = doc_of(&table());
    for e in [
        width_edit(3, 2000),
        width_edit(0, 10),
        width_edit(0, 99_999),
    ] {
        assert!(matches!(edit_table(&input, &e), Err(ParaError::Failed(_))));
    }
}

#[test]
fn row_heights_are_written_as_at_least_or_exact_and_auto_removes_them() {
    let input = doc_of(&table());
    let set = |rule, twips| TableEdit::SetRowHeight {
        table: 0,
        at: 1,
        count: 2,
        rule,
        twips,
    };
    let a = run(&input, &set(HeightRule::AtLeast, 600));
    let t = first_table(&a);
    assert!(tr_pr(&t, 0).is_none());
    for r in [1, 2] {
        let h = tr_pr(&t, r).unwrap().child("trHeight").unwrap().clone();
        assert_eq!(
            (h.get("w:val"), h.get("w:hRule")),
            (Some("600"), Some("atLeast"))
        );
    }
    let b = run(&a, &set(HeightRule::Exact, 450));
    let h = tr_pr(&first_table(&b), 1)
        .unwrap()
        .child("trHeight")
        .unwrap()
        .clone();
    assert_eq!(
        (h.get("w:val"), h.get("w:hRule")),
        (Some("450"), Some("exact"))
    );
    // `auto` takes the height off and the empty `w:trPr` with it.
    let c = run(&b, &set(HeightRule::Auto, 0));
    assert!(tr_pr(&first_table(&c), 1).is_none());
    assert!(matches!(
        edit_table(&input, &set(HeightRule::Exact, 0)),
        Err(ParaError::Failed(_))
    ));
    assert!(matches!(
        edit_table(
            &input,
            &TableEdit::SetRowHeight {
                table: 0,
                at: 2,
                count: 2,
                rule: HeightRule::Auto,
                twips: 0
            }
        ),
        Err(ParaError::Failed(_))
    ));
}

#[test]
fn a_row_height_keeps_the_rows_other_properties() {
    let t = r#"<w:tbl><w:tblGrid><w:gridCol w:w="2000"/></w:tblGrid><w:tr><w:trPr><w:cantSplit/><w:tblHeader/></w:trPr><w:tc><w:p/></w:tc></w:tr></w:tbl>"#;
    let out = run(
        &doc_of(t),
        &TableEdit::SetRowHeight {
            table: 0,
            at: 0,
            count: 1,
            rule: HeightRule::AtLeast,
            twips: 500,
        },
    );
    let pr = tr_pr(&first_table(&out), 0).unwrap();
    let names: Vec<_> = pr.els().map(|e| e.local().to_string()).collect();
    assert_eq!(names, ["cantSplit", "trHeight", "tblHeader"]);
}

fn header_edit(count: usize) -> TableEdit {
    TableEdit::SetHeaderRows { table: 0, count }
}

fn header_marks(bytes: &[u8]) -> Vec<bool> {
    let t = first_table(bytes);
    t.els()
        .filter(|e| e.local() == "tr")
        .map(|r| {
            r.child("trPr")
                .is_some_and(|p| p.child("tblHeader").is_some())
        })
        .collect()
}

#[test]
fn header_rows_mark_the_top_rows_only_and_zero_clears_them() {
    let a = run(&doc_of(&table()), &header_edit(2));
    assert_eq!(header_marks(&a), [true, true, false]);
    // A smaller count unmarks the rows below it.
    let b = run(&a, &header_edit(1));
    assert_eq!(header_marks(&b), [true, false, false]);
    let c = run(&b, &header_edit(0));
    assert_eq!(header_marks(&c), [false, false, false]);
    assert!(tr_pr(&first_table(&c), 0).is_none());
    assert!(matches!(
        edit_table(&a, &header_edit(4)),
        Err(ParaError::Failed(_))
    ));
}

#[test]
fn a_header_boundary_through_a_vertical_merge_is_refused() {
    let t = r#"<w:tbl><w:tblGrid><w:gridCol w:w="2000"/></w:tblGrid><w:tr><w:tc><w:tcPr><w:vMerge w:val="restart"/></w:tcPr><w:p/></w:tc></w:tr><w:tr><w:tc><w:tcPr><w:vMerge/></w:tcPr><w:p/></w:tc></w:tr></w:tbl>"#;
    assert!(matches!(
        edit_table(&doc_of(t), &header_edit(1)),
        Err(ParaError::Refused(ParaRefusal::CutsMerge))
    ));
}

/// A table of `n` data rows under a header row, long enough to span pages.
fn long_table(n: usize) -> String {
    let rows: String = (0..=n)
        .map(|i| {
            let t = if i == 0 { "Tiêu đề cột".to_string() } else { format!("Dòng {i}") };
            format!(
                r#"<w:tr><w:trPr><w:trHeight w:val="600" w:hRule="atLeast"/></w:trPr><w:tc><w:tcPr><w:tcW w:w="4000" w:type="dxa"/></w:tcPr><w:p><w:r><w:t>{t}</w:t></w:r></w:p></w:tc></w:tr>"#
            )
        })
        .collect();
    format!(
        r#"<w:tbl><w:tblPr><w:tblW w:w="4000" w:type="dxa"/></w:tblPr><w:tblGrid><w:gridCol w:w="4000"/></w:tblGrid>{rows}</w:tbl>"#
    )
}

fn pages_with(doc: &crate::docx_layout::PagedDocument, needle: &str) -> Vec<usize> {
    doc.pages
        .iter()
        .enumerate()
        .filter(|(_, p)| {
            let text: String = p
                .list
                .items
                .iter()
                .filter_map(|i| match i {
                    Item::Glyphs(g) => Some(g.text.as_str()),
                    _ => None,
                })
                .collect();
            text.contains(needle)
        })
        .map(|(i, _)| i)
        .collect()
}

#[test]
fn a_marked_header_row_is_drawn_again_on_every_page_the_table_spans() {
    let fonts = crate::text::FontLibrary::bundled();
    let layout =
        |b: &[u8]| crate::docx_layout::layout_docx(b, &fonts, &Default::default()).unwrap();
    let input = doc_of(&long_table(60));
    let before = layout(&input);
    assert!(before.pages.len() >= 2);
    assert_eq!(pages_with(&before, "Tiêu đề cột"), [0]);
    let out = run(&input, &header_edit(1));
    let after = layout(&out);
    assert_eq!(after.tables[0].header_rows, 1);
    assert_eq!(after.tables[0].grid, [4000]);
    let pages = pages_with(&after, "Tiêu đề cột");
    assert!(
        pages.len() >= 2 && pages[1] == 1,
        "header on pages {pages:?}"
    );
    // Every data row is still drawn once.
    for i in [1, 30, 60] {
        assert_eq!(pages_with(&after, &format!("Dòng {i}")).len(), 1);
    }
}

fn delete_edit() -> TableEdit {
    TableEdit::DeleteTable { table: 0 }
}

fn block_names(bytes: &[u8]) -> Vec<String> {
    body_of(bytes)
        .els()
        .map(|e| e.local().to_string())
        .collect()
}

#[test]
fn deleting_a_table_leaves_the_paragraphs_around_it() {
    let out = run(&doc_of(&table()), &delete_edit());
    assert_eq!(block_names(&out), ["p", "p", "sectPr"]);
    let xml = part_text(&out, "word/document.xml");
    assert!(xml.contains("Trước") && xml.contains("Sau") && !xml.contains("a1"));
}

#[test]
fn deleting_a_table_keeps_a_paragraph_where_word_needs_one() {
    // A paragraph and a table stay as they are around a deleted table.
    let apart = format!("{}<w:p/>{}", table(), table());
    let first = run(&mini(&apart), &delete_edit());
    assert_eq!(block_names(&first), ["p", "tbl", "sectPr"]);
    // The only block, or a table left last behind another table, gets a paragraph.
    let only = run(&mini(&table()), &delete_edit());
    assert_eq!(block_names(&only), ["p", "sectPr"]);
    let adjacent = format!("{}{}", table(), table());
    let second = run(&mini(&adjacent), &TableEdit::DeleteTable { table: 1 });
    assert_eq!(block_names(&second), ["tbl", "p", "sectPr"]);
    let first_of_two = run(&mini(&adjacent), &delete_edit());
    assert_eq!(block_names(&first_of_two), ["tbl", "sectPr"]);
}

#[test]
fn deleting_a_table_in_a_content_control_empties_the_control_into_a_paragraph() {
    let sdt = format!(
        "<w:sdt><w:sdtPr/><w:sdtContent>{}</w:sdtContent></w:sdt>",
        table()
    );
    let out = run(&mini(&format!("<w:p/>{sdt}<w:p/>")), &delete_edit());
    let body = body_of(&out);
    let sdt = body.els().find(|e| e.local() == "sdt").unwrap();
    let content = sdt.child("sdtContent").unwrap();
    assert_eq!(
        content
            .els()
            .map(|e| e.local().to_string())
            .collect::<Vec<_>>(),
        ["p"]
    );
}

#[test]
fn a_table_with_tracked_changes_is_not_deleted() {
    let t = r#"<w:tbl><w:tblGrid><w:gridCol w:w="2000"/></w:tblGrid><w:tr><w:tc><w:p><w:ins w:id="1" w:author="a"><w:r><w:t>x</w:t></w:r></w:ins></w:p></w:tc></w:tr></w:tbl>"#;
    assert!(matches!(
        edit_table(&doc_of(t), &delete_edit()),
        Err(ParaError::Refused(ParaRefusal::TrackedRow))
    ));
    assert!(matches!(
        edit_table(&doc_of(&table()), &TableEdit::DeleteTable { table: 4 }),
        Err(ParaError::Failed(_))
    ));
}
