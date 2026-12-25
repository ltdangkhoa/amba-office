//! Pictures: media parts de-duplicated by content hash, picture shapes, filling a picture
//! placeholder and replacing the image of an existing picture (geometry kept).

use crate::verifier::xml::{El, Node};
use sha2::{Digest, Sha256};

use super::shapes;
use super::{Deck, EResult};
use crate::opc::relative_target;

/// Largest image an op may add (25 MiB).
pub const MAX_IMAGE_BYTES: usize = 25 * 1024 * 1024;

/// Image format from magic bytes: (extension, content type).
pub fn sniff(bytes: &[u8]) -> Option<(&'static str, &'static str)> {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        Some(("png", "image/png"))
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some(("jpeg", "image/jpeg"))
    } else if bytes.starts_with(b"GIF8") {
        Some(("gif", "image/gif"))
    } else if bytes.starts_with(b"BM") {
        Some(("bmp", "image/bmp"))
    } else if bytes.starts_with(&[0x49, 0x49, 0x2A, 0]) || bytes.starts_with(&[0x4D, 0x4D, 0, 0x2A])
    {
        Some(("tiff", "image/tiff"))
    } else {
        None
    }
}

/// Pixel size of PNG / JPEG / GIF images (for the aspect ratio of new pictures).
pub fn pixel_size(b: &[u8]) -> Option<(u32, u32)> {
    let be32 = |i: usize| {
        b.get(i..i + 4)
            .map(|s| u32::from_be_bytes([s[0], s[1], s[2], s[3]]))
    };
    let be16 = |i: usize| {
        b.get(i..i + 2)
            .map(|s| u16::from_be_bytes([s[0], s[1]]) as u32)
    };
    if b.starts_with(&[0x89, b'P', b'N', b'G']) {
        return Some((be32(16)?, be32(20)?));
    }
    if b.starts_with(b"GIF8") {
        let le = |i: usize| {
            b.get(i..i + 2)
                .map(|s| u16::from_le_bytes([s[0], s[1]]) as u32)
        };
        return Some((le(6)?, le(8)?));
    }
    if b.starts_with(&[0xFF, 0xD8]) {
        let mut i = 2;
        while i + 9 < b.len() {
            if b[i] != 0xFF {
                i += 1;
                continue;
            }
            let m = b[i + 1];
            if matches!(m, 0xC0..=0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF) {
                return Some((be16(i + 7)?, be16(i + 5)?));
            }
            i += 2 + be16(i + 2)? as usize;
        }
    }
    None
}

/// Fits an image of `px` pixels into the box, centred, keeping the aspect ratio.
pub fn fit(px: Option<(u32, u32)>, geom: (i64, i64, i64, i64)) -> (i64, i64, i64, i64) {
    let (x, y, cx, cy) = geom;
    let Some((w, h)) = px.filter(|(w, h)| *w > 0 && *h > 0) else {
        return geom;
    };
    let ratio = w as f64 / h as f64;
    let (nw, nh) = if cx as f64 / cy.max(1) as f64 > ratio {
        ((cy as f64 * ratio) as i64, cy)
    } else {
        (cx, (cx as f64 / ratio) as i64)
    };
    (x + (cx - nw) / 2, y + (cy - nh) / 2, nw, nh)
}

impl Deck {
    /// Media part holding `bytes`: an existing one with the same content, or a new part.
    pub fn media_part(&mut self, bytes: &[u8]) -> EResult<(String, bool)> {
        if bytes.len() > MAX_IMAGE_BYTES {
            return Err(format!(
                "images are limited to {} MB",
                MAX_IMAGE_BYTES / 1024 / 1024
            ));
        }
        let (ext, ct) =
            sniff(bytes).ok_or("unsupported image format (use PNG, JPEG, GIF, BMP or TIFF)")?;
        let want = Sha256::digest(bytes);
        let names: Vec<String> = self
            .part_names()
            .into_iter()
            .filter(|n| n.starts_with("ppt/media/"))
            .collect();
        for n in names {
            if self
                .read_raw(&n)
                .map(|b| Sha256::digest(&b) == want)
                .unwrap_or(false)
            {
                return Ok((n, false));
            }
        }
        let (_, part) = self.next_part("ppt/media/image", &format!(".{ext}"));
        self.put_raw(&part, bytes.to_vec());
        self.ensure_default_content_type(ext, ct)?;
        Ok((part, true))
    }

    /// Relationship from `slide_part` to an image (reused when one already points there).
    pub fn image_rel(&mut self, slide_part: &str, media: &str) -> EResult<String> {
        if let Some(r) = self
            .rels_of(slide_part)?
            .into_iter()
            .find(|r| r.kind == "image" && r.target == media)
        {
            return Ok(r.id);
        }
        self.add_rel(slide_part, "image", &relative_target(slide_part, media))
    }
}

fn blip_fill(r_prefix: &str, rid: &str) -> El {
    El::new("p:blipFill")
        .with_child(El::new("a:blip").with_attr(&format!("{r_prefix}:embed"), rid))
        .with_child(El::new("a:stretch").with_child(El::new("a:fillRect")))
}

/// A new picture shape.
pub fn picture(
    id: u32,
    name: &str,
    descr: &str,
    r_prefix: &str,
    rid: &str,
    geom: (i64, i64, i64, i64),
) -> El {
    let (x, y, cx, cy) = geom;
    let mut c = El::new("p:cNvPr")
        .with_attr("id", &id.to_string())
        .with_attr("name", name);
    if !descr.is_empty() {
        c.set("descr", descr);
    }
    El::new("p:pic")
        .with_child(
            El::new("p:nvPicPr")
                .with_child(c)
                .with_child(
                    El::new("p:cNvPicPr")
                        .with_child(El::new("a:picLocks").with_attr("noChangeAspect", "1")),
                )
                .with_child(El::new("p:nvPr")),
        )
        .with_child(blip_fill(r_prefix, rid))
        .with_child(
            El::new("p:spPr")
                .with_child(
                    El::new("a:xfrm")
                        .with_child(
                            El::new("a:off")
                                .with_attr("x", &x.to_string())
                                .with_attr("y", &y.to_string()),
                        )
                        .with_child(
                            El::new("a:ext")
                                .with_attr("cx", &cx.to_string())
                                .with_attr("cy", &cy.to_string()),
                        ),
                )
                .with_child(
                    El::new("a:prstGeom")
                        .with_attr("prst", "rect")
                        .with_child(El::new("a:avLst")),
                ),
        )
}

/// Points an existing picture at another image, or turns a picture placeholder (`p:sp`)
/// into a picture that keeps the placeholder link (so it inherits the layout's frame).
pub fn set_image(shape: &mut El, r_prefix: &str, rid: &str) -> EResult<()> {
    match shape.local() {
        "pic" => {
            let blip = shape
                .child_mut("blipFill")
                .and_then(|b| b.child_mut("blip"))
                .ok_or("picture without an image fill")?;
            let key = blip
                .attrs
                .iter()
                .find(|(k, _)| k.ends_with(":embed"))
                .map(|(k, _)| k.clone())
                .unwrap_or_else(|| format!("{r_prefix}:embed"));
            blip.set(&key, rid);
            Ok(())
        }
        "sp" if shapes::placeholder(shape).is_some() => {
            let nv = shape
                .child("nvSpPr")
                .ok_or("placeholder without properties")?;
            let mut c = nv
                .child("cNvPr")
                .cloned()
                .unwrap_or_else(|| El::new("p:cNvPr"));
            c.children.clear();
            let nvpr = nv
                .child("nvPr")
                .cloned()
                .unwrap_or_else(|| El::new("p:nvPr"));
            let sppr = shape
                .child("spPr")
                .cloned()
                .unwrap_or_else(|| El::new("p:spPr"));
            *shape = El::new("p:pic")
                .with_child(
                    El::new("p:nvPicPr")
                        .with_child(c)
                        .with_child(
                            El::new("p:cNvPicPr").with_child(
                                El::new("a:picLocks")
                                    .with_attr("noGrp", "1")
                                    .with_attr("noChangeAspect", "1"),
                            ),
                        )
                        .with_child(nvpr),
                )
                .with_child(blip_fill(r_prefix, rid))
                .with_child(sppr);
            Ok(())
        }
        _ => Err("this shape is not a picture or a picture placeholder".into()),
    }
}

/// Puts a picture into `g` (crop dropped: the new image shows whole).
pub fn place_fitted(shape: &mut El, g: (i64, i64, i64, i64)) {
    if let Some(b) = shape.child_mut("blipFill") {
        b.children
            .retain(|n| !matches!(n, Node::El(c) if c.local() == "srcRect"));
    }
    super::layout::set_frame(shape, g);
}

/// Every relationship id an element refers to (attributes in the relationships
/// namespace bound to `r_prefix`: `r:id`, `r:embed`, `r:link`, …). A link that only has an action,
/// such as playing a film or showing the next slide, has an empty `r:id` and refers to nothing;
/// anywhere else an empty id is a broken reference and is among them.
pub fn referenced_rids(e: &El, r_prefix: &str, out: &mut Vec<String>) {
    let want = format!("{r_prefix}:");
    let link = matches!(e.local(), "hlinkClick" | "hlinkHover" | "hlinkMouseOver");
    for (k, v) in &e.attrs {
        if k.starts_with(&want) && !(link && v.is_empty() && k[want.len()..] == *"id") {
            out.push(v.clone());
        }
    }
    for c in &e.children {
        if let Node::El(x) = c {
            referenced_rids(x, r_prefix, out);
        }
    }
}
