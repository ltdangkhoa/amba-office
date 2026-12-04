//! References under a [`RefEdit::Move`] (cut and paste), with Excel's rules: a reference
//! wholly inside the moved block follows it, one wholly inside the destination (and not the
//! block) becomes `#REF!` (its cells were pasted over), a partial overlap stays as it is.

use super::{
    col_to_letters, fmt_cell, parse_cell, parse_col_only, parse_row_only, quote_sheet, RefEdit,
    REF_ERR,
};

const LAST_ROW: u32 = 1_048_575;
const LAST_COL: u32 = 16_383;

enum Moved {
    Same,
    To(String, String),
    Gone,
}

fn same_sheet(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
}

/// One area token (`A1`, `$B$2:C9`) of sheet `ref_sheet` under the move.
fn move_area(area: &str, ref_sheet: &str, edit: &RefEdit) -> Moved {
    let RefEdit::Move {
        sheet,
        area: src,
        to_sheet,
        drow,
        dcol,
        absolute_only,
    } = edit
    else {
        return Moved::Same;
    };
    let parts: Vec<&str> = area.split(':').collect();
    let cells: Option<Vec<_>> = parts.iter().map(|p| parse_cell(p)).collect();
    let Some(mut cells) = cells.filter(|c| (1..=2).contains(&c.len())) else {
        return move_band(&parts, ref_sheet, edit);
    };
    if *absolute_only && !cells.iter().all(|c| c.abs_row && c.abs_col) {
        return Moved::Same;
    }
    let (r0, r1) = (
        cells.iter().map(|c| c.row).min().unwrap_or(0),
        cells.iter().map(|c| c.row).max().unwrap_or(0),
    );
    let (c0, c1) = (
        cells.iter().map(|c| c.col).min().unwrap_or(0),
        cells.iter().map(|c| c.col).max().unwrap_or(0),
    );
    let inside = |b: [i64; 4]| {
        r0 as i64 >= b[0] && c0 as i64 >= b[1] && r1 as i64 <= b[2] && c1 as i64 <= b[3]
    };
    let s = [src[0] as i64, src[1] as i64, src[2] as i64, src[3] as i64];
    if same_sheet(ref_sheet, sheet) && inside(s) {
        for c in cells.iter_mut() {
            c.row = (c.row as i64 + drow) as u32;
            c.col = (c.col as i64 + dcol) as u32;
        }
        let out: Vec<String> = cells.iter().map(fmt_cell).collect();
        return Moved::To(to_sheet.clone(), out.join(":"));
    }
    if same_sheet(ref_sheet, to_sheet)
        && inside([s[0] + drow, s[1] + dcol, s[2] + drow, s[3] + dcol])
    {
        return Moved::Gone;
    }
    Moved::Same
}

/// Whole columns (`A:B`) or rows (`1:2`): they follow only when the cut is the whole
/// columns or rows (Excel: a reference to whole columns changes only when they all move).
fn move_band(parts: &[&str], ref_sheet: &str, edit: &RefEdit) -> Moved {
    let RefEdit::Move {
        sheet,
        area: src,
        to_sheet,
        drow,
        dcol,
        absolute_only,
    } = edit
    else {
        return Moved::Same;
    };
    if parts.len() != 2 {
        return Moved::Same;
    }
    let cols: Option<Vec<(bool, u32)>> = parts.iter().map(|p| parse_col_only(p)).collect();
    let rows: Option<Vec<(bool, u32)>> = parts.iter().map(|p| parse_row_only(p)).collect();
    let (by_col, v) = match (cols, rows) {
        (Some(v), _) => (true, v),
        (_, Some(v)) => (false, v),
        _ => return Moved::Same,
    };
    if *absolute_only && !v.iter().all(|x| x.0) {
        return Moved::Same;
    }
    let (lo, hi) = (v[0].1.min(v[1].1) as i64, v[0].1.max(v[1].1) as i64);
    let full = if by_col {
        src[0] == 0 && src[2] == LAST_ROW
    } else {
        src[1] == 0 && src[3] == LAST_COL
    };
    if !full {
        return Moved::Same;
    }
    let (s0, s1, d) = if by_col {
        (src[1] as i64, src[3] as i64, *dcol)
    } else {
        (src[0] as i64, src[2] as i64, *drow)
    };
    let fmt = |abs: bool, i: u32| {
        let t = if by_col {
            col_to_letters(i)
        } else {
            (i + 1).to_string()
        };
        if abs {
            format!("${t}")
        } else {
            t
        }
    };
    if same_sheet(ref_sheet, sheet) && lo >= s0 && hi <= s1 {
        let out: Vec<String> = v
            .iter()
            .map(|(abs, i)| fmt(*abs, (*i as i64 + d) as u32))
            .collect();
        return Moved::To(to_sheet.clone(), out.join(":"));
    }
    if same_sheet(ref_sheet, to_sheet) && lo >= s0 + d && hi <= s1 + d {
        return Moved::Gone;
    }
    Moved::Same
}

/// A sheet-qualified area (`Sheet1!A1`, `'P&L'!B2:C3`) under the move.
pub(super) fn qualified(sheet: &str, area: &str, edit: &RefEdit) -> String {
    match move_area(area, sheet, edit) {
        Moved::Same => format!("{}!{area}", quote_sheet(sheet)),
        Moved::To(s, a) => format!("{}!{a}", quote_sheet(&s)),
        Moved::Gone => REF_ERR.to_string(),
    }
}

/// An unqualified area of a formula read on sheet `ctx` that lives on sheet `home` afterwards
/// (the same sheet unless the move carries the formula to another sheet).
pub(super) fn unqualified(
    area: &str,
    edit: &RefEdit,
    ctx: Option<&str>,
    home: Option<&str>,
) -> String {
    let Some(ctx) = ctx else {
        return area.to_string();
    };
    let home = home.unwrap_or(ctx);
    let (sheet, a) = match move_area(area, ctx, edit) {
        Moved::Same => (ctx.to_string(), area.to_string()),
        Moved::To(s, a) => (s, a),
        Moved::Gone => return REF_ERR.to_string(),
    };
    if same_sheet(&sheet, home) {
        a
    } else {
        format!("{}!{a}", quote_sheet(&sheet))
    }
}

#[cfg(test)]
mod tests {
    use super::super::{edit_formula, move_formula, RefEdit};

    /// Moves `Src!A1:B3` (rows 1–3, cols A–B) to `to` at D10 (+9 rows, +3 cols).
    fn mv(to: &str) -> RefEdit {
        RefEdit::Move {
            sheet: "Src".into(),
            area: [0, 0, 2, 1],
            to_sheet: to.into(),
            drow: 9,
            dcol: 3,
            absolute_only: false,
        }
    }

    #[test]
    fn references_inside_the_block_follow_it() {
        let e = mv("Src");
        assert_eq!(
            edit_formula("=A1+$B$3*B$2", &e, Some("Src")),
            "=D10+$E$12*E$11"
        );
        assert_eq!(
            edit_formula("=SUM(A1:B3)", &e, Some("Src")),
            "=SUM(D10:E12)"
        );
        assert_eq!(edit_formula("=Src!A2", &e, Some("Other")), "=Src!D11");
        assert_eq!(edit_formula("=src!A2", &e, Some("Other")), "=Src!D11");
        // Not on the cut sheet: unchanged.
        assert_eq!(edit_formula("=A1", &e, Some("Other")), "=A1");
        assert_eq!(edit_formula("=Other!A1", &e, Some("Src")), "=Other!A1");
    }

    #[test]
    fn partial_overlaps_and_whole_columns_stay() {
        let e = mv("Src");
        assert_eq!(edit_formula("=SUM(A1:A4)", &e, Some("Src")), "=SUM(A1:A4)");
        assert_eq!(
            edit_formula("=SUM(A:A)+C1", &e, Some("Src")),
            "=SUM(A:A)+C1"
        );
        assert_eq!(edit_formula("=SUM(1:1)", &e, Some("Src")), "=SUM(1:1)");
        assert_eq!(
            edit_formula("=\"A1\"&LOG10(A1)", &e, Some("Src")),
            "=\"A1\"&LOG10(D10)"
        );
    }

    #[test]
    fn references_to_pasted_over_cells_break() {
        let e = mv("Src");
        assert_eq!(edit_formula("=D10+E12", &e, Some("Src")), "=#REF!+#REF!");
        assert_eq!(
            edit_formula("=SUM(D10:E11)", &e, Some("Src")),
            "=SUM(#REF!)"
        );
        assert_eq!(
            edit_formula("=SUM(D10:E13)", &e, Some("Src")),
            "=SUM(D10:E13)"
        );
        assert_eq!(edit_formula("=Src!D10", &e, None), "=#REF!");
        // Overlapping source and destination: the source wins.
        let near = RefEdit::Move {
            sheet: "Src".into(),
            area: [0, 0, 2, 0],
            to_sheet: "Src".into(),
            drow: 1,
            dcol: 0,
            absolute_only: false,
        };
        assert_eq!(edit_formula("=A3+A4", &near, Some("Src")), "=A4+#REF!");
    }

    #[test]
    fn moves_to_another_sheet() {
        let e = mv("Dest Sheet");
        assert_eq!(
            edit_formula("=A1+C1", &e, Some("Src")),
            "='Dest Sheet'!D10+C1"
        );
        assert_eq!(edit_formula("=Src!A1", &e, None), "='Dest Sheet'!D10");
        // A moved formula: what stayed behind is qualified, what moved with it is not.
        assert_eq!(
            move_formula("=A1+C1+SUM(C:C)", &e, "Src", "Dest Sheet"),
            "=D10+Src!C1+SUM(Src!C:C)"
        );
        assert_eq!(
            move_formula("=Other!A1", &e, "Src", "Dest Sheet"),
            "=Other!A1"
        );
    }

    #[test]
    fn whole_columns_and_rows_follow_only_when_all_of_them_move() {
        // Columns A:B (every row) to D: whole-column references follow, others stay.
        let cols = RefEdit::Move {
            sheet: "Src".into(),
            area: [0, 0, 1_048_575, 1],
            to_sheet: "Src".into(),
            drow: 0,
            dcol: 3,
            absolute_only: false,
        };
        assert_eq!(
            edit_formula("=SUM(A:A)+SUM($A:B)+SUM(A:C)", &cols, Some("Src")),
            "=SUM(D:D)+SUM($D:E)+SUM(A:C)"
        );
        assert_eq!(
            edit_formula("=SUM(D:D)+SUM(Src!E:E)", &cols, Some("Src")),
            "=SUM(#REF!)+SUM(#REF!)"
        );
        // Rows 1:2 (every column) down 4: whole-row references follow.
        let rows = RefEdit::Move {
            sheet: "Src".into(),
            area: [0, 0, 1, 16_383],
            to_sheet: "Src".into(),
            drow: 4,
            dcol: 0,
            absolute_only: false,
        };
        assert_eq!(
            edit_formula("=SUM(1:2)+SUM($2:$2)+SUM(1:3)", &rows, Some("Src")),
            "=SUM(5:6)+SUM($6:$6)+SUM(1:3)"
        );
    }

    #[test]
    fn anchored_formulas_follow_only_absolute_references() {
        let e = mv("Src").anchored();
        assert_eq!(edit_formula("=A1>$A$1", &e, Some("Src")), "=A1>$D$10");
        assert_eq!(edit_formula("=$A1", &e, Some("Src")), "=$A1");
        assert_eq!(edit_formula("=$D$10+D10", &e, Some("Src")), "=#REF!+D10");
    }
}
