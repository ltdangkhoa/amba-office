//! Shapes drawn on a page: DrawingML preset geometry (ellipse, rounded rectangle, line) and
//! VML objects (`w:pict`): rectangles, ovals, lines, pictures, text boxes and groups.

use super::fixture::{anchor, p, position, r, tiny_png, Fx};
use super::{layout, runs};
use crate::color::Rgba;
use crate::display::{Item, PathCmd, Rect};
use crate::docx_layout::PagedDocument;

const LEFT: f32 = 85.05;
const TOP: f32 = 56.7;
const V: &str = r#"xmlns:v="urn:schemas-microsoft-com:vml" xmlns:o="urn:schemas-microsoft-com:office:office" xmlns:w10="urn:schemas-microsoft-com:office:word""#;

fn doc(body: String, images: Vec<Vec<u8>>) -> PagedDocument {
    layout(
        &Fx {
            body,
            images,
            ..Fx::default()
        }
        .build(),
    )
}

/// A run holding a VML object.
fn pict(inner: &str) -> String {
    format!(r#"<w:r><w:pict {V}>{inner}</w:pict></w:r>"#)
}

/// Bounds of the filled paths of page 0 with colour `c`.
fn filled_paths(d: &PagedDocument, c: Rgba) -> Vec<Rect> {
    d.pages[0]
        .list
        .items
        .iter()
        .filter_map(|i| match i {
            Item::FillPath { path, color, .. } if *color == c => Some(bounds(&path.cmds)),
            _ => None,
        })
        .collect()
}

fn bounds(cmds: &[PathCmd]) -> Rect {
    let pts: Vec<(f32, f32)> = cmds
        .iter()
        .filter_map(|c| match *c {
            PathCmd::MoveTo(x, y) | PathCmd::LineTo(x, y) | PathCmd::CubicTo(.., x, y) => {
                Some((x, y))
            }
            _ => None,
        })
        .collect();
    let (x0, y0) = pts
        .iter()
        .fold((f32::MAX, f32::MAX), |a, p| (a.0.min(p.0), a.1.min(p.1)));
    let (x1, y1) = pts
        .iter()
        .fold((f32::MIN, f32::MIN), |a, p| (a.0.max(p.0), a.1.max(p.1)));
    Rect::new(x0, y0, x1 - x0, y1 - y0)
}

fn near(a: Rect, b: Rect) -> bool {
    [(a.x, b.x), (a.y, b.y), (a.w, b.w), (a.h, b.h)]
        .iter()
        .all(|(p, q)| (p - q).abs() < 0.05)
}

#[test]
fn a_drawingml_ellipse_is_filled_as_an_ellipse_and_a_line_is_stroked() {
    let shape = |prst: &str, fill: &str| {
        format!(
            r#"<wps:wsp xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape"><wps:spPr><a:xfrm flipV="1"/><a:prstGeom prst="{prst}"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val="{fill}"/></a:solidFill><a:ln w="12700"><a:solidFill><a:srgbClr val="000000"/></a:solidFill></a:ln></wps:spPr><wps:bodyPr/></wps:wsp>"#
        )
    };
    let oval = anchor(
        &format!("{}<wp:wrapNone/>", position("page", 100.0, "page", 100.0)),
        200.0,
        100.0,
        &shape("ellipse", "FF0000"),
    );
    let line = anchor(
        &format!("{}<wp:wrapNone/>", position("page", 100.0, "page", 300.0)),
        200.0,
        50.0,
        &shape("line", "00FF00"),
    );
    let d = doc(format!("<w:p>{oval}{line}</w:p>"), Vec::new());
    let red = filled_paths(&d, Rgba::rgb(255, 0, 0));
    assert_eq!(red.len(), 1);
    assert!(
        near(red[0], Rect::new(100.0, 100.0, 200.0, 100.0)),
        "{:?}",
        red[0]
    );
    // A line is not filled; flipped vertically it rises from bottom left to top right.
    assert!(filled_paths(&d, Rgba::rgb(0, 255, 0)).is_empty());
    let rising = d.pages[0].list.items.iter().any(|i| match i {
        Item::StrokePath { path, .. } => {
            path.cmds == [PathCmd::MoveTo(100.0, 350.0), PathCmd::LineTo(300.0, 300.0)]
        }
        _ => false,
    });
    assert!(rising);
}

#[test]
fn vml_rect_and_oval_are_drawn_with_their_fill_outline_and_position() {
    let rect = pict(
        r##"<v:rect style="position:absolute;margin-left:72pt;margin-top:36pt;width:144pt;height:72pt;mso-position-horizontal-relative:page;mso-position-vertical-relative:page" fillcolor="#99CCFF" strokecolor="#000000" strokeweight="2pt"/>"##,
    );
    let oval = pict(
        r##"<v:oval style="position:absolute;margin-left:10pt;margin-top:20pt;width:100pt;height:50pt;z-index:-1" fillcolor="red" stroked="f"/>"##,
    );
    let body = format!("<w:p>{rect}{oval}{}</w:p>", r("", "Anchor"));
    let d = doc(body, Vec::new());
    let items = &d.pages[0].list.items;
    let rect_box = Rect::new(72.0, 36.0, 144.0, 72.0);
    assert!(items.iter().any(|i| matches!(i,
        Item::FillRect { rect, color } if near(*rect, rect_box) && *color == Rgba::rgb(0x99, 0xCC, 0xFF))));
    assert!(items.iter().any(|i| matches!(i,
        Item::StrokeRect { rect, stroke, .. } if near(*rect, rect_box) && (stroke.width - 2.0).abs() < 0.01)));
    // The oval: relative to the column and its paragraph, behind the text, no outline.
    let red = filled_paths(&d, Rgba::rgb(255, 0, 0));
    assert_eq!(red.len(), 1);
    assert!(
        near(red[0], Rect::new(LEFT + 10.0, TOP + 20.0, 100.0, 50.0)),
        "{:?}",
        red[0]
    );
    let oval_at = items
        .iter()
        .position(|i| matches!(i, Item::FillPath { .. }))
        .unwrap();
    let text_at = items
        .iter()
        .position(|i| matches!(i, Item::Glyphs(_)))
        .unwrap();
    assert!(oval_at < text_at, "behind the text");
    assert_eq!(
        items
            .iter()
            .filter(|i| matches!(i, Item::StrokePath { .. }))
            .count(),
        0
    );
}

#[test]
fn vml_pictures_text_boxes_and_groups_are_drawn() {
    let picture = pict(
        r##"<v:shapetype id="_x0000_t75" o:spt="75" filled="f" stroked="f"/><v:shape type="#_x0000_t75" style="position:absolute;margin-left:300pt;margin-top:100pt;width:50pt;height:40pt;mso-position-horizontal-relative:page;mso-position-vertical-relative:page"><v:imagedata r:id="rIdI1"/></v:shape>"##,
    );
    let inline =
        pict(r#"<v:shape style="width:30pt;height:20pt"><v:imagedata r:id="rIdI1"/></v:shape>"#);
    let tbox = pict(&format!(
        r##"<v:shape type="#_x0000_t202" style="position:absolute;margin-left:200pt;margin-top:0;width:150pt;height:60pt" fillcolor="#00B050"><w10:wrap type="square"/><v:textbox><w:txbxContent>{}</w:txbxContent></v:textbox></v:shape>"##,
        p(None, "", "VML BOX")
    ));
    let group = pict(
        r##"<v:group style="position:absolute;margin-left:100pt;margin-top:400pt;width:200pt;height:100pt;mso-position-horizontal-relative:page;mso-position-vertical-relative:page" coordorigin="1000,1000" coordsize="2000,1000"><v:rect style="position:absolute;left:1000;top:1500;width:1000;height:500" fillcolor="#0000FF"/><v:line from="2000,1000" to="3000,2000" strokecolor="black"/></v:group>"##,
    );
    let body = format!(
        "<w:p>{picture}{inline}{tbox}{group}{}</w:p>",
        r("", "Anchor")
    );
    let d = doc(body, vec![tiny_png()]);
    let items = &d.pages[0].list.items;
    let dests: Vec<Rect> = items
        .iter()
        .filter_map(|i| match i {
            Item::Image { dest, .. } => Some(*dest),
            _ => None,
        })
        .collect();
    assert_eq!(dests.len(), 2, "{dests:?}");
    assert!(dests
        .iter()
        .any(|r| near(*r, Rect::new(300.0, 100.0, 50.0, 40.0))));
    assert!(dests
        .iter()
        .any(|r| (r.w - 30.0).abs() < 0.05 && (r.h - 20.0).abs() < 0.05));
    // A picture frame has no outline.
    assert!(!items.iter().any(|i| matches!(i,
        Item::StrokeRect { rect, .. } if near(*rect, Rect::new(300.0, 100.0, 50.0, 40.0)))));
    // The text box: filled, outlined, its text inside.
    let bx = Rect::new(LEFT + 200.0, TOP, 150.0, 60.0);
    assert!(items.iter().any(|i| matches!(i,
        Item::FillRect { rect, color } if near(*rect, bx) && *color == Rgba::rgb(0, 0xB0, 0x50))));
    let text = runs(&d.pages[0].list)
        .into_iter()
        .find(|g| g.text.contains("VML"))
        .expect("text box text");
    assert!((text.x - (bx.x + 7.2)).abs() < 0.05, "{}", text.x);
    // The group: a blue rectangle in its lower left quarter and a line across the right half.
    assert!(items.iter().any(|i| matches!(i,
        Item::FillRect { rect, color } if near(*rect, Rect::new(100.0, 450.0, 100.0, 50.0)) && *color == Rgba::rgb(0, 0, 255))));
    assert!(items.iter().any(|i| match i {
        Item::StrokePath { path, .. } => {
            path.cmds == [PathCmd::MoveTo(200.0, 400.0), PathCmd::LineTo(300.0, 500.0)]
        }
        _ => false,
    }));
}

#[test]
fn an_inline_vml_group_shows_its_text_boxes_and_pushes_the_text_down() {
    // A drawing canvas in a SHAPE field: an inline group of two text boxes.
    let tb = |left: u32, top: u32, text: &str| {
        format!(
            r##"<v:shape type="#_x0000_t202" style="position:absolute;left:{left};top:{top};width:1000;height:300"><v:textbox><w:txbxContent>{}</w:txbxContent></v:textbox></v:shape>"##,
            p(None, "", text)
        )
    };
    let group = pict(&format!(
        r#"<v:group style="width:400pt;height:200pt;mso-position-horizontal-relative:char;mso-position-vertical-relative:line" coordorigin="0,0" coordsize="4000,2000">{}{}</v:group>"#,
        tb(0, 0, "Box one"),
        tb(2000, 1000, "Box two")
    ));
    let body = format!("<w:p>{group}</w:p>{}", p(None, "", "After"));
    let d = doc(body, vec![]);
    let glyphs = runs(&d.pages[0].list);
    let at = |t: &str| {
        glyphs
            .iter()
            .find(|g| g.text.starts_with(t))
            .unwrap_or_else(|| panic!("{t}: {glyphs:?}"))
    };
    let (one, two, after) = (at("Box one"), at("Box two"), at("After"));
    assert!((one.x - (LEFT + 7.2)).abs() < 0.05, "{}", one.x);
    assert!(one.y > TOP && one.y < TOP + 30.0, "{}", one.y);
    assert!(
        two.y > TOP + 100.0 && two.x > LEFT + 200.0,
        "{} {}",
        two.x,
        two.y
    );
    assert!(
        after.y > TOP + 200.0,
        "the text goes under the group: {}",
        after.y
    );
}

/// The stroked paths of page 0 of a document whose section ends with `borders`.
fn stroked(borders: &str) -> Vec<(Vec<PathCmd>, f32)> {
    let d = layout(
        &Fx {
            body: p(None, "", "Text"),
            sect: format!("{}{borders}", super::fixture::A4),
            ..Fx::default()
        }
        .build(),
    );
    d.pages[0]
        .list
        .items
        .iter()
        .filter_map(|i| match i {
            Item::StrokePath { path, stroke, .. } => Some((path.cmds.clone(), stroke.width)),
            _ => None,
        })
        .collect()
}

#[test]
fn page_borders_are_drawn_from_the_page_edge_or_around_the_text() {
    let side = r#"w:val="single" w:sz="48" w:space="24" w:color="auto""#;
    let page = stroked(&format!(
        r#"<w:pgBorders w:offsetFrom="page"><w:top {side}/><w:left {side}/><w:bottom {side}/><w:right {side}/></w:pgBorders>"#
    ));
    assert_eq!(page.len(), 4);
    // 24 pt from the edge plus half of the 6 pt line.
    let (w, h) = (11906.0 / 20.0, 16838.0 / 20.0);
    let at = |c: &[PathCmd], x0: f32, y0: f32, x1: f32, y1: f32| match c {
        [PathCmd::MoveTo(a, b), PathCmd::LineTo(c, d)] => [(a, x0), (b, y0), (c, x1), (d, y1)]
            .iter()
            .all(|(p, q)| (**p - q).abs() < 0.01),
        _ => false,
    };
    assert!(page
        .iter()
        .any(|(c, width)| (width - 6.0).abs() < 0.01 && at(c, 27.0, 27.0, w - 27.0, 27.0)));
    assert!(page
        .iter()
        .any(|(c, _)| at(c, 27.0, h - 27.0, w - 27.0, h - 27.0)));
    // From the text: outside the margins.
    let text = stroked(&format!(r#"<w:pgBorders><w:top {side}/></w:pgBorders>"#));
    assert_eq!(text.len(), 1);
    assert!(
        at(&text[0].0, LEFT, TOP - 27.0, w - 42.5, TOP - 27.0),
        "{:?}",
        text[0].0
    );
    // Not on the first page.
    assert!(stroked(&format!(
        r#"<w:pgBorders w:display="notFirstPage"><w:top {side}/></w:pgBorders>"#
    ))
    .is_empty());
}

/// A header holding a classic VML WordArt watermark: silver, half transparent, turned 315
/// degrees, scaled to its 750 by 60 pt box.
const WATERMARK: &str = r##"<v:shapetype id="_x0000_t136" coordsize="21600,21600" o:spt="136" adj="10800" path="m@7,l@8,m@5,21600l@6,21600e"><v:path textpathok="t" o:connecttype="custom"/><v:textpath on="t" fitshape="t"/></v:shapetype><v:shape id="PowerPlusWaterMarkObject1" type="#_x0000_t136" style="position:absolute;margin-left:0;margin-top:0;width:750pt;height:60pt;rotation:315;z-index:-251656192;mso-position-horizontal:center;mso-position-horizontal-relative:margin;mso-position-vertical:center;mso-position-vertical-relative:margin" o:allowincell="f" fillcolor="silver" stroked="f"><v:fill opacity=".5"/><v:textpath style="font-family:&quot;Times New Roman&quot;;font-size:54pt" fitpath="t" string="CONFIDENTIAL"/></v:shape>"##;

#[test]
fn vml_word_art_draws_its_letters_not_a_box() {
    let silver = Rgba::rgb(0xC0, 0xC0, 0xC0);
    // A plain rectangle with the same fill still fills its box.
    let rect = pict(
        r##"<v:rect style="position:absolute;margin-left:72pt;margin-top:600pt;width:100pt;height:50pt;mso-position-horizontal-relative:page;mso-position-vertical-relative:page" fillcolor="silver" stroked="f"/>"##,
    );
    // WordArt known only by its `v:textpath` string, without a text shapetype.
    let bare = pict(
        r##"<v:shape style="position:absolute;margin-left:72pt;margin-top:700pt;width:200pt;height:40pt;mso-position-horizontal-relative:page;mso-position-vertical-relative:page" fillcolor="red" stroked="t"><v:textpath string="DRAFT"/></v:shape>"##,
    );
    let fx = Fx {
        body: format!("<w:p>{rect}{bare}{}</w:p>", r("", "Body")),
        sect: format!(
            r#"<w:headerReference w:type="default" r:id="rIdH1"/>{}"#,
            super::fixture::A4
        ),
        headers: vec![format!("<w:p>{}</w:p>", pict(WATERMARK))],
        ..Fx::default()
    };
    let d = layout(&fx.build());
    let items = &d.pages[0].list.items;
    let filled = |c: Rgba| {
        items
            .iter()
            .filter(|i| match i {
                Item::FillRect { color, .. } | Item::FillPath { color, .. } => *color == c,
                _ => false,
            })
            .count()
    };
    assert_eq!(filled(silver), 1, "only the plain rectangle is filled");
    assert!(items.iter().any(|i| matches!(i,
        Item::FillRect { rect, color } if *color == silver && near(*rect, Rect::new(72.0, 600.0, 100.0, 50.0)))));
    assert_eq!(filled(Rgba::rgb(255, 0, 0)), 0);
    assert!(!items.iter().any(|i| matches!(i,
        Item::StrokeRect { rect, .. } if (rect.y - 700.0).abs() < 0.1)));
    // The letters: silver at half opacity, scaled into the box, inside a 315 degree turn.
    let page = runs(&d.pages[0].list);
    let mark = page
        .iter()
        .find(|g| g.text.contains("CONFIDENTIAL"))
        .expect("watermark text");
    assert_eq!(mark.color.0 >> 8, 0xC0C0C0);
    assert!(
        (0x7F..=0x81).contains(&mark.color.a()),
        "{:x}",
        mark.color.0
    );
    assert!(mark.size > 20.0 && mark.size < 60.0, "{}", mark.size);
    let t = items
        .iter()
        .find_map(|i| match i {
            Item::PushTransform(t) => Some(*t),
            _ => None,
        })
        .expect("a rotation");
    let s = 315f32.to_radians().sin();
    assert!((t.b - s).abs() < 1e-3 && (t.c + s).abs() < 1e-3, "{t:?}");
    // Turned about the margins' centre: the box is wider than the page, but centred.
    let (w, h) = (11906.0 / 20.0, 16838.0 / 20.0);
    let (cx, cy) = ((LEFT + w - 42.5) / 2.0, h / 2.0);
    let (x, y) = (t.a * cx + t.c * cy + t.e, t.b * cx + t.d * cy + t.f);
    assert!(
        (x - cx).abs() < 0.1 && (y - cy).abs() < 0.1,
        "{x},{y} vs {cx},{cy}"
    );
    assert!(page.iter().any(|g| g.text.contains("DRAFT")));
}
