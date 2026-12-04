//! Cell ranges held by records the converter does not read: hyperlinks, autofilters,
//! conditional formats, data validations and comments (BIN17). A row or column edit moves
//! them ([`moved`], [`with_ranges`]); the ledger hashes these records without their ranges
//! ([`masked`]) and the gate checks the ranges on their own.

use crate::xls::shift::{Axis, Edit};

pub(super) const HLINK: u16 = 0x01EE;
pub(super) const AFILTER: u16 = 0x00A1;
pub(super) const COND_FORMATS: u16 = 0x01CD;
pub(super) const CF_RULE: u16 = 0x01CF;
pub(super) const DVAL: u16 = 0x0040;
/// BrtBeginComment, in a comments part.
pub(super) const COMMENT: u16 = 0x027B;

/// A range as (first row, last row, first col, last col).
pub(super) type Rfx = [u32; 4];

fn u32_at(b: &[u8], i: usize) -> Option<u32> {
    b.get(i..i + 4)
        .map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

/// Where the ranges of a record sit: the offset of their count (a sqref) or `None` (one
/// range), the offset of the first range and how many there are.
fn layout(t: u16, body: &[u8]) -> Option<(Option<usize>, usize, usize)> {
    let (count_at, first): (Option<usize>, usize) = match t {
        HLINK | AFILTER => (None, 0),
        COMMENT => (None, 4),
        COND_FORMATS => (Some(8), 12),
        DVAL => (Some(4), 8),
        _ => return None,
    };
    let n = match count_at {
        Some(at) => u32_at(body, at)? as usize,
        None => 1,
    };
    (first.checked_add(n.checked_mul(16)?)? <= body.len()).then_some((count_at, first, n))
}

/// Whether `t` holds ranges a row or column edit moves.
pub(super) fn is_ranged(t: u16) -> bool {
    matches!(t, HLINK | AFILTER | COMMENT | COND_FORMATS | DVAL)
}

/// The ranges of a record; `None` for other records or a short body.
pub(super) fn of(t: u16, body: &[u8]) -> Option<Vec<Rfx>> {
    let (_, first, n) = layout(t, body)?;
    Some(
        (0..n)
            .map(|k| {
                let at = first + 16 * k;
                std::array::from_fn(|i| u32_at(body, at + 4 * i).unwrap_or(0))
            })
            .collect(),
    )
}

/// The body without its ranges and their count: what stays the same when they move.
pub(super) fn masked(t: u16, body: &[u8]) -> Vec<u8> {
    match layout(t, body) {
        Some((count_at, first, n)) => {
            let start = count_at.unwrap_or(first);
            let mut out = body[..start].to_vec();
            out.extend_from_slice(&body[first + 16 * n..]);
            out
        }
        None => body.to_vec(),
    }
}

/// The body with `ranges` in place of its own (a sqref may get fewer).
pub(super) fn with_ranges(t: u16, body: &[u8], ranges: &[Rfx]) -> Vec<u8> {
    let Some((count_at, first, n)) = layout(t, body) else {
        return body.to_vec();
    };
    let mut out = body[..count_at.unwrap_or(first)].to_vec();
    if count_at.is_some() {
        out.extend((ranges.len() as u32).to_le_bytes());
    }
    for r in ranges {
        r.iter().for_each(|v| out.extend(v.to_le_bytes()));
    }
    out.extend_from_slice(&body[first + 16 * n..]);
    out
}

/// One range after the edit; `None` when all of its cells are deleted.
pub(super) fn moved_one(r: Rfx, edit: &Edit) -> Option<Rfx> {
    let [r1, r2, c1, c2] = r;
    Some(match edit.axis {
        Axis::Row => {
            let (a, z) = edit.span(r1, r2)?;
            [a, z, c1, c2]
        }
        Axis::Col => {
            let (a, z) = edit.span(c1, c2)?;
            [r1, r2, a, z]
        }
    })
}

/// The ranges after the edit, without those whose cells are all deleted.
pub(super) fn moved(ranges: &[Rfx], edit: &Edit) -> Vec<Rfx> {
    ranges.iter().filter_map(|&r| moved_one(r, edit)).collect()
}

/// Whether the edit falls strictly inside `lo..=hi` on its axis (it changes the cells'
/// offsets within the range, not just where the range starts).
pub(super) fn cuts(edit: &Edit, r: Rfx) -> bool {
    let (lo, hi) = match edit.axis {
        Axis::Row => (r[0], r[1]),
        Axis::Col => (r[2], r[3]),
    };
    if edit.insert {
        edit.at > lo && edit.at <= hi
    } else {
        edit.at <= hi && edit.at + edit.n > lo
    }
}

/// The formula tokens of a conditional format rule or a data validation, by where they
/// start and end in the body; `None` when the body cannot be read.
pub(super) fn formulas(t: u16, body: &[u8]) -> Option<Vec<(usize, usize)>> {
    let wide = |at: usize| -> Option<usize> {
        let cch = u32_at(body, at)?;
        if cch == u32::MAX {
            return Some(at + 4);
        }
        let end = at.checked_add(4)?.checked_add(cch as usize * 2)?;
        (end <= body.len()).then_some(end)
    };
    let parsed = |at: usize| -> Option<((usize, usize), usize)> {
        let cce = u32_at(body, at)? as usize;
        let start = at + 4;
        let end = start.checked_add(cce)?;
        let cb = u32_at(body, end)? as usize;
        let next = end.checked_add(4)?.checked_add(cb)?;
        (next <= body.len()).then_some(((start, end), next))
    };
    let mut out = Vec::new();
    match t {
        CF_RULE => {
            let sizes = [u32_at(body, 30)?, u32_at(body, 34)?, u32_at(body, 38)?];
            let mut at = wide(42)?;
            for cb in sizes.into_iter().filter(|&cb| cb > 0) {
                let (range, _) = parsed(at)?;
                out.push(range);
                at = at.checked_add(cb as usize)?;
            }
        }
        DVAL => {
            let (_, first, n) = layout(t, body)?;
            let mut at = first + 16 * n;
            for _ in 0..4 {
                at = wide(at)?;
            }
            for _ in 0..2 {
                let (range, next) = parsed(at)?;
                out.push(range);
                at = next;
            }
        }
        _ => return None,
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::xls::compile::Biff;

    fn edit(axis: Axis, at: u32, n: u32, insert: bool) -> Edit {
        Edit {
            sheet: 0,
            axis,
            at,
            n,
            insert,
            biff: Biff::V12,
        }
    }

    #[test]
    fn a_sqref_moves_and_loses_deleted_ranges() {
        let mut body = vec![0u8; 8];
        body.extend(2u32.to_le_bytes());
        for r in [[1u32, 3, 0, 0], [5, 5, 2, 2]] {
            r.iter().for_each(|v| body.extend(v.to_le_bytes()));
        }
        body.extend([9, 9]);
        let old = of(COND_FORMATS, &body).unwrap();
        assert_eq!(old, vec![[1, 3, 0, 0], [5, 5, 2, 2]]);
        let new = moved(&old, &edit(Axis::Col, 2, 1, false));
        assert_eq!(new, vec![[1, 3, 0, 0]]);
        let out = with_ranges(COND_FORMATS, &body, &new);
        assert_eq!(of(COND_FORMATS, &out).unwrap(), new);
        assert_eq!(masked(COND_FORMATS, &out), masked(COND_FORMATS, &body));
        assert!(cuts(&edit(Axis::Row, 2, 1, true), old[0]));
        assert!(!cuts(&edit(Axis::Row, 1, 1, true), old[0]));
    }
}
