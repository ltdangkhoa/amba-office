//! Rows, columns and cells of a `table:table`: walking them with their repeats, isolating the
//! ones an edit lands on (a repeated row or cell is split there and nowhere else), inserting
//! and deleting rows and columns.

use std::collections::BTreeSet;

use super::super::model::{MAX_COLS, MAX_ROWS};
use super::super::xtree::{count, parse_fragment, XEl, XNode};
use super::{fail, SaveError};

pub(super) const ROW: &str = "table:table-row";
pub(super) const COL: &str = "table:table-column";
pub(super) const CELL: &str = "table:table-cell";
pub(super) const COVERED: &str = "table:covered-table-cell";
const ROW_GROUPS: [&str; 3] = [
    "table:table-row-group",
    "table:table-rows",
    "table:table-header-rows",
];
const COL_GROUPS: [&str; 3] = [
    "table:table-column-group",
    "table:table-columns",
    "table:table-header-columns",
];
pub(super) const ROWS_REPEATED: &str = "table:number-rows-repeated";
pub(super) const COLS_REPEATED: &str = "table:number-columns-repeated";

/// The two axes of the grid: which elements are slots, their groups, and the repeat attribute.
#[derive(Clone, Copy)]
pub(super) struct Axis {
    slot: &'static str,
    groups: &'static [&'static str],
    repeat: &'static str,
}

pub(super) const ROWS: Axis = Axis {
    slot: ROW,
    groups: &ROW_GROUPS,
    repeat: ROWS_REPEATED,
};
pub(super) const COLS: Axis = Axis {
    slot: COL,
    groups: &COL_GROUPS,
    repeat: COLS_REPEATED,
};

fn is_cell(name: &str) -> bool {
    name == CELL || name == COVERED
}

/// The repeat count of a slot node (`None` when the node is no slot of `axis`).
pub(super) fn slot_repeat(n: &XNode, axis: Axis) -> Option<u32> {
    match n {
        XNode::Row(r) if axis.slot == ROW => Some(r.repeat),
        XNode::El(e) if e.name == axis.slot => Some(count(e.attr(axis.repeat))),
        _ => None,
    }
}

/// The slot as an element (a raw row is parsed).
pub(super) fn materialize(src: &[u8], n: XNode) -> Result<XEl, SaveError> {
    match n {
        XNode::El(e) => Ok(e),
        XNode::Row(r) => parse_fragment(&src[r.span.clone()])
            .map_err(|e| fail("ods_corrupt", format!("content.xml row: {e}"))),
        XNode::Text(_) => Err(fail("ods_corrupt", "a text node is no row")),
    }
}

/// `e` with its repeat attribute set to `n` (removed for 1).
pub(super) fn with_repeat(mut e: XEl, attr: &str, n: u32) -> XEl {
    if n <= 1 {
        e.remove(attr);
    } else {
        e.set(attr, &n.to_string());
    }
    e
}

type SlotFn<'a> = dyn FnMut(u32, XNode) -> Result<Vec<XNode>, SaveError> + 'a;

/// Walks the slots of `axis` under `parent` in order, replacing each by what `f` returns for
/// it and its first index; groups left without slots are dropped. Returns the slots' total.
pub(super) fn map_slots(
    parent: &mut XEl,
    axis: Axis,
    f: &mut SlotFn<'_>,
) -> Result<u32, SaveError> {
    let mut at = 0u32;
    walk(&mut parent.children, axis, &mut at, f)?;
    Ok(at)
}

fn walk(
    children: &mut Vec<XNode>,
    axis: Axis,
    at: &mut u32,
    f: &mut SlotFn<'_>,
) -> Result<(), SaveError> {
    // Most nodes stay: rebuild only from the first one `f` replaces.
    let old = std::mem::take(children);
    children.reserve(old.len());
    for node in old {
        if let Some(n) = slot_repeat(&node, axis) {
            let start = *at;
            *at = at.saturating_add(n);
            children.extend(f(start, node)?);
            continue;
        }
        match node {
            XNode::El(mut e) if axis.groups.contains(&e.name.as_str()) => {
                walk(&mut e.children, axis, at, f)?;
                if e.children
                    .iter()
                    .any(|c| slot_repeat(c, axis).is_some() || is_group(c, axis))
                {
                    children.push(XNode::El(e));
                }
            }
            other => children.push(other),
        }
    }
    Ok(())
}

fn is_group(n: &XNode, axis: Axis) -> bool {
    matches!(n, XNode::El(e) if axis.groups.contains(&e.name.as_str()))
}

/// Splits a slot covering `start..start + n` into the pieces before `from`, `from..to` and
/// after `to` (each clipped to the slot); empty pieces are left out. Pieces are
/// `(first index, count, node)`.
pub(super) fn split(
    src: &[u8],
    node: XNode,
    axis: Axis,
    start: u32,
    from: u32,
    to: u32,
) -> Result<Vec<(u32, u32, XNode)>, SaveError> {
    let n = slot_repeat(&node, axis).unwrap_or(1);
    let end = start + n;
    let (a, b) = (from.clamp(start, end), to.clamp(start, end));
    let cuts: Vec<(u32, u32)> = [(start, a), (a, b), (b, end)]
        .into_iter()
        .filter(|(x, y)| y > x)
        .collect();
    if cuts.len() == 1 {
        return Ok(vec![(start, n, node)]);
    }
    let el = materialize(src, node)?;
    Ok(cuts
        .into_iter()
        .map(|(x, y)| {
            (
                x,
                y - x,
                XNode::El(with_repeat(el.clone(), axis.repeat, y - x)),
            )
        })
        .collect())
}

/// A blank row repeated `n` times.
pub(super) fn blank_row(n: u32) -> XEl {
    let mut row = with_repeat(XEl::new(ROW), ROWS_REPEATED, n);
    row.push(XEl::new(CELL));
    row
}

/// A blank cell repeated `n` times.
pub(super) fn blank_cell(n: u32) -> XEl {
    with_repeat(XEl::new(CELL), COLS_REPEATED, n)
}

/// Index just past the last row or row group child of the table: where rows are appended.
fn rows_end(table: &XEl) -> usize {
    slots_end(table, ROWS)
}

/// Index just past the last slot or group of `axis` in the table (columns with none: before
/// the rows).
fn slots_end(table: &XEl, axis: Axis) -> usize {
    match table
        .children
        .iter()
        .rposition(|c| slot_repeat(c, axis).is_some() || is_group(c, axis))
    {
        Some(i) => i + 1,
        None if axis.slot == COL => table
            .children
            .iter()
            .position(|c| slot_repeat(c, ROWS).is_some() || is_group(c, ROWS))
            .unwrap_or(table.children.len()),
        None => table.children.len(),
    }
}

/// A blank slot of `axis` repeated `n` times.
fn blank(axis: Axis, n: u32) -> XEl {
    if axis.slot == ROW {
        blank_row(n)
    } else {
        with_repeat(XEl::new(COL), COLS_REPEATED, n)
    }
}

/// Calls `edit` on each row of `rows` (0-based), each isolated as a single row; rows past
/// the table's end are appended.
pub(super) fn edit_rows(
    table: &mut XEl,
    src: &[u8],
    rows: &BTreeSet<u32>,
    edit: &mut dyn FnMut(u32, &mut XEl) -> Result<(), SaveError>,
) -> Result<(), SaveError> {
    edit_slots(table, src, ROWS, rows, edit)
}

/// [`edit_rows`] for either axis.
pub(super) fn edit_slots(
    table: &mut XEl,
    src: &[u8],
    axis: Axis,
    rows: &BTreeSet<u32>,
    edit: &mut dyn FnMut(u32, &mut XEl) -> Result<(), SaveError>,
) -> Result<(), SaveError> {
    if rows.is_empty() {
        return Ok(());
    }
    let max = if axis.slot == ROW { MAX_ROWS } else { MAX_COLS };
    let total = map_slots(table, axis, &mut |start, node| {
        let n = slot_repeat(&node, axis).unwrap_or(1);
        let hit: Vec<u32> = rows
            .range(start..start.saturating_add(n))
            .copied()
            .collect();
        if hit.is_empty() {
            return Ok(vec![node]);
        }
        let mut pieces = vec![(start, n, node)];
        for r in hit {
            let (i, &(s, _, _)) = pieces
                .iter()
                .enumerate()
                .find(|(_, p)| p.0 <= r && r < p.0 + p.1)
                .expect("row in a piece");
            let (s0, _, node) = pieces.remove(i);
            debug_assert_eq!(s0, s);
            let mut parts = split(src, node, axis, s0, r, r + 1)?;
            for p in parts.iter_mut() {
                if p.0 == r {
                    let mut el =
                        materialize(src, std::mem::replace(&mut p.2, XNode::Text(String::new())))?;
                    edit(r, &mut el)?;
                    p.2 = XNode::El(el);
                }
            }
            for (k, p) in parts.into_iter().enumerate() {
                pieces.insert(i + k, p);
            }
        }
        Ok(pieces.into_iter().map(|p| p.2).collect())
    })?;
    let past: Vec<u32> = rows.range(total..).copied().collect();
    if past.is_empty() {
        return Ok(());
    }
    let mut at = slots_end(table, axis);
    let mut next = total;
    for r in past {
        if r >= max {
            return Err(fail(
                "ods_edit_unsupported",
                "a row or column past the last one",
            ));
        }
        if r > next {
            table.children.insert(at, XNode::El(blank(axis, r - next)));
            at += 1;
        }
        let mut row = blank(axis, 1);
        edit(r, &mut row)?;
        table.children.insert(at, XNode::El(row));
        at += 1;
        next = r + 1;
    }
    Ok(())
}

/// Calls `edit` on each cell of `cols` in `row`, each isolated as a single cell; cells past
/// the row's end are appended (after blank filler cells).
pub(super) fn edit_cells(
    row: &mut XEl,
    cols: &BTreeSet<u32>,
    edit: &mut dyn FnMut(u32, &mut XEl) -> Result<(), SaveError>,
) -> Result<(), SaveError> {
    let old = std::mem::take(&mut row.children);
    let mut at = 0u32;
    for node in old {
        let XNode::El(e) = node else {
            row.children.push(node);
            continue;
        };
        if !is_cell(&e.name) {
            row.children.push(XNode::El(e));
            continue;
        }
        let n = count(e.attr(COLS_REPEATED));
        let start = at;
        at = at.saturating_add(n);
        let hit: Vec<u32> = cols
            .range(start..start.saturating_add(n))
            .copied()
            .collect();
        if hit.is_empty() {
            row.children.push(XNode::El(e));
            continue;
        }
        let mut s = start;
        for c in hit {
            if c > s {
                row.push(with_repeat(e.clone(), COLS_REPEATED, c - s));
            }
            let mut one = with_repeat(e.clone(), COLS_REPEATED, 1);
            // A copy of a merge anchor is no anchor.
            if c != start {
                one.remove("table:number-columns-spanned");
                one.remove("table:number-rows-spanned");
            }
            edit(c, &mut one)?;
            row.push(one);
            s = c + 1;
        }
        if start + n > s {
            let mut rest = with_repeat(e, COLS_REPEATED, start + n - s);
            rest.remove("table:number-columns-spanned");
            rest.remove("table:number-rows-spanned");
            row.push(rest);
        }
    }
    let mut next = at;
    for &c in cols.range(at..) {
        if c >= MAX_COLS {
            return Err(fail(
                "ods_edit_unsupported",
                "a column past the last column",
            ));
        }
        if c > next {
            row.push(blank_cell(c - next));
        }
        let mut one = XEl::new(CELL);
        edit(c, &mut one)?;
        row.push(one);
        next = c + 1;
    }
    Ok(())
}

/// The cells of a row with their first column, in order.
pub(super) fn cells(row: &XEl) -> Vec<(u32, u32, &XEl)> {
    let mut out = Vec::new();
    let mut at = 0u32;
    for e in row.elements() {
        if is_cell(&e.name) {
            let n = count(e.attr(COLS_REPEATED));
            out.push((at, n, e));
            at = at.saturating_add(n);
        }
    }
    out
}

/// Inserts `n` rows before 0-based `at`. Rows past the sheet's last row are dropped from the
/// trailing filler.
pub(super) fn insert_rows(table: &mut XEl, src: &[u8], at: u32, n: u32) -> Result<(), SaveError> {
    let mut done = false;
    let total = map_slots(table, ROWS, &mut |start, node| {
        let k = slot_repeat(&node, ROWS).unwrap_or(1);
        if done || !(start..start + k).contains(&at) {
            return Ok(vec![node]);
        }
        done = true;
        let mut out = Vec::new();
        for (s, _, piece) in split(src, node, ROWS, start, at, at)? {
            if s == at {
                out.push(XNode::El(blank_row(n)));
            }
            out.push(piece);
        }
        if out.len() == 1 {
            out.push(XNode::El(blank_row(n)));
            out.swap(0, 1);
        }
        Ok(out)
    })?;
    if done {
        trim(table, src, ROWS, total + n, MAX_ROWS)?;
    }
    Ok(())
}

/// Deletes the rows `at..at + n`.
pub(super) fn delete_rows(table: &mut XEl, src: &[u8], at: u32, n: u32) -> Result<(), SaveError> {
    delete_slots(table, src, ROWS, at, n)?;
    if !table
        .elements()
        .any(|e| e.name == ROW || ROW_GROUPS.contains(&e.name.as_str()))
        && !table.children.iter().any(|c| matches!(c, XNode::Row(_)))
    {
        let at = rows_end(table);
        table.children.insert(at, XNode::El(blank_row(1)));
    }
    Ok(())
}

fn delete_slots(
    parent: &mut XEl,
    src: &[u8],
    axis: Axis,
    at: u32,
    n: u32,
) -> Result<(), SaveError> {
    let end = at.saturating_add(n);
    map_slots(parent, axis, &mut |start, node| {
        let k = slot_repeat(&node, axis).unwrap_or(1);
        if start + k <= at || start >= end {
            return Ok(vec![node]);
        }
        Ok(split(src, node, axis, start, at, end)?
            .into_iter()
            .filter(|p| !(at <= p.0 && p.0 < end))
            .map(|p| p.2)
            .collect())
    })?;
    Ok(())
}

/// Lowers the repeat of the last slots so the axis ends at `max`.
fn trim(parent: &mut XEl, src: &[u8], axis: Axis, total: u32, max: u32) -> Result<(), SaveError> {
    if total <= max {
        return Ok(());
    }
    delete_slots(parent, src, axis, max, total - max)
}

/// Inserts `n` columns before 0-based `at`: column declarations and every row's cells.
pub(super) fn insert_cols(table: &mut XEl, src: &[u8], at: u32, n: u32) -> Result<(), SaveError> {
    let mut done = false;
    let total = map_slots(table, COLS, &mut |start, node| {
        let k = slot_repeat(&node, COLS).unwrap_or(1);
        if done || !(start..start + k).contains(&at) {
            return Ok(vec![node]);
        }
        done = true;
        let mut out = Vec::new();
        for (s, _, piece) in split(src, node, COLS, start, at, at)? {
            if s == at {
                out.push(XNode::El(with_repeat(XEl::new(COL), COLS_REPEATED, n)));
            }
            out.push(piece);
        }
        if out.len() == 1 {
            out.insert(0, XNode::El(with_repeat(XEl::new(COL), COLS_REPEATED, n)));
        }
        Ok(out)
    })?;
    if done {
        trim(table, src, COLS, total + n, MAX_COLS)?;
    }
    rewrite_row_cells(table, src, &mut |row| {
        let width: u32 = cells(row).iter().map(|c| c.1).sum();
        if width <= at {
            return Ok(false);
        }
        insert_cells(row, at, n);
        trim_cells(row, width + n);
        Ok(true)
    })
}

/// Deletes the columns `at..at + n`.
pub(super) fn delete_cols(table: &mut XEl, src: &[u8], at: u32, n: u32) -> Result<(), SaveError> {
    delete_slots(table, src, COLS, at, n)?;
    if !table
        .elements()
        .any(|e| e.name == COL || COL_GROUPS.contains(&e.name.as_str()))
    {
        // A table keeps at least one column declaration, before its rows.
        let first_row = table
            .children
            .iter()
            .position(|c| slot_repeat(c, ROWS).is_some() || is_group(c, ROWS))
            .unwrap_or(table.children.len());
        table.children.insert(first_row, XNode::El(XEl::new(COL)));
    }
    rewrite_row_cells(table, src, &mut |row| {
        let width: u32 = cells(row).iter().map(|c| c.1).sum();
        if width <= at {
            return Ok(false);
        }
        delete_cells(row, at, n);
        if !row.elements().any(|e| is_cell(&e.name)) {
            row.push(XEl::new(CELL));
        }
        Ok(true)
    })
}

/// Parses every row and lets `f` change it; rows `f` leaves alone keep their bytes.
fn rewrite_row_cells(
    table: &mut XEl,
    src: &[u8],
    f: &mut dyn FnMut(&mut XEl) -> Result<bool, SaveError>,
) -> Result<(), SaveError> {
    map_slots(table, ROWS, &mut |_, node| {
        let keep = node.clone();
        let mut el = materialize(src, node)?;
        Ok(vec![if f(&mut el)? { XNode::El(el) } else { keep }])
    })?;
    Ok(())
}

/// Inserts `n` blank cells before column `at` of a row at least `at + 1` wide.
fn insert_cells(row: &mut XEl, at: u32, n: u32) {
    let old = std::mem::take(&mut row.children);
    let mut col = 0u32;
    let mut done = false;
    for node in old {
        let XNode::El(e) = node else {
            row.children.push(node);
            continue;
        };
        if !is_cell(&e.name) || done {
            row.children.push(XNode::El(e));
            continue;
        }
        let k = count(e.attr(COLS_REPEATED));
        if col + k <= at {
            col += k;
            row.push(e);
            continue;
        }
        done = true;
        if at > col {
            row.push(with_repeat(e.clone(), COLS_REPEATED, at - col));
        }
        row.push(blank_cell(n));
        let mut rest = with_repeat(e, COLS_REPEATED, col + k - at);
        if at > col {
            rest.remove("table:number-columns-spanned");
            rest.remove("table:number-rows-spanned");
        }
        row.push(rest);
        col += k;
    }
}

/// Removes the cells of columns `at..at + n` from a row.
fn delete_cells(row: &mut XEl, at: u32, n: u32) {
    let end = at + n;
    let old = std::mem::take(&mut row.children);
    let mut col = 0u32;
    for node in old {
        let XNode::El(e) = node else {
            row.children.push(node);
            continue;
        };
        if !is_cell(&e.name) {
            row.children.push(XNode::El(e));
            continue;
        }
        let k = count(e.attr(COLS_REPEATED));
        let (s, t) = (col, col + k);
        col = t;
        if t <= at || s >= end {
            row.push(e);
            continue;
        }
        let keep_before = at.saturating_sub(s).min(k);
        let keep_after = t.saturating_sub(end).min(k);
        if keep_before > 0 {
            row.push(with_repeat(e.clone(), COLS_REPEATED, keep_before));
        }
        if keep_after > 0 {
            let mut rest = with_repeat(e, COLS_REPEATED, keep_after);
            if keep_before > 0 || s < at {
                rest.remove("table:number-columns-spanned");
                rest.remove("table:number-rows-spanned");
            }
            row.push(rest);
        }
    }
}

/// Drops cells past column `MAX_COLS` from a row `width` wide.
fn trim_cells(row: &mut XEl, width: u32) {
    if width > MAX_COLS {
        delete_cells(row, MAX_COLS, width - MAX_COLS);
    }
}

/// Every merge anchor of the table: (first row, first col, last row, last col).
pub(super) fn merges(table: &XEl, src: &[u8]) -> Result<Vec<(u32, u32, u32, u32)>, SaveError> {
    let mut out = Vec::new();
    let mut at = 0u32;
    let mut f = |start: u32, node: &XNode| -> Result<(), SaveError> {
        let raw = match node {
            XNode::Row(r) => Some(&src[r.span.clone()]),
            _ => None,
        };
        if raw.is_some_and(|b| !super::super::xtree::contains(b, b"-spanned")) {
            return Ok(());
        }
        let el = materialize(src, node.clone())?;
        for (c, _, cell) in cells(&el) {
            if cell.name != CELL {
                continue;
            }
            let cs = count(cell.attr("table:number-columns-spanned"));
            let rs = count(cell.attr("table:number-rows-spanned"));
            // As the converter reads it: once, at the first row of a repeated group.
            if cs > 1 || rs > 1 {
                out.push((
                    start,
                    c,
                    (start + rs - 1).min(MAX_ROWS - 1),
                    (c + cs - 1).min(MAX_COLS - 1),
                ));
            }
        }
        Ok(())
    };
    visit(&table.children, ROWS, &mut at, &mut f)?;
    Ok(out)
}

/// Calls `f` on every slot of `axis` with its first index, without changing anything.
pub(super) fn visit(
    children: &[XNode],
    axis: Axis,
    at: &mut u32,
    f: &mut dyn FnMut(u32, &XNode) -> Result<(), SaveError>,
) -> Result<(), SaveError> {
    for node in children {
        if let Some(n) = slot_repeat(node, axis) {
            f(*at, node)?;
            *at = at.saturating_add(n);
        } else if let XNode::El(e) = node {
            if axis.groups.contains(&e.name.as_str()) {
                visit(&e.children, axis, at, f)?;
            }
        }
    }
    Ok(())
}

/// The default cell style of each column run: (first, last, style name).
pub(super) fn column_defaults(table: &XEl) -> Vec<(u32, u32, Option<String>)> {
    let mut out = Vec::new();
    let mut at = 0u32;
    let _ = visit(&table.children, COLS, &mut at, &mut |start, node| {
        if let XNode::El(e) = node {
            let n = count(e.attr(COLS_REPEATED));
            out.push((
                start,
                start + n - 1,
                e.attr("table:default-cell-style-name"),
            ));
        }
        Ok(())
    });
    out
}

#[cfg(test)]
mod tests {
    use super::super::super::xtree::parse;
    use super::*;

    fn table(rows: &str) -> (Vec<u8>, XEl) {
        let xml = format!("<table:table>{rows}</table:table>");
        let doc = parse(xml.into_bytes(), true).unwrap();
        (doc.src.clone(), doc.root)
    }

    #[test]
    fn edit_rows_splits_a_repeated_row_only_where_it_lands() {
        let (src, mut t) = table(
            r#"<table:table-row table:number-rows-repeated="10"><table:table-cell/></table:table-row><table:table-row><table:table-cell/></table:table-row>"#,
        );
        let rows: BTreeSet<u32> = [3].into();
        edit_rows(&mut t, &src, &rows, &mut |_, row| {
            row.set("x", "1");
            Ok(())
        })
        .unwrap();
        assert_eq!(
            t.to_xml(&src),
            r#"<table:table><table:table-row table:number-rows-repeated="3"><table:table-cell/></table:table-row><table:table-row x="1"><table:table-cell/></table:table-row><table:table-row table:number-rows-repeated="6"><table:table-cell/></table:table-row><table:table-row><table:table-cell/></table:table-row></table:table>"#
        );
    }

    #[test]
    fn edit_rows_appends_past_the_end() {
        let (src, mut t) = table(r#"<table:table-row><table:table-cell/></table:table-row>"#);
        let rows: BTreeSet<u32> = [3].into();
        edit_rows(&mut t, &src, &rows, &mut |_, row| {
            row.set("x", "1");
            Ok(())
        })
        .unwrap();
        assert_eq!(
            t.to_xml(&src),
            r#"<table:table><table:table-row><table:table-cell/></table:table-row><table:table-row table:number-rows-repeated="2"><table:table-cell/></table:table-row><table:table-row x="1"><table:table-cell/></table:table-row></table:table>"#
        );
    }

    #[test]
    fn edit_cells_splits_runs_and_pads() {
        let mut row = parse_fragment(br#"<table:table-row><table:table-cell table:number-columns-repeated="4" a="1"/></table:table-row>"#).unwrap();
        let cols: BTreeSet<u32> = [1, 6].into();
        edit_cells(&mut row, &cols, &mut |c, cell| {
            cell.set("c", &c.to_string());
            Ok(())
        })
        .unwrap();
        assert_eq!(
            row.to_xml(&[]),
            r#"<table:table-row><table:table-cell a="1"/><table:table-cell a="1" c="1"/><table:table-cell table:number-columns-repeated="2" a="1"/><table:table-cell table:number-columns-repeated="2"/><table:table-cell c="6"/></table:table-row>"#
        );
    }

    #[test]
    fn insert_and_delete_rows_and_columns() {
        let (src, mut t) = table(
            r#"<table:table-column table:number-columns-repeated="3"/><table:table-row table:number-rows-repeated="4"><table:table-cell office:value="1"/><table:table-cell table:number-columns-repeated="2"/></table:table-row>"#,
        );
        insert_rows(&mut t, &src, 2, 3).unwrap();
        delete_rows(&mut t, &src, 0, 1).unwrap();
        insert_cols(&mut t, &src, 1, 2).unwrap();
        delete_cols(&mut t, &src, 0, 1).unwrap();
        assert_eq!(
            t.to_xml(&src),
            r#"<table:table><table:table-column table:number-columns-repeated="2"/><table:table-column table:number-columns-repeated="2"/><table:table-row><table:table-cell table:number-columns-repeated="2"/><table:table-cell table:number-columns-repeated="2"/></table:table-row><table:table-row table:number-rows-repeated="3"><table:table-cell/></table:table-row><table:table-row table:number-rows-repeated="2"><table:table-cell table:number-columns-repeated="2"/><table:table-cell table:number-columns-repeated="2"/></table:table-row></table:table>"#
        );
    }
}
