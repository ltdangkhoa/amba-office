//! PNG decoding shared by the rasterizer, the PDF writer and previews.

/// Largest PNG decoded for a page, in pixels: a file of 100 KB can say it has a billion.
pub(crate) const MAX_PNG_PIXELS: u64 = 100_000_000;

/// The PNG as pixels, its size checked from the header first: `None` past `max` pixels and for
/// data that is no PNG.
pub(crate) fn decode_png(data: &[u8], max: u64) -> Option<tiny_skia::Pixmap> {
    if !data.starts_with(b"\x89PNG\r\n\x1a\n") || data.get(12..16)? != b"IHDR" {
        return None;
    }
    let side = |at: usize| Some(u32::from_be_bytes(data.get(at..at + 4)?.try_into().ok()?));
    let (w, h) = (side(16)?, side(20)?);
    if w == 0 || h == 0 || u64::from(w) * u64::from(h) > max {
        return None;
    }
    tiny_skia::Pixmap::decode_png(data).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_png_is_decoded_up_to_the_limit() {
        let png = tiny_skia::Pixmap::new(5, 4).unwrap().encode_png().unwrap();
        assert_eq!(decode_png(&png, 20).unwrap().width(), 5);
        assert!(decode_png(&png, 19).is_none());
        // What the header says counts, before anything is allocated.
        let mut huge = png.clone();
        huge[16..24].copy_from_slice(&[0, 1, 0, 0, 0, 1, 0, 0]);
        assert!(decode_png(&huge, MAX_PNG_PIXELS).is_none());
        assert!(decode_png(&png[..20], 20).is_none());
        assert!(decode_png(b"GIF89a", 20).is_none());
    }
}
