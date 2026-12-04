//! Sheet records that name cell ranges, under a row or column edit (BIN31), moved the way
//! the xlsx twin moves `dataValidation`, `conditionalFormatting` and `hyperlink`:
//!
//! - data validation (DV, counted by DVAL), conditional formats (CONDFMT with its CF rules,
//!   CONDFMT12 with its CF12 rules, CFEX), hyperlinks (HLINK, HLINKTOOLTIP), and protected ranges
//!   and ignored errors (FEAT with isf 2 or 3): their ranges move with the edit, a range
//!   wholly on deleted rows or columns leaves, and a record left with no range leaves (a
//!   CONDFMT with its rules, a DV with DVAL's count);
//! - their formulas move with the shared token shifter ([`shift::shift`]). A rule's relative
//!   references are written for the first cell of its range: when a deletion removes that
//!   cell they are first moved to the new first cell, as `refs::edit_anchored_formula` does.
//!   Their `ptgRefN` tokens are offsets from that cell, so they are made absolute, moved,
//!   and made relative to the new first cell ([`shift::rebase`]);
//! - colour scales, data bars and icon sets (CF12 types 3, 4 and 6, BIN34) keep more formulas
//!   in their thresholds ([MS-XLS] CFVO in CFGradient, CFDatabar and CFMultistate); they move
//!   like the rule's own formulas.
//!
//! [`layout`] says where a record's ranges and formulas are; the `.xls` gate reads the same
//! layout and checks the moved values with the xlsx path's text rules.

use super::compile::Biff;
use super::shift::{self, Axis, Edit, Scope};

pub(crate) const DVAL: u16 = 0x01B2;
pub(crate) const DV: u16 = 0x01BE;
pub(crate) const CONDFMT: u16 = 0x01B0;
pub(crate) const CF: u16 = 0x01B1;
pub(crate) const CONDFMT12: u16 = 0x0879;
pub(crate) const CF12: u16 = 0x087A;
/// CFEX: settings of a CONDFMT rule written by Excel 2007, under its range's bounding box.
pub(crate) const CFEX: u16 = 0x087B;
pub(crate) const HLINK: u16 = 0x01B8;
pub(crate) const HLINKTOOLTIP: u16 = 0x0800;
pub(crate) const FEAT: u16 = 0x0868;

/// A `Ref8U`: first row, last row, first column, last column.
pub(crate) type Rect = [u16; 4];

/// How a record stores its ranges.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    /// `SqRefU`: a count, then the rectangles.
    Sqref,
    /// One rectangle.
    One,
    /// FEAT: the count at offset 19, the rectangles at 27.
    Feat,
}

/// Where a record keeps its ranges and formulas.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Layout {
    /// The bytes holding the ranges, how, and the rectangles.
    pub rects: Option<(usize, usize, Kind, Vec<Rect>)>,
    /// Formula tokens as (offset, length).
    pub formulas: Vec<(usize, usize)>,
    /// Fields that follow from the ranges (a bounding box, a count) as (offset, length).
    pub derived: Vec<(usize, usize)>,
}

fn u16_at(b: &[u8], i: usize) -> u16 {
    b.get(i..i + 2)
        .map_or(0, |x| u16::from_le_bytes([x[0], x[1]]))
}

fn put_u16(b: &mut [u8], i: usize, v: u16) {
    b[i..i + 2].copy_from_slice(&v.to_le_bytes());
}

fn rect_at(b: &[u8], at: usize) -> Rect {
    std::array::from_fn(|k| u16_at(b, at + 2 * k))
}

fn rect_list(b: &[u8], at: usize, n: usize) -> Option<Vec<Rect>> {
    (at + 8 * n <= b.len()).then(|| (0..n).map(|i| rect_at(b, at + 8 * i)).collect())
}

fn sqref(b: &[u8], at: usize) -> Option<(usize, usize, Kind, Vec<Rect>)> {
    let n = u16_at(b, at) as usize;
    let rects = rect_list(b, at + 2, n)?;
    Some((at, at + 2 + 8 * n, Kind::Sqref, rects))
}

fn one(b: &[u8], at: usize) -> Option<(usize, usize, Kind, Vec<Rect>)> {
    (at + 8 <= b.len()).then(|| (at, at + 8, Kind::One, vec![rect_at(b, at)]))
}

/// A DV's formulas and range: four strings, two formulas (`cce`, unused, tokens), the sqref.
fn dv(b: &[u8]) -> Option<Layout> {
    let mut at = 4;
    for _ in 0..4 {
        let cch = u16_at(b, at) as usize;
        let wide = *b.get(at + 2)? & 1 != 0;
        at += 3 + cch * if wide { 2 } else { 1 };
    }
    let mut formulas = Vec::new();
    for _ in 0..2 {
        let cce = u16_at(b, at) as usize;
        formulas.push((at + 4, cce));
        at += 4 + cce;
    }
    Some(Layout {
        rects: Some(sqref(b, at)?),
        formulas,
        derived: Vec::new(),
    })
}

/// The formula of each threshold (CFVO: type, `cce`, tokens, then an Xnum for a number,
/// percent or percentile without formula; the minimum and maximum have none) of a colour
/// scale (CFGradient), data bar (CFDatabar) or icon set (CFMultistate), which fills the rest
/// of a CF12 from `at`. `None` when the bytes do not end exactly with the last item.
fn thresholds(ct: u8, b: &[u8], at: usize) -> Option<Vec<(usize, usize)>> {
    let mut spans = Vec::new();
    let mut cfvo = |at: usize| -> Option<usize> {
        let kind = *b.get(at)?;
        let cce = u16_at(b, at + 1) as usize;
        spans.push((at + 3, cce));
        let value = cce == 0 && !matches!(kind, 2 | 3);
        Some(at + 3 + cce + if value { 8 } else { 0 })
    };
    // Each kind starts with unused (2) and reserved (1) bytes.
    let end = match ct {
        // cInterpCurve, cGradientCurve, flags; each interpolation point is a CFVO and an
        // Xnum, each gradient point an Xnum and a 16-byte CFColor.
        3 => {
            let (interp, curve) = (*b.get(at + 3)? as usize, *b.get(at + 4)? as usize);
            let mut p = at + 6;
            for _ in 0..interp {
                p = cfvo(p)? + 8;
            }
            p + curve * 24
        }
        // Flags, iPercentMin, iPercentMax, a 16-byte CFColor, then two CFVOs.
        4 => {
            let p = cfvo(at + 22)?;
            cfvo(p)?
        }
        // cStates, iIconSet, flags; each state is a CFVO, fEqual and 4 unused bytes.
        6 => {
            let mut p = at + 6;
            for _ in 0..*b.get(at + 3)? {
                p = cfvo(p)? + 5;
            }
            p
        }
        _ => return Some(spans),
    };
    (end == b.len()).then_some(spans)
}

/// A CF12's two formulas, `fmlaActive` and any thresholds' formulas, after its header, type,
/// sizes and DXFN12 (an empty one is `cbdxf` 0 and 2 unused bytes); the thresholds follow
/// fStopIfTrue, ipriority, icfTemplate, cbTemplateParm and the template parameters.
fn cf12(b: &[u8]) -> Option<Layout> {
    let (cce1, cce2) = (u16_at(b, 14) as usize, u16_at(b, 16) as usize);
    let cbdxf = u32::from_le_bytes(b.get(18..22)?.try_into().ok()?) as usize;
    let at = 22 + if cbdxf == 0 { 2 } else { cbdxf };
    let active = at + cce1 + cce2;
    let cce3 = u16_at(b, active) as usize;
    let mut formulas = vec![(at, cce1), (at + cce1, cce2), (active + 2, cce3)];
    let rest = active + 2 + cce3;
    if rest > b.len() {
        return None;
    }
    if matches!(b[12], 3 | 4 | 6) {
        let params = *b.get(rest + 5)? as usize;
        formulas.extend(thresholds(b[12], b, rest + 6 + params)?);
    }
    Some(Layout {
        rects: None,
        formulas,
        derived: if u16_at(b, 2) & 1 != 0 {
            vec![(4, 8)]
        } else {
            Vec::new()
        },
    })
}

/// The layout of a range record, `None` for another record or one that cannot be read.
pub(crate) fn layout(id: u16, b: &[u8]) -> Option<Layout> {
    let l = match id {
        DVAL => Layout {
            derived: vec![(14, 4)],
            ..Layout::default()
        },
        DV => dv(b)?,
        CONDFMT => Layout {
            rects: Some(sqref(b, 12)?),
            derived: vec![(4, 8)],
            ..Layout::default()
        },
        CONDFMT12 => Layout {
            rects: Some(sqref(b, 24)?),
            derived: vec![(4, 8), (16, 8)],
            ..Layout::default()
        },
        CF => {
            let (cce1, cce2) = (u16_at(b, 2) as usize, u16_at(b, 4) as usize);
            let at = b.len().checked_sub(cce1 + cce2)?;
            (at >= 6).then_some(())?;
            Layout {
                formulas: vec![(at, cce1), (at + cce1, cce2)],
                ..Layout::default()
            }
        }
        CF12 => cf12(b)?,
        CFEX => Layout {
            rects: Some(one(b, 4)?),
            ..Layout::default()
        },
        HLINK => Layout {
            rects: Some(one(b, 0)?),
            ..Layout::default()
        },
        HLINKTOOLTIP => Layout {
            rects: Some(one(b, 2)?),
            ..Layout::default()
        },
        FEAT if matches!(u16_at(b, 12), 2 | 3) => {
            let n = u16_at(b, 19) as usize;
            Layout {
                rects: Some((27, 27 + 8 * n, Kind::Feat, rect_list(b, 27, n)?)),
                derived: vec![(19, 2)],
                ..Layout::default()
            }
        }
        _ => return None,
    };
    let fits = l.formulas.iter().all(|&(at, n)| at + n <= b.len())
        && l.derived.iter().all(|&(at, n)| at + n <= b.len());
    fits.then_some(l)
}

/// The record is one this module moves under a row or column edit.
pub(crate) fn owns(id: u16, body: &[u8]) -> bool {
    match id {
        DVAL | DV | CONDFMT | CF | CONDFMT12 | CF12 | CFEX | HLINK | HLINKTOOLTIP => true,
        FEAT => matches!(u16_at(body, 12), 2 | 3),
        _ => false,
    }
}

/// What a range record is, in the owner's terms.
pub(crate) fn what(id: u16) -> &'static str {
    match id {
        DVAL | DV => "data validation",
        CONDFMT | CF | CONDFMT12 | CF12 | CFEX => "conditional formats",
        HLINK | HLINKTOOLTIP => "links",
        _ => "protected ranges or ignored errors",
    }
}

/// The rectangles after the edit, in order; those wholly deleted leave.
fn moved(rects: &[Rect], edit: &Edit) -> Vec<Rect> {
    let rows = edit.axis == Axis::Row;
    rects
        .iter()
        .filter_map(|r| {
            let (lo, hi) = if rows { (0, 1) } else { (2, 3) };
            let (a, z) = edit.span(r[lo] as u32, r[hi] as u32)?;
            let mut n = *r;
            n[lo] = a as u16;
            n[hi] = z as u16;
            Some(n)
        })
        .collect()
}

fn bound(rects: &[Rect]) -> Rect {
    rects.iter().skip(1).fold(rects[0], |b, r| {
        [
            b[0].min(r[0]),
            b[1].max(r[1]),
            b[2].min(r[2]),
            b[3].max(r[3]),
        ]
    })
}

/// How far a rule's relative references move when a deletion removes the first cell of its
/// range: from that cell to the original position of the new first cell.
fn reanchor(old: &[Rect], new: &[Rect], edit: &Edit) -> Option<(i64, i64)> {
    let (a, b) = (old.first()?, new.first()?);
    let rows = edit.axis == Axis::Row;
    let pos = if rows { a[0] } else { a[2] } as u32;
    if edit.insert || edit.index(pos).is_some() {
        return None;
    }
    let orig = |v: u16, on: bool| {
        let v = v as u32;
        if on && v >= edit.at {
            v + edit.n
        } else {
            v
        }
    };
    let (r, c) = (orig(b[0], rows), orig(b[2], !rows));
    Some((r as i64 - a[0] as i64, c as i64 - a[2] as i64))
}

fn write_rects(
    body: &[u8],
    (at, end, kind, _): &(usize, usize, Kind, Vec<Rect>),
    new: &[Rect],
) -> Vec<u8> {
    let mut out = body[..*at].to_vec();
    if *kind == Kind::Sqref {
        out.extend((new.len() as u16).to_le_bytes());
    }
    for r in new {
        out.extend(r.iter().flat_map(|v| v.to_le_bytes()));
    }
    out.extend_from_slice(&body[*end..]);
    if *kind == Kind::Feat {
        put_u16(&mut out, 19, new.len() as u16);
    }
    out
}

/// The first cell of a rule's range before and after the edit, and how far its relative
/// references move when a deletion removed the first one ([`reanchor`]).
#[derive(Clone, Copy, Debug, Default)]
struct Anchor {
    from: (u32, u16),
    to: (u32, u16),
    by: Option<(i64, i64)>,
}

impl Anchor {
    fn new(old: &[Rect], new: &[Rect], edit: &Edit) -> Option<Self> {
        let (a, b) = (old.first()?, new.first()?);
        Some(Self {
            from: (a[0] as u32, a[2]),
            to: (b[0] as u32, b[2]),
            by: reanchor(old, new, edit),
        })
    }
}

/// Moves the formulas of a range record. With an anchor, `ptgRefN` tokens are offsets from
/// its first cell ([`shift::rebase`]) and relative references are re-anchored first.
fn move_formulas(
    body: &mut [u8],
    spans: &[(usize, usize)],
    anchor: Option<Anchor>,
    scope: &Scope,
) -> Result<bool, String> {
    let mut changed = false;
    let moved = |rgce: &[u8], by: Option<(i64, i64)>| -> Result<Vec<u8>, String> {
        let t = match by {
            Some((dr, dc)) => shift::translate(rgce, dr, dc, Biff::V8)?,
            None => rgce.to_vec(),
        };
        Ok(shift::shift(&t, scope)?.unwrap_or(t))
    };
    for &(at, n) in spans {
        let rgce = &mut body[at..at + n];
        let new = match anchor {
            Some(a) => shift::rebase(rgce, a.from, a.to, Biff::V8, |t| moved(t, a.by))?,
            None => moved(rgce, None)?,
        };
        if new != rgce {
            rgce.copy_from_slice(&new);
            changed = true;
        }
    }
    Ok(changed)
}

/// Moves 3D references to the edited sheet in a range record of another sheet; `true` when
/// any changed.
pub(crate) fn move_elsewhere(id: u16, body: &mut [u8], scope: &Scope) -> Result<bool, String> {
    match layout(id, body) {
        Some(l) => move_formulas(body, &l.formulas, None, scope),
        None => Ok(false),
    }
}

/// The range records of the edited sheet, moved one by one in stream order: a CONDFMT's
/// state carries to its rules.
#[derive(Default)]
pub(crate) struct Mover {
    /// Rules left to drop after a CONDFMT that left.
    drop_rules: usize,
    /// The new bounding box and the anchor of the last CONDFMT or CONDFMT12.
    bound: Option<Rect>,
    anchor: Option<Anchor>,
    /// DV records that left, so DVAL's count must follow.
    pub dropped_dvs: usize,
}

impl Mover {
    /// Moves one record; `Ok(false)` when it leaves.
    pub fn step(&mut self, id: u16, body: &mut Vec<u8>, scope: &Scope) -> Result<bool, String> {
        let edit = &scope.edit;
        if matches!(id, CF | CF12) && self.drop_rules > 0 {
            self.drop_rules -= 1;
            return Ok(false);
        }
        let l = layout(id, body).ok_or_else(|| format!("{} that cannot be read", what(id)))?;
        let Some(rects) = &l.rects else {
            // DVAL, CF, CF12: formulas only, anchored to the last CONDFMT.
            move_formulas(body, &l.formulas, self.anchor, scope)?;
            if let (CF12, Some(b), Some(&(at, _))) = (id, self.bound, l.derived.first()) {
                for (k, v) in b.iter().enumerate() {
                    put_u16(body, at + 2 * k, *v);
                }
            }
            return Ok(true);
        };
        let new = moved(&rects.3, edit);
        if new.is_empty() && !rects.3.is_empty() {
            match id {
                CONDFMT => self.drop_rules = u16_at(body, 0) as usize,
                CONDFMT12 => self.drop_rules = u16_at(body, 12) as usize,
                DV => self.dropped_dvs += 1,
                _ => {}
            }
            return Ok(false);
        }
        if new == rects.3 && !matches!(id, DV | CONDFMT | CONDFMT12) {
            return Ok(true);
        }
        let anchor = Anchor::new(&rects.3, &new, edit);
        move_formulas(body, &l.formulas, anchor, scope)?;
        let mut out = write_rects(body, rects, &new);
        if matches!(id, CONDFMT | CONDFMT12) {
            let b = bound(&new);
            for &(at, _) in &l.derived {
                if id == CONDFMT12 && at == 4 && u16_at(&out, 2) & 1 == 0 {
                    continue;
                }
                for (k, v) in b.iter().enumerate() {
                    put_u16(&mut out, at + 2 * k, *v);
                }
            }
            self.bound = Some(b);
            self.anchor = anchor;
            self.drop_rules = 0;
        }
        *body = out;
        Ok(true)
    }
}

#[cfg(test)]
#[path = "tests_ranges.rs"]
mod tests;
