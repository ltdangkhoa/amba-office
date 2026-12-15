//! The owner's table edits in the Word page view (W3d of M122): rows and columns inserted and
//! deleted, cells merged and split, cell shading and borders, and a page break at the caret.
//!
//! A table is addressed by its index among the body's tables ([`super::table::tables`]: top
//! level and inside block-level content controls, in document order; nested tables are not
//! counted) and cells by (row, column) in **grid columns**, 0-based, as `w:tblGrid` counts
//! them: a cell with `w:gridSpan` 3 covers three grid columns. A vertically merged cell
//! (`w:vMerge restart` plus `continue` cells below it) covers one grid column range over
//! several rows.
//!
//! The edits, as [`TableEdit`] variants through [`edit_table`]:
//!
//! - `InsertRows`: `count` rows above or below row `at`, each a copy of row `at` (row, cell and
//!   paragraph properties, paragraph-mark run properties, `gridSpan`) with empty text. A cell
//!   merged across the insertion point stays merged through the new rows (`vMerge` continue);
//!   a row added above a merge's first row or below its last row is plain.
//! - `DeleteRows`: rows `at..at+count`. A vertical merge starting in a deleted row passes its
//!   text and its start to the first row left of it. The last row cannot be deleted.
//! - `InsertColumns`: `count` columns left or right of column `at`; the width of column `at` is
//!   split evenly between it and the new ones, so the grid width stays. A cell merged across
//!   the insertion point is widened (`gridSpan`) instead of getting new cells.
//! - `DeleteColumns`: columns `at..at+count`; cells inside go, merged cells reaching into the
//!   range shrink. The last column cannot be deleted.
//! - `MergeCells`: the rectangle becomes one cell (`gridSpan` across, `vMerge` down). The text
//!   paragraphs of the other cells (empty ones skipped) follow the top-left cell's.
//! - `SplitCell`: a merged cell becomes single cells again; its text stays in the top-left one.
//! - `SetCellShading` (`color` as `RRGGBB`, `None` removes it) and `SetCellBorders` (`all`,
//!   `outer`, `none`, `bottom`) on every cell the rectangle touches.
//!
//! - `SetColumnWidth`, `SetRowHeight`, `SetHeaderRows` and `DeleteTable` (`table_size.rs`): column
//!   widths, row heights, repeated header rows and removing a table.
//!
//! Refused with nothing changed ([`ParaError::Refused`]): a table with a nested table
//! ([`ParaRefusal::NestedTable`]), with tracked rows or cells ([`ParaRefusal::TrackedRow`]), a
//! rectangle that cuts through a merged cell ([`ParaRefusal::CutsMerge`], merge only), and a
//! grid the editor does not handle ([`ParaRefusal::TableShape`]: no `w:tblGrid`, `gridBefore`,
//! `gridAfter`, `hMerge`, rows that do not add up to the grid). Bad numbers (a row or column
//! that does not exist, a count of 0) are [`ParaError::Failed`].
//!
//! [`insert_page_break_at`] splits a body paragraph at the caret and puts a page-break paragraph
//! between the two halves (the agent op `insert_page_break`'s paragraph).

use crate::verifier::xml::{El, Node};
use serde::{Deserialize, Serialize};

use super::build::clean_ppr;
use super::format::page_break_paragraph;
use super::para_edit::{boundaries, inspect, paragraph_path, ParaError, ParaRefusal};
use super::para_split::{done, split_in};
use super::table::tables;
use super::text::{at_path_mut, para_text};
use super::Document;
use crate::edit_docx::DocEdited;

#[path = "table_size.rs"]
mod size;
pub use size::HeightRule;

/// Most rows or columns one edit adds.
pub const MAX_COUNT: usize = 100;

/// A rectangle of grid cells: `rows` x `cols` from (`row`, `col`), 0-based.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CellRect {
    pub row: usize,
    pub col: usize,
    pub rows: usize,
    pub cols: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RowSide {
    Above,
    Below,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ColSide {
    Left,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BorderPreset {
    All,
    Outer,
    None,
    Bottom,
}

/// One table edit; `table` is the body-order table index (0-based).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
#[non_exhaustive]
pub enum TableEdit {
    InsertRows {
        table: usize,
        at: usize,
        count: usize,
        side: RowSide,
    },
    DeleteRows {
        table: usize,
        at: usize,
        count: usize,
    },
    InsertColumns {
        table: usize,
        at: usize,
        count: usize,
        side: ColSide,
    },
    DeleteColumns {
        table: usize,
        at: usize,
        count: usize,
    },
    MergeCells {
        table: usize,
        rect: CellRect,
    },
    SplitCell {
        table: usize,
        row: usize,
        col: usize,
    },
    SetCellShading {
        table: usize,
        rect: CellRect,
        /// `RRGGBB` (a leading `#` is accepted); `None` removes the shading.
        color: Option<String>,
    },
    SetCellBorders {
        table: usize,
        rect: CellRect,
        preset: BorderPreset,
    },
    /// Grid column `col` becomes `width` twips wide.
    SetColumnWidth {
        table: usize,
        col: usize,
        width: u32,
    },
    /// Rows `at..at+count` get a height (`twips` is ignored for `auto`).
    SetRowHeight {
        table: usize,
        at: usize,
        count: usize,
        rule: HeightRule,
        twips: u32,
    },
    /// The first `count` rows repeat on every page (0: none).
    SetHeaderRows {
        table: usize,
        count: usize,
    },
    /// The whole table goes.
    DeleteTable {
        table: usize,
    },
}

impl TableEdit {
    /// The table the edit is for.
    pub fn table(&self) -> usize {
        match self {
            Self::InsertRows { table, .. }
            | Self::DeleteRows { table, .. }
            | Self::InsertColumns { table, .. }
            | Self::DeleteColumns { table, .. }
            | Self::MergeCells { table, .. }
            | Self::SplitCell { table, .. }
            | Self::SetCellShading { table, .. }
            | Self::SetCellBorders { table, .. }
            | Self::SetColumnWidth { table, .. }
            | Self::SetRowHeight { table, .. }
            | Self::SetHeaderRows { table, .. }
            | Self::DeleteTable { table } => *table,
        }
    }
}

/// A done table edit: the package for the gate and the table's size after it.
pub struct TableDone {
    pub edited: DocEdited,
    pub rows: usize,
    pub cols: usize,
}

/// A done page break: the package for the gate and the layout index of the paragraph after
/// the break (where the caret goes).
pub struct PageBroken {
    pub edited: DocEdited,
    pub caret_paragraph: u32,
}

fn fail<T>(m: impl Into<String>) -> Result<T, ParaError> {
    Err(ParaError::Failed(m.into()))
}

// ---------------------------------------------------------------- the table as a grid

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Vm {
    No,
    Restart,
    Continue,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Pos {
    pub(super) col: usize,
    pub(super) span: usize,
    pub(super) vm: Vm,
}

/// A cell as the reader sees it: one grid rectangle (merged cells once).
#[derive(Debug, Clone)]
struct Block {
    row0: usize,
    col: usize,
    span: usize,
    /// Index of the cell within its row, for rows `row0..row0 + cells.len()`.
    cells: Vec<usize>,
}

impl Block {
    fn rows(&self) -> usize {
        self.cells.len()
    }
}

pub(super) struct Row {
    /// The row without its cells (properties and anything else that is not a `w:tc`).
    tr: El,
    pub(super) cells: Vec<El>,
}

pub(super) struct Model {
    /// The table's children that are not rows (`w:tblPr`, `w:tblGrid`, …).
    head: Vec<Node>,
    pub(super) grid: Vec<i64>,
    orig_grid: Vec<i64>,
    pub(super) rows: Vec<Row>,
}

pub(super) const TCPR_ORDER: [&str; 18] = [
    "cnfStyle",
    "tcW",
    "gridSpan",
    "hMerge",
    "vMerge",
    "tcBorders",
    "shd",
    "noWrap",
    "tcMar",
    "textDirection",
    "tcFitText",
    "vAlign",
    "hideMark",
    "headers",
    "cellIns",
    "cellDel",
    "cellMerge",
    "tcPrChange",
];
const BORDER_ORDER: [&str; 8] = [
    "top", "start", "left", "bottom", "end", "right", "insideH", "insideV",
];

pub(super) fn ordered_set(parent: &mut El, order: &[&str], local: &str, el: Option<El>) {
    parent
        .children
        .retain(|n| !matches!(n, Node::El(e) if e.local() == local));
    let Some(el) = el else { return };
    let rank = |l: &str| order.iter().position(|x| *x == l).unwrap_or(order.len());
    let me = rank(local);
    let at = parent
        .children
        .iter()
        .position(|n| matches!(n, Node::El(e) if rank(e.local()) > me))
        .unwrap_or(parent.children.len());
    parent.children.insert(at, Node::El(el));
}

/// `w:tcPr` of a cell, created first when missing.
pub(super) fn tc_pr_mut(cell: &mut El) -> &mut El {
    if cell.child("tcPr").is_none() {
        cell.children.insert(0, Node::El(El::new("w:tcPr")));
    }
    cell.child_mut("tcPr").expect("tcPr")
}

pub(super) fn set_tc(cell: &mut El, local: &str, el: Option<El>) {
    if el.is_none() && cell.child("tcPr").is_none() {
        return;
    }
    ordered_set(tc_pr_mut(cell), &TCPR_ORDER, local, el);
}

fn span_of(cell: &El) -> usize {
    cell.child("tcPr")
        .and_then(|p| p.child("gridSpan"))
        .and_then(|g| g.get("w:val"))
        .and_then(|v| v.trim().parse::<usize>().ok())
        .filter(|&n| n >= 1)
        .unwrap_or(1)
}

fn vm_of(cell: &El) -> Vm {
    match cell.child("tcPr").and_then(|p| p.child("vMerge")) {
        None => Vm::No,
        Some(v) => match v.get("w:val") {
            Some("restart") => Vm::Restart,
            _ => Vm::Continue,
        },
    }
}

pub(super) fn set_span(cell: &mut El, span: usize) {
    set_tc(
        cell,
        "gridSpan",
        (span > 1).then(|| El::new("w:gridSpan").with_attr("w:val", &span.to_string())),
    );
}

fn set_vm(cell: &mut El, vm: Vm) {
    set_tc(
        cell,
        "vMerge",
        match vm {
            Vm::No => None,
            Vm::Restart => Some(El::new("w:vMerge").with_attr("w:val", "restart")),
            Vm::Continue => Some(El::new("w:vMerge")),
        },
    );
}

/// Sets `w:tcW` to `width` twips when the cell has one in twips.
fn set_width(cell: &mut El, width: i64) {
    if let Some(w) = cell.child_mut("tcPr").and_then(|p| p.child_mut("tcW")) {
        if matches!(w.get("w:type"), None | Some("dxa")) {
            w.set("w:w", &width.max(0).to_string());
            w.set("w:type", "dxa");
        }
    }
}

fn width_of(cell: &El) -> Option<i64> {
    let w = cell.child("tcPr")?.child("tcW")?;
    matches!(w.get("w:type"), None | Some("dxa"))
        .then(|| w.get("w:w").and_then(|v| v.trim().parse().ok()))
        .flatten()
}

/// A cell like `src` with its text emptied: the cell properties (without merge marks and
/// revisions) and one paragraph with the first paragraph's properties.
fn blank_cell(src: &El) -> El {
    let mut tc = El::new("w:tc");
    if let Some(pr) = src.child("tcPr") {
        let mut pr = pr.clone();
        pr.children.retain(|n| {
            !matches!(n, Node::El(e) if matches!(e.local(), "gridSpan" | "vMerge" | "hMerge" | "cellIns" | "cellDel" | "cellMerge" | "tcPrChange"))
        });
        tc.children.push(Node::El(pr));
    }
    tc.children.push(Node::El(blank_para(src)));
    tc
}

fn blank_para(src_cell: &El) -> El {
    let mut p = El::new("w:p");
    if let Some(ppr) = src_cell
        .els()
        .find(|e| e.local() == "p")
        .and_then(clean_ppr)
    {
        p.children.push(Node::El(ppr));
    }
    p
}

fn has_nested_table(e: &El) -> bool {
    e.els().any(|c| c.local() == "tbl" || has_nested_table(c))
}

fn tracked_pr(pr: Option<&El>, names: &[&str]) -> bool {
    pr.is_some_and(|p| p.els().any(|c| names.contains(&c.local())))
}

fn grid_sum(grid: &[i64], col: usize, span: usize) -> i64 {
    grid[col..col + span].iter().sum()
}

impl Model {
    pub(super) fn load(tbl: &El) -> Result<Self, ParaError> {
        let mut head = vec![];
        let mut rows = vec![];
        for n in &tbl.children {
            match n {
                Node::El(e) if e.local() == "tr" => {
                    let tr = e;
                    if tracked_pr(tr.child("trPr"), &["ins", "del", "trPrChange"]) {
                        return Err(ParaRefusal::TrackedRow.into());
                    }
                    if tracked_pr(tr.child("trPr"), &["gridBefore", "gridAfter"]) {
                        return Err(ParaRefusal::TableShape.into());
                    }
                    let mut shell = El {
                        name: tr.name.clone(),
                        attrs: tr.attrs.clone(),
                        children: vec![],
                    };
                    let mut cells = vec![];
                    for c in &tr.children {
                        match c {
                            Node::El(tc) if tc.local() == "tc" => {
                                if has_nested_table(tc) {
                                    return Err(ParaRefusal::NestedTable.into());
                                }
                                let pr = tc.child("tcPr");
                                if tracked_pr(
                                    pr,
                                    &["cellIns", "cellDel", "cellMerge", "tcPrChange"],
                                ) {
                                    return Err(ParaRefusal::TrackedRow.into());
                                }
                                if tracked_pr(pr, &["hMerge"]) {
                                    return Err(ParaRefusal::TableShape.into());
                                }
                                cells.push(tc.clone());
                            }
                            other => shell.children.push(other.clone()),
                        }
                    }
                    rows.push(Row { tr: shell, cells });
                }
                other => head.push(other.clone()),
            }
        }
        let grid: Vec<i64> = head
            .iter()
            .find_map(|n| match n {
                Node::El(e) if e.local() == "tblGrid" => Some(e),
                _ => None,
            })
            .and_then(|g| {
                g.els()
                    .filter(|c| c.local() == "gridCol")
                    .map(|c| c.get("w:w").and_then(|v| v.trim().parse::<i64>().ok()))
                    .collect::<Option<Vec<_>>>()
            })
            .unwrap_or_default();
        if grid.is_empty() || rows.is_empty() {
            return Err(ParaRefusal::TableShape.into());
        }
        let m = Self {
            orig_grid: grid.clone(),
            head,
            grid,
            rows,
        };
        m.positions()?;
        Ok(m)
    }

    /// Where every cell sits; refuses a table whose rows do not add up to the grid or whose
    /// vertical merges do not line up.
    pub(super) fn positions(&self) -> Result<Vec<Vec<Pos>>, ParaError> {
        let n = self.grid.len();
        let mut out: Vec<Vec<Pos>> = Vec::with_capacity(self.rows.len());
        for (r, row) in self.rows.iter().enumerate() {
            let mut col = 0;
            let mut ps = vec![];
            for c in &row.cells {
                let span = span_of(c);
                let vm = vm_of(c);
                if vm == Vm::Continue {
                    let above = r
                        .checked_sub(1)
                        .and_then(|p| out.get(p))
                        .is_some_and(|prev| {
                            prev.iter()
                                .any(|q| q.col == col && q.span == span && q.vm != Vm::No)
                        });
                    if !above {
                        return Err(ParaRefusal::TableShape.into());
                    }
                }
                ps.push(Pos { col, span, vm });
                col += span;
            }
            if col != n {
                return Err(ParaRefusal::TableShape.into());
            }
            out.push(ps);
        }
        Ok(out)
    }

    /// The merged cells: each grid rectangle once, row-major, and the block of every cell.
    fn blocks(&self) -> Result<(Vec<Block>, Vec<Vec<usize>>), ParaError> {
        let pos = self.positions()?;
        let mut blocks: Vec<Block> = vec![];
        let mut of: Vec<Vec<usize>> = vec![];
        let mut open: Vec<(usize, usize, usize)> = vec![];
        for (r, row) in pos.iter().enumerate() {
            let mut next = vec![];
            let mut ids = vec![];
            for (k, p) in row.iter().enumerate() {
                let id = if p.vm == Vm::Continue {
                    let id = open
                        .iter()
                        .find(|o| o.0 == p.col && o.1 == p.span)
                        .map(|o| o.2)
                        .ok_or(ParaRefusal::TableShape)?;
                    blocks[id].cells.push(k);
                    id
                } else {
                    blocks.push(Block {
                        row0: r,
                        col: p.col,
                        span: p.span,
                        cells: vec![k],
                    });
                    blocks.len() - 1
                };
                next.push((p.col, p.span, id));
                ids.push(id);
            }
            open = next;
            of.push(ids);
        }
        Ok((blocks, of))
    }

    pub(super) fn store(mut self, tbl: &mut El) -> Result<(), ParaError> {
        self.positions()?;
        let mut kids = std::mem::take(&mut self.head);
        if self.grid != self.orig_grid {
            for n in &mut kids {
                if let Node::El(g) = n {
                    if g.local() == "tblGrid" {
                        g.children = self
                            .grid
                            .iter()
                            .map(|w| {
                                Node::El(El::new("w:gridCol").with_attr("w:w", &w.to_string()))
                            })
                            .collect();
                    }
                }
            }
        }
        for mut row in self.rows {
            row.tr.children.extend(row.cells.into_iter().map(Node::El));
            kids.push(Node::El(row.tr));
        }
        tbl.children = kids;
        Ok(())
    }

    fn check_count(count: usize) -> Result<(), ParaError> {
        if count == 0 || count > MAX_COUNT {
            return fail(format!("'count' must be 1 to {MAX_COUNT}, not {count}"));
        }
        Ok(())
    }

    fn check_rect(&self, r: &CellRect) -> Result<(), ParaError> {
        if r.rows == 0 || r.cols == 0 {
            return fail("the cell range is empty");
        }
        if r.row + r.rows > self.rows.len() || r.col + r.cols > self.grid.len() {
            return fail(format!(
                "the cell range reaches outside the table ({} rows x {} columns)",
                self.rows.len(),
                self.grid.len()
            ));
        }
        Ok(())
    }

    // ------------------------------------------------------------------ rows

    pub(super) fn insert_rows(
        &mut self,
        at: usize,
        count: usize,
        side: RowSide,
    ) -> Result<(), ParaError> {
        Self::check_count(count)?;
        let n = self.rows.len();
        if at >= n {
            return fail(format!("row {at} does not exist (the table has {n} rows)"));
        }
        let boundary = if side == RowSide::Below { at + 1 } else { at };
        let pos = self.positions()?;
        let lower = pos.get(boundary);
        let mut tr = self.rows[at].tr.clone();
        if let Some(pr) = tr.child_mut("trPr") {
            pr.children.retain(
                |n| !matches!(n, Node::El(e) if matches!(e.local(), "ins" | "del" | "trPrChange")),
            );
        }
        let cells: Vec<El> = self.rows[at]
            .cells
            .iter()
            .zip(&pos[at])
            .map(|(c, p)| {
                let mut b = blank_cell(c);
                // The new row keeps the reference row's horizontal merges.
                set_span(&mut b, p.span);
                let through = lower.is_some_and(|lo| {
                    lo.iter()
                        .any(|q| q.col == p.col && q.span == p.span && q.vm == Vm::Continue)
                });
                if through {
                    set_vm(&mut b, Vm::Continue);
                }
                b
            })
            .collect();
        let new = (0..count).map(|_| Row {
            tr: tr.clone(),
            cells: cells.clone(),
        });
        self.rows.splice(boundary..boundary, new);
        Ok(())
    }

    fn delete_rows(&mut self, at: usize, count: usize) -> Result<(), ParaError> {
        Self::check_count(count)?;
        let n = self.rows.len();
        if at + count > n {
            return fail(format!(
                "rows {at} to {} do not exist (the table has {n} rows)",
                at + count - 1
            ));
        }
        if count == n {
            return fail("this would delete every row; delete the table instead");
        }
        let end = at + count;
        let pos = self.positions()?;
        // A merge that starts in a deleted row and goes on below: its start moves down.
        if end < n {
            for r in at..end {
                for (k, p) in pos[r].iter().enumerate() {
                    if p.vm != Vm::Restart {
                        continue;
                    }
                    let find = |rr: usize| {
                        pos[rr].iter().position(|q| {
                            q.col == p.col && q.span == p.span && q.vm == Vm::Continue
                        })
                    };
                    if !(r + 1..=end).all(|rr| find(rr).is_some()) {
                        continue;
                    }
                    let target = find(end).expect("checked");
                    let content: Vec<Node> = self.rows[r].cells[k]
                        .children
                        .iter()
                        .filter(|c| !matches!(c, Node::El(e) if e.local() == "tcPr"))
                        .cloned()
                        .collect();
                    let cell = &mut self.rows[end].cells[target];
                    cell.children
                        .retain(|c| matches!(c, Node::El(e) if e.local() == "tcPr"));
                    cell.children.extend(content);
                    set_vm(cell, Vm::Restart);
                }
            }
        }
        self.rows.drain(at..end);
        // A merge left with one row is a plain cell again.
        let pos = self.positions()?;
        for r in 0..self.rows.len() {
            for (k, p) in pos[r].iter().enumerate() {
                let goes_on = pos.get(r + 1).is_some_and(|next| {
                    next.iter()
                        .any(|q| q.col == p.col && q.span == p.span && q.vm == Vm::Continue)
                });
                if p.vm == Vm::Restart && !goes_on {
                    set_vm(&mut self.rows[r].cells[k], Vm::No);
                }
            }
        }
        Ok(())
    }

    // --------------------------------------------------------------- columns

    fn insert_columns(&mut self, at: usize, count: usize, side: ColSide) -> Result<(), ParaError> {
        Self::check_count(count)?;
        let ncols = self.grid.len();
        if at >= ncols {
            return fail(format!(
                "column {at} does not exist (the table has {ncols} columns)"
            ));
        }
        let pos = self.positions()?;
        let b = if side == ColSide::Right { at + 1 } else { at };
        let total = self.grid[at];
        let each = total / (count as i64 + 1);
        let rem = total - each * count as i64;
        let ins: Vec<i64> = vec![each; count];
        let new_cols: Vec<i64> = if side == ColSide::Right {
            std::iter::once(rem).chain(ins).collect()
        } else {
            ins.into_iter().chain(std::iter::once(rem)).collect()
        };
        self.grid.splice(at..=at, new_cols);
        let grid = self.grid.clone();
        for (row, ps) in self.rows.iter_mut().zip(&pos) {
            if let Some(k) = ps.iter().position(|p| p.col < b && b < p.col + p.span) {
                set_span(&mut row.cells[k], ps[k].span + count);
                continue;
            }
            let k0 = ps
                .iter()
                .position(|p| p.col <= at && at < p.col + p.span)
                .expect("a cell covers the column");
            let template = blank_cell(&row.cells[k0]);
            let ins_at = ps.iter().position(|p| p.col >= b).unwrap_or(ps.len());
            row.cells
                .splice(ins_at..ins_at, (0..count).map(|_| template.clone()));
            let ref_k = if ins_at > k0 { k0 } else { k0 + count };
            let mut col = 0;
            for (k, c) in row.cells.iter_mut().enumerate() {
                let span = span_of(c);
                if k == ref_k || (k >= ins_at && k < ins_at + count) {
                    set_width(c, grid_sum(&grid, col, span));
                }
                col += span;
            }
        }
        Ok(())
    }

    fn delete_columns(&mut self, at: usize, count: usize) -> Result<(), ParaError> {
        Self::check_count(count)?;
        let ncols = self.grid.len();
        if at + count > ncols {
            return fail(format!(
                "columns {at} to {} do not exist (the table has {ncols} columns)",
                at + count - 1
            ));
        }
        if count == ncols {
            return fail("this would delete every column; delete the table instead");
        }
        let end = at + count;
        let pos = self.positions()?;
        let grid = self.grid.clone();
        for (row, ps) in self.rows.iter_mut().zip(&pos) {
            let mut keep = Vec::with_capacity(row.cells.len());
            for (mut c, p) in std::mem::take(&mut row.cells).into_iter().zip(ps) {
                let lo = p.col.max(at);
                let hi = (p.col + p.span).min(end);
                let overlap = hi.saturating_sub(lo);
                if overlap == 0 {
                    keep.push(c);
                } else if overlap < p.span {
                    set_span(&mut c, p.span - overlap);
                    if let Some(w) = width_of(&c) {
                        set_width(&mut c, w - grid_sum(&grid, lo, overlap));
                    }
                    keep.push(c);
                }
            }
            row.cells = keep;
        }
        self.grid.drain(at..end);
        Ok(())
    }

    // ----------------------------------------------------------------- merge

    #[allow(clippy::needless_range_loop)]
    fn merge_cells(&mut self, r: &CellRect) -> Result<(), ParaError> {
        self.check_rect(r)?;
        let (blocks, _) = self.blocks()?;
        let inside: Vec<&Block> = blocks
            .iter()
            .filter(|b| {
                b.row0 < r.row + r.rows
                    && b.row0 + b.rows() > r.row
                    && b.col < r.col + r.cols
                    && b.col + b.span > r.col
            })
            .collect();
        let whole = |b: &Block| {
            b.row0 >= r.row
                && b.row0 + b.rows() <= r.row + r.rows
                && b.col >= r.col
                && b.col + b.span <= r.col + r.cols
        };
        if !inside.iter().all(|b| whole(b)) {
            return Err(ParaRefusal::CutsMerge.into());
        }
        if inside.len() < 2 {
            return fail("the range is one cell already; there is nothing to merge");
        }
        let kids_of = |m: &Model, b: &Block| -> Vec<Node> {
            m.rows[b.row0].cells[b.cells[0]]
                .children
                .iter()
                .filter(|c| !matches!(c, Node::El(e) if e.local() == "tcPr"))
                .cloned()
                .collect()
        };
        let has_content = |n: &Node| match n {
            Node::El(e) if e.local() == "p" => !para_text(e).is_empty(),
            Node::El(_) => true,
            _ => false,
        };
        let top = inside
            .iter()
            .find(|b| b.row0 == r.row && b.col == r.col)
            .expect("the top-left cell");
        let mut acc = kids_of(self, top);
        let mut incoming: Vec<Node> = vec![];
        for b in inside
            .iter()
            .filter(|b| (b.row0, b.col) != (top.row0, top.col))
        {
            incoming.extend(kids_of(self, b).into_iter().filter(&has_content));
        }
        if !incoming.is_empty() {
            if !acc.iter().any(&has_content) {
                acc.clear();
            }
            acc.extend(incoming);
        }
        if !matches!(acc.last(), Some(Node::El(e)) if e.local() == "p") {
            acc.push(Node::El(El::new("w:p")));
        }
        let pos = self.positions()?;
        let width = grid_sum(&self.grid, r.col, r.cols);
        let top_cell = self.rows[r.row].cells[top.cells[0]].clone();
        for rr in r.row..r.row + r.rows {
            let first = pos[rr]
                .iter()
                .position(|p| p.col >= r.col && p.col < r.col + r.cols)
                .expect("a cell in the range");
            let count = pos[rr]
                .iter()
                .filter(|p| p.col >= r.col && p.col < r.col + r.cols)
                .count();
            let mut cell = if rr == r.row {
                let mut c = top_cell.clone();
                c.children
                    .retain(|n| matches!(n, Node::El(e) if e.local() == "tcPr"));
                c.children.extend(acc.clone());
                c
            } else {
                let mut c = blank_cell(&top_cell);
                c.children
                    .retain(|n| matches!(n, Node::El(e) if e.local() == "tcPr"));
                c.children.push(Node::El(El::new("w:p")));
                c
            };
            set_span(&mut cell, r.cols);
            set_vm(
                &mut cell,
                match (r.rows > 1, rr == r.row) {
                    (false, _) => Vm::No,
                    (true, true) => Vm::Restart,
                    (true, false) => Vm::Continue,
                },
            );
            set_width(&mut cell, width);
            self.rows[rr].cells.splice(first..first + count, [cell]);
        }
        Ok(())
    }

    fn split_cell(&mut self, row: usize, col: usize) -> Result<(), ParaError> {
        self.check_rect(&CellRect {
            row,
            col,
            rows: 1,
            cols: 1,
        })?;
        let (blocks, of) = self.blocks()?;
        let pos = self.positions()?;
        let k = pos[row]
            .iter()
            .position(|p| p.col <= col && col < p.col + p.span)
            .expect("a cell covers the column");
        let b = blocks[of[row][k]].clone();
        if b.span == 1 && b.rows() == 1 {
            return fail("the cell is not merged");
        }
        let top = self.rows[b.row0].cells[b.cells[0]].clone();
        let template = blank_cell(&top);
        let grid = self.grid.clone();
        for (i, &ci) in b.cells.iter().enumerate() {
            let rr = b.row0 + i;
            let mut cells: Vec<El> = vec![];
            for j in 0..b.span {
                let mut c = if i == 0 && j == 0 {
                    let mut c = top.clone();
                    set_span(&mut c, 1);
                    set_vm(&mut c, Vm::No);
                    c
                } else {
                    template.clone()
                };
                set_width(&mut c, grid[b.col + j]);
                cells.push(c);
            }
            self.rows[rr].cells.splice(ci..=ci, cells);
        }
        Ok(())
    }

    // ------------------------------------------------------ shading, borders

    /// Every cell the range touches: (row, cell index, block).
    fn touched(&self, r: &CellRect) -> Result<Vec<(usize, usize, Block)>, ParaError> {
        self.check_rect(r)?;
        let (blocks, of) = self.blocks()?;
        let pos = self.positions()?;
        let mut out = vec![];
        for rr in r.row..r.row + r.rows {
            for (k, p) in pos[rr].iter().enumerate() {
                if p.col < r.col + r.cols && p.col + p.span > r.col {
                    out.push((rr, k, blocks[of[rr][k]].clone()));
                }
            }
        }
        Ok(out)
    }

    fn shade(&mut self, r: &CellRect, color: Option<&str>) -> Result<(), ParaError> {
        let fill = match color {
            None => None,
            Some(c) => {
                let c = c.trim().trim_start_matches('#');
                if c.len() != 6 || !c.chars().all(|x| x.is_ascii_hexdigit()) {
                    return fail(format!("'color' must be RRGGBB, not '{c}'"));
                }
                Some(c.to_ascii_uppercase())
            }
        };
        for (rr, k, _) in self.touched(r)? {
            let shd = fill.as_ref().map(|f| {
                El::new("w:shd")
                    .with_attr("w:val", "clear")
                    .with_attr("w:color", "auto")
                    .with_attr("w:fill", f)
            });
            set_tc(&mut self.rows[rr].cells[k], "shd", shd);
        }
        Ok(())
    }

    fn borders(&mut self, r: &CellRect, preset: BorderPreset) -> Result<(), ParaError> {
        let edge = |side: &str, on: bool| {
            on.then(|| {
                El::new(&format!("w:{side}"))
                    .with_attr("w:val", "single")
                    .with_attr("w:sz", "4")
                    .with_attr("w:space", "0")
                    .with_attr("w:color", "auto")
            })
        };
        for (rr, k, b) in self.touched(r)? {
            let top_row = rr == b.row0;
            let bottom_row = rr + 1 == b.row0 + b.rows();
            let at_top = top_row && b.row0 <= r.row;
            let at_bottom = bottom_row && b.row0 + b.rows() >= r.row + r.rows;
            let at_left = b.col <= r.col;
            let at_right = b.col + b.span >= r.col + r.cols;
            let cell = &mut self.rows[rr].cells[k];
            let mut set = |side: &str, el: Option<El>| {
                let pr = tc_pr_mut(cell);
                if pr.child("tcBorders").is_none() {
                    ordered_set(pr, &TCPR_ORDER, "tcBorders", Some(El::new("w:tcBorders")));
                }
                let bd = pr.child_mut("tcBorders").expect("tcBorders");
                // `start`/`end` and `left`/`right` name the same sides.
                let alias = match side {
                    "left" => Some("start"),
                    "right" => Some("end"),
                    _ => None,
                };
                if let Some(a) = alias {
                    bd.children
                        .retain(|n| !matches!(n, Node::El(e) if e.local() == a));
                }
                ordered_set(bd, &BORDER_ORDER, side, el);
            };
            match preset {
                BorderPreset::All => {
                    set("top", edge("top", top_row));
                    set("left", edge("left", true));
                    set("bottom", edge("bottom", bottom_row));
                    set("right", edge("right", true));
                }
                BorderPreset::Outer => {
                    for (side, on) in [
                        ("top", at_top),
                        ("left", at_left),
                        ("bottom", at_bottom),
                        ("right", at_right),
                    ] {
                        if on {
                            set(side, edge(side, true));
                        }
                    }
                }
                BorderPreset::Bottom => {
                    if at_bottom {
                        set("bottom", edge("bottom", true));
                    }
                }
                BorderPreset::None => {
                    for side in ["top", "left", "bottom", "right"] {
                        set(
                            side,
                            Some(El::new(&format!("w:{side}")).with_attr("w:val", "nil")),
                        );
                    }
                }
            }
        }
        Ok(())
    }
}

// ------------------------------------------------------------------ entry points

/// Applies `edit` to the document `input`; see the module docs.
pub fn edit_table(input: &[u8], edit: &TableEdit) -> Result<TableDone, ParaError> {
    let mut doc = Document::open(input.to_vec())?;
    let blocks_before = doc.content_blocks()?;
    let locs = tables(doc.body()?);
    let n = edit.table();
    let Some(loc) = locs.get(n).cloned() else {
        return fail(format!(
            "table {n} does not exist (the document has {} tables)",
            locs.len()
        ));
    };
    if matches!(edit, TableEdit::DeleteTable { .. }) {
        size::delete_table(&mut doc, loc.block, &loc.path)?;
        let mut edited = done(&mut doc, blocks_before, format!("deleted table {}", n + 1))?;
        edited.bytes = doc.save()?;
        return Ok(TableDone {
            edited,
            rows: 0,
            cols: 0,
        });
    }
    let (rows, cols, what) = {
        let block = doc.block_mut(loc.block)?;
        let tbl = at_path_mut(block, &loc.path);
        let mut m = Model::load(tbl)?;
        let what = match edit {
            TableEdit::InsertRows {
                at, count, side, ..
            } => {
                m.insert_rows(*at, *count, *side)?;
                format!("inserted {count} row(s) next to row {}", at + 1)
            }
            TableEdit::DeleteRows { at, count, .. } => {
                m.delete_rows(*at, *count)?;
                format!("deleted {count} row(s) from row {}", at + 1)
            }
            TableEdit::InsertColumns {
                at, count, side, ..
            } => {
                m.insert_columns(*at, *count, *side)?;
                format!("inserted {count} column(s) next to column {}", at + 1)
            }
            TableEdit::DeleteColumns { at, count, .. } => {
                m.delete_columns(*at, *count)?;
                format!("deleted {count} column(s) from column {}", at + 1)
            }
            TableEdit::MergeCells { rect, .. } => {
                m.merge_cells(rect)?;
                "merged cells".to_string()
            }
            TableEdit::SplitCell { row, col, .. } => {
                m.split_cell(*row, *col)?;
                "split a merged cell".to_string()
            }
            TableEdit::SetCellShading { rect, color, .. } => {
                m.shade(rect, color.as_deref())?;
                "set cell shading".to_string()
            }
            TableEdit::SetCellBorders { rect, preset, .. } => {
                m.borders(rect, *preset)?;
                "set cell borders".to_string()
            }
            TableEdit::SetColumnWidth { col, width, .. } => {
                m.set_column_width(*col, *width)?;
                format!("set column {} to {width} twips", col + 1)
            }
            TableEdit::SetRowHeight {
                at,
                count,
                rule,
                twips,
                ..
            } => {
                m.set_row_height(*at, *count, *rule, *twips)?;
                format!("set the height of {count} row(s) from row {}", at + 1)
            }
            TableEdit::SetHeaderRows { count, .. } => {
                m.set_header_rows(*count)?;
                format!("repeat {count} header row(s)")
            }
            TableEdit::DeleteTable { .. } => unreachable!("handled above"),
        };
        let dims = (m.rows.len(), m.grid.len());
        m.store(tbl)?;
        (dims.0, dims.1, what)
    };
    let edited = {
        let mut e = done(
            &mut doc,
            blocks_before,
            format!("{what} in table {}", n + 1),
        )?;
        e.bytes = doc.save()?;
        e
    };
    Ok(TableDone { edited, rows, cols })
}

/// Page break at the caret of body paragraph `index` (read as `expected`) at character `at`:
/// the paragraph is split there and a page-break paragraph goes between the halves (at the
/// start the break goes before the paragraph). A paragraph in a table cell is refused
/// ([`ParaRefusal::Unsupported`]), as are the cases a split refuses.
pub fn insert_page_break_at(
    input: &[u8],
    index: u32,
    expected: &str,
    at: usize,
) -> Result<PageBroken, ParaError> {
    if !boundaries(expected).contains(&at) {
        return Err(ParaRefusal::BadText.into());
    }
    let mut doc = Document::open(input.to_vec())?;
    let blocks_before = doc.content_blocks()?;
    let path = paragraph_path(&mut doc, index)?;
    if path.len() != 1 {
        return Err(ParaRefusal::Unsupported("page-break-in-cell").into());
    }
    let (at_block, caret) = if at == 0 {
        inspect(doc.block(path[0])?, expected)?;
        (path[0], index + 1)
    } else {
        split_in(&mut doc, index, expected, at)?;
        (path[0] + 1, index + 2)
    };
    doc.insert_block(at_block, page_break_paragraph())?;
    let mut edited = done(
        &mut doc,
        blocks_before,
        format!("inserted a page break in paragraph {}", index + 1),
    )?;
    edited.bytes = doc.save()?;
    Ok(PageBroken {
        edited,
        caret_paragraph: caret,
    })
}

#[cfg(test)]
#[path = "table_edit_tests.rs"]
mod tests;
