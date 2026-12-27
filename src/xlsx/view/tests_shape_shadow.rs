//! The look of a sheet shape's outer shadow and 3D contour (`pptx_layout::effects`), on the
//! navigation button of `tests_shape_links`: numbers on the display list, then pixels.

use crate::color::Rgba;
use crate::display::{Affine, Clip, DisplayList, Item, PathCmd};
use crate::pptx_layout::sheet_objects::ObjectPainter;
use crate::text::FontLibrary;
use crate::verifier::xml;

use super::tests_shape_links::{shape_link_book, BUTTON};

/// The button's own size, points (2093026 × 447799 EMU).
const W: f32 = 2_093_026.0 / 12_700.0;
const H: f32 = 447_799.0 / 12_700.0;
/// The 3D contour's width, points (44450 EMU).
const CONTOUR: f32 = 44_450.0 / 12_700.0;

pub(crate) fn button_list() -> DisplayList {
    let anchor =
        format!("<xdr:wsDr xmlns:xdr=\"x\" xmlns:a=\"a\" xmlns:r=\"r\">{BUTTON}</xdr:wsDr>");
    let doc = xml::parse(anchor.as_bytes()).unwrap();
    let anchor = doc.root.els().next().unwrap();
    let mut p = ObjectPainter::new(shape_link_book(), None).unwrap();
    p.draw(
        &FontLibrary::bundled(),
        "xl/drawings/drawing1.xml",
        anchor,
        W,
        H,
        crate::numfmt::Locale::EnUs,
    )
    .unwrap()
    .expect("drawn")
}

/// The button on white with a `margin`-point border around it, at `scale` px per point.
pub(crate) fn button_pixmap(scale: f32, margin: f32) -> tiny_skia::Pixmap {
    let list = button_list();
    let w = ((W + 2.0 * margin) * scale).ceil() as u32;
    let h = ((H + 2.0 * margin) * scale).ceil() as u32;
    let mut pix = tiny_skia::Pixmap::new(w, h).unwrap();
    pix.fill(tiny_skia::Color::WHITE);
    let base =
        Affine::translate(margin * scale, margin * scale).then_after(Affine::scale(scale, scale));
    crate::display::raster::paint(&list, &FontLibrary::bundled(), &mut pix.as_mut(), base);
    pix
}

fn luma(pix: &tiny_skia::Pixmap, x: u32, y: u32) -> f32 {
    let c = pix.pixel(x, y).unwrap().demultiply();
    0.299 * c.red() as f32 + 0.587 * c.green() as f32 + 0.114 * c.blue() as f32
}

#[test]
fn the_shadow_item_has_the_spec_offset_blur_and_colour_under_the_fill() {
    let list = button_list();
    let shadows: Vec<(usize, f32, f32, f32, Rgba)> = list
        .items
        .iter()
        .enumerate()
        .filter_map(|(i, it)| match it {
            Item::Shadow {
                dx,
                dy,
                blur,
                color,
                ..
            } => Some((i, *dx, *dy, *blur, *color)),
            _ => None,
        })
        .collect();
    assert_eq!(shadows.len(), 1, "{:?}", list.items);
    let (at, dx, dy, blur, color) = shadows[0];
    // dist 12700 EMU = 1 pt at dir 90° (straight down).
    assert!(dx.abs() < 1e-3 && (dy - 1.0).abs() < 1e-3, "{dx} {dy}");
    // blurRad 107950 EMU = 8.5 pt: the blur radius, the list's blur distance.
    assert!((blur - 8.5).abs() < 1e-3, "{blur}");
    // No alpha: fully opaque black.
    assert_eq!(color, Rgba(0x0000_00FF));
    // Drawn before the green fill.
    let green = Rgba::rgb(0x01, 0xFF, 0x74);
    let fill = list
        .items
        .iter()
        .position(|i| matches!(i, Item::FillPath { color, .. } if *color == green))
        .expect("green fill");
    assert!(at < fill);
}

/// Luma at a point in points, interpolated between the two pixel centres around it.
fn luma_at(pix: &tiny_skia::Pixmap, scale: f32, x: f32, y: f32) -> f32 {
    let fx = x * scale - 0.5;
    let i = fx.floor().max(0.0);
    let t = fx - i;
    let y = (y * scale) as u32;
    luma(pix, i as u32, y) * (1.0 - t) + luma(pix, i as u32 + 1, y) * t
}

#[test]
#[cfg_attr(not(feature = "bundled-fonts"), ignore = "needs the bundled fonts")]
fn the_shadow_is_darkest_just_outside_the_contour_and_symmetric() {
    let (scale, margin) = (2.0_f32, 20.0_f32);
    let pix = button_pixmap(scale, margin);
    let at = |x: f32, y: f32| luma_at(&pix, scale, x, y);
    let mid = margin + W / 2.0;
    // The white contour band around the shape (on white: white).
    assert!(at(mid, margin + H + CONTOUR / 2.0) > 250.0);
    assert!(at(margin - CONTOUR / 2.0, margin + H / 2.0) > 250.0);
    // Down the middle, past the contour: darkest first, then fading to white over about the
    // blur radius past the 1 pt offset (a Gaussian of σ = 8.5 / 2 pt).
    let bottom = margin + H + CONTOUR + 0.5;
    let below: Vec<f32> = (0..12).map(|d| at(mid, bottom + d as f32)).collect();
    assert!(below.windows(2).all(|w| w[0] <= w[1] + 0.5), "{below:?}");
    assert!(below[0] < 150.0, "dark just below: {below:?}");
    assert!(below[5] < 240.0, "still seen 6 pt below: {below:?}");
    assert!(below[11] > 250.0, "gone 12 pt below: {below:?}");
    // Above the top it is lighter than below the bottom (1 pt down).
    let above = at(mid, margin - CONTOUR - 0.5);
    assert!(above > below[0] + 10.0, "{above} vs {}", below[0]);
    // Left and right of the box at mid height: the same, fading over the blur radius.
    let y = margin + H / 2.0;
    for d in [0.5_f32, 3.0, 6.0] {
        let l = at(margin - CONTOUR - d, y);
        let r = at(margin + W + CONTOUR + d, y);
        assert!((l - r).abs() < 4.0, "at {d} pt: {l} vs {r}");
        assert!(l < 245.0, "a shadow at {d} pt left: {l}");
    }
}

#[test]
fn the_contour_is_under_the_fill_and_the_bevel_bands_over_it() {
    let list = button_list();
    let green = Rgba::rgb(0x01, 0xFF, 0x74);
    let fill = list
        .items
        .iter()
        .position(|i| matches!(i, Item::FillPath { color, .. } if *color == green))
        .unwrap();
    // contourW 44450 EMU = 3.5 pt outside: a white stroke 7 pt wide under the fill.
    let contour = list.items[..fill].iter().find_map(|i| match i {
        Item::StrokePath { stroke, color, .. } => Some((stroke.width, *color)),
        _ => None,
    });
    let (width, color) = contour.expect("contour stroke before the fill");
    assert!((width - 2.0 * CONTOUR).abs() < 1e-3, "{width}");
    assert_eq!(color, Rgba::WHITE);
    // The shadow is cast by the shape grown by the contour on every side.
    let shadow = list.items.iter().find_map(|i| match i {
        Item::Shadow { path, .. } => Some(bounds(&path.cmds)),
        _ => None,
    });
    let (x0, y0, x1, y1) = shadow.unwrap();
    assert!(
        (x0 + CONTOUR).abs() < 0.05 && (y0 + CONTOUR).abs() < 0.05,
        "{x0} {y0}"
    );
    assert!(
        (x1 - W - CONTOUR).abs() < 0.05 && (y1 - H - CONTOUR).abs() < 0.05,
        "{x1} {y1}"
    );
    // bevelT w 63500 EMU = 5 pt: a light band and a dark one clipped to the shape, after it.
    let after = &list.items[fill + 1..];
    assert!(matches!(after[0], Item::PushClip(_)), "{:?}", &after[..3]);
    let bands: Vec<Rgba> = after
        .iter()
        .take_while(|i| !matches!(i, Item::Pop))
        .filter_map(|i| match i {
            Item::FillPath {
                color,
                rule: crate::display::FillRule::EvenOdd,
                ..
            } => Some(*color),
            _ => None,
        })
        .collect();
    assert_eq!(bands.len(), 2, "{bands:?}");
    assert_eq!((bands[0].r(), bands[0].g(), bands[0].b()), (255, 255, 255));
    assert_eq!((bands[1].r(), bands[1].g(), bands[1].b()), (0, 0, 0));
    assert!(
        bands.iter().all(|c| c.a() > 0 && c.a() < 128),
        "subtle: {bands:?}"
    );
}

/// The 3D look is drawn for a front camera only.
#[test]
fn a_turned_camera_draws_no_contour_or_bevel() {
    let turned = BUTTON.replace(
        "<a:camera prst=\"orthographicFront\">",
        "<a:camera prst=\"perspectiveFront\">",
    );
    assert_ne!(turned, BUTTON);
    let anchor =
        format!("<xdr:wsDr xmlns:xdr=\"x\" xmlns:a=\"a\" xmlns:r=\"r\">{turned}</xdr:wsDr>");
    let doc = xml::parse(anchor.as_bytes()).unwrap();
    let mut p = ObjectPainter::new(shape_link_book(), None).unwrap();
    let list = p
        .draw(
            &FontLibrary::bundled(),
            "xl/drawings/drawing1.xml",
            doc.root.els().next().unwrap(),
            W,
            H,
            crate::numfmt::Locale::EnUs,
        )
        .unwrap()
        .unwrap();
    assert!(!list
        .items
        .iter()
        .any(|i| matches!(i, Item::StrokePath { .. } | Item::PushClip(Clip::Path(..)))));
    // The shadow stays, cast by the shape itself.
    let b = list.items.iter().find_map(|i| match i {
        Item::Shadow { path, .. } => Some(bounds(&path.cmds)),
        _ => None,
    });
    let (x0, _, x1, _) = b.unwrap();
    assert!(x0.abs() < 0.05 && (x1 - W).abs() < 0.05, "{x0} {x1}");
}

fn bounds(cmds: &[PathCmd]) -> (f32, f32, f32, f32) {
    let mut b = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    let mut add = |x: f32, y: f32| {
        b = (b.0.min(x), b.1.min(y), b.2.max(x), b.3.max(y));
    };
    for c in cmds {
        match *c {
            PathCmd::MoveTo(x, y) | PathCmd::LineTo(x, y) => add(x, y),
            PathCmd::QuadTo(_, _, x, y) | PathCmd::CubicTo(_, _, _, _, x, y) => add(x, y),
            PathCmd::Close => {}
        }
    }
    b
}
