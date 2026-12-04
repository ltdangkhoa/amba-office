//! Placeholder inheritance (master → layout → slide), backgrounds, notes and slide metadata.

use super::fixture::{para, placeholder, runs, shape, DeckSpec, SlideSpec};
use crate::color::Rgba;
use crate::display::Item;
use crate::location::Location;

/// A layout whose title placeholder centres its text and is placed lower than the master's.
const LAYOUT_TITLE: &str = r#"<p:sp><p:nvSpPr><p:cNvPr id="2" name="Title"/><p:cNvSpPr/><p:nvPr><p:ph type="title"/></p:nvPr></p:nvSpPr><p:spPr><a:xfrm><a:off x="1270000" y="2540000"/><a:ext cx="9652000" cy="1270000"/></a:xfrm></p:spPr><p:txBody><a:bodyPr/><a:lstStyle><a:lvl1pPr algn="ctr"/></a:lstStyle><a:p><a:endParaRPr/></a:p></p:txBody></p:sp>"#;

#[test]
fn a_slide_placeholder_takes_position_and_text_style_from_layout_and_master() {
    let deck = DeckSpec {
        layout_tree: LAYOUT_TITLE.into(),
        ..DeckSpec::default()
    }
    .with_slide(SlideSpec::new(placeholder(
        5,
        "title",
        0,
        &para("Kết quả kinh doanh"),
    )))
    .layout();
    assert!((deck.width - 960.0).abs() < 0.01 && (deck.height - 540.0).abs() < 0.01);
    let s = &deck.slides[0];
    assert_eq!(s.title, "Kết quả kinh doanh");
    // The master's title text ("Master title") is a placeholder: never drawn.
    let rs = runs(&s.list);
    assert_eq!(
        rs.iter().map(|r| r.text.as_str()).collect::<String>(),
        "Kết quả kinh doanh",
        "{rs:?}"
    );
    // Title style: 44 pt bold in accent 1, the major font (Cambria → Caladea; the letters it
    // lacks come from Noto Sans).
    assert!(rs
        .iter()
        .all(|r| r.size == 44.0 && r.color == Rgba::rgb(0x1F, 0x4E, 0x79)));
    let run = rs[0];
    let font = &s.list.fonts[run.font.0 as usize];
    assert_eq!(font.weight, 700);
    assert!(
        font.family == "Caladea" || font.family == "Noto Sans",
        "{}",
        font.family
    );
    // Position from the layout (100 pt, 200 pt, 760 × 100 pt), text centred there and
    // anchored in the middle by the master's body properties.
    let line = &s.texts[0];
    assert_eq!(line.text, "Kết quả kinh doanh");
    assert_eq!(line.shape, "5");
    let mid = line.rect.x + line.rect.w / 2.0;
    assert!((mid - 480.0).abs() < 2.0, "centred: {:?}", line.rect);
    let cy = line.rect.y + line.rect.h / 2.0;
    assert!(
        (cy - 250.0).abs() < 6.0,
        "anchored in the middle: {:?}",
        line.rect
    );
    // The shape is a hit region with its id.
    assert_eq!(
        s.list.hit(480.0, 250.0),
        Some(&Location::Slide {
            index: 0,
            shape: Some("5".into())
        })
    );
}

#[test]
fn without_a_layout_placeholder_the_master_position_and_body_bullets_apply() {
    let body = format!(
        "{}{}",
        para("Doanh thu tăng 12%"),
        "<a:p><a:pPr lvl=\"1\"/><a:r><a:t>Miền Bắc</a:t></a:r></a:p>"
    );
    let deck = DeckSpec::default()
        .with_slide(SlideSpec::new(placeholder(3, "body", 1, &body)))
        .layout();
    let s = &deck.slides[0];
    let rs = runs(&s.list);
    // Level 1 bullet "•" then its text at 28 pt; level 2 "–" at 24 pt.
    let texts: Vec<&str> = rs.iter().map(|r| r.text.as_str()).collect();
    assert!(texts[0].starts_with('•'), "{texts:?}");
    assert!(texts.iter().any(|t| t.starts_with('–')), "{texts:?}");
    assert!(rs
        .iter()
        .any(|r| r.text.contains("Doanh thu") && r.size == 28.0));
    assert!(rs
        .iter()
        .any(|r| r.text.contains("Miền Bắc") && r.size == 24.0));
    // Found text excludes the bullet, and sits in the master's body box (50 pt from the left,
    // 18 pt margin).
    assert_eq!(s.texts[0].text, "Doanh thu tăng 12%");
    assert_eq!(s.texts[0].start, 0);
    assert!(
        (s.texts[0].rect.x - (50.0 + 7.2 + 18.0)).abs() < 1.0,
        "{:?}",
        s.texts[0].rect
    );
    assert!(
        s.texts[0].rect.y > 140.0 && s.texts[0].rect.y < 160.0,
        "{:?}",
        s.texts[0].rect
    );
    assert_eq!(s.texts[1].paragraph, 1);
    // Carets map characters to x on the slide.
    let c = &s.texts[0].carets;
    assert_eq!(c.first().map(|c| c.0), Some(0));
    assert!(c.windows(2).all(|w| w[0].1 <= w[1].1));
}

#[test]
fn master_and_layout_shapes_draw_behind_the_slide_unless_hidden() {
    let logo = shape(
        9,
        (900.0, 500.0, 40.0, 20.0),
        r#"<a:prstGeom prst="rect"/><a:solidFill><a:srgbClr val="00B050"/></a:solidFill>"#,
        None,
    );
    let spec = DeckSpec {
        master_tree: format!("{}{logo}", super::fixture::MASTER_TREE),
        ..DeckSpec::default()
    };
    let mut hidden = SlideSpec::new("");
    hidden.attrs = r#"showMasterSp="0" show="0""#.into();
    let deck = spec
        .with_slide(SlideSpec::new(""))
        .with_slide(hidden)
        .layout();
    let green = |l: &crate::display::DisplayList| {
        l.items.iter().any(
            |i| matches!(i, Item::FillPath { color, .. } if *color == Rgba::rgb(0, 0xB0, 0x50)),
        )
    };
    assert!(green(&deck.slides[0].list));
    assert!(!deck.slides[0].hidden);
    assert!(
        !green(&deck.slides[1].list),
        "showMasterSp=0 hides the master's shapes"
    );
    assert!(deck.slides[1].hidden);
    // Master shapes are not hit regions of the slide.
    assert!(deck.slides[0].list.regions.is_empty());
}

#[test]
fn backgrounds_come_from_the_slide_then_layout_then_master() {
    let mut own = SlideSpec::new("");
    own.bg = r#"<p:bg><p:bgPr><a:solidFill><a:schemeClr val="accent2"/></a:solidFill><a:effectLst/></p:bgPr></p:bg>"#.into();
    let mut grad = SlideSpec::new("");
    grad.bg = r#"<p:bg><p:bgRef idx="1003"><a:schemeClr val="accent1"/></p:bgRef></p:bg>"#.into();
    let deck = DeckSpec::default()
        .with_slide(SlideSpec::new(""))
        .with_slide(own)
        .with_slide(grad)
        .layout();
    let fills = |i: usize| -> Vec<Rgba> {
        deck.slides[i]
            .list
            .items
            .iter()
            .filter_map(|it| match it {
                Item::FillPath { color, .. } | Item::FillRect { color, .. } => Some(*color),
                _ => None,
            })
            .collect()
    };
    // Master: bgRef 1001 with bg1 → white.
    assert!(fills(0).iter().all(|c| *c == Rgba::WHITE));
    assert!(fills(1).contains(&Rgba::rgb(0xED, 0x7D, 0x31)));
    // bgRef 1003: the theme's gradient from accent 1 to its shade, drawn as clipped bands.
    let g = fills(2);
    assert!(g.len() > 32, "{}", g.len());
    assert!(deck.slides[2]
        .list
        .items
        .iter()
        .any(|i| matches!(i, Item::PushClip(_))));
    assert_ne!(g[2], g[g.len() - 2]);
}

#[test]
fn notes_titles_and_slide_numbers() {
    let mut s = SlideSpec::new(format!(
        "{}{}",
        placeholder(2, "ctrTitle", 0, &para("Báo cáo quý III")),
        shape(
            4,
            (10.0, 10.0, 100.0, 30.0),
            "",
            Some((
                "",
                r#"<a:p><a:fld id="{1}" type="slidenum"><a:t>‹#›</a:t></a:fld></a:p>"#
            ))
        )
    ));
    s.notes = Some("Nhấn mạnh biên lợi nhuận".into());
    let deck = DeckSpec::default()
        .with_slide(SlideSpec::new(""))
        .with_slide(s)
        .layout();
    let s = &deck.slides[1];
    assert_eq!(s.index, 1);
    assert_eq!(s.title, "Báo cáo quý III");
    assert_eq!(s.notes, "Nhấn mạnh biên lợi nhuận");
    assert!(
        s.texts.iter().any(|t| t.text == "2"),
        "slidenum shows the slide number"
    );
    assert_eq!(deck.slides[0].notes, "");
    assert!(!deck.truncated);
}
