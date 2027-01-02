//! The owner's sort of a range (stage A), applied to the worksheet XML, as
//! Excel does it:
//!
//! - whole rows of the range move together: values, formulas and cell formats (`s`); row
//!   heights and other row attributes stay with their position;
//! - a formula that moves keeps its relative references relative to its new row (it is
//!   translated by the rows it moved); absolute references stay;
//! - references elsewhere that point into the range are not rewritten;
//! - one-row merges of the same size move with their row, and so do comments, hyperlinks
//!   and one-row conditional formats and validations (`sort_objects`);
//! - inside an autofilter (the sheet's or a table's own), hidden (filtered-out) rows stay
//!   where they are and only the shown rows are sorted;
//! - a level by a colour puts the rows listed with it first (or last) and leaves the others in
//!   their order;
//! - inside an Excel table, only its data rows move and the table's sort state is written
//!   (`table_sort`).
//!
//! Refused, with nothing changed ([`SortRefusal`]): merged cells of different sizes or
//! taller than one row, a merge cut by the range edge, a range that cuts through an Excel
//! table, and a range that holds part of a multi-cell array formula.

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::verifier::refs::{self, RefEdit};
use crate::verifier::xml::{El, Node};

use super::sort::{sort_order_by, Rect, SortKey, SortValue, MAX_SORT_KEYS};
use super::sort_objects::RowMoves;
use super::{cell_name, el_index, shared, EResult, Workbook};

/// Why a range cannot be sorted. The error text of a refused sort starts with
/// `sort refused [<code>]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortRefusal {
    /// Merged cells of different sizes, taller than a row, or cut by the range edge.
    Merged,
    /// The range cuts through an Excel table.
    Table,
    /// The range holds part of a multi-cell array formula.
    Array,
    /// Fewer than two rows to sort.
    Empty,
}

impl SortRefusal {
    /// The code in the error text (`merged`, `table`, `array`, `empty`).
    pub fn code(self) -> &'static str {
        match self {
            Self::Merged => "merged",
            Self::Table => "table",
            Self::Array => "array",
            Self::Empty => "empty",
        }
    }

    /// The refusal named in an error text, if it is one.
    pub fn of_message(m: &str) -> Option<Self> {
        let code = m.split("sort refused [").nth(1)?.split(']').next()?;
        [Self::Merged, Self::Table, Self::Array, Self::Empty]
            .into_iter()
            .find(|r| r.code() == code)
    }

    fn err(self, detail: impl AsRef<str>) -> String {
        format!("sort refused [{}]: {}", self.code(), detail.as_ref())
    }
}

/// What to sort: the block (header row included when `header`) and the columns it goes by.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SortSpec {
    /// The block to sort.
    pub range: Rect,
    /// The columns, inside the block: rows equal in the first go by the second, and so on. At least
    /// one, at most [`MAX_SORT_KEYS`].
    pub keys: Vec<SortKey>,
    /// The first row stays in place.
    pub header: bool,
}

fn rect_of(r: &str) -> Option<Rect> {
    Rect::parse(r)
}

fn row_num(row: &El) -> Option<u32> {
    row.get("r")
        .and_then(|v| v.parse::<u32>().ok())
        .map(|n| n.saturating_sub(1))
}

fn col_of(c: &El) -> Option<u32> {
    c.get("r").and_then(refs::parse_cell).map(|r| r.col)
}

/// The value of a `<c>` as the sort compares it.
fn value_of(c: &El, sst: &[String]) -> SortValue {
    let v = c.child("v").map(|v| v.text());
    match c.get("t") {
        Some("s") => v
            .and_then(|i| i.trim().parse::<usize>().ok())
            .and_then(|i| sst.get(i))
            .map_or(SortValue::Blank, |t| SortValue::text(t.clone())),
        Some("inlineStr") => SortValue::text(
            c.child("is")
                .map(|is| {
                    is.find_all("t")
                        .iter()
                        .map(|t| t.text())
                        .collect::<String>()
                })
                .unwrap_or_default(),
        ),
        Some("str") | Some("d") => v.map_or(SortValue::Blank, SortValue::text),
        Some("b") => v.map_or(SortValue::Blank, |b| SortValue::Bool(b.trim() == "1")),
        Some("e") => v.map_or(SortValue::Blank, SortValue::Error),
        _ => v
            .and_then(|n| n.trim().parse::<f64>().ok())
            .map_or(SortValue::Blank, SortValue::Number),
    }
}

impl Workbook {
    /// Checks that `spec` may be sorted on worksheet `part` (see the module docs); returns
    /// the data rows' one-row merges as (row, first col, last col).
    fn check_sort(&mut self, part: &str, spec: &SortSpec) -> EResult<Vec<(u32, u32, u32)>> {
        let r = spec.range;
        let data = Rect {
            first_row: r.first_row + u32::from(spec.header),
            ..r
        };
        if data.first_row >= data.last_row {
            return Err(SortRefusal::Empty.err("there are fewer than two rows to sort"));
        }
        for rel in self
            .rels_of(part)?
            .into_iter()
            .filter(|x| x.kind == "table")
        {
            let d = self.doc(&rel.target)?;
            let name = d
                .root
                .get("displayName")
                .or(d.root.get("name"))
                .unwrap_or("")
                .to_string();
            let Some(t) = d.root.get("ref").and_then(rect_of) else {
                continue;
            };
            if !t.intersects(&r) || r.covers(&t) {
                continue;
            }
            let inside = r.first_col == t.first_col && r.last_col == t.last_col && t.covers(&data);
            if !inside {
                return Err(SortRefusal::Table.err(format!(
                    "{} cuts through the table {name} ({})",
                    r.to_a1(),
                    t.to_a1()
                )));
            }
        }
        let d = self.doc(part)?;
        let mut one_row = vec![];
        let mut size: Option<u32> = None;
        if let Some(m) = d.root.child("mergeCells") {
            for e in m.els() {
                let Some(g) = e.get("ref").and_then(rect_of) else {
                    continue;
                };
                if !g.intersects(&r) {
                    continue;
                }
                if !r.covers(&g) {
                    return Err(SortRefusal::Merged.err(format!(
                        "the merged cells {} cross the edge of {}",
                        g.to_a1(),
                        r.to_a1()
                    )));
                }
                if !g.intersects(&data) {
                    continue; // in the header row: not moved
                }
                let w = g.last_col - g.first_col + 1;
                if g.first_row != g.last_row || !data.covers(&g) || size.is_some_and(|s| s != w) {
                    return Err(SortRefusal::Merged.err(format!(
                        "{} has merged cells of different sizes ({})",
                        r.to_a1(),
                        g.to_a1()
                    )));
                }
                size = Some(w);
                one_row.push((g.first_row, g.first_col, g.last_col));
            }
        }
        if let Some(sd) = d.root.child("sheetData") {
            for row in sd.els() {
                for c in row.els() {
                    let Some(f) = c.child("f") else { continue };
                    if !matches!(f.get("t"), Some("array") | Some("dataTable")) {
                        continue;
                    }
                    let Some(a) = f.get("ref").and_then(rect_of) else {
                        continue;
                    };
                    if a.first_row == a.last_row && a.first_col == a.last_col {
                        continue;
                    }
                    if a.intersects(&data) {
                        return Err(SortRefusal::Array.err(format!(
                            "{} holds part of the array formula {}",
                            r.to_a1(),
                            a.to_a1()
                        )));
                    }
                }
            }
        }
        Ok(one_row)
    }

    /// Sorts the rows of `spec.range` on worksheet `part` (see the module docs). Returns the
    /// cells of the data rows (0-based) and whether any row moved.
    ///
    /// A range with an Excel table's columns inside the table sorts only its data rows and
    /// writes the table's sort state (see the module docs).
    pub fn sort_rows(&mut self, part: &str, spec: &SortSpec) -> EResult<(Vec<(u32, u32)>, bool)> {
        let r = spec.range;
        if spec.keys.is_empty() || spec.keys.len() > MAX_SORT_KEYS {
            return Err(format!("a sort goes by 1 to {MAX_SORT_KEYS} columns"));
        }
        let inside = |k: &SortKey| (r.first_col..=r.last_col).contains(&k.col);
        if !spec.keys.iter().all(inside) {
            return Err(format!("the sort column is outside {}", r.to_a1()));
        }
        let (fit, table) = self.table_sort_spec(part, spec)?;
        let out = self.sort_rows_in(part, &fit, table.as_ref().is_some_and(|t| t.filtered))?;
        if let Some(t) = table.filter(|t| t.whole(&fit)) {
            self.write_table_sort_state(&t, &fit.keys)?;
        }
        Ok(out)
    }

    /// [`Self::sort_rows`] of a fitted `spec`; `table_filter`: rows hidden on the sheet are
    /// filtered out by a table's own filter.
    fn sort_rows_in(
        &mut self,
        part: &str,
        spec: &SortSpec,
        table_filter: bool,
    ) -> EResult<(Vec<(u32, u32)>, bool)> {
        let r = spec.range;
        let merges = self.check_sort(part, spec)?;
        let data = Rect {
            first_row: r.first_row + u32::from(spec.header),
            ..r
        };
        let sst = super::recalc::sst_texts(self)?;
        let d = self.doc(part)?;
        let filtered = table_filter
            || d.root
                .child("autoFilter")
                .and_then(|a| a.get("ref"))
                .and_then(rect_of)
                .is_some_and(|a| a.intersects(&data));
        let hidden: HashSet<u32> = match (filtered, d.root.child("sheetData")) {
            (true, Some(sd)) => sd
                .els()
                .filter(|row| matches!(row.get("hidden"), Some("1") | Some("true")))
                .filter_map(row_num)
                .collect(),
            _ => HashSet::new(),
        };
        let rows: Vec<u32> = (data.first_row..=data.last_row)
            .filter(|x| !hidden.contains(x))
            .collect();
        let place: HashMap<u32, usize> = rows.iter().enumerate().map(|(i, x)| (*x, i)).collect();
        let mut values = vec![vec![SortValue::Blank; rows.len()]; spec.keys.len()];
        for (key, level) in spec.keys.iter().zip(&mut values) {
            let Some(color) = &key.color else { continue };
            // Without the colour is the greater of the two.
            level.fill(SortValue::Bool(true));
            for at in color
                .rows
                .iter()
                .filter_map(|n| place.get(&n.checked_sub(1)?))
            {
                level[*at] = SortValue::Bool(false);
            }
        }
        for row in d.root.child("sheetData").iter().flat_map(|sd| sd.els()) {
            let Some(&at) = row_num(row).and_then(|n| place.get(&n)) else {
                continue;
            };
            for (key, level) in spec.keys.iter().zip(&mut values) {
                if key.color.is_some() {
                    continue;
                }
                if let Some(c) = row.els().find(|c| col_of(c) == Some(key.col)) {
                    level[at] = value_of(c, &sst);
                }
            }
        }
        let levels: Vec<(&[SortValue], bool)> = (values.iter().zip(&spec.keys))
            .map(|(v, k)| (&v[..], k.descending))
            .collect();
        let order = sort_order_by(&levels);
        let cells: Vec<(u32, u32)> = (data.first_row..=data.last_row)
            .flat_map(|x| (r.first_col..=r.last_col).map(move |c| (x, c)))
            .collect();
        if order.iter().enumerate().all(|(i, &o)| i == o) {
            return Ok((cells, false));
        }
        // Old row → new row of every row that moves.
        let dest: BTreeMap<u32, u32> = order
            .iter()
            .enumerate()
            .map(|(i, &o)| (rows[o], rows[i]))
            .collect();
        shared::unshare_where(&mut d.root, &|row, col| data.contains(row, col));

        // Take the range's cells out of their rows.
        let sd = d
            .root
            .child_mut("sheetData")
            .ok_or("worksheet has no sheetData")?;
        let mut taken: BTreeMap<u32, Vec<El>> = BTreeMap::new();
        for row in sd.els_mut() {
            let Some(n) = row_num(row) else { continue };
            if !dest.contains_key(&n) {
                continue;
            }
            let mut keep = Vec::with_capacity(row.children.len());
            for node in std::mem::take(&mut row.children) {
                match node {
                    Node::El(c)
                        if c.local() == "c"
                            && col_of(&c)
                                .is_some_and(|x| (r.first_col..=r.last_col).contains(&x)) =>
                    {
                        taken.entry(n).or_default().push(c);
                    }
                    other => keep.push(other),
                }
            }
            row.children = keep;
            row.remove("spans");
        }
        let mut formulas = false;
        let mut moved: BTreeMap<u32, Vec<El>> = BTreeMap::new();
        for (from, cs) in taken {
            let to = dest[&from];
            let drow = i64::from(to) - i64::from(from);
            for mut c in cs {
                let col = col_of(&c).unwrap_or(0);
                c.set("r", &cell_name(to, col));
                if let Some(f) = c.child_mut("f") {
                    formulas = true;
                    let t = f.text();
                    if !t.is_empty() && drow != 0 {
                        f.set_text(&refs::edit_formula(
                            &t,
                            &RefEdit::Translate { drow, dcol: 0 },
                            None,
                        ));
                    }
                    if matches!(f.get("t"), Some("array")) && f.get("ref").is_some() {
                        f.set("ref", &cell_name(to, col));
                    }
                }
                moved.entry(to).or_default().push(c);
            }
        }
        for (to, cs) in moved {
            let row = row_el(sd, to)?;
            row.remove("spans");
            for c in cs {
                let col = col_of(&c).unwrap_or(0);
                let at = row
                    .els()
                    .position(|x| col_of(x).is_some_and(|y| y > col))
                    .and_then(|p| el_index(row, p))
                    .unwrap_or(row.children.len());
                row.children.insert(at, Node::El(c));
            }
        }
        // A row left with nothing but its number is dropped.
        sd.children.retain(|n| match n {
            Node::El(row) => {
                !(row.local() == "row"
                    && row.els().next().is_none()
                    && row.attrs.iter().all(|(k, _)| k == "r" || k == "spans"))
            }
            _ => true,
        });
        if !merges.is_empty() {
            let m = d.root.child_mut("mergeCells").expect("merges were read");
            for e in m.els_mut() {
                let Some(g) = e.get("ref").and_then(rect_of) else {
                    continue;
                };
                if !merges.contains(&(g.first_row, g.first_col, g.last_col)) {
                    continue;
                }
                if let Some(&to) = dest.get(&g.first_row) {
                    e.set(
                        "ref",
                        &Rect {
                            first_row: to,
                            last_row: to,
                            ..g
                        }
                        .to_a1(),
                    );
                }
            }
        }
        self.move_row_objects(
            part,
            &RowMoves {
                dest: &dest,
                first_col: r.first_col,
                last_col: r.last_col,
            },
        )?;
        if formulas {
            self.formulas_changed = true;
        }
        for &(x, c) in &cells {
            self.written.insert((part.to_string(), x, c));
        }
        self.touch(part);
        Ok((cells, true))
    }
}

/// The `<row>` of 0-based `row`, created in order when missing.
fn row_el(sd: &mut El, row: u32) -> EResult<&mut El> {
    let pos = sd.els().position(|x| row_num(x).is_some_and(|n| n >= row));
    let exists = pos.is_some_and(|i| sd.els().nth(i).and_then(row_num) == Some(row));
    let idx = if exists {
        el_index(sd, pos.unwrap_or(0)).ok_or("row index")?
    } else {
        let at = pos
            .and_then(|p| el_index(sd, p))
            .unwrap_or(sd.children.len());
        sd.children.insert(
            at,
            Node::El(El::new("row").with_attr("r", &(row + 1).to_string())),
        );
        at
    };
    match &mut sd.children[idx] {
        Node::El(e) => Ok(e),
        _ => Err("row node".into()),
    }
}
