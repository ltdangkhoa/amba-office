//! Pictures in the delay stream. A `.doc` keeps the BLIPs of its OfficeArt pictures in the
//! `WordDocument` stream after the text, and each `OfficeArtFBSE` of the BLIP store (in the
//! table stream's `DggInfo`) points at one by `foDelay`. The writer lays out a fresh
//! `WordDocument`, so it copies every such BLIP byte for byte to the end of the new stream and
//! moves its `foDelay`; the gate checks that each BLIP is still the same bytes.

use crate::doc::plc::u32_at;
use crate::odraw::records::{self, types};
use crate::odraw::Limits;

/// One BLIP store entry that points into the delay stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct DelayRef {
    /// Position of the entry's `foDelay` field in the table stream.
    pub field: usize,
    /// The BLIP record's offset in `WordDocument`.
    pub at: u32,
    /// The BLIP record's size.
    pub size: u32,
}

/// The entries of the BLIP store in `table[fc..fc + lcb]` (`DggInfo`) whose BLIP lies inside a
/// `WordDocument` of `wd_len` bytes. Entries that embed their BLIP, are empty or point outside
/// the stream are left out: the writer leaves them as they are.
pub(super) fn refs(table: &[u8], (fc, lcb): (u32, u32), wd_len: usize) -> Vec<DelayRef> {
    let (fc, end) = (fc as usize, fc as usize + lcb as usize);
    let Some(bytes) = table.get(fc..end).filter(|b| !b.is_empty()) else {
        return Vec::new();
    };
    let Ok(dgg) = records::parse_one(bytes, 0, &Limits::default()) else {
        return Vec::new();
    };
    let Some(store) = dgg.child(types::BSTORE_CONTAINER) else {
        return Vec::new();
    };
    store
        .children_of(types::FBSE)
        .filter_map(|e| {
            let b = e.body();
            let name_len = *b.get(33)? as usize;
            let embeds = b
                .get(36 + name_len..)
                .filter(|rest| rest.len() >= 8)
                .is_some_and(|rest| records::parse_one(rest, 0, &Limits::default()).is_ok());
            let (size, at) = (u32_at(b, 20)?, u32_at(b, 28)?);
            let inside = (at as usize)
                .checked_add(size as usize)
                .is_some_and(|e| e <= wd_len);
            (!embeds && size > 0 && inside).then_some(DelayRef {
                field: fc + e.offset + 8 + 28,
                at,
                size,
            })
        })
        .collect()
}

/// Appends the BLIPs `refs` points at from `old_wd` to `wd` and moves their `foDelay` in
/// `table`. Entries that share a BLIP keep sharing its copy.
pub(super) fn carry(old_wd: &[u8], wd: &mut Vec<u8>, table: &mut [u8], refs: &[DelayRef]) {
    let mut moved: Vec<(u32, u32, u32)> = Vec::new();
    for r in refs {
        let new_at = match moved.iter().find(|m| m.0 == r.at && m.1 == r.size) {
            Some(m) => m.2,
            None => {
                let at = wd.len() as u32;
                wd.extend_from_slice(&old_wd[r.at as usize..(r.at + r.size) as usize]);
                moved.push((r.at, r.size, at));
                at
            }
        };
        table[r.field..r.field + 4].copy_from_slice(&new_at.to_le_bytes());
    }
}

/// `DggInfo` of `table` with the `foDelay` fields of `refs` zeroed, for the ledger.
pub(super) fn without_offsets(table: &[u8], (fc, lcb): (u32, u32), refs: &[DelayRef]) -> Vec<u8> {
    let mut t = table.to_vec();
    for r in refs {
        if let Some(f) = t.get_mut(r.field..r.field + 4) {
            f.fill(0);
        }
    }
    t.get(fc as usize..fc as usize + lcb as usize)
        .map(<[u8]>::to_vec)
        .unwrap_or_default()
}

/// One EMU per twip times this.
const EMU_TWIP: i64 = 635;

/// The `Data` stream with inline pictures resized: each `(loc, cx, cy)` sets the `PICF` at
/// `loc` to an extent of `cx` × `cy` EMU through its scale (`mx`, `my`, per mille of the goal
/// size `dxaGoal`, `dyaGoal`), or through a new goal size at 100 % when no scale reaches it.
/// The picture data after the header stays byte for byte.
pub(super) fn resize(data: &[u8], sizes: &[(u32, i64, i64)]) -> Result<Vec<u8>, super::SaveError> {
    let bad = |why: &str| {
        super::SaveError::new(
            "doc_picture_unsupported",
            format!("{why} cannot be saved into a .doc yet; save a .docx copy"),
        )
    };
    let mut out = data.to_vec();
    for (k, &(loc, cx, cy)) in sizes.iter().enumerate() {
        if sizes[..k]
            .iter()
            .any(|s| s.0 == loc && (s.1, s.2) != (cx, cy))
        {
            return Err(bad("one picture shown twice at two sizes"));
        }
        let at = loc as usize;
        if crate::doc::plc::u16_at(data, at + 4) != Some(0x44) || data.len() < at + 0x44 {
            return Err(bad("this picture's size"));
        }
        for (emu, goal_at, scale_at) in [(cx, at + 28, at + 32), (cy, at + 30, at + 34)] {
            let tw = (emu + EMU_TWIP / 2) / EMU_TWIP;
            if !(1..=i64::from(i16::MAX)).contains(&tw) {
                return Err(bad("a picture this large"));
            }
            let goal = i64::from(crate::doc::plc::i16_at(data, goal_at).unwrap_or(0));
            let scale = if goal > 0 {
                (tw * 1000 + goal / 2) / goal
            } else {
                0
            };
            let (goal, scale) =
                if (1..=i64::from(u16::MAX)).contains(&scale) && goal * scale / 1000 == tw {
                    (goal, scale)
                } else {
                    (tw, 1000)
                };
            out[goal_at..goal_at + 2].copy_from_slice(&(goal as i16).to_le_bytes());
            out[scale_at..scale_at + 2].copy_from_slice(&(scale as u16).to_le_bytes());
        }
    }
    Ok(out)
}
