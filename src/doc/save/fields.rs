//! Fields in edited paragraphs (BIN18): the field characters (0x13 begin, 0x14 separator,
//! 0x15 end) of a replaced paragraph are written again with their own CHPX, and the field PLC
//! of the main text and of the header story is rebuilt from the moved entries and the ones
//! written. The result text of a field may change (the twin updated it); its code may not, and
//! a field the original did not have is refused.

use std::collections::HashMap;
use std::ops::Range;

use super::remap::CpMap;
use super::SaveError;
use crate::doc::plc::u32_at;

/// A field character of the original: its CP, unit, CHPX and `FLD` bytes.
#[derive(Debug, Clone)]
pub(super) struct Char {
    pub cp: u32,
    pub unit: u16,
    pub grpprl: Vec<u8>,
    pub fld: [u8; 2],
}

/// The entries of the field PLC `table[fc..fc + lcb]`, with CPs made absolute by `base`.
pub(super) fn read(table: &[u8], (fc, lcb): (u32, u32), base: u32) -> HashMap<u32, [u8; 2]> {
    let mut out = HashMap::new();
    let (fc, lcb) = (fc as usize, lcb as usize);
    if lcb < 4 || (lcb - 4) % 6 != 0 || fc + lcb > table.len() {
        return out;
    }
    let n = (lcb - 4) / 6;
    for i in 0..n {
        let (Some(cp), Some(d)) = (
            u32_at(table, fc + i * 4),
            table.get(fc + (n + 1) * 4 + i * 2..fc + (n + 1) * 4 + i * 2 + 2),
        ) else {
            continue;
        };
        out.insert(base + cp, [d[0], d[1]]);
    }
    out
}

fn refusal(why: &str) -> SaveError {
    SaveError::new(
        "doc_field_unsupported",
        format!("{why} cannot be saved into a .doc yet; save a .docx copy"),
    )
}

/// For each field character of the edited units `new` (in order), the original field
/// character it is, from `old` (the replaced paragraphs' field characters and `units`, the
/// original text of the replaced CPs from `start`). Whole fields may be gone; a new field, a
/// field character out of place or a changed field code is refused.
pub(super) fn assign(
    old: &[Char],
    units: &[u16],
    start: u32,
    new: &[u16],
) -> Result<Vec<usize>, SaveError> {
    let is_field = |u: u16| matches!(u, 0x13..=0x15);
    let mut out = Vec::new();
    let mut j = 0;
    let mut skipped: i32 = 0;
    for &u in new.iter().filter(|u| is_field(**u)) {
        while j < old.len() && old[j].unit != u {
            skipped += match old[j].unit {
                0x13 => 1,
                0x15 => -1,
                _ => 0,
            };
            j += 1;
        }
        if j == old.len() || skipped != 0 {
            return Err(refusal("a new or moved field"));
        }
        out.push(j);
        j += 1;
    }
    for k in &old[j..] {
        skipped += match k.unit {
            0x13 => 1,
            0x15 => -1,
            _ => 0,
        };
    }
    if skipped != 0 {
        return Err(refusal("a field cut in two"));
    }
    // Field codes: the units from a begin to its separator (or end) stay as they were.
    let new_at: Vec<usize> = (0..new.len()).filter(|i| is_field(new[*i])).collect();
    let code = |at: &[usize],
                text: &dyn Fn(usize) -> u16,
                unit: &dyn Fn(usize) -> u16,
                k: usize|
     -> Vec<u16> {
        let mut depth = 0;
        let mut end = at.len();
        for (m, _) in at.iter().enumerate().skip(k + 1) {
            match unit(m) {
                0x13 => depth += 1,
                0x14 | 0x15 if depth == 0 => {
                    end = m;
                    break;
                }
                0x15 => depth -= 1,
                _ => {}
            }
        }
        let to = at.get(end).copied().unwrap_or(at[k] + 1);
        (at[k] + 1..to).map(text).collect()
    };
    let old_at: Vec<usize> = old.iter().map(|o| (o.cp - start) as usize).collect();
    for (k, &o) in out.iter().enumerate() {
        if new[new_at[k]] != 0x13 {
            continue;
        }
        let a = code(&new_at, &|i| new[i], &|m| new[new_at[m]], k);
        let b = code(&old_at, &|i| units[i], &|m| old[m].unit, o);
        if a != b {
            return Err(refusal("an edited field code"));
        }
    }
    Ok(out)
}

/// The field PLC of one story rebuilt: the old entries outside the edits moved through `map`
/// (CPs relative to a story that starts at `start.0` before and `start.1` after), then the
/// entries written in the edits (absolute CPs in the new text) that fall in `story`.
pub(super) fn rebuild(
    table: &[u8],
    (fc, lcb): (u32, u32),
    map: &CpMap,
    start: (u32, u32),
    story: Range<u32>,
    written: &[(u32, [u8; 2])],
    name: &str,
) -> Result<Vec<u8>, SaveError> {
    let bad = || super::structure(format!("{name} could not be moved"));
    let (fc, lcb) = (fc as usize, lcb as usize);
    if lcb < 4 || (lcb - 4) % 6 != 0 || fc + lcb > table.len() {
        return Err(bad());
    }
    let n = (lcb - 4) / 6;
    let mut entries: Vec<(u32, [u8; 2])> = Vec::new();
    for i in 0..n {
        let cp = u32_at(table, fc + i * 4).ok_or_else(bad)?;
        let d = fc + (n + 1) * 4 + i * 2;
        // A field character of a replaced paragraph comes back in `written`.
        if let Some(c) = map.map_char(cp + start.0) {
            entries.push((
                c.checked_sub(start.1).ok_or_else(bad)?,
                [table[d], table[d + 1]],
            ));
        }
    }
    entries.extend(
        written
            .iter()
            .filter(|(cp, _)| story.contains(cp))
            .map(|(cp, f)| (cp - start.1, *f)),
    );
    entries.sort_by_key(|e| e.0);
    if entries.is_empty() {
        return Ok(Vec::new());
    }
    let last = u32_at(table, fc + n * 4).ok_or_else(bad)?;
    let last = map
        .map(last + start.0)
        .and_then(|c| c.checked_sub(start.1))
        .ok_or_else(bad)?;
    let mut out = Vec::with_capacity(4 + entries.len() * 6);
    for (cp, _) in &entries {
        out.extend_from_slice(&cp.to_le_bytes());
    }
    out.extend_from_slice(
        &last
            .max(entries.last().map_or(0, |e| e.0 + 1))
            .to_le_bytes(),
    );
    for (_, f) in &entries {
        out.extend_from_slice(f);
    }
    Ok(out)
}
