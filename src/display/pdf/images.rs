//! Image XObjects: PNG decoded to 8-bit RGB samples (Flate-compressed, alpha as a soft mask);
//! baseline or progressive JPEG with one or three components embedded as is (`DCTDecode`, never
//! re-encoded); CMYK and other JPEGs decoded to RGB samples.

use lopdf::{dictionary, Document, ObjectId, Stream};

/// Largest image decoded, in pixels (a hostile header cannot make the writer allocate more).
const MAX_DECODED_PIXELS: u64 = 40_000_000;

/// An image ready for the PDF.
pub(super) enum PdfImage {
    /// Decoded 8-bit RGB samples and an optional 8-bit alpha mask.
    Samples {
        width: u32,
        height: u32,
        rgb: Vec<u8>,
        alpha: Option<Vec<u8>>,
    },
    /// A JPEG stream embedded unchanged.
    Dct {
        width: u32,
        height: u32,
        gray: bool,
        data: Vec<u8>,
    },
}

pub(super) fn decode_image(mime: &str, data: &[u8]) -> Option<PdfImage> {
    match mime {
        "image/png" => decode_png(data),
        "image/jpeg" | "image/jpg" => jpeg(data),
        _ => None,
    }
}

fn decode_png(data: &[u8]) -> Option<PdfImage> {
    let pm = tiny_skia::Pixmap::decode_png(data).ok()?;
    let mut rgb = Vec::with_capacity(pm.pixels().len() * 3);
    let mut alpha = Vec::with_capacity(pm.pixels().len());
    for p in pm.pixels() {
        let c = p.demultiply();
        rgb.extend_from_slice(&[c.red(), c.green(), c.blue()]);
        alpha.push(c.alpha());
    }
    let alpha = alpha.iter().any(|a| *a < 255).then_some(alpha);
    Some(PdfImage::Samples {
        width: pm.width(),
        height: pm.height(),
        rgb,
        alpha,
    })
}

/// Size and component count from the first start-of-frame marker of a JPEG.
pub(crate) fn jpeg_frame(data: &[u8]) -> Option<(u32, u32, u8)> {
    if !data.starts_with(&[0xFF, 0xD8]) {
        return None;
    }
    let mut i = 2usize;
    while i + 4 <= data.len() {
        if data[i] != 0xFF {
            return None;
        }
        let marker = data[i + 1];
        if marker == 0xFF {
            i += 1;
            continue;
        }
        if marker == 0x01 || (0xD0..=0xD7).contains(&marker) {
            i += 2;
            continue;
        }
        let len = u16::from_be_bytes([data[i + 2], data[i + 3]]) as usize;
        if len < 2 {
            return None;
        }
        let sof = matches!(marker, 0xC0..=0xCF) && !matches!(marker, 0xC4 | 0xC8 | 0xCC);
        if sof {
            let seg = data.get(i + 4..i + 2 + len)?;
            if seg.len() < 6 {
                return None;
            }
            let h = u16::from_be_bytes([seg[1], seg[2]]) as u32;
            let w = u16::from_be_bytes([seg[3], seg[4]]) as u32;
            return (w > 0 && h > 0).then_some((w, h, seg[5]));
        }
        if marker == 0xDA {
            return None;
        }
        i += 2 + len;
    }
    None
}

fn jpeg(data: &[u8]) -> Option<PdfImage> {
    let (width, height, components) = jpeg_frame(data)?;
    if u64::from(width) * u64::from(height) > MAX_DECODED_PIXELS {
        return None;
    }
    // The decoder must accept it, or a viewer would show a broken image.
    let dec = image::codecs::jpeg::JpegDecoder::new(std::io::Cursor::new(data)).ok()?;
    if matches!(components, 1 | 3) {
        use image::ImageDecoder;
        let (w, h) = dec.dimensions();
        if (w, h) != (width, height) {
            return None;
        }
        return Some(PdfImage::Dct {
            width,
            height,
            gray: components == 1,
            data: data.to_vec(),
        });
    }
    // CMYK (Adobe inverted or not) and anything unusual: decoded to RGB.
    let img = image::DynamicImage::from_decoder(dec).ok()?.to_rgb8();
    Some(PdfImage::Samples {
        width: img.width(),
        height: img.height(),
        rgb: img.into_raw(),
        alpha: None,
    })
}

/// Writes `img` as an image XObject; its id.
pub(super) fn write_image(doc: &mut Document, img: PdfImage) -> ObjectId {
    match img {
        PdfImage::Samples {
            width,
            height,
            rgb,
            alpha,
        } => {
            let smask = alpha.map(|a| {
                doc.add_object(super::compressed(
                    dictionary! {
                        "Type" => "XObject", "Subtype" => "Image",
                        "Width" => width as i64, "Height" => height as i64,
                        "ColorSpace" => "DeviceGray", "BitsPerComponent" => 8,
                    },
                    a,
                ))
            });
            let mut dict = dictionary! {
                "Type" => "XObject", "Subtype" => "Image",
                "Width" => width as i64, "Height" => height as i64,
                "ColorSpace" => "DeviceRGB", "BitsPerComponent" => 8, "Interpolate" => true,
            };
            if let Some(id) = smask {
                dict.set("SMask", id);
            }
            doc.add_object(super::compressed(dict, rgb))
        }
        PdfImage::Dct {
            width,
            height,
            gray,
            data,
        } => {
            let dict = dictionary! {
                "Type" => "XObject", "Subtype" => "Image",
                "Width" => width as i64, "Height" => height as i64,
                "ColorSpace" => if gray { "DeviceGray" } else { "DeviceRGB" },
                "BitsPerComponent" => 8, "Interpolate" => true,
                "Filter" => "DCTDecode",
            };
            // Already compressed: never Flate on top.
            let mut s = Stream::new(dict, data);
            s.allows_compression = false;
            doc.add_object(s)
        }
    }
}
