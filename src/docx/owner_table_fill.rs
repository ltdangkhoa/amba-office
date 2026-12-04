//! Pasting a spreadsheet range into an existing Word table (W3 of M122): the cells are filled
//! one by one from the caret cell on ("overwrite cells", as Word and Google Docs do it).
//!
//! The table is addressed like [`super::table_edit`]'s edits: its index among the body's tables
//! and the caret cell's (row, column) in grid columns. Each source cell replaces the content of
//! the cell it lands on: its text (a line break starts a paragraph), bold, italic, underline and
//! font colour (the cell's font and size stay), the alignment, and the fill when the source has
//! one. A source merge is not copied: its text goes to the top-left cell and the cells it covered
//! are left as they are. Destination cells that are the lower part of a merge are skipped, and
//! a merged destination cell takes the first source cell that lands on it.
//!
//! A paste taller than the rows left adds rows at the bottom (copies of the last row, empty).
//! A paste wider than the columns left is clipped (`clipped_cols`): the table's grid is never
//! changed. At most [`MAX_ROWS`] rows result (`clipped_rows`). Refused with nothing changed: a
//! nested table, tracked rows, an odd grid (as the table edits), and a destination cell that
//! holds tracked changes.
//!
//! Only the body's tables are addressed; a caret in a header, footer or text box table is
//! refused by the caller.

use crate::verifier::xml::{El, Node};

use super::build::{clean_ppr, dominant_rpr};
use super::owner_table::{cell_paragraphs_on, grid, hex, PasteCell, PastedTable, Slot, MAX_ROWS};
use super::para_edit::{ParaError, ParaRefusal};
use super::para_split::done;
use super::table::tables;
use super::table_edit::{set_span, set_tc, Model, RowSide, Vm};
use super::text::at_path_mut;
use super::Document;
use crate::edit_docx::DocEdited;

/// The paragraph properties that follow `w:jc` in the schema.
const PPR_AFTER_JC: [&str; 9] = [
    "textDirection",
    "textAlignment",
    "textboxTightWrap",
    "outlineLvl",
    "divId",
    "cnfStyle",
    "rPr",
    "sectPr",
    "pPrChange",
];

/// A filled range: the package and the table's size after the paste.
pub struct CellsFilled {
    pub edited: DocEdited,
    pub rows: usize,
    pub cols: usize,
    /// Rows added at the bottom.
    pub added_rows: usize,
    /// Source columns that did not fit (cut off).
    pub clipped_cols: usize,
    /// Source rows that did not fit under the row limit.
    pub clipped_rows: usize,
}

fn has_tracked(e: &El) -> bool {
    e.els()
        .any(|c| matches!(c.local(), "ins" | "del" | "moveFrom" | "moveTo") || has_tracked(c))
}

/// The cell's old paragraph properties with `jc` set when given.
fn with_jc(old: Option<&El>, jc: Option<&El>) -> Option<El> {
    let mut ppr = old.cloned();
    if let Some(j) = jc {
        let p = ppr.get_or_insert_with(|| El::new("w:pPr"));
        p.children
            .retain(|n| !matches!(n, Node::El(e) if e.local() == "jc"));
        let at = p
            .children
            .iter()
            .position(|n| matches!(n, Node::El(e) if PPR_AFTER_JC.contains(&e.local())))
            .unwrap_or(p.children.len());
        p.children.insert(at, Node::El(j.clone()));
    }
    ppr
}

/// Replaces the content of `tc` with the pasted `cell`.
fn write_cell(tc: &mut El, cell: &PasteCell) -> Result<(), ParaError> {
    if has_tracked(tc) {
        return Err(ParaRefusal::TrackedRow.into());
    }
    let base = tc.els().filter(|e| e.local() == "p").find_map(dominant_rpr);
    let old_ppr = tc.els().find(|e| e.local() == "p").and_then(clean_ppr);
    let paras = cell_paragraphs_on(Some(cell), base.as_ref());
    tc.children
        .retain(|n| matches!(n, Node::El(e) if e.local() == "tcPr"));
    for mut p in paras {
        let jc = p.child("pPr").and_then(|x| x.child("jc")).cloned();
        p.children
            .retain(|n| !matches!(n, Node::El(e) if e.local() == "pPr"));
        if let Some(ppr) = with_jc(old_ppr.as_ref(), jc.as_ref()) {
            p.children.insert(0, Node::El(ppr));
        }
        tc.children.push(Node::El(p));
    }
    if let Some(f) = hex(&cell.fill) {
        let shd = El::new("w:shd")
            .with_attr("w:val", "clear")
            .with_attr("w:color", "auto")
            .with_attr("w:fill", &f);
        set_tc(tc, "shd", Some(shd));
    }
    Ok(())
}

/// Fills table `table` of the body from cell (`row`, `col`) with `pasted`; see the module docs.
pub fn fill_cells(
    input: &[u8],
    table: usize,
    row: usize,
    col: usize,
    pasted: &PastedTable,
) -> Result<CellsFilled, ParaError> {
    let fail = |m: String| Err(ParaError::Failed(m));
    let (scols, srows) = grid(pasted)?;
    let mut doc = Document::open(input.to_vec())?;
    let blocks_before = doc.content_blocks()?;
    let locs = tables(doc.body()?);
    let Some(loc) = locs.get(table).cloned() else {
        return fail(format!(
            "table {table} does not exist (the document has {} tables)",
            locs.len()
        ));
    };
    let (rows, cols, added, clipped_cols, clipped_rows, written) = {
        let block = doc.block_mut(loc.block)?;
        let tbl = at_path_mut(block, &loc.path);
        let mut m = Model::load(tbl)?;
        if row >= m.rows.len() || col >= m.grid.len() {
            return fail(format!(
                "cell ({}, {}) is outside the table ({} rows x {} columns)",
                row + 1,
                col + 1,
                m.rows.len(),
                m.grid.len()
            ));
        }
        let have = m.rows.len();
        let want = row + srows.len();
        let added = want.saturating_sub(have).min(MAX_ROWS.saturating_sub(have));
        let clipped_rows = want.saturating_sub(have + added);
        if added > 0 {
            let spans: Vec<usize> = m.positions()?[have - 1].iter().map(|p| p.span).collect();
            m.insert_rows(have - 1, added, RowSide::Below)?;
            // The copies of the last row keep its merged widths (blank cells carry no span).
            for r in &mut m.rows[have..] {
                for (c, span) in r.cells.iter_mut().zip(&spans) {
                    set_span(c, *span);
                }
            }
        }
        let pos = m.positions()?;
        let avail = m.grid.len() - col;
        let clipped_cols = scols.saturating_sub(avail);
        let mut seen: Vec<(usize, usize)> = Vec::new();
        let mut written = 0usize;
        for (i, slots) in srows.iter().enumerate() {
            let dr = row + i;
            if dr >= m.rows.len() {
                break;
            }
            let mut sc = 0usize;
            for slot in slots {
                let span = match slot {
                    Slot::Cell { span, .. } | Slot::Down { span } => *span,
                    Slot::Empty => 1,
                };
                let at = sc;
                sc += span;
                let Slot::Cell { cell, .. } = slot else {
                    continue;
                };
                if at >= avail {
                    continue;
                }
                let dc = col + at;
                let Some(k) = pos[dr]
                    .iter()
                    .position(|p| p.col <= dc && dc < p.col + p.span)
                else {
                    continue;
                };
                if pos[dr][k].vm == Vm::Continue || seen.contains(&(dr, k)) {
                    continue;
                }
                seen.push((dr, k));
                write_cell(&mut m.rows[dr].cells[k], cell)?;
                written += 1;
            }
        }
        let dims = (m.rows.len(), m.grid.len());
        m.store(tbl)?;
        (dims.0, dims.1, added, clipped_cols, clipped_rows, written)
    };
    let mut edited = done(
        &mut doc,
        blocks_before,
        format!("pasted {written} cell(s) into table {}", table + 1),
    )?;
    edited.bytes = doc.save()?;
    Ok(CellsFilled {
        edited,
        rows,
        cols,
        added_rows: added,
        clipped_cols,
        clipped_rows,
    })
}

#[cfg(test)]
#[path = "owner_table_fill_tests.rs"]
mod tests;
