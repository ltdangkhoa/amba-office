//! Notes and drawings under a row or column edit (BIN22), the way the xlsx twin moves its
//! drawing anchors ([`crate::xlsx::structure`]):
//!
//! - a NOTE record moves with its cell; a note whose cell is deleted is refused, since its
//!   OBJ, text box and shape would have to leave the drawing too;
//! - every OfficeArt client anchor (`OfficeArtClientAnchorSheet`, in the MSODRAWING records)
//!   moves its top-left and bottom-right cells; a corner on a deleted row or column goes to
//!   the first row or column after the deletion (the picture shrinks), offsets stay;
//! - OBJ records hold no cell position, but a form control's cell link and list range, a
//!   macro or a picture formula are formulas ([`obj_formulas`]); they move with the shared
//!   token shifter (BIN28). A TXO whose text comes from a formula is refused;
//! - a page break (HORIZONTALPAGEBREAKS, VERTICALPAGEBREAKS) moves with the row or column
//!   that starts the new page, and leaves with it when that row or column is deleted, as the
//!   twin's `rowBreaks`/`colBreaks` do (BIN28).

use super::shift::{self, Axis, Edit, Scope};
use crate::odraw::records::types::CLIENT_ANCHOR;

const FT_END: u16 = 0x00;
/// OBJ sub-records without a cell reference: ftGmo, ftCf, ftPioGrbit, ftCbls, ftRbo, ftSbs,
/// ftNts, ftGboData, ftEdoData, ftRboData, ftCblsData, ftCmo.
const FT_PLAIN: [u16; 12] = [
    0x06, 0x07, 0x08, 0x0A, 0x0B, 0x0C, 0x0D, 0x0F, 0x10, 0x11, 0x12, 0x15,
];
/// OBJ sub-records that are an `ObjFmla` after their id, its cbFmla doubling as their size:
/// ftMacro, ftSbsFmla (a scroll bar's or list's cell link), ftCblsFmla (a check box's).
const FT_FORMULA: [u16; 3] = [0x04, 0x0E, 0x14];
/// ftPictFmla: its size, then an `ObjFmla`.
const FT_PICT: u16 = 0x09;
/// ftLbsData: a list box's source range, then data whose length its header does not give,
/// so it ends the walk.
const FT_LBS_DATA: u16 = 0x13;
/// HORIZONTALPAGEBREAKS (rows) and VERTICALPAGEBREAKS (columns).
pub(crate) const ROW_BREAKS: u16 = 0x001B;
pub(crate) const COL_BREAKS: u16 = 0x001A;

fn u16_at(b: &[u8], i: usize) -> u16 {
    b.get(i..i + 2)
        .map_or(0, |x| u16::from_le_bytes([x[0], x[1]]))
}

const LINKED: &str = "form controls or linked objects";

/// The formulas of an OBJ record as (offset, length) of their tokens in `body`. An unknown
/// sub-record is refused, since it may hold a reference.
pub(crate) fn obj_formulas(body: &[u8]) -> Result<Vec<(usize, usize)>, String> {
    let mut out = Vec::new();
    let mut at = 0;
    while at + 4 <= body.len() {
        let (ft, cb) = (u16_at(body, at), u16_at(body, at + 2) as usize);
        match ft {
            FT_END => break,
            ft if FT_PLAIN.contains(&ft) => {}
            ft if FT_FORMULA.contains(&ft) || ft == FT_PICT || ft == FT_LBS_DATA => {
                // ObjFmla: cbFmla, then (when not 0) cce (15 bits), 4 unused bytes, rgce.
                let f = if FT_FORMULA.contains(&ft) {
                    at + 2
                } else {
                    at + 4
                };
                if u16_at(body, f) != 0 {
                    let cce = (u16_at(body, f + 2) & 0x7FFF) as usize;
                    if f + 8 + cce > body.len() {
                        return Err(LINKED.into());
                    }
                    out.push((f + 8, cce));
                }
                if ft == FT_LBS_DATA {
                    break;
                }
            }
            _ => return Err(LINKED.into()),
        }
        at += 4 + cb;
    }
    Ok(out)
}

/// Moves the references in an OBJ record's formulas; `true` when any changed. A picture
/// formula that only marks an embedded object (`ptgTbl`) holds no reference.
pub(super) fn move_obj(body: &mut [u8], scope: &Scope) -> Result<bool, String> {
    let mut changed = false;
    for (at, cce) in obj_formulas(body)? {
        let rgce = &body[at..at + cce];
        if rgce.first() == Some(&0x02) {
            continue;
        }
        let new = shift::shift(rgce, scope).map_err(|why| format!("{LINKED} ({why})"))?;
        if let Some(new) = new {
            body[at..at + cce].copy_from_slice(&new);
            changed = true;
        }
    }
    Ok(changed)
}

/// The page breaks of a HORIZONTALPAGEBREAKS or VERTICALPAGEBREAKS body after `edit`, or
/// `None` when the edit runs along the other axis. A break whose row or column is deleted or
/// pushed off the grid is dropped; the record stays, with a count of zero when all went.
pub(super) fn move_breaks(id: u16, body: &[u8], edit: &Edit) -> Option<Vec<u8>> {
    if (id == ROW_BREAKS) != (edit.axis == Axis::Row) {
        return None;
    }
    let n = (u16_at(body, 0) as usize).min(body.len().saturating_sub(2) / 6);
    let mut out = vec![0, 0];
    let mut kept = 0u16;
    for i in 0..n {
        let b = &body[2 + 6 * i..8 + 6 * i];
        if let Some(v) = edit.index(u16_at(b, 0) as u32) {
            out.extend((v as u16).to_le_bytes());
            out.extend(&b[2..]);
            kept += 1;
        }
    }
    out[..2].copy_from_slice(&kept.to_le_bytes());
    Some(out)
}

/// Refuses a TXO record whose text comes from a formula.
pub(super) fn check_txo(body: &[u8]) -> Result<(), String> {
    match u16_at(body, 16) {
        0 => Ok(()),
        _ => Err(LINKED.into()),
    }
}

/// Moves a NOTE record (BIFF8: row, column, ...) with its cell.
pub(super) fn move_note(body: &mut [u8], edit: &Edit) -> Result<(), String> {
    if body.len() < 4 {
        return Ok(());
    }
    let at = if edit.axis == Axis::Row { 0 } else { 2 };
    let new = edit
        .index(u16_at(body, at) as u32)
        .ok_or("a note on a deleted row or column")?;
    body[at..at + 2].copy_from_slice(&(new as u16).to_le_bytes());
    Ok(())
}

/// Moves every client anchor of the sheet's drawing, held by the MSODRAWING `bodies` joined
/// in order. Lengths never change, so each body keeps its size.
pub(super) fn move_anchors(bodies: &mut [&mut Vec<u8>], edit: &Edit) -> Result<(), String> {
    let mut joined: Vec<u8> = bodies.iter().flat_map(|b| b.iter().copied()).collect();
    let fields: &[usize] = if edit.axis == Axis::Row {
        &[6, 14]
    } else {
        &[2, 10]
    };
    for at in client_anchors(&joined)? {
        for f in fields {
            let i = at + f;
            let v = u16_at(&joined, i) as u32;
            let new = match edit.index(v) {
                Some(n) => n,
                None if !edit.insert => edit.at,
                None => return Err("a drawing pushed past the last row or column".into()),
            };
            joined[i..i + 2].copy_from_slice(&(new as u16).to_le_bytes());
        }
    }
    let mut from = 0;
    for b in bodies.iter_mut() {
        let n = b.len();
        b.copy_from_slice(&joined[from..from + n]);
        from += n;
    }
    Ok(())
}

/// The body offsets of the sheet client anchors in `drawing`. The records are walked flat:
/// a container's header is stepped into and an atom skipped, so a container length that
/// another writer got wrong does not matter; an atom running past the end does.
pub(crate) fn client_anchors(drawing: &[u8]) -> Result<Vec<usize>, String> {
    let mut out = Vec::new();
    let mut at = 0;
    while at + 8 <= drawing.len() {
        let container = drawing[at] & 0x0F == 0x0F;
        let kind = u16_at(drawing, at + 2);
        let len = u32::from_le_bytes([
            drawing[at + 4],
            drawing[at + 5],
            drawing[at + 6],
            drawing[at + 7],
        ]) as usize;
        if container {
            at += 8;
            continue;
        }
        if len > drawing.len() - at - 8 {
            return Err("a drawing that cannot be read".into());
        }
        if kind == CLIENT_ANCHOR && len >= 18 {
            out.push(at + 8);
        }
        at += 8 + len;
    }
    Ok(out)
}
