//! Display values of formulas the file left without a cached result.
//!
//! Writers that do not calculate (openpyxl, which writes an empty `<v/>` after every
//! formula) leave formula cells without a value; Excel recalculates on open,
//! a reader that shows cached values shows nothing. The viewer computes those cells with the
//! engine's evaluator ([`crate::evaluator`]) for display only: the file is never written.
//!
//! # Rule
//!
//! Only formula cells **without** a cached value (no `<v>`, or an empty `<v/>`) are
//! computed. A cached value is shown as stored, `fullCalcOnLoad="1"` or not: Excel and
//! AMBA's own engine set that flag while also storing exact results (the engine sets it on
//! every save), so recomputing every formula under it would cost each large workbook AMBA
//! ever edited and could replace Excel's results with the evaluator's.
//!
//! # Cost
//!
//! Nothing runs for a sheet whose formulas all have values (the parser counts the others).
//! Otherwise one evaluation runs when the sheet is first read, over the sheet and the sheets
//! its uncomputed formulas refer to (transitively), within the evaluator's budgets
//! ([`crate::evaluator::EVAL_TIME_BUDGET`]) and at most [`MAX_COMPUTE_CELLS`] cells. The
//! results are kept with the parsed sheet, i.e. for this version of the file ([`super::ViewWorkbook`]
//! is cached per path, modification time and size), and serve every sheet of that evaluation.
//!
//! A formula that is stored for one value takes the cell of its own row or column from a range where
//! one value is needed, as after an edit; an array formula takes the whole range.
//!
//! A cell the evaluator cannot compute shows [`NOT_COMPUTED`] with the reason (the unknown
//! function, …); an Excel error it can tell (`#N/A` from a `MATCH` that finds nothing) shows
//! as that error.

use std::borrow::Cow;
use std::cell::OnceCell;
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

use super::{
    read_part, read_rels, rels_part_of, CellValue, LayoutTable, SheetKind, ViewSheet, ViewWorkbook,
};
use crate::evaluator::{evaluate_workbook, sheet_key, SheetGrid, Val};
use crate::xlsx::names::{in_table, Names};
use crate::xlsx::structured_eval::{resolve, TableRefs};

/// What a formula cell shows when AMBA could not compute it.
pub const NOT_COMPUTED: &str = "#AMBA?";
/// Most cells (all sheets of one evaluation) AMBA reads to compute display values.
pub const MAX_COMPUTE_CELLS: usize = 2_000_000;

/// A value AMBA computed for display.
#[derive(Clone, Debug, PartialEq)]
pub enum ComputedValue {
    /// A number.
    Number(f64),
    /// A text.
    Text(String),
    /// A logical (`=A1>2`), shown `TRUE`/`FALSE`.
    Bool(bool),
    /// An Excel error literal (`#N/A`), or [`NOT_COMPUTED`].
    Error(&'static str),
}

/// A formula cell whose value AMBA computed because the file has none.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct ComputedCell {
    /// The value shown.
    pub value: ComputedValue,
    /// Why there is no value (`unsupported function LOOKUP`); `None` when it was computed.
    pub note: Option<String>,
}

/// The computed cells of one sheet, by 0-based (row, col).
#[derive(Clone, Debug, Default)]
pub struct Computed {
    pub(super) cells: HashMap<(u32, u32), ComputedCell>,
}

impl ComputedCell {
    pub(super) fn value(&self) -> CellValue<'_> {
        match &self.value {
            ComputedValue::Number(n) => CellValue::Number(*n),
            ComputedValue::Text(t) => CellValue::Text(t),
            ComputedValue::Bool(b) => CellValue::Bool(*b),
            ComputedValue::Error(e) => CellValue::Error(e),
        }
    }
}

/// The tables of every sheet, read when a formula or a defined name first needs them. They come from
/// their own small parts: no sheet is parsed for them.
pub(super) struct AllTables<'a> {
    wb: &'a ViewWorkbook,
    read: OnceCell<Vec<TableRefs>>,
}

impl<'a> AllTables<'a> {
    pub(super) fn of(wb: &'a ViewWorkbook) -> Self {
        Self {
            wb,
            read: OnceCell::new(),
        }
    }

    fn get(&self) -> &[TableRefs] {
        self.read.get_or_init(|| self.wb.all_tables())
    }

    /// `formula` of a cell of `sheet` with its structured references as cells.
    pub(super) fn resolve<'f>(
        &self,
        formula: Cow<'f, str>,
        sheet: &str,
        (row, col): (u32, u32),
    ) -> Cow<'f, str> {
        if formula.contains('[') {
            resolve(&formula, sheet, row, col, self.get()).into()
        } else {
            formula
        }
    }
}

impl ViewWorkbook {
    /// The defined names as a calculation reads them.
    pub(super) fn names(&self, tables: &AllTables<'_>) -> Names {
        let names = self.defined_names.iter();
        let tables = if names.clone().any(|n| in_table(&n.value)) {
            tables.get()
        } else {
            &[]
        };
        Names::new(
            names.map(|n| (&*n.name, n.local_sheet, &*n.value)),
            &self.sheet_names(),
            tables,
            self.clock().is_some(),
        )
    }

    fn all_tables(&self) -> Vec<TableRefs> {
        let mut archive = self.archive.clone();
        let mut out = Vec::new();
        for entry in &self.sheets {
            let Some(part) = &entry.part else { continue };
            for rel in read_rels(&mut archive, &rels_part_of(part)).unwrap_or_default() {
                if !rel.ty.ends_with("/table") {
                    continue;
                }
                let xml = read_part(&mut archive, &rel.target).ok().flatten();
                let table = xml.and_then(|xml| LayoutTable::parse(&xml));
                out.extend(table.map(|t| TableRefs::from_layout(&entry.name, &t)));
            }
        }
        out
    }

    /// Computes the uncached formulas of sheet `index` and of every sheet the evaluation
    /// reaches, storing the results in each sheet not computed yet.
    pub(super) fn compute_values(&self, index: usize) {
        let _one_at_a_time = self.compute_lock.lock().unwrap_or_else(|p| p.into_inner());
        let Ok(first) = self.loaded_sheet(index) else {
            return;
        };
        if first.computed.get().is_some() {
            return;
        }
        let keys: Vec<String> = self.sheets.iter().map(|s| sheet_key(&s.name)).collect();
        let tables = AllTables::of(self);
        let names = self.names(&tables);
        // The sheets the uncomputed formulas need, transitively.
        let mut order: Vec<(usize, Arc<ViewSheet>)> = Vec::new();
        let mut queue = VecDeque::from([index]);
        let mut seen = vec![false; self.sheets.len()];
        seen[index] = true;
        let mut cells = 0usize;
        let mut too_large = false;
        while let Some(i) = queue.pop_front() {
            if self.sheets[i].kind != SheetKind::Worksheet {
                continue;
            }
            let Ok(sheet) = self.loaded_sheet(i) else {
                continue;
            };
            cells += sheet.cell_count();
            if cells > MAX_COMPUTE_CELLS {
                too_large = true;
                break;
            }
            for (r, c, f) in sheet.uncached_formulas() {
                let own = &self.sheets[i].name;
                let f = tables.resolve(f, own, (r, c));
                let f = names.resolve(&f, own);
                for name in crate::verifier::refs::referenced_sheets(&f) {
                    let key = sheet_key(&name);
                    if let Some(j) = keys.iter().position(|k| *k == key) {
                        if !seen[j] {
                            seen[j] = true;
                            queue.push_back(j);
                        }
                    }
                }
            }
            order.push((i, sheet));
        }
        if too_large {
            let why = format!(
                "the workbook is too large to compute here (over {MAX_COMPUTE_CELLS} cells)"
            );
            let _ = first.computed.set(Arc::new(failed_all(&first, &why)));
            return;
        }

        let mut grids: Vec<SheetGrid> = order
            .iter()
            .map(|(i, s)| grid_of(&self.sheets[*i].name, s, &tables, &names))
            .collect();
        for ((_, s), g) in order.iter().zip(grids.iter_mut()) {
            Self::mark_filtered(s, g);
            g.date1904 = self.date1904;
            g.set_clock(self.clock());
        }
        evaluate_workbook(&mut grids);
        for ((_, sheet), grid) in order.iter().zip(&grids) {
            if sheet.uncached == 0 || sheet.computed.get().is_some() {
                continue;
            }
            let mut out = Computed::default();
            for (r, c, _) in sheet.uncached_formulas() {
                out.cells
                    .insert((r, c), result_of(grid, r as usize + 1, c as usize + 1));
            }
            let _ = sheet.computed.set(Arc::new(out));
        }
    }
}

fn failed_all(sheet: &ViewSheet, why: &str) -> Computed {
    let mut out = Computed::default();
    for (r, c, _) in sheet.uncached_formulas() {
        out.cells.insert(
            (r, c),
            ComputedCell {
                value: ComputedValue::Error(NOT_COMPUTED),
                note: Some(why.to_string()),
            },
        );
    }
    out
}

impl ViewWorkbook {
    /// Marks the hidden rows of `grid` that a filter hides (the data rows of the sheet's
    /// AutoFilter or of a table filter with a filtered column), for `SUBTOTAL`. Only read
    /// when the sheet has hidden rows and an uncached `SUBTOTAL` to compute.
    fn mark_filtered(sheet: &ViewSheet, grid: &mut SheetGrid) {
        if grid.hidden_rows.is_empty()
            || !sheet
                .uncached_formulas()
                .any(|(_, _, f)| f.to_ascii_uppercase().contains("SUBTOTAL("))
        {
            return;
        }
        Self::filter_rows(sheet, grid);
    }

    /// Tells `grid` which of its hidden rows a filter of `sheet` hides.
    pub(super) fn filter_rows(sheet: &ViewSheet, grid: &mut SheetGrid) {
        for t in &sheet.tables {
            if let (true, false, Some(d)) =
                (t.auto_filter, t.filtered_cols.is_empty(), t.data_range())
            {
                grid.filter_rows(d.first_row as usize + 1, d.last_row as usize + 1);
            }
        }
        if let Some(f) = sheet.auto_filter() {
            if !f.columns.is_empty() && f.range.first_row < f.range.last_row {
                grid.filter_rows(
                    f.range.first_row as usize + 2,
                    f.range.last_row as usize + 1,
                );
            }
        }
    }
}

pub(super) fn result_of(grid: &SheetGrid, row: usize, col: usize) -> ComputedCell {
    let value = match grid.formula_value(row, col) {
        Some(Val::Num(n)) => ComputedValue::Number(n),
        Some(Val::Text(t)) => ComputedValue::Text(t),
        Some(Val::Bool(b)) => ComputedValue::Bool(b),
        Some(Val::Empty) => ComputedValue::Number(0.0),
        None => match grid.formula_error(row, col) {
            Some(e) => ComputedValue::Error(e),
            None => {
                let why = grid
                    .issues
                    .get(&(row, col))
                    .cloned()
                    .unwrap_or_else(|| "not computable here".into());
                return ComputedCell {
                    value: ComputedValue::Error(NOT_COMPUTED),
                    note: Some(why),
                };
            }
        },
    };
    ComputedCell { value, note: None }
}

/// The sheet as the evaluator's grid (1-based): stored values, cached formula results, and
/// the formulas without one, to be evaluated.
fn grid_of(name: &str, sheet: &ViewSheet, tables: &AllTables<'_>, names: &Names) -> SheetGrid {
    let mut g = SheetGrid::named(name);
    g.hidden_rows.extend(
        sheet
            .row_metas()
            .iter()
            .filter(|(_, m)| m.hidden || m.height == Some(0.0))
            .map(|(r, _)| *r as usize + 1),
    );
    for cell in sheet.raw_cells() {
        let (r, c) = (cell.row as usize + 1, cell.col as usize + 1);
        match (cell.formula, cell.value) {
            (_, CellValue::Error(e)) => g.set_error(r, c, e),
            (Some(f), v) => {
                // Structured references (`[@Qty]`, `Sales[Amount]`) read as cell references.
                let f = tables.resolve(f, name, (cell.row, cell.col));
                let raw = format!("={}", names.resolve(&f, name));
                match v {
                    // Stored for one value, as every formula that is no array.
                    CellValue::Empty if !sheet.arrays().contains_key(&(cell.row, cell.col)) => {
                        g.set_plain_formula(r, c, raw)
                    }
                    CellValue::Empty => g.set_formula(r, c, raw, None),
                    CellValue::Number(n) => g.set_formula(r, c, raw, Some(n)),
                    CellValue::Bool(b) => g.set_formula_bool(r, c, raw, b),
                    CellValue::Text(t) => g.set_formula_text(r, c, raw, t.to_string()),
                    CellValue::Error(_) => unreachable!("matched above"),
                }
            }
            (None, CellValue::Number(n)) => g.set_number(r, c, n),
            (None, CellValue::Bool(b)) => g.set_bool(r, c, b),
            (None, CellValue::Text(t)) => g.set_text(r, c, t.to_string()),
            (None, CellValue::Empty) => {}
        }
    }
    g
}
