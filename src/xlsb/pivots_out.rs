//! Pivot tables of an `.xlsb` under structural edits (X2P-close): their positions move with
//! the rows and columns, as on the `.xlsx` and `.xls` paths.
//!
//! Two records hold cell positions ([MS-XLSB] 2.4): BrtBeginSXLocation in each pivot table
//! part (the table's area, its first header and data rows and its first data column, all
//! absolute) and BrtBeginPCDSRange in each cache definition (the source sheet and range).
//! Everything else (fields, items, formats, cache records) refers to fields and items by
//! index and is copied byte for byte. An edit that inserts or deletes rows or columns inside
//! a table or its page fields, or deletes its whole source, is refused, as on the other
//! paths. A source given by a defined name moves with the name.
//!
//! [`follow`] is the save gate's check: the pivot parts of the output are those of the
//! original with the steps replayed, computed here a second way (areas through
//! [`refs::edit_area`]).

use std::collections::{BTreeMap, BTreeSet};

use super::records::{self, put_record};
use crate::verifier::refs::{self, Axis, RefEdit};
use crate::xlsx::scope::{EditScope, Step};

/// BrtBeginSXView: the pivot table's name is the XLWideString at offset 32.
const SX_VIEW: u16 = 0x0118;
/// BrtBeginSXLocation: RfX (rwFirst, rwLast, colFirst, colLast), then rwFirstHead,
/// rwFirstData, colFirstData, crwPage and ccolPage, 4 bytes each.
const SX_LOCATION: u16 = 0x013A;
/// BrtBeginPCDSRange: 3 flag bytes (bit 0: the source is a defined name), the sheet as an
/// XLWideString, then an RfX.
const PCD_SRANGE: u16 = 0x00BB;

const MAX_ROW: u32 = 1_048_575;
const MAX_COL: u32 = 16_383;

fn u32_at(b: &[u8], i: usize) -> u32 {
    b.get(i..i + 4)
        .map_or(0, |s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

fn utf16(b: &[u8]) -> String {
    records::Rd::new(b).utf16(b.len() / 2)
}

/// Is `name` a pivot table or pivot cache definition part?
pub(super) fn is_pivot_part(name: &str) -> bool {
    (name.starts_with("xl/pivotTables/") || name.starts_with("xl/pivotCache/pivotCacheDefinition"))
        && name.ends_with(".bin")
}

/// A pivot table's position: area (r0, r1, c0, c1), header and data rows, first data
/// column, page field rows.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Location {
    pub area: [u32; 4],
    pub heads: [u32; 3],
    pub pages: u32,
}

pub(super) fn location(body: &[u8]) -> Option<Location> {
    (body.len() >= 36).then(|| Location {
        area: [0, 4, 8, 12].map(|i| u32_at(body, i)),
        heads: [16, 20, 24].map(|i| u32_at(body, i)),
        pages: u32_at(body, 28),
    })
}

fn write_location(body: &mut [u8], l: &Location) {
    for (i, v) in [0, 4, 8, 12].into_iter().zip(l.area) {
        body[i..i + 4].copy_from_slice(&v.to_le_bytes());
    }
    for (i, v) in [16, 20, 24].into_iter().zip(l.heads) {
        body[i..i + 4].copy_from_slice(&v.to_le_bytes());
    }
}

/// A cache source.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Source {
    /// A range: sheet and area (r0, r1, c0, c1).
    Range { sheet: String, area: [u32; 4] },
    /// A defined name, which the name records carry.
    Name,
    /// A layout not read (an external source, say).
    Unknown,
}

pub(super) fn source(body: &[u8]) -> Source {
    if body.len() < 7 {
        return Source::Unknown;
    }
    if body[0] & 1 == 1 {
        return Source::Name;
    }
    let cch = u32_at(body, 3) as usize;
    let end = 7 + 2 * cch;
    if body.len() != end + 16 {
        return Source::Unknown;
    }
    Source::Range {
        sheet: utf16(&body[7..end]),
        area: [0, 4, 8, 12].map(|i| u32_at(body, end + i)),
    }
}

fn source_body(flags: &[u8], sheet: &str, area: [u32; 4]) -> Vec<u8> {
    let mut out = flags[..3].to_vec();
    let units: Vec<u16> = sheet.encode_utf16().collect();
    out.extend_from_slice(&(units.len() as u32).to_le_bytes());
    units
        .iter()
        .for_each(|u| out.extend_from_slice(&u.to_le_bytes()));
    area.iter()
        .for_each(|v| out.extend_from_slice(&v.to_le_bytes()));
    out
}

fn table_name(body: &[u8]) -> String {
    let cch = u32_at(body, 32) as usize;
    body.get(36..36 + 2 * cch)
        .map(utf16)
        .unwrap_or_else(|| "?".into())
}

/// `data` with the bodies `f` replaces; `None` when nothing changed.
fn rewrite(
    data: &[u8],
    mut f: impl FnMut(u16, &[u8]) -> Result<Option<Vec<u8>>, String>,
) -> Result<Option<Vec<u8>>, String> {
    let recs = records::all(data).map_err(|e| e.to_string())?;
    let mut out = Vec::with_capacity(data.len());
    let mut changed = false;
    for r in recs {
        match f(r.rt, &data[r.body.clone()])? {
            Some(body) if body != data[r.body.clone()] => {
                put_record(&mut out, r.rt, &body);
                changed = true;
            }
            _ => out.extend_from_slice(&data[r.header.start..r.body.end]),
        }
    }
    Ok(changed.then_some(out))
}

/// A row or column index after the edit; `None` when deleted or pushed off the grid.
fn moved_index(v: u32, axis: Axis, (at, n, insert): (u32, u32, bool)) -> Option<u32> {
    let max = if axis == Axis::Row { MAX_ROW } else { MAX_COL };
    if insert {
        let v = if v >= at { v.checked_add(n)? } else { v };
        (v <= max).then_some(v)
    } else if v >= at.saturating_add(n) {
        Some(v - n)
    } else {
        (v < at).then_some(v)
    }
}

/// Does the edit insert or delete inside `area` (r0, r1, c0, c1)? Right before it or right
/// after it moves or leaves it whole (the `.xls` and `.xlsx` rule).
fn cuts(area: [u32; 4], axis: Axis, (at, n, insert): (u32, u32, bool)) -> bool {
    let (lo, hi) = match axis {
        Axis::Row => (area[0], area[1]),
        Axis::Col => (area[2], area[3]),
    };
    if insert {
        lo < at && at <= hi
    } else {
        lo < at.saturating_add(n) && at <= hi
    }
}

fn area_text(a: [u32; 4]) -> String {
    format!(
        "{}{}:{}{}",
        refs::col_to_letters(a[2]),
        a[0] + 1,
        refs::col_to_letters(a[3]),
        a[1] + 1
    )
}

/// A source area after the edit by the `.xlsx` rule (grow on an insert inside, shrink on a
/// delete); `None` when all of it is deleted or it leaves the grid. Whole columns under a
/// row edit, and whole rows under a column edit, stay.
fn moved_area(a: [u32; 4], axis: Axis, (at, n, insert): (u32, u32, bool)) -> Option<[u32; 4]> {
    let whole = match axis {
        Axis::Row => a[0] == 0 && a[1] >= MAX_ROW,
        Axis::Col => a[2] == 0 && a[3] >= MAX_COL,
    };
    if whole {
        return Some(a);
    }
    let sheet = String::new();
    let edit = if insert {
        RefEdit::Insert { sheet, axis, at, n }
    } else {
        RefEdit::Delete { sheet, axis, at, n }
    };
    let text = refs::edit_area(&area_text(a), &edit, true);
    let (p, q) = text.split_once(':').unwrap_or((&text, &text));
    let (p, q) = (refs::parse_cell(p)?, refs::parse_cell(q)?);
    (q.row <= MAX_ROW && q.col <= MAX_COL).then_some([p.row, q.row, p.col, q.col])
}

/// The pivot parts of a workbook as a structural edit changes them.
#[derive(Default)]
pub(super) struct Pivots {
    /// Pivot table parts and cache definitions, as they stand.
    parts: BTreeMap<String, Vec<u8>>,
    /// Each pivot table part and the worksheet part it belongs to.
    tables: Vec<(String, String)>,
    dirty: BTreeSet<String>,
}

impl Pivots {
    pub(super) fn add_part(&mut self, name: &str, data: Vec<u8>) {
        self.parts.insert(name.to_string(), data);
    }

    pub(super) fn add_table(&mut self, table: &str, sheet_part: &str) {
        self.tables
            .push((table.to_string(), sheet_part.to_string()));
    }

    fn caches(&self) -> impl Iterator<Item = &String> {
        self.parts
            .keys()
            .filter(|p| p.starts_with("xl/pivotCache/"))
    }

    /// The changed parts.
    pub(super) fn dirty(&self) -> impl Iterator<Item = (&String, &Vec<u8>)> {
        self.dirty.iter().map(|p| (p, &self.parts[p]))
    }

    fn update(
        &mut self,
        part: &str,
        f: impl FnMut(u16, &[u8]) -> Result<Option<Vec<u8>>, String>,
    ) -> Result<(), String> {
        let Some(data) = self.parts.get(part) else {
            return Ok(());
        };
        if let Some(new) = rewrite(data, f)? {
            self.parts.insert(part.to_string(), new);
            self.dirty.insert(part.to_string());
        }
        Ok(())
    }

    /// Moves the tables on `sheet` (part `sheet_part`) and the sources on it for a row or
    /// column edit. Refused when the edit cuts a table or deletes a whole source.
    pub(super) fn row_col(
        &mut self,
        sheet: &str,
        sheet_part: &str,
        axis: Axis,
        edit: (u32, u32, bool),
    ) -> Result<(), String> {
        let tables: Vec<String> = self
            .tables
            .iter()
            .filter(|t| t.1 == sheet_part)
            .map(|t| t.0.clone())
            .collect();
        for t in tables {
            let mut name = String::new();
            self.update(&t, |rt, body| {
                if rt == SX_VIEW {
                    name = table_name(body);
                    return Ok(None);
                }
                if rt != SX_LOCATION {
                    return Ok(None);
                }
                let mut l = location(body)
                    .ok_or_else(|| format!("`{sheet}` has a pivot table that cannot be read"))?;
                let mut guarded = l.area;
                if l.pages > 0 {
                    guarded[0] = guarded[0].saturating_sub(l.pages + 1);
                }
                if cuts(guarded, axis, edit) {
                    return Err(format!(
                        "the edit cuts the pivot table `{name}` at `{sheet}`!{}; insert or \
                         delete rows and columns outside it",
                        area_text(guarded)
                    ));
                }
                let off_grid = || format!("the pivot table `{name}` would leave the grid");
                let (fields, heads): (&[usize], &[usize]) = match axis {
                    Axis::Row => (&[0, 1], &[0, 1]),
                    Axis::Col => (&[2, 3], &[2]),
                };
                for &i in fields {
                    l.area[i] = moved_index(l.area[i], axis, edit).ok_or_else(off_grid)?;
                }
                for &i in heads {
                    if l.heads[i] != u32::MAX {
                        l.heads[i] = moved_index(l.heads[i], axis, edit).ok_or_else(off_grid)?;
                    }
                }
                let mut out = body.to_vec();
                write_location(&mut out, &l);
                Ok(Some(out))
            })?;
        }
        let caches: Vec<String> = self.caches().cloned().collect();
        for c in caches {
            self.update(&c, |rt, body| {
                if rt != PCD_SRANGE {
                    return Ok(None);
                }
                match source(body) {
                    Source::Range { sheet: s, area } if s == sheet => {
                        let m = moved_area(area, axis, edit).ok_or_else(|| {
                            format!(
                                "the edit deletes all of `{sheet}`!{}, the source of a pivot \
                                 table; keep at least one row and one column of it",
                                area_text(area)
                            )
                        })?;
                        Ok(Some(source_body(body, sheet, m)))
                    }
                    Source::Unknown => {
                        Err("a pivot table's source cannot be read, so it cannot move".into())
                    }
                    _ => Ok(None),
                }
            })?;
        }
        Ok(())
    }

    /// Sources on sheet `from` name `to` instead.
    pub(super) fn rename(&mut self, from: &str, to: &str) -> Result<(), String> {
        let caches: Vec<String> = self.caches().cloned().collect();
        for c in caches {
            self.update(&c, |rt, body| match (rt, source(body)) {
                (PCD_SRANGE, Source::Range { sheet, area }) if sheet == from => {
                    Ok(Some(source_body(body, to, area)))
                }
                _ => Ok(None),
            })?;
        }
        Ok(())
    }

    /// Refused when a pivot table's source is on sheet `name`.
    pub(super) fn check_delete(&self, name: &str) -> Result<(), String> {
        for c in self.caches() {
            for r in records::all(&self.parts[c]).map_err(|e| e.to_string())? {
                let body = &self.parts[c][r.body];
                if r.rt == PCD_SRANGE
                    && matches!(source(body), Source::Range { ref sheet, .. } if sheet == name)
                {
                    return Err(format!(
                        "`{name}` holds the source of a pivot table; deleting it is not saved \
                         to .xlsb yet"
                    ));
                }
            }
        }
        Ok(())
    }
}

/// What the gate compares in one pivot part: the position records read, every other record
/// as bytes.
#[derive(Debug, PartialEq)]
enum Item {
    Location(Location, Vec<u8>),
    Source(Source, Vec<u8>),
    Other(u16, Vec<u8>),
}

fn items(data: &[u8]) -> Result<Vec<Item>, String> {
    Ok(records::all(data)
        .map_err(|e| e.to_string())?
        .into_iter()
        .map(|r| {
            let body = data[r.body].to_vec();
            match r.rt {
                SX_LOCATION if body.len() >= 36 => {
                    Item::Location(location(&body).expect("36 bytes"), body[28..].to_vec())
                }
                PCD_SRANGE => Item::Source(source(&body), body[..3.min(body.len())].to_vec()),
                t => Item::Other(t, body),
            }
        })
        .collect())
}

/// The gate's check: every pivot part of `out` is the one of `original` with the steps of
/// `scope` replayed. `sheets` maps each worksheet part of the original to its name;
/// `tables` lists each pivot table part and its worksheet part.
pub(super) fn follow(
    original: &BTreeMap<String, Vec<u8>>,
    out: &BTreeMap<String, Vec<u8>>,
    sheets: &[(String, String)],
    tables: &[(String, String)],
    scope: &EditScope,
) -> Vec<String> {
    let mut problems = Vec::new();
    for (part, data) in original.iter().filter(|p| is_pivot_part(p.0)) {
        let Some(after) = out.get(part) else {
            problems.push(format!("pivots: {part} went missing"));
            continue;
        };
        let (Ok(mut want), Ok(got)) = (items(data), items(after)) else {
            problems.push(format!("pivots: {part} cannot be read"));
            continue;
        };
        let mut home = tables
            .iter()
            .find(|t| &t.0 == part)
            .and_then(|t| sheets.iter().find(|s| s.0 == t.1))
            .map(|s| s.1.clone());
        for step in &scope.steps {
            let (sheet, axis, at, n, insert) = match step {
                Step::Edit(RefEdit::Rename { from, to }) => {
                    if home.as_deref() == Some(from.as_str()) {
                        home = Some(to.clone());
                    }
                    for i in want.iter_mut() {
                        if let Item::Source(Source::Range { sheet, .. }, _) = i {
                            if sheet == from {
                                *sheet = to.clone();
                            }
                        }
                    }
                    continue;
                }
                Step::Edit(RefEdit::Insert { sheet, axis, at, n }) => (sheet, axis, at, n, true),
                Step::Edit(RefEdit::Delete { sheet, axis, at, n }) => (sheet, axis, at, n, false),
                _ => continue,
            };
            let edit = if insert {
                RefEdit::Insert {
                    sheet: String::new(),
                    axis: *axis,
                    at: *at,
                    n: *n,
                }
            } else {
                RefEdit::Delete {
                    sheet: String::new(),
                    axis: *axis,
                    at: *at,
                    n: *n,
                }
            };
            let area = |a: [u32; 4]| -> Option<[u32; 4]> {
                let t = refs::edit_area(&area_text(a), &edit, true);
                let (p, q) = t.split_once(':')?;
                let (p, q) = (refs::parse_cell(p)?, refs::parse_cell(q)?);
                Some([p.row, q.row, p.col, q.col])
            };
            for i in want.iter_mut() {
                match i {
                    Item::Location(l, _) if home.as_deref() == Some(sheet.as_str()) => {
                        // A table moves whole: its first and last cells as a cell does.
                        let Some(a) = area(l.area) else { continue };
                        let shift = |v: u32| {
                            let (lo, new_lo) = match axis {
                                Axis::Row => (l.area[0], a[0]),
                                Axis::Col => (l.area[2], a[2]),
                            };
                            (v as i64 + new_lo as i64 - lo as i64) as u32
                        };
                        match axis {
                            Axis::Row => {
                                for h in &mut l.heads[..2] {
                                    if *h != u32::MAX {
                                        *h = shift(*h);
                                    }
                                }
                            }
                            Axis::Col => {
                                if l.heads[2] != u32::MAX {
                                    l.heads[2] = shift(l.heads[2]);
                                }
                            }
                        }
                        l.area = a;
                    }
                    Item::Source(Source::Range { sheet: s, area: a }, _) if s == sheet => {
                        let whole = match axis {
                            Axis::Row => a[0] == 0 && a[1] >= MAX_ROW,
                            Axis::Col => a[2] == 0 && a[3] >= MAX_COL,
                        };
                        if !whole {
                            *a = area(*a).unwrap_or([u32::MAX; 4]);
                        }
                    }
                    _ => {}
                }
            }
        }
        if want != got {
            problems.push(format!(
                "pivots: {part} does not hold the original pivot moved by the edit"
            ));
        }
    }
    for part in out
        .keys()
        .filter(|p| is_pivot_part(p) && !original.contains_key(*p))
    {
        problems.push(format!("pivots: {part} was added"));
    }
    problems
}

/// [`follow`] on two packages: `original` and the `out` saved from it under `scope`.
pub(super) fn gate(original: &[u8], out: &[u8], scope: &EditScope) -> Vec<String> {
    let pivot_parts = |bytes: &[u8]| -> Result<BTreeMap<String, Vec<u8>>, String> {
        Ok(super::save::entries(bytes)?
            .into_iter()
            .filter(|e| is_pivot_part(&e.0))
            .collect())
    };
    let (a, b) = match (pivot_parts(original), pivot_parts(out)) {
        (Ok(a), Ok(b)) => (a, b),
        (Err(e), _) | (_, Err(e)) => return vec![format!("pivots: {e}")],
    };
    if a.is_empty() && b.is_empty() {
        return Vec::new();
    }
    let (Ok(parts), Ok(mut pkg)) = (
        super::convert::parts(original),
        super::convert::Package::open(original),
    ) else {
        return vec!["pivots: the original cannot be read".into()];
    };
    let sheets: Vec<(String, String)> = parts
        .sheets
        .into_iter()
        .filter_map(|(name, part)| Some((part?, name)))
        .collect();
    let mut tables = Vec::new();
    for (part, _) in &sheets {
        for (_, kind, target) in pkg.rels(part).unwrap_or_default() {
            if kind.ends_with("/pivotTable") {
                tables.push((target, part.clone()));
            }
        }
    }
    follow(&a, &b, &sheets, &tables, scope)
}
