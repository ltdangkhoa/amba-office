//! Charts drawn natively on slides (TASK-807): the agent's charts, the preference over a stored
//! picture, and the stand-in kept for types that are not drawn.

use serde_json::json;

use super::super::{layout_pptx, SlideOptions};
use super::fixture::{png, DeckSpec, SlideSpec};
use super::stand_ins::{boxes, chart_frame, near, options, texts, with_chart};
use crate::color::Rgba;
use crate::display::{self, DisplayList, Item, Rect};
use crate::pptx::test_support::run;
use crate::text::FontLibrary;

/// The neutral template's accent 1.
const ACCENT1: Rgba = Rgba::rgb(0x25, 0x63, 0xEB);
const GREEN: Rgba = Rgba::rgb(0x10, 0xA0, 0x40);

fn fills(l: &DisplayList, c: Rgba) -> Vec<Rect> {
    l.items
        .iter()
        .filter_map(|i| match i {
            Item::FillRect { rect, color } if *color == c => Some(*rect),
            _ => None,
        })
        .collect()
}

#[test]
fn a_chart_the_agent_adds_is_drawn_natively_at_its_frame() {
    let template = crate::pptx::neutral::template_bytes().unwrap();
    let e = run(
        &template,
        json!([
            { "op": "add_slide", "layout": "Title Only", "title": "Doanh thu" },
            { "op": "add_chart", "slide": 1, "type": "column", "title": "Doanh thu theo quý", "categories": ["Q1", "Q2"], "series": [{ "name": "Doanh thu", "values": [2.1, 2.4] }] },
            { "op": "add_slide", "layout": "Title and Content", "title": "Cơ cấu" },
            { "op": "add_chart", "slide": 2, "type": "pie", "in_placeholder": "body", "categories": ["Bắc", "Nam"], "series": [{ "name": "Tỷ trọng", "values": [60, 40] }] }
        ]),
    );
    let fonts = FontLibrary::bundled();
    let deck = layout_pptx(&e.bytes, &fonts, &options("vi")).unwrap();
    assert!(
        !deck.fallbacks.contains_key("chart"),
        "{:?}",
        deck.fallbacks
    );
    let n = deck.slides.len();
    let (col, pie) = (&deck.slides[n - 2], &deck.slides[n - 1]);
    let frame = col.shapes.last().unwrap().rect;
    // No stand-in box; two bars in the theme's accent inside the frame.
    assert!(boxes(&col.list).is_empty());
    let bars = fills(&col.list, ACCENT1);
    assert_eq!(bars.len(), 2, "{bars:?}");
    for b in &bars {
        assert!(b.x >= frame.x && b.right() <= frame.right() && b.bottom() <= frame.bottom());
    }
    assert!(bars[1].h > bars[0].h);
    let t = texts(&col.list);
    for s in ["Doanh thu theo quý", "Q1", "Q2"] {
        assert!(t.contains(&s.to_string()), "{s} in {t:?}");
    }
    // Axis numbers in the UI locale (decimal comma in Vietnamese).
    assert!(t.iter().any(|s| s.contains(',')), "{t:?}");
    // Raster: the bars' pixels are the accent colour.
    let p = display::render_pixmap(&col.list, &fonts, 1.0).unwrap();
    for b in &bars {
        let c = p
            .pixel((b.x + b.w / 2.0) as u32, (b.y + b.h / 2.0) as u32)
            .unwrap()
            .demultiply();
        assert_eq!(Rgba::rgb(c.red(), c.green(), c.blue()), ACCENT1);
    }
    // The pie in the body placeholder: one slice per category and a legend.
    let slices = pie
        .list
        .items
        .iter()
        .filter(|i| matches!(i, Item::FillPath { .. }))
        .count();
    assert!(slices >= 2, "{slices}");
    let t = texts(&pie.list);
    assert!(
        t.contains(&"Bắc".to_string()) && t.contains(&"Nam".to_string()),
        "{t:?}"
    );
    // Viewer requests are unchanged: the slide still encodes to AMBD and back.
    assert_eq!(
        display::decode(&display::encode(&col.list)).unwrap(),
        col.list
    );
}

fn chart_part(plot_kind: &str) -> String {
    let ser = r#"<c:ser><c:idx val="0"/><c:order val="0"/><c:tx><c:v>A</c:v></c:tx><c:spPr><a:solidFill><a:srgbClr val="10A040"/></a:solidFill></c:spPr><c:cat><c:strLit><c:ptCount val="2"/><c:pt idx="0"><c:v>X</c:v></c:pt><c:pt idx="1"><c:v>Y</c:v></c:pt></c:strLit></c:cat><c:val><c:numLit><c:ptCount val="2"/><c:pt idx="0"><c:v>3</c:v></c:pt><c:pt idx="1"><c:v>5</c:v></c:pt></c:numLit></c:val></c:ser>"#;
    let axes = r#"<c:catAx><c:axId val="1"/><c:scaling/><c:axPos val="b"/><c:crossAx val="2"/></c:catAx><c:valAx><c:axId val="2"/><c:scaling/><c:axPos val="l"/><c:crossAx val="1"/></c:valAx>"#;
    format!(
        r#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><c:chart><c:title><c:tx><c:rich><a:p><a:r><a:t>Phân tán</a:t></a:r></a:p></c:rich></c:tx></c:title><c:plotArea><c:{plot_kind}><c:barDir val="col"/>{ser}<c:axId val="1"/><c:axId val="2"/></c:{plot_kind}>{axes}</c:plotArea></c:chart></c:chartSpace>"#
    )
}

#[test]
fn a_native_chart_wins_over_its_stored_picture() {
    let xfrm =
        r#"<p:xfrm><a:off x="1270000" y="1270000"/><a:ext cx="5080000" cy="2540000"/></p:xfrm>"#;
    let tree = format!(
        r#"<mc:AlternateContent><mc:Choice Requires="c14">{}</mc:Choice><mc:Fallback><p:pic><p:nvPicPr><p:cNvPr id="7" name="Pic"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed="rIdImg"/></p:blipFill><p:spPr><a:xfrm><a:off x="1270000" y="1270000"/><a:ext cx="5080000" cy="2540000"/></a:xfrm></p:spPr></p:pic></mc:Fallback></mc:AlternateContent>"#,
        chart_frame(7, "", xfrm)
    );
    let deck_for = |kind: &str| {
        let mut s = SlideSpec::new(tree.clone());
        s.rels
            .push(("rIdC".into(), "chart".into(), "../charts/chart1.xml".into()));
        s.rels.push((
            "rIdImg".into(),
            "image".into(),
            "../media/image1.png".into(),
        ));
        let bytes = DeckSpec {
            parts: vec![
                (
                    "ppt/charts/chart1.xml".into(),
                    chart_part(kind).into_bytes(),
                ),
                ("ppt/media/image1.png".into(), png()),
            ],
            ..DeckSpec::default()
        }
        .with_slide(s)
        .bytes();
        layout_pptx(&bytes, &FontLibrary::bundled(), &SlideOptions::default()).unwrap()
    };
    let deck = deck_for("barChart");
    let l = &deck.slides[0].list;
    assert!(!l.items.iter().any(|i| matches!(i, Item::Image { .. })));
    assert_eq!(fills(l, GREEN).len(), 2);
    assert!(texts(l).contains(&"Phân tán".to_string()));
    // A type that is not drawn keeps the stored picture.
    let deck = deck_for("ofPieChart");
    let l = &deck.slides[0].list;
    assert!(l.items.iter().any(|i| matches!(i, Item::Image { .. })));
    assert!(fills(l, GREEN).is_empty());
    // Stock charts are drawn natively too (P-C5).
    let deck = deck_for("stockChart");
    let l = &deck.slides[0].list;
    assert!(!l.items.iter().any(|i| matches!(i, Item::Image { .. })));
    assert!(texts(l).contains(&"Phân tán".to_string()));
    assert!(deck.fallbacks.is_empty(), "{:?}", deck.fallbacks);
}

#[test]
fn an_unsupported_chart_without_a_picture_keeps_the_titled_stand_in() {
    let xfrm =
        r#"<p:xfrm><a:off x="1270000" y="1270000"/><a:ext cx="2540000" cy="2540000"/></p:xfrm>"#;
    let deck = with_chart(
        chart_frame(4, "", xfrm),
        "",
        &chart_part("ofPieChart"),
        "en",
    );
    let l = &deck.slides[0].list;
    assert!(boxes(l)
        .iter()
        .any(|b| near(*b, Rect::new(100.0, 100.0, 200.0, 200.0))));
    assert!(
        texts(l).contains(&"Chart: Phân tán".to_string()),
        "{:?}",
        texts(l)
    );
    assert_eq!(deck.fallbacks.get("chart"), Some(&1));
}

/// A python-pptx style scatter chart part: markers only, two value axes (TASK-825).
fn scatter_part() -> String {
    let num = |tag: &str, v: &[f64]| {
        let pts: String = v
            .iter()
            .enumerate()
            .map(|(k, x)| format!(r#"<c:pt idx="{k}"><c:v>{x}</c:v></c:pt>"#))
            .collect();
        format!(
            r#"<c:{tag}><c:numRef><c:f>Sheet1!$A$2:$A$4</c:f><c:numCache><c:formatCode>General</c:formatCode><c:ptCount val="{}"/>{pts}</c:numCache></c:numRef></c:{tag}>"#,
            v.len()
        )
    };
    let ser = format!(
        r#"<c:ser><c:idx val="0"/><c:order val="0"/><c:tx><c:v>A</c:v></c:tx><c:spPr><a:ln w="28575"><a:noFill/></a:ln></c:spPr><c:marker><c:symbol val="circle"/><c:size val="8"/><c:spPr><a:solidFill><a:srgbClr val="10A040"/></a:solidFill></c:spPr></c:marker>{}{}<c:smooth val="0"/></c:ser>"#,
        num("xVal", &[1.0, 2.0, 3.0]),
        num("yVal", &[3.0, 5.0, 4.0])
    );
    let axes = r#"<c:valAx><c:axId val="-1"/><c:scaling/><c:axPos val="b"/><c:crossAx val="-2"/></c:valAx><c:valAx><c:axId val="-2"/><c:scaling/><c:axPos val="l"/><c:majorGridlines/><c:crossAx val="-1"/></c:valAx>"#;
    format!(
        r#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><c:chart><c:title><c:tx><c:rich><a:p><a:r><a:t>Phân tán</a:t></a:r></a:p></c:rich></c:tx></c:title><c:plotArea><c:scatterChart><c:scatterStyle val="lineMarker"/><c:varyColors val="0"/>{ser}<c:axId val="-1"/><c:axId val="-2"/></c:scatterChart>{axes}</c:plotArea></c:chart></c:chartSpace>"#
    )
}

/// The bounding box of a path's end points.
fn path_box(p: &crate::display::Path) -> Rect {
    use crate::display::PathCmd;
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for c in &p.cmds {
        if let PathCmd::MoveTo(x, y) | PathCmd::LineTo(x, y) | PathCmd::CubicTo(.., x, y) = *c {
            x0 = x0.min(x);
            y0 = y0.min(y);
            x1 = x1.max(x);
            y1 = y1.max(y);
        }
    }
    Rect::new(x0, y0, x1 - x0, y1 - y0)
}

#[test]
fn a_scatter_chart_on_a_slide_is_drawn_natively() {
    let xfrm =
        r#"<p:xfrm><a:off x="1270000" y="1270000"/><a:ext cx="5080000" cy="2540000"/></p:xfrm>"#;
    let deck = with_chart(chart_frame(4, "", xfrm), "", &scatter_part(), "vi");
    let l = &deck.slides[0].list;
    assert!(boxes(l).is_empty());
    assert!(
        !deck.fallbacks.contains_key("chart"),
        "{:?}",
        deck.fallbacks
    );
    // Three green circle markers of 8 pt inside the frame, x growing to the right and the
    // middle point (5) highest.
    let marks: Vec<Rect> = l
        .items
        .iter()
        .filter_map(|i| match i {
            Item::FillPath { path, color, .. } if *color == GREEN => Some(path_box(path)),
            _ => None,
        })
        .collect();
    assert_eq!(marks.len(), 3, "{marks:?}");
    let frame = Rect::new(100.0, 100.0, 400.0, 200.0);
    for m in &marks {
        assert!((m.w - 8.0).abs() < 0.01, "{m:?}");
        assert!(m.x > frame.x && m.right() < frame.right() && m.bottom() < frame.bottom());
    }
    assert!(marks[0].x < marks[1].x && marks[1].x < marks[2].x);
    assert!(marks[1].y < marks[2].y && marks[2].y < marks[0].y);
    assert!(texts(l).contains(&"Phân tán".to_string()));
}
