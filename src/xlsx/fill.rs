//! `fill` (TASK-573): one formula filled over a range the way Excel's fill-down and
//! fill-right do. The formula is the range's first (top-left) cell's; every other cell gets
//! it with its relative references moved by the cell's offset, while `$` parts stay fixed.
//! It lowers to a `set_range` engine op, so recalculation and the verification gate are the
//! same as for formulas written one by one (the live `edit-formula-column` run wrote 2000
//! `=D{n}*E{n}` rows as ten `set_range` calls of 200).

use crate::verifier::refs::{self, RefEdit};
use serde_json::{json, Map, Value};

/// Cells one `fill` may write.
pub const MAX_FILL_CELLS: usize = 100_000;

/// The `set_range` engine op of a normalized `fill` op.
pub fn to_set_range(op: &Map<String, Value>) -> Result<Value, String> {
    let sheet = op
        .get("sheet")
        .and_then(Value::as_str)
        .ok_or("missing field `sheet`")?;
    let range = op
        .get("range")
        .and_then(Value::as_str)
        .ok_or("missing field `range` (e.g. 'F2:F2001')")?;
    let formula = op
        .get("formula")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|f| !f.trim_start_matches('=').is_empty());
    let formula =
        formula.ok_or("missing field `formula`: the first cell's formula, e.g. '=D2*E2'")?;
    let (first, last) = super::parse_range(range)?;
    let (rows, cols) = (
        (last.row - first.row + 1) as usize,
        (last.col - first.col + 1) as usize,
    );
    if rows * cols > MAX_FILL_CELLS {
        return Err(format!(
            "range '{range}' has {} cells; fill at most {MAX_FILL_CELLS}",
            rows * cols
        ));
    }
    let body = formula.trim_start_matches('=');
    let out: Vec<Value> = (0..rows)
        .map(|dr| {
            let row: Vec<Value> = (0..cols)
                .map(|dc| {
                    let f = if dr == 0 && dc == 0 {
                        body.to_string()
                    } else {
                        refs::edit_formula(
                            body,
                            &RefEdit::Translate {
                                drow: dr as i64,
                                dcol: dc as i64,
                            },
                            None,
                        )
                    };
                    json!(format!("={f}"))
                })
                .collect();
            Value::Array(row)
        })
        .collect();
    Ok(json!({ "op": "set_range", "sheet": sheet, "start": refs::fmt_cell(&first), "rows": out }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(range: &str, formula: &str) -> Vec<Vec<String>> {
        let op = json!({ "op": "fill", "sheet": "S", "range": range, "formula": formula });
        let v = to_set_range(op.as_object().unwrap()).unwrap();
        v["rows"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| {
                r.as_array()
                    .unwrap()
                    .iter()
                    .map(|c| c.as_str().unwrap().to_string())
                    .collect()
            })
            .collect()
    }

    #[test]
    fn relative_references_follow_each_row_and_absolute_ones_stay() {
        let r = rows("F2:F2001", "=D2*E2");
        assert_eq!(r.len(), 2000);
        assert_eq!(
            (r[0][0].as_str(), r[1][0].as_str(), r[1999][0].as_str()),
            ("=D2*E2", "=D3*E3", "=D2001*E2001")
        );
        let r = rows("G2:G4", "=SUM($D$2:D2)*$B$1+'Tỷ giá'!B$3");
        assert_eq!(r[2][0], "=SUM($D$2:D4)*$B$1+'Tỷ giá'!B$3");
    }

    #[test]
    fn fill_right_and_two_dimensional_ranges_shift_columns() {
        let r = rows("B10:D11", "=B2+$A2");
        assert_eq!(r[0], vec!["=B2+$A2", "=C2+$A2", "=D2+$A2"]);
        assert_eq!(r[1], vec!["=B3+$A3", "=C3+$A3", "=D3+$A3"]);
    }

    #[test]
    fn text_in_quotes_does_not_move_and_bad_input_is_refused() {
        assert_eq!(
            rows("A1:A2", "=IF(B1>0,\"B1 ok\",\"\")")[1][0],
            "=IF(B2>0,\"B1 ok\",\"\")"
        );
        assert_eq!(
            rows("A1:A2", "B1*2")[1][0],
            "=B2*2",
            "the leading '=' is optional"
        );
        let bad = |op: Value| to_set_range(op.as_object().unwrap()).unwrap_err();
        assert!(bad(json!({ "sheet": "S", "range": "F2:F9" })).contains("formula"));
        assert!(
            bad(json!({ "sheet": "S", "range": "F2:Z9999", "formula": "=1" })).contains("at most")
        );
        assert!(
            bad(json!({ "sheet": "S", "range": "nope", "formula": "=1" }))
                .contains("bad cell reference")
        );
    }
}
