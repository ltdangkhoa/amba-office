//! New tables from the Word page view (W3 of M122): "Bảng" inserts an empty rows × columns
//! table at the caret, and pasting a spreadsheet range (HTML `<table>` or TSV) inserts a table
//! with the cell texts and their formatting.
//!
//! Placement (same rules as pictures, [`super::owner_image`]): in the middle of a paragraph the
//! paragraph is split and the table goes between the halves; at the start of a paragraph (or in
//! an empty one) the table goes before it; at the end it goes after it. Two tables are never
//! adjacent (Word would join them) and the table is never the last block of the body or story:
//! an empty paragraph is added where needed. The table takes the document's `TableGrid` style
//! when it has one, else single borders; the columns share the text width of the last section
//! (pasted columns in proportion to the source widths). Pasted cells carry bold, italic,
//! underline, font colour, fill, horizontal alignment, and merges (`w:gridSpan`, `w:vMerge`).
//!
//! A caret inside a table cell or a text box is refused: no nested tables. Every other part of
//! the file stays byte for byte as it was.

use crate::verifier::xml::{El, Node};
use serde::Deserialize;

use super::build::text_width;
use super::para_edit::{boundaries, inspect, paragraph_path, LayoutText, ParaError, ParaRefusal};
use super::para_split::at_mut;
use super::target::ParaScope;
use super::text::text_run;
use super::Document;
use crate::edit_docx::DocEdited;

/// Most rows a table takes (insert and paste).
pub const MAX_ROWS: usize = 500;
/// Most columns a Word table has.
pub const MAX_COLS: usize = 63;
/// Narrowest column (twips).
const MIN_COL: i64 = 240;

/// One pasted cell.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PasteCell {
    /// The text; `\n` starts a new paragraph.
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    /// Font colour, `RRGGBB` (a leading `#` is dropped).
    pub color: Option<String>,
    /// Fill colour, `RRGGBB`.
    pub fill: Option<String>,
    /// `left`, `center`, `right` or `justify`.
    pub align: Option<String>,
    /// Columns the cell spans (0 reads as 1).
    pub col_span: u32,
    /// Rows the cell spans (0 reads as 1).
    pub row_span: u32,
}

/// A pasted range: the source rows (cells in order, merges as spans) and the relative column widths.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PastedTable {
    pub rows: Vec<Vec<PasteCell>>,
    pub col_widths: Vec<f64>,
}

/// An inserted table: the package and the layout index of the paragraph in its first cell
/// (where the caret goes).
pub struct TableInserted {
    pub edited: DocEdited,
    pub caret_paragraph: u32,
}

/// One grid slot of a row after the spans are laid out.
pub(super) enum Slot<'a> {
    Cell {
        cell: &'a PasteCell,
        span: usize,
        restart: bool,
    },
    /// The lower part of a cell spanning rows.
    Down {
        span: usize,
    },
    Empty,
}

fn clamp1(n: u32) -> usize {
    n.max(1) as usize
}

/// The rows laid out on a rectangular grid, and its column count.
pub(super) fn grid(table: &PastedTable) -> Result<(usize, Vec<Vec<Slot<'_>>>), ParaError> {
    let fail = |m: &str| ParaError::Failed(m.into());
    if table.rows.is_empty() || table.rows.iter().all(|r| r.is_empty()) {
        return Err(fail("a table needs at least one cell"));
    }
    if table.rows.len() > MAX_ROWS {
        return Err(fail(&format!("a pasted table has at most {MAX_ROWS} rows")));
    }
    // (column, rows still to cover, span) of cells reaching into the rows below.
    let mut pending: Vec<(usize, usize, usize)> = Vec::new();
    let mut out: Vec<Vec<Slot>> = Vec::new();
    for (ri, row) in table.rows.iter().enumerate() {
        let mut slots: Vec<Slot> = Vec::new();
        let mut col = 0usize;
        let mut src = row.iter();
        loop {
            while carried(&mut slots, &mut col, &mut pending) {}
            let Some(cell) = src.next() else { break };
            let span = clamp1(cell.col_span);
            let rows_left = table.rows.len() - ri;
            let down = clamp1(cell.row_span).min(rows_left);
            slots.push(Slot::Cell {
                cell,
                span,
                restart: down > 1,
            });
            if down > 1 {
                pending.push((col, down - 1, span));
            }
            col += span;
        }
        // Cells from above that reach past the last source cell, with empty slots in the gaps.
        let reach = pending
            .iter()
            .filter(|p| p.1 > 0)
            .map(|p| p.0 + p.2)
            .max()
            .unwrap_or(0);
        while col < reach {
            if !carried(&mut slots, &mut col, &mut pending) {
                slots.push(Slot::Empty);
                col += 1;
            }
        }
        out.push(slots);
        pending.retain(|p| p.1 > 0);
    }
    let width = |slots: &Vec<Slot>| {
        slots
            .iter()
            .map(|s| match s {
                Slot::Cell { span, .. } | Slot::Down { span } => *span,
                Slot::Empty => 1,
            })
            .sum::<usize>()
    };
    let cols = out.iter().map(width).max().unwrap_or(0);
    if cols == 0 {
        return Err(fail("a table needs at least one cell"));
    }
    if cols > MAX_COLS {
        return Err(fail(&format!(
            "a Word table has at most {MAX_COLS} columns"
        )));
    }
    for slots in &mut out {
        let have = width(slots);
        slots.extend((have..cols).map(|_| Slot::Empty));
    }
    Ok((cols, out))
}

/// Takes the pending cell reaching into the row at `col`, if any, as a continuation slot.
fn carried(slots: &mut Vec<Slot>, col: &mut usize, pending: &mut [(usize, usize, usize)]) -> bool {
    if let Some(p) = pending.iter_mut().find(|p| p.0 == *col && p.1 > 0) {
        slots.push(Slot::Down { span: p.2 });
        p.1 -= 1;
        *col += p.2;
        true
    } else {
        false
    }
}

/// `RRGGBB` from `#rrggbb` / `rrggbb`, else none.
pub(super) fn hex(v: &Option<String>) -> Option<String> {
    let s = v.as_deref()?.trim().trim_start_matches('#');
    (s.len() == 6 && s.chars().all(|c| c.is_ascii_hexdigit())).then(|| s.to_ascii_uppercase())
}

/// Run property order of the schema (`w:rPr`).
const RPR_ORDER: [&str; 30] = [
    "rStyle",
    "rFonts",
    "b",
    "bCs",
    "i",
    "iCs",
    "caps",
    "smallCaps",
    "strike",
    "dstrike",
    "outline",
    "shadow",
    "emboss",
    "imprint",
    "noProof",
    "snapToGrid",
    "vanish",
    "webHidden",
    "color",
    "spacing",
    "w",
    "kern",
    "position",
    "sz",
    "szCs",
    "highlight",
    "u",
    "effect",
    "bdr",
    "shd",
];

fn cell_paragraphs(cell: Option<&PasteCell>) -> Vec<El> {
    cell_paragraphs_on(cell, None)
}

/// The paragraphs of a pasted cell; `base` is the run formatting to keep (font, size) under the
/// cell's own bold, italic, underline and colour, which replace the base's.
pub(super) fn cell_paragraphs_on(cell: Option<&PasteCell>, base: Option<&El>) -> Vec<El> {
    let Some(c) = cell else {
        return vec![El::new("w:p")];
    };
    let jc = match c.align.as_deref() {
        Some("left") => Some("left"),
        Some("center") => Some("center"),
        Some("right") => Some("right"),
        Some("justify") => Some("both"),
        _ => None,
    };
    let mut rpr = base.cloned().unwrap_or_else(|| El::new("w:rPr"));
    let mut put = |local: &str, el: Option<El>| {
        super::table_edit::ordered_set(&mut rpr, &RPR_ORDER, local, el)
    };
    put("b", c.bold.then(|| El::new("w:b")));
    put("i", c.italic.then(|| El::new("w:i")));
    put(
        "color",
        hex(&c.color).map(|col| El::new("w:color").with_attr("w:val", &col)),
    );
    put(
        "u",
        c.underline
            .then(|| El::new("w:u").with_attr("w:val", "single")),
    );
    let text = c.text.replace("\r\n", "\n").replace('\r', "\n");
    text.split('\n')
        .map(|line| {
            let mut p = El::new("w:p");
            if let Some(j) = jc {
                p.children.push(Node::El(
                    El::new("w:pPr").with_child(El::new("w:jc").with_attr("w:val", j)),
                ));
            }
            if !line.is_empty() {
                p.children.push(Node::El(text_run(Some(&rpr), line)));
            }
            p
        })
        .collect()
}

/// Column widths (twips) summing to `total`: in proportion to `weights` when they fit, else even.
fn widths(cols: usize, weights: &[f64], total: i64) -> Vec<i64> {
    let ok = weights.len() == cols && weights.iter().all(|w| w.is_finite() && *w > 0.0);
    let sum: f64 = weights.iter().sum();
    (0..cols)
        .map(|i| {
            let share = if ok {
                weights[i] / sum
            } else {
                1.0 / cols as f64
            };
            ((total as f64 * share).round() as i64).max(MIN_COL)
        })
        .collect()
}

/// The `w:tbl` for `table`; `style` is the table style id when the document has one.
pub fn build_table(table: &PastedTable, style: Option<&str>, text_w: i64) -> Result<El, ParaError> {
    let (cols, rows) = grid(table)?;
    let w = widths(cols, &table.col_widths, text_w);
    let total: i64 = w.iter().sum();
    let mut pr = El::new("w:tblPr");
    if let Some(s) = style {
        pr.children
            .push(Node::El(El::new("w:tblStyle").with_attr("w:val", s)));
    }
    pr.children.push(Node::El(
        El::new("w:tblW")
            .with_attr("w:w", &total.to_string())
            .with_attr("w:type", "dxa"),
    ));
    if style.is_none() {
        let mut b = El::new("w:tblBorders");
        for side in ["top", "left", "bottom", "right", "insideH", "insideV"] {
            b.children.push(Node::El(
                El::new(&format!("w:{side}"))
                    .with_attr("w:val", "single")
                    .with_attr("w:sz", "4")
                    .with_attr("w:space", "0")
                    .with_attr("w:color", "auto"),
            ));
        }
        pr.children.push(Node::El(b));
    }
    pr.children.push(Node::El(
        El::new("w:tblLook")
            .with_attr("w:val", "04A0")
            .with_attr("w:firstRow", "1")
            .with_attr("w:lastRow", "0")
            .with_attr("w:firstColumn", "1")
            .with_attr("w:lastColumn", "0")
            .with_attr("w:noHBand", "0")
            .with_attr("w:noVBand", "1"),
    ));
    let mut tgrid = El::new("w:tblGrid");
    for c in &w {
        tgrid.children.push(Node::El(
            El::new("w:gridCol").with_attr("w:w", &c.to_string()),
        ));
    }
    let mut tbl = El::new("w:tbl").with_child(pr).with_child(tgrid);
    for slots in &rows {
        let mut tr = El::new("w:tr");
        let mut col = 0usize;
        for slot in slots {
            let span = match slot {
                Slot::Cell { span, .. } | Slot::Down { span } => *span,
                Slot::Empty => 1,
            };
            let cw: i64 = w[col..col + span].iter().sum();
            col += span;
            let mut tcpr = El::new("w:tcPr").with_child(
                El::new("w:tcW")
                    .with_attr("w:w", &cw.to_string())
                    .with_attr("w:type", "dxa"),
            );
            if span > 1 {
                tcpr.children.push(Node::El(
                    El::new("w:gridSpan").with_attr("w:val", &span.to_string()),
                ));
            }
            let paras = match slot {
                Slot::Cell { cell, restart, .. } => {
                    if *restart {
                        tcpr.children
                            .push(Node::El(El::new("w:vMerge").with_attr("w:val", "restart")));
                    }
                    if let Some(f) = hex(&cell.fill) {
                        tcpr.children.push(Node::El(
                            El::new("w:shd")
                                .with_attr("w:val", "clear")
                                .with_attr("w:color", "auto")
                                .with_attr("w:fill", &f),
                        ));
                    }
                    cell_paragraphs(Some(cell))
                }
                Slot::Down { .. } => {
                    tcpr.children.push(Node::El(El::new("w:vMerge")));
                    cell_paragraphs(None)
                }
                Slot::Empty => cell_paragraphs(None),
            };
            let mut tc = El::new("w:tc").with_child(tcpr);
            tc.children.extend(paras.into_iter().map(Node::El));
            tr.children.push(Node::El(tc));
        }
        tbl.children.push(Node::El(tr));
    }
    Ok(tbl)
}

/// An empty `rows` × `cols` table.
pub fn empty_table(rows: usize, cols: usize) -> PastedTable {
    PastedTable {
        rows: (0..rows)
            .map(|_| (0..cols).map(|_| PasteCell::default()).collect())
            .collect(),
        col_widths: Vec::new(),
    }
}

/// An empty paragraph with the properties of `source` minus its list, section break and marks.
fn spacer(source: &El) -> El {
    let mut p = El::new("w:p");
    if let Some(src) = source.child("pPr") {
        let mut ppr = src.clone();
        ppr.children.retain(|n| match n {
            Node::El(e) => !matches!(e.local(), "numPr" | "sectPr" | "rPr" | "pPrChange"),
            _ => true,
        });
        if ppr.els().next().is_some() {
            p.children.push(Node::El(ppr));
        }
    }
    p
}

fn check_para(p: &El, expected: &str) -> Result<(), ParaError> {
    match inspect(p, expected) {
        Ok(_) => Ok(()),
        Err(ParaRefusal::Object) if LayoutText::of(p).text == expected => Ok(()),
        Err(ParaRefusal::Object) => Err(ParaRefusal::BadText.into()),
        Err(r) => Err(r.into()),
    }
}

/// Whether block `i` of the story is a paragraph (false past the end).
fn is_para(doc: &mut Document, i: usize) -> Result<bool, ParaError> {
    Ok(i < doc.content_blocks()? && doc.block(i)?.local() == "p")
}

/// Puts `table` at character `at` of paragraph `index` (read as `expected`) in the open `doc`;
/// returns the layout index of the paragraph in its first cell (the caret).
fn insert_in(
    doc: &mut Document,
    index: u32,
    expected: &str,
    at: usize,
    table: &PastedTable,
) -> Result<u32, ParaError> {
    if !boundaries(expected).contains(&at) {
        return Err(ParaRefusal::BadText.into());
    }
    if matches!(doc.scope, ParaScope::TextBox { .. }) {
        return Err(ParaError::Failed(
            "a table cannot go inside a text box".into(),
        ));
    }
    if matches!(doc.scope, ParaScope::Note { .. }) {
        return Err(ParaError::Failed(
            "a table cannot go inside a footnote or endnote".into(),
        ));
    }
    let path = paragraph_path(doc, index)?;
    if path.len() != 1 {
        return Err(ParaError::Failed(
            "a table cannot go inside a table cell or another container".into(),
        ));
    }
    let style = doc
        .styles()?
        .get("TableGrid")
        .filter(|s| s.kind == "table")
        .map(|s| s.id.clone());
    let sect = doc.main_final_sect()?;
    let tbl = build_table(table, style.as_deref(), text_width(sect.as_ref()))?;
    let block = doc.block_mut(path[0])?;
    let p = at_mut(block, &path[1..])?;
    check_para(p, expected)?;
    let len = expected.chars().count();
    let (mut at_block, caret): (usize, u32);
    let mut spacer_before = false;
    if len == 0 || at == 0 {
        // Before the paragraph; a table right before would join, so a spacer goes between.
        at_block = path[0];
        spacer_before = path[0] > 0 && !is_para(doc, path[0] - 1)?;
        caret = index + u32::from(spacer_before);
    } else {
        if at < len {
            super::para_split::split_in(doc, index, expected, at)?;
        }
        at_block = path[0] + 1;
        caret = index + 1;
    }
    let after_is_para = is_para(doc, at_block)?;
    let filler = spacer(doc.block(path[0])?);
    if spacer_before {
        doc.insert_block(at_block, filler.clone())?;
        at_block += 1;
    }
    doc.insert_block(at_block, tbl)?;
    if !after_is_para {
        doc.insert_block(at_block + 1, filler)?;
    }
    Ok(caret)
}

fn finish(
    mut doc: Document,
    blocks_before: usize,
    caret: u32,
    index: u32,
    table: &PastedTable,
    what: &str,
) -> Result<TableInserted, ParaError> {
    let mut scope = doc.declared_scope();
    doc.resolve_pending(&mut scope)?;
    let blocks_after = doc.report_blocks()?;
    let (rows, cols) = (
        table.rows.len(),
        table.rows.iter().map(|r| r.len()).max().unwrap_or(0),
    );
    Ok(TableInserted {
        edited: DocEdited {
            bytes: doc.save()?,
            untracked: None,
            scope,
            applied: vec![format!(
                "{what}inserted a {rows}x{cols} table at paragraph {}",
                index + 1
            )],
            blocks_before,
            blocks_after,
        },
        caret_paragraph: caret,
    })
}

/// Inserts `table` at character `at` (a grapheme boundary) of body (or header/footer)
/// paragraph `index`, which the viewer read as `expected`.
pub fn insert_table(
    input: &[u8],
    index: u32,
    expected: &str,
    at: usize,
    table: &PastedTable,
) -> Result<TableInserted, ParaError> {
    if !boundaries(expected).contains(&at) {
        return Err(ParaRefusal::BadText.into());
    }
    let mut doc = Document::open(input.to_vec())?;
    let blocks_before = doc.report_blocks()?;
    let caret = insert_in(&mut doc, index, expected, at, table)?;
    finish(doc, blocks_before, caret, index, table, "")
}

/// Removes the selection from character `from_off` of paragraph `from` (read as `from_text`)
/// to character `to_off` of paragraph `to` (`to_text`; the same paragraph, or a later sibling)
/// and puts `table` at the junction: one package, so one revision and one undo. Refused as
/// [`super::para_delete::delete_range`] and [`insert_table`] are (a selection across a table,
/// a caret in a cell). An empty selection is just [`insert_table`].
#[allow(clippy::too_many_arguments)]
pub fn replace_range_with_table(
    input: &[u8],
    from: u32,
    from_text: &str,
    from_off: usize,
    to: u32,
    to_text: &str,
    to_off: usize,
    table: &PastedTable,
) -> Result<TableInserted, ParaError> {
    if from == to && from_off == to_off {
        return insert_table(input, from, from_text, from_off, table);
    }
    if to < from
        || (from == to && from_off > to_off)
        || !boundaries(from_text).contains(&from_off)
        || !boundaries(to_text).contains(&to_off)
    {
        return Err(ParaRefusal::BadText.into());
    }
    let (mut doc, blocks_before, text) = if from == to {
        let chars: Vec<char> = from_text.chars().collect();
        let joined: String = chars[..from_off].iter().chain(&chars[to_off..]).collect();
        let mut doc = Document::open(input.to_vec())?;
        let blocks_before = doc.report_blocks()?;
        super::para_edit::edit_text_in(&mut doc, from, from_text, &joined, None)?;
        (doc, blocks_before, joined)
    } else {
        super::para_delete::range_edit(input, from, from_text, from_off, to, to_text, to_off)?
    };
    let caret = insert_in(&mut doc, from, &text, from_off, table)?;
    finish(
        doc,
        blocks_before,
        caret,
        from,
        table,
        "replaced the selection and ",
    )
}

#[cfg(test)]
#[path = "owner_table_tests.rs"]
mod tests;
