//! Edits of a workbook with a worksheet part past the per-part cap.
//!
//! Such a sheet is almost never full of values: a template formatted out to the last column has
//! millions of cells that are only a format (`<c r="XEY900" s="139"/>`) and a few thousand that
//! hold something. An edit works on a *thin* package, in which each part past the cap is there
//! without those blank cells, so the engine reads, calculates and checks it like any other. Every
//! other entry is copied raw.
//!
//! - [`Thin::of_edit`] makes the thin package for a batch of operations, blank cells included that
//!   the batch names. It gives none when no part is past the cap, when an operation moves cells of
//!   such a sheet or works on its blank ones as a whole, or when the sheet is past the cap even
//!   without them: the edit then goes the usual way, which refuses what it cannot read.
//! - [`Thin::fill`] puts the edited thin sheet back into the original: the part is read as a
//!   stream, the rows the edit left alone are copied byte for byte, and in the others the blank
//!   cells left out return to their places between the edited ones.
//! - [`checked_pair`] is for the gate, which trusts none of that: it makes thin packages of the
//!   file before and after on its own, and compares the blank cells left out of both, row by row.

use std::collections::{BTreeMap, BTreeSet};
use std::hash::{DefaultHasher, Hasher};
use std::io::{Cursor, Read, Write};

use zip::{CompressionMethod, ZipArchive, ZipWriter};

use super::cell_scan::{cell_at, RowLoc};
use super::filter_patch::{walk_sheet, Piece};
use super::ops::{CellSpec, Op};
use super::scope::EditScope;
use super::size_patch::{find_tag, tag_end};
use super::sort::Rect;
use super::{cell_name, resolve_sheet, EResult, SheetInfo, Workbook};
use crate::verifier::refs;
use crate::zip_limits::{self, Limits};
use crate::zip_write::{options, StreamDeflater};

/// Most bytes of one row's XML.
const MAX_ROW: usize = 64 << 20;
/// Largest sheet part written (a zip entry without ZIP64 sizes).
const MAX_SHEET: u64 = u32::MAX as u64 - 1;

// -------------------------------------------------------------------------------------------
// The rows of a part, as a stream

/// A piece of a worksheet part.
enum Part<'a> {
    /// Up to the end of `<sheetData>`'s start tag.
    Head(&'a [u8]),
    /// A whole `<row>` element with its 1-based number, and what stands before the next one.
    Row(u32, &'a [u8]),
    /// From `</sheetData>` on.
    Tail(&'a [u8]),
}

/// Reads `part` of the package `input` row by row. `false`: not a sheet this reads.
fn walk_rows(
    input: &[u8],
    part: &str,
    mut on: impl FnMut(Part<'_>) -> EResult<()>,
) -> EResult<bool> {
    let mut zip = ZipArchive::new(Cursor::new(input)).map_err(|e| e.to_string())?;
    let entry = zip.by_name(part).map_err(|e| format!("{part}: {e}"))?;
    let mut head = false;
    let mut row: Option<u32> = None;
    let mut buf: Vec<u8> = Vec::new();
    let read = walk_sheet(entry, MAX_SHEET, |piece| {
        match piece {
            Piece::Bytes(b) if !head => {
                head = true;
                return on(Part::Head(b));
            }
            // White space before the first row.
            Piece::Bytes(b) if row.is_none() => {
                if !b.iter().all(u8::is_ascii_whitespace) {
                    return Err(format!("{part}: text between its rows"));
                }
            }
            Piece::Bytes(b) => {
                if buf.len() + b.len() > MAX_ROW {
                    return Err(format!("{part}: a row is too long"));
                }
                buf.extend_from_slice(b);
            }
            Piece::Row { r, tag } => {
                if let Some(n) = row.replace(r) {
                    crate::stop::stopped().map_err(|e| e.to_string())?;
                    on(Part::Row(n, &buf))?;
                }
                buf.clear();
                buf.extend_from_slice(tag);
            }
            Piece::Tail(t) => {
                if let Some(n) = row.take() {
                    on(Part::Row(n, &buf))?;
                }
                on(Part::Tail(t))?;
            }
        }
        Ok(())
    })?;
    Ok(read.is_some())
}

/// A cell of a row: its 0-based column, where it is, whether it is only a format.
struct Cell {
    col: u32,
    start: usize,
    end: usize,
    blank: bool,
}

/// A row element and its cells.
struct Row {
    cells: Vec<Cell>,
    /// End of the start tag.
    open_end: usize,
}

/// `<c r="AB12" s="3"/>` at `at`, spelled just so: its column and its end.
fn plain_blank(x: &[u8], at: usize, r: u32) -> Option<(u32, usize)> {
    let mut i = at + 6;
    if x.get(at..i)? != b"<c r=\"" {
        return None;
    }
    let mut col = 0u32;
    while let Some(b @ b'A'..=b'Z') = x.get(i) {
        col = col.checked_mul(26)?.checked_add(u32::from(b - b'A') + 1)?;
        i += 1;
    }
    let digits = |i: &mut usize| -> Option<u32> {
        let from = *i;
        let mut n = 0u32;
        while let Some(b @ b'0'..=b'9') = x.get(*i) {
            n = n.checked_mul(10)?.checked_add(u32::from(b - b'0'))?;
            *i += 1;
        }
        (*i > from).then_some(n)
    };
    if digits(&mut i)? != r || x.get(i) != Some(&b'"') || !(1..=16_384).contains(&col) {
        return None;
    }
    i += 1;
    if x.get(i..i + 4) == Some(b" s=\"") {
        i += 4;
        digits(&mut i)?;
        if x.get(i) != Some(&b'"') {
            return None;
        }
        i += 1;
    }
    (x.get(i..i + 2) == Some(b"/>")).then_some((col - 1, i + 2))
}

/// The cells of row `r` in `x`; `None` when they are not in order or something else is there.
fn read_row(x: &[u8], r: u32) -> Option<Row> {
    let open_end = tag_end(x, 0)?;
    let text_only = |b: &[u8]| b.iter().all(u8::is_ascii_whitespace);
    if x[open_end - 2] == b'/' {
        return text_only(&x[open_end..]).then_some(Row {
            cells: vec![],
            open_end,
        });
    }
    let mut cells: Vec<Cell> = Vec::new();
    let mut at = open_end;
    loop {
        while x.get(at)?.is_ascii_whitespace() {
            at += 1;
        }
        if x[at..].starts_with(b"</row>") {
            return text_only(&x[at + 6..]).then_some(Row { cells, open_end });
        }
        let cell = if let Some((col, end)) = plain_blank(x, at, r) {
            Cell {
                col,
                start: at,
                end,
                blank: true,
            }
        } else {
            if find_tag(&x[..x.len().min(at + 3)], b"c", at) != Some(at) {
                return None;
            }
            let c = cell_at(x, at)?;
            if c.row + 1 != r {
                return None;
            }
            Cell {
                col: c.col,
                start: at,
                end: c.end,
                blank: false,
            }
        };
        if cells.last().is_some_and(|l| l.col >= cell.col) {
            return None;
        }
        at = cell.end;
        cells.push(cell);
    }
}

// -------------------------------------------------------------------------------------------
// The thin package

/// Blank cells that stay in a thin sheet.
enum Keep {
    /// Those an operation names.
    Rects(Vec<Rect>),
    /// Those a scope declares.
    Cells(BTreeSet<(u32, u32)>),
}

impl Keep {
    /// The columns kept in 0-based row `r`.
    fn spans(&self, r: u32) -> Vec<(u32, u32)> {
        match self {
            Keep::Rects(v) => v
                .iter()
                .filter(|a| (a.first_row..=a.last_row).contains(&r))
                .map(|a| (a.first_col, a.last_col))
                .collect(),
            Keep::Cells(s) => {
                let mut out: Vec<(u32, u32)> = Vec::new();
                for &(_, c) in s.range((r, 0)..=(r, u32::MAX)) {
                    match out.last_mut() {
                        Some(l) if l.1 + 1 == c => l.1 = c,
                        _ => out.push((c, c)),
                    }
                }
                out
            }
        }
    }
}

fn kept(spans: &[(u32, u32)], col: u32) -> bool {
    match spans {
        [] => false,
        [one] => (one.0..=one.1).contains(&col),
        many => many.iter().any(|s| (s.0..=s.1).contains(&col)),
    }
}

/// The names of the worksheet parts of `input` past the per-part cap of `limits`.
pub(crate) fn large_parts(input: &[u8], limits: &Limits) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let Ok(mut zip) = ZipArchive::new(Cursor::new(input)) else {
        return out;
    };
    // A package that is refused as a whole stays refused.
    if zip_limits::check_declared(&mut zip, limits).is_err() {
        return out;
    }
    for i in 0..zip.len() {
        let Ok(f) = zip.by_index_raw(i) else { continue };
        let Ok(name) = f.name() else { continue };
        if zip_limits::is_worksheet(&name) && limits.over_part_cap(&name, f.size()) {
            out.insert(name.to_string());
        }
    }
    out
}

/// A sheet without its blank cells.
struct ThinPart {
    xml: Vec<u8>,
    /// Per 1-based row, what tells the blank cells left out; only when asked for.
    left_out: BTreeMap<u32, u64>,
}

/// `part` of `input` without its blank cells but those of `keep`; `None` when it is past
/// `max` bytes even so, or not a sheet this reads.
fn thin_part(
    input: &[u8],
    part: &str,
    keep: &Keep,
    max: u64,
    tell: bool,
) -> EResult<Option<ThinPart>> {
    let mut xml: Vec<u8> = Vec::new();
    let mut left_out = BTreeMap::new();
    let mut fits = true;
    let read = walk_rows(input, part, |p| {
        match p {
            Part::Head(b) | Part::Tail(b) => xml.extend_from_slice(b),
            Part::Row(r, x) => {
                let Some(row) = read_row(x, r) else {
                    fits = false;
                    return Err(String::new());
                };
                let spans = keep.spans(r - 1);
                let mut hash = DefaultHasher::new();
                let mut from = 0;
                for c in &row.cells {
                    if c.blank && !kept(&spans, c.col) {
                        xml.extend_from_slice(&x[from..c.start]);
                        from = c.end;
                        if tell {
                            hash.write(&x[c.start..c.end]);
                        }
                    }
                }
                xml.extend_from_slice(&x[from..]);
                if tell && from > 0 {
                    left_out.insert(r, hash.finish());
                }
            }
        }
        if xml.len() as u64 > max {
            fits = false;
            return Err(String::new());
        }
        Ok(())
    });
    match read {
        _ if !fits => Ok(None),
        Ok(true) => Ok(Some(ThinPart { xml, left_out })),
        Ok(false) => Ok(None),
        Err(e) => Err(e),
    }
}

/// `input` with each part of `parts` replaced, every other entry copied raw.
fn with_parts(input: &[u8], parts: &BTreeMap<String, ThinPart>) -> EResult<Vec<u8>> {
    let mut src = ZipArchive::new(Cursor::new(input)).map_err(|e| e.to_string())?;
    let mut w = ZipWriter::new(Cursor::new(Vec::new()));
    for i in 0..src.len() {
        let f = src.by_index_raw(i).map_err(|e| e.to_string())?;
        let name = f.name().map_err(|e| e.to_string())?.to_string();
        match parts.get(&name) {
            Some(p) => {
                drop(f);
                let o = options(CompressionMethod::Deflated).compression_level(Some(1));
                w.start_file(name.as_str(), o).map_err(|e| e.to_string())?;
                w.write_all(&p.xml).map_err(|e| e.to_string())?;
            }
            None => w.raw_copy_file(f).map_err(|e| e.to_string())?,
        }
    }
    Ok(w.finish().map_err(|e| e.to_string())?.into_inner())
}

/// A package whose sheets past the cap are there without their blank cells.
pub(crate) struct Thin {
    /// The package.
    pub bytes: Vec<u8>,
    parts: BTreeMap<String, ThinPart>,
    keep: BTreeMap<String, Keep>,
}

impl Thin {
    /// The thin package for `ops` (see the module docs).
    pub(crate) fn of_edit(input: &[u8], ops: &[Op], limits: &Limits) -> EResult<Option<Thin>> {
        let large = large_parts(input, limits);
        if large.is_empty() {
            return Ok(None);
        }
        let sheets = Workbook::open_with_limits(input.to_vec(), limits)?.sheets()?;
        let Some(mut rects) = named_cells(ops, &sheets, &large) else {
            return Ok(None);
        };
        let keep: BTreeMap<String, Keep> = large
            .into_iter()
            .map(|p| {
                let r = rects.remove(&p).unwrap_or_default();
                (p, Keep::Rects(r))
            })
            .collect();
        let mut parts = BTreeMap::new();
        for (name, keep) in &keep {
            let Some(p) = thin_part(input, name, keep, limits.max_part_bytes, false)? else {
                return Ok(None);
            };
            parts.insert(name.clone(), p);
        }
        Ok(Some(Thin {
            bytes: with_parts(input, &parts)?,
            parts,
            keep,
        }))
    }

    /// `edited`, an edit of the thin package, with the blank cells of `input` back in it.
    pub(crate) fn fill(&self, input: &[u8], edited: Vec<u8>, limits: &Limits) -> EResult<Vec<u8>> {
        let mut out = Workbook::open_with_limits(edited, limits)?;
        for (name, before) in &self.parts {
            if !out.has_part(name) {
                continue;
            }
            let after = out.read_raw(name)?;
            let (pieces, crc, size) = if after == before.xml {
                raw_entry(input, name)?
            } else {
                refill(input, name, before, &after, &self.keep[name])?
            };
            out.put_deflated(name, pieces, crc, size)?;
        }
        out.parts.finish()
    }
}

/// The compressed bytes of an entry, its CRC-32 and its size.
fn raw_entry(input: &[u8], part: &str) -> EResult<(Vec<Vec<u8>>, u32, u64)> {
    let mut zip = ZipArchive::new(Cursor::new(input)).map_err(|e| e.to_string())?;
    let i = zip
        .index_for_name(part)
        .ok_or("the sheet part is missing")?;
    let stored = zip
        .by_index_raw(i)
        .map_err(|e| e.to_string())?
        .compression();
    if stored != CompressionMethod::Deflated {
        let mut z = StreamDeflater::new();
        let mut f = zip.by_index(i).map_err(|e| e.to_string())?;
        let mut buf = vec![0u8; 1 << 20];
        loop {
            match f.read(&mut buf).map_err(|e| e.to_string())? {
                0 => return z.finish(),
                n => z.write(&buf[..n]),
            }
        }
    }
    let mut f = zip.by_index_raw(i).map_err(|e| e.to_string())?;
    let (crc, size) = (f.crc32(), f.size());
    let mut raw = Vec::with_capacity(f.compressed_size() as usize);
    f.read_to_end(&mut raw).map_err(|e| e.to_string())?;
    Ok((vec![raw], crc, size))
}

/// The box a `<dimension ref>` names.
fn dimension(head: &[u8]) -> Option<(std::ops::Range<usize>, Rect)> {
    let s = find_tag(head, b"dimension", 0)?;
    let e = tag_end(head, s)?;
    let v = super::cell_scan::attr(&head[s..e], b"ref")?;
    let at = v.as_ptr() as usize - head.as_ptr() as usize;
    let r = Rect::parse(std::str::from_utf8(v).ok()?)?;
    Some((at..at + v.len(), r))
}

/// The head of the edited sheet: its dimension also covers what the one of `before` does, whose
/// blank cells the engine did not see.
fn filled_head(before: &[u8], after: &[u8]) -> Vec<u8> {
    let (Some((_, a)), Some((at, b))) = (dimension(before), dimension(after)) else {
        return after.to_vec();
    };
    let all = Rect {
        first_row: a.first_row.min(b.first_row),
        last_row: a.last_row.max(b.last_row),
        first_col: a.first_col.min(b.first_col),
        last_col: a.last_col.max(b.last_col),
    };
    [&after[..at.start], all.to_a1().as_bytes(), &after[at.end..]].concat()
}

/// The edited sheet with the blank cells of the original.
fn refill(
    input: &[u8],
    part: &str,
    before: &ThinPart,
    after: &[u8],
    keep: &Keep,
) -> EResult<(Vec<Vec<u8>>, u32, u64)> {
    let unread = || format!("{part}: the edited sheet cannot be read");
    let old = super::cell_scan::scan_rows(&before.xml).ok_or_else(unread)?;
    let new = super::cell_scan::scan_rows(after).ok_or_else(unread)?;
    let mut z = StreamDeflater::new();
    let mut next = new.rows.iter().peekable();
    let mut failed = None;
    let read = walk_rows(input, part, |p| {
        match p {
            Part::Head(b) => z.write(&filled_head(b, &after[..new.body.start])),
            Part::Row(r, x) => {
                // Rows the edit made.
                while let Some(n) = next.next_if(|n| n.r < r) {
                    z.write(&after[n.start..n.end]);
                }
                let (Some(n), Some(o)) = (next.next_if(|n| n.r == r), old.row(r)) else {
                    failed = Some(format!("{part}: row {r} went away"));
                    return Err(String::new());
                };
                if after[n.start..n.end] == before.xml[o.start..o.end] {
                    z.write(x);
                } else if let Err(e) = merge_row(x, r, (after, n), keep, &mut z) {
                    failed = Some(format!("{part}: {e}"));
                    return Err(String::new());
                }
            }
            Part::Tail(_) => {
                for n in next.by_ref() {
                    z.write(&after[n.start..n.end]);
                }
                z.write(&after[new.body.end..]);
            }
        }
        Ok(())
    });
    if let Some(e) = failed {
        return Err(e);
    }
    if !read? {
        return Err(unread());
    }
    z.finish()
}

/// Row `r` as edited (`loc` in `after`), the blank cells of the original `x` in their places.
fn merge_row(
    x: &[u8],
    r: u32,
    (after, loc): (&[u8], &RowLoc),
    keep: &Keep,
    z: &mut StreamDeflater,
) -> EResult<()> {
    let unread = || format!("row {r} cannot be read");
    let n = &after[loc.start..loc.end];
    let (old, new) = (
        read_row(x, r).ok_or_else(unread)?,
        read_row(n, r).ok_or_else(unread)?,
    );
    let spans = keep.spans(r - 1);
    let mut blanks = old
        .cells
        .iter()
        .filter(|c| c.blank && !kept(&spans, c.col))
        .peekable();
    if blanks.peek().is_none() {
        z.write(n);
        return Ok(());
    }
    if loc.is_empty_tag() {
        // `<row …/>` gets its cells back.
        z.write(&n[..n.len() - 2]);
        z.write(b">");
    } else {
        z.write(&n[..new.open_end]);
    }
    for c in &new.cells {
        while let Some(b) = blanks.next_if(|b| b.col < c.col) {
            z.write(&x[b.start..b.end]);
        }
        if blanks.peek().is_some_and(|b| b.col == c.col) {
            // A result that spills, say: the engine did not see the format there.
            return Err(format!(
                "{} is written by the edit but not named by it",
                cell_name(r - 1, c.col)
            ));
        }
        z.write(&n[c.start..c.end]);
    }
    for b in blanks {
        z.write(&x[b.start..b.end]);
    }
    z.write(b"</row>");
    Ok(())
}

// -------------------------------------------------------------------------------------------
// The cells a batch names

/// The cells of sheets in `large` that `ops` name, by part; `None` when an operation is not one a
/// thin sheet can take.
fn named_cells(
    ops: &[Op],
    sheets: &[SheetInfo],
    large: &BTreeSet<String>,
) -> Option<BTreeMap<String, Vec<Rect>>> {
    let mut out: BTreeMap<String, Vec<Rect>> = BTreeMap::new();
    let part =
        |name: &str| -> Option<String> { Some(resolve_sheet(sheets, name).ok()?.part.clone()) };
    // Sheets go by the names they have now: a batch that renames one does only that.
    let renames = ops.iter().any(|o| matches!(o, Op::RenameSheet { .. }));
    if renames && ops.len() > 1 {
        return None;
    }
    let mut add = |sheet: &str, rects: Vec<Rect>| -> Option<()> {
        let p = part(sheet)?;
        if large.contains(&p) {
            out.entry(p).or_default().extend(rects);
        }
        Some(())
    };
    for op in ops {
        match op {
            Op::SetCells {
                sheet,
                cells,
                style_from,
                ..
            } => {
                let at = |c: &CellSpec| cell_rect(&c.cell);
                add(sheet, cells.iter().map(at).collect::<Option<_>>()?)?;
                let from = cells.iter().filter_map(|c| c.style_from.as_ref());
                for f in from.chain(style_from) {
                    let (s, r) = other_cell(f, sheet)?;
                    add(&s, vec![r])?;
                }
            }
            Op::SetRange {
                sheet,
                start,
                rows,
                style_from,
                ..
            } => {
                let a = cell_rect(start.split(':').next()?)?;
                let wide = rows.iter().map(Vec::len).max().unwrap_or(0).max(1) as u32;
                let r = Rect {
                    last_row: a.first_row + (rows.len().max(1) as u32 - 1),
                    last_col: a.first_col + (wide - 1),
                    ..a
                };
                add(sheet, vec![r])?;
                if let Some(f) = style_from {
                    let (s, r) = other_cell(f, sheet)?;
                    add(&s, vec![r])?;
                }
            }
            Op::ClearCells { sheet, range }
            | Op::MergeCells { sheet, range }
            | Op::UnmergeCells { sheet, range } => add(sheet, vec![Rect::parse(range)?])?,
            Op::SetFormat {
                sheet,
                range,
                style_from,
                ..
            } => {
                add(sheet, vec![Rect::parse(range)?])?;
                if let Some(f) = style_from {
                    let (s, r) = other_cell(f, sheet)?;
                    add(&s, vec![r])?;
                }
            }
            Op::CopyFormat { sheet, from, to } => {
                add(sheet, vec![Rect::parse(from)?, Rect::parse(to)?])?
            }
            Op::SetCellXf { sheet, cells } => add(
                sheet,
                cells
                    .iter()
                    .map(|c| cell_rect(&c.cell))
                    .collect::<Option<_>>()?,
            )?,
            Op::SetHyperlink { sheet, cell, .. }
            | Op::DeleteHyperlink { sheet, cell }
            | Op::SetComment { sheet, cell, .. }
            | Op::DeleteComment { sheet, cell } => add(sheet, vec![cell_rect(cell)?])?,
            Op::SetColWidth { .. }
            | Op::SetRowHeight { .. }
            | Op::SetDefaultSize { .. }
            | Op::GrowRowHeight { .. }
            | Op::SetFreeze { .. }
            | Op::SetLinesHidden { .. }
            | Op::SetPageSetup { .. }
            | Op::SetTabColor { .. }
            | Op::SetDefinedName { .. }
            | Op::DeleteDefinedName { .. }
            | Op::RenameSheet { .. } => {}
            _ => return None,
        }
    }
    Some(out)
}

fn cell_rect(a1: &str) -> Option<Rect> {
    let c = refs::parse_cell(&a1.trim().replace('$', "").to_ascii_uppercase())?;
    Some(Rect::cell(c.row, c.col))
}

/// `B2` on `sheet`, or `Sheet!B2`.
fn other_cell(at: &str, sheet: &str) -> Option<(String, Rect)> {
    match at.rsplit_once('!') {
        Some((s, c)) => {
            let s = s.trim();
            let bare = s.strip_prefix('\'').and_then(|s| s.strip_suffix('\''));
            let name = bare.map_or_else(|| s.to_string(), |s| s.replace("''", "'"));
            Some((name, cell_rect(c)?))
        }
        None => Some((sheet.to_string(), cell_rect(at)?)),
    }
}

// -------------------------------------------------------------------------------------------
// The gate's side

/// The file before, the file after, what is wrong with it.
type Pair = (Vec<u8>, Vec<u8>, Vec<String>);

/// Thin packages of a file before and after an edit, and what differs in the blank cells left out
/// of them. Those a `scope` declares are not left out. `None` when they cannot be made.
pub(crate) fn checked_pair(
    orig: &[u8],
    out: &[u8],
    scope: &EditScope,
    limits: &Limits,
) -> EResult<Option<Pair>> {
    let mut large = large_parts(orig, limits);
    large.append(&mut large_parts(out, limits));
    let sheets = Workbook::open_with_limits(out.to_vec(), limits)?.sheets()?;
    let (mut a, mut b) = (BTreeMap::new(), BTreeMap::new());
    let mut problems = Vec::new();
    for part in large {
        let mut cells = BTreeSet::new();
        for s in sheets.iter().filter(|s| s.part == part) {
            cells.extend(scope.cells.get(&s.name).into_iter().flatten().copied());
        }
        let keep = Keep::Cells(cells);
        let max = limits.max_part_bytes;
        // The stop of this thread is asked between the parts only by the one that stays on it.
        let (x, y) = std::thread::scope(|s| {
            let x = s.spawn(|| thin_part(orig, &part, &keep, max, true));
            let y = thin_part(out, &part, &keep, max, true);
            let x = x
                .join()
                .unwrap_or_else(|_| Err("the reader panicked".into()));
            (x, y)
        });
        let (Some(x), Some(y)) = (x?, y?) else {
            return Ok(None);
        };
        let rows: BTreeSet<&u32> = x.left_out.keys().chain(y.left_out.keys()).collect();
        for r in rows {
            if x.left_out.get(r) != y.left_out.get(r) {
                problems.push(format!(
                    "outside the requested change: {part}: the format of empty cells in row {r}"
                ));
            }
        }
        a.insert(part.clone(), x);
        b.insert(part, y);
    }
    Ok(Some((
        with_parts(orig, &a)?,
        with_parts(out, &b)?,
        problems,
    )))
}

#[cfg(test)]
#[path = "thin_tests.rs"]
mod tests;
