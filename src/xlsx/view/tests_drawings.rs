//! Pictures, shapes, text boxes and groups on worksheets (X2P-F4).

use crate::verifier::xml;
use rust_xlsxwriter::{Color, Image, Shape, ShapeFormat, ShapeSolidFill, Workbook as Writer};

use super::{sheet_layout, SheetChart, ViewWorkbook};
use crate::color::Rgba;
use crate::display::{DisplayList, Item, PathCmd};
use crate::numfmt::Locale;
use crate::pptx_layout::sheet_objects::ObjectPainter;
use crate::text::FontLibrary;

/// A PNG over B2:D6 and a filled text box over F2:H6.
pub(crate) fn drawings_book() -> Vec<u8> {
    let mut wb = Writer::new();
    let ws = wb.add_worksheet();
    ws.write_string(0, 0, "Drawings").unwrap();
    // The same red square as `ppt::test_writer::png` (that writer needs the `legacy` feature).
    let png = {
        let mut img = tiny_skia::Pixmap::new(4, 4).expect("pixmap");
        img.fill(tiny_skia::Color::from_rgba8(0xE0, 0x20, 0x20, 0xFF));
        img.encode_png().expect("png")
    };
    let img = Image::new_from_buffer(&png)
        .unwrap()
        .set_scale_to_size(192, 100, false);
    ws.insert_image(1, 1, &img).unwrap();
    let fill =
        ShapeFormat::new().set_solid_fill(&ShapeSolidFill::new().set_color(Color::RGB(0x2E75B6)));
    let tb = Shape::textbox()
        .set_text("Ghi chú")
        .set_width(192)
        .set_height(100)
        .set_format(&fill);
    ws.insert_shape(1, 5, &tb).unwrap();
    wb.save_to_buffer().unwrap()
}

fn drawn(bytes: Vec<u8>) -> Vec<SheetChart> {
    let wb = ViewWorkbook::from_bytes(bytes).unwrap();
    let sheet = wb.sheet_at(0).unwrap();
    wb.sheet_charts(
        0,
        &sheet_layout(&sheet),
        &FontLibrary::bundled(),
        Locale::EnUs,
    )
    .unwrap()
}

fn texts(l: &DisplayList) -> String {
    l.items
        .iter()
        .filter_map(|i| match i {
            Item::Glyphs(g) => Some(g.text.as_str()),
            _ => None,
        })
        .collect()
}

fn fills(l: &DisplayList) -> Vec<Rgba> {
    l.items
        .iter()
        .filter_map(|i| match i {
            Item::FillPath { color, .. } | Item::FillRect { color, .. } => Some(*color),
            _ => None,
        })
        .collect()
}

#[test]
#[cfg_attr(not(feature = "bundled-fonts"), ignore = "needs the bundled fonts")]
fn pictures_and_text_boxes_are_drawn_at_their_anchors() {
    let d = drawn(drawings_book());
    assert_eq!(d.len(), 2, "{d:?}");
    let pic = d.iter().find(|c| c.kind == "picture").unwrap();
    assert_eq!((pic.from.row, pic.from.col), (1, 1));
    assert!(
        (pic.width - 192.0).abs() < 1.5 && (pic.height - 100.0).abs() < 1.5,
        "{pic:?}"
    );
    assert!(pic
        .list
        .items
        .iter()
        .any(|i| matches!(i, Item::Image { .. })));
    assert_eq!(pic.list.images[0].mime, "image/png");

    let tb = d.iter().find(|c| c.kind == "shape").unwrap();
    assert_eq!((tb.from.row, tb.from.col), (1, 5));
    assert!(texts(&tb.list).contains("Ghi chú"));
    assert!(
        fills(&tb.list).contains(&Rgba::rgb(0x2E, 0x75, 0xB6)),
        "{:?}",
        fills(&tb.list)
    );
}

fn painter() -> ObjectPainter {
    ObjectPainter::new(drawings_book(), None).unwrap()
}

fn anchor(body: &str) -> xml::El {
    let s = format!(
        "<xdr:twoCellAnchor xmlns:xdr=\"x\" xmlns:a=\"a\"><xdr:from/><xdr:to/>{body}<xdr:clientData/></xdr:twoCellAnchor>"
    );
    xml::parse(s.as_bytes()).unwrap().root
}

fn sp(geom: &str, off: (i64, i64), fill: &str) -> String {
    format!(
        "<xdr:sp><xdr:nvSpPr><xdr:cNvPr id=\"3\" name=\"S\"/><xdr:cNvSpPr/></xdr:nvSpPr><xdr:spPr>\
         <a:xfrm><a:off x=\"{}\" y=\"{}\"/><a:ext cx=\"1270000\" cy=\"635000\"/></a:xfrm>\
         <a:prstGeom prst=\"{geom}\"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val=\"{fill}\"/></a:solidFill></xdr:spPr></xdr:sp>",
        off.0, off.1
    )
}

fn draw(p: &mut ObjectPainter, body: &str, w: f32, h: f32) -> Option<DisplayList> {
    p.draw(
        &FontLibrary::bundled(),
        "xl/drawings/drawing1.xml",
        &anchor(body),
        w,
        h,
        crate::numfmt::Locale::EnUs,
    )
    .unwrap()
}

#[test]
fn shapes_map_their_offset_onto_the_anchor_box() {
    let mut p = painter();
    // Stored far down the sheet: the anchor places it.
    let l = draw(
        &mut p,
        &sp("ellipse", (5_000_000, 9_000_000), "FF0000"),
        75.0,
        37.5,
    )
    .unwrap();
    assert!(fills(&l).contains(&Rgba::rgb(0xFF, 0, 0)));
    let path = l
        .items
        .iter()
        .find_map(|i| match i {
            Item::FillPath { path, .. } => Some(path.clone()),
            _ => None,
        })
        .unwrap();
    let xs: Vec<f32> = path
        .cmds
        .iter()
        .filter_map(|c| match c {
            PathCmd::MoveTo(x, _) | PathCmd::LineTo(x, _) | PathCmd::CubicTo(.., x, _) => Some(*x),
            _ => None,
        })
        .collect();
    let (lo, hi) = xs
        .iter()
        .fold((f32::MAX, f32::MIN), |(a, b), x| (a.min(*x), b.max(*x)));
    assert!(lo.abs() < 0.5 && (hi - 75.0).abs() < 0.5, "{lo} {hi}");
}

#[test]
fn groups_lines_and_shapes_without_a_transform() {
    let mut p = painter();
    let group = format!(
        "<xdr:grpSp><xdr:nvGrpSpPr><xdr:cNvPr id=\"2\" name=\"G\"/><xdr:cNvGrpSpPr/></xdr:nvGrpSpPr><xdr:grpSpPr>\
         <a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"2540000\" cy=\"635000\"/><a:chOff x=\"0\" y=\"0\"/><a:chExt cx=\"2540000\" cy=\"635000\"/></a:xfrm></xdr:grpSpPr>{}{}</xdr:grpSp>",
        sp("rect", (0, 0), "00FF00"),
        sp("roundRect", (1_270_000, 0), "0000FF")
    );
    let l = draw(&mut p, &group, 200.0, 50.0).unwrap();
    let f = fills(&l);
    assert!(
        f.contains(&Rgba::rgb(0, 0xFF, 0)) && f.contains(&Rgba::rgb(0, 0, 0xFF)),
        "{f:?}"
    );

    let line = "<xdr:cxnSp><xdr:nvCxnSpPr><xdr:cNvPr id=\"4\" name=\"L\"/><xdr:cNvCxnSpPr/></xdr:nvCxnSpPr><xdr:spPr>\
         <a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"1270000\" cy=\"0\"/></a:xfrm><a:prstGeom prst=\"line\"><a:avLst/></a:prstGeom>\
         <a:ln w=\"12700\"><a:solidFill><a:srgbClr val=\"000000\"/></a:solidFill><a:tailEnd type=\"triangle\"/></a:ln></xdr:spPr></xdr:cxnSp>";
    let l = draw(&mut p, line, 100.0, 1.0).unwrap();
    assert!(l.items.iter().any(|i| matches!(i, Item::StrokePath { .. })));

    let bare = "<xdr:sp><xdr:nvSpPr><xdr:cNvPr id=\"5\" name=\"T\"/><xdr:cNvSpPr txBox=\"1\"/></xdr:nvSpPr><xdr:spPr>\
         <a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></xdr:spPr><xdr:txBody><a:bodyPr/><a:p><a:r><a:t>Xin chào</a:t></a:r></a:p></xdr:txBody></xdr:sp>";
    let l = draw(&mut p, bare, 120.0, 40.0).unwrap();
    assert_eq!(texts(&l), "Xin chào");
    // Excel's 11 pt default, not a slide's 18 pt.
    let size = l
        .items
        .iter()
        .find_map(|i| match i {
            Item::Glyphs(g) => Some(g.size),
            _ => None,
        })
        .unwrap();
    assert!((size - 11.0).abs() < 0.01, "{size}");
    // Nothing to draw: no list.
    assert!(draw(&mut p, "", 10.0, 10.0).is_none());
}

#[test]
fn a_transform_of_no_size_takes_the_anchor_box() {
    // x2t writes `.xls` drawings with `<a:off 0 0/><a:ext 0 0/>` and lets the anchor place them.
    let mut p = painter();
    let zero = sp("ellipse", (0, 0), "FF0000")
        .replace("cx=\"1270000\" cy=\"635000\"", "cx=\"0\" cy=\"0\"");
    let l = draw(&mut p, &zero, 75.0, 37.5).unwrap();
    let path = l
        .items
        .iter()
        .find_map(|i| match i {
            Item::FillPath { path, .. } => Some(path.clone()),
            _ => None,
        })
        .unwrap();
    let xs: Vec<f32> = path
        .cmds
        .iter()
        .filter_map(|c| match c {
            PathCmd::MoveTo(x, _) | PathCmd::LineTo(x, _) | PathCmd::CubicTo(.., x, _) => Some(*x),
            _ => None,
        })
        .collect();
    let (lo, hi) = xs
        .iter()
        .fold((f32::MAX, f32::MIN), |(a, b), x| (a.min(*x), b.max(*x)));
    assert!(lo.abs() < 0.5 && (hi - 75.0).abs() < 0.5, "{lo} {hi}");

    // A text box of no size: its word stays on one line instead of one letter per line.
    let text = "<xdr:sp><xdr:nvSpPr><xdr:cNvPr id=\"6\" name=\"T\"/><xdr:cNvSpPr txBox=\"1\"/></xdr:nvSpPr><xdr:spPr>\
         <a:xfrm flipH=\"1\"><a:off x=\"0\" y=\"0\"/><a:ext cx=\"0\" cy=\"0\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></xdr:spPr>\
         <xdr:txBody><a:bodyPr/><a:p><a:r><a:t>RESOURCES</a:t></a:r></a:p></xdr:txBody></xdr:sp>";
    let l = draw(&mut p, text, 200.0, 40.0).unwrap();
    assert_eq!(texts(&l), "RESOURCES");
    let baselines: Vec<f32> = l
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Glyphs(g) => Some(g.y),
            _ => None,
        })
        .collect();
    assert!(
        baselines.windows(2).all(|w| (w[0] - w[1]).abs() < 0.01),
        "{baselines:?}"
    );
}
