//! Excel's Insert Cells and Delete Cells with a shift ([`super::ops::Op::InsertCells`],
//! [`super::ops::Op::DeleteCells`]): the cells of a band of rows (shift right or left) or
//! columns (shift down or up) move, the rest of the sheet stays. It is the row/column insert or
//! delete limited to the band ([`RefEdit::ShiftCells`]), through the same rewrite
//! (`Workbook::structural`): cell values, styles and formulas move; references on every sheet
//! whose span across the shift lies inside the band follow the row/column rule (a range the
//! shift only partly moves stays, as in Excel); merges, conditional-format and validation
//! ranges, notes and hyperlinks inside the band move with their cells.
//!
//! A range of the whole sheet's width (shift down/up) or height (shift right/left) is the
//! entire-row or entire-column edit and runs as one.
//!
//! Inserted cells take the format of the cell above (shift down) or to the left (shift right),
//! Excel's default "Format Same As Above / Left".
//!
//! Pictures, shapes and charts move with their cells (`move_anchors`).
//!
//! A table moves whole, or grows or shrinks by the rows inserted or deleted in it, when the
//! band holds its whole width (shift down/up); its `ref`, autoFilter and sort ranges follow,
//! and structured references keep naming it. When the band holds its whole height (shift
//! right/left), it moves whole, or, as in Excel, the cells inserted or deleted inside its
//! columns add table columns (named `Column1`, … in the header) or remove them (structured
//! references to a removed column become `#REF!`, refused unless `allow_ref_errors`); see
//! the `table_cols` module.
//!
//! What the shift cannot keep exact is refused with its reason, nothing written, as Excel
//! refuses it: a table the band only partly holds (Excel: "This operation is not allowed.
//! The operation is attempting to shift cells in a table on your worksheet."), a delete of
//! every column of a table, a pivot table in the moving cells, part of
//! an array formula or of a dynamic array's spill, part of a merged area, a conditional
//! format, validation or autofilter range that the band cuts, a picture, shape or chart only
//! partly in the moving cells, and (insert) non-empty cells pushed off the sheet. Rows keep
//! their heights and page breaks, columns their widths; frozen panes and the selection stay
//! where they are.

use serde::Deserialize;

use crate::verifier::refs::{self, Axis, RefEdit};
use crate::verifier::xml::{El, Node};

use super::scope::{EditScope, Obj};
use super::structure::mover;
use super::{cell_name, parse_range, EResult, Workbook};

const MAX_ROW: u32 = 1_048_575;
const MAX_COL: u32 = 16_383;

/// The direction cells shift (JSON `"right"`, `"down"`, `"left"`, `"up"`): `insert_cells`
/// shifts right or down, `delete_cells` left or up.
#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum CellShift {
    /// Insert: the cells at and after the range in its rows move right.
    Right,
    /// Insert: the cells at and below the range in its columns move down.
    Down,
    /// Delete: the cells after the range in its rows move left.
    Left,
    /// Delete: the cells below the range in its columns move up.
    Up,
}

fn last_of(axis: Axis) -> u32 {
    if axis == Axis::Row {
        MAX_ROW
    } else {
        MAX_COL
    }
}

fn other(axis: Axis) -> Axis {
    if axis == Axis::Row {
        Axis::Col
    } else {
        Axis::Row
    }
}

/// The shift of `range` (A1, `$` ignored) on `sheet`: inserting (`delete: false`, right or
/// down) or deleting (`delete: true`, left or up) its cells.
pub fn shift_edit(sheet: &str, range: &str, shift: CellShift, delete: bool) -> EResult<RefEdit> {
    let (a, b) = parse_range(&range.trim().to_ascii_uppercase())?;
    let (axis, at, n, band) = match (shift, delete) {
        (CellShift::Right, false) | (CellShift::Left, true) => {
            (Axis::Col, a.col, b.col - a.col + 1, [a.row, b.row])
        }
        (CellShift::Down, false) | (CellShift::Up, true) => {
            (Axis::Row, a.row, b.row - a.row + 1, [a.col, b.col])
        }
        (s, false) => {
            return Err(format!(
                "insert_cells shifts cells right or down, not {s:?}"
            ))
        }
        (s, true) => return Err(format!("delete_cells shifts cells left or up, not {s:?}")),
    };
    Ok(RefEdit::ShiftCells {
        sheet: sheet.to_string(),
        axis,
        at,
        n,
        band,
        delete,
    })
}

/// The spans of an area on the shift's axis and across it (a missing one is the whole sheet).
fn spans(area: &str, axis: Axis) -> ((u32, u32), (u32, u32)) {
    let o = other(axis);
    (
        refs::area_span(area, axis).unwrap_or((0, last_of(axis))),
        refs::area_span(area, o).unwrap_or((0, last_of(o))),
    )
}

/// How an area relates to the cells a shift moves.
struct Region {
    axis: Axis,
    at: u32,
    n: u32,
    band: [u32; 2],
    delete: bool,
}

impl Region {
    fn of(edit: &RefEdit) -> Option<Region> {
        match edit {
            RefEdit::ShiftCells {
                axis,
                at,
                n,
                band,
                delete,
                ..
            } => Some(Region {
                axis: *axis,
                at: *at,
                n: *n,
                band: *band,
                delete: *delete,
            }),
            _ => None,
        }
    }

    /// The area overlaps the cells that move or go (the band, from `at` to the sheet's end).
    fn hits(&self, area: &str) -> bool {
        let ((_, hi), (olo, ohi)) = spans(area, self.axis);
        hi >= self.at && ohi >= self.band[0] && olo <= self.band[1]
    }

    /// The area lies across the shift inside the band.
    fn in_band(&self, area: &str) -> bool {
        let (_, (olo, ohi)) = spans(area, self.axis);
        self.band[0] <= olo && ohi <= self.band[1]
    }

    /// The area moves (or goes) whole: inside the band and not cut by the insert point or the
    /// deleted cells' edges.
    fn whole(&self, area: &str) -> bool {
        let ((lo, hi), _) = spans(area, self.axis);
        self.in_band(area)
            && if self.delete {
                (lo >= self.at && hi < self.at + self.n) || lo >= self.at + self.n
            } else {
                lo >= self.at
            }
    }

    /// Why a table the shift touches cannot follow, or `None` when it can. As in Excel, the
    /// band must hold the table's whole width (shift down/up) or height (shift right/left);
    /// then shifting down grows the table by the cells inserted in it, or moves it whole, and
    /// shifting up shrinks it, but its header row is never deleted. Shifting right or left
    /// moves the table, or adds or removes table columns, but never all of them.
    fn table_refusal(&self, area: &str) -> Option<&'static str> {
        if !self.in_band(area) {
            return Some("cut");
        }
        let ((lo, hi), _) = spans(area, self.axis);
        match (self.axis, self.delete) {
            (Axis::Row, false) | (Axis::Col, false) => None,
            (Axis::Row, true) => {
                (lo >= self.at && lo < self.at + self.n).then_some("delete the header row of")
            }
            (Axis::Col, true) => {
                (self.at <= lo && hi < self.at + self.n).then_some("delete every column of")
            }
        }
    }

    fn what(&self) -> &'static str {
        match (self.axis, self.delete) {
            (Axis::Col, false) => "inserting cells (shift right)",
            (Axis::Row, false) => "inserting cells (shift down)",
            (Axis::Col, true) => "deleting cells (shift left)",
            (Axis::Row, true) => "deleting cells (shift up)",
        }
    }
}

impl Workbook {
    /// Excel's Insert Cells (`delete: false`, shift right or down) or Delete Cells (`delete:
    /// true`, shift left or up) on `range` of `sheet` (see the module docs). Returns the edit
    /// done: the [`RefEdit::ShiftCells`], or the entire-row/column edit for a full-width band.
    pub fn shift_cells(
        &mut self,
        sheet: &str,
        range: &str,
        shift: CellShift,
        delete: bool,
        allow_ref_errors: bool,
    ) -> EResult<RefEdit> {
        let name = self.sheet(sheet)?.name;
        let edit = shift_edit(&name, range, shift, delete)?;
        if let (
            RefEdit::ShiftCells {
                axis, at, n, band, ..
            },
            Some(line),
        ) = (&edit, edit.line())
        {
            if band[0] == 0 && band[1] == last_of(other(*axis)) {
                if delete {
                    self.delete(&name, *axis, *at, *n, allow_ref_errors)?;
                } else {
                    self.insert(&name, *axis, *at, *n)?;
                }
                return Ok(line);
            }
        }
        self.structural(&edit, allow_ref_errors || !delete)?;
        Ok(edit)
    }

    /// The `insert_cells` / `delete_cells` op: the shift, declared in the scope.
    pub(super) fn shift_cells_op(
        &mut self,
        sheet: &str,
        range: &str,
        shift: CellShift,
        delete: bool,
        allow_ref_errors: bool,
        scope: &mut EditScope,
    ) -> EResult<String> {
        let edit = self.shift_cells(sheet, range, shift, delete, allow_ref_errors)?;
        let name = edit.edited_sheet().unwrap_or(sheet).to_string();
        let mut formatted = vec![];
        match &edit {
            RefEdit::Insert { axis, at, n, .. } => {
                // The entire-row/column insert: formatted like its neighbour, as `insert_rows`.
                formatted = self.inherit_insert_format(&name, *axis, *at, *n)?;
                if *axis == Axis::Col {
                    scope.object(&name, Obj::ColWidths);
                }
            }
            // Excel's "Format Same As Above / Left": the new cells take the format of the
            // cell above (shift down) or to the left (shift right).
            RefEdit::ShiftCells {
                axis,
                at,
                n,
                band,
                delete: false,
                ..
            } => formatted = self.inherit_format_in(&name, *axis, *at, *n, Some(*band))?,
            _ => {}
        }
        scope.edit(edit);
        // Table columns added or removed (an entire-column edit, or a shift right or left
        // inside a table's columns), and the formulas that lost a structured reference.
        self.declare_table_effects(scope);
        for (r, c) in formatted {
            scope.cell(&name, r, c);
        }
        let verb = if delete { "deleted" } else { "inserted" };
        let dir = match shift {
            CellShift::Right => "right",
            CellShift::Down => "down",
            CellShift::Left => "left",
            CellShift::Up => "up",
        };
        Ok(format!(
            "{name}: {verb} cells {range}, shifting the others {dir}"
        ))
    }

    /// The refusals of a shift of cells (see the module docs), before anything changes.
    pub(super) fn preflight_shift(&mut self, part: &str, edit: &RefEdit) -> EResult<()> {
        let Some(reg) = Region::of(edit) else {
            return Ok(());
        };
        let what = reg.what();
        let mut drawings = vec![];
        for rel in self.rels_of(part)? {
            match rel.kind.as_str() {
                "table" => {
                    let d = self.doc(&rel.target)?;
                    let r = d.root.get("ref").unwrap_or("").to_string();
                    if reg.hits(&r) {
                        if let Some(why) = reg.table_refusal(&r) {
                            let t = d
                                .root
                                .get("displayName")
                                .or(d.root.get("name"))
                                .unwrap_or("");
                            let hint = if why == "cut" {
                                format!("this operation is not allowed: it would shift only part of the table's cells; select the table's whole {} or insert or delete entire rows or columns instead", if reg.axis == Axis::Row { "width" } else { "height" })
                            } else if reg.axis == Axis::Col {
                                "delete the table, or delete its entire columns, instead"
                                    .to_string()
                            } else {
                                "insert or delete entire rows instead".to_string()
                            };
                            return Err(format!("{what} would {why} table '{t}' ({r}); {hint}"));
                        }
                    }
                }
                "drawing" => drawings.push(rel.target.clone()),
                "pivotTable" => {
                    let d = self.doc(&rel.target)?;
                    if let Some(loc) = d.root.child("location").and_then(|l| l.get("ref")) {
                        if reg.hits(loc) {
                            return Err(format!(
                                "{what} would move cells of the pivot table at {loc}"
                            ));
                        }
                    }
                }
                _ => {}
            }
        }
        let d = self.doc(part)?;
        let mut refusal: Option<String> = None;
        d.root.walk(&mut |e| {
            if refusal.is_some() {
                return;
            }
            match e.local() {
                "f" if matches!(e.get("t"), Some("array" | "dataTable")) => {
                    if let Some(r) = e.get("ref") {
                        if reg.hits(r) && !reg.whole(r) {
                            refusal = Some(format!(
                                "{what} would cut the array formula or dynamic array spill at {r}"
                            ));
                        }
                    }
                }
                "mergeCell" => {
                    if let Some(r) = e.get("ref") {
                        if reg.hits(r) && !reg.whole(r) {
                            refusal = Some(format!("{what} would cut the merged cells {r}"));
                        }
                    }
                }
                "conditionalFormatting" | "dataValidation" | "autoFilter" | "sqref" => {
                    let list = e
                        .get("sqref")
                        .or(e.get("ref"))
                        .map(String::from)
                        .or_else(|| (e.local() == "sqref").then(|| e.text()));
                    let kind = match e.local() {
                        "autoFilter" => "the autofilter",
                        "dataValidation" => "a data validation",
                        "conditionalFormatting" => "a conditional format",
                        _ => "a conditional format or validation",
                    };
                    for a in list.iter().flat_map(|l| l.split_whitespace()) {
                        if reg.hits(a) && !reg.in_band(a) {
                            refusal = Some(format!(
                                "{what} would cut {kind} range {a}: only part of it would move"
                            ));
                            break;
                        }
                    }
                }
                _ => {}
            }
        });
        if let Some(m) = refusal {
            return Err(m);
        }
        for target in drawings {
            // A dry run on a copy: the refusal comes before anything changes.
            let mut copy = self.doc(&target)?.root.clone();
            move_anchors(&mut copy, edit)?;
        }
        let d = self.doc(part)?;
        if !reg.delete {
            // Excel refuses an insert that would push non-empty cells off the sheet.
            let limit = (last_of(reg.axis) + 1).saturating_sub(reg.n);
            if let Some(sd) = d.root.child("sheetData") {
                for c in sd.els().flat_map(|row| row.els()) {
                    let Some(p) = c.get("r").and_then(refs::parse_cell) else {
                        continue;
                    };
                    let v = if reg.axis == Axis::Row { p.row } else { p.col };
                    let content = c.els().any(|x| matches!(x.local(), "v" | "f" | "is"));
                    if v >= limit && content && edit.in_band(p.row, p.col) {
                        return Err(format!(
                            "{what} would push non-empty cells off the end of the sheet ({})",
                            cell_name(p.row, p.col)
                        ));
                    }
                }
            }
        }
        Ok(())
    }
}

/// The cells of `root`'s `sheetData` after a shift of cells: those of the band move to their
/// new places (into new rows where needed, kept in column order), deleted ones go. Rows keep
/// their numbers and attributes; a row left with nothing but its number goes.
pub(super) fn move_band_cells(root: &mut El, edit: &RefEdit) {
    use std::collections::{BTreeMap, HashMap, HashSet};
    let mv = mover(edit);
    let Some(sd) = root.child_mut("sheetData") else {
        return;
    };
    let mut row_name = "row".to_string();
    let mut moved: Vec<(u32, u32, El)> = vec![];
    for row in sd.els_mut() {
        row_name = row.name.clone();
        let mut touched = false;
        let mut keep = Vec::with_capacity(row.children.len());
        for node in std::mem::take(&mut row.children) {
            let pos = match &node {
                Node::El(c) => c.get("r").and_then(refs::parse_cell),
                _ => None,
            };
            let Some(p) = pos else {
                keep.push(node);
                continue;
            };
            match mv(p.row, p.col) {
                Some(to) if to == (p.row, p.col) => keep.push(node),
                Some((r2, c2)) => {
                    touched = true;
                    if let Node::El(mut c) = node {
                        c.set("r", &cell_name(r2, c2));
                        moved.push((r2, c2, c));
                    }
                }
                None => touched = true,
            }
        }
        row.children = keep;
        if touched {
            row.remove("spans");
        }
    }
    let row_of = |e: &El| e.get("r").and_then(|v| v.parse::<u32>().ok());
    // New rows for cells landing where the sheet had none, merged in by number.
    let mut fresh: BTreeMap<u32, El> = BTreeMap::new();
    let mut index: HashMap<u32, usize> = HashMap::new();
    for (i, n) in sd.children.iter().enumerate() {
        if let Node::El(r) = n {
            if let Some(v) = row_of(r) {
                index.insert(v, i);
            }
        }
    }
    let mut touched_rows: HashSet<u32> = HashSet::new();
    for (r, _, cell) in moved {
        let num = r + 1;
        touched_rows.insert(num);
        match index.get(&num) {
            Some(&i) => {
                if let Node::El(row) = &mut sd.children[i] {
                    row.children.push(Node::El(cell));
                    row.remove("spans");
                }
            }
            None => fresh
                .entry(num)
                .or_insert_with(|| El::new(&row_name).with_attr("r", &num.to_string()))
                .children
                .push(Node::El(cell)),
        }
    }
    let col_of = |n: &Node| match n {
        Node::El(c) => c
            .get("r")
            .and_then(refs::parse_cell)
            .map_or(u32::MAX, |p| p.col),
        _ => u32::MAX,
    };
    let old = std::mem::take(&mut sd.children);
    let mut fresh = fresh.into_iter().peekable();
    for node in old {
        if let Node::El(row) = &node {
            if let Some(v) = row_of(row) {
                while let Some((_, mut r)) = fresh.next_if(|(k, _)| *k < v) {
                    r.children.sort_by_key(col_of);
                    sd.children.push(Node::El(r));
                }
            }
        }
        sd.children.push(node);
    }
    for (_, mut r) in fresh {
        r.children.sort_by_key(col_of);
        sd.children.push(Node::El(r));
    }
    sd.children.retain_mut(|n| {
        let Node::El(row) = n else { return true };
        if row_of(row).is_some_and(|v| touched_rows.contains(&v)) {
            row.children.sort_by_key(col_of);
        }
        let bare = row.attrs.iter().all(|(k, _)| k == "r" || k == "spans");
        !(bare && row.els().next().is_none())
    });
}

/// The VML shapes of a sheet's notes after a shift of cells: a note's shape follows its cell
/// (its `x:Row` / `x:Column` and the anchor's rows or columns by the same amount); the shape of
/// a deleted cell's note goes.
pub(super) fn move_note_shapes(root: &mut El, edit: &RefEdit) {
    let mv = mover(edit);
    let num = |e: &El, name: &str| -> Option<u32> {
        let mut out = None;
        e.walk(&mut |x| {
            if out.is_none() && x.local() == name {
                out = x.text().trim().parse().ok();
            }
        });
        out
    };
    root.children.retain_mut(|n| {
        let Node::El(shape) = n else { return true };
        let (Some(r), Some(c)) = (num(shape, "Row"), num(shape, "Column")) else {
            return true;
        };
        let Some((r2, c2)) = mv(r, c) else {
            return false;
        };
        if (r2, c2) == (r, c) {
            return true;
        }
        let (dr, dc) = (r2 as i64 - r as i64, c2 as i64 - c as i64);
        shape.walk_mut(&mut |e| match e.local() {
            "Row" => e.set_text(&r2.to_string()),
            "Column" => e.set_text(&c2.to_string()),
            "Anchor" => {
                let mut nums: Vec<i64> = e
                    .text()
                    .split(',')
                    .filter_map(|x| x.trim().parse().ok())
                    .collect();
                if nums.len() == 8 {
                    for i in [0usize, 4] {
                        nums[i] = (nums[i] + dc).max(0);
                    }
                    for i in [2usize, 6] {
                        nums[i] = (nums[i] + dr).max(0);
                    }
                    e.set_text(
                        &nums
                            .iter()
                            .map(|x| x.to_string())
                            .collect::<Vec<_>>()
                            .join(", "),
                    );
                }
            }
            _ => {}
        });
        true
    });
}

/// The drawing anchors (pictures, shapes, charts) of a sheet after a shift of cells, Excel's
/// "Move and size with cells": an object inside the band follows its cells as under an entire
/// row/column insert or delete (a `twoCellAnchor` whose cells the shift cuts grows or shrinks;
/// `editAs="oneCell"` moves without resizing; `editAs="absolute"` and `absoluteAnchor` stay);
/// an object reaching out of the band moves whole when its top-left cell shifts and the move
/// keeps its size. Anything else (part of an object would have to move) is refused with the
/// reason, nothing changed. Returns whether an anchor changed.
pub(super) fn move_anchors(root: &mut El, edit: &RefEdit) -> EResult<bool> {
    let (Some(reg), Some(line)) = (Region::of(edit), edit.line()) else {
        return Ok(false);
    };
    let (along, across) = if reg.axis == Axis::Row {
        ("row", "col")
    } else {
        ("col", "row")
    };
    let num = |a: &El, side: &str, key: &str| -> Option<u32> {
        a.child(side)
            .and_then(|p| p.child(key))
            .and_then(|x| x.text().trim().parse().ok())
    };
    let moved = |v: u32| match &line {
        RefEdit::Delete { at, .. } => super::structure::move_index(&line, v).unwrap_or(*at),
        _ => super::structure::move_index(&line, v).unwrap_or(v),
    };
    let mut changed = false;
    for anchor in root.els_mut() {
        let two = match anchor.local() {
            "twoCellAnchor" => true,
            "oneCellAnchor" => false,
            _ => continue,
        };
        let edit_as = anchor.get("editAs").unwrap_or("twoCell").to_string();
        if two && edit_as == "absolute" {
            continue;
        }
        let (Some(flo), Some(fx)) = (num(anchor, "from", along), num(anchor, "from", across))
        else {
            continue;
        };
        let (tlo, mut tx) = if two {
            match (num(anchor, "to", along), num(anchor, "to", across)) {
                (Some(a), Some(b)) => (a, b),
                _ => continue,
            }
        } else {
            (flo, fx)
        };
        // An object ending at the very start of the next cell ends in the cell before it.
        let off = if across == "col" { "colOff" } else { "rowOff" };
        if two && tx > fx && tx == reg.band[1] + 1 {
            let zero = anchor
                .child("to")
                .and_then(|p| p.child(off))
                .is_some_and(|o| o.text().trim() == "0");
            if zero {
                tx -= 1;
            }
        }
        if tx < reg.band[0] || fx > reg.band[1] {
            continue;
        }
        let nf = moved(flo);
        let nt = if !two {
            nf
        } else if edit_as == "oneCell" {
            (i64::from(tlo) + i64::from(nf) - i64::from(flo)).max(0) as u32
        } else {
            match &line {
                RefEdit::Insert { at, n, .. } if nf != flo || tlo >= *at => tlo + n,
                RefEdit::Insert { .. } => tlo,
                _ => moved(tlo),
            }
        };
        if (nf, nt) == (flo, tlo) {
            continue;
        }
        let inside = reg.band[0] <= fx && tx <= reg.band[1];
        let top_left = reg.band[0] <= fx && nf != flo;
        let same_size = i64::from(nt) - i64::from(tlo) == i64::from(nf) - i64::from(flo);
        if !inside && !(top_left && same_size) {
            let name = |side: &str| {
                let r = num(anchor, side, "row").unwrap_or(0);
                let c = num(anchor, side, "col").unwrap_or(0);
                cell_name(r, c)
            };
            let at = if two {
                format!("{}:{}", name("from"), name("to"))
            } else {
                name("from")
            };
            return Err(format!(
                "{} would move only part of the picture, shape or chart at {at}: it reaches outside the shifted cells; move the object first, or insert or delete entire rows or columns",
                reg.what()
            ));
        }
        for (side, v) in [("from", nf), ("to", nt)] {
            if side == "to" && !two {
                continue;
            }
            if let Some(x) = anchor.child_mut(side).and_then(|p| p.child_mut(along)) {
                x.set_text(&v.to_string());
            }
        }
        changed = true;
    }
    Ok(changed)
}

#[cfg(test)]
#[path = "shift_cells_more_tests.rs"]
mod more_tests;
#[cfg(test)]
#[path = "shift_cells_table_tests.rs"]
mod table_tests;
#[cfg(test)]
#[path = "shift_cells_tests.rs"]
mod tests;
