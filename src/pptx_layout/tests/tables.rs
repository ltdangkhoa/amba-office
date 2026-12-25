//! Tables: grid, row heights, merges, cell properties and table styles.

use super::fixture::{runs, DeckSpec, SlideSpec};
use crate::color::Rgba;
use crate::display::Item;

pub(super) fn cell(text: &str, extra_attrs: &str, tc_pr: &str) -> String {
    format!(
        r#"<a:tc {extra_attrs}><a:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr sz="1400"/><a:t>{text}</a:t></a:r></a:p></a:txBody><a:tcPr {tc_pr}</a:tc>"#
    )
}

pub(super) fn table(style: &str, rows: &[String]) -> String {
    let trs: String = rows
        .iter()
        .map(|r| format!(r#"<a:tr h="254000">{r}</a:tr>"#))
        .collect();
    format!(
        r#"<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="4" name="Table 1"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr><p:xfrm><a:off x="1270000" y="1270000"/><a:ext cx="5080000" cy="762000"/></p:xfrm><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/table"><a:tbl><a:tblPr firstRow="1" bandRow="1">{style}</a:tblPr><a:tblGrid><a:gridCol w="2540000"/><a:gridCol w="1270000"/><a:gridCol w="1270000"/></a:tblGrid>{trs}</a:tbl></a:graphicData></a:graphic></p:graphicFrame>"#
    )
}

/// Filled paths after the slide background (a white page, then the master's fill).
fn fills(list: &crate::display::DisplayList) -> Vec<Rgba> {
    list.items
        .iter()
        .skip(2)
        .filter_map(|i| match i {
            Item::FillPath { color, .. } => Some(*color),
            _ => None,
        })
        .collect()
}

#[test]
fn the_default_style_colours_the_header_and_bands_and_rows_grow_to_their_text() {
    let rows = vec![
        format!(
            "{}{}{}",
            cell("Chỉ tiêu", "", "/>"),
            cell("2024", "", "/>"),
            cell("2025", "", "/>")
        ),
        format!(
            "{}{}{}",
            cell("Doanh thu thuần từ bán hàng và cung cấp dịch vụ", "", "/>"),
            cell("120", "", "/>"),
            cell("135", "", "/>")
        ),
        format!(
            "{}{}{}",
            cell("Lợi nhuận", "", "/>"),
            cell("12", "", "/>"),
            cell("15", "", "/>")
        ),
    ];
    let style = "<a:tableStyleId>{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}</a:tableStyleId>";
    let deck = DeckSpec::default()
        .with_slide(SlideSpec::new(table(style, &rows)))
        .layout();
    let s = &deck.slides[0];
    let f = fills(&s.list);
    let accent = Rgba::rgb(0x1F, 0x4E, 0x79);
    assert_eq!(
        f.iter().filter(|c| **c == accent).count(),
        3,
        "header cells in accent 1: {f:?}"
    );
    // Banded rows: band 1 (row 2) is a lighter tint than the whole table's (row 3).
    assert!(f.len() >= 9);
    assert_ne!(f[3], f[6]);
    // Header text is bold and white; body text black.
    let rs = runs(&s.list);
    let head = rs.iter().find(|r| r.text == "Chỉ tiêu").unwrap();
    assert_eq!(head.color, Rgba::WHITE);
    assert_eq!(s.list.fonts[head.font.0 as usize].weight, 700);
    assert_eq!(
        rs.iter().find(|r| r.text == "120").unwrap().color,
        Rgba::BLACK
    );
    // The long label wraps in its 200 pt column, so its row is taller than the stored 20 pt.
    let lines: Vec<_> = s.texts.iter().filter(|t| t.paragraph == 3).collect();
    assert!(lines.len() >= 2, "{:?}", s.texts);
    let profit = s.texts.iter().find(|t| t.text == "Lợi nhuận").unwrap();
    assert!(
        profit.rect.y > 100.0 + 20.0 + 40.0,
        "row 3 is pushed down: {:?}",
        profit.rect
    );
    // White borders between cells.
    assert!(s
        .list
        .items
        .iter()
        .any(|i| matches!(i, Item::StrokePath { color, .. } if *color == Rgba::WHITE)));
}

#[test]
fn merged_cells_span_and_cell_properties_override_the_style() {
    let rows = vec![
        format!(
            "{}{}{}",
            cell("Gộp", r#"gridSpan="2""#, "/>"),
            cell("", r#"hMerge="1""#, "/>"),
            cell("C", "", "/>")
        ),
        format!(
            "{}{}{}",
            cell(
                "Ô màu",
                "",
                r#"anchor="ctr" marL="0"><a:lnB w="25400"><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill></a:lnB><a:solidFill><a:srgbClr val="FFFF00"/></a:solidFill></a:tcPr>"#
            ),
            cell("x", "", "/>"),
            cell("y", "", "/>")
        ),
    ];
    let deck = DeckSpec::default()
        .with_slide(SlideSpec::new(table("", &rows)))
        .layout();
    let s = &deck.slides[0];
    // No style: only the explicit fill.
    assert_eq!(fills(&s.list), vec![Rgba::rgb(0xFF, 0xFF, 0)]);
    assert!(s.list.items.iter().any(|i| matches!(i, Item::StrokePath { color, stroke, .. } if *color == Rgba::rgb(255, 0, 0) && stroke.width == 2.0)));
    // The merged cell centres nothing (left aligned) but spans 300 pt: its text is in the
    // first 300 pt; "C" starts in the third column.
    let c = s.texts.iter().find(|t| t.text == "C").unwrap();
    assert!(c.rect.x >= 100.0 + 300.0, "{:?}", c.rect);
    let colored = s.texts.iter().find(|t| t.text == "Ô màu").unwrap();
    assert!(
        (colored.rect.x - 100.0).abs() < 0.5,
        "marL=0: {:?}",
        colored.rect
    );
    assert_eq!(s.texts.iter().filter(|t| t.text.is_empty()).count(), 0);
}

#[test]
fn cell_and_group_child_text_carry_the_edit_address() {
    let rows = vec![
        format!(
            "{}{}{}",
            cell("Khu vực", "", "/>"),
            cell("2024", "", "/>"),
            cell("2025", "", "/>")
        ),
        format!(
            "{}{}{}",
            cell("Miền Bắc", "", "/>"),
            cell("120", "", "/>"),
            cell("135", "", "/>")
        ),
    ];
    let group = r#"<p:grpSp><p:nvGrpSpPr><p:cNvPr id="9" name="G"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x="1270000" y="3810000"/><a:ext cx="2540000" cy="635000"/><a:chOff x="0" y="0"/><a:chExt cx="5080000" cy="1270000"/></a:xfrm></p:grpSpPr><p:sp><p:nvSpPr><p:cNvPr id="11" name="A"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="5080000" cy="1270000"/></a:xfrm></p:spPr><p:txBody><a:bodyPr/><a:p><a:r><a:t>Nhận đơn</a:t></a:r></a:p></p:txBody></p:sp></p:grpSp>"#;
    let deck = DeckSpec::default()
        .with_slide(SlideSpec::new(format!("{}{group}", table("", &rows))))
        .layout();
    let t = &deck.slides[0].texts;
    let by = |s: &str| t.iter().find(|x| x.text == s).unwrap();
    let c = by("Miền Bắc");
    assert_eq!(
        (
            c.shape.as_str(),
            c.shape_para,
            c.edit_shape.as_deref(),
            c.cell
        ),
        ("4", Some(0), Some("4"), Some((1, 0)))
    );
    assert_eq!(by("2025").cell, Some((0, 2)));
    let g = by("Nhận đơn");
    assert_eq!(
        (
            g.shape.as_str(),
            g.shape_para,
            g.edit_shape.as_deref(),
            g.cell
        ),
        ("9", Some(0), Some("11"), None)
    );
    // The child's line is where the group maps it (the group halves its children).
    assert!(
        (g.rect.x - 100.0).abs() < 8.0 && (g.rect.y - 300.0).abs() < 40.0,
        "{:?}",
        g.rect
    );
}
