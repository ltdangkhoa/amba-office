//! Applying [`Op`]s to a [`Workbook`]; each op records what it changes in the
//! [`EditScope`] the verification gate checks against.

use std::collections::{BTreeMap, HashMap};

use crate::numfmt::operation_formula;
use crate::verifier::refs::{self, Axis, RefEdit};
use serde_json::Value;

use super::axis_format::{whole_of, Restyle};
use super::cells::{check_cell_count, CellValue, ERROR_VALUES};
use super::chart_xml::Series;
use super::clear_sheet::covers_sheet;
use super::hide_lines::{cols_of, rows_of};
use super::objects::{CfRule, Validation};
use super::ops::{CellSpec, Op, StyleSpec};
use super::recalc::date_number;
use super::scope::{EditScope, Obj};
use super::sheets::clean_sheet_name;
use super::{fmt_num, parse_range, EResult, Workbook};

fn cell_pos(r: &str) -> EResult<(u32, u32)> {
    let c = refs::parse_cell(&r.trim().replace('$', "").to_ascii_uppercase())
        .ok_or_else(|| format!("bad cell reference '{r}'"))?;
    Ok((c.row, c.col))
}

fn col_index(letters: &str) -> EResult<u32> {
    refs::letters_to_col(&letters.trim().replace('$', "").to_ascii_uppercase())
        .ok_or_else(|| format!("bad column '{letters}'"))
}

pub(super) fn row_index(one_based: u32) -> EResult<u32> {
    if one_based == 0 || one_based > 1_048_576 {
        return Err(format!("row {one_based} out of range 1–1048576"));
    }
    Ok(one_based - 1)
}

fn cells_in(range: &str) -> EResult<Vec<(u32, u32)>> {
    let (a, b) = parse_range(&range.to_ascii_uppercase())?;
    let n = (b.row - a.row + 1) as usize * (b.col - a.col + 1) as usize;
    check_cell_count(n)?;
    Ok((a.row..=b.row)
        .flat_map(|r| (a.col..=b.col).map(move |c| (r, c)))
        .collect())
}

/// Declares a whole-column, whole-row or whole-sheet format: its cells and the column and
/// row formats.
fn declare_whole(scope: &mut EditScope, sheet: &str, cells: &[(u32, u32)]) {
    for (r, c) in cells {
        scope.cell(sheet, *r, *c);
    }
    scope.object(sheet, Obj::AxisFormats);
}

fn literal(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

/// The value a rule compares with, which stands in the file as a formula.
fn formula_of(v: &Value) -> EResult<String> {
    Ok(operation_formula(&literal(v))?.into_owned())
}

/// `set_range` rows as `set_cells` specs, starting at the top-left cell of `start`.
fn range_cells(start: &str, rows: &[Vec<Value>]) -> EResult<Vec<CellSpec>> {
    use crate::a1::{col_idx_to_letters, parse_cell_ref};
    let first = start
        .split(':')
        .next()
        .unwrap_or(start)
        .trim()
        .replace('$', "")
        .to_ascii_uppercase();
    let (col0, row0) =
        parse_cell_ref(&first).ok_or_else(|| format!("set_range: bad start cell '{start}'"))?;
    let mut out = Vec::new();
    for (r, row) in rows.iter().enumerate() {
        for (c, v) in row.iter().enumerate() {
            let cell = format!("{}{}", col_idx_to_letters(col0 + c), row0 + r);
            let spec = match v {
                Value::Null => continue,
                Value::String(s) if s.starts_with('=') && s.len() > 1 => CellSpec {
                    formula: Some(s.clone()),
                    ..CellSpec::new(cell)
                },
                Value::Object(o) => {
                    let text = |key: &str| o.get(key).and_then(Value::as_str).map(str::to_string);
                    let on = |key: &str| o.get(key).and_then(Value::as_bool).unwrap_or(false);
                    CellSpec {
                        value: o.get("value").cloned(),
                        formula: text("formula"),
                        date: text("date"),
                        style_from: text("style_from"),
                        text: on("text"),
                        error: on("error"),
                        plain: on("plain"),
                        array: on("array"),
                        ..CellSpec::new(cell)
                    }
                }
                other => CellSpec {
                    value: Some(other.clone()),
                    ..CellSpec::new(cell)
                },
            };
            out.push(spec);
        }
    }
    Ok(out)
}

impl Workbook {
    /// Style index for a `style_from` reference (`B2` on `part`, or `Sheet!B2`), or a
    /// `cellXfs` index itself as `#12` (the viewer's undo of a fill puts formats back).
    fn style_from(&mut self, part: &str, r: &str) -> EResult<u32> {
        if let Some(ix) = r.strip_prefix('#') {
            let ix: u32 = ix.parse().map_err(|_| format!("bad style index '{r}'"))?;
            return self.check_style_index(ix).map(|_| ix);
        }
        match r.rsplit_once('!') {
            Some((sheet, cell)) => {
                let p = self.sheet_part(sheet.trim_matches('\''))?;
                let (row, col) = cell_pos(cell)?;
                self.style_index(&p, row, col)
            }
            None => {
                let (row, col) = cell_pos(r)?;
                self.style_index(part, row, col)
            }
        }
    }

    /// Final style per cell: explicit `style_from`, else the current one; then `style` on top.
    fn resolve_styles(
        &mut self,
        part: &str,
        cells: &[(u32, u32, Option<String>)],
        style_from: Option<&str>,
        style: Option<&StyleSpec>,
    ) -> EResult<Vec<Option<u32>>> {
        let change = style.map(|s| s.change()).unwrap_or_default();
        let mut cache: HashMap<u32, u32> = HashMap::new();
        // The current formats of the cells that start from them, read in one go.
        let own: Vec<(u32, u32)> = cells
            .iter()
            .filter(|(_, _, f)| f.is_none() && style_from.is_none())
            .filter(|_| !change.is_empty() && !change.from_default)
            .map(|(r, c, _)| (*r, *c))
            .collect();
        let mut own = self.style_indexes(part, &own)?.into_iter();
        let mut out = vec![];
        for (_, _, own_from) in cells {
            let from = own_from.as_deref().or(style_from);
            let base = match from {
                Some(f) => Some(self.style_from(part, f)?),
                None if change.from_default => Some(0),
                None if !change.is_empty() => own.next(),
                None => None,
            };
            out.push(match base {
                Some(b) if !change.is_empty() => {
                    let d = match cache.get(&b) {
                        Some(d) => *d,
                        None => {
                            let d = self.derive_style(b, &change)?;
                            cache.insert(b, d);
                            d
                        }
                    };
                    Some(d)
                }
                other => other,
            });
        }
        Ok(out)
    }

    /// Applies one op; returns a one-line summary for the tool result.
    pub fn apply_op(&mut self, op: &Op, scope: &mut EditScope) -> EResult<String> {
        match op {
            Op::SetCells {
                sheet,
                cells,
                style,
                style_from,
            } => {
                let name = self.sheet(sheet)?.name;
                let part = self.sheet_part(&name)?;
                check_cell_count(cells.len())?;
                let mut positions = vec![];
                let mut values = vec![];
                for c in cells {
                    let (r, col) = cell_pos(&c.cell)?;
                    let v = if let Some(f) = &c.formula {
                        let f = f.trim().trim_start_matches('=');
                        refs::formula_looks_valid(f)
                            .map_err(|e| format!("{}: formula '{f}' is invalid: {e}", c.cell))?;
                        let f = self.formula_to_store(f);
                        CellValue::Formula(f.map_err(|e| format!("{}: {e}", c.cell))?)
                    } else if let Some(d) = &c.date {
                        CellValue::Number(date_number(self, d)?)
                    } else {
                        match &c.value {
                            None => return Err(format!("{}: give a value, formula or date (\"value\": null clears the cell; use set_format to change formats only)", c.cell)),
                            Some(Value::Null) => CellValue::Blank,
                            Some(Value::Bool(b)) => CellValue::Bool(*b),
                            Some(Value::Number(n)) => CellValue::Number(n.as_f64().ok_or("bad number")?),
                            Some(Value::String(s)) if s.starts_with('=') && s.len() > 1 && !c.text => {
                                return Err(format!("{}: put formulas in \"formula\", not \"value\" ('{s}')", c.cell));
                            }
                            Some(Value::String(s)) if c.error => {
                                if !ERROR_VALUES.contains(&s.as_str()) {
                                    return Err(format!("{}: '{s}' is no error value", c.cell));
                                }
                                CellValue::Error(s.clone())
                            }
                            Some(Value::String(s)) => CellValue::Text(s.clone()),
                            Some(other) => return Err(format!("{}: unsupported value {other}", c.cell)),
                        }
                    };
                    positions.push((r, col, c.style_from.clone()));
                    values.push(v);
                }
                let styles =
                    self.resolve_styles(&part, &positions, style_from.as_deref(), style.as_ref())?;
                let items: Vec<_> = positions
                    .iter()
                    .zip(values)
                    .zip(styles)
                    .map(|(((r, c, _), v), s)| (*r, *c, v, s))
                    .collect();
                let asks: Vec<_> = cells
                    .iter()
                    .zip(&items)
                    .map(|(c, item)| match &item.2 {
                        CellValue::Text(t) => (c.runs.as_ref(), t.as_str()),
                        _ => (None, ""),
                    })
                    .collect();
                let kept = self.kept_strings(&asks)?;
                self.write_cells_kept(&part, &items, &kept)?;
                // A cell given twice is what it is given last.
                let mut copies = BTreeMap::new();
                for (c, item) in cells.iter().zip(&items) {
                    let at = (item.0, item.1);
                    if (c.plain || c.array) && c.formula.is_some() {
                        copies.insert(at, c);
                    } else {
                        copies.remove(&at);
                    }
                }
                let plain = copies.iter().filter(|(_, c)| c.plain).map(|(at, _)| *at);
                self.keep_plain(&part, &plain.collect::<Vec<_>>())?;
                let saved = copies.iter().filter_map(|(at, c)| {
                    let value = match c.value.as_ref()? {
                        Value::Number(n) => CellValue::Number(n.as_f64()?),
                        Value::Bool(b) => CellValue::Bool(*b),
                        Value::String(s) if !c.error => CellValue::Text(s.clone()),
                        Value::String(s) if ERROR_VALUES.contains(&s.as_str()) => {
                            CellValue::Error(s.clone())
                        }
                        _ => return None,
                    };
                    Some((*at, value))
                });
                self.save_values(&part, &saved.collect::<Vec<_>>())?;
                for (r, c, _, _) in &items {
                    scope.cell(&name, *r, *c);
                }
                Ok(format!("{name}: set {} cell(s)", items.len()))
            }
            Op::SetRange {
                sheet,
                start,
                rows,
                style,
                style_from,
            } => {
                let cells = range_cells(start, rows)?;
                if cells.is_empty() {
                    return Err("set_range: 'rows' holds no cell to write".into());
                }
                let op = Op::SetCells {
                    sheet: sheet.clone(),
                    cells,
                    style: style.clone(),
                    style_from: style_from.clone(),
                };
                let done = self.apply_op(&op, scope)?;
                Ok(format!(
                    "{done} from {}",
                    start.split(':').next().unwrap_or(start)
                ))
            }
            Op::ClearCells { sheet, range } => {
                let name = self.sheet(sheet)?.name;
                let part = self.sheet_part(&name)?;
                let cells = cells_in(range)?;
                let existing: Vec<(u32, u32, CellValue, Option<u32>)> = {
                    let d = self.doc(&part)?;
                    cells
                        .into_iter()
                        .filter(|(r, c)| super::cells::find_cell(&d.root, *r, *c).is_some())
                        .map(|(r, c)| (r, c, CellValue::Blank, None))
                        .collect()
                };
                self.write_cells(&part, &existing)?;
                for (r, c, _, _) in &existing {
                    scope.cell(&name, *r, *c);
                }
                Ok(format!(
                    "{name}: cleared {} cell(s) in {range}",
                    existing.len()
                ))
            }
            Op::SetFormat {
                sheet,
                range,
                style,
                style_from,
            } => {
                if style.is_none() && style_from.is_none() {
                    return Err("set_format needs 'style' or 'style_from'".into());
                }
                let name = self.sheet(sheet)?.name;
                let part = self.sheet_part(&name)?;
                if let Some(whole) = whole_of(range)? {
                    let from = match style_from {
                        Some(f) => Some(self.style_from(&part, f)?),
                        None => None,
                    };
                    let change = style.as_ref().map(|s| s.change()).unwrap_or_default();
                    if from.is_none() && change.is_empty() {
                        return Ok(format!("{name}: formatted {range}"));
                    }
                    let how = Restyle::Map {
                        from,
                        change: Box::new(change),
                    };
                    let cells = self.format_whole(&part, whole, &how)?;
                    declare_whole(scope, &name, &cells);
                    return Ok(format!("{name}: formatted {range}"));
                }
                let cells: Vec<(u32, u32, Option<String>)> = cells_in(range)?
                    .into_iter()
                    .map(|(r, c)| (r, c, None))
                    .collect();
                let styles =
                    self.resolve_styles(&part, &cells, style_from.as_deref(), style.as_ref())?;
                let items: Vec<(u32, u32, u32)> = cells
                    .iter()
                    .zip(styles)
                    .filter_map(|((r, c, _), s)| s.map(|s| (*r, *c, s)))
                    .collect();
                self.set_styles(&part, &items)?;
                for (r, c, _) in &items {
                    scope.cell(&name, *r, *c);
                }
                Ok(format!("{name}: formatted {range}"))
            }
            Op::SetCellXf { sheet, cells } => {
                let name = self.sheet(sheet)?.name;
                let part = self.sheet_part(&name)?;
                let mut items = Vec::with_capacity(cells.len());
                let mut whole_cells = 0;
                for c in cells {
                    self.check_style_index(c.xf)?;
                    if let Some(whole) = whole_of(&c.cell)? {
                        let how = Restyle::Map {
                            from: Some(c.xf),
                            change: Default::default(),
                        };
                        let written = self.format_whole(&part, whole, &how)?;
                        whole_cells += written.len();
                        declare_whole(scope, &name, &written);
                        continue;
                    }
                    for (r, col) in cells_in(&c.cell)? {
                        items.push((r, col, c.xf));
                    }
                }
                self.set_styles(&part, &items)?;
                for (r, c, _) in &items {
                    scope.cell(&name, *r, *c);
                }
                Ok(format!(
                    "{name}: restored the format of {} cell(s)",
                    items.len() + whole_cells
                ))
            }
            Op::CopyFormat { sheet, from, to } => {
                let name = self.sheet(sheet)?.name;
                let part = self.sheet_part(&name)?;
                if let Some(whole) = whole_of(to)? {
                    let cells = self.copy_format_whole(&part, from, whole)?;
                    declare_whole(scope, &name, &cells);
                    return Ok(format!("{name}: copied formats {from} → {to}"));
                }
                self.copy_format(&part, from, to)?;
                for (r, c) in cells_in(to)? {
                    scope.cell(&name, r, c);
                }
                scope.object(&name, Obj::ColWidths);
                Ok(format!("{name}: copied formats {from} → {to}"))
            }
            Op::InsertRows {
                sheet,
                before,
                count,
            } => {
                let name = self.sheet(sheet)?.name;
                let at = row_index(*before)?;
                self.insert(&name, Axis::Row, at, *count)?;
                let formatted = self.inherit_insert_format(&name, Axis::Row, at, *count)?;
                scope.edit(RefEdit::Insert {
                    sheet: name.clone(),
                    axis: Axis::Row,
                    at,
                    n: *count,
                });
                for (r, c) in formatted {
                    scope.cell(&name, r, c);
                }
                Ok(format!(
                    "{name}: inserted {count} row(s) before row {before}"
                ))
            }
            Op::DeleteRows {
                sheet,
                from,
                count,
                allow_ref_errors,
            } => {
                let name = self.sheet(sheet)?.name;
                let at = row_index(*from)?;
                if covers_sheet(Axis::Row, at, *count) {
                    return self.clear_sheet_op(&name, *allow_ref_errors, scope);
                }
                self.delete(&name, Axis::Row, at, *count, *allow_ref_errors)?;
                scope.edit(RefEdit::Delete {
                    sheet: name.clone(),
                    axis: Axis::Row,
                    at,
                    n: *count,
                });
                Ok(format!("{name}: deleted rows {from}–{}", from + count - 1))
            }
            Op::InsertCols {
                sheet,
                before,
                count,
            } => {
                let name = self.sheet(sheet)?.name;
                let at = col_index(before)?;
                self.insert(&name, Axis::Col, at, *count)?;
                let formatted = self.inherit_insert_format(&name, Axis::Col, at, *count)?;
                scope.object(&name, Obj::ColWidths);
                scope.edit(RefEdit::Insert {
                    sheet: name.clone(),
                    axis: Axis::Col,
                    at,
                    n: *count,
                });
                self.declare_table_effects(scope);
                for (r, c) in formatted {
                    scope.cell(&name, r, c);
                }
                Ok(format!(
                    "{name}: inserted {count} column(s) before {before}"
                ))
            }
            Op::DeleteCols {
                sheet,
                from,
                count,
                allow_ref_errors,
            } => {
                let name = self.sheet(sheet)?.name;
                let at = col_index(from)?;
                if covers_sheet(Axis::Col, at, *count) {
                    return self.clear_sheet_op(&name, *allow_ref_errors, scope);
                }
                self.delete(&name, Axis::Col, at, *count, *allow_ref_errors)?;
                scope.edit(RefEdit::Delete {
                    sheet: name.clone(),
                    axis: Axis::Col,
                    at,
                    n: *count,
                });
                self.declare_table_effects(scope);
                Ok(format!("{name}: deleted {count} column(s) from {from}"))
            }
            Op::InsertCells {
                sheet,
                range,
                shift,
            } => self.shift_cells_op(sheet, range, *shift, false, true, scope),
            Op::DeleteCells {
                sheet,
                range,
                shift,
                allow_ref_errors,
            } => self.shift_cells_op(sheet, range, *shift, true, *allow_ref_errors, scope),
            Op::AppendRows {
                sheet,
                after_last_row_of,
                rows,
                style_from_row,
                totals_row,
                fill_formulas,
                extend_refs,
            } => {
                let spec = super::append::AppendSpec {
                    sheet,
                    after_last_row_of,
                    rows,
                    style_from_row: style_from_row.map(row_index).transpose()?,
                    totals: super::append::TotalsRow::parse(totals_row.as_ref())?,
                    fill_formulas: *fill_formulas,
                    extend_refs: *extend_refs,
                };
                self.append_rows(&spec, scope)
            }
            Op::AddSheet { name } => {
                let name = &clean_sheet_name(name);
                self.add_sheet(name)?;
                scope.add_sheet(name);
                Ok(format!("added sheet '{name}'"))
            }
            Op::RenameSheet { from, to } => {
                let from = self.sheet(from)?.name;
                let to = &clean_sheet_name(to);
                self.rename_sheet(&from, to)?;
                scope.edit(RefEdit::Rename {
                    from: from.clone(),
                    to: to.clone(),
                });
                Ok(format!("renamed sheet '{from}' → '{to}'"))
            }
            Op::DeleteSheet {
                name,
                allow_ref_errors,
            } => {
                let name = self.sheet(name)?.name;
                self.delete_sheet(&name, *allow_ref_errors)?;
                scope.edit(RefEdit::DeleteSheet { name: name.clone() });
                Ok(format!("deleted sheet '{name}'"))
            }
            Op::CopySheet { from, name } => {
                let from = self.sheet(from)?.name;
                let name = &clean_sheet_name(name);
                self.copy_sheet(&from, name)?;
                scope.add_sheet(name);
                // Sheet-scoped names (print area) are copied with the sheet.
                scope.names.insert(format!("{name}!_xlnm.Print_Area"));
                scope.names.insert(format!("{name}!_xlnm.Print_Titles"));
                Ok(format!("copied sheet '{from}' → '{name}'"))
            }
            Op::MoveSheet { name, to } => {
                let name = self.sheet(name)?.name;
                self.move_sheet(&name, *to as usize)?;
                scope.sheets_moved = true;
                Ok(format!("moved sheet '{name}' to position {}", to + 1))
            }
            Op::SetSheetHidden { name, hidden } => {
                let name = self.sheet(name)?.name;
                self.set_sheet_hidden(&name, *hidden)?;
                // Sheet visibility is not part of the verifier's model: nothing to declare.
                Ok(format!(
                    "{} sheet '{name}'",
                    if *hidden { "hid" } else { "showed" }
                ))
            }
            Op::SetTabColor { name, color } => {
                let name = self.sheet(name)?.name;
                self.set_tab_color(&name, color.as_deref())?;
                // Tab colours are not part of the verifier's model: nothing to declare.
                Ok(format!(
                    "{name}: tab colour {}",
                    color.as_deref().unwrap_or("cleared")
                ))
            }
            Op::SetColWidth { sheet, cols } => {
                let name = self.sheet(sheet)?.name;
                let part = self.sheet_part(&name)?;
                for (col, w) in cols {
                    self.set_col_width(&part, col_index(col)?, *w)?;
                }
                scope.object(&name, Obj::ColWidths);
                Ok(format!("{name}: set {} column width(s)", cols.len()))
            }
            Op::SetRowHeight { sheet, rows } => {
                let name = self.sheet(sheet)?.name;
                let part = self.sheet_part(&name)?;
                for (row, h) in rows {
                    self.set_row_height(&part, row_index(*row)?, *h)?;
                }
                // Row heights are not part of the verifier's model: nothing to declare.
                Ok(format!("{name}: set {} row height(s)", rows.len()))
            }
            Op::SetDefaultSize {
                sheet,
                row_height,
                col_width,
            } => {
                let name = self.sheet(sheet)?.name;
                let part = self.sheet_part(&name)?;
                self.set_default_size(&part, *row_height, *col_width)?;
                if col_width.is_some() {
                    scope.object(&name, Obj::ColWidths);
                }
                // Row heights are not part of the verifier's model.
                let mut what = vec![];
                if let Some(h) = row_height {
                    what.push(format!("default row height {}", fmt_num(*h)));
                }
                if let Some(w) = col_width {
                    what.push(format!("default column width {}", fmt_num(*w)));
                }
                Ok(format!("{name}: {}", what.join(", ")))
            }
            Op::GrowRowHeight { sheet, rows } => {
                let name = self.sheet(sheet)?.name;
                let part = self.sheet_part(&name)?;
                let mut grown = 0;
                for (row, h) in rows {
                    grown += usize::from(self.grow_row_height(&part, row_index(*row)?, *h)?);
                }
                Ok(format!("{name}: grew {grown} row(s)"))
            }
            Op::SortRange {
                sheet,
                range,
                key,
                descending,
                color,
                then,
                header,
            } => {
                let name = self.sheet(sheet)?.name;
                let part = self.sheet_part(&name)?;
                let r = super::sort::Rect::parse(range)
                    .ok_or_else(|| format!("bad range '{range}'"))?;
                let first = (key, *descending, color);
                let keys = std::iter::once(first)
                    .chain(then.iter().map(|t| (&t.key, t.descending, &t.color)))
                    .map(|(key, descending, color)| {
                        let (col, color) = (col_index(key)?, color.clone());
                        Ok(super::sort::SortKey {
                            col,
                            descending,
                            color,
                        })
                    })
                    .collect::<EResult<_>>()?;
                let spec = super::sort_apply::SortSpec {
                    range: r,
                    keys,
                    header: *header,
                };
                let in_table = self.table_sort_spec(&part, &spec)?.1.is_some();
                let (cells, moved) = self.sort_rows(&part, &spec)?;
                for (row, col) in cells {
                    scope.cell(&name, row, col);
                }
                for o in [
                    Obj::Merges,
                    Obj::CondFormats,
                    Obj::Validations,
                    Obj::Comments,
                ] {
                    scope.object(&name, o);
                }
                if in_table {
                    // The table's sort state.
                    scope.object(&name, Obj::Tables);
                }
                Ok(if moved {
                    format!("{name}: sorted {range} by {key}")
                } else {
                    format!("{name}: {range} was already in order")
                })
            }
            Op::SetAutoFilter {
                sheet,
                table,
                range,
                set,
                clear,
                hide,
                show,
            } => {
                let name = self.sheet(sheet)?.name;
                let part = self.sheet_part(&name)?;
                let r = match range {
                    Some(a) => Some(
                        super::sort::Rect::parse(a).ok_or_else(|| format!("bad range '{a}'"))?,
                    ),
                    None => None,
                };
                if let Some(t) = table {
                    self.set_table_filter(&part, t, r.is_some(), set, clear)?;
                    // Which hidden rows count as filtered changed: the sheet's SUBTOTAL
                    // formulas are computed again.
                    self.touch(&part);
                    scope.object(&name, Obj::Tables);
                } else {
                    self.set_auto_filter(&part, r, set, clear)?;
                    self.set_filter_database(&name, r)?;
                    scope
                        .names
                        .insert(format!("{name}!{}", super::auto_filter::FILTER_DATABASE));
                }
                let rows = |v: &[u32]| {
                    v.iter()
                        .map(|x| row_index(*x))
                        .collect::<EResult<Vec<u32>>>()
                };
                self.set_rows_hidden(&part, &rows(hide)?, true)?;
                self.set_rows_hidden(&part, &rows(show)?, false)?;
                // The filter and hidden rows are not part of the verifier's model.
                Ok(super::auto_filter::filter_summary(
                    &name,
                    range.as_deref(),
                    hide.len(),
                    show.len(),
                ))
            }
            Op::Calculate {} => {
                self.calculate = true;
                Ok("calculated every formula".into())
            }
            Op::SetLinesHidden {
                sheet,
                rows,
                cols,
                hidden,
            } => {
                let name = self.sheet(sheet)?.name;
                let part = self.sheet_part(&name)?;
                let mut what = vec![];
                if let Some(text) = cols {
                    self.set_cols_hidden(&part, cols_of(text)?, *hidden)?;
                    scope.object(&name, Obj::ColWidths);
                    what.push(format!("columns {text}"));
                }
                if let Some(text) = rows {
                    self.set_row_range_hidden(&part, rows_of(text)?, *hidden)?;
                    // Hidden rows are not part of the verifier's model.
                    what.push(format!("rows {text}"));
                }
                if what.is_empty() {
                    return Err("set_lines_hidden needs rows or cols".into());
                }
                let did = if *hidden { "hid" } else { "showed" };
                Ok(format!("{name}: {did} {}", what.join(" and ")))
            }
            Op::SetFreeze { sheet, rows, cols } => {
                let name = self.sheet(sheet)?.name;
                let part = self.sheet_part(&name)?;
                self.set_freeze(&part, *rows, *cols)?;
                scope.object(&name, Obj::FreezePane);
                Ok(if *rows == 0 && *cols == 0 {
                    format!("{name}: unfrozen")
                } else {
                    format!("{name}: froze {rows} row(s) and {cols} column(s)")
                })
            }
            Op::IgnoreNumberText { sheet, range } => {
                let name = self.sheet(sheet)?.name;
                let part = self.sheet_part(&name)?;
                self.ignore_number_text(&part, range)?;
                scope.object(&name, Obj::IgnoredErrors);
                Ok(format!(
                    "{name}: numbers stored as text in {range} are not marked"
                ))
            }
            Op::SetComment {
                sheet,
                cell,
                text,
                author,
            } => {
                let name = self.sheet(sheet)?.name;
                let part = self.sheet_part(&name)?;
                let (r, c) = cell_pos(cell)?;
                self.set_comment(&part, r, c, text, author.as_deref().unwrap_or("AMBA"))?;
                scope.object(&name, Obj::Comments);
                Ok(format!("{name}: note on {cell}"))
            }
            Op::ReplyComment(_) | Op::ResolveComment(_) => self.apply_thread_op(op, scope),
            Op::DeleteComment { sheet, cell } => {
                let name = self.sheet(sheet)?.name;
                let part = self.sheet_part(&name)?;
                let (r, c) = cell_pos(cell)?;
                if !self.delete_comment(&part, r, c)? {
                    return Err(format!("{name}!{cell} has no note"));
                }
                scope.object(&name, Obj::Comments);
                Ok(format!("{name}: removed the note on {cell}"))
            }
            Op::SetHyperlink {
                sheet,
                cell,
                url,
                location,
                tooltip,
            } => {
                let name = self.sheet(sheet)?.name;
                let part = self.sheet_part(&name)?;
                let (r, c) = cell_pos(cell)?;
                let target = match (url, location) {
                    (Some(u), _) if !u.trim().is_empty() => {
                        super::notes::LinkTarget::Url(u.clone())
                    }
                    (_, Some(l)) => super::notes::LinkTarget::Location(l.clone()),
                    _ => return Err("set_hyperlink: give a url or a location".into()),
                };
                self.set_hyperlink(&part, r, c, &target, tooltip.as_deref())?;
                Ok(format!("{name}: link on {cell}"))
            }
            Op::DeleteHyperlink { sheet, cell } => {
                let name = self.sheet(sheet)?.name;
                let part = self.sheet_part(&name)?;
                let (r, c) = cell_pos(cell)?;
                if !self.delete_hyperlink(&part, r, c)? {
                    return Err(format!("{name}!{cell} has no link"));
                }
                Ok(format!("{name}: removed the link on {cell}"))
            }
            Op::SetPageSetup { sheet, setup } => {
                let name = self.sheet(sheet)?.name;
                let mut keys = Vec::new();
                for n in ["_xlnm.Print_Area", "_xlnm.Print_Titles"] {
                    keys.push(format!("{name}!{n}"));
                    keys.push(self.name_key(n, Some(&name))?);
                }
                self.set_page_setup(&name, setup)?;
                scope.object(&name, Obj::PageSetup);
                scope.names.extend(keys);
                Ok(format!("{name}: page setup written"))
            }
            Op::MoveReferences {
                sheet,
                range,
                to_sheet,
                to,
            } => self.move_references_op(sheet, range, to_sheet, to, scope),
            Op::MergeCells { sheet, range } | Op::UnmergeCells { sheet, range } => {
                let name = self.sheet(sheet)?.name;
                let part = self.sheet_part(&name)?;
                if matches!(op, Op::MergeCells { .. }) {
                    self.merge_cells(&part, range)?;
                } else {
                    self.unmerge_cells(&part, range)?;
                }
                scope.object(&name, Obj::Merges);
                for (r, c) in cells_in(range)? {
                    scope.cell(&name, r, c);
                }
                Ok(format!(
                    "{name}: {} {range}",
                    if matches!(op, Op::MergeCells { .. }) {
                        "merged"
                    } else {
                        "unmerged"
                    }
                ))
            }
            Op::AddConditionalFormat {
                sheet,
                range,
                kind,
                operator,
                value,
                value2,
                formula,
                fill,
                font_color,
                bold,
                colors,
                color,
            } => {
                let name = self.sheet(sheet)?.name;
                let part = self.sheet_part(&name)?;
                let rule = match kind.as_str() {
                    "cell" | "cell_is" | "cellIs" => CfRule::CellIs {
                        operator: operator.clone().unwrap_or_else(|| "greaterThan".into()),
                        values: [value, value2]
                            .into_iter()
                            .flatten()
                            .map(formula_of)
                            .collect::<EResult<_>>()?,
                        fill: fill.clone(),
                        font_color: font_color.clone(),
                        bold: *bold,
                    },
                    "expression" | "formula" => CfRule::Expression {
                        formula: self.formula_to_store(
                            formula.as_deref().ok_or("an expression rule needs 'formula'")?,
                        )?,
                        fill: fill.clone(),
                        font_color: font_color.clone(),
                        bold: *bold,
                    },
                    "color_scale" => CfRule::ColorScale { colors: colors.clone() },
                    "data_bar" => CfRule::DataBar { color: color.clone().unwrap_or_else(|| "638EC6".into()) },
                    other => return Err(format!("unknown conditional format type '{other}' (cell, expression, color_scale, data_bar)")),
                };
                self.add_conditional_format(&part, range, &rule)?;
                scope.object(&name, Obj::CondFormats);
                Ok(format!("{name}: conditional format on {range}"))
            }
            Op::EditConditionalFormats { sheet, change } => {
                let name = self.sheet(sheet)?.name;
                let part = self.sheet_part(&name)?;
                self.edit_conditional_formats(&part, change)?;
                scope.object(&name, Obj::CondFormats);
                Ok(format!("{name}: {}", change.done()))
            }
            Op::SetCfRange { sheet, from, to } => {
                let name = self.sheet(sheet)?.name;
                let part = self.sheet_part(&name)?;
                self.set_cf_range(&part, from, to)?;
                scope.object(&name, Obj::CondFormats);
                Ok(format!("{name}: conditional format {from} → {to}"))
            }
            Op::SetDataValidation { sheet, range, rule } => {
                let name = self.sheet(sheet)?.name;
                let part = self.sheet_part(&name)?;
                self.set_data_validation(&part, range, rule.as_ref())?;
                scope.object(&name, Obj::Validations);
                let done = if rule.is_some() { "set" } else { "cleared" };
                Ok(format!("{name}: data validation {done} on {range}"))
            }
            Op::AddDataValidation {
                sheet,
                range,
                kind,
                values,
                source,
                operator,
                min,
                max,
                formula,
                allow_blank,
                prompt,
                error,
            } => {
                let name = self.sheet(sheet)?.name;
                let part = self.sheet_part(&name)?;
                let (formula1, formula2) = match kind.as_str() {
                    "list" => match (source, values.is_empty()) {
                        (Some(s), _) => (self.formula_to_store(s.trim_start_matches('='))?, None),
                        (None, false) => {
                            let joined = values.iter().map(literal).collect::<Vec<_>>().join(",");
                            if joined.chars().count() > 255 {
                                return Err("list values exceed 255 characters; put them in cells and use 'source'".into());
                            }
                            (format!("\"{}\"", joined.replace('"', "\"\"")), None)
                        }
                        (None, true) => {
                            return Err("a list validation needs 'values' or 'source'".into())
                        }
                    },
                    "custom" => (
                        self.formula_to_store(
                            formula
                                .as_deref()
                                .ok_or("a custom validation needs 'formula'")?,
                        )?,
                        None,
                    ),
                    _ => {
                        let lo = min
                            .as_ref()
                            .map(formula_of)
                            .ok_or("this validation needs 'min'")??;
                        (lo, max.as_ref().map(formula_of).transpose()?)
                    }
                };
                let op_name = match (kind.as_str(), operator) {
                    ("list" | "custom", _) => None,
                    (_, Some(o)) => Some(o.clone()),
                    (_, None) if formula2.is_some() => Some("between".into()),
                    _ => Some("greaterThanOrEqual".into()),
                };
                let v = Validation {
                    kind: kind.clone(),
                    operator: op_name,
                    formula1,
                    formula2,
                    allow_blank: *allow_blank,
                    prompt: prompt.clone(),
                    error: error.clone(),
                };
                self.add_data_validation(&part, range, &v)?;
                scope.object(&name, Obj::Validations);
                Ok(format!("{name}: data validation on {range}"))
            }
            Op::SetDefinedName {
                name,
                refers_to,
                sheet,
            } => {
                refs::formula_looks_valid(refers_to)
                    .map_err(|e| format!("defined name '{name}': {e}"))?;
                let refers_to = self.formula_to_store(refers_to);
                let refers_to = &refers_to.map_err(|e| format!("defined name '{name}': {e}"))?;
                self.set_defined_name(name, refers_to, sheet.as_deref())?;
                scope.names.insert(self.name_key(name, sheet.as_deref())?);
                Ok(format!("defined name {name} = {refers_to}"))
            }
            Op::RenameDefinedName { name, to, sheet } => {
                self.rename_defined_name(name, to, sheet.as_deref(), scope)?;
                Ok(format!("defined name {name} is now {to}"))
            }
            Op::DeleteDefinedName { name, sheet } => {
                let key = self.name_key(name, sheet.as_deref())?;
                self.delete_defined_name(name, sheet.as_deref())?;
                scope.names.insert(key);
                Ok(format!("deleted defined name {name}"))
            }
            Op::ResizeTable { table, range } => self.resize_table_op(table, range, scope),
            Op::AddTableRow { table } => self.add_table_row_op(table, scope),
            Op::ExpandTable { table, cell } => self.expand_table_op(table, cell, scope),
            Op::FillTableColumn {
                table,
                cell,
                overwrite,
            } => self.fill_table_column_op(table, cell, *overwrite, scope),
            Op::InsertTableRows {
                table,
                at,
                count,
                below,
            } => self.insert_table_rows_op(table, at, *count, *below, scope),
            Op::DeleteTableRows { table, range } => self.delete_table_rows_op(table, range, scope),
            Op::InsertTableColumns {
                table,
                at,
                count,
                right,
            } => self.insert_table_columns_op(table, at, *count, *right, scope),
            Op::DeleteTableColumns {
                table,
                range,
                allow_ref_errors,
            } => self.delete_table_columns_op(table, range, *allow_ref_errors, scope),
            Op::SetTableOptions {
                table,
                header_row,
                totals_row,
                banded_rows,
                banded_columns,
                first_column,
                last_column,
            } => self.set_table_options_op(
                table,
                &super::table_options::TableOptions {
                    header_row: *header_row,
                    totals_row: *totals_row,
                    banded_rows: *banded_rows,
                    banded_columns: *banded_columns,
                    first_column: *first_column,
                    last_column: *last_column,
                },
                scope,
            ),
            Op::ConvertTableToRange { table } => self.convert_table_to_range_op(table, scope),
            Op::CreateTable {
                sheet,
                range,
                has_headers,
                name,
                style,
            } => self.create_table_op(
                sheet,
                range,
                *has_headers,
                name.as_deref(),
                style.as_deref(),
                scope,
            ),
            Op::AddTable {
                sheet,
                range,
                name,
                style,
            } => {
                let sname = self.sheet(sheet)?.name;
                let part = self.sheet_part(&sname)?;
                let t = self.add_table(&part, range, name.as_deref(), style.as_deref())?;
                scope.object(&sname, Obj::Tables);
                Ok(format!("{sname}: added table {t} over {range}"))
            }
            Op::RefreshPivot { sheet, name } => {
                let done = self.refresh_pivots(sheet.as_deref(), name.as_deref(), scope)?;
                let lines: Vec<String> = done
                    .iter()
                    .map(|r| {
                        format!(
                            "{}: refreshed pivot {} ({} → {}, {} records)",
                            r.sheet, r.name, r.old_ref, r.new_ref, r.records
                        )
                    })
                    .collect();
                Ok(lines.join("; "))
            }
            Op::CreatePivot(super::pivot::PivotOp::Edit(e)) => {
                let c = self.edit_pivot(e, scope)?;
                Ok(format!(
                    "{}: edited pivot {} at {} ({} records)",
                    c.sheet, c.name, c.location, c.records
                ))
            }
            Op::CreatePivot(super::pivot::PivotOp::Create(spec)) => {
                let c = self.create_pivot(spec, scope)?;
                let new = if c.new_sheet { " (new sheet)" } else { "" };
                Ok(format!(
                    "{}: created pivot {} at {}{new} ({} records)",
                    c.sheet, c.name, c.location, c.records
                ))
            }
            Op::AddChart {
                sheet,
                kind,
                title,
                anchor,
                size,
                series,
            } => {
                let name = self.sheet(sheet)?.name;
                let part = self.sheet_part(&name)?;
                let (w, h) = size.unwrap_or((8, 15));
                let mut s: Vec<Series> = vec![];
                for x in series {
                    s.push(Series {
                        name: x.name.clone(),
                        categories: self.canonical_sheet_refs(&x.categories)?,
                        values: self.canonical_sheet_refs(&x.values)?,
                    });
                }
                self.add_chart(&part, kind, title, anchor, w, h, &s)?;
                scope.object(&name, Obj::Charts);
                Ok(format!("{name}: added {kind} chart at {anchor}"))
            }
            Op::SetChartTitle {
                sheet,
                anchor,
                text,
            } => self.set_chart_title_op(sheet, *anchor, text.as_deref(), scope),
            Op::SetChartType {
                sheet,
                anchor,
                kind,
            } => self.set_chart_type_op(sheet, *anchor, kind, scope),
            Op::SetChartSeriesRange {
                sheet,
                anchor,
                series,
                values,
                categories,
                name,
            } => self.set_chart_series_range_op(
                sheet,
                *anchor,
                *series,
                values,
                categories.as_deref(),
                name.as_deref(),
                scope,
            ),
            Op::SetChartLegend {
                sheet,
                anchor,
                position,
            } => self.set_chart_legend_op(sheet, *anchor, position.as_deref(), scope),
            Op::SetAxisTitle {
                sheet,
                anchor,
                axis,
                text,
            } => self.set_axis_title_op(sheet, *anchor, axis, text.as_deref(), scope),
        }
    }

    /// `delete_rows` / `delete_cols` over every row or column: the sheet is emptied.
    fn clear_sheet_op(
        &mut self,
        name: &str,
        allow_ref_errors: bool,
        scope: &mut EditScope,
    ) -> EResult<String> {
        let (edit, drawings) = self.clear_sheet(name, allow_ref_errors)?;
        scope.edit(edit);
        self.declare_table_effects(scope);
        scope.object(name, Obj::ColWidths);
        scope.object(name, Obj::Comments);
        if drawings {
            scope.object(name, Obj::Charts);
        }
        Ok(format!(
            "{name}: cleared the sheet (every row and column deleted)"
        ))
    }

    /// Defined-name key as the verifier model writes it (names are stored with their
    /// existing spelling when they exist).
    fn name_key(&mut self, name: &str, sheet: Option<&str>) -> EResult<String> {
        let existing = {
            let d = self.doc(super::WORKBOOK)?;
            d.root.child("definedNames").and_then(|dn| {
                dn.els()
                    .find(|e| e.get("name").is_some_and(|n| n.eq_ignore_ascii_case(name)))
                    .and_then(|e| e.get("name"))
                    .map(String::from)
            })
        };
        let n = existing.unwrap_or_else(|| name.to_string());
        Ok(match sheet {
            Some(s) => format!("{}!{n}", self.sheet(s)?.name),
            None => n,
        })
    }
}

/// Applies a batch in order; the first failing op aborts the batch (nothing is written).
pub fn apply_ops(wb: &mut Workbook, ops: &[Op]) -> EResult<(EditScope, Vec<String>)> {
    let mut scope = EditScope::default();
    let mut log = vec![];
    for (i, op) in ops.iter().enumerate() {
        log.push(
            wb.apply_op(op, &mut scope)
                .map_err(|e| format!("ops[{i}]: {e}"))?,
        );
    }
    Ok((scope, log))
}
