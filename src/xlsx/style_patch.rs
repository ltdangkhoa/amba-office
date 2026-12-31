//! The fast path of cell formats and merges, like [`super::cell_patch`] for typed cells.
//!
//! The engine's edit parses the whole worksheet into a tree, recalculates every formula of
//! it and serialises it again, although a format changes no value. Here only the rows of the
//! formatted cells are parsed, together with the sheet's head and tail. They go to the engine
//! as a stand-in of the sheet, so the ops run with the engine's own rules (which format a cell
//! starts from, which `cellXfs` entry is reused, how a merge is written). The changed `<c>`
//! start tags and the `<mergeCells>` element are then spliced into the sheet's bytes;
//! everything else is copied, the content of the formatted cells included.
//!
//! The result equals the engine's edit for a workbook whose cached values are current:
//! the same sheet, the same styles part, the same workbook part. As in the engine, the
//! `<dimension>` is the range of the sheet's cells afterwards and the rows of formatted cells
//! lose their optional `spans`.
//!
//! **Cached values stay as they are.** No formula is evaluated, so a volatile function
//! (`RAND`, `NOW`) keeps its last value, as after a resize; the workbook is still marked to
//! recalculate when it is opened. A formula that reads a format, `CELL("format", …)`,
//! `CELL("color", …)` or `CELL("width", …)`, needs no exception: the evaluator does not know
//! `CELL`, so the engine's edit keeps the cached value of such a formula too. With a clock
//! ([`edit_styles_fast_at`]) a workbook that calls `TODAY` or `NOW` is the engine's: every save then
//! holds the values of its moment.
//!
//! `Err` hands the edit to the engine, with the reason, when:
//! - an op is not `set_format`, `copy_format`, `merge_cells` or `unmerge_cells`, the batch is
//!   for more than one sheet, or it formats more than [`MAX_CELLS`] cells;
//! - a range covers whole rows or columns, a `copy_format` source reaches from the first to the
//!   last row of the sheet (it carries the column width), or `style_from` names a sheet;
//! - the sheet is not an unprefixed worksheet with `<sheetData>` and rows in order, a formatted
//!   cell is in an empty `<row/>`, or the parts to splice hold comments or CDATA;
//! - a formula of the workbook has no cached value (the engine would calculate it);
//! - the ops fail, or changed a part other than the sheet and the styles, or more of the sheet
//!   than formatted cells and merges;
//! - a sheet part is over the per-part cap.
//!
//! [`crate::gate_styles::verify_style_patch`] checks the result;
//! [`crate::edit::edit_styles_bytes`] does both.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

use super::axis_format::whole_of;
use super::cell_patch::{
    apply_edits, cell_pos, mini_cells, row_num, serialize, ByteEdit, CellPatch, PatchedCell,
};
use super::cell_scan::{self, CellBox, SheetRows};
use super::filter_patch::tail_children;
use super::ops::Op;
use super::scope::EditScope;
use super::size_patch::{find, find_tag, sheet_head, tag_end};
use super::{apply::apply_ops, cell_name, parse_range, resolve_sheet, Workbook};
use crate::clock::LocalTime;
use crate::verifier::refs::CellRef;
use crate::verifier::xml::{self, El};

/// Most cells one fast edit formats.
pub const MAX_CELLS: usize = 20_000;

const STYLES: &str = "xl/styles.xml";

/// Why an edit is left to the engine.
pub type Why = &'static str;

/// A format edit done by the splice, ready for its gate.
#[derive(Debug)]
#[non_exhaustive]
pub struct FastStyled {
    /// The saved package.
    pub bytes: Vec<u8>,
    /// What the ops declared (as the engine's edit).
    pub scope: EditScope,
    /// One summary line per op.
    pub applied: Vec<String>,
    /// What changed in the worksheet; `declared` are the formatted cells.
    pub patch: CellPatch,
    /// The merged ranges changed. [`CellPatch`] does not carry them, so an open view has to
    /// read the sheet again.
    pub merges_changed: bool,
    /// Milliseconds per phase, in order.
    pub timings: Vec<(&'static str, f64)>,
}

/// What the ops format: the sheet, the cells, the 1-based rows the engine reads for them.
struct Plan<'a> {
    sheet: &'a str,
    cells: BTreeSet<(u32, u32)>,
    rows: BTreeSet<u32>,
    /// The last 1-based row of the `copy_format` sources that start in the first row.
    from_top: Option<u32>,
    copies: bool,
}

fn plan(ops: &[Op]) -> Result<Plan<'_>, Why> {
    let mut sheet: Option<&str> = None;
    let mut p = Plan {
        sheet: "",
        cells: BTreeSet::new(),
        rows: BTreeSet::new(),
        from_top: None,
        copies: false,
    };
    let area = |range: &str| -> Result<(CellRef, CellRef), Why> {
        let whole = whole_of(range).map_err(|_| "a range cannot be read")?;
        if whole.is_some() {
            return Err("whole rows or columns");
        }
        let (a, b) =
            parse_range(&range.to_ascii_uppercase()).map_err(|_| "a range cannot be read")?;
        let n = u64::from(b.row - a.row + 1) * u64::from(b.col - a.col + 1);
        if n > MAX_CELLS as u64 {
            return Err("too many cells");
        }
        Ok((a, b))
    };
    for op in ops {
        let (s, target) = match op {
            Op::SetFormat {
                sheet,
                range,
                style_from,
                ..
            } => {
                if let Some(f) = style_from.as_deref().filter(|f| !f.starts_with('#')) {
                    if f.contains('!') {
                        return Err("the format comes from another sheet");
                    }
                    let (row, _) = cell_pos(f).ok_or("a cell cannot be read")?;
                    p.rows.insert(row + 1);
                }
                (sheet, Some(area(range)?))
            }
            Op::CopyFormat { sheet, from, to } => {
                let ((fa, fb), (ta, tb)) = (area(from)?, area(to)?);
                // The source repeats: only as many of its rows as the target has are read.
                let used = (fb.row - fa.row).min(tb.row - ta.row);
                p.rows.extend(fa.row + 1..=fa.row + 1 + used);
                if fa.row == 0 {
                    p.from_top = p.from_top.max(Some(fb.row + 1));
                }
                p.copies = true;
                (sheet, Some((ta, tb)))
            }
            Op::MergeCells { sheet, range } | Op::UnmergeCells { sheet, range } => {
                area(range)?;
                (sheet, None)
            }
            _ => return Err("not only formats and merges"),
        };
        if *sheet.get_or_insert(s.as_str()) != s.as_str() {
            return Err("more than one sheet");
        }
        if let Some((a, b)) = target {
            for r in a.row..=b.row {
                p.cells.extend((a.col..=b.col).map(|c| (r, c)));
                p.rows.insert(r + 1);
            }
            if p.cells.len() > MAX_CELLS {
                return Err("too many cells");
            }
        }
    }
    p.sheet = sheet.ok_or("no ops")?;
    Ok(p)
}

/// Whether a formula of `xml` has no cached value; `None` when the cells cannot be read.
fn uncached(xml: &[u8], rows: &SheetRows) -> Option<bool> {
    let cells = cell_scan::formula_cells_par(xml, rows.body.clone())?;
    Some(cells.iter().any(|c| {
        let raw = cell_scan::read_cell(xml, c);
        match raw.v {
            None => true,
            Some(v) => v.is_empty() && raw.t != Some(b"str"),
        }
    }))
}

/// Refuses a workbook in which another sheet has a formula without a cached value.
fn check_other_sheets(wb: &mut Workbook, own_part: &str) -> Result<(), Why> {
    for s in wb.sheets().map_err(|_| "the workbook cannot be read")? {
        if s.part.is_empty() || s.part == own_part || !wb.has_part(&s.part) {
            continue;
        }
        if wb.over_part_cap(&s.part) {
            return Err("a sheet is over the size cap");
        }
        let x = wb.read_raw(&s.part).map_err(|_| "a sheet cannot be read")?;
        if find_tag(&x, b"f", 0).is_none() {
            continue;
        }
        let rows = cell_scan::scan_rows(&x).ok_or("the rows of another sheet cannot be read")?;
        if uncached(&x, &rows).ok_or("the cells of another sheet cannot be read")? {
            return Err("a formula has no cached value");
        }
    }
    Ok(())
}

/// A comment, a CDATA section or a doctype: the byte scans do not read past these.
fn has_markup(x: &[u8]) -> bool {
    find(x, b"<!", 0).is_some()
}

/// The part of `root` a format edit leaves alone: all but the rows and the merges.
fn frame(root: &El) -> Vec<Vec<u8>> {
    root.els()
        .filter(|e| !matches!(e.local(), "sheetData" | "mergeCells"))
        .map(serialize)
        .collect()
}

/// The attributes of the stand-in's rows by number.
fn row_attrs(root: &El) -> BTreeMap<u32, Vec<(String, String)>> {
    let rows = root.child("sheetData").into_iter().flat_map(|sd| sd.els());
    rows.filter_map(|r| Some((row_num(r)?, r.attrs.clone())))
        .collect()
}

/// `tag` without its `spans` attribute.
fn without_spans(tag: &[u8]) -> Option<Vec<u8>> {
    let v = cell_scan::attr(tag, b"spans")?;
    let at = v.as_ptr() as usize - tag.as_ptr() as usize;
    let end = at + v.len() + 1;
    let mut from = tag[..at].windows(5).rposition(|w| w == b"spans")?;
    while from > 0 && tag[from - 1].is_ascii_whitespace() {
        from -= 1;
    }
    Some([&tag[..from], &tag[end..]].concat())
}

/// The formatted cell `new` (as the engine writes it) with the content of `old` byte for byte.
fn restyled(old: &[u8], new: &[u8]) -> Option<Vec<u8>> {
    let (oe, ne) = (tag_end(old, 0)?, tag_end(new, 0)?);
    let empty = oe == old.len() || oe + b"</c>".len() == old.len();
    if empty != (ne == new.len()) {
        return None;
    }
    if empty {
        return Some(new.to_vec());
    }
    Some([&new[..ne], &old[oe..]].concat())
}

/// The `<dimension>` made to name `cells`, when the sheet has one that does not.
fn dimension_edit(xml: &[u8], sheet_data: usize, cells: Option<CellBox>) -> Option<ByteEdit> {
    let s = find_tag(&xml[..sheet_data], b"dimension", 0)?;
    let tag = &xml[s..tag_end(xml, s)?];
    let old = cell_scan::attr(tag, b"ref")?;
    let new = match cells {
        None => "A1".to_string(),
        Some((r0, c0, r1, c1)) if (r0, c0) == (r1, c1) => cell_name(r0, c0),
        Some((r0, c0, r1, c1)) => format!("{}:{}", cell_name(r0, c0), cell_name(r1, c1)),
    };
    if old == new.as_bytes() {
        return None;
    }
    let at = s + (old.as_ptr() as usize - tag.as_ptr() as usize);
    Some((at, at + old.len(), 0, new.into_bytes()))
}

/// Puts the stand-in's `<mergeCells>` where the sheet has it, or where the stand-in put it.
fn merges_edit(xml: &[u8], from: usize, root: &El) -> Result<ByteEdit, Why> {
    let (kids, end) = tail_children(&xml[from..]).ok_or("the end of the sheet cannot be read")?;
    let new = root.child("mergeCells").map(serialize).unwrap_or_default();
    let (a, b) = match kids.iter().find(|k| k.name == "mergeCells") {
        Some(k) => k.span,
        None => {
            let mut after = root.els().skip_while(|e| e.name != "mergeCells").skip(1);
            let at = match after.next() {
                Some(next) => {
                    let k = kids.iter().find(|k| k.name == next.name);
                    k.ok_or("the end of the sheet cannot be read")?.span.0
                }
                None => end,
            };
            (at, at)
        }
    };
    Ok((from + a, from + b, 0, new))
}

/// Applies `ops` by the splice (see the module docs); `Err`: why the engine has to do it.
pub fn edit_styles_fast(input: &[u8], ops: &[Op]) -> Result<FastStyled, Why> {
    edit_styles_fast_at(input, ops, None)
}

/// [`edit_styles_fast`] at the moment `clock`, which it leaves to the engine when a formula may ask
/// for it.
pub fn edit_styles_fast_at(
    input: &[u8],
    ops: &[Op],
    clock: Option<LocalTime>,
) -> Result<FastStyled, Why> {
    let plan = plan(ops)?;
    let t0 = Instant::now();
    let mut timings: Vec<(&'static str, f64)> = Vec::new();
    let mut last = 0.0;
    let mut lap = |name: &'static str| {
        let now = t0.elapsed().as_secs_f64() * 1000.0;
        timings.push((name, now - last));
        last = now;
    };
    let mut wb = Workbook::open(input.to_vec()).map_err(|_| "the workbook cannot be read")?;
    if clock.is_some() && wb.may_ask_for_time().unwrap_or(true) {
        return Err("a formula asks for the time");
    }
    let sheets = wb.sheets().map_err(|_| "the workbook cannot be read")?;
    let info = resolve_sheet(&sheets, plan.sheet).map_err(|_| "no such sheet")?;
    let index = sheets.iter().position(|s| s.name == info.name).unwrap_or(0);
    let (name, part) = (info.name.clone(), info.part.clone());
    if part.is_empty() || !wb.has_part(&part) || !wb.has_part(STYLES) {
        return Err("no worksheet or no styles");
    }
    if wb.over_part_cap(&part) {
        return Err("a sheet is over the size cap");
    }
    let xml = wb.read_raw(&part).map_err(|_| "the sheet cannot be read")?;
    lap("read");

    sheet_head(&xml).ok_or("the sheet's elements have a prefix")?;
    let rows = cell_scan::scan_rows(&xml).ok_or("the rows cannot be read in order")?;
    if rows.body.is_empty() && xml[rows.body.start - 2] == b'/' {
        return Err("the sheet is empty");
    }
    if has_markup(&xml[..rows.body.start]) || has_markup(&xml[rows.body.end..]) {
        return Err("comments in the sheet");
    }
    let last_row = rows.rows.last().map_or(0, |r| r.r);
    if plan.from_top.is_some_and(|r| r >= last_row) {
        return Err("a copied format covers whole columns");
    }
    lap("scan");
    if uncached(&xml, &rows).ok_or("the cells cannot be read")? {
        return Err("a formula has no cached value");
    }
    lap("formulas");
    check_other_sheets(&mut wb, &part)?;
    lap("other sheets");

    // The stand-in sheet: the rows the ops read or write. The last row tells `copy_format`
    // how long the columns are.
    let mut wanted = plan.rows.clone();
    if plan.copies {
        wanted.insert(last_row);
    }
    let format_rows: BTreeSet<u32> = plan.cells.iter().map(|p| p.0 + 1).collect();
    let mut mini = Vec::with_capacity(rows.body.start + 4096);
    mini.extend_from_slice(&xml[..rows.body.start]);
    for loc in wanted.iter().filter_map(|&r| rows.row(r)) {
        let row = &xml[loc.start..loc.end];
        if has_markup(row) {
            return Err("comments in the sheet");
        }
        if format_rows.contains(&loc.r) {
            if loc.is_empty_tag() {
                return Err("a formatted cell is in an empty row element");
            }
            let cells = cell_scan::row_cells(&xml, loc).ok_or("a row cannot be read")?;
            if cells.windows(2).any(|w| w[0].col >= w[1].col) {
                return Err("the cells of a row are out of order");
            }
        }
        mini.extend_from_slice(row);
    }
    mini.extend_from_slice(&xml[rows.body.end..]);
    let doc = xml::parse(&mini).map_err(|_| "the sheet cannot be read")?;
    let merges = |root: &El| root.child("mergeCells").map(serialize);
    let before = (
        mini_cells(&doc.root),
        row_attrs(&doc.root),
        frame(&doc.root),
        merges(&doc.root),
    );
    wb.put_parsed(&part, doc);
    let (scope, applied) = apply_ops(&mut wb, ops).map_err(|_| "the engine refuses the ops")?;
    if wb.formulas_changed
        || !wb.written.is_empty()
        || !wb.spill_cleared.is_empty()
        || wb.dirty.iter().any(|p| p != &part && p != STYLES)
    {
        return Err("more than the sheet and the styles changed");
    }
    lap("apply");

    let root = &wb.doc(&part).map_err(|_| "the sheet cannot be read")?.root;
    if frame(root) != before.2 {
        return Err("more than cells and merges changed");
    }
    let mut edits: Vec<ByteEdit> = Vec::new();
    let mut new_rows: Vec<(u32, Vec<u8>)> = Vec::new();
    let after_rows = row_attrs(root);
    if before.1.keys().any(|r| !after_rows.contains_key(r)) {
        return Err("a row went away");
    }
    for (r, attrs) in &after_rows {
        let Some(old) = before.1.get(r) else {
            continue;
        };
        if old == attrs {
            continue;
        }
        let kept = old.iter().filter(|(k, _)| k != "spans");
        if !format_rows.contains(r) || !kept.eq(attrs.iter()) {
            return Err("a row changed more than its spans");
        }
        let loc = rows.row(*r).ok_or("a row cannot be read")?;
        let tag = without_spans(&xml[loc.start..loc.open_end]).ok_or("a row cannot be read")?;
        edits.push((loc.start, loc.open_end, 0, tag));
    }
    for row in root.child("sheetData").into_iter().flat_map(|sd| sd.els()) {
        let r = row_num(row).ok_or("a row has no number")?;
        if rows.row(r).is_none() {
            let bytes = serialize(row);
            let at = rows.rows.get(rows.first_at_or_after(r));
            let at = at.map_or(rows.body.end, |l| l.start);
            edits.push((at, at, r, bytes.clone()));
            new_rows.push((r, bytes));
        }
    }

    let after = mini_cells(root);
    if before.0.keys().any(|p| !after.contains_key(p)) {
        return Err("a cell went away");
    }
    let mut cells: Vec<PatchedCell> = Vec::new();
    let mut in_row: Option<(u32, Vec<cell_scan::CellLoc>)> = None;
    for (p, new) in &after {
        let old = before.0.get(p);
        if old == Some(new) {
            continue;
        }
        if !plan.cells.contains(p) {
            return Err("another cell changed");
        }
        let mut written = new.clone();
        if let Some(loc) = rows.row(p.0 + 1) {
            if in_row.as_ref().is_none_or(|(r, _)| *r != p.0) {
                let have = cell_scan::row_cells(&xml, loc).ok_or("a row cannot be read")?;
                in_row = Some((p.0, have));
            }
            let have = in_row.as_ref().map_or(&[][..], |(_, h)| h.as_slice());
            let i = have.partition_point(|h| h.col < p.1);
            match have.get(i) {
                Some(h) if h.col == p.1 => {
                    let cell = restyled(&xml[h.start..h.end], new);
                    written = cell.ok_or("a cell changed more than its format")?;
                    edits.push((h.start, h.end, p.1, written.clone()));
                }
                next => {
                    let at = next.map_or(loc.body().end, |h| h.start);
                    edits.push((at, at, p.1, written.clone()));
                }
            }
        }
        cells.push(PatchedCell {
            row: p.0,
            col: p.1,
            xml: written,
            declared: true,
        });
    }
    let merges_changed = merges(root) != before.3;
    if merges_changed {
        edits.push(merges_edit(&xml, rows.body.end, root)?);
    }
    let old_box = cell_scan::cell_box(&xml, &rows.rows).ok_or("the cells cannot be read")?;
    let boxes = cells.iter().map(|c| Some((c.row, c.col, c.row, c.col)));
    let all = boxes.fold(old_box, cell_scan::joined);
    edits.extend(dimension_edit(&xml, rows.sheet_data, all));
    let out_xml = apply_edits(&xml, edits).map_err(|_| "the changes overlap")?;
    lap("splice");
    let bytes = wb
        .save_spliced(&part, out_xml.clone())
        .map_err(|_| "the workbook cannot be saved")?;
    lap("save");
    Ok(FastStyled {
        bytes,
        scope,
        applied,
        patch: CellPatch {
            others: Vec::new(),
            sheet: name,
            index,
            part,
            orig_xml: xml,
            xml: out_xml,
            cells,
            declared: plan.cells.into_iter().collect(),
            recalculated: Vec::new(),
            new_rows,
        },
        merges_changed,
        timings,
    })
}

#[cfg(test)]
#[path = "style_patch_tests.rs"]
pub(crate) mod tests;
