//! Cut and paste as Excel's move ([`super::ops::Op::MoveReferences`], F-x-cut-refs): every
//! reference to the moved cells follows them, through the same rewrite as inserting or
//! deleting rows (`Workbook::rewrite_references`): cell formulas on every sheet (shared
//! groups re-checked), defined names, chart series, hyperlink targets, and the absolute
//! references of conditional-format, validation and table-column formulas. The rules are
//! [`RefEdit::Move`]'s: wholly inside the block follows it, wholly inside the destination
//! becomes `#REF!`, a partial overlap stays. The cells themselves are written by the batch's
//! paste ops; the formulas they carry are rewritten with [`refs::move_formula`].

use crate::verifier::refs::{self, RefEdit};

use super::scope::EditScope;
use super::{parse_range, EResult, Workbook};

const MAX_ROW: i64 = 1_048_575;
const MAX_COL: i64 = 16_383;

/// The move of `range` on `sheet` to top-left `to` on `to_sheet`, by the sheets' exact names.
pub fn move_edit(sheet: &str, range: &str, to_sheet: &str, to: &str) -> EResult<RefEdit> {
    let (a, b) = parse_range(&range.trim().to_ascii_uppercase())?;
    let t = refs::parse_cell(&to.trim().replace('$', "").to_ascii_uppercase())
        .ok_or_else(|| format!("bad cell reference '{to}'"))?;
    let (drow, dcol) = (t.row as i64 - a.row as i64, t.col as i64 - a.col as i64);
    if b.row as i64 + drow > MAX_ROW || b.col as i64 + dcol > MAX_COL {
        return Err(format!(
            "moving {range} to {to} runs past the end of the sheet"
        ));
    }
    Ok(RefEdit::Move {
        sheet: sheet.to_string(),
        area: [a.row, a.col, b.row, b.col],
        to_sheet: to_sheet.to_string(),
        drow,
        dcol,
        absolute_only: false,
    })
}

impl Workbook {
    /// Re-points every reference to the cells a cut and paste moves (see the module docs).
    /// Returns the destination cells it wrote itself (the arrays it carried).
    pub fn move_references(&mut self, edit: &RefEdit) -> EResult<Vec<(u32, u32)>> {
        if !matches!(edit, RefEdit::Move { .. }) {
            return Err("move_references takes a move".into());
        }
        let plan = self.plan_cut(edit)?;
        self.rewrite_references(edit)?;
        self.formulas_changed = true;
        self.finish_cut(edit, plan)
    }

    pub(super) fn move_references_op(
        &mut self,
        sheet: &str,
        range: &str,
        to_sheet: &str,
        to: &str,
        scope: &mut EditScope,
    ) -> EResult<String> {
        let from = self.sheet(sheet)?.name;
        let dest = self.sheet(to_sheet)?.name;
        let edit = move_edit(&from, range, &dest, to)?;
        let carried = self.move_references(&edit)?;
        scope.edit(edit.clone());
        if let RefEdit::Move { drow, dcol, .. } = &edit {
            // Array cells carried to the destination; their old places are cleared by the paste.
            for (r, c) in carried {
                scope.cell(&dest, r, c);
                scope.cell(&from, (r as i64 - drow) as u32, (c as i64 - dcol) as u32);
            }
        }
        Ok(format!(
            "{from}: references to {range} now point to {dest}!{to}"
        ))
    }
}

#[cfg(test)]
#[path = "move_refs_tests.rs"]
mod tests;
