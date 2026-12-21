//! Sheet columns inserted or deleted through an Excel table, and cells inserted (shift
//! right) or deleted (shift left) inside a table's columns over its whole height, as Excel
//! does it: the table's `ref` and its filter follow the edit (see [`super::related`]); here
//! the `tableColumns` gain a column named `ColumnN` (written into the header cell) or lose
//! the deleted ones, the filter's and sort's columns are renumbered, and structured
//! references to a deleted column (`Table1[Qty]`) become `#REF!` in every formula of the
//! workbook. A column deletion that covers the whole table deletes the table (a shift of
//! cells that would is refused first). Runs before references move, on the positions before
//! the edit.

use std::collections::BTreeSet;

use crate::verifier::refs::{self, Axis, RefEdit, REF_ERR};
use crate::verifier::xml::{El, Node};

use super::cells::CellValue;
use super::scope::{EditScope, Obj};
use super::structure::mover;
use super::structured::{kill_dead_columns, DeadColumns};
use super::{parse_range, rid_attr, EResult, Workbook, WORKBOOK};

/// What column edits through tables changed besides the moved cells, for the edit's scope.
#[derive(Default)]
pub(crate) struct TableEffects {
    /// Cells whose formula lost a structured reference: (sheet name, row, col), after the edit.
    rewritten: BTreeSet<(String, u32, u32)>,
    /// Header cells of inserted columns: (sheet name, row, col), after the edit.
    cells: BTreeSet<(String, u32, u32)>,
    /// Sheets whose tables changed columns or calculated formulas.
    tables: BTreeSet<String>,
    /// Defined-name keys (`Sheet!Name` for a local name) whose formula changed.
    names: BTreeSet<String>,
    /// Header cells of inserted columns: (sheet part, row, col, name), after the edit.
    headers: Vec<(String, u32, u32, String)>,
}

/// A table the edit cuts through.
struct Hit {
    rid: String,
    part: String,
    names: Vec<String>,
    /// 0-based first and last column of the table.
    lo: u32,
    hi: u32,
    first_row: u32,
    last_row: u32,
    has_header: bool,
}

/// The lowest `ColumnN` names not in `taken` (case-insensitive), `n` of them.
pub(super) fn new_names(taken: &[String], n: u32) -> Vec<String> {
    let mut used: BTreeSet<String> = taken.iter().map(|s| s.to_lowercase()).collect();
    let mut out = vec![];
    let mut k = 1;
    while out.len() < n as usize {
        let name = format!("Column{k}");
        if used.insert(name.to_lowercase()) {
            out.push(name);
        }
        k += 1;
    }
    out
}

/// The columns a column insert/delete, or a shift of cells right or left, adds or removes:
/// (first 0-based column, count, insert). `None` for any other edit.
fn column_edit(edit: &RefEdit) -> Option<(u32, u32, bool)> {
    match edit {
        RefEdit::Insert {
            axis: Axis::Col,
            at,
            n,
            ..
        } => Some((*at, *n, true)),
        RefEdit::Delete {
            axis: Axis::Col,
            at,
            n,
            ..
        } => Some((*at, *n, false)),
        RefEdit::ShiftCells {
            axis: Axis::Col,
            at,
            n,
            delete,
            ..
        } => Some((*at, *n, !*delete)),
        _ => None,
    }
}

/// Renumbers (or drops, `None`) the `colId` of each `filterColumn` under `af`.
fn renumber_filter(af: &mut El, map: &dyn Fn(u32) -> Option<u32>) {
    af.children.retain_mut(|n| {
        let Node::El(e) = n else { return true };
        if e.local() != "filterColumn" {
            return true;
        }
        match e.get("colId").and_then(|v| v.parse::<u32>().ok()).map(map) {
            Some(Some(id)) => {
                e.set("colId", &id.to_string());
                true
            }
            Some(None) => false,
            None => true,
        }
    });
}

impl Workbook {
    /// Tables of sheet `part` that the column edit cuts through; refuses tables Excel
    /// links to a query or an XML map.
    fn table_hits(&mut self, part: &str, edit: &RefEdit) -> EResult<Vec<Hit>> {
        let mut out = vec![];
        for rel in self
            .rels_of(part)?
            .into_iter()
            .filter(|r| r.kind == "table")
        {
            let d = self.doc(&rel.target)?;
            let (a, b) = parse_range(d.root.get("ref").unwrap_or("A1"))?;
            // A shift of cells reaches a table only when its band holds the table's rows
            // (the preflight refused any other table it touches).
            let in_band = match edit {
                RefEdit::ShiftCells { band, .. } => band[0] <= a.row && b.row <= band[1],
                _ => true,
            };
            let hit = in_band
                && match column_edit(edit) {
                    Some((at, _, true)) => a.col < at && at <= b.col,
                    Some((at, n, false)) => a.col < at + n && at <= b.col,
                    None => false,
                };
            if !hit {
                continue;
            }
            let names: Vec<String> = ["displayName", "name"]
                .iter()
                .filter_map(|k| d.root.get(k).map(String::from))
                .collect();
            if d.root.get("tableType").is_some_and(|t| t != "worksheet") {
                return Err(format!(
                    "inserting or deleting columns through table '{}', which is linked to a query or an XML map, is not supported",
                    names.first().cloned().unwrap_or_default()
                ));
            }
            out.push(Hit {
                rid: rel.id.clone(),
                part: rel.target.clone(),
                names,
                lo: a.col,
                hi: b.col,
                first_row: a.row,
                last_row: b.row,
                has_header: d.root.get("headerRowCount") != Some("0"),
            });
        }
        Ok(out)
    }

    /// Updates the tables a column insert/delete on sheet `part` cuts through, before the
    /// cells move. No-op for other edits.
    pub(crate) fn edit_table_columns(&mut self, part: &str, edit: &RefEdit) -> EResult<()> {
        let (Some((at, n, insert)), Some(sheet)) = (column_edit(edit), edit.edited_sheet()) else {
            return Ok(());
        };
        let sheet = sheet.to_string();
        for hit in self.table_hits(part, edit)? {
            self.table_effects.tables.insert(sheet.clone());
            if insert {
                self.insert_table_columns(&hit, part, at, n)?;
                continue;
            }
            let whole = at <= hit.lo && hit.hi < at + n;
            let d = self.doc(&hit.part)?;
            let cols = d
                .root
                .child_mut("tableColumns")
                .ok_or("table without columns")?;
            let (from, to) = (at.max(hit.lo) - hit.lo, (at + n - 1).min(hit.hi) - hit.lo);
            let mut dead = vec![];
            let mut i = 0u32;
            cols.children.retain(|c| {
                let Node::El(e) = c else { return true };
                let keep = i < from || i > to;
                if !keep {
                    dead.push(e.get("name").unwrap_or("").to_lowercase());
                }
                i += 1;
                keep
            });
            let count = cols.els().count();
            cols.set("count", &count.to_string());
            let width = to - from + 1;
            let map = |id: u32| match id {
                id if id < from => Some(id),
                id if id <= to => None,
                id => Some(id - width),
            };
            if let Some(af) = d.root.child_mut("autoFilter") {
                renumber_filter(af, &map);
            }
            // Sort keys in a deleted column go (their ref would become #REF!).
            d.root.walk_mut(&mut |e| {
                if e.local() == "sortState" {
                    e.children.retain(|c| !matches!(c, Node::El(k) if k.local() == "sortCondition" && k.get("ref").is_some_and(|r| refs::edit_area(r, edit, true) == REF_ERR)));
                }
            });
            d.root.children.retain(|c| !matches!(c, Node::El(s) if s.local() == "sortState" && s.els().next().is_none()));
            if let Some(af) = d.root.child_mut("autoFilter") {
                af.children.retain(|c| !matches!(c, Node::El(s) if s.local() == "sortState" && s.els().next().is_none()));
            }
            self.touch(&hit.part);
            if whole {
                self.drop_table(part, &hit)?;
            }
            self.kill_structured(part, edit, &hit, &dead, whole)?;
        }
        Ok(())
    }

    fn insert_table_columns(&mut self, hit: &Hit, part: &str, at: u32, n: u32) -> EResult<()> {
        let d = self.doc(&hit.part)?;
        let cols = d
            .root
            .child_mut("tableColumns")
            .ok_or("table without columns")?;
        let taken: Vec<String> = cols
            .els()
            .filter_map(|c| c.get("name").map(String::from))
            .collect();
        let mut id = cols
            .els()
            .filter_map(|c| c.get("id").and_then(|v| v.parse::<u32>().ok()))
            .max()
            .unwrap_or(0);
        let names = new_names(&taken, n);
        let pos = (at - hit.lo) as usize;
        let el_pos = super::el_index(cols, pos).unwrap_or(cols.children.len());
        for (k, name) in names.iter().enumerate() {
            id += 1;
            cols.children.insert(
                el_pos + k,
                Node::El(
                    El::new("tableColumn")
                        .with_attr("id", &id.to_string())
                        .with_attr("name", name),
                ),
            );
        }
        let count = cols.els().count();
        cols.set("count", &count.to_string());
        let off = at - hit.lo;
        if let Some(af) = d.root.child_mut("autoFilter") {
            renumber_filter(af, &|c| Some(if c >= off { c + n } else { c }));
        }
        self.touch(&hit.part);
        if hit.has_header {
            for (k, name) in names.into_iter().enumerate() {
                self.table_effects.headers.push((
                    part.to_string(),
                    hit.first_row,
                    at + k as u32,
                    name,
                ));
            }
        }
        Ok(())
    }

    /// Removes a table whose columns were all deleted: its part, relationship and `tablePart`.
    fn drop_table(&mut self, part: &str, hit: &Hit) -> EResult<()> {
        let d = self.doc(part)?;
        if let Some(tp) = d.root.child_mut("tableParts") {
            tp.children.retain(
                |c| !matches!(c, Node::El(e) if rid_attr(e).as_deref() == Some(hit.rid.as_str())),
            );
            let k = tp.els().count();
            tp.set("count", &k.to_string());
        }
        d.root.children.retain(
            |c| !matches!(c, Node::El(e) if e.local() == "tableParts" && e.els().next().is_none()),
        );
        self.touch(part);
        self.remove_rel(part, &hit.rid)?;
        self.remove_part(&hit.part)
    }

    /// Structured references to the deleted columns (or the deleted table) become `#REF!`
    /// in cell formulas, defined names and table formulas across the workbook.
    fn kill_structured(
        &mut self,
        part: &str,
        edit: &RefEdit,
        hit: &Hit,
        dead: &[String],
        whole: bool,
    ) -> EResult<()> {
        let d = DeadColumns {
            table: &hit.names,
            columns: dead,
            whole,
        };
        let inside = |r: u32, c: u32| {
            (hit.lo..=hit.hi).contains(&c) && (hit.first_row..=hit.last_row).contains(&r)
        };
        let mv = mover(edit);
        let sheets = self.sheets()?;
        for s in &sheets {
            if s.part.is_empty() || !self.has_part(&s.part) {
                continue;
            }
            let on = s.part == part;
            let doc = self.doc(&s.part)?;
            let mut hits = vec![];
            if let Some(sd) = doc.root.child_mut("sheetData") {
                for row in sd.els_mut() {
                    for c in row.els_mut() {
                        let Some(p) = c.get("r").and_then(refs::parse_cell) else {
                            continue;
                        };
                        let Some(f) = c.child_mut("f") else { continue };
                        let t = f.text();
                        let nt = kill_dead_columns(&t, &d, on && inside(p.row, p.col));
                        if nt != t {
                            f.set_text(&nt);
                            hits.push((p.row, p.col));
                        }
                    }
                }
            }
            if !hits.is_empty() {
                self.formulas_changed = true;
                self.touch(&s.part);
            }
            for (r, c) in hits {
                let pos = if on { mv(r, c) } else { Some((r, c)) };
                if let Some((r, c)) = pos {
                    self.table_effects.rewritten.insert((s.name.clone(), r, c));
                }
            }
            for rel in self
                .rels_of(&s.part)?
                .into_iter()
                .filter(|r| r.kind == "table")
            {
                if !self.has_part(&rel.target) {
                    continue;
                }
                let own = rel.target == hit.part;
                let t = self.doc(&rel.target)?;
                let mut changed = false;
                t.root.walk_mut(&mut |x| {
                    if matches!(x.local(), "calculatedColumnFormula" | "totalsRowFormula") {
                        let f = x.text();
                        let nf = kill_dead_columns(&f, &d, own);
                        if nf != f {
                            x.set_text(&nf);
                            changed = true;
                        }
                    }
                });
                if changed {
                    self.touch(&rel.target);
                    self.table_effects.tables.insert(s.name.clone());
                }
            }
        }
        let wb = self.doc(WORKBOOK)?;
        let mut names = vec![];
        if let Some(dn) = wb.root.child_mut("definedNames") {
            for e in dn.els_mut() {
                let t = e.text();
                let nt = kill_dead_columns(&t, &d, false);
                if nt != t {
                    e.set_text(&nt);
                    names.push((
                        e.get("name").unwrap_or("").to_string(),
                        e.get("localSheetId").and_then(|v| v.parse::<usize>().ok()),
                    ));
                }
            }
        }
        if !names.is_empty() {
            self.touch(WORKBOOK);
        }
        for (name, local) in names {
            let key = match local.and_then(|i| sheets.get(i)) {
                Some(s) => format!("{}!{name}", s.name),
                None => name,
            };
            self.table_effects.names.insert(key);
        }
        Ok(())
    }

    /// Writes the header cells of inserted table columns, after the cells moved.
    pub(crate) fn write_table_headers(&mut self) -> EResult<()> {
        let heads = std::mem::take(&mut self.table_effects.headers);
        for (part, r, c, name) in heads {
            self.write_cells(&part, &[(r, c, CellValue::Text(name), None)])?;
            let sheet = self
                .sheets()?
                .into_iter()
                .find(|s| s.part == part)
                .map(|s| s.name);
            if let Some(s) = sheet {
                self.table_effects.cells.insert((s, r, c));
            }
        }
        Ok(())
    }

    /// Declares what the table side of a column edit changed in `scope`.
    pub(crate) fn declare_table_effects(&mut self, scope: &mut EditScope) {
        let fx = std::mem::take(&mut self.table_effects);
        for (s, r, c) in fx.cells {
            scope.cell(&s, r, c);
        }
        for (s, r, c) in fx.rewritten {
            scope.rewritten_cell(&s, r, c);
        }
        for s in fx.tables {
            scope.object(&s, Obj::Tables);
        }
        scope.names.extend(fx.names);
    }
}

#[cfg(test)]
#[path = "table_cols_tests.rs"]
mod tests;
