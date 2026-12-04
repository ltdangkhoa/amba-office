//! Moves the references inside BIFF8 (`.xls`) and BIFF12 (`.xlsb`) formula tokens (`rgce`)
//! when rows or columns of one sheet are inserted or deleted, working on the bytes so
//! untouched tokens keep them. The two formats share the tokens; BIFF12 rows are 32-bit, its
//! grid is `XFD1048576` and its string constants are always UTF-16 ([`Edit::biff`]).
//!
//! The rules are Excel's, and the same as the xlsx path ([`crate::verifier::refs::edit_formula`]):
//! - a reference at or after an insertion moves by its size; one past the 65536-row or
//!   256-column grid (BIFF12: 1048576 rows, 16384 columns) becomes `#REF!`, and an area that would cross the edge is clipped to it;
//! - a reference inside a deleted band becomes `#REF!` (`ptgRefErr`, `ptgAreaErr`, the 3D forms
//!   too), an area that crosses the band shrinks, and one after it moves back;
//! - whole columns (rows 1 to 65536) ignore row edits, and whole rows ignore column edits;
//! - 2D references follow only when the formula lives on the edited sheet; 3D references
//!   follow when their EXTERNSHEET entry names exactly the edited sheet of this workbook
//!   (a `Sheet1:Sheet3!` range is left as it is, as Excel does).
//!
//! Every token keeps its length, so `tAttr` jump offsets and the extra data (`rgcb`) stay valid.
//! `ptgRefN`/`ptgAreaN` (offsets from a shared formula's cell) are made absolute first with
//! [`unshare`]; a table (`ptgTbl`), a cached area list (`ptgMemArea`) whose references would
//! move, and unknown tokens are refused with their name.

use super::compile::Biff;
use super::globals::SupBook;

/// Rows or columns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Axis {
    Row,
    Col,
}

/// A row/column edit on sheet `sheet` (zero-based BOUNDSHEET index).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Edit {
    pub sheet: usize,
    pub axis: Axis,
    pub at: u32,
    pub n: u32,
    pub insert: bool,
    /// The token format, which sets the grid and the field widths.
    pub biff: Biff,
}

impl Edit {
    fn max(&self) -> u32 {
        match (self.axis, self.biff) {
            (Axis::Row, Biff::V8) => 65_535,
            (Axis::Row, Biff::V12) => 1_048_575,
            (Axis::Col, Biff::V8) => 255,
            (Axis::Col, Biff::V12) => 16_383,
        }
    }

    /// The new position of `v`, `None` when it is deleted or pushed off the grid.
    pub fn index(&self, v: u32) -> Option<u32> {
        if self.insert {
            let nv = if v >= self.at { v + self.n } else { v };
            (nv <= self.max()).then_some(nv)
        } else if v < self.at {
            Some(v)
        } else if v >= self.at + self.n {
            Some(v - self.n)
        } else {
            None
        }
    }

    /// The new span of `lo..=hi`, `None` when all of it is deleted. A span covering the whole
    /// axis is kept; one pushed past the edge is clipped.
    pub fn span(&self, lo: u32, hi: u32) -> Option<(u32, u32)> {
        let (lo, hi) = (lo.min(hi), lo.max(hi));
        if lo == 0 && hi == self.max() {
            return Some((lo, hi));
        }
        if self.insert {
            let nlo = self.index(lo)?;
            let nhi = if hi >= self.at { hi + self.n } else { hi };
            return Some((nlo, nhi.min(self.max())));
        }
        if lo >= self.at && hi < self.at + self.n {
            return None;
        }
        let nlo = if lo >= self.at + self.n {
            lo - self.n
        } else {
            lo.min(self.at)
        };
        let nhi = if hi >= self.at + self.n {
            hi - self.n
        } else if hi >= self.at {
            self.at - 1
        } else {
            hi
        };
        Some((nlo, nhi))
    }
}

/// Which references of a formula an edit moves.
pub(crate) struct Scope<'a> {
    pub edit: Edit,
    /// The sheet the formula lives on; `None` for a defined name (its 2D references stay).
    pub home: Option<usize>,
    pub externsheets: &'a [(u16, i16, i16)],
    pub supbooks: &'a [SupBook],
}

impl Scope<'_> {
    fn on_sheet_3d(&self, ixti: u16) -> bool {
        self.externsheets
            .get(ixti as usize)
            .is_some_and(|&(book, first, last)| {
                matches!(self.supbooks.get(book as usize), Some(SupBook::Own))
                    && first == last
                    && usize::try_from(first).ok() == Some(self.edit.sheet)
            })
    }
}

fn u16_at(b: &[u8], i: usize) -> u16 {
    u16::from_le_bytes([b[i], b[i + 1]])
}

fn put_u16(b: &mut [u8], i: usize, v: u16) {
    b[i..i + 2].copy_from_slice(&v.to_le_bytes());
}

/// The width of a row field: 2 bytes in BIFF8, 4 in BIFF12.
fn row_width(biff: Biff) -> usize {
    match biff {
        Biff::V8 => 2,
        Biff::V12 => 4,
    }
}

fn get_row(b: &[u8], i: usize, w: usize) -> u32 {
    if w == 2 {
        u16_at(b, i) as u32
    } else {
        u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]])
    }
}

fn put_row(b: &mut [u8], i: usize, w: usize, v: u32) {
    if w == 2 {
        put_u16(b, i, v as u16);
    } else {
        b[i..i + 4].copy_from_slice(&v.to_le_bytes());
    }
}

/// The length of the token at `i` after its id byte, or the token's name when refused.
fn token_len(rgce: &[u8], i: usize, biff: Biff) -> Result<usize, String> {
    let w = row_width(biff);
    let id = rgce[i];
    let base = if (0x20..0x80).contains(&id) {
        id & 0x1F | 0x20
    } else {
        id
    };
    let at = |k: usize| rgce.get(i + k).copied().ok_or("truncated");
    Ok(match base {
        0x01 => 4,
        0x02 => return Err("ptgTbl".into()),
        0x03..=0x16 => 0,
        0x17 if biff == Biff::V12 => 2 + 2 * u16::from_le_bytes([at(1)?, at(2)?]) as usize,
        0x17 => {
            let cch = at(1)? as usize;
            2 + cch * if at(2)? & 1 != 0 { 2 } else { 1 }
        }
        0x18 => return Err(format!("ptg18:{:02X}", at(1)?)),
        0x19 => {
            let w = u16::from_le_bytes([at(2)?, at(3)?]) as usize;
            3 + if at(1)? & 0x04 != 0 { 2 * (w + 1) } else { 0 }
        }
        0x1C | 0x1D => 1,
        0x1E => 2,
        0x1F => 8,
        0x20 => 7 * w / 2,
        0x21 => 2,
        0x22 => 3,
        0x23 => 4,
        0x24 | 0x2A | 0x2C => w + 2,
        0x25 | 0x2B | 0x2D => 2 * w + 4,
        0x26..=0x28 => 6,
        0x29 | 0x2E | 0x2F => 2,
        0x39 => 6,
        0x3A | 0x3C => w + 4,
        0x3B | 0x3D => 2 * w + 6,
        _ => return Err(format!("ptg{id:02X}")),
    })
}

/// Calls `f(index, base id)` for every token, in order.
fn walk(
    rgce: &[u8],
    biff: Biff,
    mut f: impl FnMut(usize, u8) -> Result<(), String>,
) -> Result<(), String> {
    let mut i = 0;
    while i < rgce.len() {
        let id = rgce[i];
        let base = if (0x20..0x80).contains(&id) {
            id & 0x1F | 0x20
        } else {
            id
        };
        let len = token_len(rgce, i, biff)?;
        if i + 1 + len > rgce.len() {
            return Err("truncated".into());
        }
        f(i, base)?;
        i += 1 + len;
    }
    Ok(())
}

/// Turns the token at `i` into its `#REF!` form, keeping its class and length.
fn to_error(b: &mut [u8], i: usize, delta: u8) {
    b[i] += delta;
}

/// One cell reference (row, col with its flag bits) at `r`/`c`, moved or turned into `#REF!`.
fn shift_cell(b: &mut [u8], i: usize, r: usize, edit: &Edit, delta: u8) {
    let w = row_width(edit.biff);
    let c = r + w;
    let (row, col) = (get_row(b, r, w), u16_at(b, c));
    let (v, flags) = match edit.axis {
        Axis::Row => (row, 0),
        Axis::Col => ((col & 0x3FFF) as u32, col & 0xC000),
    };
    match edit.index(v) {
        Some(nv) if edit.axis == Axis::Row => put_row(b, r, w, nv),
        Some(nv) => put_u16(b, c, nv as u16 | flags),
        None => to_error(b, i, delta),
    }
}

/// One area (r1, r2, c1, c2 from `at`), moved, clipped or turned into `#REF!`.
fn shift_area(b: &mut [u8], i: usize, at: usize, edit: &Edit, delta: u8) {
    let w = row_width(edit.biff);
    let rows = edit.axis == Axis::Row;
    let (lo_at, hi_at) = if rows {
        (at, at + w)
    } else {
        (at + 2 * w, at + 2 * w + 2)
    };
    let (a, z) = if rows {
        (get_row(b, lo_at, w), get_row(b, hi_at, w))
    } else {
        (u16_at(b, lo_at) as u32, u16_at(b, hi_at) as u32)
    };
    let mask = if rows { u32::MAX } else { 0x3FFF };
    let (va, vz) = (a & mask, z & mask);
    match edit.span(va, vz) {
        Some((lo, hi)) => {
            let (na, nz) = if va <= vz { (lo, hi) } else { (hi, lo) };
            if rows {
                put_row(b, lo_at, w, na);
                put_row(b, hi_at, w, nz);
            } else {
                put_u16(b, lo_at, (na | (a & !mask)) as u16);
                put_u16(b, hi_at, (nz | (z & !mask)) as u16);
            }
        }
        None => to_error(b, i, delta),
    }
}

/// `rgce` with its references moved by `scope`, or `None` when nothing in it changes.
pub(crate) fn shift(rgce: &[u8], scope: &Scope) -> Result<Option<Vec<u8>>, String> {
    let mut out = rgce.to_vec();
    let edit = &scope.edit;
    let home = scope.home == Some(edit.sheet);
    let mut mem_area = false;
    walk(rgce, edit.biff, |i, base| {
        match base {
            0x24 if home => shift_cell(&mut out, i, i + 1, edit, 6),
            0x25 if home => shift_area(&mut out, i, i + 1, edit, 6),
            0x2C | 0x2D if home => return Err("ptgRefN on the edited sheet".into()),
            0x3A if scope.on_sheet_3d(u16_at(rgce, i + 1)) => {
                shift_cell(&mut out, i, i + 3, edit, 2)
            }
            0x3B if scope.on_sheet_3d(u16_at(rgce, i + 1)) => {
                shift_area(&mut out, i, i + 3, edit, 2)
            }
            0x26 => mem_area = true,
            _ => {}
        }
        Ok(())
    })?;
    if out == rgce {
        return Ok(None);
    }
    if mem_area {
        return Err("ptgMemArea".into());
    }
    Ok(Some(out))
}

/// `rgce` with every 3D reference through one of the external-sheet entries `gone` (those of
/// a deleted sheet) turned into its `#REF!` form, or `None` when it has none.
pub(crate) fn drop_sheet(rgce: &[u8], gone: &[u16], biff: Biff) -> Result<Option<Vec<u8>>, String> {
    let mut out = rgce.to_vec();
    walk(rgce, biff, |i, base| {
        if matches!(base, 0x3A | 0x3B) && gone.contains(&u16_at(rgce, i + 1)) {
            to_error(&mut out, i, 2);
        }
        Ok(())
    })?;
    Ok((out != rgce).then_some(out))
}

/// `rgce` with its relative references moved by (`drow`, `dcol`), stopping at the first row
/// and column, as when a formula anchored to a range moves to another first cell (the
/// xlsx path's `RefEdit::Translate`). Absolute parts and `#REF!` tokens stay.
pub(crate) fn translate(rgce: &[u8], drow: i64, dcol: i64, biff: Biff) -> Result<Vec<u8>, String> {
    let w = row_width(biff);
    let mut out = rgce.to_vec();
    let fix = |b: &mut [u8], r: usize, c: usize| {
        let col = u16_at(b, c);
        if col & 0x8000 != 0 {
            let row = (get_row(b, r, w) as i64 + drow).max(0) as u32;
            put_row(b, r, w, row);
        }
        if col & 0x4000 != 0 {
            let nc = ((col & 0x3FFF) as i64 + dcol).max(0) as u16;
            put_u16(b, c, nc | (col & 0xC000));
        }
    };
    walk(rgce, biff, |i, base| {
        match base {
            0x24 => fix(&mut out, i + 1, i + 1 + w),
            0x25 => {
                fix(&mut out, i + 1, i + 1 + 2 * w);
                fix(&mut out, i + 1 + w, i + 3 + 2 * w);
            }
            0x3A => fix(&mut out, i + 3, i + 3 + w),
            0x3B => {
                fix(&mut out, i + 3, i + 3 + 2 * w);
                fix(&mut out, i + 3 + w, i + 5 + 2 * w);
            }
            0x2C | 0x2D => return Err("ptgRefN in an anchored formula".into()),
            _ => {}
        }
        Ok(())
    })?;
    Ok(out)
}

/// Runs `f` on `rgce` with its `ptgRefN`/`ptgAreaN` made absolute for the cell `from`
/// ([`unshare`]), then makes those tokens relative again to the cell `to`: a validation or
/// conditional format rule writes them from the first cell of its range, which may move.
/// A token `f` turned into `#REF!` stays so.
pub(crate) fn rebase(
    rgce: &[u8],
    from: (u32, u16),
    to: (u32, u16),
    biff: Biff,
    f: impl FnOnce(&[u8]) -> Result<Vec<u8>, String>,
) -> Result<Vec<u8>, String> {
    let mut relative = Vec::new();
    walk(rgce, biff, |i, base| {
        if matches!(base, 0x2C | 0x2D) {
            relative.push(i);
        }
        Ok(())
    })?;
    let mut out = f(&unshare(rgce, from, biff)?)?;
    let w = row_width(biff);
    let fix = |b: &mut [u8], r: usize, c: usize| {
        let col = u16_at(b, c);
        if col & 0x8000 != 0 {
            let off = get_row(b, r, w) as i64 - to.0 as i64;
            put_row(
                b,
                r,
                w,
                off as i32 as u32 & if w == 2 { 0xFFFF } else { u32::MAX },
            );
        }
        if col & 0x4000 != 0 {
            let off = (col & 0x3FFF) as i64 - to.1 as i64;
            let v = match biff {
                Biff::V8 => off as i8 as u8 as u16,
                Biff::V12 => off as i16 as u16 & 0x3FFF,
            };
            put_u16(b, c, v | (col & 0xC000));
        }
    };
    for i in relative {
        match out[i] & 0x1F | 0x20 {
            0x24 => {
                out[i] += 8;
                fix(&mut out, i + 1, i + 1 + w);
            }
            0x25 => {
                out[i] += 8;
                fix(&mut out, i + 1, i + 1 + 2 * w);
                fix(&mut out, i + 1 + w, i + 3 + 2 * w);
            }
            _ => {}
        }
    }
    Ok(out)
}

/// A shared formula's tokens made absolute for the cell `base`: `ptgRefN`/`ptgAreaN` become
/// `ptgRef`/`ptgArea` with the same class, so the cell can hold its own formula.
pub(crate) fn unshare(rgce: &[u8], base: (u32, u16), biff: Biff) -> Result<Vec<u8>, String> {
    let w = row_width(biff);
    let (rows, cols): (i64, i64) = match biff {
        Biff::V8 => (65_536, 256),
        Biff::V12 => (1_048_576, 16_384),
    };
    let mut out = rgce.to_vec();
    let fix = |b: &mut [u8], r: usize, c: usize| {
        let (row, col) = (get_row(b, r, w), u16_at(b, c));
        let nr = if col & 0x8000 != 0 {
            let off = if w == 2 {
                row as u16 as i16 as i64
            } else {
                row as i32 as i64
            };
            (base.0 as i64 + off).rem_euclid(rows) as u32
        } else {
            row
        };
        let nc = if col & 0x4000 != 0 {
            let off = match biff {
                Biff::V8 => (col & 0xFF) as u8 as i8 as i64,
                // A 14-bit signed offset.
                Biff::V12 => (((col & 0x3FFF) << 2) as i16 >> 2) as i64,
            };
            (base.1 as i64 + off).rem_euclid(cols) as u16
        } else {
            col & 0x3FFF
        };
        put_row(b, r, w, nr);
        put_u16(b, c, nc | (col & 0xC000));
    };
    walk(rgce, biff, |i, base_id| {
        match base_id {
            0x2C => {
                out[i] -= 8;
                fix(&mut out, i + 1, i + 1 + w);
            }
            0x2D => {
                out[i] -= 8;
                fix(&mut out, i + 1, i + 1 + 2 * w);
                fix(&mut out, i + 1 + w, i + 3 + 2 * w);
            }
            0x2E | 0x2F => return Err("ptgMemAreaN".into()),
            _ => {}
        }
        Ok(())
    })?;
    Ok(out)
}

#[cfg(test)]
#[path = "tests_shift.rs"]
mod tests;
