//! WL2: what an editor needs to place the caret like Word before a new layout: where a list
//! item's text starts after its label, and the paragraph's tab stops on the page.

use super::fixture::{p, Fx, A4};
use super::layout;
use crate::text::TabKind;

/// Left margin of [`A4`], points.
const LEFT: f32 = 1701.0 / 20.0;

fn numbering() -> String {
    let lvl = |i: u32, text: &str| {
        format!(
            r#"<w:lvl w:ilvl="{i}"><w:start w:val="1"/><w:numFmt w:val="decimal"/><w:lvlText w:val="{text}"/><w:lvlJc w:val="left"/><w:pPr><w:ind w:left="{}" w:hanging="720"/></w:pPr></w:lvl>"#,
            720 * (i + 1)
        )
    };
    format!(
        r#"<w:abstractNum w:abstractNumId="0">{}{}</w:abstractNum><w:num w:numId="1"><w:abstractNumId w:val="0"/></w:num>"#,
        lvl(0, "%1."),
        lvl(1, "%1.%2.")
    )
}

fn num(level: u32) -> String {
    format!(r#"<w:numPr><w:ilvl w:val="{level}"/><w:numId w:val="1"/></w:numPr>"#)
}

#[test]
fn a_list_item_tells_where_its_text_starts() {
    let fx = Fx {
        numbering: numbering(),
        body: [
            p(None, &num(0), "Mục một"),
            p(None, &num(0), ""),
            p(None, &num(1), "Mục con"),
            p(None, "", "Đoạn thường"),
        ]
        .concat(),
        sect: A4.into(),
        ..Fx::default()
    };
    let doc = layout(&fx.build());
    let text_x = |i: u32| {
        doc.fragments
            .iter()
            .find(|f| f.paragraph == i)
            .unwrap()
            .text_x
    };
    for (i, level) in [(0, 0.0), (1, 0.0), (2, 1.0)] {
        let x = text_x(i).expect("a list item has a text start");
        assert!(
            (x - (LEFT + 36.0 * (level + 1.0))).abs() < 0.5,
            "item {i}: text at {x}"
        );
    }
    assert_eq!(text_x(3), None);
    // The hanging indent is the label's stop, on the item's first line.
    let tabs = doc.fragments[0]
        .tabs
        .as_ref()
        .expect("a hanging indent has a stop");
    assert!((tabs.hang.unwrap() - (LEFT + 36.0)).abs() < 0.5);
}

#[test]
fn custom_tab_stops_reach_the_editor_in_page_points() {
    let stops = r#"<w:tabs><w:tab w:val="center" w:pos="4320"/><w:tab w:val="right" w:pos="8640"/></w:tabs>"#;
    let fx = Fx {
        body: [p(None, stops, "Cột\tGiữa"), p(None, "", "Đoạn thường")].concat(),
        sect: A4.into(),
        ..Fx::default()
    };
    let doc = layout(&fx.build());
    let tabs = doc.fragments[0].tabs.as_ref().expect("custom stops");
    assert_eq!(tabs.stops.len(), 2);
    assert!((tabs.stops[0].0 - (LEFT + 216.0)).abs() < 0.01);
    assert_eq!(tabs.stops[0].1, TabKind::Center);
    assert_eq!(tabs.stops[1].1, TabKind::Right);
    assert!((tabs.interval - 36.0).abs() < 0.01);
    // Only the default stops: nothing to send.
    assert!(doc.fragments[1].tabs.is_none());
}

/// WL12: the space an Enter puts between a paragraph and its new part is the gap the layout
/// leaves between two paragraphs of that style; contextual spacing leaves none.
#[test]
fn a_paragraph_tells_the_gap_an_enter_leaves() {
    let spaced = r#"<w:spacing w:before="120" w:after="160"/>"#;
    let tight = r#"<w:spacing w:before="120" w:after="160"/><w:contextualSpacing/>"#;
    let fx = Fx {
        body: [
            p(None, spaced, "Đoạn một"),
            p(None, spaced, "Đoạn hai"),
            p(None, tight, "Đoạn ba"),
            p(None, tight, "Đoạn bốn"),
        ]
        .concat(),
        sect: A4.into(),
        ..Fx::default()
    };
    let doc = layout(&fx.build());
    let f = |i: u32| doc.fragments.iter().find(|f| f.paragraph == i).unwrap();
    let gap = |i: u32| f(i + 1).rect.y - (f(i).rect.y + f(i).rect.h);
    assert!((f(0).split_gap - 8.0).abs() < 0.01, "{}", f(0).split_gap);
    assert!((gap(0) - f(0).split_gap).abs() < 0.01, "gap {}", gap(0));
    assert_eq!(f(2).split_gap, 0.0);
    assert!(gap(2).abs() < 0.01, "gap {}", gap(2));
}

#[test]
fn a_paragraph_tells_what_it_is_kept_together_with() {
    let style = r#"<w:style w:type="paragraph" w:styleId="Kept"><w:name w:val="Kept"/><w:pPr><w:keepNext/><w:keepLines/></w:pPr></w:style>"#;
    let off = r#"<w:keepNext w:val="0"/><w:keepLines w:val="0"/>"#;
    let cell = format!(
        r#"<w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w="4000"/></w:tblGrid><w:tr><w:tc><w:tcPr/>{}</w:tc></w:tr></w:tbl>"#,
        p(None, "<w:keepNext/>", "Ô")
    );
    let fx = Fx {
        styles: style.into(),
        body: [
            p(None, "", "Đoạn thường"),
            p(None, "<w:keepLines/>", "Giữ dòng"),
            p(None, "<w:keepNext/>", "Giữ với đoạn sau"),
            p(Some("Kept"), "", "Theo kiểu"),
            p(Some("Kept"), off, "Bỏ của kiểu"),
            cell,
            p(None, "", "Cuối"),
        ]
        .concat(),
        sect: A4.into(),
        ..Fx::default()
    };
    let doc = layout(&fx.build());
    let mut kept: Vec<_> = doc
        .fragments
        .iter()
        .map(|f| (f.paragraph, f.keep_lines, f.keep_next))
        .collect();
    kept.sort();
    assert_eq!(
        kept,
        [
            (0, false, false),
            (1, true, false),
            (2, false, true),
            (3, true, true),
            (4, false, false),
            (5, false, true),
            (6, false, false),
        ]
    );
}

#[test]
fn a_paragraph_tells_when_its_lines_may_stand_alone() {
    let style = r#"<w:style w:type="paragraph" w:styleId="Lone"><w:name w:val="Lone"/><w:pPr><w:widowControl w:val="0"/></w:pPr></w:style><w:style w:type="paragraph" w:styleId="Below"><w:name w:val="Below"/><w:basedOn w:val="Lone"/></w:style>"#;
    let off = r#"<w:widowControl w:val="0"/>"#;
    let fx = Fx {
        styles: style.into(),
        body: [
            p(None, "", "Không nói gì"),
            p(None, off, "Tắt"),
            p(None, "<w:widowControl/>", "Bật"),
            p(Some("Lone"), "", "Theo kiểu"),
            p(Some("Below"), "", "Theo kiểu của kiểu"),
            p(Some("Lone"), "<w:widowControl/>", "Bật lại"),
        ]
        .concat(),
        sect: A4.into(),
        ..Fx::default()
    };
    let doc = layout(&fx.build());
    let mut alone: Vec<_> = doc
        .fragments
        .iter()
        .map(|f| (f.paragraph, f.lone_lines))
        .collect();
    alone.sort();
    assert_eq!(
        alone,
        [
            (0, false),
            (1, true),
            (2, false),
            (3, true),
            (4, true),
            (5, false),
        ]
    );
}
