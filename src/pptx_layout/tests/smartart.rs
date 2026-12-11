//! SmartArt drawn from its stored drawing (`dsp:drawing`), never as a stand-in when the
//! drawing exists (P-C5).

use super::fixture::{path_fills, DeckSpec, SlideSpec};
use super::stand_ins::{boxes, texts};
use crate::color::Rgba;
use crate::display::{Item, PathCmd};

const BLUE: Rgba = Rgba::rgb(0x1F, 0x6F, 0xB4);
const DGM: &str = "http://schemas.openxmlformats.org/drawingml/2006/diagram";

/// A SmartArt frame at (1 in, 1 in), 4 × 2 in, pointing at its data part.
fn frame() -> String {
    format!(
        r#"<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="5" name="Quy trình"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr><p:xfrm><a:off x="914400" y="914400"/><a:ext cx="3657600" cy="1828800"/></p:xfrm><a:graphic><a:graphicData uri="{DGM}"><dgm:relIds xmlns:dgm="{DGM}" r:dm="rIdDm" r:lo="rIdLo" r:qs="rIdQs" r:cs="rIdCs"/></a:graphicData></a:graphic></p:graphicFrame>"#
    )
}

/// Two rounded boxes with text, in EMU from the frame's corner.
fn drawing() -> String {
    let sp = |id: u32, x: u64, text: &str| {
        format!(
            r#"<dsp:sp modelId="{{0000000{id}-0000-0000-0000-000000000000}}"><dsp:nvSpPr><dsp:cNvPr id="0" name=""/><dsp:cNvSpPr/></dsp:nvSpPr><dsp:spPr><a:xfrm><a:off x="{x}" y="457200"/><a:ext cx="1371600" cy="914400"/></a:xfrm><a:prstGeom prst="roundRect"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val="1F6FB4"/></a:solidFill></dsp:spPr><dsp:txBody><a:bodyPr anchor="ctr"/><a:lstStyle/><a:p><a:pPr algn="ctr"/><a:r><a:rPr lang="vi-VN" sz="1400"/><a:t>{text}</a:t></a:r></a:p></dsp:txBody></dsp:sp>"#
        )
    };
    format!(
        r#"<dsp:drawing xmlns:dgm="{DGM}" xmlns:dsp="http://schemas.microsoft.com/office/drawing/2008/diagram" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><dsp:spTree><dsp:nvGrpSpPr><dsp:cNvPr id="0" name=""/><dsp:cNvGrpSpPr/></dsp:nvGrpSpPr><dsp:grpSpPr/>{}{}</dsp:spTree></dsp:drawing>"#,
        sp(1, 0, "Plan the work"),
        sp(2, 2_286_000, "Roll out")
    )
}

fn data_model(drawing_rid: &str) -> String {
    format!(
        r#"<dgm:dataModel xmlns:dgm="{DGM}" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><dgm:ptLst/><dgm:extLst><a:ext uri="http://schemas.microsoft.com/office/drawing/2008/diagram"><dsp:dataModelExt xmlns:dsp="http://schemas.microsoft.com/office/drawing/2008/diagram" relId="{drawing_rid}" minVer="http://schemas.openxmlformats.org/drawingml/2006/diagram"/></a:ext></dgm:extLst></dgm:dataModel>"#
    )
}

fn deck(with_drawing: bool) -> super::super::SlideDeck {
    deck_of(frame(), drawing(), with_drawing)
}

fn deck_of(tree: String, drawing: String, with_drawing: bool) -> super::super::SlideDeck {
    let mut s = SlideSpec::new(tree);
    s.rels.push((
        "rIdDm".into(),
        "diagramData".into(),
        "../diagrams/data1.xml".into(),
    ));
    let mut parts = vec![(
        "ppt/diagrams/data1.xml".to_string(),
        data_model("rIdDr").into_bytes(),
    )];
    if with_drawing {
        s.rels.push((
            "rIdDr".into(),
            "diagramDrawing".into(),
            "../diagrams/drawing1.xml".into(),
        ));
        parts.push((
            "ppt/diagrams/drawing1.xml".to_string(),
            drawing.into_bytes(),
        ));
    }
    DeckSpec {
        parts,
        ..DeckSpec::default()
    }
    .with_slide(s)
    .layout()
}

#[test]
fn smartart_with_a_stored_drawing_draws_its_shapes_not_a_stand_in() {
    let d = deck(true);
    let slide = &d.slides[0];
    let l = &slide.list;
    assert!(d.fallbacks.is_empty(), "{:?}", d.fallbacks);
    assert!(boxes(l).is_empty());
    // Both boxes in their own colour, inside the frame (72..360 × 72..216 pt).
    assert_eq!(path_fills(l).iter().filter(|c| **c == BLUE).count(), 2);
    let t = texts(l);
    assert!(t.contains(&"Plan the work".to_string()), "{t:?}");
    assert!(t.contains(&"Roll out".to_string()), "{t:?}");
    for i in &l.items {
        if let Item::FillPath { path, color, .. } = i {
            if *color == BLUE {
                for cmd in &path.cmds {
                    let (x, y) = match *cmd {
                        PathCmd::MoveTo(x, y) | PathCmd::LineTo(x, y) => (x, y),
                        PathCmd::CubicTo(_, _, _, _, x, y) => (x, y),
                        _ => continue,
                    };
                    // Boxes at y 0.5..1.5 in of the frame (108..180 pt), x inside it.
                    assert!((71.0..=361.0).contains(&x), "{x}");
                    assert!((107.0..=181.0).contains(&y), "{y}");
                }
            }
        }
    }
    // The text is found and copied with the frame, but is never an edit target.
    let lines: Vec<_> = slide
        .texts
        .iter()
        .filter(|x| x.text.contains("Roll out"))
        .collect();
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].shape, "5");
    assert!(lines[0].shape_para.is_none() && lines[0].edit_shape.is_none());
    // The frame is one selectable SmartArt shape.
    let shape = slide.shapes.iter().find(|s| s.id == "5").unwrap();
    assert_eq!(shape.element, "smartart");
}

#[test]
fn smartart_without_its_drawing_keeps_the_named_stand_in() {
    let d = deck(false);
    assert_eq!(
        d.fallbacks.get("graphicFrame"),
        Some(&1),
        "{:?}",
        d.fallbacks
    );
    let t = texts(&d.slides[0].list);
    assert!(t.iter().any(|s| s.ends_with("Quy trình")), "{t:?}");
}

#[test]
fn smartart_text_sits_in_its_own_tx_xfrm_rectangle() {
    // The first box's text rectangle is under the box (1.5..2 in of the frame: 180..216 pt),
    // as PowerPoint stores it for captions; the second box keeps its own box.
    let caption = r#"</dsp:txBody><dsp:txXfrm><a:off x="0" y="1371600"/><a:ext cx="1371600" cy="457200"/></dsp:txXfrm>"#;
    let d = drawing().replacen("</dsp:txBody>", caption, 1);
    let deck = deck_of(frame(), d, true);
    let line = |text: &str| {
        deck.slides[0]
            .texts
            .iter()
            .find(|t| t.text.contains(text))
            .map(|t| t.rect)
            .unwrap()
    };
    let plan = line("Plan the work");
    assert!(plan.y >= 179.0 && plan.y + plan.h <= 217.0, "{plan:?}");
    assert!(plan.x >= 71.0 && plan.x + plan.w <= 181.0, "{plan:?}");
    let roll = line("Roll out");
    assert!(roll.y > 108.0 && roll.y + roll.h < 180.0, "{roll:?}");
}

#[test]
fn smartart_in_alternate_content_draws_its_drawing_not_the_fallback() {
    const RED: Rgba = Rgba::rgb(0xFF, 0, 0);
    let red = r#"<p:sp><p:nvSpPr><p:cNvPr id="6" name="Fallback"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="914400" y="914400"/><a:ext cx="3657600" cy="1828800"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill></p:spPr></p:sp>"#;
    let tree = format!(
        r#"<mc:AlternateContent><mc:Choice Requires="dgm1611">{}</mc:Choice><mc:Fallback>{red}</mc:Fallback></mc:AlternateContent>"#,
        frame()
    );
    let painted = |d: &super::super::SlideDeck, c: Rgba| {
        d.slides[0].list.items.iter().any(|i| match i {
            Item::FillPath { color, .. } | Item::FillRect { color, .. } => *color == c,
            _ => false,
        })
    };
    let d = deck_of(tree.clone(), drawing(), true);
    let fills = path_fills(&d.slides[0].list);
    assert_eq!(fills.iter().filter(|c| **c == BLUE).count(), 2, "{fills:?}");
    assert!(!painted(&d, RED));
    let shape = d.slides[0].shapes.iter().find(|s| s.id == "5").unwrap();
    assert_eq!(shape.element, "smartart");
    // Without its drawing the fallback is drawn, as before.
    let d = deck_of(tree, drawing(), false);
    assert!(!painted(&d, BLUE));
    assert!(painted(&d, RED));
}
