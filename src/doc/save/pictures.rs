//! Pictures in edited paragraphs (BIN30).
//!
//! A replaced paragraph's picture characters are matched to the twin: an inline picture (0x01)
//! to its `wp:inline` drawing, a floating picture's anchor (0x08) to its `wp:anchor` drawing.
//! Both are written back with their original CHPX, so the picture link (sprmCPicLocation) and
//! the OfficeArt drawing (`Data`, `DggInfo`) stay byte for byte; an anchor's `PlcSpaMom` or
//! `PlcSpaHdr` entry moves to where the edit wrote it ([`remap_anchors`]). A picture character
//! the converter shows nothing for (a picture link without a drawing) is kept byte for byte
//! at its offset in the paragraph's text, counted from the unchanged start or end.

use super::remap::CpMap;
use super::twin;
use super::{Old, SaveError};
use crate::doc::plc::u32_at;

fn refusal(what: &str) -> SaveError {
    SaveError::new(
        "doc_picture_unsupported",
        format!("{what} cannot be saved into a .doc yet; save a .docx copy"),
    )
}

/// A drawn picture of a replaced paragraph: the twin's key, whether it floats, its `PICF`
/// offset in the `Data` stream (inline), its character's CP and CHPX, and its extent in the
/// converted original (inline).
pub(super) struct Pic {
    pub key: String,
    pub float: bool,
    pub loc: u32,
    pub cp: u32,
    pub grpprl: Vec<u8>,
    pub size: (i64, i64),
}

/// A picture character the twin does not show: its offset in the paragraph's text, unit, CP
/// and CHPX.
pub(super) type HiddenChar = (usize, u16, u32, Vec<u8>);

/// The picture characters of a replaced paragraph the twin does not show: the paragraph's
/// text in the twin, and each character's offset in it, unit, CP and CHPX.
pub(super) struct Hidden {
    pub text: Vec<u16>,
    pub chars: Vec<HiddenChar>,
}

/// Matches the picture characters of the paragraph `cps` (without its mark) of the original
/// to the twin paragraph `tp`: drawn ones go to `pics`, the others are returned. `locs` gives
/// the picture link of each inline picture character by CP.
pub(super) fn learn(
    old: &mut Old<'_>,
    cps: std::ops::Range<u32>,
    locs: &[(u32, Option<u32>)],
    tp: &twin::Para,
    pics: &mut Vec<Pic>,
) -> Result<Option<Hidden>, SaveError> {
    let lost = || refusal("a picture the edit cannot place");
    let text: Vec<u16> = tp.runs.iter().flat_map(|r| r.0.iter().copied()).collect();
    let mut drawn = tp.specials.iter().filter(|s| {
        matches!(
            s,
            twin::Special::Picture { .. } | twin::Special::Float { .. }
        )
    });
    let mut chars = Vec::new();
    let mut j = 0;
    for cp in cps {
        let u = old.parts.text.units[cp as usize];
        let picture = matches!(u, 0x01 | 0x08) && locs.iter().any(|l| l.0 == cp);
        if text.get(j) == Some(&u) {
            j += 1;
            if !picture {
                continue;
            }
            let (key, float, size) = match (u, drawn.next()) {
                (0x01, Some(twin::Special::Picture { key, cx, cy })) => (key, false, (*cx, *cy)),
                (0x08, Some(twin::Special::Float { key })) => (key, true, (0, 0)),
                _ => return Err(lost()),
            };
            let loc = locs.iter().find(|l| l.0 == cp).and_then(|l| l.1);
            pics.push(Pic {
                key: key.clone(),
                float,
                loc: loc.unwrap_or(0),
                cp,
                grpprl: old.char_grpprl(cp)?,
                size,
            });
        } else if picture {
            chars.push((j, u, cp, old.char_grpprl(cp)?));
        } else {
            return Err(lost());
        }
    }
    if j != text.len() || drawn.next().is_some() {
        return Err(lost());
    }
    Ok((!chars.is_empty()).then_some(Hidden { text, chars }))
}

/// Whether offset `k` of `text` lies in a field's code (between its begin and separator).
fn in_field_code(text: &[u16], k: usize) -> bool {
    let mut open: Vec<bool> = Vec::new();
    for u in &text[..k] {
        match u {
            0x13 => open.push(true),
            0x14 => {
                if let Some(code) = open.last_mut() {
                    *code = false;
                }
            }
            0x15 => {
                open.pop();
            }
            _ => {}
        }
    }
    open.last() == Some(&true)
}

/// Where the hidden picture characters of `h` go in the paragraph's new text `new`: at the
/// same offset from the start when the text before them is unchanged, else from the end when
/// the text after them is. An inline one in a field's code (a form field's data) goes with
/// its field when the edit left no field in the paragraph. Refuses when the edit changed text
/// on both sides of any other.
pub(super) fn place(h: &Hidden, new: &[u16]) -> Result<Vec<HiddenChar>, SaveError> {
    let (a, b) = (&h.text, new);
    let pre = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    let max = a.len().min(b.len()) - pre;
    let suf = a
        .iter()
        .rev()
        .zip(b.iter().rev())
        .take(max)
        .take_while(|(x, y)| x == y)
        .count();
    let fields_gone = !b.contains(&0x13);
    let mut out = Vec::with_capacity(h.chars.len());
    for (k, u, cp, g) in &h.chars {
        let at = if *k <= pre {
            *k
        } else if a.len() - k <= suf {
            b.len() - (a.len() - k)
        } else if *u == 0x01 && fields_gone && in_field_code(a, *k) {
            continue;
        } else {
            return Err(refusal("an edit around a picture without a drawing"));
        };
        out.push((at, *u, *cp, g.clone()));
    }
    Ok(out)
}

/// Moves the CPs of `PlcSpaMom` or `PlcSpaHdr` (`table[fc..fc + lcb]`, 26-byte `FSPA`s) in
/// place. CPs are relative to a story that starts at `start.0` before and `start.1` after the
/// edit, and go up to `limit.0`, the last one up to `limit.1`. An anchor outside the replaced
/// paragraphs moves with the CP map; one inside goes where the edit wrote it (`written`: new
/// CP, old CP, both absolute). The anchors keep their order, or the out-of-order layout the
/// original already had. The `FSPA`s and the drawings they name stay byte for byte.
pub(super) fn remap_anchors(
    table: &mut [u8],
    (fc, lcb): (u32, u32),
    map: &CpMap,
    start: (u32, u32),
    limit: (u32, u32),
    written: &[(u32, u32)],
    name: &str,
) -> Result<(), SaveError> {
    let bad = |why: &str| SaveError::new("doc_structure_unsupported", format!("{name} {why}"));
    let (fc, lcb) = (fc as usize, lcb as usize);
    if lcb < 4 || (lcb - 4) % 30 != 0 || fc + lcb > table.len() {
        return Err(bad("has an unexpected size"));
    }
    let n = (lcb - 4) / 30;
    let old: Vec<u32> = (0..=n)
        .map(|i| u32_at(table, fc + i * 4).unwrap_or(0))
        .collect();
    // Word may end `PlcSpaHdr` one past the end of the header story counted from the start
    // of the main text (seen in real files); that end marker moves with the story's end.
    let story_end = start.0 + limit.0;
    let abs_end = n > 0 && start.0 > 0 && old[n] == story_end + 1;
    if old
        .iter()
        .enumerate()
        .any(|(i, cp)| *cp > if i == n { limit.1 } else { limit.0 } && !(i == n && abs_end))
    {
        return Err(bad("has a CP outside its story"));
    }
    let mut new = Vec::with_capacity(n + 1);
    for (i, cp) in old.iter().enumerate() {
        if i == n && abs_end {
            let end = map
                .map(story_end)
                .ok_or_else(|| bad("ends inside the edited paragraphs"))?;
            new.push(end + 1);
            continue;
        }
        let moved = map.map(cp + start.0).and_then(|c| c.checked_sub(start.1));
        let moved = match moved {
            Some(c) => c,
            // The end marker sits after the story's last anchor, never on an anchor.
            None if i == n => map
                .start_of(cp + start.0)
                .and_then(|c| c.checked_sub(start.1))
                .ok_or_else(|| bad("ends inside the edited paragraphs"))?,
            None => written
                .iter()
                .find(|w| w.1 == cp + start.0)
                .and_then(|w| w.0.checked_sub(start.1))
                .ok_or_else(|| refusal("deleting a floating picture's anchor"))?,
        };
        new.push(moved);
    }
    let order = |v: &[u32]| -> Vec<bool> { v.windows(2).map(|w| w[0] <= w[1]).collect() };
    if order(&old) != order(&new) {
        return Err(refusal("moving a floating picture past another"));
    }
    for (i, cp) in new.iter().enumerate() {
        let at = fc + i * 4;
        table[at..at + 4].copy_from_slice(&cp.to_le_bytes());
    }
    Ok(())
}
