//! Device-independent bitmaps (DIB) of metafile records, decoded to PNG for the display list.

use tiny_skia as sk;

/// A decoded picture: encoded bytes with their media type, and the size in pixels.
pub(crate) struct Picture {
    pub mime: &'static str,
    pub data: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

fn u16_at(d: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(d.get(at..at + 2)?.try_into().ok()?))
}

fn u32_at(d: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(d.get(at..at + 4)?.try_into().ok()?))
}

/// A DIB stored in one block (WMF): the header and colour table, then the pixels.
pub(crate) fn decode_packed(dib: &[u8], max_pixels: u64, use_alpha: bool) -> Option<Picture> {
    let (head, colors) = header_sizes(dib)?;
    let bits = dib.get(head + colors..)?;
    decode(dib.get(..head + colors)?, bits, max_pixels, use_alpha)
}

/// `(header bytes, colour table bytes)` of a bitmap info block.
fn header_sizes(bmi: &[u8]) -> Option<(usize, usize)> {
    let size = u32_at(bmi, 0)? as usize;
    if size == 12 {
        let bpp = u32::from(u16_at(bmi, 10)?);
        let n = if bpp <= 8 { 1usize << bpp } else { 0 };
        return Some((12, n * 3));
    }
    if size < 40 {
        return None;
    }
    let bpp = u32::from(u16_at(bmi, 14)?);
    let compression = u32_at(bmi, 16)?;
    let used = u32_at(bmi, 32)? as usize;
    let n = if bpp <= 8 {
        if used == 0 {
            1usize << bpp
        } else {
            used.min(1 << bpp)
        }
    } else {
        used.min(256)
    };
    // BI_BITFIELDS keeps three masks after a 40-byte header.
    let masks = if size == 40 && compression == 3 {
        12
    } else {
        0
    };
    Some((size + masks, n * 4))
}

/// Decodes a DIB given as its info block (header and colour table) and its pixel bytes.
/// BI_RGB at 1, 4, 8, 16, 24 and 32 bits and BI_BITFIELDS are decoded to PNG; embedded JPEG
/// and PNG pass through. `None` for run-length encodings, bad sizes and anything over
/// `max_pixels`. A cut-off pixel block draws the rows that are there.
pub(crate) fn decode(bmi: &[u8], bits: &[u8], max_pixels: u64, use_alpha: bool) -> Option<Picture> {
    let size = u32_at(bmi, 0)? as usize;
    let core = size == 12;
    let (w, h_raw, bpp, compression) = if core {
        (
            i64::from(u16_at(bmi, 4)?),
            i64::from(u16_at(bmi, 6)?),
            u32::from(u16_at(bmi, 10)?),
            0,
        )
    } else {
        (
            i64::from(u32_at(bmi, 4)? as i32),
            i64::from(u32_at(bmi, 8)? as i32),
            u32::from(u16_at(bmi, 14)?),
            u32_at(bmi, 16)?,
        )
    };
    let top_down = h_raw < 0;
    let h = h_raw.abs();
    if w <= 0 || h <= 0 || w > 32_767 || h > 32_767 || (w * h) as u64 > max_pixels {
        return None;
    }
    let (w, h) = (w as usize, h as usize);
    match compression {
        4 => return Some(passthrough(bits, "image/jpeg", w, h)),
        5 => return Some(passthrough(bits, "image/png", w, h)),
        0 | 3 => {}
        _ => return None,
    }
    if !matches!(bpp, 1 | 4 | 8 | 16 | 24 | 32) {
        return None;
    }
    let (head, colors) = header_sizes(bmi)?;
    let table = bmi.get(head.min(bmi.len())..).unwrap_or(&[]);
    let entry = if core { 3 } else { 4 };
    let palette = |i: usize| -> [u8; 3] {
        let at = i * entry;
        if at >= colors {
            return [0, 0, 0];
        }
        table
            .get(at..at + 3)
            .map_or([0, 0, 0], |p| [p[2], p[1], p[0]])
    };
    let masks = if compression == 3 {
        [
            u32_at(bmi, 40)?,
            u32_at(bmi, 44)?,
            u32_at(bmi, 48)?,
            if size >= 56 { u32_at(bmi, 52)? } else { 0 },
        ]
    } else if bpp == 16 {
        [0x7C00, 0x03E0, 0x001F, 0]
    } else {
        [0x00FF_0000, 0x0000_FF00, 0x0000_00FF, 0]
    };
    let stride = (w * bpp as usize).div_ceil(32) * 4;
    let mut pm = sk::Pixmap::new(w as u32, h as u32)?;
    let out = pm.data_mut();
    for y in 0..h {
        let src_y = if top_down { y } else { h - 1 - y };
        let Some(row) = bits.get(src_y * stride..) else {
            continue;
        };
        for x in 0..w {
            let (rgb, a) = match bpp {
                1 => {
                    let b = *row.get(x / 8).unwrap_or(&0);
                    (palette(usize::from((b >> (7 - x % 8)) & 1)), 255)
                }
                4 => {
                    let b = *row.get(x / 2).unwrap_or(&0);
                    let i = if x % 2 == 0 { b >> 4 } else { b & 15 };
                    (palette(usize::from(i)), 255)
                }
                8 => (palette(usize::from(*row.get(x).unwrap_or(&0))), 255),
                16 => (
                    masked(u32::from(u16_at(row, x * 2).unwrap_or(0)), &masks),
                    255,
                ),
                24 => {
                    let p = row.get(x * 3..x * 3 + 3).unwrap_or(&[0, 0, 0]);
                    ([p[2], p[1], p[0]], 255)
                }
                _ => {
                    let v = u32_at(row, x * 4).unwrap_or(0);
                    let a = if masks[3] != 0 {
                        scale_mask(v, masks[3])
                    } else if use_alpha {
                        (v >> 24) as u8
                    } else {
                        255
                    };
                    (masked(v, &masks), a)
                }
            };
            let o = (y * w + x) * 4;
            // Premultiplied RGBA.
            let m = |c: u8| ((u16::from(c) * u16::from(a) + 127) / 255) as u8;
            out[o] = m(rgb[0]);
            out[o + 1] = m(rgb[1]);
            out[o + 2] = m(rgb[2]);
            out[o + 3] = a;
        }
    }
    Some(Picture {
        mime: "image/png",
        data: pm.encode_png().ok()?,
        width: w as u32,
        height: h as u32,
    })
}

fn passthrough(bits: &[u8], mime: &'static str, w: usize, h: usize) -> Picture {
    Picture {
        mime,
        data: bits.to_vec(),
        width: w as u32,
        height: h as u32,
    }
}

/// One channel of `v` under `mask`, scaled to 8 bits.
fn scale_mask(v: u32, mask: u32) -> u8 {
    if mask == 0 {
        return 0;
    }
    let max = mask >> mask.trailing_zeros();
    let c = (v & mask) >> mask.trailing_zeros();
    ((u64::from(c) * 255 + u64::from(max) / 2) / u64::from(max.max(1))) as u8
}

fn masked(v: u32, masks: &[u32; 4]) -> [u8; 3] {
    [
        scale_mask(v, masks[0]),
        scale_mask(v, masks[1]),
        scale_mask(v, masks[2]),
    ]
}
