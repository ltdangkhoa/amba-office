//! Text overflow in sheet shapes (`a:bodyPr` `wrap`, `vertOverflow`, `horzOverflow`), drawn
//! by the shared shape text renderer: a 20 pt bold label in a smaller rounded rectangle.

use crate::display::{Affine, Clip, DisplayList, Item, Rect};
use crate::pptx_layout::sheet_objects::ObjectPainter;
use crate::text::FontLibrary;
use crate::verifier::xml;

use super::tests_shape_links::shape_link_book;

/// Margin around the shape in the raster, points, and pixels per point.
const MARGIN: f32 = 30.0;
const SCALE: f32 = 2.0;

fn list(body_pr: &str, w: f32, h: f32) -> DisplayList {
    let (cx, cy) = ((w * 12_700.0) as i64, (h * 12_700.0) as i64);
    let anchor = format!(
        "<xdr:wsDr xmlns:xdr=\"x\" xmlns:a=\"a\" xmlns:r=\"r\"><xdr:twoCellAnchor>\
         <xdr:from><xdr:col>1</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>1</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from>\
         <xdr:to><xdr:col>2</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>2</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:to>\
         <xdr:sp macro=\"\" textlink=\"\"><xdr:nvSpPr><xdr:cNvPr id=\"2\" name=\"Button\"/><xdr:cNvSpPr/></xdr:nvSpPr>\
         <xdr:spPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"{cx}\" cy=\"{cy}\"/></a:xfrm><a:prstGeom prst=\"roundRect\"><a:avLst/></a:prstGeom>\
         <a:solidFill><a:srgbClr val=\"FFFF00\"/></a:solidFill><a:ln><a:noFill/></a:ln></xdr:spPr>\
         <xdr:txBody>{body_pr}<a:lstStyle/><a:p><a:pPr algn=\"ctr\"/><a:r><a:rPr lang=\"en-US\" sz=\"2000\" b=\"1\">\
         <a:solidFill><a:srgbClr val=\"000000\"/></a:solidFill></a:rPr><a:t>Total summary</a:t></a:r></a:p></xdr:txBody>\
         </xdr:sp><xdr:clientData/></xdr:twoCellAnchor></xdr:wsDr>"
    );
    let doc = xml::parse(anchor.as_bytes()).unwrap();
    let anchor = doc.root.els().next().unwrap();
    let mut p = ObjectPainter::new(shape_link_book(), None).unwrap();
    p.draw(
        &FontLibrary::bundled(),
        "xl/drawings/drawing1.xml",
        anchor,
        w,
        h,
        crate::numfmt::Locale::EnUs,
    )
    .unwrap()
    .expect("drawn")
}

/// Dark (text) pixels outside the shape box, grown by one pixel for anti-aliasing:
/// `(left or right of it, above or below it)`.
fn ink_outside(body_pr: &str, w: f32, h: f32) -> (usize, usize) {
    let list = list(body_pr, w, h);
    let pw = ((w + 2.0 * MARGIN) * SCALE).ceil() as u32;
    let ph = ((h + 2.0 * MARGIN) * SCALE).ceil() as u32;
    let mut pix = tiny_skia::Pixmap::new(pw, ph).unwrap();
    pix.fill(tiny_skia::Color::WHITE);
    let base =
        Affine::translate(MARGIN * SCALE, MARGIN * SCALE).then_after(Affine::scale(SCALE, SCALE));
    crate::display::raster::paint(&list, &FontLibrary::bundled(), &mut pix.as_mut(), base);
    let (x0, y0) = (MARGIN * SCALE - 1.0, MARGIN * SCALE - 1.0);
    let (x1, y1) = ((MARGIN + w) * SCALE + 1.0, (MARGIN + h) * SCALE + 1.0);
    let (mut side, mut above_below) = (0, 0);
    for y in 0..ph {
        for x in 0..pw {
            let c = pix.pixel(x, y).unwrap().demultiply();
            let luma = 0.299 * c.red() as f32 + 0.587 * c.green() as f32 + 0.114 * c.blue() as f32;
            if luma > 160.0 {
                continue;
            }
            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
            if fy < y0 || fy > y1 {
                above_below += 1;
            } else if fx < x0 || fx > x1 {
                side += 1;
            }
        }
    }
    (side, above_below)
}

const CLIP: &str =
    "<a:bodyPr vertOverflow=\"clip\" horzOverflow=\"clip\" rtlCol=\"0\" anchor=\"ctr\"/>";

#[test]
fn clipped_text_never_paints_outside_the_shape() {
    assert_eq!(ink_outside(CLIP, 80.0, 24.0), (0, 0));
}

#[test]
fn clipped_text_is_cut_at_the_inset_text_box() {
    let list = list(CLIP, 80.0, 24.0);
    let clips: Vec<Rect> = list
        .items
        .iter()
        .filter_map(|i| match i {
            Item::PushClip(Clip::Rect(r)) => Some(*r),
            _ => None,
        })
        .collect();
    // Default insets: 7.2 pt left and right, 3.6 pt top and bottom.
    let want = Rect::new(7.2, 3.6, 80.0 - 14.4, 24.0 - 7.2);
    assert!(
        clips.iter().any(|r| (r.x - want.x).abs() < 0.01
            && (r.y - want.y).abs() < 0.01
            && (r.w - want.w).abs() < 0.01
            && (r.h - want.h).abs() < 0.01),
        "{clips:?}"
    );
}

#[test]
fn overflowing_text_paints_past_the_shape() {
    // Wrapped at the inset width, the lines are taller than the box.
    let (_, above_below) = ink_outside("<a:bodyPr anchor=\"ctr\"/>", 80.0, 24.0);
    assert!(above_below > 0, "{above_below}");
}

#[test]
fn unwrapped_text_stays_on_one_line_and_overflows_sideways_only() {
    let (side, above_below) = ink_outside("<a:bodyPr wrap=\"none\" anchor=\"ctr\"/>", 80.0, 40.0);
    assert!(side > 0, "one line wider than the box");
    assert_eq!(above_below, 0, "one line fits the height");
    let clipped = "<a:bodyPr wrap=\"none\" horzOverflow=\"clip\" anchor=\"ctr\"/>";
    assert_eq!(ink_outside(clipped, 80.0, 40.0), (0, 0));
}

#[test]
fn ellipsis_keeps_only_the_lines_that_fit() {
    // Two wrapped lines in a box one line tall: only the first is kept, so nothing
    // paints above or below the box (top-anchored).
    let body = "<a:bodyPr vertOverflow=\"ellipsis\" horzOverflow=\"clip\"/>";
    assert_eq!(ink_outside(body, 80.0, 34.0), (0, 0));
}
