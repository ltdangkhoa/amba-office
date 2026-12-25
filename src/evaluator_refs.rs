//! Cell and range references of a formula (split from evaluator.rs): this
//! sheet's cells are evaluated on demand, other sheets' come from their snapshots. A formula
//! that waits for a value yields none (no partial sums) and notes which cell it needs.

use super::{
    col_idx_to_letters, parse_cell_ref, parse_col_ref, sheet_key, split_sheet_prefix, CellEntry,
    Parser, Val, EXCEL_MAX_ROW, MAX_RANGE_CELLS,
};

/// What the numbers of a range are for a function, beside its numbers.
#[derive(Clone, Copy, Default)]
pub(super) struct Take {
    /// `TRUE`/`FALSE` cells count as 1/0 (`AND`, `OR`).
    pub(super) logicals: bool,
    /// Error values are no numbers and nothing more (`COUNT`).
    pub(super) skip_errors: bool,
}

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
        let empty = match &target {
            None => matches!(self.grid.get(row, col), None | Some(CellEntry::Empty)),
            Some(_) => true,
        };
        if empty && !self.is_settled(&target, (row, col, row, col)) {
            return None;
        }
        match target {
            None => {
                let v = self.grid.evaluate_value(row, col, self.visited);
                if v.is_none() {
                    let error = self.grid.errors.get(&(row, col)).copied();
                    let sure = self.grid.sure_errors.contains(&(row, col));
                    self.takes_error(error, sure);
                    self.gap = self.grid.gap_errors.contains(&(row, col));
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
                    let sure = ext.sure_errors.contains(&(row, col));
                    let gap = ext.gap_errors.contains(&(row, col));
                    self.takes_error(Some(e), sure);
                    self.gap = gap;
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

    /// Numbers of the non-empty cells of a range. Texts are skipped, also one that reads as a
    /// number, as `SUM` does in a spreadsheet (`A1+A2` takes the number out of it). Ranges are
    /// clamped to the target sheet's used range (cells outside it are empty), and refused
    /// beyond [`MAX_RANGE_CELLS`]. Logicals are skipped too.
    /// With what `take` adds or leaves out.
    pub(super) fn range_values_of(
        &mut self,
        start_ident: &str,
        end_ident: &str,
        take: Take,
    ) -> Option<Vec<f64>> {
        let (sheet1, start) = split_sheet_prefix(start_ident);
        let (sheet2, end) = split_sheet_prefix(end_ident);
        let sheet = match (sheet1, sheet2) {
            (Some(a), Some(b)) if sheet_key(&a) != sheet_key(&b) => return None,
            // Sheets from one to another, not cells.
            (None, Some(_)) => return None,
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
        let block = (r1.min(r2), c1.min(c2), r1.max(r2), c1.max(c2));
        if !self.is_settled(&target, block) {
            return None;
        }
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

        // One row or column: its first error is the one of the formula.
        let in_line = r1 == r2 || c1 == c2;
        let mut vals = Vec::new();
        for r in min_r..=max_r {
            for c in min_c..=max_c {
                match &target {
                    None => {
                        if matches!(self.grid.get(r, c), None | Some(CellEntry::Empty)) {
                            continue;
                        }
                        if self.visited.contains(&(r, c)) {
                            // The formula being evaluated (self-reference): skipped.
                            self.grid.circular = true;
                            continue;
                        }
                        match self.grid.evaluate_value(r, c, self.visited) {
                            Some(Val::Num(n)) => vals.push(n),
                            Some(Val::Bool(b)) if take.logicals => {
                                vals.push(f64::from(u8::from(b)))
                            }
                            Some(_) => {}
                            None if take.skip_errors && self.grid.sure_errors.contains(&(r, c)) => {
                            }
                            None => {
                                // A formula without a value yet (e.g. it waits for another
                                // sheet's pass) must not be summed as absent: no partial result.
                                let error = self.grid.errors.get(&(r, c)).copied();
                                let mut sure = self.grid.sure_errors.contains(&(r, c));
                                if let (true, Some(e)) = (sure && !in_line, error) {
                                    sure = self.only_error(e, (r, c), (max_r, min_c, max_c));
                                }
                                self.takes_error(error, sure);
                                self.gap = self.grid.gap_errors.contains(&(r, c));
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
                        if take.skip_errors && ext.sure_errors.contains(&(r, c)) {
                            continue;
                        }
                        if let Some(e) = ext.errors.get(&(r, c)).copied() {
                            // Which of several errors in a block comes first is not certain.
                            let gap = ext.gap_errors.contains(&(r, c));
                            let sure = ext.sure_errors.contains(&(r, c))
                                && (in_line
                                    || (min_r..=max_r).all(|r| {
                                        (min_c..=max_c).all(|c| match ext.errors.get(&(r, c)) {
                                            Some(other) => {
                                                *other == e && ext.sure_errors.contains(&(r, c))
                                            }
                                            None => !ext.pending.contains(&(r, c)),
                                        })
                                    }));
                            self.takes_error(Some(e), sure);
                            self.gap = gap;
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
                        if ext.texts.contains_key(&(r, c)) {
                            continue;
                        }
                        if let Some(v) = ext.values.get(&(r, c)) {
                            vals.push(*v);
                        } else if let (Some(b), true) = (ext.bools.get(&(r, c)), take.logicals) {
                            vals.push(f64::from(u8::from(*b)));
                        }
                    }
                }
            }
        }
        Some(vals)
    }

    /// Whether the cells of a block behind `at` have no other error than `error`, and none that is not
    /// sure: which of several errors comes first is not certain. `to` is the last row, the first
    /// column and the last one.
    fn only_error(
        &mut self,
        error: &'static str,
        at: (usize, usize),
        to: (usize, usize, usize),
    ) -> bool {
        let (max_r, min_c, max_c) = to;
        (at.0..=max_r).all(|r| {
            (min_c..=max_c).all(|c| {
                let empty = matches!(self.grid.get(r, c), None | Some(CellEntry::Empty));
                if empty || self.visited.contains(&(r, c)) {
                    return true;
                }
                self.grid.evaluate_value(r, c, self.visited).is_some()
                    || (self.grid.sure_errors.contains(&(r, c))
                        && self.grid.errors.get(&(r, c)) == Some(&error))
            })
        })
    }
}
