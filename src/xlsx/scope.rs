//! What an op batch declared it would change. The verification gate builds the expected
//! workbook from the original + these declarations; anything else that differs in the
//! output is a change outside the requested scope and the output is rejected.

use std::collections::{BTreeMap, BTreeSet};

use crate::verifier::refs::{self, RefEdit};

/// Per-sheet object families an op may change.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[non_exhaustive]
pub enum Obj {
    /// Conditional formats (including their x14 extension ranges).
    CondFormats,
    /// Data validations.
    Validations,
    /// Merged ranges.
    Merges,
    /// Column widths and column formats.
    ColWidths,
    /// Charts and their drawing anchors.
    Charts,
    /// Excel tables.
    Tables,
    /// Print settings (`pageSetup`, `printOptions`, `pageMargins`, `sheetPr/pageSetUpPr`).
    PageSetup,
    /// Cell comments (their cell references; the owner's sort moves them with their row).
    Comments,
    /// The frozen pane of the sheet view.
    FreezePane,
    /// Pivot tables (a refresh rewrote their items and location).
    Pivots,
    /// Column and row formats (`<col style>`, `<row s customFormat>`) of a whole-column,
    /// whole-row or whole-sheet format; column widths may gain the sheet default.
    AxisFormats,
    /// The cells whose numbers stored as text are not marked (`<ignoredErrors>`). The verifier's model
    /// does not hold them.
    IgnoredErrors,
}

/// One declared step, replayed on the original in order.
#[derive(Clone, Debug)]
pub enum Step {
    /// A structural edit (insert/delete rows or columns, rename/delete a sheet, …) that
    /// shifts references.
    Edit(RefEdit),
    /// A sheet created by the batch, by its final name.
    AddSheet(String),
}

/// The declared effect of an op batch, filled by each op as it is applied. Rows and
/// columns are 0-based; sheets are keyed by exact name.
#[derive(Clone, Debug, Default)]
pub struct EditScope {
    /// Structural steps in batch order.
    pub steps: Vec<Step>,
    /// Cells allowed to differ, in final coordinates: sheet → {(row, col)}.
    pub cells: BTreeMap<String, BTreeSet<(u32, u32)>>,
    /// Object families allowed to differ, per sheet.
    pub objects: BTreeSet<(String, Obj)>,
    /// Defined-name keys as the verifier model writes them (`Name`, `Sheet!Name`).
    pub names: BTreeSet<String>,
    /// Pivot cache definitions may differ (a resized table moved their source).
    pub pivot_caches: bool,
    /// Sheets created by the batch (verified for formula sanity only).
    pub new_sheets: BTreeSet<String>,
    /// The tab order may differ (a sheet was moved); the sheets' contents may not.
    pub sheets_moved: bool,
    /// Declared cells whose formula a structural edit rewrote rather than the batch wrote
    /// (a structured reference to a deleted table column became `#REF!`, as in Excel):
    /// taken from the output like [`Self::cells`], but not checked as written formulas.
    pub rewritten: BTreeMap<String, BTreeSet<(u32, u32)>>,
}

/// `set` after inserting or deleting `n` rows/cols at `at` on `axis`.
fn move_cells(
    set: &BTreeSet<(u32, u32)>,
    axis: refs::Axis,
    at: u32,
    n: u32,
    insert: bool,
) -> BTreeSet<(u32, u32)> {
    set.iter()
        .filter_map(|&(r, c)| {
            let v = if axis == refs::Axis::Row { r } else { c };
            let nv = if insert {
                Some(if v >= at { v + n } else { v })
            } else {
                refs::delete_index(v, at, n)
            };
            nv.map(|nv| {
                if axis == refs::Axis::Row {
                    (nv, c)
                } else {
                    (r, nv)
                }
            })
        })
        .collect()
}

impl EditScope {
    /// Declares that 0-based cell `(row, col)` of `sheet` may change.
    pub fn cell(&mut self, sheet: &str, row: u32, col: u32) {
        self.cells
            .entry(sheet.to_string())
            .or_default()
            .insert((row, col));
    }

    /// Declares a cell whose formula a structural edit rewrote (see [`Self::rewritten`]).
    pub fn rewritten_cell(&mut self, sheet: &str, row: u32, col: u32) {
        self.cell(sheet, row, col);
        self.rewritten
            .entry(sheet.to_string())
            .or_default()
            .insert((row, col));
    }

    /// Declares that object family `o` of `sheet` may change.
    pub fn object(&mut self, sheet: &str, o: Obj) {
        self.objects.insert((sheet.to_string(), o));
    }

    /// Records a sheet created by the batch; its contents are checked for formula sanity
    /// only, not diffed.
    pub fn add_sheet(&mut self, name: &str) {
        self.steps.push(Step::AddSheet(name.to_string()));
        self.new_sheets.insert(name.to_string());
    }

    /// Record a structural edit and move already-declared cells with it.
    pub fn edit(&mut self, e: RefEdit) {
        match &e {
            RefEdit::Rename { from, to } => {
                for map in [&mut self.cells, &mut self.rewritten] {
                    if let Some(c) = map.remove(from) {
                        map.insert(to.clone(), c);
                    }
                }
                self.objects = std::mem::take(&mut self.objects)
                    .into_iter()
                    .map(|(s, o)| (if &s == from { to.clone() } else { s }, o))
                    .collect();
                if self.new_sheets.remove(from) {
                    self.new_sheets.insert(to.clone());
                }
                self.names = std::mem::take(&mut self.names)
                    .into_iter()
                    .map(|k| match k.strip_prefix(&format!("{from}!")) {
                        Some(rest) => format!("{to}!{rest}"),
                        None => k,
                    })
                    .collect();
            }
            RefEdit::DeleteSheet { name } => {
                self.cells.remove(name);
                self.rewritten.remove(name);
                self.objects.retain(|(s, _)| s != name);
                self.new_sheets.remove(name);
            }
            RefEdit::Insert { sheet, axis, at, n } | RefEdit::Delete { sheet, axis, at, n } => {
                let insert = matches!(e, RefEdit::Insert { .. });
                for map in [&mut self.cells, &mut self.rewritten] {
                    if let Some(set) = map.get_mut(sheet) {
                        *set = move_cells(set, *axis, *at, *n, insert);
                    }
                }
            }
            RefEdit::ShiftCells { sheet, .. } => {
                let mv = super::structure::mover(&e);
                for map in [&mut self.cells, &mut self.rewritten] {
                    if let Some(set) = map.get_mut(sheet) {
                        *set = set.iter().filter_map(|&(r, c)| mv(r, c)).collect();
                    }
                }
            }
            // Nothing moves; areas ending at the old last row grow (`append_rows`).
            // Nothing moves either: a cut and paste declares the cells it writes and clears.
            RefEdit::Translate { .. } | RefEdit::Extend { .. } | RefEdit::Move { .. } => {}
        }
        // A sheet created in this batch is not in the original: its edits are not replayed.
        if e.edited_sheet()
            .is_some_and(|s| self.new_sheets.contains(s))
        {
            return;
        }
        if let RefEdit::Rename { from, .. } = &e {
            if self
                .steps
                .iter()
                .any(|s| matches!(s, Step::AddSheet(n) if n == from))
            {
                for s in self.steps.iter_mut() {
                    if let Step::AddSheet(n) = s {
                        if n == from {
                            if let RefEdit::Rename { to, .. } = &e {
                                *n = to.clone();
                            }
                        }
                    }
                }
                return;
            }
        }
        self.steps.push(Step::Edit(e));
    }
}
