//! Cell and range references of a formula (split from evaluator.rs, TASK-564): this
//! sheet's cells are evaluated on demand, other sheets' come from their snapshots. A formula
//! that waits for a value yields none (no partial sums) and notes which cell it needs.

use super::{
    col_idx_to_letters, numeric_text, parse_cell_ref, parse_col_ref, sheet_key, split_sheet_prefix,
    CellEntry, Parser, Val, EXCEL_MAX_ROW, MAX_RANGE_CELLS,
};

impl Parser<'_> {
    /// Resolves a sheet prefix: `None` = this sheet, `Some(key)` = another sheet.
    /// `Err` when the prefix names a sheet that is not known.
    pub(super) fn target_sheet(&self, sheet: Option<String>) -> Result<Option<String>, ()> {
        let Some(sheet) = sheet else { return Ok(None) };
        let key = sheet_key(&sheet);
        if self.grid.name.as_deref().map(sheet_key).as_deref() == Some(key.as_str()) {
            return Ok(None);
        }
        if self.grid.external.contains_key(&key) {
            Ok(Some(key))
        } else {
            Err(())
        }
    }

    pub(super) fn cell_value(&mut self, ident: &str) -> Option<Val> {
        let (sheet, cell) = split_sheet_prefix(ident);
        let Some((col, row)) = parse_cell_ref(cell) else {
            self.note(format!("unknown name {ident}"));
            return None;
        };
        let target = match self.target_sheet(sheet.clone()) {
            Ok(t) => t,
            Err(()) => {
                self.note(format!("unknown sheet {}", sheet.unwrap_or_default()));
                return None;
            }
        };
        match target {
            None => {
                let v = self.grid.evaluate_value(row, col, self.visited);
                if v.is_none() {
                    let error = self.grid.errors.get(&(row, col)).copied();
                    self.takes_error(error);
                    let inner = self.grid.issues.get(&(row, col)).cloned();
                    let at = format!("{}{row}", col_idx_to_letters(col));
                    self.note(match inner {
                        Some(i) if i.starts_with("needs ") => i,
                        Some(i) => format!("needs {at} ({i})"),
                        None => format!("needs {at}"),
                    });
                }
                v
            }
            Some(key) => {
                let ext = self.grid.external.get(&key)?;
                if let Some(e) = ext.errors.get(&(row, col)).copied() {
                    self.takes_error(Some(e));
                    return None;
                }
                if ext.pending.contains(&(row, col)) {
                    self.note(format!("needs {}", ident.trim_start_matches('$')));
                    return None;
                }
                if let Some(b) = ext.bools.get(&(row, col)) {
                    return Some(Val::Bool(*b));
                }
                Some(
                    match (ext.texts.get(&(row, col)), ext.values.get(&(row, col))) {
                        (Some(t), _) => Val::Text(t.clone()),
                        (None, Some(n)) => Val::Num(*n),
                        (None, None) => Val::Empty,
                    },
                )
            }
        }
    }

    /// Numbers of the non-empty cells of a range (texts and text results of formulas are
    /// skipped, as `SUM` does; a text cell that reads as a number counts). Ranges are
    /// clamped to the target sheet's used range (cells outside it are empty), and refused
    /// beyond [`MAX_RANGE_CELLS`]. Logicals are skipped too.
    pub(super) fn range_values(&mut self, start_ident: &str, end_ident: &str) -> Option<Vec<f64>> {
        self.range_values_of(start_ident, end_ident, false)
    }

    /// Like [`Self::range_values`]; with `logicals` (`AND`, `OR`) a `TRUE`/`FALSE` cell
    /// counts as 1/0.
    pub(super) fn range_values_of(
        &mut self,
        start_ident: &str,
        end_ident: &str,
        logicals: bool,
    ) -> Option<Vec<f64>> {
        let (sheet1, start) = split_sheet_prefix(start_ident);
        let (sheet2, end) = split_sheet_prefix(end_ident);
        let sheet = match (sheet1, sheet2) {
            (Some(a), Some(b)) if sheet_key(&a) != sheet_key(&b) => return None,
            (a, b) => a.or(b),
        };
        let ((c1, r1), (c2, r2)) = match (parse_cell_ref(start), parse_cell_ref(end)) {
            (Some(s), Some(e)) => (s, e),
            _ => {
                // Whole-column range like D:D
                let c1 = parse_col_ref(start)?;
                let c2 = parse_col_ref(end)?;
                ((c1, 1), (c2, EXCEL_MAX_ROW))
            }
        };
        let target = match self.target_sheet(sheet.clone()) {
            Ok(t) => t,
            Err(()) => {
                self.note(format!("unknown sheet {}", sheet.unwrap_or_default()));
                return None;
            }
        };
        let (used_rows, used_cols) = match &target {
            None => (self.grid.max_row, self.grid.max_col),
            Some(key) => {
                let ext = self.grid.external.get(key)?;
                (ext.max_row, ext.max_col)
            }
        };
        let (min_r, max_r) = (r1.min(r2), r1.max(r2).min(used_rows));
        let (min_c, max_c) = (c1.min(c2), c1.max(c2).min(used_cols));
        if min_r > max_r || min_c > max_c {
            return Some(Vec::new());
        }
        let area = (max_r - min_r + 1).saturating_mul(max_c - min_c + 1);
        if area > MAX_RANGE_CELLS {
            tracing::warn!(
                area,
                "formula range exceeds MAX_RANGE_CELLS; left uncomputed"
            );
            self.note("range too large");
            return None;
        }

        let mut vals = Vec::new();
        for r in min_r..=max_r {
            for c in min_c..=max_c {
                match &target {
                    None => {
                        if matches!(self.grid.get(r, c), None | Some(CellEntry::Empty))
                            || self.visited.contains(&(r, c))
                        {
                            // Empty, or the formula being evaluated (self-reference): skipped.
                            continue;
                        }
                        let is_formula =
                            matches!(self.grid.get(r, c), Some(CellEntry::Formula { .. }));
                        match self.grid.evaluate_value(r, c, self.visited) {
                            Some(Val::Num(n)) => vals.push(n),
                            Some(Val::Text(t)) if !is_formula => vals.extend(numeric_text(&t)),
                            Some(Val::Bool(b)) if logicals => vals.push(f64::from(u8::from(b))),
                            Some(_) => {}
                            None => {
                                // A formula without a value yet (e.g. it waits for another
                                // sheet's pass) must not be summed as absent: no partial result.
                                let error = self.grid.errors.get(&(r, c)).copied();
                                self.takes_error(error);
                                if !self.grid.budget.exhausted {
                                    let at = format!("{}{r}", col_idx_to_letters(c));
                                    let inner = self.grid.issues.get(&(r, c)).cloned();
                                    self.note(match inner {
                                        Some(i) if i.starts_with("needs ") => i,
                                        Some(i) => format!("needs {at} ({i})"),
                                        None => format!("needs {at}"),
                                    });
                                }
                                return None;
                            }
                        }
                    }
                    Some(key) => {
                        if !self.grid.spend() {
                            return None;
                        }
                        let ext = self.grid.external.get(key)?;
                        if let Some(e) = ext.errors.get(&(r, c)).copied() {
                            self.takes_error(Some(e));
                            return None;
                        }
                        if ext.pending.contains(&(r, c)) {
                            let at = format!(
                                "{}!{}{r}",
                                sheet.as_deref().unwrap_or_default(),
                                col_idx_to_letters(c)
                            );
                            self.note(format!("needs {at}"));
                            return None;
                        }
                        if ext.formula_texts.contains(&(r, c)) {
                            continue;
                        }
                        if let Some(v) = ext.values.get(&(r, c)) {
                            vals.push(*v);
                        } else if let (Some(b), true) = (ext.bools.get(&(r, c)), logicals) {
                            vals.push(f64::from(u8::from(*b)));
                        }
                    }
                }
            }
        }
        Some(vals)
    }
}
