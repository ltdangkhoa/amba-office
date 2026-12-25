//! Frames (`w:framePr`) and positioned tables (`w:tblpPr`) go where their position says (BIN40).

use super::fixture::{p, tc, Fx};
use super::{layout, runs};
use crate::docx_layout::{PagedDocument, ParagraphFragment};

const NORMAL: &str = r#"<w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/></w:style>"#;
const PAGE_W: f32 = 595.3;

fn doc(body: String) -> PagedDocument {
    layout(
        &Fx {
            styles: NORMAL.into(),
            body,
            ..Fx::default()
        }
        .build(),
    )
}

/// Left edge and baseline of the first glyph run starting with `text` on page 0.
fn at(d: &PagedDocument, text: &str) -> (f32, f32) {
    let list = &d.pages[0].list;
    let g = runs(list)
        .into_iter()
        .find(|g| g.text.starts_with(text))
        .unwrap_or_else(|| panic!("no run {text:?}"));
    (g.x, g.y)
}

fn table(tblpr: &str) -> String {
    format!(
        r#"<w:tbl><w:tblPr>{tblpr}<w:tblW w:w="0" w:type="auto"/></w:tblPr><w:tblGrid><w:gridCol w:w="2000"/><w:gridCol w:w="2000"/></w:tblGrid><w:tr>{}{}</w:tr></w:tbl>"#,
        tc("", &["Cell A"]),
        tc("", &["Cell B"])
    )
}

fn four() -> String {
    ["One", "Two", "Three", "Four"]
        .iter()
        .map(|t| p(None, "", t))
        .collect()
}

#[test]
fn a_table_anchored_to_its_paragraph_goes_below_it() {
    let tblp = r#"<w:tblpPr w:leftFromText="180" w:rightFromText="180" w:vertAnchor="text" w:horzAnchor="text" w:tblpX="0" w:tblpY="2835"/>"#;
    let body = format!("{}{}{}", four(), table(tblp), p(None, "", "After"));
    let d = doc(body);
    let (_, after) = at(&d, "After");
    let (_, four_y) = at(&d, "Four");
    let (cell_x, cell) = at(&d, "Cell A");
    // The paragraph keeps its place in the flow; the table is 5 cm (141.75 pt) below its top.
    assert!(after > four_y, "{after} {four_y}");
    let below = cell - after;
    assert!((below - 141.75).abs() < 4.0, "cell {cell} after {after}");
    assert!(cell_x < 120.0, "{cell_x}");
}

#[test]
fn an_inline_table_spec_stays_in_the_flow() {
    let tblp = r#"<w:tblpPr w:vertAnchor="text" w:horzAnchor="text" w:tblpYSpec="inline"/>"#;
    let body = format!("{}{}{}", four(), table(tblp), p(None, "", "After"));
    let d = doc(body);
    let (_, four_y) = at(&d, "Four");
    let (_, cell) = at(&d, "Cell A");
    let (_, after) = at(&d, "After");
    assert!(four_y < cell && cell < after, "{four_y} {cell} {after}");
}

#[test]
fn a_page_frame_goes_to_its_position_and_text_flows_on() {
    let frame = r#"<w:framePr w:w="2880" w:wrap="around" w:vAnchor="page" w:hAnchor="page" w:xAlign="right" w:y="5760"/>"#;
    let body = format!(
        "{}{}{}",
        p(None, "", "Before"),
        p(None, frame, "Framed note"),
        p(None, "", "After")
    );
    let d = doc(body);
    let (fx, fy) = at(&d, "Framed");
    assert!(fx >= PAGE_W - 144.0 - 0.5, "{fx}");
    assert!(fy > 288.0 && fy < 288.0 + 20.0, "{fy}");
    // The framed paragraph left the flow: "After" follows "Before" directly.
    let (_, before) = at(&d, "Before");
    let (_, after) = at(&d, "After");
    assert!(after - before < 30.0, "{before} {after}");
    // It is still a caret target.
    assert!(
        d.fragments.iter().any(|f| f.paragraph == 1),
        "framed paragraph not placed"
    );
}

#[test]
fn a_drop_cap_frame_stays_in_the_flow() {
    let frame = r#"<w:framePr w:dropCap="drop" w:lines="3" w:wrap="around" w:vAnchor="text" w:hAnchor="text"/>"#;
    let body = format!("{}{}", p(None, frame, "D"), p(None, "", "rop cap text"));
    let d = doc(body);
    let (_, dy) = at(&d, "D");
    let (_, ry) = at(&d, "rop");
    assert!(dy < ry, "{dy} {ry}");
}

#[test]
fn a_positioned_table_taller_than_a_page_splits_in_the_flow() {
    let tblp = r#"<w:tblpPr w:vertAnchor="text" w:horzAnchor="text" w:tblpX="0" w:tblpY="0"/>"#;
    let rows: String = (0..80)
        .map(|i| format!("<w:tr>{}</w:tr>", tc("", &[&format!("Row {i}")])))
        .collect();
    let body = format!(
        r#"<w:tbl><w:tblPr>{tblp}</w:tblPr><w:tblGrid><w:gridCol w:w="3000"/></w:tblGrid>{rows}</w:tbl>{}"#,
        p(None, "", "After")
    );
    let d = doc(body);
    assert!(d.pages.len() >= 2, "{} pages", d.pages.len());
    let last = &d.pages[d.pages.len() - 1].list;
    assert!(runs(last).iter().any(|g| g.text.starts_with("Row 79")));
}

#[test]
fn a_positioned_table_that_runs_past_the_page_moves_with_its_paragraph() {
    let tblp = r#"<w:tblpPr w:vertAnchor="text" w:horzAnchor="text" w:tblpX="0" w:tblpY="0"/>"#;
    let lines: String = (0..25).map(|i| p(None, "", &format!("Line {i}"))).collect();
    let rows: String = (0..12)
        .map(|i| format!("<w:tr>{}</w:tr>", tc("", &[&format!("Row {i}")])))
        .collect();
    let body = format!(
        r#"{lines}<w:tbl><w:tblPr>{tblp}</w:tblPr><w:tblGrid><w:gridCol w:w="3000"/></w:tblGrid>{rows}</w:tbl>{}"#,
        p(None, "", "After")
    );
    let d = doc(body);
    let page_of = |t: &str| {
        d.pages
            .iter()
            .position(|pg| runs(&pg.list).iter().any(|g| g.text.starts_with(t)))
    };
    assert_eq!(page_of("Line 0"), Some(0));
    assert_eq!(page_of("Row 0"), Some(1));
    assert_eq!(page_of("After"), Some(1));
}

/// Page, place on it, characters and cell of a paragraph's one fragment.
fn only(d: &PagedDocument, paragraph: u32) -> &ParagraphFragment {
    let all = d.fragments.iter().chain(&d.story_fragments);
    let own: Vec<_> = all.filter(|f| f.paragraph == paragraph).collect();
    assert_eq!(own.len(), 1, "paragraph {paragraph}: {own:?}");
    own[0]
}

#[test]
fn the_cells_of_a_positioned_table_are_caret_targets() {
    let tblp = r#"<w:tblpPr w:vertAnchor="text" w:horzAnchor="text" w:tblpX="0" w:tblpY="1200"/>"#;
    let body = format!("{}{}{}", four(), table(tblp), p(None, "", "After"));
    let d = doc(body);
    for (paragraph, text) in [(4, "Cell A"), (5, "Cell B")] {
        let f = only(&d, paragraph);
        let (x, y) = at(&d, text);
        assert_eq!((f.page, f.start, f.end), (0, 0, 6));
        assert!((f.rect.x - x).abs() < 0.02, "{f:?} {x}");
        assert!(f.rect.y < y && y < f.rect.bottom(), "{f:?} {y}");
        let cell = f.cell.expect("in a cell");
        assert!(cell.x < x && cell.y <= f.rect.y && f.rect.bottom() <= cell.bottom() + 0.1);
    }
    // The paragraph the table is anchored in comes once, as before.
    assert_eq!(only(&d, 6).cell, None);
}

#[test]
fn a_table_in_a_positioned_one_has_caret_targets_too() {
    let tblp = r#"<w:tblpPr w:vertAnchor="text" w:horzAnchor="text" w:tblpX="0" w:tblpY="1200"/>"#;
    let cell = format!("<w:tc><w:tcPr/>{}{}</w:tc>", table(""), p(None, "", "End"));
    let outer = format!(
        r#"<w:tbl><w:tblPr>{tblp}</w:tblPr><w:tblGrid><w:gridCol w:w="6000"/></w:tblGrid><w:tr>{cell}</w:tr></w:tbl>"#
    );
    let d = doc(format!("{outer}{}", p(None, "", "After")));
    for (paragraph, text) in [(0, "Cell A"), (1, "Cell B"), (2, "End"), (3, "After")] {
        let f = only(&d, paragraph);
        let (x, y) = at(&d, text);
        assert!((f.rect.x - x).abs() < 0.02 && f.rect.y < y && y < f.rect.bottom());
    }
    let (a, end) = (only(&d, 0).cell.unwrap(), only(&d, 2).cell.unwrap());
    assert!(
        a.w < end.w && a.y >= end.y,
        "the inner cell in the outer one"
    );
}
