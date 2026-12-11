//! DrawingML tables (`a:tbl` in a `p:graphicFrame`): fill cells keeping each cell's run
//! and paragraph properties, add rows by copying an existing row (height, cell borders and
//! fills), delete rows, and create a table in the deck's default table style.

use crate::verifier::xml::{El, Node};
use serde_json::Value;

use super::text::{set_paragraphs, ParaSpec};
use super::EResult;

/// GUID of the built-in table style used when the deck declares no default.
pub const DEFAULT_TABLE_STYLE: &str = "{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}";
/// Most cells a new table may have.
pub const MAX_CELLS: usize = 5_000;

/// Text of a JSON cell value (numbers as written, null as empty).
pub fn cell_str(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        other => other.to_string(),
    }
}

/// The `a:tbl` inside a table graphic frame; `None` when the frame holds no table.
pub fn tbl_mut(frame: &mut El) -> Option<&mut El> {
    let g = frame.child_mut("graphic")?.child_mut("graphicData")?;
    g.child_mut("tbl")
}

/// Read-only [`tbl_mut`].
pub fn tbl(frame: &El) -> Option<&El> {
    frame.child("graphic")?.child("graphicData")?.child("tbl")
}

fn row_idx(tbl: &El) -> Vec<usize> {
    tbl.children
        .iter()
        .enumerate()
        .filter(|(_, n)| matches!(n, Node::El(e) if e.local() == "tr"))
        .map(|(i, _)| i)
        .collect()
}

/// Number of grid columns (`a:tblGrid/a:gridCol`).
pub fn grid_cols(tbl: &El) -> usize {
    tbl.child("tblGrid")
        .map(|g| g.els().filter(|e| e.local() == "gridCol").count())
        .unwrap_or(0)
}

/// Cell texts, row by row.
pub fn texts(tbl: &El) -> Vec<Vec<String>> {
    tbl.els()
        .filter(|e| e.local() == "tr")
        .map(|r| {
            r.els()
                .filter(|c| c.local() == "tc")
                .map(|c| {
                    c.child("txBody")
                        .map(|t| super::text::paragraphs(t).join("\n"))
                        .unwrap_or_default()
                })
                .collect()
        })
        .collect()
}

fn set_cell(tc: &mut El, text: &str) {
    if tc.child("txBody").is_none() {
        let tx = El::new("a:txBody")
            .with_child(El::new("a:bodyPr"))
            .with_child(El::new("a:lstStyle"))
            .with_child(El::new("a:p"));
        tc.children.insert(0, Node::El(tx));
    }
    let tx = tc.child_mut("txBody").expect("txBody");
    let paras: Vec<ParaSpec> = text
        .split('\n')
        .map(|l| ParaSpec::Text(l.to_string()))
        .collect();
    set_paragraphs(tx, &paras);
}

/// Empties a cell's text, keeping its first paragraph and the first run's properties (text
/// written into the cell later takes them).
pub(crate) fn blank_cell(tc: &mut El) {
    let Some(tx) = tc.child_mut("txBody") else {
        return;
    };
    let mut first_p = true;
    tx.children.retain(|n| match n {
        Node::El(e) if e.local() == "p" => std::mem::replace(&mut first_p, false),
        _ => true,
    });
    let Some(p) = tx.child_mut("p") else {
        tx.children.push(Node::El(El::new("a:p")));
        return;
    };
    let mut first_r = true;
    p.children.retain(|n| match n {
        Node::El(e) if e.local() == "r" => std::mem::replace(&mut first_r, false),
        Node::El(e) => matches!(e.local(), "pPr" | "endParaRPr"),
        _ => false,
    });
    if let Some(t) = p.child_mut("r").and_then(|r| r.child_mut("t")) {
        t.set_text("");
    }
}

fn template_row(tbl: &El, copy_row: Option<usize>) -> EResult<El> {
    let rows = row_idx(tbl);
    let i = match copy_row {
        Some(r) => *rows.get(r).ok_or_else(|| {
            format!(
                "copy_row {} does not exist (the table has {} rows)",
                r + 1,
                rows.len()
            )
        })?,
        None => *rows.last().ok_or("the table has no rows")?,
    };
    match &tbl.children[i] {
        Node::El(e) => Ok(e.clone()),
        _ => Err("bad table row".into()),
    }
}

fn check_width(tbl: &El, start_col: usize, row: &[Value]) -> EResult<()> {
    let cols = grid_cols(tbl);
    if start_col + row.len() > cols {
        return Err(format!(
            "the table has {cols} columns; {} values starting at column {} do not fit",
            row.len(),
            start_col + 1
        ));
    }
    Ok(())
}

fn fill_row(tr: &mut El, start_col: usize, values: &[Value]) {
    for (k, tc) in tr
        .els_mut()
        .filter(|e| e.local() == "tc")
        .skip(start_col)
        .enumerate()
    {
        if let Some(v) = values.get(k) {
            set_cell(tc, &cell_str(v));
        }
    }
}

/// Writes `rows` from (0-based) `start_row`/`start_col`; rows past the end are added as
/// copies of `copy_row` (default: the last row).
pub fn fill(
    tbl: &mut El,
    start_row: usize,
    start_col: usize,
    rows: &[Vec<Value>],
    copy_row: Option<usize>,
) -> EResult<usize> {
    let mut added = 0;
    for (k, values) in rows.iter().enumerate() {
        check_width(tbl, start_col, values)?;
        let r = start_row + k;
        let idx = row_idx(tbl);
        if r >= idx.len() {
            let mut tr = template_row(tbl, copy_row)?;
            fill_row(&mut tr, 0, &vec![Value::Null; grid_cols(tbl)]);
            let at = row_idx(tbl)
                .last()
                .map(|i| i + 1)
                .unwrap_or(tbl.children.len());
            tbl.children.insert(at, Node::El(tr));
            added += 1;
        }
        let i = row_idx(tbl)[r];
        if let Node::El(tr) = &mut tbl.children[i] {
            fill_row(tr, start_col, values);
        }
    }
    Ok(added)
}

/// Inserts copies of a row after (0-based) row `after` (`None` = at the end), keeping merged
/// cells consistent ([`super::table_grid::insert_rows_at`]).
pub fn insert_rows(
    tbl: &mut El,
    after: Option<usize>,
    rows: &[Vec<Value>],
    copy_row: Option<usize>,
) -> EResult<()> {
    let n = row_idx(tbl).len();
    let at = match after {
        Some(a) if a < n => a + 1,
        Some(a) => {
            return Err(format!(
                "row {} does not exist (the table has {n} rows)",
                a + 1
            ))
        }
        None => n,
    };
    for values in rows {
        check_width(tbl, 0, values)?;
    }
    super::table_grid::insert_rows_at(tbl, at, rows.len(), copy_row.or(after))?;
    let idx = row_idx(tbl);
    for (k, values) in rows.iter().enumerate() {
        if let Node::El(tr) = &mut tbl.children[idx[at + k]] {
            fill_row(tr, 0, values);
        }
    }
    Ok(())
}

/// Deletes `count` rows from 0-based row `from`; refuses to delete every row. Merged cells
/// stay consistent ([`super::table_grid::delete_rows`]).
pub fn delete_rows(tbl: &mut El, from: usize, count: usize) -> EResult<()> {
    super::table_grid::delete_rows(tbl, from, count)
}

/// Sets the frame height to the sum of the row heights (PowerPoint lays rows out from it).
pub fn fit_frame(frame: &mut El) {
    let Some(t) = tbl(frame) else { return };
    let h: i64 = t
        .els()
        .filter(|e| e.local() == "tr")
        .filter_map(|r| r.get("h").and_then(|v| v.parse::<i64>().ok()))
        .sum();
    if h <= 0 {
        return;
    }
    if let Some(ext) = frame.child_mut("xfrm").and_then(|x| x.child_mut("ext")) {
        ext.set("cy", &h.to_string());
    }
}

/// A new table frame. The first row is the header row of the table style.
pub fn new_frame(
    id: u32,
    geom: (i64, i64, i64, i64),
    rows: &[Vec<Value>],
    style_id: &str,
) -> EResult<El> {
    let ncols = rows.iter().map(|r| r.len()).max().unwrap_or(0);
    if rows.is_empty() || ncols == 0 {
        return Err("a table needs at least one row and one column".into());
    }
    if rows.len() * ncols > MAX_CELLS {
        return Err(format!("tables are limited to {MAX_CELLS} cells"));
    }
    let (x, y, cx, cy) = geom;
    let col_w = (cx / ncols as i64).max(91_440);
    let row_h = (cy / rows.len() as i64).clamp(274_320, 731_520);
    let mut grid = El::new("a:tblGrid");
    for _ in 0..ncols {
        grid.children.push(Node::El(
            El::new("a:gridCol").with_attr("w", &col_w.to_string()),
        ));
    }
    let mut tbl = El::new("a:tbl")
        .with_child(
            El::new("a:tblPr")
                .with_attr("firstRow", "1")
                .with_attr("bandRow", "1")
                .with_child(El::new("a:tableStyleId").with_text(style_id)),
        )
        .with_child(grid);
    for r in rows {
        let mut tr = El::new("a:tr").with_attr("h", &row_h.to_string());
        for c in 0..ncols {
            let mut tc = El::new("a:tc");
            set_cell(&mut tc, &r.get(c).map(cell_str).unwrap_or_default());
            tc.children.push(Node::El(El::new("a:tcPr")));
            tr.children.push(Node::El(tc));
        }
        tbl.children.push(Node::El(tr));
    }
    let frame = El::new("p:graphicFrame")
        .with_child(
            El::new("p:nvGraphicFramePr")
                .with_child(
                    El::new("p:cNvPr")
                        .with_attr("id", &id.to_string())
                        .with_attr("name", &format!("Table {}", id - 1)),
                )
                .with_child(
                    El::new("p:cNvGraphicFramePr")
                        .with_child(El::new("a:graphicFrameLocks").with_attr("noGrp", "1")),
                )
                .with_child(El::new("p:nvPr")),
        )
        .with_child(
            El::new("p:xfrm")
                .with_child(
                    El::new("a:off")
                        .with_attr("x", &x.to_string())
                        .with_attr("y", &y.to_string()),
                )
                .with_child(
                    El::new("a:ext")
                        .with_attr("cx", &(col_w * ncols as i64).to_string())
                        .with_attr("cy", &(row_h * rows.len() as i64).to_string()),
                ),
        )
        .with_child(
            El::new("a:graphic").with_child(
                El::new("a:graphicData")
                    .with_attr(
                        "uri",
                        "http://schemas.openxmlformats.org/drawingml/2006/table",
                    )
                    .with_child(tbl),
            ),
        );
    Ok(frame)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn vals(v: Value) -> Vec<Vec<Value>> {
        serde_json::from_value(v).unwrap()
    }

    #[test]
    fn new_table_fill_and_rows() {
        let mut f = new_frame(
            4,
            (0, 0, 9_000_000, 2_000_000),
            &vals(json!([["A", "B"], ["1", 2]])),
            DEFAULT_TABLE_STYLE,
        )
        .unwrap();
        let t = tbl_mut(&mut f).unwrap();
        assert_eq!(texts(t), vec![vec!["A", "B"], vec!["1", "2"]]);
        fill(
            t,
            1,
            0,
            &vals(json!([["x", "y"], ["Hà Nội", "東京"]])),
            None,
        )
        .unwrap();
        assert_eq!(texts(t).len(), 3);
        insert_rows(t, Some(0), &vals(json!([["h2"]])), None).unwrap();
        assert_eq!(texts(t)[1], vec!["h2", ""]);
        delete_rows(t, 1, 1).unwrap();
        assert_eq!(texts(t)[2], vec!["Hà Nội", "東京"]);
        assert!(fill(t, 0, 1, &vals(json!([["a", "b"]])), None).is_err());
        assert!(delete_rows(t, 0, 3).is_err());
    }
}
