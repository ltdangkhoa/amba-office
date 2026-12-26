//! Shapes, groups, pictures, charts and the PNG raster smoke test.

use super::fixture::{path_fills, png, shape, DeckSpec, SlideSpec};
use crate::color::Rgba;
use crate::display::{render_pixmap, Item, PathCmd, Rect};
use crate::location::Location;
use crate::text::FontLibrary;

fn red_fill() -> &'static str {
    r#"<a:solidFill><a:srgbClr val="FF0000"/></a:solidFill>"#
}

#[test]
fn presets_draw_their_outline_and_unknown_ones_fall_back_to_the_box() {
    let tree = [
        ("rect", 1),
        ("roundRect", 2),
        ("ellipse", 3),
        ("triangle", 4),
        ("rightArrow", 5),
        ("chevron", 6),
        ("actionButtonHome", 7),
    ]
    .iter()
    .map(|(p, id)| {
        shape(
            *id,
            (10.0 + 100.0 * *id as f32, 10.0, 80.0, 40.0),
            &format!(
                r#"<a:prstGeom prst="{p}"><a:avLst/></a:prstGeom>{}"#,
                red_fill()
            ),
            None,
        )
    })
    .collect::<String>();
    let deck = DeckSpec::default()
        .with_slide(SlideSpec::new(tree))
        .layout();
    let l = &deck.slides[0].list;
    let paths: Vec<&Vec<PathCmd>> = l
        .items
        .iter()
        .filter_map(|i| match i {
            Item::FillPath { path, color, .. } if *color == Rgba::rgb(255, 0, 0) => {
                Some(&path.cmds)
            }
            _ => None,
        })
        .collect();
    assert_eq!(paths.len(), 7);
    // A triangle has three corners, a right arrow seven, a chevron six; curves for the rest.
    let lines = |p: &Vec<PathCmd>| {
        p.iter()
            .filter(|c| matches!(c, PathCmd::LineTo(..)))
            .count()
    };
    assert_eq!(lines(paths[3]), 2);
    assert_eq!(lines(paths[4]), 6);
    assert_eq!(lines(paths[5]), 5);
    assert!(paths[1].iter().any(|c| matches!(c, PathCmd::CubicTo(..))));
    assert!(
        paths[2]
            .iter()
            .filter(|c| matches!(c, PathCmd::CubicTo(..)))
            .count()
            == 4
    );
    assert_eq!(deck.fallbacks.get("actionButtonHome"), Some(&1));
    // Every shape is a hit region with its id.
    assert_eq!(
        l.hit(10.0 + 100.0 * 3.0 + 40.0, 30.0),
        Some(&Location::Slide {
            index: 0,
            shape: Some("3".into())
        })
    );
    // It is listed with its id, name and box, in drawing order; the master's
    // and the layout's shapes are not.
    let shapes = &deck.slides[0].shapes;
    assert_eq!(shapes.len(), 7);
    assert_eq!(shapes[2].id, "3");
    assert_eq!(shapes[2].name, "Shape 3");
    assert_eq!(shapes[2].rect, Rect::new(310.0, 10.0, 80.0, 40.0));
}

#[test]
fn outlines_style_references_dashes_and_arrowheads() {
    let line = r#"<p:cxnSp><p:nvCxnSpPr><p:cNvPr id="8" name="Arrow"/><p:cNvCxnSpPr/><p:nvPr/></p:nvCxnSpPr><p:spPr><a:xfrm><a:off x="1270000" y="1270000"/><a:ext cx="2540000" cy="0"/></a:xfrm><a:prstGeom prst="straightConnector1"><a:avLst/></a:prstGeom><a:ln w="25400"><a:solidFill><a:srgbClr val="0070C0"/></a:solidFill><a:prstDash val="dash"/><a:tailEnd type="triangle"/></a:ln></p:spPr></p:cxnSp>"#;
    let styled = r#"<p:sp><p:nvSpPr><p:cNvPr id="9" name="Styled"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="0" y="2540000"/><a:ext cx="1270000" cy="1270000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr><p:style><a:lnRef idx="2"><a:schemeClr val="accent1"><a:shade val="50000"/></a:schemeClr></a:lnRef><a:fillRef idx="1"><a:schemeClr val="accent2"/></a:fillRef><a:effectRef idx="0"><a:schemeClr val="accent1"/></a:effectRef><a:fontRef idx="minor"><a:schemeClr val="lt1"/></a:fontRef></p:style><p:txBody><a:bodyPr/><a:p><a:r><a:t>Ô</a:t></a:r></a:p></p:txBody></p:sp>"#;
    let deck = DeckSpec::default()
        .with_slide(SlideSpec::new(format!("{line}{styled}")))
        .layout();
    let l = &deck.slides[0].list;
    let strokes: Vec<_> = l
        .items
        .iter()
        .filter_map(|i| match i {
            Item::StrokePath { stroke, color, .. } => Some((stroke.clone(), *color)),
            _ => None,
        })
        .collect();
    let (dash, c) = &strokes[0];
    assert_eq!(*c, Rgba::rgb(0, 0x70, 0xC0));
    assert_eq!(dash.width, 2.0);
    assert_eq!(
        dash.dash,
        vec![8.0, 6.0],
        "dash pattern scales with the width"
    );
    // The tail arrowhead is a filled triangle in the line colour.
    assert!(path_fills(l).contains(&Rgba::rgb(0, 0x70, 0xC0)));
    // fillRef 1 / lnRef 2 through the theme with phClr; fontRef colours the text.
    assert!(path_fills(l).contains(&Rgba::rgb(0xED, 0x7D, 0x31)));
    assert!(strokes
        .iter()
        .any(|(s, _)| s.width == 2.0 && s.dash.is_empty()));
    let text = super::fixture::runs(l)
        .into_iter()
        .find(|r| r.text == "Ô")
        .unwrap();
    assert_eq!(text.color, Rgba::WHITE);
}

#[test]
fn groups_map_child_coordinates_and_rotate_about_their_centre() {
    // Group box 100,100 400×200 pt; children in a space twice as large (chExt 800×400 pt).
    let child = shape(
        11,
        (0.0, 0.0, 400.0, 200.0),
        &format!(r#"<a:prstGeom prst="rect"/>{}"#, red_fill()),
        None,
    );
    let group = format!(
        r#"<p:grpSp><p:nvGrpSpPr><p:cNvPr id="10" name="Group"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm rot="5400000"><a:off x="1270000" y="1270000"/><a:ext cx="5080000" cy="2540000"/><a:chOff x="0" y="0"/><a:chExt cx="10160000" cy="5080000"/></a:xfrm></p:grpSpPr>{child}</p:grpSp>"#
    );
    let deck = DeckSpec::default()
        .with_slide(SlideSpec::new(group))
        .layout();
    let l = &deck.slides[0].list;
    // The child (half the child space) maps to the group's top-left quarter: 100,100 200×100.
    let rect = l
        .items
        .iter()
        .find_map(|i| match i {
            Item::FillPath { path, color, .. } if *color == Rgba::rgb(255, 0, 0) => {
                Some(path.cmds.clone())
            }
            _ => None,
        })
        .unwrap();
    assert_eq!(rect[0], PathCmd::MoveTo(100.0, 100.0));
    assert_eq!(rect[2], PathCmd::LineTo(300.0, 200.0));
    // The group turns 90° about its centre (300, 200).
    let t = l
        .items
        .iter()
        .find_map(|i| match i {
            Item::PushTransform(t) if t.b.abs() > 0.5 => Some(*t),
            _ => None,
        })
        .expect("a rotation");
    let (x, y) = t.apply(100.0, 100.0);
    assert!((x - 400.0).abs() < 0.01 && y.abs() < 0.01, "({x}, {y})");
    // The hit region is the turned box: 200,0 200×400 around the centre.
    let r = &l.regions[0];
    assert!(
        (r.rect.x - 200.0).abs() < 0.01
            && (r.rect.w - 200.0).abs() < 0.01
            && (r.rect.h - 400.0).abs() < 0.01,
        "{:?}",
        r.rect
    );
    assert_eq!(
        r.location,
        Location::Slide {
            index: 0,
            shape: Some("10".into())
        }
    );
}

#[test]
fn pictures_are_cropped_and_clipped_to_their_shape() {
    let pic = r#"<p:pic><p:nvPicPr><p:cNvPr id="4" name="Photo"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed="rIdImg"/><a:srcRect l="25000" r="25000"/><a:stretch><a:fillRect/></a:stretch></p:blipFill><p:spPr><a:xfrm><a:off x="1270000" y="1270000"/><a:ext cx="2540000" cy="2540000"/></a:xfrm><a:prstGeom prst="ellipse"><a:avLst/></a:prstGeom></p:spPr></p:pic>"#;
    let mut s = SlideSpec::new(pic);
    s.rels.push((
        "rIdImg".into(),
        "image".into(),
        "../media/image1.png".into(),
    ));
    let deck = DeckSpec {
        parts: vec![("ppt/media/image1.png".into(), png())],
        ..DeckSpec::default()
    }
    .with_slide(s)
    .layout();
    let l = &deck.slides[0].list;
    assert_eq!(l.images.len(), 1);
    assert_eq!(l.images[0].mime, "image/png");
    let (dest, crop) = l
        .items
        .iter()
        .find_map(|i| match i {
            Item::Image { dest, crop, .. } => Some((*dest, *crop)),
            _ => None,
        })
        .unwrap();
    assert_eq!(dest, Rect::new(100.0, 100.0, 200.0, 200.0));
    assert_eq!(crop, Some(Rect::new(0.25, 0.0, 0.5, 1.0)));
    assert!(l
        .items
        .iter()
        .any(|i| matches!(i, Item::PushClip(crate::display::Clip::Path(..)))));
}

#[test]
fn charts_show_their_stored_picture_or_a_labelled_box() {
    let chart = r#"<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="6" name="Chart 1"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr><p:xfrm><a:off x="1270000" y="1270000"/><a:ext cx="5080000" cy="3810000"/></p:xfrm><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:chart r:id="rIdC"/></a:graphicData></a:graphic></p:graphicFrame>"#;
    let fallback = r#"<mc:AlternateContent><mc:Choice Requires="cx1"><p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="7" name="Waterfall"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr><p:xfrm><a:off x="0" y="0"/><a:ext cx="1270000" cy="1270000"/></p:xfrm><a:graphic><a:graphicData uri="http://schemas.microsoft.com/office/drawing/2014/chartex"/></a:graphic></p:graphicFrame></mc:Choice><mc:Fallback><p:pic><p:nvPicPr><p:cNvPr id="7" name="Waterfall"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed="rIdImg"/></p:blipFill><p:spPr><a:xfrm><a:off x="7620000" y="1270000"/><a:ext cx="2540000" cy="2540000"/></a:xfrm><a:prstGeom prst="rect"/></p:spPr></p:pic></mc:Fallback></mc:AlternateContent>"#;
    let chart_xml = r#"<?xml version="1.0" encoding="UTF-8"?><c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><c:chart><c:title><c:tx><c:rich><a:p><a:r><a:t>Doanh thu theo quý</a:t></a:r></a:p></c:rich></c:tx></c:title></c:chart></c:chartSpace>"#;
    let mut s = SlideSpec::new(format!("{chart}{fallback}"));
    s.rels
        .push(("rIdC".into(), "chart".into(), "../charts/chart1.xml".into()));
    s.rels.push((
        "rIdImg".into(),
        "image".into(),
        "../media/image1.png".into(),
    ));
    let deck = DeckSpec {
        parts: vec![
            ("ppt/media/image1.png".into(), png()),
            (
                "ppt/charts/chart1.xml".into(),
                chart_xml.as_bytes().to_vec(),
            ),
        ],
        ..DeckSpec::default()
    }
    .with_slide(s)
    .layout();
    let l = &deck.slides[0].list;
    assert_eq!(deck.fallbacks.get("chart"), Some(&1));
    let label = super::fixture::runs(l)
        .into_iter()
        .map(|r| r.text.clone())
        .collect::<String>();
    assert!(label.contains("Doanh thu theo quý"), "{label}");
    assert!(
        l.items
            .iter()
            .any(|i| matches!(i, Item::Image { dest, .. } if dest.x == 600.0)),
        "the fallback picture is drawn"
    );
}

/// The owner's move, resize and rotate (`set_shape_xfrm`) read back by the layout the viewer
/// uses: the unrotated frame and the rotation of the shape.
#[test]
fn a_transformed_shape_reads_back_as_frame_and_rotation() {
    use crate::pptx::apply::Inputs;
    use crate::pptx::ops::parse_ops;

    let tree = shape(
        7,
        (10.0, 20.0, 80.0, 40.0),
        r#"<a:prstGeom prst="rect"/>"#,
        None,
    );
    let bytes = DeckSpec::default().with_slide(SlideSpec::new(tree)).bytes();
    let ops = parse_ops(
        &serde_json::json!([{ "op": "set_shape_xfrm", "slide": 1, "shape_id": 7,
        "x": 254000, "y": 508000, "cx": 1270000, "cy": 635000, "rot": 5400000 }]),
    )
    .unwrap();
    let edited =
        crate::edit_pptx::edit_pptx_bytes(&bytes, &ops, &Inputs::default(), false).unwrap();
    let deck =
        super::super::layout_pptx(&edited.bytes, &FontLibrary::bundled(), &Default::default())
            .unwrap();
    let s = &deck.slides[0].shapes[0];
    assert_eq!(s.id, "7");
    assert_eq!(s.frame, Some(Rect::new(20.0, 40.0, 100.0, 50.0)));
    assert_eq!(s.rot, 90.0);
    // The hit box is the rotated one: 50 wide, 100 tall around the same centre.
    let r = s.rect;
    assert!(
        (r.x - 45.0).abs() < 0.01
            && (r.y - 15.0).abs() < 0.01
            && (r.w - 50.0).abs() < 0.01
            && (r.h - 100.0).abs() < 0.01,
        "{r:?}"
    );
}

/// Raster smoke test: the slide's display list draws to pixels where its shapes are.
#[test]
fn slides_rasterise_to_png() {
    let tree = format!(
        "{}{}",
        shape(2, (0.0, 0.0, 480.0, 270.0), &format!(r#"<a:prstGeom prst="rect"/>{}"#, red_fill()), None),
        shape(3, (480.0, 270.0, 480.0, 270.0), r#"<a:prstGeom prst="ellipse"/><a:solidFill><a:schemeClr val="accent1"/></a:solidFill>"#, Some(("anchor=\"ctr\"", "<a:p><a:pPr algn=\"ctr\"/><a:r><a:rPr sz=\"4000\"/><a:t>Xin chào</a:t></a:r></a:p>")))
    );
    let deck = DeckSpec::default()
        .with_slide(SlideSpec::new(tree))
        .layout();
    let fonts = FontLibrary::bundled();
    let list = &deck.slides[0].list;
    let png = crate::display::render_png(list, &fonts, 0.5).unwrap();
    assert!(png.starts_with(b"\x89PNG"));
    let pm = render_pixmap(list, &fonts, 0.5).unwrap();
    assert_eq!((pm.width(), pm.height()), (480, 270));
    let px = |x: u32, y: u32| pm.pixel(x, y).unwrap().demultiply();
    let p = px(100, 60);
    assert_eq!(
        (p.red(), p.green(), p.blue()),
        (255, 0, 0),
        "the red rectangle"
    );
    let p = px(470, 260);
    assert_eq!(
        (p.red(), p.green(), p.blue()),
        (255, 255, 255),
        "the white background"
    );
    let p = px(250 + 120, 135 + 30);
    assert_eq!(
        (p.red(), p.green(), p.blue()),
        (0x1F, 0x4E, 0x79),
        "the ellipse in accent 1"
    );
}

#[test]
fn the_slides_of_a_deck_share_the_bytes_of_a_picture() {
    let pic = r#"<p:pic><p:nvPicPr><p:cNvPr id="4" name="Photo"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed="rIdImg"/><a:stretch><a:fillRect/></a:stretch></p:blipFill><p:spPr><a:xfrm><a:off x="1270000" y="1270000"/><a:ext cx="2540000" cy="2540000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr></p:pic>"#;
    let slide = || {
        let mut s = SlideSpec::new(pic);
        let rel = ["rIdImg", "image", "../media/image1.png"].map(String::from);
        let [id, kind, target] = rel;
        s.rels.push((id, kind, target));
        s
    };
    let deck = DeckSpec {
        parts: vec![("ppt/media/image1.png".into(), png())],
        ..DeckSpec::default()
    }
    .with_slide(slide())
    .with_slide(slide())
    .layout();
    let on = |i: usize| &deck.slides[i].list.images[0].data;
    assert!(on(0).shares(on(1)));
}
