//! A fast cell edit ([`crate::xlsx::cell_patch::edit_cells_fast`]) applied to a parsed
//! [`ViewSheet`] in memory, so an open view follows the edit without parsing the sheet again.
//! The result reads exactly as a parse of the edited file would: the same cells, runs of
//! empty cells, ranges, row heights and dimension.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, OnceLock};

use super::{blanks, Cell, CellRange, Raw, SharedStrings, ViewSheet, NO_FORMULA, SHARED_BIT};
use crate::xlsx::style_table::StyleTable;

/// A cell with a value or a formula (it counts in [`ViewSheet::value_range`]).
fn has_value(c: &Cell) -> bool {
    !matches!(c.value, Raw::Empty) || c.formula != NO_FORMULA
}

/// A formula the file left without a cached value.
fn pending(c: &Cell) -> bool {
    c.formula != NO_FORMULA && matches!(c.value, Raw::Empty)
}

/// Whether `p` lies on the border of `range` (removing a cell there may shrink it).
fn on_edge(range: Option<CellRange>, p: (u32, u32)) -> bool {
    range.is_some_and(|r| {
        p.0 == r.first_row || p.0 == r.last_row || p.1 == r.first_col || p.1 == r.last_col
    })
}

impl ViewSheet {
    /// Whether `c` counts in [`ViewSheet::shown_range`] (the test of `measure_shown` for one
    /// cell): a value or a formula, or an empty cell whose style draws and differs from its
    /// place's row or column style.
    fn shows(&self, c: &Cell, draws: &impl Fn(u32) -> bool) -> bool {
        has_value(c)
            || (draws(c.style)
                && blanks::visible_blanks(
                    &self.cols,
                    self.row_meta(c.row).and_then(|m| m.style),
                    c.col,
                    c.col,
                    c.style,
                )
                .is_some())
    }

    /// Whether the parts of the sheet's head a cell edit leaves alone are `other`'s: the
    /// held sheet was read from the file the edit started from.
    pub(in crate::xlsx::view) fn same_head(&self, other: &ViewSheet) -> bool {
        self.dimension == other.dimension
            && self.cols == other.cols
            && self.frozen == other.frozen
            && self.zoom == other.zoom
            && self.show_grid_lines == other.show_grid_lines
            && self.rows_hidden_by_default == other.rows_hidden_by_default
            && self.default_row_height_set == other.default_row_height_set
    }

    /// A copy of this laid-out sheet with an edit's cells written over it.
    ///
    /// `edit` is the edited sheet's head (its new `<dimension>`) and only the cells the edit
    /// wrote or recalculated, parsed against the edited workbook's shared strings `sst`
    /// (this sheet's strings plus those the edit appended). `new_rows` (0-based) are the rows
    /// the edit inserted; their `<row>` attributes come from `edit`. `table` resolves the
    /// edited workbook's styles (fonts for row heights, fills and borders for the shown
    /// range).
    ///
    /// Cell strings and formulas of `edit` are appended to the sheet's own; those of the
    /// replaced cells stay unused until the sheet is parsed again. The used range and the
    /// value and shown ranges grow with the edit; when a cell that counted in one of them
    /// stops counting on its border, that range is measured again over every cell. The rows
    /// of the edited cells get their automatic heights again; formula display values the
    /// file leaves uncached are computed again on first use, as for a parsed sheet.
    ///
    /// `Err` (the reason) when the edit's shared formulas disagree with this sheet's.
    pub(in crate::xlsx::view) fn with_cell_patch(
        &self,
        edit: &ViewSheet,
        new_rows: &BTreeSet<u32>,
        sst: Arc<SharedStrings>,
        table: &StyleTable,
    ) -> Result<ViewSheet, &'static str> {
        // The edit never writes a shared formula's master; a recalculated master keeps its
        // text and place.
        for (si, &(r, c, t)) in &edit.shared {
            match self.shared.get(si) {
                Some(&(r0, c0, t0))
                    if (r0, c0) == (r, c) && self.pool.get(t0) == edit.pool.get(t) => {}
                _ => return Err("a shared formula of the edit is not the sheet's"),
            }
        }
        let pool_off = self.pool.ends.len() as u32;
        let formula_off = self.formulas.len() as u32;
        let mut pool = self.pool.clone();
        for i in 0..edit.pool.ends.len() {
            pool.push(edit.pool.get(i as u32));
        }
        let mut formulas = self.formulas.clone();
        formulas.extend(edit.formulas.iter().map(|&p| p + pool_off));

        let mut cells = BTreeMap::new();
        for c in edit.cells.iter() {
            let value = match c.value {
                Raw::Local(i) => Raw::Local(i + pool_off),
                Raw::Error(i) => Raw::Error(i + pool_off),
                v => v,
            };
            let formula = if c.formula == NO_FORMULA || c.formula & SHARED_BIT != 0 {
                c.formula
            } else {
                c.formula + formula_off
            };
            cells.insert(
                (c.row, c.col),
                Cell {
                    value,
                    formula,
                    ..c
                },
            );
        }

        let mut uncached = i64::from(self.uncached);
        for (&(r, c), cell) in &cells {
            if self.cells.get(r, c).is_some_and(|b| pending(&b)) {
                uncached -= 1;
            }
            if pending(cell) {
                uncached += 1;
            }
        }
        let mut rows_file = self.rows_file.clone();
        for (r, m) in &edit.rows_file {
            if new_rows.contains(r) {
                if let Err(i) = rows_file.binary_search_by_key(r, |x| x.0) {
                    rows_file.insert(i, (*r, m.clone()));
                }
            }
        }

        let mut arrays = self.arrays.clone();
        arrays.retain(|at, _| !cells.contains_key(at));
        arrays.extend(&edit.arrays);
        let mut asked = self.asked.clone();
        asked.retain(|at| !cells.contains_key(at));
        asked.extend(&edit.asked);

        let mut s = ViewSheet {
            sst,
            hyperlinks: self.hyperlinks.clone(),
            cells: self.cells.spliced(&cells),
            pool,
            formulas,
            shared: self.shared.clone(),
            arrays,
            asked,
            dimension: edit.dimension,
            used: self.used,
            values: self.values,
            merges: self.merges.clone(),
            cols: self.cols.clone(),
            rows: self.rows.clone(),
            rows_file,
            shown: self.shown,
            styled_empty: None,
            zoom: self.zoom,
            default_row_height: self.default_row_height,
            default_row_height_set: self.default_row_height_set,
            default_col_width: self.default_col_width,
            base_col_width: self.base_col_width,
            rows_hidden_by_default: self.rows_hidden_by_default,
            mdw: self.mdw,
            date1904: self.date1904,
            frozen: self.frozen.clone(),
            show_grid_lines: self.show_grid_lines,
            cf_xml: self.cf_xml.clone(),
            number_text_ignored: self.number_text_ignored.clone(),
            cf: OnceLock::new(),
            cf_stats: OnceLock::new(),
            rule_cells: Default::default(),
            outside: self.outside.clone(),
            areas: self.areas.clone(),
            tables: self.tables.clone(),
            // A cell splice never changes the sheet's <autoFilter>.
            auto_filter: self.auto_filter.clone(),
            print_xml: self.print_xml.clone(),
            print: OnceLock::new(),
            uncached: u32::try_from(uncached.max(0)).unwrap_or(0),
            computed: OnceLock::new(),
            marks: self.marks.carried(|at| !cells.contains_key(at)),
            clock: self.clock,
            live: OnceLock::new(),
        };
        let edited_rows: BTreeSet<u32> = cells.keys().map(|p| p.0).collect();
        s.refit_rows(table, &edited_rows);

        let draws = |xf: u32| table.style(xf).draws();
        let (mut used, mut values, mut shown) = (self.used, self.values, self.shown);
        let (mut values_again, mut shown_again) = (false, false);
        for (&p, cell) in &cells {
            let before = self.cells.get(p.0, p.1);
            CellRange::grow(&mut used, p.0, p.1);
            if has_value(cell) {
                CellRange::grow(&mut values, p.0, p.1);
            } else if before.is_some_and(|b| has_value(&b)) && on_edge(self.values, p) {
                values_again = true;
            }
            if s.shows(cell, &draws) {
                CellRange::grow(&mut shown, p.0, p.1);
            } else if before.is_some_and(|b| self.shows(&b, &draws)) && on_edge(self.shown, p) {
                shown_again = true;
            }
        }
        s.used = used;
        s.values = values;
        s.shown = shown;
        if values_again {
            let mut v = None;
            for c in s.cells.stored().filter(has_value) {
                CellRange::grow(&mut v, c.row, c.col);
            }
            s.values = v;
        }
        if shown_again {
            s.measure_shown(draws);
        }
        Ok(s)
    }

    /// The runs of empty cells: row, first and last column, style (tests).
    #[cfg(test)]
    pub(in crate::xlsx::view) fn blank_runs_for_tests(&self) -> Vec<(u32, u32, u32, u32)> {
        self.cells.blank_runs().collect()
    }
}
