//! Tables (`a:tbl` in a graphic frame): the column grid, row heights grown to their text,
//! merged cells (`gridSpan`, `rowSpan`, `hMerge`, `vMerge`), cell margins and anchoring, cell
//! fills and borders, and table styles.
//!
//! A table style (`ppt/tableStyles.xml`, or the built-in "Medium Style 2 – Accent 1" that
//! PowerPoint and the deck writer use by default and do not always store) gives each part of
//! the table (whole table, banded rows and columns, first and last row and column) a fill,
//! borders, and bold and colour for its text; the cell's own properties override them.

use std::collections::HashMap;

use crate::verifier::xml::{parse, El};

use super::fill::{fill_el, paint_fill, read_fill, style_fill, Fill, LineSpec};
use super::style::{emu_attr, Anchor, BodyProps, Levels, RunProps};
use super::text::{LaidText, TextCtx};
use crate::display::{DisplayListBuilder, Path, Rect};
use crate::text::TextError;

/// Built-in "Medium Style 2 – Accent 1" (`{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}`), the
/// default table style of PowerPoint.
const MEDIUM_2_ACCENT_1: &str = r#"<a:tblStyle xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" styleId="{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}" styleName="Medium Style 2 - Accent 1"><a:wholeTbl><a:tcTxStyle><a:fontRef idx="minor"><a:prstClr val="black"/></a:fontRef><a:schemeClr val="dk1"/></a:tcTxStyle><a:tcStyle><a:tcBdr><a:left><a:ln w="12700" cmpd="sng"><a:solidFill><a:schemeClr val="lt1"/></a:solidFill></a:ln></a:left><a:right><a:ln w="12700" cmpd="sng"><a:solidFill><a:schemeClr val="lt1"/></a:solidFill></a:ln></a:right><a:top><a:ln w="12700" cmpd="sng"><a:solidFill><a:schemeClr val="lt1"/></a:solidFill></a:ln></a:top><a:bottom><a:ln w="12700" cmpd="sng"><a:solidFill><a:schemeClr val="lt1"/></a:solidFill></a:ln></a:bottom><a:insideH><a:ln w="12700" cmpd="sng"><a:solidFill><a:schemeClr val="lt1"/></a:solidFill></a:ln></a:insideH><a:insideV><a:ln w="12700" cmpd="sng"><a:solidFill><a:schemeClr val="lt1"/></a:solidFill></a:ln></a:insideV></a:tcBdr><a:fill><a:solidFill><a:schemeClr val="accent1"><a:tint val="20000"/></a:schemeClr></a:solidFill></a:fill></a:tcStyle></a:wholeTbl><a:band1H><a:tcStyle><a:tcBdr/><a:fill><a:solidFill><a:schemeClr val="accent1"><a:tint val="40000"/></a:schemeClr></a:solidFill></a:fill></a:tcStyle></a:band1H><a:band1V><a:tcStyle><a:tcBdr/><a:fill><a:solidFill><a:schemeClr val="accent1"><a:tint val="40000"/></a:schemeClr></a:solidFill></a:fill></a:tcStyle></a:band1V><a:lastCol><a:tcTxStyle b="on"><a:fontRef idx="minor"><a:prstClr val="black"/></a:fontRef><a:schemeClr val="lt1"/></a:tcTxStyle><a:tcStyle><a:tcBdr/><a:fill><a:solidFill><a:schemeClr val="accent1"/></a:solidFill></a:fill></a:tcStyle></a:lastCol><a:firstCol><a:tcTxStyle b="on"><a:fontRef idx="minor"><a:prstClr val="black"/></a:fontRef><a:schemeClr val="lt1"/></a:tcTxStyle><a:tcStyle><a:tcBdr/><a:fill><a:solidFill><a:schemeClr val="accent1"/></a:solidFill></a:fill></a:tcStyle></a:firstCol><a:lastRow><a:tcTxStyle b="on"><a:fontRef idx="minor"><a:prstClr val="black"/></a:fontRef><a:schemeClr val="lt1"/></a:tcTxStyle><a:tcStyle><a:tcBdr><a:top><a:ln w="38100" cmpd="sng"><a:solidFill><a:schemeClr val="lt1"/></a:solidFill></a:ln></a:top></a:tcBdr><a:fill><a:solidFill><a:schemeClr val="accent1"/></a:solidFill></a:fill></a:tcStyle></a:lastRow><a:firstRow><a:tcTxStyle b="on"><a:fontRef idx="minor"><a:prstClr val="black"/></a:fontRef><a:schemeClr val="lt1"/></a:tcTxStyle><a:tcStyle><a:tcBdr><a:bottom><a:ln w="38100" cmpd="sng"><a:solidFill><a:schemeClr val="lt1"/></a:solidFill></a:ln></a:bottom></a:tcBdr><a:fill><a:solidFill><a:schemeClr val="accent1"/></a:solidFill></a:fill></a:tcStyle></a:firstRow></a:tblStyle>"#;

/// The table styles of a deck by style id.
#[derive(Clone, Debug, Default)]
pub(crate) struct TableStyles(HashMap<String, El>);

impl TableStyles {
    /// The styles of `ppt/tableStyles.xml` (its root, if the part exists) plus the built-in
    /// default style.
    pub fn read(root: Option<&El>) -> TableStyles {
        let mut map = HashMap::new();
        if let Ok(d) = parse(MEDIUM_2_ACCENT_1.as_bytes()) {
            if let Some(id) = d.root.get("styleId") {
                map.insert(id.to_string(), d.root.clone());
            }
        }
        if let Some(r) = root {
            for s in r.els().filter(|e| e.local() == "tblStyle") {
                if let Some(id) = s.get("styleId") {
                    map.insert(id.to_string(), s.clone());
                }
            }
        }
        TableStyles(map)
    }
}

/// A cell region of the table: first and last row, first and last column (inclusive).
type Region = (usize, usize, usize, usize);

struct Cell<'a> {
    tc: &'a El,
    row: usize,
    col: usize,
    rows: usize,
    cols: usize,
}

fn flag(tbl_pr: Option<&El>, k: &str) -> bool {
    tbl_pr
        .and_then(|p| p.get(k))
        .is_some_and(|v| v == "1" || v == "true")
}

/// The style parts that apply to a cell, with their regions, in increasing priority.
fn parts_for<'s>(
    style: Option<&'s El>,
    tbl_pr: Option<&El>,
    c: &Cell<'_>,
    nr: usize,
    nc: usize,
) -> Vec<(&'s El, Region)> {
    let Some(style) = style else { return vec![] };
    let first_row = flag(tbl_pr, "firstRow");
    let first_col = flag(tbl_pr, "firstCol");
    let last_row = flag(tbl_pr, "lastRow");
    let last_col = flag(tbl_pr, "lastCol");
    let mut out = Vec::new();
    let mut push = |name: &str, region: Region| {
        if let Some(p) = style.child(name) {
            out.push((p, region));
        }
    };
    push("wholeTbl", (0, nr - 1, 0, nc - 1));
    let body_row0 = usize::from(first_row);
    let is_header = first_row && c.row == 0;
    let is_footer = last_row && c.row + c.rows == nr && nr > 1;
    if flag(tbl_pr, "bandCol") {
        let col0 = usize::from(first_col);
        if c.col >= col0 {
            let band = if (c.col - col0).is_multiple_of(2) {
                "band1V"
            } else {
                "band2V"
            };
            push(band, (0, nr - 1, c.col, c.col));
        }
    }
    if flag(tbl_pr, "bandRow") && !is_header && !is_footer && c.row >= body_row0 {
        let band = if (c.row - body_row0).is_multiple_of(2) {
            "band1H"
        } else {
            "band2H"
        };
        push(band, (c.row, c.row, 0, nc - 1));
    }
    if last_col && c.col + c.cols == nc {
        push("lastCol", (0, nr - 1, nc - 1, nc - 1));
    }
    if first_col && c.col == 0 {
        push("firstCol", (0, nr - 1, 0, 0));
    }
    if is_footer {
        push("lastRow", (nr - 1, nr - 1, 0, nc - 1));
    }
    if is_header {
        push("firstRow", (0, 0, 0, nc - 1));
    }
    out
}

/// A cell's laid-out text with its `(row, column)` and its box.
pub(crate) type CellText = ((u32, u32), Rect, LaidText);

/// Lays out and paints a table in `frame` (the graphic frame's box). Returns each cell's text
/// with its `(row, column)` (the `a:tr` / `a:tc` index) and its box.
pub(crate) fn paint_table(
    b: &mut DisplayListBuilder,
    ctx: &TextCtx<'_, '_>,
    tbl: &El,
    frame: Rect,
    base: &Levels,
    styles: &TableStyles,
) -> Result<Vec<CellText>, TextError> {
    let cols: Vec<f32> = tbl
        .child("tblGrid")
        .map(|g| g.els().filter_map(|c| emu_attr(c, "w")).collect())
        .unwrap_or_default();
    let rows: Vec<&El> = tbl.els().filter(|e| e.local() == "tr").collect();
    if cols.is_empty() || rows.is_empty() {
        return Ok(vec![]);
    }
    let (nr, nc) = (rows.len(), cols.len());
    let tbl_pr = tbl.child("tblPr");
    let style = tbl_pr
        .and_then(|p| p.child("tableStyleId"))
        .map(|s| s.text())
        .and_then(|id| styles.0.get(id.trim()));

    // The cells that start a merge (or stand alone).
    let mut cells = Vec::new();
    for (r, tr) in rows.iter().enumerate() {
        for (c, tc) in tr.els().filter(|e| e.local() == "tc").take(nc).enumerate() {
            let span = |k: &str| {
                tc.get(k)
                    .and_then(|v| v.parse::<usize>().ok())
                    .unwrap_or(1)
                    .max(1)
            };
            let merged = tc.get("hMerge").is_some_and(|v| v == "1")
                || tc.get("vMerge").is_some_and(|v| v == "1");
            if !merged {
                cells.push(Cell {
                    tc,
                    row: r,
                    col: c,
                    rows: span("rowSpan").min(nr - r),
                    cols: span("gridSpan").min(nc - c),
                });
            }
        }
    }

    let col_x: Vec<f32> = std::iter::once(0.0)
        .chain(cols.iter().scan(0.0, |acc, w| {
            *acc += w;
            Some(*acc)
        }))
        .collect();
    let cell_body = |tc: &El| -> BodyProps {
        let pr = tc.child("tcPr");
        let m = |k: &str, d: f32| pr.and_then(|p| emu_attr(p, k)).unwrap_or(d);
        BodyProps {
            insets: [
                Some(m("marL", 7.2)),
                Some(m("marT", 3.6)),
                Some(m("marR", 7.2)),
                Some(m("marB", 3.6)),
            ],
            anchor: Some(match pr.and_then(|p| p.get("anchor")) {
                Some("ctr") => Anchor::Middle,
                Some("b") => Anchor::Bottom,
                _ => Anchor::Top,
            }),
            wrap: Some(true),
            autofit: None,
            vert_overflow: None,
            horz_overflow: None,
            vert: pr
                .and_then(|p| p.get("vert"))
                .filter(|v| *v != "horz")
                .map(String::from),
        }
    };
    let cell_levels = |c: &Cell<'_>| -> Levels {
        let mut lv = base.clone();
        let mut run = RunProps::default();
        for (part, _) in parts_for(style, tbl_pr, c, nr, nc) {
            if let Some(tx) = part.child("tcTxStyle") {
                if let Some(v) = tx.get("b") {
                    run.bold = Some(v == "on");
                }
                if let Some(v) = tx.get("i") {
                    run.italic = Some(v == "on");
                }
                if let Some(col) = tx.els().find(|e| super::theme::is_color(e)) {
                    run.color = Some(col.clone());
                } else if let Some(col) = tx.child("fontRef").and_then(|f| f.els().next()) {
                    run.color = Some(col.clone());
                }
            }
        }
        for l in lv.0.iter_mut() {
            l.def_run.merge(&run);
        }
        lv.merge_el(c.tc.child("txBody").and_then(|t| t.child("lstStyle")));
        lv
    };

    // Row heights: as stored, grown to the text of the cells that span one row.
    let mut heights: Vec<f32> = rows
        .iter()
        .map(|r| emu_attr(r, "h").unwrap_or(0.0))
        .collect();
    for c in cells.iter().filter(|c| c.rows == 1) {
        if let Some(tx) = c.tc.child("txBody") {
            let w = col_x[c.col + c.cols] - col_x[c.col];
            let h = ctx.height(tx, &cell_levels(c), &cell_body(c.tc), w)?;
            heights[c.row] = heights[c.row].max(h);
        }
    }
    let row_y: Vec<f32> = std::iter::once(0.0)
        .chain(heights.iter().scan(0.0, |acc, h| {
            *acc += h;
            Some(*acc)
        }))
        .collect();
    let rect_of = |c: &Cell<'_>| {
        Rect::new(
            frame.x + col_x[c.col],
            frame.y + row_y[c.row],
            col_x[c.col + c.cols] - col_x[c.col],
            row_y[c.row + c.rows] - row_y[c.row],
        )
    };

    let colors = ctx.colors;
    // Fills, then text, then borders on top.
    let mut texts = Vec::new();
    for c in &cells {
        let r = rect_of(c);
        let parts = parts_for(style, tbl_pr, c, nr, nc);
        let mut fill = Fill::None;
        for (part, _) in &parts {
            if let Some(ts) = part.child("tcStyle") {
                if let Some(f) = ts
                    .child("fill")
                    .and_then(fill_el)
                    .and_then(|f| read_fill(f, colors))
                {
                    fill = f;
                } else if let Some(f) = ts.child("fillRef").and_then(|f| style_fill(f, colors)) {
                    fill = f;
                }
            }
        }
        if let Some(f) =
            c.tc.child("tcPr")
                .and_then(fill_el)
                .and_then(|f| read_fill(f, colors))
        {
            fill = f;
        }
        paint_fill(b, &Path::rect(r), r, &fill, None);
    }
    for c in &cells {
        if let Some(tx) = c.tc.child("txBody") {
            let r = rect_of(c);
            b.push_clip_rect(r);
            let laid = ctx.paint(b, tx, &cell_levels(c), &cell_body(c.tc), r)?;
            texts.push(((c.row as u32, c.col as u32), r, laid));
            b.pop();
        }
    }
    for c in &cells {
        let r = rect_of(c);
        let (r0, r1, c0, c1) = (c.row, c.row + c.rows - 1, c.col, c.col + c.cols - 1);
        let mut edges: [LineSpec; 4] = Default::default();
        for (part, (pr0, pr1, pc0, pc1)) in parts_for(style, tbl_pr, c, nr, nc) {
            let Some(bdr) = part.child("tcStyle").and_then(|s| s.child("tcBdr")) else {
                continue;
            };
            let names = [
                if c0 == pc0 { "left" } else { "insideV" },
                if r0 == pr0 { "top" } else { "insideH" },
                if c1 == pc1 { "right" } else { "insideV" },
                if r1 == pr1 { "bottom" } else { "insideH" },
            ];
            for (e, name) in edges.iter_mut().zip(names) {
                if let Some(side) = bdr.child(name) {
                    if let Some(ln) = side.child("ln") {
                        e.merge(&LineSpec::read(ln, colors));
                    } else if let Some(s) = side
                        .child("lnRef")
                        .and_then(|l| LineSpec::style_ref(l, colors))
                    {
                        e.merge(&s);
                    }
                }
            }
        }
        if let Some(pr) = c.tc.child("tcPr") {
            for (e, name) in edges.iter_mut().zip(["lnL", "lnT", "lnR", "lnB"]) {
                if let Some(ln) = pr.child(name) {
                    e.merge(&LineSpec::read(ln, colors));
                }
            }
        }
        let pts = [
            ((r.x, r.y), (r.x, r.bottom())),
            ((r.x, r.y), (r.right(), r.y)),
            ((r.right(), r.y), (r.right(), r.bottom())),
            ((r.x, r.bottom()), (r.right(), r.bottom())),
        ];
        for (e, (p0, p1)) in edges.iter().zip(pts) {
            if let Some((stroke, color)) = e.finish() {
                b.stroke_path(
                    Path::new().move_to(p0.0, p0.1).line_to(p1.0, p1.1),
                    stroke,
                    color,
                );
            }
        }
    }
    Ok(texts)
}
