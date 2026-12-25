//! `append_rows`: add rows right after the last row of a block — above its totals
//! row when there is one — so every multi-row reference that ends at that row grows with the
//! new rows: SUM ranges on any sheet, conditional formats, validations, defined names
//! (autofilter database), chart series, the autofilter and Excel tables.
//!
//! Heuristic (ADR-066 notes): the block is a range, an Excel table or the sheet's used area.
//! The rows go in at `last data row + 1`; then every area on the sheet that spans more than
//! one row and ends exactly at the old last data row is extended by the number of rows
//! ([`RefEdit::Extend`]). A **totals row** is a row whose formulas reference a multi-row area
//! ending at the previous non-empty row (`=SUM(D2:D21)` in row 22) — found by formula
//! structure, never by a label, so it works in every language. It only matters for
//! `"used"` (the last used row may be the totals row, so the data ends above it) and for the
//! summary; `totals_row` makes it explicit (`"auto"` | `"none"` | 1-based row). Merged areas,
//! pivot tables and array formulas never grow (an array formula ending at the last row is
//! refused). A running total that references its own row (`=SUM($D$2:D21)` in row 21) is a
//! multi-row area ending at the last row and grows too — set `extend_refs: false` to only
//! insert.

use std::collections::{BTreeMap, BTreeSet};

use crate::verifier::refs::{self, Axis, RefEdit};
use serde_json::Value;

use super::cells::{check_cell_count, CellValue};
use super::recalc::date_number;
use super::scope::EditScope;
use super::{cell_name, parse_range, shared, EResult, Workbook};

/// How many non-empty rows from the bottom `"used"` searches for a totals row.
const TOTALS_SCAN: usize = 20;
/// Most rows one `append_rows` op may add.
pub const MAX_APPEND: usize = 10_000;

/// Which row below the block is its totals row (the `totals_row` op field).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TotalsRow {
    /// Detect it by formula structure (see the module docs).
    Auto,
    /// There is no totals row.
    None,
    /// 0-based row.
    Row(u32),
}

impl TotalsRow {
    /// Reads the JSON field: absent or `null` → `Auto`, `"auto"` / `"none"`
    /// (case-insensitive), or a 1-based row number (number or numeric string) → `Row`
    /// holding the 0-based row. Anything else is an error.
    pub fn parse(v: Option<&Value>) -> EResult<Self> {
        match v {
            None | Some(Value::Null) => Ok(Self::Auto),
            Some(Value::String(s)) if s.trim().eq_ignore_ascii_case("auto") => Ok(Self::Auto),
            Some(Value::String(s)) if s.trim().eq_ignore_ascii_case("none") => Ok(Self::None),
            Some(Value::Number(n)) => n
                .as_u64()
                .filter(|r| (1..=1_048_576).contains(r))
                .map(|r| Self::Row(r as u32 - 1))
                .ok_or_else(|| format!("totals_row {n} is not a row number")),
            Some(Value::String(s)) => s
                .trim()
                .parse::<u32>()
                .ok()
                .filter(|r| (1..=1_048_576).contains(r))
                .map(|r| Self::Row(r - 1))
                .ok_or_else(|| {
                    format!("totals_row must be \"auto\", \"none\" or a row number, got '{s}'")
                }),
            Some(other) => Err(format!(
                "totals_row must be \"auto\", \"none\" or a row number, got {other}"
            )),
        }
    }
}

/// A parsed `append_rows` op, borrowed from [`Op::AppendRows`](super::ops::Op::AppendRows).
pub struct AppendSpec<'a> {
    /// Target sheet name.
    pub sheet: &'a str,
    /// The block: an A1 range, an Excel table name, or `"used"`.
    pub after_last_row_of: &'a str,
    /// Rows of values, left-aligned to the block's first column; `{"formula": ...}`,
    /// `{"date": ...}` and `{"value": ...}` objects are accepted, `null` leaves a cell empty.
    pub rows: &'a [Vec<Value>],
    /// 0-based template row for formats and formulas (default: the last data row).
    pub style_from_row: Option<u32>,
    /// How to find the totals row.
    pub totals: TotalsRow,
    /// Fill empty cells with the template row's formulas, translated to each new row.
    pub fill_formulas: bool,
    /// Grow every multi-row reference that ends at the block's last data row.
    pub extend_refs: bool,
}

/// The block rows are appended to (0-based).
#[derive(Debug, PartialEq, Eq)]
pub struct Block {
    /// First column of the block (0-based).
    pub first_col: u32,
    /// Last column of the block (0-based, inclusive).
    pub last_col: u32,
    /// Last data row (0-based); new rows go right after it.
    pub data_end: u32,
    /// Totals row (0-based), if any.
    pub totals: Option<u32>,
}

/// Rows with content (value, formula or inline string) → their columns.
fn occupancy(root: &crate::verifier::xml::El) -> BTreeMap<u32, BTreeSet<u32>> {
    let mut m: BTreeMap<u32, BTreeSet<u32>> = BTreeMap::new();
    let Some(sd) = root.child("sheetData") else {
        return m;
    };
    for row in sd.els() {
        for c in row.els() {
            let has = c.els().any(|x| matches!(x.local(), "v" | "f" | "is"));
            if let (true, Some(p)) = (has, c.get("r").and_then(refs::parse_cell)) {
                m.entry(p.row).or_default().insert(p.col);
            }
        }
    }
    m
}

/// Does a formula in row `t` reference a multi-row area of `sheet` that ends at `prev`?
fn is_totals_row(formulas: &BTreeMap<(u32, u32), String>, sheet: &str, t: u32, prev: u32) -> bool {
    let probe = RefEdit::Extend {
        sheet: sheet.to_string(),
        axis: Axis::Row,
        last: prev,
        n: 1,
    };
    formulas
        .range((t, 0)..=(t, u32::MAX))
        .any(|(_, f)| refs::edit_formula(f, &probe, Some(sheet)) != *f)
}

fn row_value(wb: &mut Workbook, v: &Value, at: &str) -> EResult<Option<CellValue>> {
    Ok(match v {
        Value::Null => None,
        Value::Bool(b) => Some(CellValue::Bool(*b)),
        Value::Number(n) => Some(CellValue::Number(n.as_f64().ok_or("bad number")?)),
        Value::String(s) if s.starts_with('=') && s.len() > 1 => {
            return Err(format!(
                "{at}: put formulas as {{\"formula\": \"{}\"}}, not as text",
                &s[1..]
            ))
        }
        Value::String(s) => Some(CellValue::Text(s.clone())),
        Value::Object(o) => {
            if let Some(f) = o.get("formula").and_then(|f| f.as_str()) {
                let f = f.trim().trim_start_matches('=');
                refs::formula_looks_valid(f)
                    .map_err(|e| format!("{at}: formula '{f}' is invalid: {e}"))?;
                let f = wb.formula_to_store(f).map_err(|e| format!("{at}: {e}"))?;
                Some(CellValue::Formula(f))
            } else if let Some(d) = o.get("date").and_then(|d| d.as_str()) {
                Some(CellValue::Number(date_number(wb, d)?))
            } else if let Some(x) = o.get("value") {
                row_value(wb, x, at)?
            } else {
                return Err(format!(
                    "{at}: a cell object needs \"value\", \"formula\" or \"date\""
                ));
            }
        }
        Value::Array(_) => return Err(format!("{at}: a cell cannot be a list")),
    })
}

impl Workbook {
    /// Finds the block and its totals row (see the module docs).
    pub fn append_block(&mut self, sheet: &str, after: &str, totals: TotalsRow) -> EResult<Block> {
        let name = self.sheet(sheet)?.name;
        let part = self.sheet_part(&name)?;
        let (occ, formulas) = {
            let d = self.doc(&part)?;
            let f: BTreeMap<(u32, u32), String> =
                shared::expanded_formulas(&d.root).into_iter().collect();
            (occupancy(&d.root), f)
        };
        let prev_nonempty = |r: u32| occ.range(..r).next_back().map(|(k, _)| *k);
        let next_nonempty = |r: u32| occ.range(r + 1..).next().map(|(k, _)| *k);
        let key = after.trim();
        if key.eq_ignore_ascii_case("used") {
            let last_used = *occ.keys().next_back().ok_or_else(|| {
                format!("sheet '{name}' is empty: give after_last_row_of a range")
            })?;
            let (data_end, tot) = match totals {
                TotalsRow::None => (last_used, None),
                TotalsRow::Row(t) => {
                    let p = prev_nonempty(t)
                        .ok_or_else(|| format!("no data above totals row {}", t + 1))?;
                    (p, Some(t))
                }
                TotalsRow::Auto => occ
                    .keys()
                    .rev()
                    .take(TOTALS_SCAN)
                    .find_map(|&t| {
                        prev_nonempty(t)
                            .filter(|&p| is_totals_row(&formulas, &name, t, p))
                            .map(|p| (p, Some(t)))
                    })
                    .unwrap_or((last_used, None)),
            };
            let cols: BTreeSet<u32> = occ
                .range(..=data_end)
                .flat_map(|(_, c)| c.iter().copied())
                .collect();
            return Ok(Block {
                first_col: *cols.first().unwrap_or(&0),
                last_col: *cols.last().unwrap_or(&0),
                data_end,
                totals: tot,
            });
        }
        let table = self.find_table(key).ok();
        let (first_col, last_col, data_end, table_totals) = match table {
            Some((tpart_sheet, tpart)) => {
                if tpart_sheet != part {
                    return Err(format!("table '{key}' is not on sheet '{name}'"));
                }
                let d = self.doc(&tpart)?;
                let trc: u32 = d
                    .root
                    .get("totalsRowCount")
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(0);
                let (a, b) = parse_range(d.root.get("ref").unwrap_or("A1"))?;
                (
                    a.col,
                    b.col,
                    b.row - trc.min(b.row - a.row),
                    (trc > 0).then_some(b.row),
                )
            }
            None => {
                let (a, b) = parse_range(&key.to_ascii_uppercase()).map_err(|_| {
                    format!("after_last_row_of must be a range (A1:E21), an Excel table name or \"used\", got '{after}'")
                })?;
                (a.col, b.col, b.row, None)
            }
        };
        let tot = match totals {
            TotalsRow::None => None,
            TotalsRow::Row(t) if t <= data_end => {
                return Err(format!(
                    "totals_row {} is not below the block's last row {}",
                    t + 1,
                    data_end + 1
                ))
            }
            TotalsRow::Row(t) => Some(t),
            TotalsRow::Auto => table_totals.or_else(|| {
                next_nonempty(data_end).filter(|&t| is_totals_row(&formulas, &name, t, data_end))
            }),
        };
        Ok(Block {
            first_col,
            last_col,
            data_end,
            totals: tot,
        })
    }

    /// Runs an `append_rows` op: inserts the rows after the block, grows references when
    /// `extend_refs`, writes values with the template row's formats, and records the
    /// changes in `scope`. Returns a one-line summary (1-based rows) for the tool result.
    pub fn append_rows(&mut self, spec: &AppendSpec, scope: &mut EditScope) -> EResult<String> {
        let n = spec.rows.len();
        if n == 0 || n > MAX_APPEND {
            return Err(format!("'rows' must contain 1–{MAX_APPEND} rows"));
        }
        let name = self.sheet(spec.sheet)?.name;
        let part = self.sheet_part(&name)?;
        let block = self.append_block(&name, spec.after_last_row_of, spec.totals)?;
        let width = (block.last_col - block.first_col + 1) as usize;
        if let Some((i, r)) = spec.rows.iter().enumerate().find(|(_, r)| r.len() > width) {
            return Err(format!(
                "rows[{i}] has {} values but the block {}:{} is {width} column(s) wide",
                r.len(),
                refs::col_to_letters(block.first_col),
                refs::col_to_letters(block.last_col)
            ));
        }
        check_cell_count(n * width)?;
        let n32 = n as u32;
        let at = block.data_end + 1;
        if at as u64 + n as u64 > 1_048_576 {
            return Err("the appended rows would go past the last worksheet row".into());
        }
        let tpl = spec.style_from_row.unwrap_or(block.data_end);
        self.insert(&name, Axis::Row, at, n32)?;
        scope.edit(RefEdit::Insert {
            sheet: name.clone(),
            axis: Axis::Row,
            at,
            n: n32,
        });
        if spec.extend_refs {
            let e = RefEdit::Extend {
                sheet: name.clone(),
                axis: Axis::Row,
                last: block.data_end,
                n: n32,
            };
            self.structural(&e, true)?;
            scope.edit(e);
        }
        let tpl = if tpl >= at { tpl + n32 } else { tpl };
        let (tpl_formulas, tpl_styles, tpl_plain) = {
            let d = self.doc(&part)?;
            let f = shared::expanded_formulas(&d.root);
            let mut forms = BTreeMap::new();
            let mut plain = Vec::new();
            let mut styles = BTreeMap::new();
            for c in block.first_col..=block.last_col {
                if let Some(x) = f.get(&(tpl, c)) {
                    forms.insert(c, x.split("{array,").next().unwrap_or(x).to_string());
                    let cell = super::cells::find_cell(&d.root, tpl, c);
                    if !cell.is_some_and(super::cells::has_array_form) {
                        plain.push(c);
                    }
                }
                let s = super::cells::find_cell(&d.root, tpl, c)
                    .and_then(|x| x.get("s"))
                    .and_then(|s| s.parse::<u32>().ok())
                    .unwrap_or(0);
                styles.insert(c, s);
            }
            (forms, styles, plain)
        };
        let mut items = vec![];
        // The filled formulas that have the form of a plain one.
        let mut filled = vec![];
        for (i, row) in spec.rows.iter().enumerate() {
            let r = at + i as u32;
            for j in 0..width {
                let c = block.first_col + j as u32;
                let at_name = cell_name(r, c);
                let style = tpl_styles.get(&c).copied().filter(|s| *s != 0);
                let given = match row.get(j) {
                    Some(v) => row_value(self, v, &at_name)?,
                    None => None,
                };
                let value = match given {
                    Some(v) => Some(v),
                    None if spec.fill_formulas => tpl_formulas.get(&c).map(|f| {
                        if tpl_plain.contains(&c) {
                            filled.push((r, c));
                        }
                        CellValue::Formula(refs::edit_formula(
                            f,
                            &RefEdit::Translate {
                                drow: r as i64 - tpl as i64,
                                dcol: 0,
                            },
                            Some(&name),
                        ))
                    }),
                    None => None,
                };
                match (value, style) {
                    (Some(v), s) => items.push((r, c, v, s)),
                    (None, Some(s)) => items.push((r, c, CellValue::Blank, Some(s))),
                    (None, None) => {}
                }
            }
        }
        self.write_cells(&part, &items)?;
        self.keep_plain(&part, &filled)?;
        for (r, c, _, _) in &items {
            scope.cell(&name, *r, *c);
        }
        let totals = match block.totals {
            Some(t) => format!(
                "; totals row {} is now row {}",
                t + 1,
                if t >= at { t + 1 + n32 } else { t + 1 }
            ),
            None => "; no totals row".into(),
        };
        let grown = if spec.extend_refs {
            format!(
                "; ranges ending at row {} now end at row {}",
                block.data_end + 1,
                block.data_end + 1 + n32
            )
        } else {
            String::new()
        };
        Ok(format!(
            "{name}: appended {n} row(s) at rows {}–{} ({}:{}){totals}{grown}",
            at + 1,
            at + n32,
            refs::col_to_letters(block.first_col),
            refs::col_to_letters(block.last_col)
        ))
    }
}
