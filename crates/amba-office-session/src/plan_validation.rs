//! The data validation of cells as a person sees and sets it: values and formulas as they are typed by the
//! signs of the person, a list as `Yes, No`.

use amba_office::numfmt::{builtin_code, stored_formula, FormatOptions, Locale, NumFormat};
use amba_office::xlsx::dv_edit::{DataKind, DataRule, MAX_TEXT};
use amba_office::xlsx::ops::Op;
use amba_office::xlsx::view::ViewWorkbook;
use serde::Serialize;

use crate::plan_cond_formats::{range, stored, typed};
use crate::plan_sort::sheet_of;
use crate::sheet::unreadable;
use crate::SessionError;

/// The rule of a cell.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct CellRule {
    /// All the cells with this rule, in A1 form, separated by spaces.
    pub range: String,
    /// The rule. Values and formulas are as a person types them: `1,5`, `31/12/2026` or `=B1*2`.
    pub rule: DataRule,
}

/// The items of a list as it is typed, between commas, semicolons or lines. With a semicolon, commas are
/// part of the items.
fn items(text: &str) -> Vec<String> {
    let sign = if text.contains(';') { ';' } else { ',' };
    let parts = text.split([sign, '\n']).map(str::trim);
    parts.filter(|p| !p.is_empty()).map(String::from).collect()
}

/// What is typed for the stored operand `f` of a rule of the kind `kind`.
fn shown(f: &str, kind: DataKind, opts: &FormatOptions) -> String {
    let f = f.trim();
    if f.is_empty() {
        return String::new();
    }
    let text = (f.strip_prefix('"')).and_then(|t| t.strip_suffix('"'));
    match kind {
        DataKind::List => match text {
            Some(t) => {
                let all: Vec<&str> = t.split(',').map(str::trim).collect();
                all.join(", ").replace("\"\"", "\"")
            }
            None => format!("={f}"),
        },
        DataKind::Custom => format!("={f}"),
        DataKind::Date | DataKind::Time => {
            let id = if kind == DataKind::Date { 14 } else { 21 };
            let day = f.parse().ok().zip(builtin_code(id, opts.locale));
            let day = day.and_then(|(n, code)| NumFormat::parse(code).edit_text(n, opts));
            // One that would be read as another day stays a number.
            day.filter(|d| stored(d, opts) == f)
                .unwrap_or_else(|| typed(f, opts))
        }
        _ => typed(f, opts),
    }
}

/// The rule of the cell (`row`, `col`), both from 0.
pub fn cell_rule(
    wb: &ViewWorkbook,
    sheet: &str,
    row: u32,
    col: u32,
    locale: Locale,
) -> Result<Option<CellRule>, SessionError> {
    sheet_of(wb, sheet)?;
    let opts = wb.style_table(locale).map_err(unreadable)?.format_options();
    let found = wb.data_rule(sheet, row, col).map_err(unreadable)?;
    Ok(found.map(|r| {
        let range = r.sqref();
        let mut rule = r.rule;
        for f in [&mut rule.formula1, &mut rule.formula2] {
            *f = shown(f, rule.kind, &opts);
        }
        CellRule { range, rule }
    }))
}

/// The operation that gives the cells of `areas` the rule `rule`, or none; both are as a person typed them.
pub fn validation_op(
    wb: &ViewWorkbook,
    sheet: &str,
    areas: &str,
    rule: Option<DataRule>,
    locale: Locale,
) -> Result<Op, SessionError> {
    sheet_of(wb, sheet)?;
    let opts = wb.style_table(locale).map_err(unreadable)?.format_options();
    let rule = rule.map(|r| to_store(r, &opts)).transpose()?;
    Ok(Op::SetDataValidation {
        sheet: sheet.to_string(),
        range: range(areas)?,
        rule,
    })
}

fn to_store(mut rule: DataRule, opts: &FormatOptions) -> Result<DataRule, SessionError> {
    let missing = || SessionError::invalid("no_value", "a value of the rule is missing");
    let (kind, two) = (rule.kind, rule.two_values());
    if kind == DataKind::Any {
        rule.formula1.clear();
    }
    if !two {
        rule.formula2.clear();
    }
    let formula = |t: &str| stored_formula(t, opts.locale.numbers());
    let needed = [kind != DataKind::Any, two];
    for (f, needed) in [&mut rule.formula1, &mut rule.formula2]
        .into_iter()
        .zip(needed)
    {
        if !needed {
            continue;
        }
        let bare = f.trim().trim_start_matches('=').trim().to_string();
        if bare.is_empty() {
            return Err(missing());
        }
        let is_formula = f.trim().starts_with('=');
        *f = match kind {
            DataKind::Custom => formula(&bare),
            DataKind::List if is_formula => formula(&bare),
            DataKind::List => {
                let all = items(f);
                if all.is_empty() {
                    return Err(missing());
                }
                if all.iter().any(|i| i.contains(',')) {
                    let why = "an item of a list that is written into the rule has no comma";
                    return Err(SessionError::invalid("list_comma", why));
                }
                let list = all.join(",");
                if list.encode_utf16().count() > MAX_TEXT {
                    let why = "a list that is written into the rule is too long";
                    return Err(SessionError::invalid("list_long", why));
                }
                format!("\"{}\"", list.replace('"', "\"\""))
            }
            _ => {
                let value = stored(f, opts);
                if value.starts_with('"') && !is_formula {
                    let why = "a value of the rule is no number";
                    return Err(SessionError::invalid("no_number", why));
                }
                value
            }
        };
    }
    Ok(rule)
}

#[cfg(test)]
#[path = "plan_validation_tests.rs"]
mod tests;
