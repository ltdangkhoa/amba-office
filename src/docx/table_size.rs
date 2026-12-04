//! Table sizing in the Word page view: a column's width, row heights, repeated header rows and
//! deleting a whole table (a child of [`super`], the table editor).
//!
//! - `SetColumnWidth` writes the grid column and every cell that covers it, as Word does: the
//!   cell's `w:tcW` becomes the sum of the grid columns it spans (merged cells keep their span),
//!   and a fixed table width (`w:tblW` in twips) follows the grid. Cells whose width is a
//!   percentage are left alone.
//! - `SetRowHeight` writes `w:trHeight` (`atLeast` or `exact`) on a range of rows; `auto`
//!   removes it.
//! - `SetHeaderRows` marks the first `count` rows `w:tblHeader` and clears the mark on the rest
//!   (0 clears every row); the layout repeats those rows on each page the table spans.
//! - `DeleteTable` removes the table. A paragraph is left where Word needs one: between two
//!   tables and as the last block. A table holding tracked changes is refused
//!   ([`ParaRefusal::TrackedRow`]).

use crate::verifier::xml::{El, Node};
use serde::{Deserialize, Serialize};

use super::{fail, grid_sum, ordered_set, set_tc, set_width, Model, Vm};
use crate::docx::para_edit::{ParaError, ParaRefusal};
use crate::docx::text::at_path_mut;
use crate::docx::Document;

/// Narrowest and widest column the editor writes, twips (0.35 cm to 55 cm).
pub const MIN_COL_WIDTH: u32 = 200;
pub const MAX_COL_WIDTH: u32 = 31_000;
/// Tallest row height, twips (as Word: 1584 pt).
pub const MAX_ROW_HEIGHT: u32 = 31_680;

const TRPR_ORDER: [&str; 15] = [
    "cnfStyle",
    "divId",
    "gridBefore",
    "gridAfter",
    "wBefore",
    "wAfter",
    "cantSplit",
    "trHeight",
    "tblHeader",
    "tblCellSpacing",
    "jc",
    "hidden",
    "ins",
    "del",
    "trPrChange",
];

/// How a row's height is read (`w:hRule`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum HeightRule {
    /// The row grows with its text but is never lower than the height.
    AtLeast,
    /// The row is exactly this high; text that does not fit is cut off.
    Exact,
    /// No height: the row is as high as its text.
    Auto,
}

/// Sets or clears one `w:trPr` child of a row (the row without its cells).
fn set_tr(tr: &mut El, local: &str, el: Option<El>) {
    if tr.child("trPr").is_none() {
        if el.is_none() {
            return;
        }
        let at = tr
            .children
            .iter()
            .position(|n| !matches!(n, Node::El(e) if e.local() == "tblPrEx"))
            .unwrap_or(tr.children.len());
        tr.children.insert(at, Node::El(El::new("w:trPr")));
    }
    let pr = tr.child_mut("trPr").expect("trPr");
    ordered_set(pr, &TRPR_ORDER, local, el);
    if pr.children.is_empty() {
        tr.children
            .retain(|n| !matches!(n, Node::El(e) if e.local() == "trPr"));
    }
}

fn tbl_pr_child<'a>(head: &'a mut [Node], local: &str) -> Option<&'a mut El> {
    head.iter_mut()
        .find_map(|n| match n {
            Node::El(e) if e.local() == "tblPr" => Some(e),
            _ => None,
        })
        .and_then(|p| p.child_mut(local))
}

/// `w:tcW` of a cell as `width` twips; a percentage width stays.
fn put_width(cell: &mut El, width: i64) {
    if cell.child("tcPr").and_then(|p| p.child("tcW")).is_some() {
        set_width(cell, width);
    } else {
        let w = El::new("w:tcW")
            .with_attr("w:w", &width.to_string())
            .with_attr("w:type", "dxa");
        set_tc(cell, "tcW", Some(w));
    }
}

impl Model {
    /// Column `col` becomes `width` twips wide; see the module docs.
    pub(super) fn set_column_width(&mut self, col: usize, width: u32) -> Result<(), ParaError> {
        if col >= self.grid.len() {
            return fail(format!(
                "column {} does not exist (the table has {} columns)",
                col + 1,
                self.grid.len()
            ));
        }
        if !(MIN_COL_WIDTH..=MAX_COL_WIDTH).contains(&width) {
            return fail(format!(
                "'width' must be {MIN_COL_WIDTH} to {MAX_COL_WIDTH} twips, not {width}"
            ));
        }
        self.grid[col] = i64::from(width);
        let pos = self.positions()?;
        for (r, row) in self.rows.iter_mut().enumerate() {
            for (k, cell) in row.cells.iter_mut().enumerate() {
                let p = pos[r][k];
                if p.col <= col && col < p.col + p.span {
                    put_width(cell, grid_sum(&self.grid, p.col, p.span));
                }
            }
        }
        let total: i64 = self.grid.iter().sum();
        if let Some(w) = tbl_pr_child(&mut self.head, "tblW") {
            if w.get("w:type") == Some("dxa") {
                w.set("w:w", &total.to_string());
            }
        }
        Ok(())
    }

    /// Rows `at..at+count` get the height; see the module docs.
    pub(super) fn set_row_height(
        &mut self,
        at: usize,
        count: usize,
        rule: HeightRule,
        twips: u32,
    ) -> Result<(), ParaError> {
        if count == 0 || at + count > self.rows.len() {
            return fail(format!(
                "rows {}..{} are not all in the table ({} rows)",
                at + 1,
                at + count,
                self.rows.len()
            ));
        }
        if rule != HeightRule::Auto && !(1..=MAX_ROW_HEIGHT).contains(&twips) {
            return fail(format!(
                "'twips' must be 1 to {MAX_ROW_HEIGHT}, not {twips}"
            ));
        }
        for row in &mut self.rows[at..at + count] {
            let el = match rule {
                HeightRule::Auto => None,
                HeightRule::AtLeast | HeightRule::Exact => {
                    let name = if rule == HeightRule::Exact {
                        "exact"
                    } else {
                        "atLeast"
                    };
                    Some(
                        El::new("w:trHeight")
                            .with_attr("w:val", &twips.to_string())
                            .with_attr("w:hRule", name),
                    )
                }
            };
            set_tr(&mut row.tr, "trHeight", el);
        }
        Ok(())
    }

    /// The first `count` rows repeat as the table's header; the other rows do not.
    pub(super) fn set_header_rows(&mut self, count: usize) -> Result<(), ParaError> {
        if count > self.rows.len() {
            return fail(format!(
                "'count' is {count}, the table has {} rows",
                self.rows.len()
            ));
        }
        // A vertical merge reaching below the last header row would be cut in two.
        if count > 0 && count < self.rows.len() {
            let pos = self.positions()?;
            if pos[count].iter().any(|p| p.vm == Vm::Continue) {
                return Err(ParaRefusal::CutsMerge.into());
            }
        }
        for (i, row) in self.rows.iter_mut().enumerate() {
            set_tr(
                &mut row.tr,
                "tblHeader",
                (i < count).then(|| El::new("w:tblHeader")),
            );
        }
        Ok(())
    }
}

fn tracked(e: &El) -> bool {
    matches!(
        e.local(),
        "ins"
            | "del"
            | "moveFrom"
            | "moveTo"
            | "cellIns"
            | "cellDel"
            | "cellMerge"
            | "trPrChange"
            | "tcPrChange"
            | "tblPrChange"
            | "rPrChange"
            | "pPrChange"
    ) || e.els().any(tracked)
}

/// Removes the table at `path` of body block `block`; see the module docs.
pub(super) fn delete_table(
    doc: &mut Document,
    block: usize,
    path: &[usize],
) -> Result<(), ParaError> {
    if tracked(at_path_mut(doc.block_mut(block)?, path)) {
        return Err(ParaRefusal::TrackedRow.into());
    }
    let Some((tbl_at, parent)) = path.split_last() else {
        let prev_table = match block.checked_sub(1) {
            Some(i) => Some(doc.block(i)?.local() == "tbl"),
            None => None,
        };
        let next_table = if block + 1 < doc.content_blocks()? {
            Some(doc.block(block + 1)?.local() == "tbl")
        } else {
            None
        };
        doc.remove_block(block)?;
        // Two tables would run together; a table cannot be the last block.
        let need = matches!(
            (prev_table, next_table),
            (Some(true), Some(true) | None) | (None, None)
        );
        if need {
            doc.insert_block(block, El::new("w:p"))?;
        }
        return Ok(());
    };
    // A table inside a block-level content control: the control keeps its other content.
    let content = at_path_mut(doc.block_mut(block)?, parent);
    content.children.remove(*tbl_at);
    if !content.children.iter().any(|n| matches!(n, Node::El(_))) {
        content.children.push(Node::El(El::new("w:p")));
    }
    Ok(())
}

#[cfg(test)]
#[path = "table_size_tests.rs"]
mod tests;
