//! Encoding what an edit changed back into `.ppt` records: text atoms with their runs
//! (`TextCharsAtom`/`TextBytesAtom`, `StyleTextPropAtom`), a shape's `ClientAnchor` and its
//! rotation in the `FOPT`, and the records of a new text shape.
//!
//! Text is re-encoded from the edited paragraphs. Each run starts from the stored exception
//! of the original character at the same place (so fonts, tab stops and fields the edit does
//! not touch keep their bytes) and gets an explicit value only for the formatting the edit
//! changed: bold, italic, underline, size, colour, alignment, bullets, margins and level.

use super::exc::Exc;
use super::persist::rt;
use super::save::SaveError;
use super::text::{Span, TextBlock};
use super::twin::{Para, Run};
use crate::odraw::records::{types, Record};
use crate::odraw::write::record;

/// EMU per master unit (1/576 inch).
pub(super) const EMU_PER_MASTER: f64 = 914_400.0 / 576.0;

/// The refusal of a text edit whose text box has no text block the writer can find.
pub(super) const TEXT_BLOCK_MISSING: &str =
    "this text box keeps its text where the .ppt writer cannot find it; save a .pptx copy to edit it";

fn units(s: &str) -> usize {
    s.encode_utf16().count()
}

/// The span covering character `pos`, or the last one.
fn span_at<T>(spans: &[Span<T>], pos: usize) -> Option<&Span<T>> {
    let mut end = 0;
    for s in spans {
        end += s.len;
        if pos < end {
            return Some(s);
        }
    }
    spans.last()
}

/// The run of `p` covering character `off` (its end formatting past the last run).
fn run_at(p: &Para, off: usize) -> &Run {
    let mut end = 0;
    for r in &p.runs {
        end += units(&r.text);
        if off < end {
            return r;
        }
    }
    p.runs.last().unwrap_or(&p.end)
}

/// The character exception for a run of the edited text: the original's at the same place,
/// with what the edit changed made explicit. `relevel`: the paragraph changed level, so
/// inherited values may differ and every stated value is written.
fn char_exc(raw: &[u8], before: &Run, after: &Run, relevel: bool) -> Vec<u8> {
    let mut e = Exc::cf(raw);
    let changed = |a: Option<bool>, b: Option<bool>| a.is_some() && (relevel || a != b);
    if changed(after.bold, before.bold) {
        e.set_style(1, after.bold == Some(true));
    }
    if changed(after.italic, before.italic) {
        e.set_style(2, after.italic == Some(true));
    }
    if changed(after.underline, before.underline) {
        e.set_style(4, after.underline == Some(true));
    }
    if let Some(s) = after.size.filter(|s| relevel || Some(*s) != before.size) {
        e.set_size(s);
    }
    if let Some(c) = after.color.filter(|c| relevel || Some(*c) != before.color) {
        e.set_rgb(c);
    }
    e.encode()
}

fn para_exc(raw: &[u8], before: &Para, after: &Para) -> Vec<u8> {
    let mut e = Exc::pf(raw);
    let relevel = before.level != after.level;
    if let Some(a) = after.align.filter(|a| relevel || Some(*a) != before.align) {
        e.set_align(a);
    }
    if let Some(b) = after
        .bullet
        .filter(|b| relevel || Some(*b) != before.bullet)
    {
        e.set_bullet(b);
    }
    if let Some(c) = after
        .bullet_char
        .filter(|c| relevel || Some(*c) != before.bullet_char)
    {
        e.set_bullet_char(c);
    }
    if relevel || after.margins != before.margins {
        if let (Some(m), i) = after.margins {
            let mu = |v: i64| (v as f64 / EMU_PER_MASTER).round().clamp(0.0, 65535.0) as u16;
            e.set_margins(mu(m), mu(m + i.unwrap_or(0)));
        }
    }
    e.encode()
}

/// The text atoms (header, characters, runs) for the edited paragraphs `after` of a block
/// whose original is `orig` (converted as `before`). `header` is the original
/// `TextHeaderAtom`; `bytes` keeps Latin-1 storage when every character fits.
pub(super) fn text_atoms(
    orig: &TextBlock,
    header: &[u8],
    before: &[Para],
    after: &[Para],
    bytes: bool,
) -> Vec<u8> {
    let mut starts = vec![0usize];
    starts.extend(
        orig.text
            .iter()
            .enumerate()
            .filter(|(_, c)| **c == 0x0D)
            .map(|(i, _)| i + 1),
    );
    let empty = Para::default();
    let mut text: Vec<u16> = Vec::new();
    let (mut paras, mut chars) = (Vec::new(), Vec::new());
    for (j, p) in after.iter().enumerate() {
        let jo = j.min(before.len().saturating_sub(1));
        let b = before.get(jo).unwrap_or(&empty);
        let start = starts.get(jo).copied().unwrap_or(0);
        if j > 0 {
            text.push(0x0D);
        }
        let n = units(&p.text());
        let pf_raw = span_at(&orig.paras, start).map_or(&[][..], |s| &s.raw);
        paras.extend(((n + 1) as u32).to_le_bytes());
        paras.extend(p.level.min(4).to_le_bytes());
        paras.extend(para_exc(pf_raw, b, p));
        let relevel = b.level != p.level;
        let mut off = 0;
        let last = p.runs.len().saturating_sub(1);
        for (k, r) in p.runs.iter().enumerate() {
            let len = units(&r.text);
            text.extend(r.text.encode_utf16());
            let raw = span_at(&orig.chars, start + off).map_or(&[][..], |s| &s.raw);
            let len = len + usize::from(k == last);
            chars.extend((len as u32).to_le_bytes());
            chars.extend(char_exc(raw, run_at(b, off), r, relevel));
            off += units(&r.text);
        }
        if p.runs.is_empty() {
            let raw = span_at(&orig.chars, start).map_or(&[][..], |s| &s.raw);
            chars.extend(1u32.to_le_bytes());
            chars.extend(char_exc(raw, &b.end, &p.end, relevel));
        }
    }
    let mut out = header.to_vec();
    if bytes && text.iter().all(|&c| c <= 0xFF) {
        let latin: Vec<u8> = text.iter().map(|&c| c as u8).collect();
        out.extend(record(0, 0, rt::TEXT_BYTES, &latin));
    } else {
        let wide: Vec<u8> = text.iter().flat_map(|c| c.to_le_bytes()).collect();
        out.extend(record(0, 0, rt::TEXT_CHARS, &wide));
    }
    out.extend(record(0, 0, rt::STYLE_TEXT_PROP, &[paras, chars].concat()));
    out
}

/// `list` (a `ClientTextbox`'s children, or one `SlideListWithText` entry's text records)
/// with text block `block` replaced by `atoms`. When the characters changed, the spelling
/// and language runs (`TextSpecialInfoAtom`) and master runs (`MasterTextPropAtom`) are
/// dropped, as their ranges no longer fit; text with hyperlinks or bookmarks is refused.
pub(super) fn rewrite_block(
    list: &[Record<'_>],
    block: usize,
    atoms: &[u8],
    text_changed: bool,
) -> Result<Vec<u8>, SaveError> {
    let mut out = Vec::new();
    let mut at: Option<usize> = None;
    for r in list {
        if r.rec_type == rt::TEXT_HEADER {
            at = Some(at.map_or(0, |a| a + 1));
        }
        if at != Some(block) {
            out.extend_from_slice(r.raw);
            continue;
        }
        match r.rec_type {
            rt::TEXT_HEADER => out.extend_from_slice(atoms),
            rt::TEXT_CHARS | rt::TEXT_BYTES | rt::STYLE_TEXT_PROP => {}
            rt::TEXT_SPECIAL_INFO | rt::MASTER_TEXT_PROP if text_changed => {}
            rt::TX_INTERACTIVE_INFO | rt::TEXT_BOOKMARK if text_changed => {
                return Err(SaveError::new(
                    "ppt_text_unsupported",
                    "text with hyperlinks or bookmarks cannot be retyped in a .ppt yet",
                ))
            }
            _ => out.extend_from_slice(r.raw),
        }
    }
    if at.is_none_or(|a| a < block) {
        return Err(SaveError::new("ppt_text_unsupported", TEXT_BLOCK_MISSING));
    }
    Ok(out)
}

/// Master units from EMU.
fn mu(v: i64) -> i64 {
    (v as f64 / EMU_PER_MASTER).round() as i64
}

/// Whether a rotation (60000ths of a degree) stores the anchor with width and height
/// swapped ([MS-PPT]; see [`crate::odraw::to_dml::unrotated`]).
fn swapped(rot: i64) -> bool {
    let d = (rot as f64 / 60000.0).rem_euclid(360.0);
    (45.0..135.0).contains(&d) || (225.0..315.0).contains(&d)
}

/// A `ClientAnchor` record for the box `[x, y, w, h]` (EMU) at rotation `rot`, in the
/// stored format of `old` (8 bytes of i16 or 16 bytes of i32: top, left, right, bottom).
pub(super) fn anchor(old: &Record<'_>, rect: [i64; 4], rot: i64) -> Result<Vec<u8>, SaveError> {
    let [x, y, w, h] = rect;
    let [x, y, w, h] = if swapped(rot) {
        [x + (w - h) / 2, y + (h - w) / 2, h, w]
    } else {
        [x, y, w, h]
    };
    let v = [mu(y), mu(x), mu(x + w), mu(y + h)];
    let body: Vec<u8> = if old.body().len() >= 16 {
        v.iter().flat_map(|n| (*n as i32).to_le_bytes()).collect()
    } else {
        if v.iter().any(|n| i16::try_from(*n).is_err()) {
            return Err(SaveError::new(
                "ppt_shape_unsupported",
                "the shape moved outside the area a .ppt anchor can hold",
            ));
        }
        v.iter().flat_map(|n| (*n as i16).to_le_bytes()).collect()
    };
    Ok(record(old.ver, old.instance, old.rec_type, &body))
}

/// An `FOPT` record (`fopt`, or a new one) with the rotation property set to `rot`.
pub(super) fn fopt_rotation(fopt: Option<&Record<'_>>, rot: i64) -> Vec<u8> {
    let value = ((rot as f64 / 60000.0) * 65536.0).round() as i32 as u32;
    let (n, body) = fopt.map_or((0, &[][..]), |f| (f.instance as usize, f.body()));
    let split = (n * 6).min(body.len());
    let mut entries: Vec<[u8; 6]> = body[..split].as_chunks::<6>().0.to_vec();
    let rotation = crate::odraw::shape::pid::ROTATION;
    match entries
        .iter_mut()
        .find(|e| u16::from_le_bytes([e[0], e[1]]) & 0x3FFF == rotation)
    {
        Some(e) => e[2..6].copy_from_slice(&value.to_le_bytes()),
        None => {
            let mut e = [0u8; 6];
            e[..2].copy_from_slice(&rotation.to_le_bytes());
            e[2..].copy_from_slice(&value.to_le_bytes());
            let at = entries
                .iter()
                .position(|x| u16::from_le_bytes([x[0], x[1]]) & 0x3FFF > rotation)
                .unwrap_or(entries.len());
            entries.insert(at, e);
        }
    }
    let mut out: Vec<u8> = entries.concat();
    out.extend_from_slice(&body[split..]);
    record(3, entries.len() as u16, types::FOPT, &out)
}

/// `placementId` and `TextHeaderAtom.textType` of a pptx placeholder type on a slide.
fn placement(ph: &str) -> (u8, u32) {
    match ph {
        "title" => (13, 0),
        "ctrTitle" => (15, 6),
        "subTitle" => (16, 5),
        "obj" => (19, 1),
        "dt" => (7, 4),
        "sldNum" => (8, 4),
        "ftr" => (9, 4),
        _ => (14, 1),
    }
}

/// The `SpContainer` of a new text shape (a placeholder or a text box) on a new slide.
pub(super) fn text_shape(
    spid: u32,
    rect: [i64; 4],
    ph: Option<&(String, Option<u32>)>,
    paras: &[Para],
) -> Vec<u8> {
    let (kind, text_type) = ph.map_or((0, 4), |p| placement(&p.0));
    let placeholder = ph.map(|p| (kind, p.1.unwrap_or(0)));
    shape(spid, rect, placeholder, text_type, paras)
}

/// The `SpContainer` of a new placeholder on a notes page or the notes master: `kind` is its
/// `placementId` (slide image or notes body), `position` its index. The text is notes text.
pub(super) fn notes_shape(
    spid: u32,
    rect: [i64; 4],
    kind: u8,
    position: u32,
    paras: &[Para],
) -> Vec<u8> {
    shape(spid, rect, Some((kind, position)), 2, paras)
}

fn shape(
    spid: u32,
    rect: [i64; 4],
    ph: Option<(u8, u32)>,
    text_type: u32,
    paras: &[Para],
) -> Vec<u8> {
    let spt = if ph.is_some() { 1u16 } else { 202 };
    let mut fsp = spid.to_le_bytes().to_vec();
    fsp.extend(0xA00u32.to_le_bytes());
    let mut kids = vec![record(2, spt, types::FSP, &fsp)];
    let mut opt = Vec::new();
    for (id, v) in [(0x01BFu16, 0x0010_0000u32), (0x01FF, 0x0008_0000)] {
        opt.extend(id.to_le_bytes());
        opt.extend(v.to_le_bytes());
    }
    kids.push(record(3, 2, types::FOPT, &opt));
    let [x, y, w, h] = rect;
    let a: Vec<u8> = [mu(y), mu(x), mu(x + w), mu(y + h)]
        .iter()
        .flat_map(|v| (*v as i16).to_le_bytes())
        .collect();
    kids.push(record(0, 0, types::CLIENT_ANCHOR, &a));
    if let Some((kind, position)) = ph {
        let mut b = position.to_le_bytes().to_vec();
        b.extend([kind, 0, 0, 0]);
        let data = record(0, 0, rt::OE_PLACEHOLDER, &b);
        kids.push(record(0xF, 0, types::CLIENT_DATA, &data));
    }
    if paras.iter().any(|p| !p.text().is_empty()) {
        let header = record(0, 0, rt::TEXT_HEADER, &text_type.to_le_bytes());
        let atoms = text_atoms(&TextBlock::default(), &header, &[], paras, false);
        kids.push(record(0xF, 0, types::CLIENT_TEXTBOX, &atoms));
    }
    record(0xF, 0, types::SP_CONTAINER, &kids.concat())
}
