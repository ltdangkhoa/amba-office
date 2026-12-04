//! Picture bytes for the display lists. PNG is passed through; JPEG stays JPEG (the PDF
//! embeds it as is), scaled down and encoded again only when it is larger than 200 dpi at the
//! largest size the document shows it, so a camera photo does not make a page heavy. Other
//! types stay as they are (a canvas may decode them; raster output skips them).

use std::collections::BTreeMap;
use std::io::Cursor;

use crate::opc::Parts;

/// Image bytes by part: (media type, bytes).
pub(crate) type Images = BTreeMap<String, (String, Vec<u8>)>;

/// Largest JPEG decoded, in source pixels.
const MAX_SOURCE_PIXELS: u64 = 40_000_000;
/// Pixels per point of a transcoded picture at its displayed size (200 dpi).
const PX_PER_PT: f32 = 200.0 / 72.0;

pub(crate) fn mime_of(part: &str) -> &'static str {
    let ext = part.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" | "jpe" | "jfif" => "image/jpeg",
        "gif" => "image/gif",
        "bmp" => "image/bmp",
        "tif" | "tiff" => "image/tiff",
        "svg" => "image/svg+xml",
        "emf" => "image/emf",
        "wmf" => "image/wmf",
        _ => "application/octet-stream",
    }
}

/// Reads the pictures `used` (part and the largest size shown, in points).
pub(crate) fn load(parts: &mut Parts, used: &BTreeMap<String, (f32, f32)>) -> Images {
    let mut out = Images::new();
    for (part, (w, h)) in used {
        let Ok(bytes) = parts.read_raw(part) else {
            continue;
        };
        let mut mime = mime_of(part);
        if bytes.starts_with(b"\x89PNG") {
            mime = "image/png";
        } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
            mime = "image/jpeg";
        }
        let entry = if mime == "image/jpeg" {
            match jpeg_for_page(&bytes, *w, *h) {
                Some(jpeg) => (mime.to_string(), jpeg),
                None => (mime.to_string(), bytes),
            }
        } else {
            (mime.to_string(), bytes)
        };
        out.insert(part.clone(), entry);
    }
    out
}

/// A JPEG for the display list, at most `w`×`h` points at 200 dpi: the file itself when it is
/// not larger than that, otherwise scaled down and encoded again as JPEG (quality 90).
pub(crate) fn jpeg_for_page(data: &[u8], w: f32, h: f32) -> Option<Vec<u8>> {
    use image::ImageDecoder;
    let decoder = image::codecs::jpeg::JpegDecoder::new(Cursor::new(data)).ok()?;
    let (sw, sh) = decoder.dimensions();
    if sw == 0 || sh == 0 || u64::from(sw) * u64::from(sh) > MAX_SOURCE_PIXELS {
        return None;
    }
    let tw = ((w * PX_PER_PT).ceil() as u32).clamp(1, sw);
    let th = ((h * PX_PER_PT).ceil() as u32).clamp(1, sh);
    if tw >= sw && th >= sh {
        return Some(data.to_vec());
    }
    let img = image::DynamicImage::from_decoder(decoder).ok()?.to_rgb8();
    let img = image::imageops::resize(&img, tw, th, image::imageops::FilterType::Triangle);
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 90)
        .encode_image(&img)
        .ok()?;
    Some(out)
}

/// Media type of a metafile picture already played into a display list (`AMBD` bytes).
pub(crate) const LIST_MIME: &str = "application/x-amba-display-list";

/// Media type of a metafile that cannot be drawn; the bytes are the reason.
pub(crate) const FAILED_MIME: &str = "application/x-amba-metafile-failed";

/// Plays the EMF and WMF pictures into display lists (the layout has the fonts the text
/// records need); a metafile that cannot be drawn keeps its reason for the placeholder.
pub(crate) fn play_metafiles(images: &mut Images, fonts: &crate::text::FontLibrary) {
    use crate::metafile;
    for (mime, bytes) in images.values_mut() {
        if metafile::sniff(bytes).is_none() {
            continue;
        }
        match metafile::render(bytes, fonts, &metafile::Limits::default()) {
            Ok(r) => {
                *mime = LIST_MIME.to_string();
                *bytes = crate::display::encode(&r.list);
            }
            Err(e) => {
                *mime = FAILED_MIME.to_string();
                *bytes = e.to_string().into_bytes();
            }
        }
    }
}
