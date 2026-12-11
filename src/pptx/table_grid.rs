//! Structure edits of DrawingML tables that keep merged cells consistent: insert and delete
//! rows and columns. A merge is an origin cell with `rowSpan` / `gridSpan` and the cells it
//! covers, marked `vMerge="1"` / `hMerge="1"`. An insert inside a merge widens the merge (the
//! new cells are covered cells); an insert at its edge does not. A delete shrinks the merges it
//! cuts; when it removes a merge's origin, the first remaining cell of the merge becomes the
//! origin and keeps the text. Inserted rows copy a row's height and its cells' borders and
//! fills; inserted columns copy a column's width and its cells' properties. New cells are
//! empty.

use crate::verifier::xml::{El, Node};

use super::table::{blank_cell, grid_cols};
use super::EResult;

const SPAN_ATTRS: [&str; 4] = ["gridSpan", "rowSpan", "hMerge", "vMerge"];

fn span(tc: &El, k: &str) -> usize {
    tc.get(k)
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(1)
        .max(1)
}

fn set_span(tc: &mut El, k: &str, v: usize) {
    if v <= 1 {
        tc.remove(k);
    } else {
        tc.set(k, &v.to_string());
    }
}

fn covered(tc: &El) -> bool {
    tc.get("hMerge").is_some_and(|v| v == "1" || v == "true")
        || tc.get("vMerge").is_some_and(|v| v == "1" || v == "true")
}

/// Child indices of the `local` elements of `parent` (`a:tr` of a table, `a:tc` of a row).
fn kids(parent: &El, local: &str) -> Vec<usize> {
    parent
        .children
        .iter()
        .enumerate()
        .filter(|(_, n)| matches!(n, Node::El(e) if e.local() == local))
        .map(|(i, _)| i)
        .collect()
}

fn row_pos(tbl: &El) -> Vec<usize> {
    kids(tbl, "tr")
}

fn cell_pos(tr: &El) -> Vec<usize> {
    kids(tr, "tc")
}

fn el_at(parent: &El, i: usize) -> &El {
    match &parent.children[i] {
        Node::El(e) => e,
        _ => unreachable!("index of an element"),
    }
}

fn el_at_mut(parent: &mut El, i: usize) -> &mut El {
    match &mut parent.children[i] {
        Node::El(e) => e,
        _ => unreachable!("index of an element"),
    }
}

fn cell<'t>(tbl: &'t El, rows: &[usize], r: usize, c: usize) -> Option<&'t El> {
    let tr = el_at(tbl, rows[r]);
    cell_pos(tr).get(c).map(|&i| el_at(tr, i))
}

fn cell_mut<'t>(tbl: &'t mut El, rows: &[usize], r: usize, c: usize) -> Option<&'t mut El> {
    let tr = el_at_mut(tbl, rows[r]);
    let i = *cell_pos(tr).get(c)?;
    Some(el_at_mut(tr, i))
}

/// For every grid position, the (row, column) of the origin cell that covers it (a cell no
/// origin covers is its own origin).
fn origins(tbl: &El, rows: &[usize], nc: usize) -> Vec<Vec<(usize, usize)>> {
    let nr = rows.len();
    let mut map: Vec<Vec<(usize, usize)>> =
        (0..nr).map(|r| (0..nc).map(|c| (r, c)).collect()).collect();
    for r in 0..nr {
        for c in 0..nc {
            let Some(tc) = cell(tbl, rows, r, c) else {
                continue;
            };
            if covered(tc) {
                continue;
            }
            let (rs, gs) = (span(tc, "rowSpan"), span(tc, "gridSpan"));
            for row in map.iter_mut().skip(r).take(rs) {
                for slot in row.iter_mut().skip(c).take(gs) {
                    *slot = (r, c);
                }
            }
        }
    }
    map
}

/// A copy of a cell's element for a new grid position: a covered cell keeps its merge marks,
/// any other cell loses its spans. Either way the text is emptied.
fn new_cell(tc: &El, keep_merge: bool) -> El {
    let mut c = tc.clone();
    if !keep_merge {
        for k in SPAN_ATTRS {
            c.remove(k);
        }
    }
    blank_cell(&mut c);
    c
}

fn without_ext(mut e: El) -> El {
    // `a:extLst` holds PowerPoint's unique row and column ids; a copy must not repeat them.
    e.children
        .retain(|n| !matches!(n, Node::El(x) if x.local() == "extLst"));
    e
}

/// Inserts `count` empty rows so that the first is row `at` (0-based; the row count appends).
/// They copy row `copy_row` (default: the row above, or the first row for an insert at the
/// top).
pub fn insert_rows_at(
    tbl: &mut El,
    at: usize,
    count: usize,
    copy_row: Option<usize>,
) -> EResult<()> {
    let rows = row_pos(tbl);
    let (nr, nc) = (rows.len(), grid_cols(tbl));
    if nr == 0 {
        return Err("the table has no rows".into());
    }
    if at > nr {
        return Err(format!(
            "row {} does not exist (the table has {nr} rows)",
            at + 1
        ));
    }
    let t = copy_row.unwrap_or(at.saturating_sub(1));
    if t >= nr {
        return Err(format!(
            "copy_row {} does not exist (the table has {nr} rows)",
            t + 1
        ));
    }
    let map = origins(tbl, &rows, nc);
    let inside = |c: usize| at > 0 && at < nr && c < nc && map[at][c].0 < at;
    let template = without_ext(el_at(tbl, rows[t]).clone());
    let mut tr = template.clone();
    let tpos = cell_pos(&tr);
    for (c, &i) in tpos.iter().enumerate() {
        let fresh = if inside(c) {
            cell(tbl, &rows, at, c).map(|below| new_cell(below, true))
        } else {
            None
        };
        let fresh = fresh.unwrap_or_else(|| new_cell(el_at(&template, i), false));
        tr.children[i] = Node::El(fresh);
    }
    let mut grown = vec![];
    for (c, o) in map.get(at).into_iter().flatten().enumerate() {
        if inside(c) && !grown.contains(o) {
            grown.push(*o);
        }
    }
    for (r0, c0) in grown {
        if let Some(o) = cell_mut(tbl, &rows, r0, c0) {
            let rs = span(o, "rowSpan");
            set_span(o, "rowSpan", rs + count);
        }
    }
    let pos = rows.get(at).copied().unwrap_or(rows[nr - 1] + 1);
    for k in 0..count {
        tbl.children.insert(pos + k, Node::El(tr.clone()));
    }
    Ok(())
}

/// Deletes `count` rows from 0-based row `from`; refuses to delete every row.
pub fn delete_rows(tbl: &mut El, from: usize, count: usize) -> EResult<()> {
    let rows = row_pos(tbl);
    let (nr, nc) = (rows.len(), grid_cols(tbl));
    let end = from + count;
    if count == 0 || end > nr {
        return Err(format!(
            "rows {}–{end} do not exist (the table has {nr} rows)",
            from + 1
        ));
    }
    if count >= nr {
        return Err("a table needs at least one row; delete the table shape instead".into());
    }
    let map = origins(tbl, &rows, nc);
    for (r0, mrow) in map.iter().enumerate() {
        for (c0, &o) in mrow.iter().enumerate() {
            if o != (r0, c0) {
                continue;
            }
            let Some(o) = cell(tbl, &rows, r0, c0) else {
                continue;
            };
            let (rs, gs) = (span(o, "rowSpan").min(nr - r0), span(o, "gridSpan"));
            let r1 = r0 + rs;
            if r0 < from && r1 > from {
                let cut = r1.min(end) - from;
                if let Some(o) = cell_mut(tbl, &rows, r0, c0) {
                    set_span(o, "rowSpan", rs - cut);
                }
            } else if r0 >= from && r0 < end && r1 > end {
                // The origin goes; the merge's first row below the cut takes its place.
                let mut moved = o.clone();
                set_span(&mut moved, "rowSpan", r1 - end);
                moved.remove("vMerge");
                if let Some(slot) = cell_mut(tbl, &rows, end, c0) {
                    *slot = moved;
                }
                for c in c0 + 1..(c0 + gs).min(nc) {
                    if let Some(slot) = cell_mut(tbl, &rows, end, c) {
                        slot.remove("vMerge");
                    }
                }
            }
        }
    }
    for &i in rows[from..end].iter().rev() {
        tbl.children.remove(i);
    }
    Ok(())
}

/// Inserts `count` empty columns so that the first is column `at` (0-based; the column count
/// appends). They copy column `copy_col` (default: the column on the left, or the first
/// column for an insert at the left edge): its width and its cells' properties.
pub fn insert_cols_at(
    tbl: &mut El,
    at: usize,
    count: usize,
    copy_col: Option<usize>,
) -> EResult<()> {
    let rows = row_pos(tbl);
    let nc = grid_cols(tbl);
    if nc == 0 {
        return Err("the table has no columns".into());
    }
    if at > nc {
        return Err(format!(
            "column {} does not exist (the table has {nc} columns)",
            at + 1
        ));
    }
    let t = copy_col.unwrap_or(at.saturating_sub(1));
    if t >= nc {
        return Err(format!(
            "copy_col {} does not exist (the table has {nc} columns)",
            t + 1
        ));
    }
    let map = origins(tbl, &rows, nc);
    // New cells, row by row, before the origins change.
    let mut fresh: Vec<Option<El>> = vec![];
    let mut grown = vec![];
    for (r, row) in map.iter().enumerate() {
        let inside = at > 0 && at < nc && row[at].1 < at;
        if inside && !grown.contains(&row[at]) {
            grown.push(row[at]);
        }
        let src = if inside {
            cell(tbl, &rows, r, at).map(|c| new_cell(c, true))
        } else {
            cell(tbl, &rows, r, t).map(|c| new_cell(c, false))
        };
        fresh.push(src);
    }
    for (r0, c0) in grown {
        if let Some(o) = cell_mut(tbl, &rows, r0, c0) {
            let gs = span(o, "gridSpan");
            set_span(o, "gridSpan", gs + count);
        }
    }
    for (r, add) in fresh.into_iter().enumerate() {
        let Some(add) = add else { continue };
        let tr = el_at_mut(tbl, rows[r]);
        let cells = cell_pos(tr);
        let pos = cells
            .get(at)
            .copied()
            .unwrap_or_else(|| cells.last().map(|i| i + 1).unwrap_or(tr.children.len()));
        for k in 0..count {
            tr.children.insert(pos + k, Node::El(add.clone()));
        }
    }
    let grid = tbl.child_mut("tblGrid").ok_or("the table has no grid")?;
    let cols = kids(grid, "gridCol");
    let col = without_ext(el_at(grid, cols[t]).clone());
    let pos = cols.get(at).copied().unwrap_or(cols[nc - 1] + 1);
    for k in 0..count {
        grid.children.insert(pos + k, Node::El(col.clone()));
    }
    Ok(())
}

/// Deletes `count` columns from 0-based column `from`; refuses to delete every column.
pub fn delete_cols(tbl: &mut El, from: usize, count: usize) -> EResult<()> {
    let rows = row_pos(tbl);
    let nc = grid_cols(tbl);
    let end = from + count;
    if count == 0 || end > nc {
        return Err(format!(
            "columns {}–{end} do not exist (the table has {nc} columns)",
            from + 1
        ));
    }
    if count >= nc {
        return Err("a table needs at least one column; delete the table shape instead".into());
    }
    let nr = rows.len();
    let map = origins(tbl, &rows, nc);
    for (r0, mrow) in map.iter().enumerate() {
        for (c0, &o) in mrow.iter().enumerate() {
            if o != (r0, c0) {
                continue;
            }
            let Some(o) = cell(tbl, &rows, r0, c0) else {
                continue;
            };
            let (rs, gs) = (span(o, "rowSpan"), span(o, "gridSpan").min(nc - c0));
            let c1 = c0 + gs;
            if c0 < from && c1 > from {
                let cut = c1.min(end) - from;
                if let Some(o) = cell_mut(tbl, &rows, r0, c0) {
                    set_span(o, "gridSpan", gs - cut);
                }
            } else if c0 >= from && c0 < end && c1 > end {
                let mut moved = o.clone();
                set_span(&mut moved, "gridSpan", c1 - end);
                moved.remove("hMerge");
                if let Some(slot) = cell_mut(tbl, &rows, r0, end) {
                    *slot = moved;
                }
                for r in r0 + 1..(r0 + rs).min(nr) {
                    if let Some(slot) = cell_mut(tbl, &rows, r, end) {
                        slot.remove("hMerge");
                    }
                }
            }
        }
    }
    for &ri in &rows {
        let tr = el_at_mut(tbl, ri);
        let cells = cell_pos(tr);
        let gone: Vec<usize> = cells.iter().skip(from).take(count).copied().collect();
        for i in gone.into_iter().rev() {
            tr.children.remove(i);
        }
    }
    let grid = tbl.child_mut("tblGrid").ok_or("the table has no grid")?;
    let cols = kids(grid, "gridCol");
    for &i in cols[from..end].iter().rev() {
        grid.children.remove(i);
    }
    Ok(())
}

/// Sets the frame width to the sum of the column widths. With `max`, columns that add up to
/// more are scaled down to it first (a table that grew past the slide's edge).
pub fn fit_width(frame: &mut El, max: Option<i64>) {
    let Some(t) = super::table::tbl_mut(frame) else {
        return;
    };
    let Some(grid) = t.child_mut("tblGrid") else {
        return;
    };
    let w = |e: &El| e.get("w").and_then(|v| v.parse::<i64>().ok()).unwrap_or(0);
    let mut total: i64 = grid.els().filter(|e| e.local() == "gridCol").map(w).sum();
    if total <= 0 {
        return;
    }
    if let Some(m) = max.filter(|m| *m > 0 && total > *m) {
        let mut left = m;
        let n = grid.els().filter(|e| e.local() == "gridCol").count();
        for (k, c) in grid
            .els_mut()
            .filter(|e| e.local() == "gridCol")
            .enumerate()
        {
            let nw = if k + 1 == n { left } else { w(c) * m / total };
            left -= nw;
            c.set("w", &nw.max(1).to_string());
        }
        total = m;
    }
    if let Some(ext) = frame.child_mut("xfrm").and_then(|x| x.child_mut("ext")) {
        ext.set("cx", &total.to_string());
    }
}

#[cfg(test)]
#[path = "table_grid_tests.rs"]
mod tests;
