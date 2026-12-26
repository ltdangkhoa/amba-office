//! Tests of display lists: codec round trips and robustness, the golden file, raster pixel
//! checks, the text adapter, and an ignored release bench. Bundled fonts only.

use super::*;
use crate::color::Rgba;
use crate::text::{FaceId, FontLibrary, ResolvedFont};

mod bench;
mod codec;
mod parity;
#[cfg(feature = "pdf")]
mod pdf;
#[cfg(feature = "pdf")]
mod pdf_cjk;
#[cfg(feature = "pdf")]
mod pdf_nav;
#[cfg(feature = "pdf")]
mod pdf_state;
mod raster;
mod shadow;

pub(super) fn lib() -> FontLibrary {
    FontLibrary::bundled()
}

/// A font record as the text engine resolves Noto Sans (face 0), optionally bold (`wght`).
pub(super) fn noto(bold: bool) -> ResolvedFont {
    ResolvedFont {
        face: FaceId(0),
        family: "Noto Sans".into(),
        weight: if bold { 700 } else { 400 },
        italic: false,
        wght: bold.then_some(700.0),
        synthetic_bold: false,
        synthetic_italic: false,
    }
}

/// Deterministic xorshift generator for property-style tests.
pub(super) struct Rng(pub u64);

impl Rng {
    pub fn next(&mut self) -> u64 {
        let mut s = self.0;
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        self.0 = s;
        s
    }
    pub fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    pub fn f(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (self.next() % 10_000) as f32 / 10_000.0 * (hi - lo)
    }
    pub fn color(&mut self) -> Rgba {
        Rgba(self.next() as u32)
    }
}

/// Counts pixels matching `pred` (on unpremultiplied colours) inside a pixel box.
pub(super) fn count(
    p: &tiny_skia::Pixmap,
    bx: (u32, u32, u32, u32),
    pred: impl Fn(u8, u8, u8, u8) -> bool,
) -> usize {
    let mut n = 0;
    for y in bx.1..bx.3.min(p.height()) {
        for x in bx.0..bx.2.min(p.width()) {
            let c = p.pixel(x, y).unwrap().demultiply();
            if pred(c.red(), c.green(), c.blue(), c.alpha()) {
                n += 1;
            }
        }
    }
    n
}

#[test]
fn a_list_drawn_into_another_shares_its_pictures_and_equal_ones_are_one() {
    let mut a = DisplayListBuilder::new(10.0, 10.0);
    let id = a.image("image/png", b"bytes");
    a.draw_image(id, Rect::new(0.0, 0.0, 5.0, 5.0), None);
    let a = a.finish();
    let mut b = DisplayListBuilder::new(10.0, 10.0);
    b.draw_list(&a, Rect::new(0.0, 0.0, 10.0, 10.0));
    assert_eq!(b.shared_image(&a.images[0]), ImageId(0));
    assert_eq!(b.image("image/png", b"bytes"), ImageId(0));
    assert_eq!(b.image("image/jpeg", b"bytes"), ImageId(1));
    let b = b.finish();
    assert!(b.images[0].data.shares(&a.images[0].data));
    assert_eq!(b.images[1].data, a.images[0].data);
    assert!(!b.images[1].data.shares(&a.images[0].data));
}

#[test]
fn the_bytes_of_a_picture_are_written_as_a_list_of_numbers() {
    let bytes = ImageBytes::from(vec![0, 7, 255]);
    let json = serde_json::to_string(&bytes).unwrap();
    assert_eq!(json, "[0,7,255]");
    assert_eq!(serde_json::from_str::<ImageBytes>(&json).unwrap(), bytes);
}
