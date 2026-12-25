//! Cell values, formulas and cell formats. Text goes through the shared string table,
//! formats are referenced by `cellXfs` index: existing formats are reused, a derived format
//! is appended only when no identical one exists (existing entries are never modified).

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::verifier::refs;
use crate::verifier::xml::{Doc, El, Node};

use super::kept_runs::keeps_space;
use super::styles::key;
pub use super::styles::{argb, StyleChange};
use super::{cell_name, el_index, fmt_num, insert_ordered, parse_range, shared, EResult, Workbook};

pub(super) const SST: &str = "xl/sharedStrings.xml";

/// The error values a cell can hold without a formula.
pub const ERROR_VALUES: [&str; 7] = [
    "#NULL!", "#DIV/0!", "#VALUE!", "#REF!", "#NAME?", "#NUM!", "#N/A",
];

/// The content written into one cell.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum CellValue {
    /// A number (dates are serial numbers, see [`iso_date_serial`]).
    Number(f64),
    /// Text, stored in the shared string table.
    Text(String),
    /// A boolean.
    Bool(bool),
    /// An error value, one of [`ERROR_VALUES`].
    Error(String),
    /// A formula (a leading `=` is dropped), written without a cached value.
    Formula(String),
    /// Contents removed, format kept.
    Blank,
}

/// `ExcelDate`-style serial number of an ISO date (`2026-07-15`, optional `T12:30[:00]`).
pub fn iso_date_serial(s: &str) -> EResult<f64> {
    let (d, t) = s.split_once(['T', ' ']).unwrap_or((s, ""));
    let date = chrono::NaiveDate::parse_from_str(d.trim(), "%Y-%m-%d")
        .map_err(|_| format!("bad date '{s}' (use YYYY-MM-DD)"))?;
    let base = chrono::NaiveDate::from_ymd_opt(1899, 12, 30).expect("epoch");
    let mut serial = (date - base).num_days() as f64;
    if !t.is_empty() {
        let tm = chrono::NaiveTime::parse_from_str(t.trim(), "%H:%M:%S")
            .or_else(|_| chrono::NaiveTime::parse_from_str(t.trim(), "%H:%M"))
            .map_err(|_| format!("bad time in '{s}'"))?;
        serial += chrono::Timelike::num_seconds_from_midnight(&tm) as f64 / 86_400.0;
    }
    Ok(serial)
}

pub(crate) fn update_dimension(d: &mut Doc) {
    let (mut maxr, mut maxc, mut minr, mut minc) = (0u32, 0u32, u32::MAX, u32::MAX);
    if let Some(sd) = d.root.child("sheetData") {
        for row in sd.els() {
            for c in row.els() {
                if let Some(r) = c.get("r").and_then(refs::parse_cell) {
                    maxr = maxr.max(r.row);
                    maxc = maxc.max(r.col);
                    minr = minr.min(r.row);
                    minc = minc.min(r.col);
                }
            }
        }
    }
    let v = if minr == u32::MAX {
        "A1".to_string()
    } else if (minr, minc) == (maxr, maxc) {
        cell_name(minr, minc)
    } else {
        format!("{}:{}", cell_name(minr, minc), cell_name(maxr, maxc))
    };
    if let Some(dim) = d.root.child_mut("dimension") {
        if dim.get("ref") != Some(v.as_str()) {
            dim.set("ref", &v);
        }
    }
}

pub(super) fn sort_cell_attrs(c: &mut El) {
    c.attrs.sort_by_key(|(k, _)| match k.as_str() {
        "r" => 0,
        "s" => 1,
        "t" => 2,
        _ => 3,
    });
}

/// Mutable `<c>` for (row, col), creating the row and the cell in order when missing.
/// `new_style` is used for a newly created cell.
pub(super) fn cell_mut(
    root: &mut El,
    row: u32,
    col: u32,
    new_style: impl FnOnce(&El) -> Option<String>,
) -> EResult<&mut El> {
    let sd = root
        .child_mut("sheetData")
        .ok_or("worksheet has no sheetData")?;
    let rnum = (row + 1).to_string();
    let pos = sd.els().position(|r| {
        r.get("r")
            .and_then(|v| v.parse::<u32>().ok())
            .is_some_and(|n| n > row)
    });
    let exists =
        pos.is_some_and(|i| sd.els().nth(i).and_then(|r| r.get("r")) == Some(rnum.as_str()));
    let row_idx = if exists {
        el_index(sd, pos.unwrap_or(0)).ok_or("row index")?
    } else {
        let at = pos
            .and_then(|p| el_index(sd, p))
            .unwrap_or(sd.children.len());
        sd.children
            .insert(at, Node::El(El::new("row").with_attr("r", &rnum)));
        at
    };
    let Node::El(r) = &mut sd.children[row_idx] else {
        return Err("row node".into());
    };
    cell_in_row(r, row, col, new_style)
}

/// The child indexes of the `<row>` elements of a `sheetData`, by 1-based row number, for a
/// batch of writes: finding a row is a binary search instead of a walk over every row (a
/// "replace all" of 100 000 cells walked 100 000 rows per cell).
pub(super) struct RowIndex(Vec<(u32, usize)>);

impl RowIndex {
    /// The index of `root`'s rows; `None` unless every row element has a number and they
    /// ascend (the order [`cell_mut`] keeps), so the batch then takes the plain path.
    pub(super) fn of(root: &El) -> Option<Self> {
        let sd = root.child("sheetData")?;
        let mut rows = Vec::new();
        for (i, n) in sd.children.iter().enumerate() {
            let Node::El(r) = n else { continue };
            let num = r.get("r")?.parse::<u32>().ok()?;
            if rows.last().is_some_and(|&(last, _)| last >= num) {
                return None;
            }
            rows.push((num, i));
        }
        Some(RowIndex(rows))
    }
}

/// [`cell_mut`] through a [`RowIndex`] of `root` (kept up to date when a row is added); without
/// an index, [`cell_mut`] itself.
pub(super) fn cell_mut_indexed<'a>(
    root: &'a mut El,
    index: &mut Option<RowIndex>,
    row: u32,
    col: u32,
    new_style: impl FnOnce(&El) -> Option<String>,
) -> EResult<&'a mut El> {
    let Some(RowIndex(rows)) = index.as_mut() else {
        return cell_mut(root, row, col, new_style);
    };
    let sd = root
        .child_mut("sheetData")
        .ok_or("worksheet has no sheetData")?;
    let num = row + 1;
    let at = rows.partition_point(|&(n, _)| n < num);
    let child = match rows.get(at) {
        Some(&(n, i)) if n == num => i,
        // A new row goes before the next one, or after every child, as `cell_mut` puts it.
        next => {
            let i = next.map_or(sd.children.len(), |&(_, i)| i);
            sd.children
                .insert(i, Node::El(El::new("row").with_attr("r", &num.to_string())));
            for later in &mut rows[at..] {
                later.1 += 1;
            }
            rows.insert(at, (num, i));
            i
        }
    };
    let Some(Node::El(r)) = sd.children.get_mut(child) else {
        return Err("row node".into());
    };
    cell_in_row(r, row, col, new_style)
}

/// Mutable `<c>` for (row, col) in its `<row>` element `r`, created in column order when missing.
fn cell_in_row(
    r: &mut El,
    row: u32,
    col: u32,
    new_style: impl FnOnce(&El) -> Option<String>,
) -> EResult<&mut El> {
    r.remove("spans");
    let name = cell_name(row, col);
    let cpos = r.els().position(|c| {
        c.get("r")
            .and_then(refs::parse_cell)
            .is_some_and(|x| x.col >= col)
    });
    let found =
        cpos.is_some_and(|i| r.els().nth(i).and_then(|c| c.get("r")) == Some(name.as_str()));
    let ci = if found {
        el_index(r, cpos.unwrap_or(0)).ok_or("cell index")?
    } else {
        let at = cpos
            .and_then(|p| el_index(r, p))
            .unwrap_or(r.children.len());
        let mut c = El::new("c").with_attr("r", &name);
        if let Some(s) = new_style(r) {
            c.set("s", &s);
        }
        r.children.insert(at, Node::El(c));
        at
    };
    let Node::El(c) = &mut r.children[ci] else {
        return Err("cell node".into());
    };
    Ok(c)
}

/// Style of a cell the user has not formatted: row format (`customFormat`), else column format.
fn default_style(row_el: &El, col_styles: &BTreeMap<u32, String>, col: u32) -> Option<String> {
    if row_el.get("customFormat") == Some("1") {
        if let Some(s) = row_el.get("s") {
            return Some(s.to_string());
        }
    }
    col_styles.get(&(col + 1)).cloned()
}

/// 1-based column index → `style` of its `<col>` entry.
fn column_styles(root: &El) -> BTreeMap<u32, String> {
    let mut m = BTreeMap::new();
    for c in root
        .child("cols")
        .map(|c| c.els().collect::<Vec<_>>())
        .unwrap_or_default()
    {
        let Some(s) = c.get("style") else { continue };
        let min: u32 = c.get("min").and_then(|v| v.parse().ok()).unwrap_or(1);
        let max: u32 = c
            .get("max")
            .and_then(|v| v.parse().ok())
            .unwrap_or(min)
            .min(16384);
        for i in min..=max {
            m.insert(i, s.to_string());
        }
    }
    m
}

/// The `<c>` element of 0-based `(row, col)` in a worksheet root, if the cell exists.
pub fn find_cell(root: &El, row: u32, col: u32) -> Option<&El> {
    let rnum = (row + 1).to_string();
    let name = cell_name(row, col);
    let r = root
        .child("sheetData")?
        .els()
        .find(|r| r.get("r") == Some(rnum.as_str()))?;
    r.els().find(|c| c.get("r") == Some(name.as_str()))
}

/// On the `<f>` of a formula an operation wrote as a new one, until the recalculation: only such a
/// formula may become an array. It is on the element so that it goes where the cell goes when rows are
/// inserted or sorted later in the batch. Never saved: see [`Workbook::take_typed`].
const TYPED: &str = "amba-typed";

/// Whether a cell holds an array formula, or one of this batch that is stored as one if it needs it.
pub(super) fn has_array_form(cell: &El) -> bool {
    cell.child("f")
        .is_some_and(|f| f.get("t") == Some("array") || f.get(TYPED).is_some())
}

impl Workbook {
    /// The formulas written as new ones by the operations, by sheet part, 0-based; their marks are taken
    /// away.
    pub(super) fn take_typed(&mut self) -> EResult<HashMap<String, HashSet<(u32, u32)>>> {
        let mut out: HashMap<String, HashSet<(u32, u32)>> = HashMap::new();
        let mut sheets = std::mem::take(&mut self.typed);
        if sheets.is_empty() {
            return Ok(out);
        }
        // A sheet copied since then has the marks too.
        let dirty = self.dirty.iter();
        sheets.extend(dirty.filter(|p| p.starts_with("xl/worksheets/")).cloned());
        for part in sheets.into_iter().filter(|p| p.ends_with(".xml")) {
            // The sheet may have been deleted since then.
            if !self.has_part(&part) {
                continue;
            }
            let mut here = HashSet::new();
            let Some(sd) = self.doc(&part)?.root.child_mut("sheetData") else {
                continue;
            };
            for row in sd.els_mut() {
                for c in row.els_mut() {
                    let at = c.get("r").and_then(refs::parse_cell);
                    let Some(f) = c.child_mut("f") else { continue };
                    if f.get(TYPED).is_none() {
                        continue;
                    }
                    f.remove(TYPED);
                    here.extend(at.map(|p| (p.row, p.col)));
                }
            }
            out.insert(part, here);
        }
        Ok(out)
    }

    /// The formulas of `cells`, just written, are copies of plain ones: they stay plain.
    pub(super) fn keep_plain(&mut self, part: &str, cells: &[(u32, u32)]) -> EResult<()> {
        if cells.is_empty() {
            return Ok(());
        }
        let d = self.doc(part)?;
        let mut index = RowIndex::of(&d.root);
        for &(r, c) in cells {
            let cell = cell_mut_indexed(&mut d.root, &mut index, r, c, |_| None)?;
            if let Some(f) = cell.child_mut("f") {
                f.remove(TYPED);
            }
        }
        Ok(())
    }

    /// Gives formulas just written the values they had. The recalculation takes them as saved ones: a
    /// certain value replaces them, and without one they stay and are marked.
    pub(super) fn save_values(
        &mut self,
        part: &str,
        cells: &[((u32, u32), CellValue)],
    ) -> EResult<()> {
        if cells.is_empty() {
            return Ok(());
        }
        let d = self.doc(part)?;
        let mut index = RowIndex::of(&d.root);
        for ((r, c), value) in cells {
            let (t, text) = match value {
                CellValue::Number(n) => (None, fmt_num(*n)),
                CellValue::Bool(b) => (Some("b"), u8::from(*b).to_string()),
                CellValue::Text(s) => (Some("str"), crate::xml_chars::sheet_text(s).into_owned()),
                CellValue::Error(e) => (Some("e"), e.clone()),
                CellValue::Formula(_) | CellValue::Blank => continue,
            };
            let cell = cell_mut_indexed(&mut d.root, &mut index, *r, *c, |_| None)?;
            if let Some(t) = t {
                cell.set("t", t);
            }
            cell.children.push(Node::El(El::new("v").with_text(&text)));
            sort_cell_attrs(cell);
        }
        Ok(())
    }

    /// The index of `text` in the shared strings, added when they do not have it.
    fn shared_string(&mut self, text: &str) -> EResult<usize> {
        let text: &str = &crate::xml_chars::sheet_text(text);
        if !self.has_part(SST) {
            self.put_new(
                SST,
                El::new("sst")
                    .with_attr("xmlns", super::NS_MAIN)
                    .with_attr("count", "0")
                    .with_attr("uniqueCount", "0"),
            );
            self.add_rel(super::WORKBOOK, "sharedStrings", "sharedStrings.xml")?;
            self.add_content_type(
                SST,
                "application/vnd.openxmlformats-officedocument.spreadsheetml.sharedStrings+xml",
            )?;
        }
        if self.sst_index.is_none() {
            let d = self.doc(SST)?;
            let mut idx = HashMap::new();
            for (i, si) in d.root.els().enumerate() {
                if si.els().count() == 1 {
                    if let Some(t) = si.child("t") {
                        idx.entry(t.text()).or_insert(i);
                    }
                }
            }
            self.sst_index = Some(idx);
        }
        if let Some(i) = self.sst_index.as_ref().and_then(|m| m.get(text)) {
            return Ok(*i);
        }
        let mut t = El::new("t");
        if keeps_space(text) {
            t.set("xml:space", "preserve");
        }
        t.children.push(Node::Text(text.to_string()));
        let at = self.push_string(El::new("si").with_child(t))?;
        if let Some(m) = self.sst_index.as_mut() {
            m.insert(text.to_string(), at);
        }
        Ok(at)
    }

    /// Adds `si` to the shared strings table, which is there; its index.
    pub(super) fn push_string(&mut self, si: El) -> EResult<usize> {
        let d = self.doc(SST)?;
        d.root.children.push(Node::El(si));
        let n = d.root.els().count();
        d.root.set("uniqueCount", &n.to_string());
        let count: usize = d
            .root
            .get("count")
            .and_then(|c| c.parse().ok())
            .unwrap_or(n - 1)
            + 1;
        d.root.set("count", &count.to_string());
        self.touch(SST);
        Ok(n - 1)
    }

    /// Write cells on one worksheet. `style` is a `cellXfs` index applied to every cell
    /// (`None` keeps the cell's format; new cells take the row or column format).
    pub fn write_cells(
        &mut self,
        part: &str,
        items: &[(u32, u32, CellValue, Option<u32>)],
    ) -> EResult<()> {
        self.write_cells_kept(part, items, &[])
    }

    /// [`Workbook::write_cells`] where the text of item `i` is the shared string `kept[i]`, if any.
    pub(super) fn write_cells_kept(
        &mut self,
        part: &str,
        items: &[(u32, u32, CellValue, Option<u32>)],
        kept: &[Option<usize>],
    ) -> EResult<()> {
        let kept = |i: usize| kept.get(i).copied().flatten();
        let mut texts = HashMap::new();
        for (i, (_, _, v, _)) in items.iter().enumerate() {
            if let CellValue::Text(t) = v {
                if kept(i).is_none() && !texts.contains_key(t) {
                    texts.insert(t.clone(), self.shared_string(t)?);
                }
            }
        }
        // `[@Qty]` is stored as Excel stores it, with the table holding the cell.
        let mut tables = vec![];
        if items
            .iter()
            .any(|(_, _, v, _)| matches!(v, CellValue::Formula(f) if f.contains('@')))
        {
            for rel in self
                .rels_of(part)?
                .into_iter()
                .filter(|r| r.kind == "table")
            {
                if self.has_part(&rel.target) {
                    let d = self.doc(&rel.target)?;
                    tables.extend(super::structured_eval::TableRefs::parse("", &d.root));
                }
            }
        }
        let targets: Vec<(u32, u32)> = items.iter().map(|(r, c, _, _)| (*r, *c)).collect();
        for (r, c) in shared::prepare_overwrite(self.doc(part)?, &targets)? {
            self.spill_cleared.insert((part.to_string(), r, c));
        }
        let d = self.doc(part)?;
        let col_styles = column_styles(&d.root);
        let mut formulas = false;
        let mut typed = false;
        let mut index = RowIndex::of(&d.root);
        for (i, (row, col, value, style)) in items.iter().enumerate() {
            let c = cell_mut_indexed(&mut d.root, &mut index, *row, *col, |r| {
                default_style(r, &col_styles, *col)
            })?;
            if c.child("f").is_some() || matches!(value, CellValue::Formula(_)) {
                formulas = true;
            }
            if let Some(s) = style {
                c.set("s", &s.to_string());
            }
            c.children
                .retain(|n| !matches!(n, Node::El(e) if matches!(e.local(), "f" | "v" | "is")));
            for a in ["t", "cm", "vm"] {
                c.remove(a);
            }
            match value {
                CellValue::Number(n) => c
                    .children
                    .push(Node::El(El::new("v").with_text(&fmt_num(*n)))),
                CellValue::Bool(b) => {
                    c.set("t", "b");
                    c.children
                        .push(Node::El(El::new("v").with_text(if *b { "1" } else { "0" })));
                }
                CellValue::Error(e) => {
                    c.set("t", "e");
                    c.children.push(Node::El(El::new("v").with_text(e)));
                }
                CellValue::Text(t) => {
                    c.set("t", "s");
                    let at = kept(i).unwrap_or_else(|| texts[t]);
                    c.children
                        .push(Node::El(El::new("v").with_text(&at.to_string())));
                }
                // Excel needs `_xlfn.` on newer functions (`XLOOKUP`), or it shows #NAME?.
                CellValue::Formula(f) => {
                    let here = tables
                        .iter()
                        .find(|t| t.contains(*row, *col))
                        .and_then(|t| t.names.first());
                    let f = super::structured_text::this_row_file(
                        &crate::xml_chars::clean(f.trim().trim_start_matches('=')),
                        here.map(String::as_str),
                    );
                    typed = true;
                    c.children.push(Node::El(
                        El::new("f")
                            .with_attr(TYPED, "1")
                            .with_text(&super::future_fns::with_future_prefixes(&f)),
                    ))
                }
                CellValue::Blank => {}
            }
            sort_cell_attrs(c);
        }
        if typed {
            self.typed.insert(part.to_string());
        }
        if formulas {
            self.formulas_changed = true;
        }
        for (r, c, _, _) in items {
            self.written.insert((part.to_string(), *r, *c));
        }
        self.touch(part);
        Ok(())
    }

    /// Current `cellXfs` index of a cell (0 when unformatted or absent).
    pub fn style_index(&mut self, part: &str, row: u32, col: u32) -> EResult<u32> {
        let d = self.doc(part)?;
        Ok(find_cell(&d.root, row, col)
            .and_then(|c| c.get("s"))
            .and_then(|s| s.parse().ok())
            .unwrap_or(0))
    }

    /// [`Workbook::style_index`] of each of `cells`, finding the rows through one index.
    pub(super) fn style_indexes(&mut self, part: &str, cells: &[(u32, u32)]) -> EResult<Vec<u32>> {
        let root = &self.doc(part)?.root;
        let index = RowIndex::of(root);
        let rows = root.child("sheetData").map(|sd| &sd.children);
        let find = |row: u32, col: u32| -> Option<&El> {
            let (Some(RowIndex(at)), Some(rows)) = (&index, rows) else {
                return find_cell(root, row, col);
            };
            let i = at.binary_search_by_key(&(row + 1), |x| x.0).ok()?;
            let Node::El(r) = rows.get(at[i].1)? else {
                return None;
            };
            let name = cell_name(row, col);
            r.els().find(|c| c.get("r") == Some(name.as_str()))
        };
        Ok(cells
            .iter()
            .map(|&(r, c)| {
                find(r, c)
                    .and_then(|c| c.get("s"))
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(0)
            })
            .collect())
    }

    /// Set the format of existing or new cells without touching their values.
    pub fn set_styles(&mut self, part: &str, cells: &[(u32, u32, u32)]) -> EResult<()> {
        let d = self.doc(part)?;
        let mut index = RowIndex::of(&d.root);
        for (row, col, s) in cells {
            let c = cell_mut_indexed(&mut d.root, &mut index, *row, *col, |_| None)?;
            c.set("s", &s.to_string());
            sort_cell_attrs(c);
        }
        self.touch(part);
        Ok(())
    }

    /// Copy cell formats from `from` to `to` (same sheet); the source pattern repeats to
    /// fill a larger target. A whole-column source (row 1 to the sheet's last row) also
    /// carries its column width, and never narrows the target: M117 (stock-reconcile-count) copied C2 into a new
    /// G2:G22 and the cell copy shrank G to C's width, clipping its header.
    pub fn copy_format(&mut self, part: &str, from: &str, to: &str) -> EResult<()> {
        let (fa, fb) = parse_range(from)?;
        let (ta, tb) = parse_range(to)?;
        let (h, w) = (fb.row - fa.row + 1, fb.col - fa.col + 1);
        let cells = || (ta.row..=tb.row).flat_map(|r| (ta.col..=tb.col).map(move |c| (r, c)));
        check_cell_count((tb.row - ta.row + 1) as usize * (tb.col - ta.col + 1) as usize)?;
        let sources: Vec<(u32, u32)> = cells()
            .map(|(r, c)| (fa.row + (r - ta.row) % h, fa.col + (c - ta.col) % w))
            .collect();
        let styles = self.style_indexes(part, &sources)?;
        let out: Vec<(u32, u32, u32)> = cells().zip(styles).map(|((r, c), s)| (r, c, s)).collect();
        self.set_styles(part, &out)?;
        let d = self.doc(part)?;
        let last_row = d
            .root
            .child("sheetData")
            .into_iter()
            .flat_map(|sd| sd.els())
            .filter_map(|r| r.get("r")?.parse::<u32>().ok())
            .max();
        let whole_column = fa.row == 0 && last_row.is_some_and(|last| fb.row + 1 >= last);
        if whole_column && fa.col == fb.col && ta.col == tb.col {
            let mut cols = read_cols(&d.root);
            if let Some(mut src) = col_at(&cols, fa.col + 1).cloned() {
                let width = |e: Option<&El>| {
                    e.and_then(|e| e.get("width"))
                        .and_then(|w| w.parse::<f64>().ok())
                };
                let target = width(col_at(&cols, ta.col + 1)).unwrap_or(DEFAULT_COL_WIDTH);
                if width(Some(&src)).is_none_or(|w| w < target) {
                    src.set("width", &fmt_num(target));
                    src.set("customWidth", "1");
                }
                set_col(&mut cols, ta.col + 1, |e| *e = src);
                write_spans(&mut d.root, cols);
            }
        }
        Ok(())
    }

    /// Sets the width of 0-based column `col` on worksheet part `part`, in Excel character
    /// units (0–255; out of range is an error). Marks it as a custom width. Like Excel, a
    /// width of 0 hides the column and any other width shows a hidden one again.
    pub fn set_col_width(&mut self, part: &str, col: u32, width: f64) -> EResult<()> {
        if !(0.0..=255.0).contains(&width) {
            return Err(format!("column width {width} out of range 0–255"));
        }
        let d = self.doc(part)?;
        let mut cols = read_cols(&d.root);
        set_col(&mut cols, col + 1, |e| {
            e.set("width", &fmt_num(width));
            e.set("customWidth", "1");
            if width == 0.0 {
                e.set("hidden", "1");
            } else {
                e.remove("hidden");
            }
        });
        write_spans(&mut d.root, cols);
        self.touch(part);
        Ok(())
    }
}

/// Bound on cells one operation may touch (keeps a mistaken `A:XFD` from exploding).
pub const MAX_CELLS_PER_OP: usize = 200_000;

/// Errors when one operation would touch more than [`MAX_CELLS_PER_OP`] cells.
pub fn check_cell_count(n: usize) -> EResult<()> {
    if n > MAX_CELLS_PER_OP {
        return Err(format!(
            "operation touches {n} cells (limit {MAX_CELLS_PER_OP})"
        ));
    }
    Ok(())
}

/// `<cols>` as spans `(min, max, element without min/max)`, 1-based, in order. Real files
/// often give one default style to every column up to XFD; spans keep that one element
/// instead of 16,384 copies (`insert_cols` on such a sheet took ~30 ms).
pub(crate) type ColSpans = Vec<(u32, u32, El)>;

const LAST_COL: u32 = 16384;
/// Excel's column width when a sheet sets none.
const DEFAULT_COL_WIDTH: f64 = 8.43;

pub(crate) fn read_cols(root: &El) -> ColSpans {
    let mut spans: ColSpans = vec![];
    if let Some(cols) = root.child("cols") {
        for c in cols.els() {
            let min: u32 = c
                .get("min")
                .and_then(|v| v.parse().ok())
                .unwrap_or(1)
                .max(1);
            let max: u32 = c.get("max").and_then(|v| v.parse().ok()).unwrap_or(min);
            let mut e = c.clone();
            e.remove("min");
            e.remove("max");
            if min <= max.min(LAST_COL) {
                spans.push((min, max.min(LAST_COL), e));
            }
        }
    }
    spans.sort_by_key(|s| s.0);
    spans
}

/// Writes spans back, merging adjacent identical ones (attribute order: min, max, then the
/// rest). No spans removes `<cols>` (an empty `<cols/>` is invalid).
pub(crate) fn write_spans(root: &mut El, spans: ColSpans) {
    let mut spans = spans;
    spans.retain(|(a, b, _)| a <= b && *a <= LAST_COL);
    spans.sort_by_key(|s| s.0);
    if spans.is_empty() {
        root.children
            .retain(|n| !matches!(n, Node::El(e) if e.local() == "cols"));
        return;
    }
    if root.child("cols").is_none() {
        insert_ordered(root, El::new("cols"), &["sheetData"]);
    }
    let Some(target) = root.child_mut("cols") else {
        return;
    };
    let mut out: Vec<(u32, u32, El)> = vec![];
    for (a, b, e) in spans {
        let b = b.min(LAST_COL);
        match out.last_mut() {
            Some((_, max, cur)) if *max + 1 == a && key(cur) == key(&e) => *max = b,
            _ => out.push((a, b, e)),
        }
    }
    target.children = out
        .into_iter()
        .map(|(a, b, e)| Node::El(col_el(a, b, &e)))
        .collect();
}

/// The element of 1-based column `col`, if a span covers it.
pub(crate) fn col_at(spans: &ColSpans, col: u32) -> Option<&El> {
    spans
        .iter()
        .find(|(a, b, _)| *a <= col && col <= *b)
        .map(|(_, _, e)| e)
}

/// Replaces column `col` (1-based) with `f(current or a new <col>)`, splitting its span.
pub(crate) fn set_col(spans: &mut ColSpans, col: u32, f: impl FnOnce(&mut El)) {
    let mut e = col_at(spans, col)
        .cloned()
        .unwrap_or_else(|| El::new("col"));
    f(&mut e);
    let mut out: ColSpans = Vec::with_capacity(spans.len() + 2);
    for (a, b, x) in spans.drain(..) {
        if a <= col && col <= b {
            if a < col {
                out.push((a, col - 1, x.clone()));
            }
            if col < b {
                out.push((col + 1, b, x));
            }
        } else {
            out.push((a, b, x));
        }
    }
    out.push((col, col, e));
    out.sort_by_key(|s| s.0);
    *spans = out;
}

/// Spans after inserting (`n > 0` columns before 1-based `at`) or deleting `n` columns from
/// `at`: the per-column semantics of an Excel insert/delete, computed per span.
pub(crate) fn shift_cols(spans: ColSpans, insert: bool, at: u32, n: u32) -> ColSpans {
    let mut out: ColSpans = vec![];
    for (a, b, e) in spans {
        if insert {
            if b < at {
                out.push((a, b, e));
            } else if a >= at {
                out.push((a + n, b.saturating_add(n), e));
            } else {
                out.push((a, at - 1, e.clone()));
                out.push((at + n, b.saturating_add(n), e));
            }
        } else {
            let end = at + n - 1;
            if b < at {
                out.push((a, b, e));
            } else if a > end {
                out.push((a - n, b - n, e));
            } else {
                if a < at {
                    out.push((a, at - 1, e.clone()));
                }
                if b > end {
                    out.push((at, b - n, e));
                }
            }
        }
    }
    out
}

fn col_el(min: u32, max: u32, e: &El) -> El {
    let mut c = El::new(&e.name);
    c.attrs.push(("min".into(), min.to_string()));
    c.attrs.push(("max".into(), max.to_string()));
    c.attrs.extend(e.attrs.iter().cloned());
    c
}

#[cfg(test)]
#[path = "cells_index_tests.rs"]
mod index_tests;
