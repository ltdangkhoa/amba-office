//! Tables of the body (top level and inside block-level content controls, in document
//! order): cell text keeping paragraph and run formatting, rows added as copies of an
//! existing row (row, cell and paragraph properties kept), rows deleted.

use crate::verifier::xml::{El, Node};
use serde_json::Value;

use super::build::{cell_text, clean_ppr};
use super::revise::Rev;
use super::select::Loc;
use super::text::{base_rpr, set_text, text_run};
use crate::opc::EResult;

/// Locations of the body's tables (1-based numbering in ops = index + 1).
pub fn tables(body: &El) -> Vec<Loc> {
    let mut out = vec![];
    for (bi, b) in body.els().enumerate() {
        match b.local() {
            "tbl" => out.push(Loc {
                block: bi,
                path: vec![],
            }),
            "sdt" => {
                if let Some((ci, c)) = b.children.iter().enumerate().find_map(|(i, n)| match n {
                    Node::El(e) if e.local() == "sdtContent" => Some((i, e)),
                    _ => None,
                }) {
                    for (k, n) in c.children.iter().enumerate() {
                        if matches!(n, Node::El(e) if e.local() == "tbl") {
                            out.push(Loc {
                                block: bi,
                                path: vec![ci, k],
                            });
                        }
                    }
                }
            }
            _ => {}
        }
    }
    out
}

pub fn rows(tbl: &El) -> Vec<&El> {
    tbl.els().filter(|e| e.local() == "tr").collect()
}

fn row_indices(tbl: &El) -> Vec<usize> {
    tbl.children
        .iter()
        .enumerate()
        .filter(|(_, n)| matches!(n, Node::El(e) if e.local() == "tr"))
        .map(|(i, _)| i)
        .collect()
}

/// Cell texts (paragraphs joined by '\n').
pub fn texts(tbl: &El) -> Vec<Vec<String>> {
    rows(tbl)
        .into_iter()
        .map(|r| {
            r.els()
                .filter(|c| c.local() == "tc")
                .map(|c| {
                    c.els()
                        .filter(|p| p.local() == "p")
                        .map(super::text::para_text)
                        .collect::<Vec<_>>()
                        .join("\n")
                })
                .collect()
        })
        .collect()
}

fn check_row(tbl: &El, row: usize) -> EResult<usize> {
    let n = row_indices(tbl).len();
    if row == 0 || row > n {
        return Err(format!("row {row} does not exist (the table has {n} rows)"));
    }
    Ok(row - 1)
}

fn cell_mut(tbl: &mut El, row: usize, col: usize) -> EResult<&mut El> {
    let r = check_row(tbl, row)?;
    let ri = row_indices(tbl)[r];
    let Node::El(tr) = &mut tbl.children[ri] else {
        unreachable!("row")
    };
    let n = tr.els().filter(|c| c.local() == "tc").count();
    if col == 0 || col > n {
        return Err(format!(
            "column {col} does not exist in row {row} (it has {n} cells)"
        ));
    }
    Ok(tr
        .els_mut()
        .filter(|c| c.local() == "tc")
        .nth(col - 1)
        .expect("cell"))
}

/// Sets a cell's text: line k goes into the cell's k-th paragraph (keeping its paragraph
/// and first-run formatting); extra paragraphs are removed, missing ones copy the last.
pub fn set_cell_text(cell: &mut El, text: &str, mut rev: Option<&mut Rev>) {
    let lines: Vec<&str> = text.split('\n').collect();
    let p_idx: Vec<usize> = cell
        .children
        .iter()
        .enumerate()
        .filter(|(_, n)| matches!(n, Node::El(e) if e.local() == "p"))
        .map(|(i, _)| i)
        .collect();
    if p_idx.is_empty() {
        cell.children.push(Node::El(El::new("w:p")));
        return set_cell_text(cell, text, rev);
    }
    for (k, line) in lines.iter().enumerate() {
        if k < p_idx.len() {
            let Node::El(p) = &mut cell.children[p_idx[k]] else {
                unreachable!("paragraph")
            };
            let rpr = base_rpr(p);
            let runs = if line.is_empty() {
                vec![]
            } else {
                vec![text_run(rpr.as_ref(), line)]
            };
            set_text(p, runs, rev.as_deref_mut());
        } else {
            let Node::El(last) = &cell.children[p_idx[p_idx.len() - 1]] else {
                unreachable!("paragraph")
            };
            let rpr = base_rpr(last);
            let mut p = El::new("w:p");
            if let Some(ppr) = clean_ppr(last) {
                p.children.push(Node::El(ppr));
            }
            if !line.is_empty() {
                p.children.push(Node::El(text_run(rpr.as_ref(), line)));
            }
            if let Some(r) = rev.as_deref_mut() {
                r.insert_block(&mut p);
            }
            let at = cell
                .children
                .iter()
                .rposition(|n| matches!(n, Node::El(e) if e.local() == "p"))
                .map(|i| i + 1)
                .unwrap_or(cell.children.len());
            cell.children.insert(at, Node::El(p));
        }
    }
    // Extra paragraphs (a cell keeps at least one).
    for &ci in p_idx.iter().skip(lines.len().max(1)).rev() {
        match rev.as_deref_mut() {
            Some(r) => {
                if let Node::El(p) = &mut cell.children[ci] {
                    r.delete_block(p);
                }
            }
            None => {
                cell.children.remove(ci);
            }
        }
    }
}

pub fn set_cell(
    tbl: &mut El,
    row: usize,
    col: usize,
    text: &str,
    rev: Option<&mut Rev>,
) -> EResult<()> {
    let cell = cell_mut(tbl, row, col)?;
    set_cell_text(cell, text, rev);
    Ok(())
}

/// Writes a block of values from (`start_row`, `start_col`), 1-based, into existing cells.
pub fn set_cells(
    tbl: &mut El,
    rows: &[Vec<Value>],
    start_row: usize,
    start_col: usize,
    mut rev: Option<&mut Rev>,
) -> EResult<()> {
    let n = row_indices(tbl).len();
    if start_row == 0 || start_col == 0 {
        return Err("'start_row' and 'start_col' are 1-based".into());
    }
    if start_row + rows.len() - 1 > n {
        return Err(format!(
            "the table has {n} rows; add rows first with add_table_rows"
        ));
    }
    for (i, r) in rows.iter().enumerate() {
        for (j, v) in r.iter().enumerate() {
            set_cell(
                tbl,
                start_row + i,
                start_col + j,
                &cell_text(v),
                rev.as_deref_mut(),
            )?;
        }
    }
    Ok(())
}

/// A copy of `src` as an empty new row: row, cell and paragraph properties kept; bookmarks,
/// comment anchors, revisions and every paragraph but each cell's first removed. Returns
/// the row and, per cell, the run properties of its first text.
fn blank_row(src: &El) -> (El, Vec<Option<El>>) {
    let mut row = src.clone();
    let mut fmts = vec![];
    if let Some(trpr) = row.child_mut("trPr") {
        trpr.children.retain(
            |n| !matches!(n, Node::El(e) if matches!(e.local(), "ins" | "del" | "trPrChange")),
        );
    }
    for tc in row.els_mut().filter(|c| c.local() == "tc") {
        let mut fmt = None;
        let mut kids: Vec<Node> = vec![];
        for n in std::mem::take(&mut tc.children) {
            match n {
                Node::El(mut pr) if pr.local() == "tcPr" => {
                    pr.children.retain(|n| !matches!(n, Node::El(e) if matches!(e.local(), "cellIns" | "cellDel" | "cellMerge" | "tcPrChange")));
                    kids.push(Node::El(pr));
                }
                Node::El(p)
                    if p.local() == "p"
                        && !kids
                            .iter()
                            .any(|k| matches!(k, Node::El(e) if e.local() == "p")) =>
                {
                    fmt = base_rpr(&p);
                    let mut np = El {
                        name: p.name.clone(),
                        attrs: vec![],
                        children: vec![],
                    };
                    if let Some(ppr) = clean_ppr(&p) {
                        np.children.push(Node::El(ppr));
                    }
                    kids.push(Node::El(np));
                }
                _ => {}
            }
        }
        if !kids
            .iter()
            .any(|k| matches!(k, Node::El(e) if e.local() == "p"))
        {
            kids.push(Node::El(El::new("w:p")));
        }
        tc.children = kids;
        fmts.push(fmt);
    }
    (row, fmts)
}

/// Inserts `rows` after row `after` (1-based; 0 = at the top; None = at the end), each a
/// copy of row `copy_row` (default: the row `after`, else the last row).
pub fn add_rows(
    tbl: &mut El,
    rows: &[Vec<Value>],
    after: Option<usize>,
    copy_row: Option<usize>,
    mut rev: Option<&mut Rev>,
) -> EResult<()> {
    let idx = row_indices(tbl);
    let n = idx.len();
    if n == 0 {
        return Err("the table has no rows".into());
    }
    let after = after.unwrap_or(n);
    if after > n {
        return Err(format!(
            "row {after} does not exist (the table has {n} rows)"
        ));
    }
    let src = check_row(tbl, copy_row.unwrap_or(if after == 0 { 1 } else { after }))?;
    let Node::El(template) = &tbl.children[idx[src]] else {
        unreachable!("row")
    };
    let (template, fmts) = blank_row(template);
    let first = if after == 0 {
        idx[0]
    } else {
        idx[after - 1] + 1
    };
    for (at, vals) in (first..).zip(rows) {
        let mut row = template.clone();
        if vals.len() > fmts.len() {
            return Err(format!(
                "{} values for a row of {} cells",
                vals.len(),
                fmts.len()
            ));
        }
        for (k, tc) in row.els_mut().filter(|c| c.local() == "tc").enumerate() {
            let text = vals.get(k).map(cell_text).unwrap_or_default();
            let p_at = tc
                .children
                .iter()
                .position(|n| matches!(n, Node::El(e) if e.local() == "p"))
                .expect("cell paragraph");
            let Node::El(first) = tc.children[p_at].clone() else {
                unreachable!("paragraph")
            };
            let mut extra = vec![];
            for (li, line) in text.split('\n').enumerate() {
                let mut p = if li == 0 {
                    first.clone()
                } else {
                    El {
                        name: first.name.clone(),
                        attrs: vec![],
                        children: first
                            .els()
                            .filter(|e| e.local() == "pPr")
                            .cloned()
                            .map(Node::El)
                            .collect(),
                    }
                };
                if !line.is_empty() {
                    p.children.push(Node::El(text_run(fmts[k].as_ref(), line)));
                }
                extra.push(Node::El(p));
            }
            tc.children.splice(p_at..=p_at, extra);
        }
        if let Some(r) = rev.as_deref_mut() {
            r.insert_block(&mut row);
        }
        tbl.children.insert(at, Node::El(row));
    }
    Ok(())
}

pub fn delete_rows(
    tbl: &mut El,
    from: usize,
    count: usize,
    mut rev: Option<&mut Rev>,
) -> EResult<()> {
    let idx = row_indices(tbl);
    let f = check_row(tbl, from)?;
    if count == 0 || f + count > idx.len() {
        return Err(format!(
            "rows {from}–{} do not exist (the table has {} rows)",
            from + count.max(1) - 1,
            idx.len()
        ));
    }
    if count == idx.len() {
        return Err(
            "this would delete every row; delete the table with delete_blocks instead".into(),
        );
    }
    for &ci in idx[f..f + count].iter().rev() {
        match rev.as_deref_mut() {
            Some(r) => {
                if let Node::El(tr) = &mut tbl.children[ci] {
                    r.delete_block(tr);
                }
            }
            None => {
                tbl.children.remove(ci);
            }
        }
    }
    Ok(())
}
