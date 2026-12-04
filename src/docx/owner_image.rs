//! Pictures from the Word page view (W3 of M122): the owner inserts an inline picture at a
//! paragraph and character offset, resizes one, or removes one.
//!
//! Insert: the picture (`w:drawing/wp:inline`, `pic:pic`, `a:blip r:embed`) always has its own
//! paragraph, so the text around it stays editable: at the end of a paragraph the picture's
//! paragraph goes after it, at the start before it, in the middle the paragraph is split
//! ([`super::para_split`]) with the picture's paragraph between the halves, and an empty
//! paragraph just receives it. The picture's paragraph copies the source's properties without
//! its list, section break and mark properties, and is centred only if the source was. When no
//! paragraph follows the picture an empty one is added for the caret. The media
//! part `word/media/imageN.ext`, the image relationship of the main part and the extension's
//! content-type `Default` are added (an identical image already in the package is reused).
//! The size is the image's pixel size at 96 dpi, capped at the text width of the last section
//! with the ratio kept. Only PNG, JPEG and GIF up to [`MAX_IMAGE_BYTES`] are taken. The
//! paragraph may already hold pictures (they have no text), but is checked like every light
//! edit otherwise (tracked changes, fields, notes, content controls and a cut inside a
//! hyperlink are refused).
//!
//! Resize: `wp:extent` and the picture's `a:ext` of the inline picture `index` of the paragraph
//! (document order, floating pictures not counted) get the new width, and the height by the
//! ratio the picture has. Remove: the picture's `w:drawing` (and its run when nothing else is
//! in it) goes; its media part stays, as Word keeps unused media until it is saved again.
//!
//! Every other part of the file stays byte for byte as it was.

use std::sync::Arc;

use crate::verifier::xml::{El, Node};

use super::media::{max_width, picture_run, picture_size};
use super::ops::DocScope;
use super::owner_format::Formatted;
use super::para_edit::{boundaries, inspect, paragraph_path, LayoutText, ParaError, ParaRefusal};
use super::para_split::{at_mut, cut_index};
use super::Document;
use crate::edit_docx::DocEdited;
use crate::pptx::media::sniff;

/// Largest picture the page view inserts (bytes).
pub const MAX_IMAGE_BYTES: usize = 20 * 1024 * 1024;
/// EMU per point.
const EMU_PT: f64 = 12_700.0;
/// Smallest width a picture is resized to (EMU, 8 px at 96 dpi).
const MIN_WIDTH: i64 = 8 * 9_525;

/// An inserted picture: the package, the picture's paragraph (layout index) and where the
/// caret goes (the paragraph after the picture, offset 0).
pub struct ImageInserted {
    pub edited: DocEdited,
    /// Position among the paragraph's inline pictures (always 0: a picture has its own paragraph).
    pub index: u32,
    /// Layout index of the paragraph holding the picture.
    pub paragraph: u32,
    /// Layout index of the paragraph the caret goes to.
    pub caret_paragraph: u32,
}

/// The picture's paragraph: the source paragraph's properties without its list, section break,
/// mark properties and change record, centred only when the source was.
fn picture_paragraph(source: &El, run: El) -> El {
    let mut p = El::new("w:p");
    if let Some(src) = source.child("pPr") {
        let mut ppr = src.clone();
        ppr.children.retain(|n| match n {
            Node::El(e) => match e.local() {
                "numPr" | "sectPr" | "rPr" | "pPrChange" => false,
                "jc" => super::attr(e, "val") == Some("center"),
                _ => true,
            },
            _ => true,
        });
        if ppr.els().next().is_some() {
            p.children.push(Node::El(ppr));
        }
    }
    p.children.push(Node::El(run));
    p
}

/// An empty paragraph with the properties of `picture_para` (where the caret lands when no
/// paragraph follows the picture).
fn empty_after(picture_para: &El) -> El {
    let mut p = El::new("w:p");
    if let Some(ppr) = picture_para.child("pPr") {
        p.children.push(Node::El(ppr.clone()));
    }
    p
}

/// Whether the element after the paragraph at `path` is a paragraph.
fn next_is_para(doc: &mut Document, path: &[usize]) -> Result<bool, ParaError> {
    if path.len() == 1 {
        let i = path[0] + 1;
        return Ok(i < doc.content_blocks()? && doc.block(i)?.local() == "p");
    }
    let block = doc.block_mut(path[0])?;
    let parent = at_mut(block, &path[1..path.len() - 1])?;
    let last = *path.last().expect("path");
    Ok(parent.els().nth(last + 1).is_some_and(|e| e.local() == "p"))
}

/// Puts `el` right before (`after` false) or after the paragraph at `path`.
fn insert_sibling(
    doc: &mut Document,
    path: &[usize],
    after: bool,
    el: El,
) -> Result<(), ParaError> {
    if path.len() == 1 {
        doc.insert_block(path[0] + usize::from(after), el)?;
        return Ok(());
    }
    let block = doc.block_mut(path[0])?;
    let parent = at_mut(block, &path[1..path.len() - 1])?;
    let last = *path.last().expect("path");
    let ci =
        crate::opc::el_index(parent, last + usize::from(after)).unwrap_or(parent.children.len());
    parent.children.insert(ci, Node::El(el));
    Ok(())
}

fn image_ext(bytes: &[u8]) -> Result<&'static str, ParaError> {
    if bytes.len() > MAX_IMAGE_BYTES {
        return Err(ParaError::Failed(format!(
            "pictures are limited to {} MB",
            MAX_IMAGE_BYTES / 1024 / 1024
        )));
    }
    match sniff(bytes) {
        Some((ext @ ("png" | "jpeg" | "gif"), _)) => Ok(ext),
        _ => Err(ParaError::Failed(
            "unsupported image format (use PNG, JPEG or GIF)".into(),
        )),
    }
}

/// The paragraph at `index` must read as `expected`; paragraphs holding pictures are fine.
fn check_para(p: &El, expected: &str) -> Result<(), ParaError> {
    match inspect(p, expected) {
        Ok(_) => Ok(()),
        Err(ParaRefusal::Object) if LayoutText::of(p).text == expected => Ok(()),
        Err(ParaRefusal::Object) => Err(ParaRefusal::BadText.into()),
        Err(r) => Err(r.into()),
    }
}

fn count_inline(e: &El) -> usize {
    let mut n = 0;
    e.walk(&mut |x| {
        if x.local() == "inline" {
            n += 1;
        }
    });
    n
}

fn finish(
    mut doc: Document,
    blocks_before: usize,
    scope: DocScope,
    applied: String,
) -> Result<DocEdited, ParaError> {
    let blocks_after = doc.report_blocks()?;
    Ok(DocEdited {
        bytes: doc.save()?,
        untracked: None,
        scope,
        applied: vec![applied],
        blocks_before,
        blocks_after,
    })
}

/// Inserts `image` as an inline picture at character `at` (a grapheme boundary) of body
/// paragraph `index`, which the viewer read as `expected`.
pub fn insert_image(
    input: &[u8],
    index: u32,
    expected: &str,
    at: usize,
    image: &[u8],
) -> Result<ImageInserted, ParaError> {
    let ext = image_ext(image)?;
    if !boundaries(expected).contains(&at) {
        return Err(ParaRefusal::BadText.into());
    }
    let mut doc = Document::open(input.to_vec())?;
    let blocks_before = doc.report_blocks()?;
    let path = paragraph_path(&mut doc, index)?;
    let sect = doc.main_final_sect()?;
    let width = super::build::text_width(sect.as_ref());
    let (cx, cy) = picture_size(image, max_width(width), None)?;
    let key = format!("image.{ext}");
    let run = picture_run(&key, cx, cy, "");
    let block = doc.block_mut(path[0])?;
    let p = at_mut(block, &path[1..])?;
    check_para(p, expected)?;
    let len = expected.chars().count();
    let next_para = next_is_para(&mut doc, &path)?;
    let (paragraph, caret_paragraph);
    if len == 0 {
        // An empty paragraph just receives the picture.
        let block = doc.block_mut(path[0])?;
        let p = at_mut(block, &path[1..])?;
        let cut = cut_index(p, 0, LayoutText::of(p).run_len)?;
        p.children.insert(cut, Node::El(run));
        if !next_para {
            let empty = empty_after(&picture_paragraph(p, El::new("w:r")));
            insert_sibling(&mut doc, &path, true, empty)?;
        }
        (paragraph, caret_paragraph) = (index, index + 1);
    } else if at == 0 {
        let block = doc.block_mut(path[0])?;
        let p = at_mut(block, &path[1..])?;
        let pic = picture_paragraph(p, run);
        insert_sibling(&mut doc, &path, false, pic)?;
        (paragraph, caret_paragraph) = (index, index + 1);
    } else {
        if at < len {
            super::para_split::split_in(&mut doc, index, expected, at)?;
        }
        let block = doc.block_mut(path[0])?;
        let p = at_mut(block, &path[1..])?;
        let pic = picture_paragraph(p, run);
        let empty = (at == len && !next_para).then(|| empty_after(&pic));
        insert_sibling(&mut doc, &path, true, pic)?;
        if let Some(e) = empty {
            let mut after = path.clone();
            *after.last_mut().expect("path") += 1;
            insert_sibling(&mut doc, &after, true, e)?;
        }
        (paragraph, caret_paragraph) = (index + 1, index + 2);
    }
    doc.media = Arc::new(vec![(key, image.to_vec())]);
    let mut scope = doc.declared_scope();
    doc.resolve_pending(&mut scope)?;
    let edited = finish(
        doc,
        blocks_before,
        scope,
        format!("inserted a picture in paragraph {}", index + 1),
    )?;
    Ok(ImageInserted {
        edited,
        index: 0,
        paragraph,
        caret_paragraph,
    })
}

/// Runs `f` on inline picture `n` of `p` (document order).
fn with_inline<R>(p: &mut El, n: usize, f: impl FnOnce(&mut El) -> R) -> Option<R> {
    let mut seen = 0usize;
    let mut f = Some(f);
    let mut out = None;
    p.walk_mut(&mut |e| {
        if e.local() == "inline" {
            if seen == n {
                if let Some(f) = f.take() {
                    out = Some(f(e));
                }
            }
            seen += 1;
        }
    });
    out
}

fn num(e: &El, k: &str) -> Option<i64> {
    e.get(k).and_then(|v| v.parse::<i64>().ok())
}

/// Sets the size of inline picture `n` of `p` to `width` EMU wide, the ratio kept.
fn set_width(p: &mut El, n: usize, width: i64) -> Result<(), ParaError> {
    with_inline(p, n, |inline| {
        let (ow, oh) = {
            let ext = inline
                .child("extent")
                .ok_or(ParaRefusal::Unsupported("image-no-extent"))?;
            (num(ext, "cx").unwrap_or(0), num(ext, "cy").unwrap_or(0))
        };
        if ow <= 0 || oh <= 0 {
            return Err(ParaError::from(ParaRefusal::Unsupported("image-zero-size")));
        }
        let (cx, cy) = (width, (width as i128 * oh as i128 / ow as i128) as i64);
        if (cx, cy) == (ow, oh) {
            return Err(ParaRefusal::NoChange.into());
        }
        let (sx, sy) = (cx.to_string(), cy.to_string());
        if let Some(ext) = inline.child_mut("extent") {
            ext.set("cx", &sx);
            ext.set("cy", &sy);
        }
        inline.walk_mut(&mut |x| {
            if x.local() == "xfrm" {
                if let Some(ext) = x.child_mut("ext") {
                    ext.set("cx", &sx);
                    ext.set("cy", &sy);
                }
            }
        });
        Ok(())
    })
    .ok_or(ParaRefusal::NotFound)?
}

/// Resizes inline picture `pic` of body paragraph `index` (read as `expected`) to
/// `width_pt` points wide, the ratio kept, never wider than the text column.
pub fn resize_image(
    input: &[u8],
    index: u32,
    expected: &str,
    pic: u32,
    width_pt: f64,
) -> Result<Formatted, ParaError> {
    if !width_pt.is_finite() || width_pt <= 0.0 {
        return Err(ParaRefusal::BadText.into());
    }
    let mut doc = Document::open(input.to_vec())?;
    let blocks_before = doc.report_blocks()?;
    let path = paragraph_path(&mut doc, index)?;
    let sect = doc.main_final_sect()?;
    let cap = max_width(super::build::text_width(sect.as_ref()));
    let width = ((width_pt * EMU_PT) as i64).clamp(MIN_WIDTH, cap.max(MIN_WIDTH));
    let block = doc.block_mut(path[0])?;
    let p = at_mut(block, &path[1..])?;
    check_para(p, expected)?;
    set_width(p, pic as usize, width)?;
    let scope = doc.declared_scope();
    let edited = finish(
        doc,
        blocks_before,
        scope,
        format!("resized picture {} of paragraph {}", pic + 1, index + 1),
    )?;
    Ok(Formatted { edited })
}

/// Removes the `w:drawing` holding inline picture `*n` below `e` (counted down in `n`); true
/// when it was removed. A run left with nothing but its properties goes too.
fn remove_nth(e: &mut El, n: &mut usize) -> bool {
    let mut i = 0;
    while i < e.children.len() {
        let Node::El(c) = &mut e.children[i] else {
            i += 1;
            continue;
        };
        let name = c.local().to_string();
        match name.as_str() {
            "pPr" => {}
            "r" => {
                let have = count_inline(c);
                if *n < have {
                    let mut k = 0;
                    while k < c.children.len() {
                        let hit = matches!(&c.children[k], Node::El(d) if d.local() == "drawing" && count_inline(d) > 0);
                        if hit {
                            let Node::El(d) = &c.children[k] else {
                                unreachable!()
                            };
                            let here = count_inline(d);
                            if *n < here {
                                c.children.remove(k);
                                if !c.els().any(|x| x.local() != "rPr") {
                                    e.children.remove(i);
                                }
                                return true;
                            }
                            *n -= here;
                        }
                        k += 1;
                    }
                }
                *n -= have;
            }
            _ => {
                if remove_nth(c, n) {
                    return true;
                }
            }
        }
        i += 1;
    }
    false
}

/// Removes inline picture `pic` of body paragraph `index` (read as `expected`).
pub fn remove_image(
    input: &[u8],
    index: u32,
    expected: &str,
    pic: u32,
) -> Result<Formatted, ParaError> {
    let mut doc = Document::open(input.to_vec())?;
    let blocks_before = doc.report_blocks()?;
    let path = paragraph_path(&mut doc, index)?;
    let block = doc.block_mut(path[0])?;
    let p = at_mut(block, &path[1..])?;
    check_para(p, expected)?;
    let mut n = pic as usize;
    if !remove_nth(p, &mut n) {
        return Err(ParaRefusal::NotFound.into());
    }
    let scope = doc.declared_scope();
    let edited = finish(
        doc,
        blocks_before,
        scope,
        format!("removed picture {} of paragraph {}", pic + 1, index + 1),
    )?;
    Ok(Formatted { edited })
}

#[cfg(test)]
#[path = "owner_image_tests.rs"]
mod tests;
