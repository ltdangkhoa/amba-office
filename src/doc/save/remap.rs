//! What the writer does with each `FibRgFcLcb` structure when the main text changes length,
//! and the CP map that moves the main-text PLCs.
//!
//! Every pair index the FIB can have is classified. Structures whose CPs lie in the main text
//! (or are absolute) are moved through the CP map in place; the header story's PLCs move
//! through it relative to the story's start (headers and footers can be edited); structures
//! of the other stories keep their story-relative CPs, because those stories do not change;
//! the list tables are copied or appended to (`lists`); layout and proofing
//! caches that Word rebuilds are dropped; everything else is copied byte for byte. A
//! structure that is present but not classified refuses the save (`doc_structure_unsupported`).

use super::SaveError;
use crate::doc::plc::u32_at;

/// What happens to one structure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    /// Rewritten by the writer (piece table, formatted disk page tables).
    Owned,
    /// A PLC with main-text or absolute CPs and `cb`-byte data: moved through the CP map.
    Main(usize),
    /// A PLC with header-story CPs and `cb`-byte data: moved relative to the story.
    Header(usize),
    /// `PlfLst` / `PlfLfo`: copied, or rewritten with new lists appended.
    Lists,
    /// Story-relative CPs, or no CPs: copied.
    Copy,
    /// A cache Word rebuilds: dropped when the text changes.
    Drop,
    /// Not understood: present means refused.
    Unknown,
}

/// The index of the main-text section table, whose data also points into `WordDocument`.
pub(super) const PLCF_SED: usize = 6;

/// How far the last CP of a PLC, an end marker that readers ignore, may lie past its story's
/// end. Word ends `PlcfHdd` two past the header story (the closing mark's CP plus 3) and the
/// bookmark PLCs two past the text; LibreOffice writes one past.
pub(super) const TAIL_SLACK: u32 = 2;

/// The smart tag bookmarks (`PlcfBkfFactoid`, `PlcfBklFactoid`): Word recognizes smart tags
/// again, so a mark inside the edited paragraphs collapses to where they start.
pub(super) const FACTOIDS: [usize; 2] = [115, 117];

/// The slot of `FibRgFcLcb97` that holds the modification time, not an `fc/lcb` pair.
pub(super) const FT_MODIFIED: usize = 87;

/// The kind and name of pair `i`.
pub(super) fn kind(i: usize) -> (Kind, &'static str) {
    use Kind::*;
    match i {
        12 => (Owned, "PlcfBteChpx"),
        13 => (Owned, "PlcfBtePapx"),
        33 => (Owned, "Clx"),
        // Rebuilt by `notes`.
        2 | 3 | 46 | 47 => (Owned, "note PLC"),
        // Rebuilt by `comments`.
        4 | 5 | 37 | 42 | 43 | 112 => (Owned, "comment table"),
        6 => (Main(12), "PlcfSed"),
        16 => (Main(2), "PlcfFldMom"),
        22 => (Main(4), "PlcfBkf"),
        23 => (Main(0), "PlcfBkl"),
        40 => (Main(26), "PlcSpaMom"),
        115 => (Main(6), "PlcfBkfFactoid"),
        117 => (Main(4), "PlcfBklFactoid"),
        121 => (Main(6), "PlcfBkfFcc"),
        122 => (Main(4), "PlcfBklFcc"),
        124 => (Main(4), "PlcfBkfBPRepairs"),
        125 => (Main(0), "PlcfBklBPRepairs"),
        138 => (Main(6), "PlcfBkfSdt"),
        139 => (Main(4), "PlcfBklSdt"),
        142 => (Main(6), "PlcfBkfProt"),
        143 => (Main(4), "PlcfBklProt"),
        166 => (Main(6), "PlcfBkfMoveFrom"),
        167 => (Main(4), "PlcfBklMoveFrom"),
        169 => (Main(6), "PlcfBkfMoveTo"),
        170 => (Main(4), "PlcfBklMoveTo"),
        175 => (Main(6), "PlcfBkfArto"),
        176 => (Main(4), "PlcfBklArto"),
        // Paragraph heights, pagination, line and proofing caches.
        8 => (Drop, "PlcfPhe"),
        34 => (Drop, "PlcfPgdFtn"),
        55 => (Drop, "PlcfSpl"),
        63..=68 => (Drop, "pagination cache"),
        86 => (Drop, "PlcfBteLvc"),
        88 => (Drop, "PlcfLvcPre10"),
        90 => (Drop, "PlcfGram"),
        93 => (Drop, "PlcfTch"),
        102..=107 => (Drop, "pagination cache"),
        128..=130 | 133..=135 | 146..=153 => (Drop, "layout cache"),
        154..=162 => (Drop, "pagination cache"),
        11 => (Header(0), "PlcfHdd"),
        17 => (Header(2), "PlcfFldHdr"),
        41 => (Header(26), "PlcSpaHdr"),
        73 => (Lists, "PlfLst"),
        74 => (Lists, "PlfLfo"),
        // Story-relative PLCs of stories that do not change, and structures without CPs.
        18..=20 | 48 | 56..=59 | 75 | 76 => (Copy, "story PLC"),
        0
        | 1
        | 9
        | 15
        | 21
        | 24..=32
        | 35
        | 36
        | 38
        | 39
        | 44
        | 45
        | 49..=53
        | 60..=62
        | 69..=72 => (Copy, "table"),
        77..=80 | 83..=85 | 87 | 91 | 92 | 94..=97 | 99 | 108 | 111 | 113 | 114 | 118..=120 => {
            (Copy, "table")
        }
        123 | 126 | 127 | 131 | 136 | 137 | 140 | 141 | 144 | 145 | 165 | 168 | 171..=174 => {
            (Copy, "table")
        }
        177..=182 => (Copy, "table"),
        7 => (Unknown, "PlcPad (outline)"),
        10 => (Unknown, "PlcfGlsy (glossary)"),
        54 => (Unknown, "PlcfWkb (master document)"),
        81 | 82 => (Unknown, "PlcupcRgbUse"),
        89 => (Unknown, "PlcfAsumy (auto summary)"),
        // Language auto-detection state, rebuilt by Word like the proofing state.
        98 => (Drop, "PlcfLad"),
        // [MS-DOC] 2.5.8: undefined, and readers ignore it.
        100 => (Copy, "Plcosl"),
        // Grammar checker cookies (`PlcfcookieOld`, `Plcfcookie`), which go with the proofing
        // state (`PlcfGram`) that Word rebuilds.
        101 | 116 => (Drop, "Plcfcookie"),
        // The HTML `<div>` table: no CPs, paragraphs point into it with sprmPIpgp.
        109 => (Copy, "PlcfPgp"),
        110 => (Unknown, "Plcfuim"),
        // Smart tag recognizer state (FACTOIDSPLS), rebuilt by Word like the proofing state.
        132 => (Drop, "Plcffactoid"),
        163 => (Unknown, "Afd"),
        164 => (Unknown, "Plcfmthd"),
        _ => (Unknown, "a structure of a newer Word"),
    }
}

/// The CP map of an edit that replaced, for each `(a, b, len)` in increasing order, the CPs
/// `a..b` (whole paragraphs, `a < b`) with `len` new characters.
#[derive(Debug, Clone, Default)]
pub(super) struct CpMap {
    pub edits: Vec<(u32, u32, u32)>,
}

impl CpMap {
    /// The new CP of `cp`, or `None` when `cp` lies inside replaced paragraphs.
    pub fn map(&self, cp: u32) -> Option<u32> {
        let mut delta = 0i64;
        for &(a, b, len) in &self.edits {
            if cp <= a {
                break;
            }
            if cp < b {
                return None;
            }
            delta += len as i64 - (b - a) as i64;
        }
        u32::try_from(cp as i64 + delta).ok()
    }

    /// The new CP of the character at `cp`, or `None` when that character was replaced. Unlike
    /// [`CpMap::map`], which moves a boundary at the start of replaced paragraphs with them,
    /// the first replaced character is gone.
    pub fn map_char(&self, cp: u32) -> Option<u32> {
        if self.edits.iter().any(|&(a, b, _)| a <= cp && cp < b) {
            return None;
        }
        self.map(cp)
    }

    /// The new CP where the replaced paragraphs holding `cp` start, `None` when `cp` is not
    /// inside replaced paragraphs.
    pub fn start_of(&self, cp: u32) -> Option<u32> {
        let &(a, _, _) = self.edits.iter().find(|e| e.0 < cp && cp < e.1)?;
        self.map(a)
    }
}

/// Moves `PlcfBkf` and `PlcfBkl` (`bkf`, `bkl` in `table`) in place. A bookmark mark outside
/// the replaced paragraphs moves with the CP map; one inside goes where the edited twin has
/// it (`marks`: new CP, start, twin id, which is the bookmark's index in `PlcfBkf`), or, when
/// the edit deleted it, collapses to the start of the replaced paragraphs. Refuses when the
/// PLCs are malformed or the new marks are out of order.
pub(super) fn remap_bookmarks(
    table: &mut [u8],
    bkf: (u32, u32),
    bkl: (u32, u32),
    map: &CpMap,
    marks: &[(u32, bool, String)],
    limit: (u32, u32),
) -> Result<(), SaveError> {
    let refuse = |why: &str| {
        SaveError::new(
            "doc_bookmark_unsupported",
            format!("{why}; bookmarks cannot be saved this way into a .doc yet"),
        )
    };
    let cps = |(fc, lcb): (u32, u32), cb: usize, name: &str| {
        let bad = |why: &str| SaveError::new("doc_structure_unsupported", format!("{name} {why}"));
        let (fc, lcb) = (fc as usize, lcb as usize);
        if lcb < 4 || (lcb - 4) % (4 + cb) != 0 || fc + lcb > table.len() {
            return Err(bad("has an unexpected size"));
        }
        let n = (lcb - 4) / (4 + cb);
        let v: Vec<u32> = (0..=n)
            .map(|i| u32_at(table, fc + i * 4).unwrap_or(0))
            .collect();
        let inside = v.iter().enumerate().all(|(i, cp)| {
            *cp <= if i == n { limit.1 } else { limit.0 } && (i == 0 || v[i - 1] <= *cp)
        });
        if !inside {
            return Err(bad("has CPs out of order"));
        }
        Ok(v)
    };
    let (starts, ends) = (cps(bkf, 4, "PlcfBkf")?, cps(bkl, 0, "PlcfBkl")?);
    let n = starts.len() - 1;
    // The PlcfBkl entry of each bookmark (`BKF.ibkl`).
    let ibkl: Vec<Option<usize>> = (0..n)
        .map(|k| {
            let at = bkf.0 as usize + (n + 1) * 4 + k * 4;
            crate::doc::plc::u16_at(table, at)
                .map(|v| v as i16)
                .and_then(|v| usize::try_from(v).ok())
                .filter(|j| *j + 1 < ends.len())
        })
        .collect();
    let twin = |k: usize, start: bool| {
        marks
            .iter()
            .find(|m| m.1 == start && m.2 == k.to_string())
            .map(|m| m.0)
    };
    let place = |cp: u32, k: Option<usize>, start: bool| -> Result<u32, SaveError> {
        if let Some(c) = map.map_char(cp) {
            return Ok(c);
        }
        // A mark at the first CP of replaced paragraphs goes where the twin has it, when the
        // twin has it there (typing over a paragraph that opens with a bookmark).
        k.and_then(|k| twin(k, start))
            .or_else(|| map.map(cp))
            .or_else(|| map.start_of(cp))
            .ok_or_else(|| refuse("a bookmark could not be placed"))
    };
    let mut new_starts = Vec::with_capacity(n + 1);
    for (k, cp) in starts.iter().enumerate() {
        new_starts.push(place(*cp, (k < n).then_some(k), true)?);
    }
    let mut new_ends = Vec::with_capacity(ends.len());
    for (j, cp) in ends.iter().enumerate() {
        let k = ibkl.iter().position(|i| *i == Some(j));
        new_ends.push(place(*cp, k, false)?);
    }
    let sorted = |v: &[u32]| v.windows(2).all(|w| w[0] <= w[1]);
    let spans = (0..n).all(|k| ibkl[k].is_none_or(|j| new_starts[k] <= new_ends[j]));
    if !sorted(&new_starts) || !sorted(&new_ends) || !spans {
        return Err(refuse("the edit moves bookmarks out of order"));
    }
    for ((fc, _), v) in [(bkf, new_starts), (bkl, new_ends)] {
        for (i, cp) in v.iter().enumerate() {
            let at = fc as usize + i * 4;
            table[at..at + 4].copy_from_slice(&cp.to_le_bytes());
        }
    }
    Ok(())
}

/// Moves the CPs of the PLC `table[fc..fc + lcb]` with `cb`-byte data in place. Its CPs are
/// relative to a story that starts at `start.0` before and `start.1` after the edit, and go
/// up to `limit.0`, the last one up to `limit.1`. Refuses when the PLC is malformed or has a
/// CP inside replaced paragraphs.
#[allow(clippy::too_many_arguments)]
pub(super) fn remap_plc(
    table: &mut [u8],
    (fc, lcb): (u32, u32),
    cb: usize,
    map: &CpMap,
    start: (u32, u32),
    limit: (u32, u32),
    name: &str,
) -> Result<(), SaveError> {
    remap_plc_with(table, (fc, lcb), cb, map, start, limit, name, |_| None)
}

/// [`remap_plc`] with `inside` giving the new CP (story-relative) of a CP inside replaced
/// paragraphs, `None` to refuse.
#[allow(clippy::too_many_arguments)]
pub(super) fn remap_plc_with(
    table: &mut [u8],
    (fc, lcb): (u32, u32),
    cb: usize,
    map: &CpMap,
    start: (u32, u32),
    limit: (u32, u32),
    name: &str,
    mut inside: impl FnMut(u32) -> Option<u32>,
) -> Result<(), SaveError> {
    let bad = |why: &str| SaveError::new("doc_structure_unsupported", format!("{name} {why}"));
    let (fc, lcb) = (fc as usize, lcb as usize);
    if lcb < 4 || (lcb - 4) % (4 + cb) != 0 || fc + lcb > table.len() {
        return Err(bad("has an unexpected size"));
    }
    let n = (lcb - 4) / (4 + cb);
    let mut prev = 0u32;
    for i in 0..=n {
        let at = fc + i * 4;
        let cp = u32_at(table, at).unwrap_or(0);
        if cp < prev || cp > if i == n { limit.1 } else { limit.0 } {
            return Err(bad("has CPs out of order"));
        }
        prev = cp;
        let moved = map
            .map(cp + start.0)
            .and_then(|c| c.checked_sub(start.1))
            .or_else(|| inside(cp))
            .ok_or_else(|| bad("has an entry inside the edited paragraphs"))?;
        table[at..at + 4].copy_from_slice(&moved.to_le_bytes());
    }
    Ok(())
}
