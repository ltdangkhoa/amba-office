//! Structural edits on the original `Workbook` stream: insert and delete rows and columns,
//! add, rename, delete and reorder sheets. [`apply`] replays the edit scope's steps on the
//! BIFF records, so the converted result matches the xlsx twin after the same steps; the
//! cell save ([`super::save`]) then writes the cells the batch declared on top.
//!
//! Owned here, besides the records [`super::save`] owns:
//! - on the edited sheet: cell records (moved, or dropped when deleted; a MULRK/MULBLANK is
//!   split on a column edit), ROW, COLINFO, MERGEDCELLS, ARRAY ranges; shared formulas are
//!   unshared into the cells first, since their offsets differ per cell after an edit;
//! - notes, drawing anchors, page breaks and form control links on the edited sheet
//!   ([`super::anchors`]);
//! - data validation, conditional formats, hyperlinks and protected ranges on the edited
//!   sheet ([`super::ranges`]); an autofilter moves by its `_FilterDatabase` name, and the
//!   edit is refused when it deletes the header row or changes the filter's columns;
//! - chart series and title ranges (BRAI) in every chart substream, and form control links
//!   on other sheets, by the same token shifter;
//! - formula tokens everywhere ([`super::shift`]): cells and names that refer to the edited
//!   sheet, by 2D reference on that sheet or by 3D reference from anywhere;
//! - pivot tables (X2P-P3, [`super::pivots`]): SxView moves with an edit around the table,
//!   the cache source (DConRef) grows, shrinks or moves with an edit on its sheet and
//!   follows a rename; every other pivot record and the cache storage stay byte for byte;
//! - BOUNDSHEET (name, order), the own SUPBOOK sheet count, EXTERNSHEET sheet indexes,
//!   sheet-level NAME indexes and WINDOW1's active and first tab.
//!
//! A 3D reference goes through an EXTERNSHEET entry, so renaming or reordering sheets never
//! touches formula tokens, and deleting a sheet turns references to it into `#REF!` by
//! marking its entries deleted.
//!
//! Refused with `xls_structure_unsupported` and the reason, leaving the file untouched, when
//! the edit would have to move references we do not own (§2.3 `refs_unknown`): a row or
//! column edit on a sheet with smart tags, inside a pivot table, or one that deletes a note's
//! cell;
//! deleting or moving a sheet with a chart or pivot table, or with its own defined names;
//! workbooks with Excel 5 macro modules; data tables (`ptgTbl`).
//!
//! Custom views (BIN34) are kept and follow the edit the way the sheet's own settings do. A
//! view is a USERSVIEWBEGIN … USERSVIEWEND block on each sheet ([MS-XLS] UserSViewBegin) plus
//! a USERBVIEW in the globals; the block holds the view's copies of sheet records
//! (SELECTION, PANE, page breaks, print setup, AUTOFILTERINFO/AUTOFILTER), and its print
//! area, print titles, filter range and hidden rows and columns are the global names
//! `Z_<guid>_.wvu.*`. The names move with every other name, the page breaks with the
//! sheet's, the filter records are checked like the sheet's, and the view position
//! (USERSVIEWBEGIN's top-left cell and pane, SELECTION, PANE) is kept as WINDOW2, PANE and
//! SELECTION of the sheet are.

use std::collections::BTreeMap;

use crate::verifier::refs::{self, RefEdit};

use super::anchors;
use super::biff_write as bw;
use super::globals::SupBook;
use super::layout_out::Change;
use super::pivots;
use super::ranges::{self, Rect};
use super::save::{self, substream, Edits, SaveError, CELLS, MULBLANK, MULRK};
use super::shift::{self, Axis, Edit, Scope};
use crate::xlsx::scope::{EditScope, Step};

const BOF: u16 = 0x0809;
const EOF: u16 = 0x000A;
const BOUNDSHEET: u16 = 0x0085;
const EXTERNSHEET: u16 = 0x0017;
const NAME: u16 = 0x0018;
const SUPBOOK: u16 = 0x01AE;
const WINDOW1: u16 = 0x003D;
const COLINFO: u16 = 0x007D;
const MERGEDCELLS: u16 = 0x00E5;
const SHRFMLA: u16 = 0x04BC;
const ARRAY: u16 = 0x0221;
const TABLE: u16 = 0x0236;
const BRAI: u16 = 0x1051;
/// BRAI: id, rt, grbit, ifmt, then the formula's cce and tokens.
const BRAI_RGCE: usize = 8;
const SXVIEW: u16 = 0x00B0;
const NOTE: u16 = 0x001C;
const OBJ: u16 = 0x005D;
const MSODRAWING: u16 = 0x00EC;
const TXO: u16 = 0x01B6;

/// Sheet records that hold no cell reference, or whose references this module moves.
const SAFE: &[u16] = &[
    BOF,
    EOF,
    0x000C,
    0x000D,
    0x000F,
    0x0010,
    0x0011,
    0x005F,
    0x002A,
    0x002B,
    0x0082,
    0x0080,
    0x0225,
    0x0081,
    0x0014,
    0x0015,
    0x0083,
    0x0084,
    0x0026,
    0x0027,
    0x0028,
    0x0029,
    0x00A1,
    0x0012,
    0x0063,
    0x00DD,
    0x0013,
    0x0055,
    COLINFO,
    bw::DIMENSIONS,
    bw::INDEX,
    0x023E,
    0x00A0,
    0x0041,
    0x001D,
    MERGEDCELLS,
    0x00EF,
    0x0099,
    0x0862,
    0x0867,
    0x089C,
    0x088B,
    0x01BA,
    0x004D,
    NOTE,
    OBJ,
    MSODRAWING,
    TXO,
    0x00ED,
    // EntExU2 (an application cache readers ignore), Uncalced, PrintSize, DropDownObjIds
    // (object ids), BkHim (the background picture).
    0x01C2,
    0x005E,
    0x0033,
    0x0874,
    0x00E9,
    anchors::ROW_BREAKS,
    anchors::COL_BREAKS,
];

fn err(reason: impl Into<String>) -> SaveError {
    SaveError {
        code: "xls_structure_unsupported",
        reason: reason.into(),
    }
}

fn u16_at(b: &[u8], i: usize) -> u16 {
    b.get(i..i + 2)
        .map_or(0, |x| u16::from_le_bytes([x[0], x[1]]))
}

fn put_u16(b: &mut [u8], i: usize, v: u16) {
    b[i..i + 2].copy_from_slice(&v.to_le_bytes());
}

/// One record: id and body.
#[derive(Clone, Debug)]
pub(super) struct Rec {
    pub(super) id: u16,
    pub(super) body: Vec<u8>,
}

pub(super) fn records(bytes: &[u8]) -> Result<Vec<(Rec, u32)>, SaveError> {
    Ok(substream(bytes, 0)?
        .iter()
        .map(|r| {
            (
                Rec {
                    id: r.id,
                    body: r.body(bytes).to_vec(),
                },
                r.depth,
            )
        })
        .collect())
}

fn serialize<'a>(recs: impl IntoIterator<Item = &'a Rec>) -> Vec<u8> {
    let mut out = Vec::new();
    for r in recs {
        out.extend(bw::rec(r.id, &r.body));
    }
    out
}

/// A sheet substream: its bytes, and where they started in the original stream while they
/// are unchanged (only INDEX holds absolute offsets then).
pub(super) struct Sub {
    pub(super) bytes: Vec<u8>,
    original_at: Option<usize>,
}

impl Sub {
    pub(super) fn set(&mut self, recs: &[(Rec, u32)]) {
        self.bytes = serialize(recs.iter().map(|(r, _)| r));
        self.original_at = None;
    }

    fn holds(&self, ids: &[u16]) -> bool {
        records(&self.bytes).is_ok_and(|recs| {
            recs.iter()
                .any(|(r, d)| ids.contains(&r.id) || (r.id == BOF && *d > 1))
        })
    }
}

/// The Workbook stream as globals plus one substream per BOUNDSHEET, in BOUNDSHEET order.
pub(super) struct Wb {
    pub(super) globals: Vec<Rec>,
    pub(super) sheets: Vec<Sub>,
    tail: Vec<u8>,
}

impl Wb {
    pub(super) fn parse(stream: &[u8]) -> Result<Self, SaveError> {
        let globals = records(stream)?;
        let mut sheets = Vec::new();
        let mut end = substream(stream, 0)?.last().map_or(0, |r| r.end);
        for (r, _) in globals.iter().filter(|(r, _)| r.id == BOUNDSHEET) {
            if r.body.get(5) == Some(&6) {
                return Err(err("the workbook has Excel 5 macro modules"));
            }
            let at = u32::from_le_bytes(r.body[..4].try_into().unwrap_or([0; 4])) as usize;
            let recs = substream(stream, at)?;
            let stop = recs.last().map_or(at, |r| r.end);
            end = end.max(stop);
            sheets.push(Sub {
                bytes: stream[at..stop].to_vec(),
                original_at: Some(at),
            });
        }
        Ok(Self {
            globals: globals.into_iter().map(|(r, _)| r).collect(),
            sheets,
            tail: stream[end.min(stream.len())..].to_vec(),
        })
    }

    fn bound_indexes(&self) -> Vec<usize> {
        (0..self.globals.len())
            .filter(|&i| self.globals[i].id == BOUNDSHEET)
            .collect()
    }

    fn names(&self) -> Vec<String> {
        self.bound_indexes()
            .into_iter()
            .map(|i| bound_name(&self.globals[i].body))
            .collect()
    }

    pub(super) fn index_of(&self, name: &str) -> Result<usize, SaveError> {
        self.names()
            .iter()
            .position(|n| n == name)
            .ok_or_else(|| err(format!("no sheet `{name}` in the .xls")))
    }

    fn book_refs(&self) -> (Vec<(u16, i16, i16)>, Vec<SupBook>) {
        let mut xti = Vec::new();
        let mut books = Vec::new();
        for r in &self.globals {
            match r.id {
                EXTERNSHEET => {
                    let n = u16_at(&r.body, 0) as usize;
                    xti = (0..n)
                        .map(|k| {
                            let at = 2 + 6 * k;
                            (
                                u16_at(&r.body, at),
                                u16_at(&r.body, at + 2) as i16,
                                u16_at(&r.body, at + 4) as i16,
                            )
                        })
                        .collect();
                }
                SUPBOOK => books.push(if u16_at(&r.body, 2) == 0x0401 {
                    SupBook::Own
                } else {
                    SupBook::External
                }),
                _ => {}
            }
        }
        (xti, books)
    }

    /// Maps every own-workbook sheet index held in the globals through `map` (old → new,
    /// `None` for a deleted sheet), and sets the own SUPBOOK's sheet count to `count`.
    fn remap_sheets(&mut self, map: &dyn Fn(usize) -> Option<usize>, count: usize) {
        let own: Vec<bool> = self
            .globals
            .iter()
            .filter(|r| r.id == SUPBOOK)
            .map(|r| u16_at(&r.body, 2) == 0x0401)
            .collect();
        for r in &mut self.globals {
            match r.id {
                EXTERNSHEET => {
                    let n = u16_at(&r.body, 0) as usize;
                    for k in 0..n {
                        let at = 2 + 6 * k;
                        if r.body.len() < at + 6
                            || !own
                                .get(u16_at(&r.body, at) as usize)
                                .copied()
                                .unwrap_or(false)
                        {
                            continue;
                        }
                        let (a, b) = (
                            u16_at(&r.body, at + 2) as i16,
                            u16_at(&r.body, at + 4) as i16,
                        );
                        if a < 0 || b < 0 {
                            continue;
                        }
                        let (na, nb) = match (map(a as usize), map(b as usize)) {
                            (Some(x), Some(y)) => (x.min(y) as i16, x.max(y) as i16),
                            _ if a == b => (-1, -1),
                            // A range losing an end sheet keeps the sheets between.
                            (Some(x), None) => (x as i16, x as i16),
                            (None, Some(y)) => (y as i16, y as i16),
                            (None, None) => (-1, -1),
                        };
                        put_u16(&mut r.body, at + 2, na as u16);
                        put_u16(&mut r.body, at + 4, nb as u16);
                    }
                }
                NAME => {
                    let itab = u16_at(&r.body, 8) as usize;
                    if itab > 0 {
                        let new = map(itab - 1).map_or(0, |i| i + 1);
                        put_u16(&mut r.body, 8, new as u16);
                    }
                }
                SUPBOOK if u16_at(&r.body, 2) == 0x0401 => put_u16(&mut r.body, 0, count as u16),
                WINDOW1 if r.body.len() >= 16 => {
                    for at in [10, 12] {
                        let old = u16_at(&r.body, at) as usize;
                        let new = map(old).unwrap_or(old.min(count.saturating_sub(1)));
                        put_u16(&mut r.body, at, new.min(count.saturating_sub(1)) as u16);
                    }
                    put_u16(&mut r.body, 14, 1);
                }
                _ => {}
            }
        }
    }

    pub(super) fn assemble(&self) -> Result<Vec<u8>, SaveError> {
        let mut out = serialize(&self.globals);
        let bounds: Vec<usize> = substream(&out, 0)?
            .iter()
            .filter(|r| r.id == BOUNDSHEET)
            .map(|r| r.start + 4)
            .collect();
        for (sub, at) in self.sheets.iter().zip(bounds) {
            let start = out.len();
            let recs = substream(&sub.bytes, 0)?;
            let bytes = match sub.original_at {
                Some(old) => save::shifted_copy(&sub.bytes, &recs, start as i64 - old as i64),
                None => save::rebuild_sheet(
                    &sub.bytes,
                    &recs,
                    &Edits::new(),
                    &BTreeMap::new(),
                    &Change::default(),
                    start,
                )?,
            };
            out.extend(bytes);
            out[at..at + 4].copy_from_slice(&(start as u32).to_le_bytes());
        }
        out.extend_from_slice(&self.tail);
        Ok(out)
    }
}

pub(crate) fn bound_name(body: &[u8]) -> String {
    let cch = body.get(6).copied().unwrap_or(0) as usize;
    let wide = body.get(7).is_some_and(|f| f & 1 != 0);
    let chars = body.get(8..).unwrap_or(&[]);
    if wide {
        let units: Vec<u16> = chars
            .as_chunks::<2>()
            .0
            .iter()
            .take(cch)
            .map(|c| u16::from_le_bytes(*c))
            .collect();
        String::from_utf16_lossy(&units)
    } else {
        chars.iter().take(cch).map(|&b| b as char).collect()
    }
}

fn bound_body(head: &[u8], name: &str) -> Vec<u8> {
    let units: Vec<u16> = name.encode_utf16().collect();
    let mut b = head[..6].to_vec();
    b.push(units.len() as u8);
    if units.iter().all(|&u| u <= 0xFF) {
        b.push(0);
        b.extend(units.iter().map(|&u| u as u8));
    } else {
        b.push(1);
        b.extend(units.iter().flat_map(|u| u.to_le_bytes()));
    }
    b
}

/// The offset of a NAME record's tokens and their length.
fn name_rgce(body: &[u8]) -> Option<(usize, usize)> {
    let cch = *body.get(3)? as usize;
    let cce = u16_at(body, 4) as usize;
    let wide = body.get(14)? & 1 != 0;
    let at = 15 + cch * if wide { 2 } else { 1 };
    (at + cce <= body.len()).then_some((at, cce))
}

/// The tokens of a FORMULA body (`at`, `cce`).
const FORMULA_RGCE: usize = 22;

/// Replays the structural steps of `scope` on `stream`, ending in the twin's sheet order.
pub(crate) fn apply(
    stream: &[u8],
    scope: &EditScope,
    final_names: &[String],
) -> Result<Vec<u8>, SaveError> {
    let mut wb = Wb::parse(stream)?;
    for step in &scope.steps {
        match step {
            Step::AddSheet(name) => add_sheet(&mut wb, name)?,
            Step::Edit(RefEdit::Insert { sheet, axis, at, n }) => {
                row_col(&mut wb, sheet, *axis, *at, *n, true)?
            }
            Step::Edit(RefEdit::Delete { sheet, axis, at, n }) => {
                row_col(&mut wb, sheet, *axis, *at, *n, false)?
            }
            Step::Edit(RefEdit::Rename { from, to }) => rename(&mut wb, from, to)?,
            Step::Edit(RefEdit::DeleteSheet { name }) => delete_sheet(&mut wb, name)?,
            Step::Edit(e) => return Err(err(format!("{e:?} is not saved to .xls yet"))),
        }
    }
    if wb.names() != final_names {
        reorder(&mut wb, final_names)?;
    }
    wb.assemble()
}

fn check_name(wb: &Wb, name: &str) -> Result<(), SaveError> {
    if name.is_empty() || name.encode_utf16().count() > 31 {
        return Err(err(format!(
            "`{name}` is not a valid Excel 97-2003 sheet name"
        )));
    }
    if wb.names().iter().any(|n| n.eq_ignore_ascii_case(name)) {
        return Err(err(format!("a sheet `{name}` already exists")));
    }
    Ok(())
}

fn rename(wb: &mut Wb, from: &str, to: &str) -> Result<(), SaveError> {
    let i = wb.index_of(from)?;
    check_name(wb, to)?;
    let at = wb.bound_indexes()[i];
    let body = bound_body(&wb.globals[at].body, to);
    wb.globals[at].body = body;
    // A pivot cache source on the sheet names it (DConRef's virtual path).
    for r in wb.globals.iter_mut().filter(|r| r.id == pivots::DCONREF) {
        if let Some(b) = pivots::renamed_source(&r.body, from, to) {
            r.body = b;
        }
    }
    Ok(())
}

/// A sheet whose content another part of the workbook points at in ways we do not move.
fn pinned(wb: &Wb, i: usize, what: &str) -> Result<(), SaveError> {
    let name = &wb.names()[i];
    let at = wb.bound_indexes()[i];
    if wb.globals[at].body.get(5) == Some(&2) || wb.sheets[i].holds(&[SXVIEW]) {
        return Err(err(format!(
            "`{name}` holds a chart or pivot table; {what} it is not saved to .xls yet"
        )));
    }
    if wb
        .globals
        .iter()
        .any(|r| r.id == NAME && u16_at(&r.body, 8) as usize == i + 1)
    {
        return Err(err(format!(
            "`{name}` has its own defined names (such as a print area); {what} it is not saved to .xls yet"
        )));
    }
    Ok(())
}

fn delete_sheet(wb: &mut Wb, name: &str) -> Result<(), SaveError> {
    let k = wb.index_of(name)?;
    pinned(wb, k, "deleting")?;
    if wb.sheets.len() < 2 {
        return Err(err("a workbook keeps at least one sheet"));
    }
    let at = wb.bound_indexes()[k];
    wb.globals.remove(at);
    wb.sheets.remove(k);
    let count = wb.sheets.len();
    wb.remap_sheets(
        &|i| match i.cmp(&k) {
            std::cmp::Ordering::Less => Some(i),
            std::cmp::Ordering::Equal => None,
            std::cmp::Ordering::Greater => Some(i - 1),
        },
        count,
    );
    Ok(())
}

fn add_sheet(wb: &mut Wb, name: &str) -> Result<(), SaveError> {
    check_name(wb, name)?;
    let last = *wb
        .bound_indexes()
        .last()
        .ok_or_else(|| err("the workbook has no sheets"))?;
    let body = bound_body(&[0, 0, 0, 0, 0, 0], name);
    wb.globals.insert(
        last + 1,
        Rec {
            id: BOUNDSHEET,
            body,
        },
    );
    let bof = wb.sheets[0].bytes[4..20.min(wb.sheets[0].bytes.len())].to_vec();
    let mut bof = if bof.len() == 16 { bof } else { vec![0; 16] };
    put_u16(&mut bof, 0, 0x0600);
    put_u16(&mut bof, 2, 0x0010);
    let mut window2 = super::layout_out::default_window2();
    // Not the selected tab.
    let grbit = u16_at(&window2, 4) & !0x0600;
    put_u16(&mut window2, 4, grbit);
    let mut bytes = bw::rec(BOF, &bof);
    bytes.extend(bw::dimensions(None));
    bytes.extend(window2);
    bytes.extend(bw::rec(EOF, &[]));
    wb.sheets.push(Sub {
        bytes,
        original_at: None,
    });
    let count = wb.sheets.len();
    wb.remap_sheets(&Some, count);
    Ok(())
}

fn reorder(wb: &mut Wb, final_names: &[String]) -> Result<(), SaveError> {
    let names = wb.names();
    let mut sorted_a = names.clone();
    let mut sorted_b = final_names.to_vec();
    sorted_a.sort();
    sorted_b.sort();
    if sorted_a != sorted_b {
        return Err(err("the sheets after the edit do not match the workbook"));
    }
    // new position of each old index
    let new_of: Vec<usize> = names
        .iter()
        .map(|n| final_names.iter().position(|m| m == n).unwrap_or(0))
        .collect();
    for (i, &to) in new_of.iter().enumerate() {
        if to != i {
            pinned(wb, i, "moving")?;
        }
    }
    let bounds = wb.bound_indexes();
    let old_bounds: Vec<Rec> = bounds.iter().map(|&i| wb.globals[i].clone()).collect();
    let mut old_sheets: Vec<Option<Sub>> = std::mem::take(&mut wb.sheets)
        .into_iter()
        .map(Some)
        .collect();
    let mut sheets = Vec::new();
    for (slot, name) in bounds.iter().zip(final_names) {
        let old = names.iter().position(|n| n == name).unwrap_or(0);
        wb.globals[*slot] = old_bounds[old].clone();
        sheets.push(
            old_sheets[old]
                .take()
                .ok_or_else(|| err("duplicate sheet"))?,
        );
    }
    wb.sheets = sheets;
    let count = wb.sheets.len();
    wb.remap_sheets(&|i| new_of.get(i).copied(), count);
    Ok(())
}

const SORT: u16 = 0x0090;
/// FILTERMODE, AUTOFILTERINFO and AUTOFILTER: the filter's columns count from its first.
const FILTER: [u16; 3] = [0x009B, 0x009D, 0x009E];

/// The area of sheet `k`'s autofilter: the range of its `_FilterDatabase` name.
fn filter_area(wb: &Wb, k: usize) -> Option<Rect> {
    wb.globals.iter().find_map(|r| {
        let b = &r.body;
        let builtin = r.id == NAME && u16_at(b, 0) & 0x0020 != 0 && b.get(3) == Some(&1);
        if !builtin || u16_at(b, 8) as usize != k + 1 || b.get(15) != Some(&0x0D) {
            return None;
        }
        let (at, cce) = name_rgce(b)?;
        let t = &b[at..at + cce];
        (cce == 11 && t[0] & 0x9F == 0x1B).then(|| {
            [
                u16_at(t, 3),
                u16_at(t, 5),
                u16_at(t, 7) & 0xFF,
                u16_at(t, 9) & 0xFF,
            ]
        })
    })
}

/// A row/column edit on a sheet with an autofilter: refused when it deletes the header row
/// or changes the filter's columns (the AUTOFILTER records count them from the first).
fn check_filter(
    area: Option<Rect>,
    criteria: bool,
    edit: &Edit,
    sheet: &str,
) -> Result<(), SaveError> {
    let Some(a) = area else {
        // No range: nothing to move unless a column's criteria (AUTOFILTER) count from it.
        if criteria {
            return Err(err(format!(
                "`{sheet}` has a filter without its range; its cells cannot move in .xls yet"
            )));
        }
        return Ok(());
    };
    let (lo, hi) = (a[2] as u32, a[3] as u32);
    let (at, end) = (edit.at, edit.at + edit.n);
    let why = match edit.axis {
        Axis::Row if !edit.insert && at <= a[0] as u32 && (a[0] as u32) < end => {
            "the edit deletes its header row"
        }
        Axis::Col if edit.insert && at > lo && at <= hi => "the edit adds columns inside it",
        Axis::Col if !edit.insert && at <= hi && end > lo => "the edit deletes some of its columns",
        _ => return Ok(()),
    };
    Err(err(format!(
        "`{sheet}` has a filter and {why}; that is not saved to .xls yet"
    )))
}
const GCW: u16 = 0x00AB;
/// The first and last record of a custom view on a sheet.
const USERSVIEWBEGIN: u16 = 0x01AA;
const USERSVIEWEND: u16 = 0x01AB;
/// A future record written by Excel 2007: its FrtHeader carries no range when fFrtRef
/// (bit 0 of grbitFrt) is clear, and the rest is settings.
const FRT_08C8: u16 = 0x08C8;

/// The record either holds no cell position, or is moved by this module.
fn copies(r: &Rec, edit: &Edit) -> bool {
    let rows = edit.axis == Axis::Row;
    match r.id {
        id if SAFE.contains(&id) => true,
        // Sort: the Sort dialog's last keys, as labels ("Column K", "Row 4" or a header).
        // Rows sort by column keys, which a row edit leaves alone; with fCol (bit 0) columns
        // sort by row keys, which a column edit leaves alone.
        SORT => (u16_at(&r.body, 0) & 1 != 0) != rows,
        // GCW: one flag bit per column.
        GCW => rows,
        FRT_08C8 => u16_at(&r.body, 2) & 1 == 0,
        // A custom view's bounds; the records between are the sheet's own kinds.
        USERSVIEWBEGIN | USERSVIEWEND => true,
        // Checked against the edit by [`check_filter`]; the range is the name's.
        id if FILTER.contains(&id) => true,
        // A pivot view: SxView moves in [`edited_sheet`], the rest name fields by index.
        SXVIEW => true,
        id if pivots::VIEW_RECORDS.contains(&id) => true,
        id => ranges::owns(id, &r.body),
    }
}

/// Why a row/column edit cannot move a sheet record, in the owner's terms.
fn blocker(id: u16) -> String {
    match id {
        0x01B0 | 0x01B1 | 0x0879 | 0x087A => "conditional formats".into(),
        0x01B2 | 0x01BE => "data validation".into(),
        0x01B8 | 0x0800 => "links".into(),
        0x009B | 0x009D | 0x009E | 0x087E => "a filter".into(),
        SXVIEW => "a pivot table".into(),
        0x0868 => "smart tags or lists".into(),
        0x01AD => "a query table".into(),
        0x00AE | 0x00AF => "scenarios".into(),
        SORT => "a saved sort whose keys name the edited rows or columns".into(),
        GCW => "column width flags".into(),
        TABLE => "a data table".into(),
        BOF => "a chart".into(),
        _ => format!("records (0x{id:04X})"),
    }
}

fn row_col(
    wb: &mut Wb,
    sheet: &str,
    axis: refs::Axis,
    at: u32,
    n: u32,
    insert: bool,
) -> Result<(), SaveError> {
    let k = wb.index_of(sheet)?;
    let edit = Edit {
        sheet: k,
        axis: if axis == refs::Axis::Row {
            Axis::Row
        } else {
            Axis::Col
        },
        at,
        n,
        insert,
        biff: super::compile::Biff::V8,
    };
    let (xti, books) = wb.book_refs();
    let scope = |home| Scope {
        edit,
        home,
        externsheets: &xti,
        supbooks: &books,
    };
    let fail = |what: String| {
        err(format!(
            "`{sheet}` has {what} whose cells cannot move in .xls yet"
        ))
    };
    let filter = filter_area(wb, k);
    // Names.
    for r in wb.globals.iter_mut().filter(|r| r.id == NAME) {
        let Some((a, cce)) = name_rgce(&r.body) else {
            continue;
        };
        if let Some(new) = shift::shift(&r.body[a..a + cce], &scope(None))
            .map_err(|why| err(format!("a defined name: {why}")))?
        {
            r.body[a..a + cce].copy_from_slice(&new);
        }
    }
    // Pivot cache sources on the edited sheet grow, shrink or move with the data.
    for r in wb.globals.iter_mut().filter(|r| r.id == pivots::DCONREF) {
        pivots::move_source(&mut r.body, sheet, axis, (at, n, insert)).map_err(err)?;
    }
    for (i, sub) in wb.sheets.iter_mut().enumerate() {
        let mut recs = records(&sub.bytes)?;
        if i == k {
            if recs.iter().any(|(r, d)| *d == 1 && FILTER.contains(&r.id)) {
                let criteria = recs.iter().any(|(r, d)| *d == 1 && r.id == FILTER[2]);
                check_filter(filter, criteria, &edit, sheet)?;
            }
            if pushed_off(&recs, &edit) {
                return Err(err(format!(
                    "`{sheet}` has cells on its last {}; Excel 97-2003 cannot insert there \
                     without pushing them off the grid",
                    if edit.axis == Axis::Row {
                        "row"
                    } else {
                        "column"
                    }
                )));
            }
            if let Some((r, _)) = recs
                .iter()
                .find(|(r, d)| *d == 1 && !copies(r, &edit) && !save::is_cell_table(r.id))
            {
                return Err(fail(blocker(r.id)));
            }
            let new = edited_sheet(&recs, &edit, &scope(Some(k)), &fail, sheet)?;
            sub.set(&new);
        } else if formulas_elsewhere(&mut recs, &scope(Some(i))).map_err(fail)? {
            // Same lengths: offsets inside the sheet do not move.
            let at = sub.original_at;
            sub.bytes = serialize(recs.iter().map(|(r, _)| r));
            sub.original_at = at;
        }
    }
    Ok(())
}

/// An insert would move a cell past the last row or column: Excel refuses such an insert,
/// and the .xlsx twin, with a bigger grid, would keep the cell.
fn pushed_off(recs: &[(Rec, u32)], edit: &Edit) -> bool {
    edit.insert
        && recs.iter().any(|(r, d)| {
            let cell = CELLS.contains(&r.id) || r.id == bw::FORMULA;
            let at = match edit.axis {
                Axis::Row => u16_at(&r.body, 0),
                Axis::Col if matches!(r.id, MULRK | MULBLANK) && r.body.len() >= 2 => {
                    u16_at(&r.body, r.body.len() - 2)
                }
                Axis::Col => u16_at(&r.body, 2),
            };
            *d == 1 && cell && edit.index(at as u32).is_none()
        })
}

/// Moves 3D references to the edited sheet in the formulas, form control links and chart
/// ranges of another sheet; `true` when any changed.
fn formulas_elsewhere(recs: &mut [(Rec, u32)], scope: &Scope) -> Result<bool, String> {
    let mut changed = false;
    for (r, d) in recs.iter_mut() {
        let at = match (r.id, *d) {
            (bw::FORMULA, 1) => FORMULA_RGCE,
            (SHRFMLA, 1) => 10,
            (ARRAY, 1) => 14,
            (OBJ, 1) => {
                changed |= anchors::move_obj(&mut r.body, scope)?;
                continue;
            }
            (BRAI, _) => BRAI_RGCE,
            (id, 1) if ranges::owns(id, &r.body) => {
                changed |= ranges::move_elsewhere(id, &mut r.body, scope)?;
                continue;
            }
            _ => continue,
        };
        let cce = u16_at(&r.body, at - 2) as usize;
        let Some(rgce) = r.body.get(at..at + cce) else {
            continue;
        };
        if let Some(new) = shift::shift(rgce, scope)? {
            r.body[at..at + cce].copy_from_slice(&new);
            changed = true;
        }
    }
    Ok(changed)
}

/// The records of the edited sheet after the row/column edit.
fn edited_sheet(
    recs: &[(Rec, u32)],
    edit: &Edit,
    scope: &Scope,
    fail: &dyn Fn(String) -> SaveError,
    sheet: &str,
) -> Result<Vec<(Rec, u32)>, SaveError> {
    let rows = edit.axis == Axis::Row;
    let shared: Vec<Shared> = recs
        .iter()
        .filter(|(r, d)| *d == 1 && r.id == SHRFMLA && r.body.len() >= 10)
        .map(|(r, _)| {
            let cce = u16_at(&r.body, 8) as usize;
            let end = (10 + cce).min(r.body.len());
            Shared {
                rows: (u16_at(&r.body, 0), u16_at(&r.body, 2)),
                cols: (r.body[4] as u16, r.body[5] as u16),
                tokens: r.body[10..end].to_vec(),
                extra: r.body[end..].to_vec(),
            }
        })
        .collect();
    let moved = |row: u16, col: u16| -> Option<(u16, u16)> {
        if rows {
            edit.index(row as u32).map(|r| (r as u16, col))
        } else {
            edit.index(col as u32).map(|c| (row, c as u16))
        }
    };
    let mut out = Vec::with_capacity(recs.len());
    let mut kept = true;
    let mut cols: BTreeMap<u16, (u16, u16)> = BTreeMap::new();
    let mut note = |row: u16, col: u16| {
        let e = cols.entry(row).or_insert((col, col + 1));
        e.0 = e.0.min(col);
        e.1 = e.1.max(col + 1);
    };
    let in_table = save::cell_table_mask(recs.iter().map(|(r, d)| (r.id, *d)));
    let mut ranges = ranges::Mover::default();
    for ((r, d), &in_table) in recs.iter().zip(&in_table) {
        if *d != 1 {
            let mut rd = (r.clone(), *d);
            if r.id == BRAI {
                formulas_elsewhere(std::slice::from_mut(&mut rd), scope).map_err(fail)?;
            }
            out.push(rd);
            continue;
        }
        let mut r = r.clone();
        match r.id {
            SXVIEW => {
                let axis = if rows {
                    refs::Axis::Row
                } else {
                    refs::Axis::Col
                };
                let index = |v| edit.index(v);
                pivots::move_view(
                    &mut r.body,
                    sheet,
                    axis,
                    &index,
                    (edit.at, edit.n, edit.insert),
                )
                .map_err(err)?;
            }
            bw::ROW => {
                let Some(nr) = (if rows {
                    edit.index(u16_at(&r.body, 0) as u32)
                } else {
                    Some(u16_at(&r.body, 0) as u32)
                }) else {
                    continue;
                };
                put_u16(&mut r.body, 0, nr as u16);
            }
            MULRK | MULBLANK if !rows => {
                for (_, single) in save::split_multi(&serialize([&r])) {
                    let mut s = Rec {
                        id: u16_at(&single, 0),
                        body: single[4..].to_vec(),
                    };
                    if let Some((nr, nc)) = moved(u16_at(&s.body, 0), u16_at(&s.body, 2)) {
                        put_u16(&mut s.body, 0, nr);
                        put_u16(&mut s.body, 2, nc);
                        note(nr, nc);
                        out.push((s, 1));
                    }
                }
                continue;
            }
            id if CELLS.contains(&id) || id == bw::FORMULA => {
                let (row, col) = (u16_at(&r.body, 0), u16_at(&r.body, 2));
                let Some((nr, nc)) = moved(row, col) else {
                    kept = false;
                    continue;
                };
                kept = true;
                put_u16(&mut r.body, 0, nr);
                put_u16(&mut r.body, 2, nc);
                if matches!(id, MULRK | MULBLANK) {
                    let last = u16_at(&r.body, r.body.len() - 2);
                    note(nr, nc);
                    note(nr, last);
                } else {
                    note(nr, nc);
                }
                if id == bw::FORMULA {
                    r.body = formula_body(&r.body, (row, col), edit, scope, &shared, fail)?;
                }
            }
            bw::STRING | bw::CONTINUE if in_table && !kept => continue,
            SHRFMLA => continue,
            ARRAY => {
                if !kept {
                    continue;
                }
                let (lo_at, hi_at, wide) = if rows { (0, 2, true) } else { (4, 5, false) };
                let get = |b: &[u8], i: usize| {
                    if wide {
                        u16_at(b, i) as u32
                    } else {
                        b[i] as u32
                    }
                };
                let (lo, hi) = (get(&r.body, lo_at), get(&r.body, hi_at));
                let inside = if edit.insert {
                    edit.at > lo && edit.at <= hi
                } else {
                    edit.at <= hi && edit.at + edit.n > lo
                };
                if inside {
                    return Err(fail("an array formula".into()));
                }
                let (nlo, nhi) = (edit.index(lo), edit.index(hi));
                let (Some(nlo), Some(nhi)) = (nlo, nhi) else {
                    return Err(fail("an array formula".into()));
                };
                if wide {
                    put_u16(&mut r.body, lo_at, nlo as u16);
                    put_u16(&mut r.body, hi_at, nhi as u16);
                } else {
                    r.body[lo_at] = nlo as u8;
                    r.body[hi_at] = nhi as u8;
                }
                let cce = u16_at(&r.body, 12) as usize;
                if let Some(new) = r
                    .body
                    .get(14..14 + cce)
                    .map(|t| shift::shift(t, scope))
                    .transpose()
                    .map_err(fail)?
                    .flatten()
                {
                    r.body[14..14 + cce].copy_from_slice(&new);
                }
            }
            TABLE => return Err(fail(blocker(TABLE))),
            NOTE => anchors::move_note(&mut r.body, edit).map_err(fail)?,
            OBJ => {
                anchors::move_obj(&mut r.body, scope).map_err(fail)?;
            }
            anchors::ROW_BREAKS | anchors::COL_BREAKS => {
                if let Some(body) = anchors::move_breaks(r.id, &r.body, edit) {
                    r.body = body;
                }
            }
            TXO => anchors::check_txo(&r.body).map_err(fail)?,
            id if ranges::owns(id, &r.body) => {
                if !ranges.step(id, &mut r.body, scope).map_err(fail)? {
                    continue;
                }
            }
            COLINFO if !rows => {
                let (a, z) = (
                    u16_at(&r.body, 0) as u32,
                    (u16_at(&r.body, 2) as u32).min(255),
                );
                let Some((na, nz)) = edit.span(a, z) else {
                    continue;
                };
                put_u16(&mut r.body, 0, na as u16);
                put_u16(&mut r.body, 2, nz as u16);
            }
            MERGEDCELLS => {
                let n = u16_at(&r.body, 0) as usize;
                let mut body = vec![0, 0];
                let mut kept_n = 0u16;
                for i in 0..n {
                    let at = 2 + 8 * i;
                    let Some(rect) = r.body.get(at..at + 8) else {
                        break;
                    };
                    let mut rect = rect.to_vec();
                    let (a, z) = if rows { (0, 2) } else { (4, 6) };
                    let Some((na, nz)) =
                        edit.span(u16_at(&rect, a) as u32, u16_at(&rect, z) as u32)
                    else {
                        continue;
                    };
                    put_u16(&mut rect, a, na as u16);
                    put_u16(&mut rect, z, nz as u16);
                    // A merge shrunk to one cell is no merge.
                    if u16_at(&rect, 0) == u16_at(&rect, 2) && u16_at(&rect, 4) == u16_at(&rect, 6)
                    {
                        continue;
                    }
                    body.extend(rect);
                    kept_n += 1;
                }
                if kept_n == 0 {
                    continue;
                }
                put_u16(&mut body, 0, kept_n);
                r.body = body;
            }
            _ => {}
        }
        out.push((r, 1));
    }
    if ranges.dropped_dvs > 0 {
        let left = out
            .iter()
            .filter(|(r, d)| *d == 1 && r.id == ranges::DV)
            .count();
        out.retain_mut(|(r, d)| {
            if *d != 1 || r.id != ranges::DVAL || r.body.len() < 18 {
                return true;
            }
            r.body[14..18].copy_from_slice(&(left as u32).to_le_bytes());
            left > 0
        });
    }
    let mut drawing: Vec<&mut Vec<u8>> = out
        .iter_mut()
        .filter(|(r, d)| *d == 1 && r.id == MSODRAWING)
        .map(|(r, _)| &mut r.body)
        .collect();
    if !drawing.is_empty() {
        anchors::move_anchors(&mut drawing, edit).map_err(fail)?;
    }
    for (r, d) in out.iter_mut() {
        if *d == 1 && r.id == bw::ROW {
            let (mic, mac) = cols.get(&u16_at(&r.body, 0)).copied().unwrap_or((0, 0));
            put_u16(&mut r.body, 2, mic);
            put_u16(&mut r.body, 4, mac);
        }
    }
    Ok(out)
}

/// A shared formula (SHRFMLA): its range, tokens and extra data.
struct Shared {
    rows: (u16, u16),
    cols: (u16, u16),
    tokens: Vec<u8>,
    extra: Vec<u8>,
}

impl Shared {
    fn covers(&self, row: u16, col: u16) -> bool {
        (self.rows.0..=self.rows.1).contains(&row) && (self.cols.0..=self.cols.1).contains(&col)
    }
}

/// A FORMULA body after the edit: a shared formula is unshared into the cell (from its old
/// position `base`), an array member's anchor moves, and references move.
fn formula_body(
    body: &[u8],
    base: (u16, u16),
    edit: &Edit,
    scope: &Scope,
    shared: &[Shared],
    fail: &dyn Fn(String) -> SaveError,
) -> Result<Vec<u8>, SaveError> {
    let cce = u16_at(body, FORMULA_RGCE - 2) as usize;
    let end = (FORMULA_RGCE + cce).min(body.len());
    let rgce = &body[FORMULA_RGCE..end];
    let mut extra = body[end..].to_vec();
    let mut grbit = u16_at(body, 14);
    let tokens = match super::formula::exp_target(rgce) {
        // The block whose first cell is the anchor (the last one, as the reader keeps it),
        // else one holding both the anchor and the cell.
        Some((ar, ac)) => match shared
            .iter()
            .rev()
            .find(|s| (s.rows.0, s.cols.0) == (ar as u16, ac))
            .or_else(|| {
                shared
                    .iter()
                    .find(|s| s.covers(ar as u16, ac) && s.covers(base.0, base.1))
            }) {
            Some(s) => {
                grbit &= !0x0008;
                extra = s.extra.clone();
                let abs =
                    shift::unshare(&s.tokens, (base.0 as u32, base.1), super::compile::Biff::V8)
                        .map_err(fail)?;
                shift::shift(&abs, scope).map_err(fail)?.unwrap_or(abs)
            }
            None => {
                // An array member: the anchor moves like a cell.
                let (mut r, mut c) = (ar, ac as u32);
                let moved = if edit.axis == Axis::Row {
                    edit.index(r).map(|v| r = v)
                } else {
                    edit.index(c).map(|v| c = v)
                };
                moved.ok_or_else(|| fail("an array formula".into()))?;
                let mut t = rgce.to_vec();
                put_u16(&mut t, 1, r as u16);
                put_u16(&mut t, 3, c as u16);
                t
            }
        },
        None => shift::shift(rgce, scope)
            .map_err(fail)?
            .unwrap_or_else(|| rgce.to_vec()),
    };
    let mut out = body[..FORMULA_RGCE - 2].to_vec();
    put_u16(&mut out, 14, grbit);
    out.extend((tokens.len() as u16).to_le_bytes());
    out.extend(tokens);
    out.extend(extra);
    Ok(out)
}

#[cfg(test)]
#[path = "tests_structure.rs"]
mod tests;

#[cfg(test)]
#[path = "tests_structure_refs.rs"]
mod tests_refs;
