//! First-page and even-page headers and footers, and tables inside headers (F-w-hdr2): the
//! "different first page" switch, creating a first or even header, the layout choosing the
//! right part per page, row edits and a paste in a header table, the gate passing each result.

use std::io::Write;

use super::owner_hf::{create_header_footer_of, set_title_page};
use super::owner_table::{PasteCell, PastedTable};
use super::owner_table_fill::fill_cells;
use super::para_edit::{edit_paragraph_text, ParaError, ParaRefusal};
use super::table_edit::{edit_table, RowSide, TableEdit};
use super::target::{within, ParaScope};
use super::test_support::{changed, mini, mini_hf, part_text, parts};
use crate::docx_layout::{layout_docx, LayoutOptions, PagedDocument, STORY_BASE};
use crate::edit_docx::DocEdited;
use crate::gate_docx::verify_docx_edit;
use crate::text::FontLibrary;

const PAGES: &str = r#"<w:p><w:r><w:t>One</w:t></w:r></w:p><w:p><w:r><w:br w:type="page"/></w:r></w:p><w:p><w:r><w:t>Two</w:t></w:r></w:p><w:p><w:r><w:br w:type="page"/></w:r></w:p><w:p><w:r><w:t>Three</w:t></w:r></w:p>"#;
const HEADER: &str = "word/header1.xml";

fn gated(input: &[u8], e: &DocEdited) {
    let g = verify_docx_edit(input, &e.bytes, &e.scope, None);
    assert!(g.ok, "gate: {:?}", g.problems);
}

fn lay(bytes: &[u8]) -> PagedDocument {
    layout_docx(bytes, &FontLibrary::bundled(), &LayoutOptions::default()).expect("layout")
}

/// `bytes` with `from` replaced by `to` in `part`.
fn patched(bytes: &[u8], part: &str, from: &str, to: &str) -> Vec<u8> {
    let mut buf = std::io::Cursor::new(Vec::new());
    let mut z = zip::ZipWriter::new(&mut buf);
    for (n, c) in parts(bytes) {
        z.start_file(n.as_str(), zip::write::SimpleFileOptions::default())
            .unwrap();
        let text = String::from_utf8_lossy(&c);
        let text = if n == part {
            text.replace(from, to)
        } else {
            text.into_owned()
        };
        z.write_all(text.as_bytes()).unwrap();
    }
    z.finish().unwrap();
    buf.into_inner()
}

fn with_hf() -> Vec<u8> {
    mini_hf(
        PAGES,
        r#"<w:p><w:r><w:t>Default head</w:t></w:r></w:p>"#,
        r#"<w:p><w:r><w:t>Default foot</w:t></w:r></w:p>"#,
    )
}

/// Whether page `p` draws a paragraph of `part`.
fn on_page(d: &PagedDocument, p: u32, part: &str) -> bool {
    d.story_fragments.iter().any(|f| {
        f.page == p
            && d.stories
                .get((f.paragraph - STORY_BASE) as usize)
                .and_then(|s| s.part.as_deref())
                == Some(part)
    })
}

#[test]
fn the_switch_gives_a_section_empty_first_parts_and_the_layout_uses_them_on_page_one() {
    let input = with_hf();
    let t = set_title_page(&input, None, true).expect("on");
    gated(&input, &t.edited);
    assert_eq!(t.parts.len(), 2, "{:?}", t.parts);
    let x = part_text(&t.edited.bytes, "word/document.xml");
    assert!(x.contains("<w:titlePg/>"), "{x}");
    assert!(x.contains(r#"w:headerReference w:type="first""#), "{x}");
    assert!(x.contains(r#"w:footerReference w:type="first""#), "{x}");
    let d = lay(&t.edited.bytes);
    assert_eq!(d.pages.len(), 3);
    assert_eq!(d.pages[0].hf_slot, 1);
    assert!(d.pages[0].title_page);
    assert_eq!(d.pages[1].hf_slot, 0);
    // Page 1 draws the first header, pages 2 and 3 the default one.
    let first = &t.parts[0];
    assert!(on_page(&d, 0, first) && !on_page(&d, 0, HEADER));
    assert!(on_page(&d, 1, HEADER) && on_page(&d, 2, HEADER));
}

#[test]
fn typing_in_the_first_header_changes_page_one_only_and_the_switch_turns_off_again() {
    let input = with_hf();
    let on = set_title_page(&input, None, true).expect("on").edited.bytes;
    let first = "word/header2.xml";
    let typed = within(&ParaScope::Part(first.into()), || {
        edit_paragraph_text(&on, 0, "", "Cover")
    })
    .expect("typed");
    gated(&on, &typed.edited);
    assert_eq!(changed(&on, &typed.edited.bytes), vec![first.to_string()]);
    let d = lay(&typed.edited.bytes);
    assert!(d
        .stories
        .iter()
        .any(|s| s.text == "Cover" && s.part.as_deref() == Some(first)));
    assert!(matches!(
        set_title_page(&on, None, true),
        Err(ParaError::Refused(ParaRefusal::NoChange))
    ));
    let off = set_title_page(&typed.edited.bytes, None, false).expect("off");
    gated(&typed.edited.bytes, &off.edited);
    assert!(!part_text(&off.edited.bytes, "word/document.xml").contains("<w:titlePg"));
    assert!(off.parts.is_empty());
    assert_eq!(lay(&off.edited.bytes).pages[0].hf_slot, 0);
    // Turning it on again reuses the first parts.
    let again = set_title_page(&off.edited.bytes, None, true).expect("again");
    gated(&off.edited.bytes, &again.edited);
    assert!(again.parts.is_empty());
}

#[test]
fn a_first_header_is_created_where_there_is_none_and_turns_titlepg_on() {
    let input = mini(PAGES);
    let c = create_header_footer_of(&input, "header", None, "first").expect("create");
    gated(&input, &c.edited);
    assert!(part_text(&c.edited.bytes, "word/document.xml").contains("<w:titlePg/>"));
    let d = lay(&c.edited.bytes);
    assert_eq!(d.pages[0].hf_slot, 1);
    assert!(d
        .stories
        .iter()
        .any(|s| s.part.as_deref() == Some(c.part.as_str())));
    assert!(matches!(
        create_header_footer_of(&c.edited.bytes, "header", None, "first"),
        Err(ParaError::Refused(ParaRefusal::NoChange))
    ));
}

#[test]
fn even_page_headers_need_the_even_odd_setting_and_then_serve_even_pages() {
    let input = mini(PAGES);
    match create_header_footer_of(&input, "header", None, "even") {
        Err(ParaError::Refused(r)) => assert_eq!(r.detail(), Some("even-pages-off")),
        other => panic!("expected a refusal, got {:?}", other.map(|c| c.part)),
    }
    let on = patched(
        &input,
        "word/settings.xml",
        "<w:compat/>",
        "<w:evenAndOddHeaders/><w:compat/>",
    );
    let c = create_header_footer_of(&on, "header", None, "even").expect("create");
    gated(&on, &c.edited);
    let d = lay(&c.edited.bytes);
    assert_eq!(
        (d.pages[0].hf_slot, d.pages[1].hf_slot, d.pages[2].hf_slot),
        (0, 2, 0)
    );
}

fn hdr_table() -> String {
    let rows: String = (1..=2)
        .map(|r| {
            let cells: String = ["a", "b"]
                .iter()
                .map(|c| format!(r#"<w:tc><w:tcPr><w:tcW w:w="3000" w:type="dxa"/></w:tcPr><w:p><w:r><w:t>{c}{r}</w:t></w:r></w:p></w:tc>"#))
                .collect();
            format!("<w:tr>{cells}</w:tr>")
        })
        .collect();
    format!(
        r#"<w:tbl><w:tblPr><w:tblW w:w="6000" w:type="dxa"/></w:tblPr><w:tblGrid><w:gridCol w:w="3000"/><w:gridCol w:w="3000"/></w:tblGrid>{rows}</w:tbl><w:p/>"#
    )
}

fn in_header<T>(f: impl FnOnce() -> T) -> T {
    within(&ParaScope::Part(HEADER.into()), f)
}

#[test]
fn the_layout_maps_a_header_table_by_story_paragraph() {
    let input = mini_hf(PAGES, &hdr_table(), "<w:p/>");
    let d = lay(&input);
    assert_eq!(d.story_tables.len(), 1);
    let t = &d.story_tables[0];
    assert_eq!((t.part.as_str(), t.index, t.cells.len()), (HEADER, 0, 4));
    let c = t.cells.iter().find(|c| c.row == 1 && c.col == 1).unwrap();
    assert_eq!(d.stories[(c.first - STORY_BASE) as usize].text, "b2");
    assert!(d.tables.is_empty(), "body tables stay apart");
}

#[test]
fn rows_are_added_and_deleted_in_a_header_table_and_the_gate_passes() {
    let input = mini_hf(PAGES, &hdr_table(), "<w:p/>");
    let add = in_header(|| {
        edit_table(
            &input,
            &TableEdit::InsertRows {
                table: 0,
                at: 0,
                count: 1,
                side: RowSide::Below,
            },
        )
    })
    .expect("insert");
    gated(&input, &add.edited);
    assert_eq!((add.rows, add.cols), (3, 2));
    assert_eq!(changed(&input, &add.edited.bytes), vec![HEADER.to_string()]);
    assert_eq!(lay(&add.edited.bytes).story_tables[0].cells.len(), 6);
    let del = in_header(|| {
        edit_table(
            &add.edited.bytes,
            &TableEdit::DeleteRows {
                table: 0,
                at: 1,
                count: 1,
            },
        )
    })
    .expect("delete");
    gated(&add.edited.bytes, &del.edited);
    assert_eq!(del.rows, 2);
    // The body has no table: addressing one there fails, nothing is written.
    assert!(edit_table(
        &input,
        &TableEdit::DeleteRows {
            table: 0,
            at: 0,
            count: 1
        }
    )
    .is_err());
}

#[test]
fn a_range_pasted_into_a_header_table_fills_it_and_adds_rows() {
    let input = mini_hf(PAGES, &hdr_table(), "<w:p/>");
    let cell = |t: &str| PasteCell {
        text: t.into(),
        ..Default::default()
    };
    let pasted = PastedTable {
        rows: vec![
            vec![cell("x1"), cell("y1")],
            vec![cell("x2"), cell("y2")],
            vec![cell("x3"), cell("y3")],
        ],
        col_widths: vec![],
    };
    let f = in_header(|| fill_cells(&input, 0, 1, 0, &pasted)).expect("fill");
    gated(&input, &f.edited);
    assert_eq!((f.rows, f.added_rows), (4, 2));
    assert_eq!(changed(&input, &f.edited.bytes), vec![HEADER.to_string()]);
    let h = part_text(&f.edited.bytes, HEADER);
    assert!(
        h.contains("x1") && h.contains("y3") && h.contains("a1"),
        "{h}"
    );
}

#[test]
fn header_table_cells_are_placed_with_their_cell_box_on_every_page_that_draws_them() {
    let input = mini_hf(PAGES, &hdr_table(), "<w:p/>");
    let d = lay(&input);
    let t = &d.story_tables[0];
    for page in 0..3u32 {
        for c in &t.cells {
            let f = d
                .story_fragments
                .iter()
                .find(|f| f.page == page && f.paragraph == c.first)
                .unwrap_or_else(|| panic!("cell ({}, {}) on page {page}", c.row, c.col));
            assert!(f.cell.is_some(), "the cell box is recorded");
        }
    }
}

#[test]
fn typing_in_a_header_table_cell_reaches_that_cell() {
    let input = mini_hf(PAGES, &hdr_table(), "<w:p/>");
    let t = in_header(|| edit_paragraph_text(&input, 2, "a2", "a2X")).expect("typed");
    gated(&input, &t.edited);
    let h = part_text(&t.edited.bytes, HEADER);
    assert!(
        h.contains(">X<") && h.contains(">a2<") && h.contains("b2"),
        "{h}"
    );
}
