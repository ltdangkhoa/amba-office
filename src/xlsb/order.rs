//! The order of the record families in a worksheet part ([MS-XLSB] §2.1.7.62, WORKSHEET).
//!
//! Excel reads the families after the cell table in a fixed order: sheet protection,
//! autofilter, merged cells, conditional formats, data validation, hyperlinks, page setup,
//! drawings, tables. A save that adds a family (the first merge of a sheet, its first
//! hyperlink or comment) puts it at [`insert_at`]; the gate checks the written part with
//! [`out_of_order`]. Families this table does not list are skipped by both.

use super::records::{self, rt};

/// Families placed by a save.
pub(super) const MERGE: u16 = rt::BEGIN_MERGE_CELLS;
pub(super) const HLINK: u16 = rt::HLINK;
pub(super) const LEGACY_DRAWING: u16 = 0x0227;

/// The rank of a family by the record that opens it (a BEGIN record or a single record).
fn rank(t: u16) -> Option<u8> {
    Some(match t {
        rt::WS_PROP => 1,
        rt::WS_DIM => 2,
        rt::BEGIN_WS_VIEWS => 3,
        rt::WS_FMT_INFO => 4,
        rt::BEGIN_COL_INFOS => 5,
        rt::BEGIN_SHEET_DATA => 6,
        0x0217 => 7, // BrtSheetProtection
        0x0218 => 8, // BrtRangeProtection
        0x00A1 => 9, // BrtBeginAFilter
        MERGE => 10,
        0x0219 => 11, // BrtPhoneticInfo
        0x01CD => 12, // BrtBeginConditionalFormatting
        0x023D => 13, // BrtBeginDVals
        HLINK => 14,
        0x01DD => 15, // BrtPrintOptions
        0x01DC => 16, // BrtMargins
        0x01DE => 17, // BrtPageSetup
        0x01DF => 18, // BrtBeginHeaderFooter
        0x0188 => 19, // BrtBeginRwBrk
        0x018A => 20, // BrtBeginColBrk
        0x0226 => 21, // BrtDrawing
        LEGACY_DRAWING => 22,
        0x0228 => 23, // BrtLegacyDrawingHF
        0x0294 => 24, // BrtBeginListParts
        0x0023 => 25, // BrtFRTBegin (FRTWORKSHEET)
        rt::END_SHEET => 26,
        _ => return None,
    })
}

/// The top-level records of a worksheet part: inside BrtBeginSheet, not nested deeper.
fn top_level(recs: &[records::Record]) -> impl Iterator<Item = (usize, &records::Record)> {
    recs.iter().enumerate().filter(|(_, r)| r.depth == 1)
}

/// Where a new `family` goes among `recs` (records of a worksheet part, or its tail from
/// BrtEndSheetData): the index of the first top-level record of a later family.
pub(super) fn insert_at(recs: &[records::Record], family: u16) -> usize {
    let own = rank(family).unwrap_or(u8::MAX);
    top_level(recs)
        .find(|(_, r)| rank(r.rt).is_some_and(|k| k > own))
        .map_or(recs.len(), |(i, _)| i)
}

/// The first family of `data` (a worksheet part) found after a later one; `None` when the
/// part is in order or its records cannot be read (the framing check reports those).
pub(super) fn out_of_order(data: &[u8]) -> Option<String> {
    let recs = records::all(data).ok()?;
    let mut last: Option<(u8, u16)> = None;
    for (_, r) in top_level(&recs) {
        let Some(k) = rank(r.rt) else {
            continue;
        };
        if let Some((lk, lt)) = last {
            if k < lk {
                return Some(format!("record 0x{:04X} after 0x{lt:04X}", r.rt));
            }
        }
        last = Some((k, r.rt));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::xlsb::test_writer::{mark, rec, B};

    fn part(middle: &[Vec<u8>]) -> Vec<u8> {
        let mut out = mark(rt::BEGIN_SHEET);
        out.extend(mark(rt::BEGIN_SHEET_DATA));
        out.extend(mark(rt::END_SHEET_DATA));
        middle.iter().for_each(|r| out.extend(r));
        out.extend(mark(rt::END_SHEET));
        out
    }

    #[test]
    fn merges_go_after_the_filter_and_before_hyperlinks() {
        let filter = rec(0x00A1, &B::new().rfx(0, 4, 0, 2).0);
        let hlink = rec(HLINK, &B::new().rfx(1, 1, 0, 0).wide("").wide("").0);
        let data = part(&[filter.clone(), mark(0x00A2), hlink.clone()]);
        let recs = records::all(&data).unwrap();
        let at = insert_at(&recs, MERGE);
        assert_eq!(recs[at].rt, HLINK);
        assert_eq!(out_of_order(&data), None);
        let merge = [rec(MERGE, &1u32.to_le_bytes()), mark(rt::END_MERGE_CELLS)];
        let wrong = part(&[merge[0].clone(), merge[1].clone(), filter, mark(0x00A2)]);
        assert!(out_of_order(&wrong).is_some());
    }
}
