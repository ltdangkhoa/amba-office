//! Scoped verification gate of cell formats and merges spliced into a worksheet
//! ([`crate::xlsx::style_patch`]), like [`crate::gate_cells`] for typed cells.
//!
//! A format changes no value, so this gate checks that nothing but formats and merges
//! changed, independently of the code that wrote them:
//! - **package**: the same entries in the same order; every entry is byte-identical except the
//!   sheet (it inflates to the declared XML), the styles (only added to: every original item
//!   keeps its place and content) and the workbook part (only `calcPr` may change, to
//!   `fullCalcOnLoad="1"`);
//! - **sheet**: the head is unchanged but for a `<dimension>` that names the range of the
//!   cells; what follows the rows is unchanged but for `<mergeCells>`, whose ranges are the
//!   original ones with the merges of the ops applied, in its place among the other elements;
//! - **rows**: none goes away, none changes its start tag except that a row of formatted cells
//!   may lose its optional `spans`; a new row holds only formatted cells;
//! - **cells**: outside the formatted cells every byte is the original; a formatted cell keeps
//!   its content byte for byte and every attribute but its format index, which the styles
//!   have; a new cell is a formatted cell without content.
//!
//! No problem it reports quotes the content of a cell.

use std::collections::BTreeSet;

use crate::gate::{ChangedCell, GateReport};
use crate::gate_cells::{check_package, holds_sheet, parse, ser, Ctx};
use crate::verifier::model_xlsx::parse_styles;
use crate::verifier::wellformed;
use crate::verifier::xml::El;
use crate::xlsx::axis_format::whole_of;
use crate::xlsx::cell_scan::{self, CellBox, CellLoc, RowLoc, SheetRows};
use crate::xlsx::ops::Op;
use crate::xlsx::size_patch::{find, find_tag, tag_attrs, tag_end};
use crate::xlsx::{cell_name, parse_range};

/// Most cells listed in [`GateReport::changed_cells`], as in the full gate.
const MAX_CHANGED_CELLS: usize = 2_000;

/// What the elements before `<mergeCells>` in a worksheet may be, after the rows.
const BEFORE_MERGES: [&str; 8] = [
    "sheetCalcPr",
    "sheetProtection",
    "protectedRanges",
    "scenarios",
    "autoFilter",
    "sortState",
    "dataConsolidate",
    "customSheetViews",
];

/// What the ops ask for.
#[derive(Default)]
struct Asked {
    sheet: String,
    /// The cells whose format may change.
    cells: BTreeSet<(u32, u32)>,
    /// The cells that must be in the sheet afterwards.
    written: BTreeSet<(u32, u32)>,
    /// Merges in order: the range as written, and whether it is added.
    merges: Vec<(String, bool)>,
}

fn asked(ops: &[Op]) -> Result<Asked, String> {
    let mut out = Asked::default();
    for (i, op) in ops.iter().enumerate() {
        let (sheet, range, writes) = match op {
            Op::SetFormat {
                sheet,
                range,
                style,
                style_from,
            } => {
                let asks = style.as_ref().is_some_and(|s| !s.change().is_empty());
                (sheet, range, Some(asks || style_from.is_some()))
            }
            Op::CopyFormat { sheet, to, .. } => (sheet, to, Some(true)),
            Op::MergeCells { sheet, range } | Op::UnmergeCells { sheet, range } => {
                (sheet, range, None)
            }
            _ => return Err("only formats and merges are verified here".into()),
        };
        if i > 0 && out.sheet != *sheet {
            return Err("the ops write more than one sheet".into());
        }
        out.sheet.clone_from(sheet);
        if whole_of(range)?.is_some() {
            return Err("whole rows and columns are not verified here".into());
        }
        let (a, b) = parse_range(&range.to_ascii_uppercase())?;
        let Some(writes) = writes else {
            let r = format!("{}:{}", cell_name(a.row, a.col), cell_name(b.row, b.col));
            out.merges.push((r, matches!(op, Op::MergeCells { .. })));
            continue;
        };
        for r in a.row..=b.row {
            for c in a.col..=b.col {
                out.cells.insert((r, c));
                if writes {
                    out.written.insert((r, c));
                }
            }
        }
    }
    Ok(out)
}

/// Checks a format splice: `orig_zip`/`out_zip` the packages, `part` the worksheet entry,
/// `orig_xml`/`out_xml` its text before and after, `ops` the batch.
pub fn verify_style_patch(
    orig_zip: &[u8],
    out_zip: &[u8],
    part: &str,
    orig_xml: &[u8],
    out_xml: &[u8],
    ops: &[Op],
) -> GateReport {
    let mut r = GateReport::default();
    let mut ctx = Ctx::default();
    let held = std::thread::scope(|s| {
        let held = s.spawn(|| holds_sheet(out_zip, part, out_xml));
        let package = check_package(orig_zip, out_zip, part, &mut r, &mut ctx);
        held.join()
            .unwrap_or_else(|_| Err("the sheet check panicked".into()))
            .and(package)
    });
    let result = held
        .and_then(|()| only_formats(&r, part))
        .and_then(|()| wellformed::no_new_characters(out_xml, Some(orig_xml)))
        .map_err(|e| format!("package: {e}"))
        .and_then(|()| {
            let asked = asked(ops)?;
            let (ra, rb) = check_sheet(orig_xml, out_xml, &asked, ctx.xf_count())
                .map_err(|e| format!("outside the requested change: {e}"))?;
            Ok(changed_cells((orig_xml, &ra), (out_xml, &rb), &asked, &ctx))
        });
    match result {
        Ok(changed) => r.changed_cells = changed,
        Err(e) => r.problems.push(e),
    }
    r.ok = r.problems.is_empty();
    r
}

/// The parts a format may change. [`check_package`] also lets a cell edit add shared strings
/// and drop the calculation chain.
fn only_formats(r: &GateReport, part: &str) -> Result<(), String> {
    if let Some(n) = r.parts_removed.first() {
        return Err(format!("{n} was removed"));
    }
    let may = |n: &String| n == part || n == "xl/styles.xml" || n == "xl/workbook.xml";
    match r.parts_changed.iter().find(|n| !may(n)) {
        Some(n) => Err(format!("{n} changed")),
        None => Ok(()),
    }
}

/// The attributes of a tag: names and values.
type Attrs = Vec<(Vec<u8>, Vec<u8>)>;

/// Attributes of a start tag, sorted, without `drop`; whether it is self-closing.
fn attrs(tag: &[u8], drop: &[u8]) -> Result<(Attrs, bool), String> {
    let (mut a, empty) = tag_attrs(tag)?;
    a.sort();
    if a.windows(2).any(|w| w[0].0 == w[1].0) {
        return Err("a tag repeats an attribute".into());
    }
    a.retain(|(k, _)| k != drop);
    Ok((a, empty))
}

fn check_sheet(
    orig: &[u8],
    out: &[u8],
    asked: &Asked,
    formats: usize,
) -> Result<(SheetRows, SheetRows), String> {
    let (ra, rb) = std::thread::scope(|s| {
        let a = s.spawn(|| cell_scan::scan_rows(orig));
        let b = cell_scan::scan_rows(out);
        (a.join().ok().flatten(), b)
    });
    let ra = ra.ok_or("original rows not readable")?;
    let rb = rb.ok_or("patched rows not readable")?;
    check_head(orig, &ra, out, &rb)?;
    check_tail(orig, &ra, out, &rb, &asked.merges)?;

    let mut c = Cells {
        asked,
        formats,
        seen: 0,
    };
    // The text between rows stays as it was; a new row may stand anywhere in it.
    let (mut gap_a, mut gap_b) = (Vec::new(), Vec::new());
    let (mut at_a, mut at_b) = (ra.body.start, rb.body.start);
    let mut old = ra.rows.iter().peekable();
    for row in &rb.rows {
        gap_b.extend_from_slice(&out[at_b..row.start]);
        at_b = row.end;
        if let Some(o) = old.next_if(|o| o.r <= row.r) {
            if o.r < row.r {
                return Err(format!("row {} was removed", o.r));
            }
            gap_a.extend_from_slice(&orig[at_a..o.start]);
            at_a = o.end;
            if gap_a != gap_b {
                return Err(format!("the text before row {} changed", row.r));
            }
            gap_a.clear();
            gap_b.clear();
            c.row(orig, o, out, row)?;
        } else {
            c.new_row(out, row)?;
        }
    }
    if let Some(o) = old.next() {
        return Err(format!("row {} was removed", o.r));
    }
    gap_a.extend_from_slice(&orig[at_a..ra.body.end]);
    gap_b.extend_from_slice(&out[at_b..rb.body.end]);
    if gap_a != gap_b {
        return Err("the text after the last row changed".into());
    }
    if c.seen < asked.written.len() {
        return Err("a formatted cell is not in the sheet".into());
    }
    Ok((ra, rb))
}

/// The head and its `<dimension>`: before it, its attributes but `ref`, after it, and `ref`.
type Head<'a> = (&'a [u8], Attrs, &'a [u8], Vec<u8>);

fn dimension(head: &[u8]) -> Result<Option<Head<'_>>, String> {
    let Some(s) = find_tag(head, b"dimension", 0) else {
        return Ok(None);
    };
    let e = tag_end(head, s).ok_or("unterminated <dimension>")?;
    let range = cell_scan::attr(&head[s..e], b"ref").ok_or("<dimension> without ref")?;
    let rest = attrs(&head[s..e], b"ref")?.0;
    Ok(Some((&head[..s], rest, &head[e..], range.to_vec())))
}

fn check_head(orig: &[u8], ra: &SheetRows, out: &[u8], rb: &SheetRows) -> Result<(), String> {
    let (a, b) = (&orig[..ra.body.start], &out[..rb.body.start]);
    match (dimension(a)?, dimension(b)?) {
        (None, None) if a == b => Ok(()),
        (Some(x), Some(y)) => {
            if (x.0, &x.1, x.2) != (y.0, &y.1, y.2) {
                return Err("the sheet head changed outside <dimension>".into());
            }
            let named = std::str::from_utf8(&y.3).map_err(|e| e.to_string())?;
            let (p, q) = parse_range(named)?;
            let cells = cell_scan::cell_box(out, &rb.rows).ok_or("patched cells not readable")?;
            if (p.row, p.col, q.row, q.col) != cells.unwrap_or_default() {
                return Err("<dimension> is not the range of the cells".into());
            }
            Ok(())
        }
        _ => Err("the sheet head changed".into()),
    }
}

/// `tail` cut around its `<mergeCells>` element.
fn cut_merges(tail: &[u8]) -> Result<(&[u8], &[u8]), String> {
    let Some(s) = find_tag(tail, b"mergeCells", 0) else {
        return Ok((tail, &[]));
    };
    let e = tag_end(tail, s).ok_or("unterminated <mergeCells>")?;
    if tail[e - 2] == b'/' {
        return Ok((&tail[..s], &tail[e..]));
    }
    let close = find(tail, b"</mergeCells>", e).ok_or("unterminated <mergeCells>")?;
    Ok((&tail[..s], &tail[close + b"</mergeCells>".len()..]))
}

/// The cells the full gate would report. It counts a cell that holds a value, a formula or a
/// format, and of an empty cell behind a merged range only the borders. A format changes no
/// value, so what is reported here are empty cells that begin or cease to count.
fn changed_cells(
    (orig, ra): (&[u8], &SheetRows),
    (out, rb): (&[u8], &SheetRows),
    asked: &Asked,
    ctx: &Ctx,
) -> Vec<ChangedCell> {
    let mut places = asked.cells.clone();
    for (range, _) in &asked.merges {
        if let Ok((a, b)) = parse_range(range) {
            places.extend((a.row..=b.row).flat_map(|r| (a.col..=b.col).map(move |c| (r, c))));
        }
    }
    let (Some(first), Some(last)) = (places.first(), places.last()) else {
        return Vec::new();
    };
    let rows = (first.0, last.0);
    let mut was = Counted::new(orig, ra, rows);
    let mut is = Counted::new(out, rb, rows);
    // Formats are only added, so those of the output hold for the original too.
    let styles = std::cell::LazyCell::new(|| parse_styles(ctx.styles()).xf_keys);
    let bordered = |xf: usize| {
        let border = styles.get(xf).and_then(|k| {
            let mut fields = k.split('§');
            fields.find(|p| p.starts_with("border="))
        });
        border.is_some_and(|b| b != "border=border[][]")
    };
    places
        .into_iter()
        .filter(|&p| was.counts(p, &bordered) != is.counts(p, &bordered))
        .take(MAX_CHANGED_CELLS)
        .map(|(row, col)| ChangedCell {
            sheet: asked.sheet.clone(),
            row,
            col,
            old_value: None,
            old_formula: None,
            new_value: None,
            new_formula: None,
        })
        .collect()
}

/// One side of [`changed_cells`], asked row by row.
struct Counted<'a> {
    xml: &'a [u8],
    rows: &'a SheetRows,
    merged: Vec<CellBox>,
    /// The cells of the row asked last.
    row: Option<(u32, Vec<CellLoc>)>,
}

impl<'a> Counted<'a> {
    /// `within`: the first and the last row that will be asked for.
    fn new(xml: &'a [u8], rows: &'a SheetRows, within: (u32, u32)) -> Self {
        let tail = &xml[rows.body.end..];
        let mut merged = Vec::new();
        let mut at = 0;
        while let Some(s) = find_tag(tail, b"mergeCell", at) {
            let Some(e) = tag_end(tail, s) else { break };
            at = e;
            let range = cell_scan::attr(&tail[s..e], b"ref");
            let range = range.and_then(|r| std::str::from_utf8(r).ok());
            if let Some(Ok((a, b))) = range.map(parse_range) {
                if a.row <= within.1 && b.row >= within.0 {
                    merged.push((a.row, a.col, b.row, b.col));
                }
            }
        }
        Counted {
            xml,
            rows,
            merged,
            row: None,
        }
    }

    fn counts(&mut self, p: (u32, u32), bordered: &impl Fn(usize) -> bool) -> bool {
        if self.row.as_ref().is_none_or(|(r, _)| *r != p.0) {
            let row = self.rows.row(p.0 + 1);
            let cells = row.and_then(|r| cell_scan::row_cells(self.xml, r));
            self.row = Some((p.0, cells.unwrap_or_default()));
        }
        let cells = self.row.as_ref().map_or(&[][..], |(_, c)| c.as_slice());
        let Ok(i) = cells.binary_search_by_key(&p.1, |c| c.col) else {
            return false;
        };
        let raw = cell_scan::read_cell(self.xml, &cells[i]);
        if raw.f.is_some()
            || raw.v.is_some_and(|v| !v.is_empty())
            || raw.inline.is_some_and(|t| !t.is_empty())
        {
            return true;
        }
        let tag = &self.xml[cells[i].start..cells[i].open_end];
        let xf = cell_scan::attr(tag, b"s")
            .and_then(|s| std::str::from_utf8(s).ok()?.parse().ok())
            .unwrap_or(0);
        let behind = |m: &CellBox| {
            (m.0..=m.2).contains(&p.0) && (m.1..=m.3).contains(&p.1) && (m.0, m.1) != p
        };
        xf != 0 && (!self.merged.iter().any(behind) || bordered(xf))
    }
}

/// The end of the sheet as a tree: a worksheet with the original namespaces and no rows.
fn tail_tree(xml: &[u8], rows: &SheetRows) -> Result<El, String> {
    let root = find_tag(xml, b"worksheet", 0).ok_or("no <worksheet>")?;
    let open = tag_end(xml, root).ok_or("unterminated <worksheet>")?;
    let mut x = xml[root..open].to_vec();
    x.extend_from_slice(b"<sheetData>");
    x.extend_from_slice(&xml[rows.body.end..]);
    parse(&x, "the end of the sheet")
}

fn check_tail(
    orig: &[u8],
    ra: &SheetRows,
    out: &[u8],
    rb: &SheetRows,
    merges: &[(String, bool)],
) -> Result<(), String> {
    let (a, b) = (&orig[ra.body.end..], &out[rb.body.end..]);
    if merges.is_empty() {
        return if a == b {
            Ok(())
        } else {
            Err("the sheet changed after <sheetData>".into())
        };
    }
    let ((a0, a1), (b0, b1)) = (cut_merges(a)?, cut_merges(b)?);
    if [a0, a1].concat() != [b0, b1].concat() {
        return Err("the sheet changed after <sheetData> outside its merges".into());
    }
    let (ta, tb) = (tail_tree(orig, ra)?, tail_tree(out, rb)?);
    let list = |t: &El| -> Vec<String> {
        let m = t.child("mergeCells");
        m.map(|m| m.els().map(ser).collect()).unwrap_or_default()
    };
    let mut want = list(&ta);
    for (range, add) in merges {
        let own = ser(&El::new("mergeCell").with_attr("ref", range));
        if *add {
            want.push(own);
        } else {
            let n = want.len();
            want.retain(|m| *m != own);
            if want.len() == n {
                return Err(format!("{range} was not merged"));
            }
        }
    }
    if list(&tb) != want {
        return Err("the merged ranges are not the ones asked for".into());
    }
    let place = |t: &El| t.els().position(|e| e.name == "mergeCells");
    let Some(at) = place(&tb) else {
        return if want.is_empty() {
            Ok(())
        } else {
            Err("the merged ranges are in the wrong place".into())
        };
    };
    let count = tb.child("mergeCells").and_then(|m| m.get("count"));
    if want.is_empty() || count != Some(want.len().to_string().as_str()) {
        return Err("the count of merged ranges is wrong".into());
    }
    // An element that was there keeps its place; a new one goes where the schema has it.
    let before = |e: &El| e.name == "sheetData" || BEFORE_MERGES.contains(&e.name.as_str());
    let right = match place(&ta) {
        Some(old) => old == at,
        None => tb.els().take(at).all(before) && !tb.els().skip(at + 1).any(before),
    };
    if !right {
        return Err("the merged ranges are in the wrong place".into());
    }
    Ok(())
}

struct Cells<'a> {
    asked: &'a Asked,
    /// How many cell formats the styles have.
    formats: usize,
    /// How many of the cells that must be in the sheet were met.
    seen: usize,
}

impl Cells<'_> {
    fn new_row(&mut self, out: &[u8], row: &RowLoc) -> Result<(), String> {
        let tag = attrs(&out[row.start..row.open_end], b"r")?.0;
        let cells = cell_scan::row_cells(out, row).ok_or("a new row's cells are not readable")?;
        if !tag.is_empty() || cells.is_empty() {
            return Err(format!("row {} was added with more than cells", row.r));
        }
        let mut at = row.body().start;
        let mut last = None;
        for c in &cells {
            if c.start != at || last.is_some_and(|l| l >= c.col) {
                return Err(format!("row {} was added with more than cells", row.r));
            }
            (at, last) = (c.end, Some(c.col));
            self.cell(None, out, c)?;
        }
        if at != row.body().end {
            return Err(format!("row {} was added with more than cells", row.r));
        }
        Ok(())
    }

    fn row(&mut self, orig: &[u8], a: &RowLoc, out: &[u8], b: &RowLoc) -> Result<(), String> {
        let own = (b.r - 1, 0)..=(b.r - 1, u32::MAX);
        let formatted = self.asked.cells.range(own).next().is_some();
        if !formatted {
            if orig[a.start..a.end] != out[b.start..b.end] {
                return Err(format!("row {} changed", b.r));
            }
            return Ok(());
        }
        let (ta, tb) = (&orig[a.start..a.open_end], &out[b.start..b.open_end]);
        if ta != tb && attrs(ta, b"spans")? != attrs(tb, b"")? {
            return Err(format!("the tag of row {} changed", b.r));
        }
        let ca = cell_scan::row_cells(orig, a).ok_or("original cells not readable")?;
        let cb = cell_scan::row_cells(out, b).ok_or("patched cells not readable")?;
        if between(orig, a, &ca) != between(out, b, &cb) {
            return Err(format!("row {} changed between its cells", b.r));
        }
        let mut old = ca.iter().peekable();
        let mut last = None;
        for c in &cb {
            if last.is_some_and(|l| l >= c.col) {
                return Err(format!("the cells of row {} are out of order", b.r));
            }
            last = Some(c.col);
            let o = old.next_if(|o| o.col <= c.col);
            if let Some(o) = o.filter(|o| o.col < c.col) {
                return Err(format!("{} was removed", cell_name(o.row, o.col)));
            }
            self.cell(o.map(|o| &orig[o.start..o.end]), out, c)?;
        }
        if let Some(o) = old.next() {
            return Err(format!("{} was removed", cell_name(o.row, o.col)));
        }
        Ok(())
    }

    /// A cell of the output against the element it was, if there was one.
    fn cell(&mut self, old: Option<&[u8]>, out: &[u8], c: &CellLoc) -> Result<(), String> {
        let p = (c.row, c.col);
        let at = || cell_name(p.0, p.1);
        let new = &out[c.start..c.end];
        if self.asked.written.contains(&p) {
            self.seen += 1;
        }
        if old == Some(new) {
            return Ok(());
        }
        if !self.asked.cells.contains(&p) {
            let what = if old.is_some() {
                "changed"
            } else {
                "was added"
            };
            return Err(format!("{} {what}", at()));
        }
        let index = |cell: &[u8]| -> Result<Option<usize>, String> {
            let tag = &cell[..tag_end(cell, 0).ok_or("unterminated <c>")?];
            let s = cell_scan::attr(tag, b"s");
            s.map(|s| std::str::from_utf8(s).ok().and_then(|s| s.parse().ok()))
                .map_or(Ok(None), |s| {
                    s.map(Some).ok_or(format!("{}: bad format index", at()))
                })
        };
        let format = index(new)?.unwrap_or(0);
        if format > 0 && format >= self.formats {
            return Err(format!("{}: format {format} is not in the styles", at()));
        }
        let (rest, body) = content(new)?;
        let same = match old {
            Some(old) => content(old)? == (rest, body),
            None => body.is_empty() && rest.len() == 1 && rest[0].0 == b"r",
        };
        match (same, old) {
            (true, _) => Ok(()),
            (_, Some(_)) => Err(format!("{} changed more than its format", at())),
            (_, None) => Err(format!("{} was added with content", at())),
        }
    }
}

/// The bytes of a row that are in none of its cells.
fn between(x: &[u8], row: &RowLoc, cells: &[CellLoc]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut at = row.body().start;
    for c in cells {
        out.extend_from_slice(&x[at..c.start]);
        at = c.end;
    }
    out.extend_from_slice(&x[at..row.body().end]);
    out
}

/// What a cell holds beside its format: its other attributes and its content.
type Content<'a> = (Attrs, &'a [u8]);

fn content(cell: &[u8]) -> Result<Content<'_>, String> {
    let e = tag_end(cell, 0).ok_or("unterminated <c>")?;
    let (rest, empty) = attrs(&cell[..e], b"s")?;
    let body = if empty {
        &[][..]
    } else {
        cell[e..].strip_suffix(b"</c>").ok_or("unterminated <c>")?
    };
    Ok((rest, body))
}

#[cfg(test)]
#[path = "gate_styles_tests.rs"]
mod tests;
