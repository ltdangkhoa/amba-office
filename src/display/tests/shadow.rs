//! Soft shadows ([`Item::Shadow`]): the version 3 golden file, codec rules, the raster blur
//! and the PDF stack of translucent copies.

#[cfg(feature = "pdf")]
use super::pdf::{content_of, load, page_ids, pdf};
use super::*;
use crate::display::codec::{decode, encode, VERSION, VERSION_2};

const GOLDEN_V3: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/display_v3.bin");

fn shadow_list() -> DisplayList {
    let mut b = DisplayListBuilder::new(200.0, 120.0);
    let r = Rect::new(40.0, 30.0, 80.0, 50.0);
    b.shadow(
        Path::rect(r),
        FillRule::NonZero,
        (6.0, 8.0),
        10.0,
        Rgba(0x0000_0099),
    )
    .fill_path(Path::rect(r), FillRule::NonZero, Rgba(0x4472_C4FF))
    .push_transform(Affine::scale(2.0, 2.0))
    .shadow(
        Path::ellipse(Rect::new(70.0, 10.0, 20.0, 10.0)),
        FillRule::EvenOdd,
        (-1.5, 2.0),
        0.0,
        Rgba(0x1122_3380),
    )
    .pop();
    b.finish()
}

fn alpha_at(p: &tiny_skia::Pixmap, x: u32, y: u32) -> u8 {
    p.pixel(x, y).map(|c| c.alpha()).unwrap_or(0)
}

/// A list with a shadow encodes as version 3 (pinned by a golden file the TypeScript decoder
/// reads too); every prefix is refused; as version 2 the opcode is refused.
#[test]
fn shadows_encode_as_version_3_and_round_trip() {
    let list = shadow_list();
    list.validate().unwrap();
    let bytes = encode(&list);
    let path = std::path::Path::new(GOLDEN_V3);
    if std::env::var_os("AMBA_UPDATE_DISPLAY_GOLDEN").is_some() || !path.exists() {
        std::fs::write(path, &bytes).unwrap();
    }
    assert_eq!(
        std::fs::read(path).unwrap(),
        bytes,
        "display list v3 bytes changed"
    );
    assert_eq!(u16::from_le_bytes([bytes[4], bytes[5]]), VERSION);
    assert_eq!(decode(&bytes).unwrap(), list);
    for n in 0..bytes.len() {
        assert!(decode(&bytes[..n]).is_err(), "prefix of {n} bytes decoded");
    }
    let mut as_v2 = bytes.clone();
    as_v2[4] = VERSION_2 as u8;
    assert!(decode(&as_v2).is_err());
}

#[test]
fn a_negative_or_infinite_blur_is_invalid() {
    for blur in [-1.0, f32::INFINITY] {
        let mut list = shadow_list();
        if let Item::Shadow { blur: b, .. } = &mut list.items[0] {
            *b = blur;
        }
        assert!(list.validate().is_err());
    }
}

/// The raster shadow sits at the offset, fades over the blur, and is drawn under the shape.
#[test]
fn raster_shadow_is_offset_and_soft() {
    let p = render_pixmap(&shadow_list(), &lib(), 1.0).unwrap();
    // Inside the shape: the shape's own opaque colour.
    let c = p.pixel(80, 55).unwrap();
    assert_eq!(
        (c.red(), c.green(), c.blue(), c.alpha()),
        (0x44, 0x72, 0xC4, 0xFF)
    );
    // Right of the shape, inside the moved box: shadow, partly transparent.
    let deep = alpha_at(&p, 124, 60);
    assert!(deep > 60 && deep < 0x99 + 1, "shadow alpha {deep}");
    // The edge fades: farther out is lighter, far away is empty.
    let edge = alpha_at(&p, 128, 60);
    let out = alpha_at(&p, 133, 60);
    assert!(deep > edge && edge > out, "{deep} {edge} {out}");
    assert_eq!(alpha_at(&p, 150, 60), 0);
    // Above-left of the shape (the opposite side of the offset): nothing.
    assert_eq!(alpha_at(&p, 36, 26), 0);
}

#[cfg(feature = "pdf")]
#[test]
fn pdf_shadow_is_stacked_translucent_copies() {
    let list = shadow_list();
    let doc = load(&pdf(&[&list]));
    let content = content_of(&doc, page_ids(&doc)[0]);
    assert!(content.contains("1 0 0 1 6 8 cm"), "{content}");
    assert_eq!(content.matches("B\n").count(), 4, "{content}");
    // The hard (blur 0) even-odd shadow is one fill.
    assert!(content.contains("f*\n"), "{content}");
}

/// The raster blur is a Gaussian of σ = blur / 2, as a canvas's `shadowBlur = blur`: across a
/// straight edge the shadow's alpha is half at the edge, about 16 % one σ out and about 2 %
/// two σ out (1 − Φ(1), 1 − Φ(2)).
#[test]
fn raster_shadow_fades_as_a_gaussian_of_half_the_blur() {
    let mut b = DisplayListBuilder::new(200.0, 200.0);
    let r = Rect::new(20.0, 20.0, 100.0, 160.0);
    b.shadow(
        Path::rect(r),
        FillRule::NonZero,
        (0.0, 0.0),
        20.0,
        Rgba(0x0000_00FF),
    );
    let p = render_pixmap(&b.finish(), &lib(), 1.0).unwrap();
    // The right edge is x = 120, σ = 10 px; pixel x covers [x, x + 1).
    let a = |x: u32| f32::from(alpha_at(&p, x, 100)) / 255.0;
    let edge = (a(119) + a(120)) / 2.0;
    assert!((edge - 0.5).abs() < 0.06, "edge {edge}");
    assert!((a(130) - 0.159).abs() < 0.05, "one sigma {}", a(130));
    assert!((a(140) - 0.023).abs() < 0.025, "two sigma {}", a(140));
    assert!(a(100) > 0.95, "inside {}", a(100));
}
