//! One worksheet part re-encoded record by record for a save: the rows that hold edited
//! cells, resized rows and formulas whose cached result changed are rebuilt; every other
//! record (other rows, merges, hyperlinks, views, records we do not know) is copied byte for
//! byte. A rebuilt row keeps the records attached to each cell, writes short cell records
//! in their long form (their column is implicit, so it would shift) and gets fresh column
//! spans. The used range grows to the new cells; column widths and the frozen pane are
//! rewritten when they changed.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use super::records::{self, put_record, rt, Rd};
use crate::xls::biff_write::Cached;
use crate::xls::layout_out::{self as lo, Change, Col, Row};
use crate::xls::SaveError;

/// What an edited cell becomes.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Out {
    Blank,
    Number(f64),
    Sst(u32),
    Text(String),
    Bool(bool),
    Error(u8),
    Formula(Vec<u8>, Cached),
}

/// Edited cells of a sheet: (row, col) → (XF, value), `None` to clear the cell.
pub(super) type Edits = BTreeMap<(u32, u32), Option<(u32, Out)>>;

/// The edits of one row: column → edit.
type RowEdits<'a> = Vec<(u32, &'a Option<(u32, Out)>)>;

/// Fresh formula results of a sheet (from the recalculated twin).
pub(super) type Fresh = BTreeMap<(u16, u16), Cached>;

fn fail(code: &'static str, reason: impl Into<String>) -> SaveError {
    SaveError {
        code,
        reason: reason.into(),
    }
}

fn corrupt(e: super::XlsbError) -> SaveError {
    fail("xlsb_corrupt", e.to_string())
}

fn wide(out: &mut Vec<u8>, s: &str) {
    let units: Vec<u16> = s.encode_utf16().collect();
    out.extend((units.len() as u32).to_le_bytes());
    out.extend(units.iter().flat_map(|u| u.to_le_bytes()));
}

fn cached_body(out: &mut Vec<u8>, c: &Cached) -> u16 {
    match c {
        Cached::Number(v) => {
            out.extend(v.to_le_bytes());
            rt::FMLA_NUM
        }
        Cached::Text(s) => {
            wide(out, s);
            rt::FMLA_STRING
        }
        Cached::Empty => {
            wide(out, "");
            rt::FMLA_STRING
        }
        Cached::Bool(b) => {
            out.push(u8::from(*b));
            rt::FMLA_BOOL
        }
        Cached::Error(e) => {
            out.push(*e);
            rt::FMLA_ERROR
        }
    }
}

/// The record of an edited cell.
pub(super) fn cell_record(col: u32, xf: u32, out: &Out) -> Vec<u8> {
    let mut b = col.to_le_bytes().to_vec();
    b.extend((xf & 0x00FF_FFFF).to_le_bytes());
    let t = match out {
        Out::Blank => rt::CELL_BLANK,
        Out::Number(v) => {
            b.extend(v.to_le_bytes());
            rt::CELL_REAL
        }
        Out::Sst(i) => {
            b.extend(i.to_le_bytes());
            rt::CELL_ISST
        }
        Out::Text(s) => {
            wide(&mut b, s);
            rt::CELL_ST
        }
        Out::Bool(v) => {
            b.push(u8::from(*v));
            rt::CELL_BOOL
        }
        Out::Error(e) => {
            b.push(*e);
            rt::CELL_ERROR
        }
        Out::Formula(rgce, cached) => {
            let t = cached_body(&mut b, cached);
            b.extend(0u16.to_le_bytes());
            b.extend((rgce.len() as u32).to_le_bytes());
            b.extend(rgce);
            b.extend(0u32.to_le_bytes());
            t
        }
    };
    let mut rec = Vec::with_capacity(b.len() + 4);
    put_record(&mut rec, t, &b);
    rec
}

/// The cached result a formula record stores and the size of that field.
fn stored(t: u16, body: &[u8]) -> Option<(Cached, usize)> {
    let mut c = Rd::new(body.get(8..)?);
    let v = match t {
        rt::FMLA_NUM => (Cached::Number(c.f64()), 8),
        rt::FMLA_STRING => {
            let s = c.wide();
            let n = 4 + 2 * s.encode_utf16().count();
            (Cached::Text(s), n)
        }
        rt::FMLA_BOOL => (Cached::Bool(c.u8() != 0), 1),
        rt::FMLA_ERROR => (Cached::Error(c.u8()), 1),
        _ => return None,
    };
    (!c.short).then_some(v)
}

/// A formula record with `fresh` as its cached result, when that differs from the stored one.
fn recached(t: u16, body: &[u8], fresh: Option<&Cached>) -> Option<Vec<u8>> {
    let fresh = fresh?;
    let (old, len) = stored(t, body)?;
    if crate::xls::same_cached(&old, fresh) {
        return None;
    }
    let mut b = body[..8].to_vec();
    let t = cached_body(&mut b, fresh);
    b.extend_from_slice(body.get(8 + len..)?);
    let mut rec = Vec::new();
    put_record(&mut rec, t, &b);
    Some(rec)
}

fn is_cell(t: u16) -> bool {
    matches!(t, 0x0001..=0x0012) && t != rt::SST_ITEM || t == rt::CELL_RSTRING
}

fn is_short(t: u16) -> bool {
    (rt::SHORT_BLANK..=rt::SHORT_ISST).contains(&t)
}

/// A cell record of a row: its column, record range and the records attached after it.
struct Item {
    col: u32,
    rt: u16,
    rec: Range<usize>,
    body: Range<usize>,
    /// The whole item: the cell record and the records attached to it.
    all: Range<usize>,
}

/// A row: its BrtRowHdr, the records between it and its first cell, and its cells.
struct Block {
    row: u32,
    hdr_body: Range<usize>,
    head: Range<usize>,
    items: Vec<Item>,
    all: Range<usize>,
}

/// The layout of a sheet the rebuild needs.
pub(super) struct SheetEdit<'a> {
    pub edits: &'a Edits,
    pub fresh: Option<&'a Fresh>,
    pub change: &'a Change,
}

/// The re-encoded part and how many cached results were refreshed; `None` when nothing
/// changed.
pub(super) fn rebuild(data: &[u8], e: &SheetEdit) -> Result<Option<(Vec<u8>, usize)>, SaveError> {
    let recs = records::all(data).map_err(corrupt)?;
    let at = |t: u16| recs.iter().position(|r| r.rt == t);
    let (Some(begin), Some(end)) = (at(rt::BEGIN_SHEET_DATA), at(rt::END_SHEET_DATA)) else {
        return Err(fail("xlsb_corrupt", "the worksheet has no cell table"));
    };
    let data_end = recs[end].header.start;
    let mut blocks: Vec<Block> = Vec::new();
    let mut arrays: Vec<(u32, u32, u32, u32)> = Vec::new();
    let mut last_col = u32::MAX;
    for r in &recs[begin + 1..end] {
        let body = &data[r.body.clone()];
        if r.rt == rt::ROW_HDR {
            if let Some(b) = blocks.last_mut() {
                b.all.end = r.header.start;
            }
            blocks.push(Block {
                row: Rd::new(body).u32(),
                hdr_body: r.body.clone(),
                head: r.body.end..r.body.end,
                items: Vec::new(),
                all: r.header.start..data_end,
            });
            last_col = u32::MAX;
        } else if is_cell(r.rt) {
            let Some(b) = blocks.last_mut() else {
                return Err(fail("xlsb_corrupt", "a cell comes before its row"));
            };
            let col = if is_short(r.rt) {
                last_col.wrapping_add(1)
            } else {
                Rd::new(body).u32()
            };
            last_col = col;
            if let Some(prev) = b.items.last_mut() {
                prev.all.end = r.header.start;
            } else {
                b.head.end = r.header.start;
            }
            b.items.push(Item {
                col,
                rt: r.rt,
                rec: r.header.start..r.body.end,
                body: r.body.clone(),
                all: r.header.start..data_end,
            });
        } else if r.rt == rt::ARR_FMLA {
            let mut c = Rd::new(body);
            let (r1, r2, c1, c2) = (c.u32(), c.u32(), c.u32(), c.u32());
            arrays.push((r1, r2, c1, c2));
        }
    }
    for b in &mut blocks {
        if b.items.is_empty() {
            b.head.end = b.all.end;
        }
        if let Some(last) = b.items.last_mut() {
            last.all.end = b.all.end;
        }
    }
    // Edited cells may not split an array formula or remove a shared formula's anchor.
    for &(row, col) in e.edits.keys() {
        if arrays
            .iter()
            .any(|a| (a.0..=a.1).contains(&row) && (a.2..=a.3).contains(&col))
        {
            return Err(fail(
                "xlsb_shared_formula_unsupported",
                format!("{} is part of an array formula", crate::xls::a1(row, col)),
            ));
        }
    }
    let mut by_row: BTreeMap<u32, RowEdits> = BTreeMap::new();
    for (&(row, col), v) in e.edits {
        by_row.entry(row).or_default().push((col, v));
    }
    let resized: BTreeMap<u32, Option<Row>> = e.change.rows.iter().map(|(&r, v)| (r, *v)).collect();
    let new_default = e.change.default_height.flatten().map(lo::twips);
    let default_height = new_default.unwrap_or_else(|| default_row_height(data, &recs));
    let mut out = pre_data(data, &recs, begin, e)?;
    let first_row = blocks.first().map_or(data_end, |b| b.all.start);
    out.extend_from_slice(&data[recs[begin].body.end..first_row]);
    let mut recached_n = 0usize;
    let mut changed = !out_is_same_prefix(data, &out, first_row);
    let existing: BTreeSet<u32> = blocks.iter().map(|b| b.row).collect();
    let mut pending: Vec<u32> = by_row
        .keys()
        .chain(resized.keys())
        .copied()
        .filter(|r| !existing.contains(r))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    pending.reverse();
    let none: RowEdits = Vec::new();
    for b in &blocks {
        while pending.last().is_some_and(|&r| r < b.row) {
            let r = pending.pop().unwrap_or_default();
            let hdr = new_row_header(r, default_height);
            let edits = by_row.get(&r).unwrap_or(&none);
            emit_row(&mut out, data, &hdr, edits, resized.get(&r), default_height)?;
            changed = true;
        }
        let edits = by_row.get(&b.row).unwrap_or(&none);
        let size = resized.get(&b.row);
        let stale = b.items.iter().any(|i| {
            recached(i.rt, &data[i.body.clone()], fresh_of(e.fresh, b.row, i.col)).is_some()
        });
        if edits.is_empty() && size.is_none() && !stale {
            let start = out.len();
            out.extend_from_slice(&data[b.all.clone()]);
            // A row with an automatic height follows a new default height.
            let at = start + (b.hdr_body.start - b.all.start);
            if let (Some(h), Some(hdr)) = (new_default, out.get_mut(at..at + 12)) {
                if hdr[11] & 0x20 == 0 && hdr[8..10] != h.to_le_bytes() {
                    hdr[8..10].copy_from_slice(&h.to_le_bytes());
                    changed = true;
                }
            }
            continue;
        }
        let mut hdr = data[b.hdr_body.clone()].to_vec();
        if let (Some(h), None) = (new_default, size) {
            if hdr.len() >= 12 && hdr[11] & 0x20 == 0 {
                hdr[8..10].copy_from_slice(&h.to_le_bytes());
            }
        }
        hdr.extend_from_slice(&data[b.head.clone()]);
        let head_len = b.head.len();
        emit_block(
            &mut out,
            data,
            b,
            &hdr,
            head_len,
            edits,
            size,
            default_height,
            e.fresh,
            &mut recached_n,
        )?;
        changed = true;
    }
    while let Some(r) = pending.pop() {
        let hdr = new_row_header(r, default_height);
        let edits = by_row.get(&r).unwrap_or(&none);
        emit_row(&mut out, data, &hdr, edits, resized.get(&r), default_height)?;
        changed = true;
    }
    match &e.change.merges {
        Some(merges) => {
            let tail = with_merges(data, &recs[end..], merges);
            changed |= tail != data[data_end..];
            out.extend(tail);
        }
        None => out.extend_from_slice(&data[data_end..]),
    }
    Ok(changed.then_some((out, recached_n)))
}

fn out_is_same_prefix(data: &[u8], out: &[u8], upto: usize) -> bool {
    data.get(..upto) == Some(out)
}

fn fresh_of(fresh: Option<&Fresh>, row: u32, col: u32) -> Option<&Cached> {
    let key = (u16::try_from(row).ok()?, u16::try_from(col).ok()?);
    fresh?.get(&key)
}

fn default_row_height(data: &[u8], recs: &[records::Record]) -> u16 {
    recs.iter()
        .find(|r| r.rt == rt::WS_FMT_INFO)
        .and_then(|r| {
            let mut c = Rd::new(&data[r.body.clone()]);
            c.skip(6);
            let h = c.u16();
            (!c.short && h > 0).then_some(h)
        })
        .unwrap_or(300)
}

/// A BrtRowHdr body for a row that had none.
fn new_row_header(row: u32, height: u16) -> Vec<u8> {
    let mut b = row.to_le_bytes().to_vec();
    b.extend(0u32.to_le_bytes());
    b.extend(height.to_le_bytes());
    b.extend([0, 0, 0]);
    b.extend(0u32.to_le_bytes());
    b
}

#[allow(clippy::too_many_arguments)]
fn emit_block(
    out: &mut Vec<u8>,
    data: &[u8],
    b: &Block,
    hdr_and_head: &[u8],
    head_len: usize,
    edits: &[(u32, &Option<(u32, Out)>)],
    size: Option<&Option<Row>>,
    default_height: u16,
    fresh: Option<&Fresh>,
    recached_n: &mut usize,
) -> Result<(), SaveError> {
    let hdr_len = hdr_and_head.len() - head_len;
    let mut cells: BTreeMap<u32, Vec<u8>> = BTreeMap::new();
    let mut tails: Vec<(u32, Vec<u8>)> = Vec::new();
    let edited: BTreeMap<u32, &Option<(u32, Out)>> = edits.iter().map(|(c, v)| (*c, *v)).collect();
    for i in &b.items {
        let tail = &data[i.rec.end..i.all.end];
        if let Some(v) = edited.get(&i.col) {
            if records::Records::new(tail)
                .filter_map(Result::ok)
                .any(|r| r.rt == rt::SHR_FMLA || r.rt == rt::ARR_FMLA)
            {
                return Err(fail(
                    "xlsb_shared_formula_unsupported",
                    format!("{} anchors a shared formula", crate::xls::a1(b.row, i.col)),
                ));
            }
            let mut rec = match v {
                Some((xf, o)) => cell_record(i.col, *xf, o),
                None => Vec::new(),
            };
            rec.extend_from_slice(tail);
            if rec.is_empty() {
                continue;
            }
            if v.is_none() {
                tails.push((i.col, rec));
            } else {
                cells.insert(i.col, rec);
            }
            continue;
        }
        let body = &data[i.body.clone()];
        let mut rec = if let Some(r) = recached(i.rt, body, fresh_of(fresh, b.row, i.col)) {
            *recached_n += 1;
            r
        } else if is_short(i.rt) {
            let mut long = i.col.to_le_bytes().to_vec();
            long.extend_from_slice(body);
            let mut r = Vec::new();
            put_record(&mut r, i.rt - 0x0B, &long);
            r
        } else {
            data[i.rec.clone()].to_vec()
        };
        rec.extend_from_slice(tail);
        cells.insert(i.col, rec);
    }
    for (col, v) in edits {
        if let (Some((xf, o)), false) = (v, cells.contains_key(col)) {
            cells.insert(*col, cell_record(*col, *xf, o));
        }
    }
    // A cleared cell's attached records stay with the previous cell.
    for (col, rec) in tails {
        let prev = cells.range_mut(..col).next_back();
        match prev {
            Some((_, p)) => p.extend(rec),
            None => cells.entry(col).or_default().extend(rec),
        }
    }
    let mut hdr = hdr_and_head[..hdr_len].to_vec();
    resize(&mut hdr, size, default_height);
    let cols: Vec<u32> = cells.keys().copied().collect();
    put_record(out, rt::ROW_HDR, &with_spans(&hdr, &cols));
    out.extend_from_slice(&hdr_and_head[hdr_len..]);
    for rec in cells.values() {
        out.extend_from_slice(rec);
    }
    Ok(())
}

/// A row that had no BrtRowHdr: written when it gets a cell or a size.
fn emit_row(
    out: &mut Vec<u8>,
    data: &[u8],
    hdr: &[u8],
    edits: &[(u32, &Option<(u32, Out)>)],
    size: Option<&Option<Row>>,
    default_height: u16,
) -> Result<(), SaveError> {
    let row = Rd::new(hdr).u32();
    let b = Block {
        row,
        hdr_body: 0..0,
        head: 0..0,
        items: Vec::new(),
        all: 0..0,
    };
    let any = edits.iter().any(|(_, v)| v.is_some());
    if !any && size.is_none() {
        return Ok(());
    }
    let mut none = 0;
    emit_block(
        out,
        data,
        &b,
        hdr,
        0,
        edits,
        size,
        default_height,
        None,
        &mut none,
    )
}

/// Sets the height, the custom-height and hidden flags and the row format (`ixfe` with
/// `fGhostDirty`) of a BrtRowHdr body.
fn resize(hdr: &mut [u8], size: Option<&Option<Row>>, default_height: u16) {
    let Some(size) = size else { return };
    if hdr.len() < 12 {
        return;
    }
    let (height, custom, hidden) = match size {
        Some(Row {
            height: Some(h),
            hidden,
            ..
        }) => ((h * 20.0).round().clamp(0.0, 8190.0) as u16, true, *hidden),
        Some(Row {
            height: None,
            hidden,
            ..
        }) => (default_height, false, *hidden),
        None => (default_height, false, false),
    };
    let style = size.and_then(|r| r.style);
    hdr[4..8].copy_from_slice(&u32::from(style.unwrap_or(0)).to_le_bytes());
    hdr[8..10].copy_from_slice(&height.to_le_bytes());
    hdr[11] = (hdr[11] & !0x70)
        | u8::from(hidden) << 4
        | u8::from(custom) << 5
        | u8::from(style.is_some()) << 6;
}

/// The records `recs` of `data` after the cell table (from BrtEndSheetData) with the merged
/// ranges set to `merges` (`[r1, r2, c1, c2]`). A merge past row 65535, which the twin's
/// layout does not carry, keeps its record. A sheet without merges gets its block where
/// [MS-XLSB] puts it ([`super::order`]).
fn with_merges(data: &[u8], recs: &[records::Record], merges: &[[u16; 4]]) -> Vec<u8> {
    let start = recs.first().map_or(data.len(), |r| r.header.start);
    let tail = &data[start..];
    let at = |r: &records::Record| {
        (
            r.header.start - start,
            r.body.start - start,
            r.body.end - start,
        )
    };
    let mut beyond: Vec<Vec<u8>> = Vec::new();
    for r in recs.iter().filter(|r| r.rt == rt::MERGE_CELL) {
        let body = &data[r.body.clone()];
        let mut c = Rd::new(body);
        let (_, r2) = (c.u32(), c.u32());
        if r2 >= u16::MAX as u32 {
            beyond.push(body.to_vec());
        }
    }
    let mut block = Vec::new();
    let n = (merges.len() + beyond.len()) as u32;
    if n > 0 {
        put_record(&mut block, rt::BEGIN_MERGE_CELLS, &n.to_le_bytes());
        for m in merges {
            let mut b = Vec::with_capacity(16);
            for v in m {
                b.extend((*v as u32).to_le_bytes());
            }
            put_record(&mut block, rt::MERGE_CELL, &b);
        }
        for b in &beyond {
            put_record(&mut block, rt::MERGE_CELL, b);
        }
        put_record(&mut block, rt::END_MERGE_CELLS, &[]);
    }
    let mut out = Vec::with_capacity(tail.len() + block.len());
    let begin = recs.iter().position(|r| r.rt == rt::BEGIN_MERGE_CELLS);
    let end = recs.iter().position(|r| r.rt == rt::END_MERGE_CELLS);
    match (begin, end) {
        (Some(b), Some(e)) if b < e => {
            out.extend_from_slice(&tail[..at(&recs[b]).0]);
            out.extend(block);
            out.extend_from_slice(&tail[at(&recs[e]).2..]);
        }
        _ => {
            let place = recs
                .get(super::order::insert_at(recs, super::order::MERGE))
                .map_or(tail.len(), |r| at(r).0);
            out.extend_from_slice(&tail[..place]);
            out.extend(block);
            out.extend_from_slice(&tail[place..]);
        }
    }
    out
}

/// A BrtRowHdr body with column spans recomputed for `cols` (one span per 1024 columns).
pub(super) fn with_spans(hdr: &[u8], cols: &[u32]) -> Vec<u8> {
    let mut b = hdr.get(..13).unwrap_or(hdr).to_vec();
    b.resize(13, 0);
    let mut spans: BTreeMap<u32, (u32, u32)> = BTreeMap::new();
    for &c in cols {
        let s = spans.entry(c / 1024).or_insert((c, c));
        s.0 = s.0.min(c);
        s.1 = s.1.max(c);
    }
    b.extend((spans.len() as u32).to_le_bytes());
    for (first, last) in spans.values() {
        b.extend(first.to_le_bytes());
        b.extend(last.to_le_bytes());
    }
    b
}

/// The records before the cell table, up to and including BrtBeginSheetData, with the used
/// range grown, the column widths and the frozen pane rewritten as the edit needs.
fn pre_data(
    data: &[u8],
    recs: &[records::Record],
    begin: usize,
    e: &SheetEdit,
) -> Result<Vec<u8>, SaveError> {
    let mut out = Vec::with_capacity(data.len() + 256);
    let mut skip_cols = false;
    let mut view = 0usize;
    let mut cols_written = false;
    let raw = |r: &records::Record| &data[r.header.start..r.body.end];
    let defaults = e.change.default_height.is_some() || e.change.default_width.is_some();
    let has_fmt = recs[..=begin].iter().any(|r| r.rt == rt::WS_FMT_INFO);
    let mut new_fmt = defaults.then(|| {
        let old = recs[..=begin]
            .iter()
            .find(|r| r.rt == rt::WS_FMT_INFO)
            .map(|r| &data[r.body.clone()]);
        ws_fmt_info(old, e.change)
    });
    for r in &recs[..=begin] {
        let body = &data[r.body.clone()];
        if !has_fmt && matches!(r.rt, rt::BEGIN_COL_INFOS | rt::BEGIN_SHEET_DATA) {
            if let Some(b) = new_fmt.take() {
                put_record(&mut out, rt::WS_FMT_INFO, &b);
            }
        }
        match r.rt {
            rt::WS_FMT_INFO if new_fmt.is_some() => {
                if let Some(b) = new_fmt.take() {
                    put_record(&mut out, rt::WS_FMT_INFO, &b);
                }
                continue;
            }
            rt::WS_DIM if !e.edits.is_empty() => {
                let mut c = Rd::new(body);
                let (mut r1, mut r2, mut c1, mut c2) = (c.u32(), c.u32(), c.u32(), c.u32());
                for (&(row, col), v) in e.edits {
                    if v.is_some() {
                        r1 = r1.min(row);
                        r2 = r2.max(row);
                        c1 = c1.min(col);
                        c2 = c2.max(col);
                    }
                }
                let mut b = Vec::with_capacity(16);
                for v in [r1, r2, c1, c2] {
                    b.extend(v.to_le_bytes());
                }
                put_record(&mut out, rt::WS_DIM, &b);
                continue;
            }
            rt::BEGIN_COL_INFOS if e.change.cols.is_some() => {
                skip_cols = true;
                continue;
            }
            rt::END_COL_INFOS if skip_cols => {
                skip_cols = false;
                if let Some(cols) = &e.change.cols {
                    out.extend(col_infos(data, recs, cols));
                    cols_written = true;
                }
                continue;
            }
            _ if skip_cols => continue,
            rt::BEGIN_WS_VIEW => {
                view += 1;
                out.extend_from_slice(raw(r));
                if let (1, Some(Some(f))) = (view, e.change.frozen) {
                    put_record(&mut out, rt::PANE, &pane(f));
                }
                continue;
            }
            rt::PANE if view == 1 && e.change.frozen.is_some() => continue,
            rt::SEL if view == 1 && e.change.frozen == Some(None) => {
                if Rd::new(body).u32() != 3 {
                    continue;
                }
            }
            rt::BEGIN_SHEET_DATA => {
                if let (Some(cols), false) = (&e.change.cols, cols_written) {
                    if !cols.is_empty() {
                        out.extend(col_infos(data, recs, cols));
                    }
                }
            }
            _ => {}
        }
        out.extend_from_slice(raw(r));
    }
    Ok(out)
}

/// The BrtWsFmtInfo body ([MS-XLSB] 2.4.823) with the default sizes `change` sets; `old`
/// is the sheet's own, when it has one.
fn ws_fmt_info(old: Option<&[u8]>, change: &Change) -> Vec<u8> {
    let mut b = match old {
        Some(o) if o.len() >= 12 => o.to_vec(),
        _ => {
            let mut b = 0xFFFF_FFFFu32.to_le_bytes().to_vec();
            b.extend(8u16.to_le_bytes());
            b.extend(300u16.to_le_bytes());
            b.extend([0u8; 4]);
            b
        }
    };
    if let Some(h) = change.default_height {
        let mut flags = u16::from_le_bytes([b[8], b[9]]);
        match h {
            Some(h) => {
                // fUnsynced: a height the user set; fDyZero off, so it shows.
                flags = (flags & !0x03) | 0x01;
                b[6..8].copy_from_slice(&lo::twips(h).to_le_bytes());
            }
            None => flags &= !0x01,
        }
        b[8..10].copy_from_slice(&flags.to_le_bytes());
    }
    if let Some(w) = change.default_width {
        let (dx, cch) = match w {
            Some(w) => (u32::from(lo::width_256(w)), lo::base_width(w)),
            None => (0xFFFF_FFFF, u16::from_le_bytes([b[4], b[5]])),
        };
        b[..4].copy_from_slice(&dx.to_le_bytes());
        b[4..6].copy_from_slice(&cch.to_le_bytes());
    }
    b
}

/// BrtPane for frozen (columns, rows).
fn pane((x, y): (u16, u16)) -> Vec<u8> {
    let mut b = Vec::with_capacity(29);
    b.extend((x as f64).to_le_bytes());
    b.extend((y as f64).to_le_bytes());
    b.extend((y as u32).to_le_bytes());
    b.extend((x as u32).to_le_bytes());
    let active: u32 = match (x > 0, y > 0) {
        (true, true) => 0,
        (true, false) => 1,
        _ => 2,
    };
    b.extend(active.to_le_bytes());
    b.push(0x01);
    b
}

/// The BrtBeginColInfos block for `cols` (every column of the sheet that has an entry),
/// keeping each column's original flags.
fn col_infos(data: &[u8], recs: &[records::Record], cols: &BTreeMap<u16, Col>) -> Vec<u8> {
    let mut flags: BTreeMap<u32, u16> = BTreeMap::new();
    for r in recs.iter().filter(|r| r.rt == rt::COL_INFO) {
        let body = &data[r.body.clone()];
        let mut c = Rd::new(body);
        let (first, last) = (c.u32(), c.u32());
        c.skip(8);
        let f = c.u16();
        for k in first..=last.min(16_383) {
            flags.insert(k, f);
        }
    }
    let enc = |k: u16, c: &Col| {
        let coldx = (c.width * 256.0).round().clamp(0.0, 65535.0 * 256.0) as u32;
        let base = flags.get(&(k as u32)).copied().unwrap_or(0x0002);
        (
            coldx,
            c.style as u32,
            (base & !0x0001) | u16::from(c.hidden),
        )
    };
    let mut runs: Vec<(u32, u32, (u32, u32, u16))> = Vec::new();
    for (&k, c) in cols {
        let v = enc(k, c);
        match runs.last_mut() {
            Some(r) if r.1 + 1 == k as u32 && r.2 == v => r.1 = k as u32,
            _ => runs.push((k as u32, k as u32, v)),
        }
    }
    let mut out = Vec::new();
    put_record(&mut out, rt::BEGIN_COL_INFOS, &[]);
    for (first, last, (dx, xf, fl)) in runs {
        let mut b = Vec::with_capacity(18);
        for v in [first, last, dx, xf] {
            b.extend(v.to_le_bytes());
        }
        b.extend(fl.to_le_bytes());
        put_record(&mut out, rt::COL_INFO, &b);
    }
    put_record(&mut out, rt::END_COL_INFOS, &[]);
    out
}
