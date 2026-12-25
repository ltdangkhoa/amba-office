//! Pictures and hyperlinks in new body content. The content builders have no
//! access to the package, so they write placeholders (`r:id` / `r:embed` values and
//! `wp:docPr` ids with a pending prefix); `Document::resolve_pending` then adds the media parts
//! (de-duplicated by content hash) and relationships once per batch and records them in the
//! declared scope. Pictures and links are supported in the body, and pictures in a focused
//! header or footer part (the relationship goes in that part's own `.rels`).

use crate::verifier::xml::El;
use sha2::{Digest, Sha256};

use super::ops::DocScope;
use super::Document;
use crate::opc::{relative_target, EResult, NS_REL};
use crate::pptx::media::{pixel_size, sniff, MAX_IMAGE_BYTES};

pub const NS_WP: &str = "http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing";
const NS_A: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
const NS_PIC: &str = "http://schemas.openxmlformats.org/drawingml/2006/picture";
const PENDING_LINK: &str = "amba-pending-link:";
const PENDING_MEDIA: &str = "amba-pending-media:";
const PENDING_ID: &str = "amba-pending-id";
/// EMU per centimetre / per pixel at 96 dpi; twips → EMU.
const EMU_CM: f64 = 360_000.0;
const EMU_PX: i64 = 9_525;
const EMU_TWIP: i64 = 635;

/// Hyperlink targets allowed in documents: web and mail addresses only. Returns the address to
/// write, without the characters a file cannot hold.
pub fn check_url(url: &str) -> EResult<String> {
    let url = crate::xml_chars::address(url);
    let u = url.trim();
    let low = u.to_ascii_lowercase();
    let ok_scheme = ["http://", "https://", "mailto:"]
        .iter()
        .any(|s| low.starts_with(s) && low.len() > s.len());
    if !ok_scheme || u.len() > 2048 || u.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(format!(
            "link '{u}' must be an http(s) or mailto address without spaces"
        ));
    }
    Ok(u.to_string())
}

/// The bytes of a listed media file (key = the path as the caller gave it, or its end).
pub fn find_media<'a>(media: &'a [(String, Vec<u8>)], key: &str) -> EResult<&'a [u8]> {
    let norm = key.trim_start_matches("./").replace('\\', "/");
    media
        .iter()
        .find(|(k, _)| *k == norm)
        .or_else(|| media.iter().find(|(k, _)| k.ends_with(&format!("/{norm}"))))
        .map(|(_, b)| b.as_slice())
        .ok_or_else(|| format!("image '{key}' is not listed in 'media' (list every image file the ops use in the top-level 'media' argument)"))
}

/// A hyperlink around `runs` (relationship added by `Document::resolve_pending`).
pub fn hyperlink(url: &str, runs: Vec<El>) -> El {
    let mut h = El::new("w:hyperlink")
        .with_attr("xmlns:r", NS_REL)
        .with_attr("r:id", &format!("{PENDING_LINK}{url}"))
        .with_attr("w:history", "1");
    for r in runs {
        h = h.with_child(r);
    }
    h
}

/// Size of a picture in EMU: `width_cm` when given, else its pixel size at 96 dpi, never
/// wider than the text column.
pub fn picture_size(bytes: &[u8], max_width: i64, width_cm: Option<f64>) -> EResult<(i64, i64)> {
    let (w, h) = pixel_size(bytes)
        .filter(|(w, h)| *w > 0 && *h > 0)
        .unwrap_or((640, 480));
    let natural = w as i64 * EMU_PX;
    let cx = match width_cm {
        Some(cm) if !(0.5..=60.0).contains(&cm) => {
            return Err(format!("picture width {cm} cm is out of range (0.5–60)"))
        }
        Some(cm) => (cm * EMU_CM) as i64,
        None => natural,
    }
    .min(max_width.max(EMU_PX));
    Ok((cx, cx * h as i64 / w as i64))
}

pub fn max_width(text_width_twips: i64) -> i64 {
    text_width_twips * EMU_TWIP
}

/// An inline picture run (image relationship and drawing id filled in later).
pub fn picture_run(key: &str, cx: i64, cy: i64, alt: &str) -> El {
    let name = key.rsplit(['/', '\\']).next().unwrap_or(key);
    let (sx, sy) = (cx.to_string(), cy.to_string());
    let pic = El::new("pic:pic")
        .with_attr("xmlns:pic", NS_PIC)
        .with_child(
            El::new("pic:nvPicPr")
                .with_child(
                    El::new("pic:cNvPr")
                        .with_attr("id", "0")
                        .with_attr("name", name),
                )
                .with_child(El::new("pic:cNvPicPr")),
        )
        .with_child(
            El::new("pic:blipFill")
                .with_child(
                    El::new("a:blip")
                        .with_attr("xmlns:r", NS_REL)
                        .with_attr("r:embed", &format!("{PENDING_MEDIA}{key}")),
                )
                .with_child(El::new("a:stretch").with_child(El::new("a:fillRect"))),
        )
        .with_child(
            El::new("pic:spPr")
                .with_child(
                    El::new("a:xfrm")
                        .with_child(El::new("a:off").with_attr("x", "0").with_attr("y", "0"))
                        .with_child(El::new("a:ext").with_attr("cx", &sx).with_attr("cy", &sy)),
                )
                .with_child(
                    El::new("a:prstGeom")
                        .with_attr("prst", "rect")
                        .with_child(El::new("a:avLst")),
                ),
        );
    let mut doc_pr = El::new("wp:docPr")
        .with_attr("id", PENDING_ID)
        .with_attr("name", name);
    if !alt.trim().is_empty() {
        doc_pr.set("descr", alt.trim());
    }
    let inline = El::new("wp:inline")
        .with_attr("xmlns:wp", NS_WP)
        .with_attr("distT", "0")
        .with_attr("distB", "0")
        .with_attr("distL", "0")
        .with_attr("distR", "0")
        .with_child(
            El::new("wp:extent")
                .with_attr("cx", &sx)
                .with_attr("cy", &sy),
        )
        .with_child(
            El::new("wp:effectExtent")
                .with_attr("l", "0")
                .with_attr("t", "0")
                .with_attr("r", "0")
                .with_attr("b", "0"),
        )
        .with_child(doc_pr)
        .with_child(
            El::new("wp:cNvGraphicFramePr").with_child(
                El::new("a:graphicFrameLocks")
                    .with_attr("xmlns:a", NS_A)
                    .with_attr("noChangeAspect", "1"),
            ),
        )
        .with_child(
            El::new("a:graphic").with_attr("xmlns:a", NS_A).with_child(
                El::new("a:graphicData")
                    .with_attr("uri", NS_PIC)
                    .with_child(pic),
            ),
        );
    El::new("w:r").with_child(El::new("w:drawing").with_child(inline))
}

fn pending_values(root: &El) -> Vec<String> {
    let mut v: Vec<String> = vec![];
    root.walk(&mut |e| {
        for (_, val) in &e.attrs {
            if (val.starts_with(PENDING_LINK) || val.starts_with(PENDING_MEDIA)) && !v.contains(val)
            {
                v.push(val.clone());
            }
        }
    });
    v
}

fn ns_prefix(root: &El, uri: &str) -> Option<String> {
    root.attrs
        .iter()
        .find(|(k, v)| k.starts_with("xmlns:") && v == uri)
        .map(|(k, _)| k[6..].to_string())
}

impl Document {
    /// Media part holding `bytes`: an existing one with the same content, or a new part.
    fn media_part(&mut self, bytes: &[u8]) -> EResult<(String, bool)> {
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
            .filter(|n| n.starts_with("word/media/"))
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
        let (_, part) = self.next_part("word/media/image", &format!(".{ext}"));
        self.put_raw(&part, bytes.to_vec());
        self.ensure_default_content_type(ext, ct)?;
        Ok((part, true))
    }

    /// Turns the placeholders new content left into media parts and relationships of the
    /// main document part.
    pub(crate) fn resolve_pending(&mut self, scope: &mut DocScope) -> EResult<()> {
        let main = self.main.clone();
        // The part new content went into: the focused header or footer, else the body's part.
        let home = self.focus_part().unwrap_or_else(|| main.clone());
        let stories: Vec<String> = scope
            .stories
            .iter()
            .chain(&scope.new_parts)
            .filter(|p| **p != home)
            .cloned()
            .collect();
        for part in stories {
            if self.has_part(&part)
                && part.ends_with(".xml")
                && !pending_values(&self.doc(&part)?.root).is_empty()
            {
                return Err("pictures and links are supported in the document body only, not in headers/footers".into());
            }
        }
        let pending = pending_values(&self.doc(&home)?.root);
        if pending.is_empty() {
            return Ok(());
        }
        if home != main && pending.iter().any(|p| p.starts_with(PENDING_LINK)) {
            return Err(
                "links are supported in the document body only, not in headers/footers".into(),
            );
        }
        if self.rev.is_some() && pending.iter().any(|p| p.starts_with(PENDING_LINK)) {
            return Err(
                "links cannot be added as tracked changes; run without track_changes".into(),
            );
        }
        if home != main {
            // The part's own relationships file is part of the edit.
            let rp = crate::verifier::package::rels_path(&home);
            if self.has_part(&rp) {
                scope.stories.insert(rp);
            } else {
                scope.new_parts.insert(rp);
            }
        }
        let rels = self.rels_of(&home)?;
        let mut map: Vec<(String, String)> = vec![];
        for p in pending {
            let rid = if let Some(url) = p.strip_prefix(PENDING_LINK) {
                scope.rel_targets.insert(url.to_string());
                match rels
                    .iter()
                    .find(|r| r.kind == "hyperlink" && r.external && r.target == url)
                {
                    Some(r) => r.id.clone(),
                    None => self.add_external_rel(&home, "hyperlink", url)?,
                }
            } else {
                let key = p.strip_prefix(PENDING_MEDIA).unwrap_or_default();
                let bytes = find_media(&self.media, key)?.to_vec();
                let (part, new) = self.media_part(&bytes)?;
                if new {
                    scope.new_parts.insert(part.clone());
                }
                if home == main {
                    scope.rel_targets.insert(part.clone());
                }
                match self
                    .rels_of(&home)?
                    .into_iter()
                    .find(|r| r.kind == "image" && !r.external && r.target == part)
                {
                    Some(r) => r.id,
                    None => self.add_rel(&home, "image", &relative_target(&home, &part))?,
                }
            };
            map.push((p, rid));
        }
        // Drawing ids continue after the highest one in the body and the story parts.
        let mut next = 0u64;
        let mut names = vec![main.clone()];
        names.extend(
            self.story_parts()?
                .into_iter()
                .map(|(_, p)| p)
                .filter(|p| self.has_part(p)),
        );
        for n in &names {
            self.doc(n)?.root.walk(&mut |e| {
                if e.local() == "docPr" {
                    if let Some(v) = e.get("id").and_then(|v| v.parse::<u64>().ok()) {
                        next = next.max(v);
                    }
                }
            });
        }
        let root = &mut self.doc(&home)?.root;
        let (rp, wp) = (ns_prefix(root, NS_REL), ns_prefix(root, NS_WP));
        root.walk_mut(&mut |e| {
            if e.local() == "docPr" && e.get("id") == Some(PENDING_ID) {
                next += 1;
                e.set("id", &next.to_string());
            }
            if e.local() == "inline" && wp.as_deref() == Some("wp") {
                e.remove("xmlns:wp");
            }
            let hit = e
                .attrs
                .iter()
                .position(|(k, v)| k.starts_with("r:") && map.iter().any(|(p, _)| p == v));
            let Some(i) = hit else { return };
            let rid = map
                .iter()
                .find(|(p, _)| *p == e.attrs[i].1)
                .map(|(_, r)| r.clone())
                .unwrap_or_default();
            e.attrs[i].1 = rid;
            if let Some(rp) = rp.as_deref() {
                let local = e.attrs[i].0[2..].to_string();
                e.attrs[i].0 = format!("{rp}:{local}");
                e.remove("xmlns:r");
            }
        });
        self.touch(&home);
        Ok(())
    }
}
