//! The layout's table map (W3d-B): which body paragraphs sit in which cell of which table.

use super::fonts;
use crate::docx::test_support::mini;
use crate::docx_layout::{layout_docx, LayoutOptions};

fn p(t: &str) -> String {
    format!(r#"<w:p><w:r><w:t>{t}</w:t></w:r></w:p>"#)
}

#[test]
fn cells_carry_grid_columns_spans_and_merges() {
    let body = format!(
        r#"{}<w:tbl><w:tblGrid><w:gridCol w:w="2000"/><w:gridCol w:w="2000"/><w:gridCol w:w="2000"/></w:tblGrid>
<w:tr><w:tc><w:tcPr><w:gridSpan w:val="2"/></w:tcPr>{}</w:tc><w:tc>{}</w:tc></w:tr>
<w:tr><w:tc><w:tcPr><w:vMerge w:val="restart"/></w:tcPr>{}</w:tc><w:tc>{}</w:tc><w:tc>{}</w:tc></w:tr>
<w:tr><w:tc><w:tcPr><w:vMerge/></w:tcPr>{}</w:tc><w:tc>{}</w:tc><w:tc>{}</w:tc></w:tr></w:tbl>{}
<w:tbl><w:tblGrid><w:gridCol w:w="2000"/></w:tblGrid><w:tr><w:tc>{}</w:tc></w:tr></w:tbl>"#,
        p("before"),
        p("a"),
        p("b"),
        p("c"),
        p("d"),
        p("e"),
        p("f"),
        p("g"),
        p("h"),
        p("after"),
        p("solo")
    );
    let doc = layout_docx(&mini(&body), fonts(), &LayoutOptions::default()).unwrap();
    assert_eq!(doc.tables.len(), 2);
    let cells: Vec<_> = doc.tables[0]
        .cells
        .iter()
        .map(|c| (c.row, c.col, c.col_span, c.v_merge, c.first))
        .collect();
    assert_eq!(
        cells,
        vec![
            (0, 0, 2, 0, 1),
            (0, 2, 1, 0, 2),
            (1, 0, 1, 1, 3),
            (1, 1, 1, 0, 4),
            (1, 2, 1, 0, 5),
            (2, 0, 1, 2, 6),
            (2, 1, 1, 0, 7),
            (2, 2, 1, 0, 8)
        ]
    );
    assert_eq!(
        (doc.tables[1].cells[0].first, doc.tables[1].cells[0].last),
        (10, 10)
    );
}

#[test]
fn nested_tables_are_not_counted() {
    let inner = format!(
        r#"<w:tbl><w:tblGrid><w:gridCol w:w="1000"/></w:tblGrid><w:tr><w:tc>{}</w:tc></w:tr></w:tbl>"#,
        p("in")
    );
    let body = format!(
        r#"<w:tbl><w:tblGrid><w:gridCol w:w="3000"/></w:tblGrid><w:tr><w:tc>{}{inner}{}</w:tc></w:tr></w:tbl>"#,
        p("x"),
        p("y")
    );
    let doc = layout_docx(&mini(&body), fonts(), &LayoutOptions::default()).unwrap();
    assert_eq!(doc.tables.len(), 1);
    assert_eq!(doc.tables[0].cells.len(), 1);
    assert_eq!(
        (doc.tables[0].cells[0].first, doc.tables[0].cells[0].last),
        (0, 2)
    );
}
