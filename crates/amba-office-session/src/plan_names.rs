//! The defined names of a workbook as a person sees and changes them: what a name stands for is a formula as it
//! is typed by the signs of the person.

use amba_office::numfmt::{FormatOptions, Locale};
use amba_office::verifier::refs::formula_looks_valid;
use amba_office::xlsx::names::with_fixed_references;
use amba_office::xlsx::objects::validate_name;
use amba_office::xlsx::ops::Op;
use amba_office::xlsx::view::{DefinedName, ViewWorkbook};
use serde::{Deserialize, Serialize};

use crate::plan_cond_formats::{stored, typed};
use crate::plan_sort::sheet_of;
use crate::sheet::unreadable;
use crate::SessionError;

/// A name of the workbook.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct NameItem {
    /// The name.
    pub name: String,
    /// The sheet it is local to; `None` for one of the whole workbook.
    pub sheet: Option<String>,
    /// What it stands for, as it is typed: `=Data!$B$2:$B$13` or `=0.1`.
    pub refers_to: String,
    /// The cells it stands for; `None` for a value, a formula and cells that are not there.
    pub target: Option<NameTarget>,
}

/// Cells of a sheet.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct NameTarget {
    /// The sheet.
    pub sheet: String,
    /// The cells, in A1 form.
    pub range: String,
}

/// A change of one name. A name is found by itself and the sheet it is local to.
#[derive(Debug, Clone, Deserialize)]
#[serde(
    tag = "change",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
#[non_exhaustive]
pub enum NameChange {
    /// A new name.
    Add {
        /// The name.
        name: String,
        /// The sheet it is local to; without one it is for the whole workbook.
        #[serde(default)]
        sheet: Option<String>,
        /// What it stands for, as typed: `=A1:B3`, `=Data!A1`, `=SUM(A:A)`, `0.1` or a text.
        refers_to: String,
        /// The shown sheet, for a reference without one.
        on: String,
    },
    /// Another name, or something else to stand for. Formulas follow another name.
    Edit {
        /// The name as it is.
        name: String,
        /// The sheet it is local to.
        #[serde(default)]
        sheet: Option<String>,
        /// What it is called from now on, which may be the same.
        to: String,
        /// What it stands for, as typed.
        refers_to: String,
        /// The shown sheet, for a reference without one.
        on: String,
    },
    /// Deletes a name. Formulas that use it have an error from then on.
    Delete {
        /// The name.
        name: String,
        /// The sheet it is local to.
        #[serde(default)]
        sheet: Option<String>,
    },
}

/// Names a person does not see: hidden ones, and those of the format, as the print area.
fn is_listed(n: &DefinedName) -> bool {
    !n.hidden && !n.name.to_ascii_lowercase().starts_with("_xlnm.")
}

fn same(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

/// What is typed for the stored text of a name: always after `=`, as in a cell.
fn shown(text: &str, opts: &FormatOptions) -> String {
    let text = text.trim().trim_start_matches('=');
    let t = typed(text, opts);
    if t.starts_with('=') || text.starts_with('"') {
        format!("={text}")
    } else {
        format!("={t}")
    }
}

/// The names, in alphabetical order.
pub fn names(wb: &ViewWorkbook, locale: Locale) -> Result<Vec<NameItem>, SessionError> {
    let opts = wb.style_table(locale).map_err(unreadable)?.format_options();
    let sheets = wb.sheet_names();
    let mut out = Vec::new();
    for n in wb.defined_names().iter().filter(|n| is_listed(n)) {
        let sheet = match n.local_sheet {
            None => None,
            // Of a sheet that is not there.
            Some(i) => match sheets.get(i) {
                Some(s) => Some(s.clone()),
                None => continue,
            },
        };
        let target = wb.named_cells(n).map(|(sheet, r)| NameTarget {
            sheet,
            range: r.to_a1(),
        });
        out.push(NameItem {
            name: n.name.clone(),
            sheet,
            refers_to: shown(&n.value, &opts),
            target,
        });
    }
    out.sort_by_key(|n| (n.name.to_lowercase(), n.sheet.clone()));
    Ok(out)
}

/// The text to store for what was typed on the sheet `on`.
fn to_store(
    wb: &ViewWorkbook,
    text: &str,
    on: &str,
    opts: &FormatOptions,
) -> Result<String, SessionError> {
    let text = text.trim();
    let bare = text.strip_prefix('=').unwrap_or(text).trim();
    if bare.is_empty() {
        let why = "what the name stands for is missing";
        return Err(SessionError::invalid("name_empty", why));
    }
    let fixed = with_fixed_references(bare, on);
    let mut cells = DefinedName::default();
    cells.value = fixed.clone();
    // Cells are meant without `=` too.
    if wb.named_cells(&cells).is_some() {
        return Ok(fixed);
    }
    // A number by the signs of the person, also after `=`.
    let value = stored(bare, opts);
    if !value.starts_with('"') {
        return Ok(value);
    }
    if !text.starts_with('=') {
        return Ok(value);
    }
    let formula = with_fixed_references(&stored(text, opts), on);
    formula_looks_valid(&formula).map_err(|e| SessionError::invalid("bad_formula", e))?;
    Ok(formula)
}

/// Whether `name` may be given to something new.
fn free(wb: &ViewWorkbook, name: &str, sheet: Option<&str>, any: bool) -> Result<(), SessionError> {
    validate_name(name).map_err(|e| SessionError::invalid("name_bad", e))?;
    if name.to_ascii_lowercase().starts_with("_xlnm.") {
        let why = format!("{name} is a name of the format");
        return Err(SessionError::invalid("name_bad", why));
    }
    let sheets = wb.sheet_names();
    let on = |n: &DefinedName| {
        n.local_sheet
            .and_then(|i| sheets.get(i))
            .map(String::as_str)
    };
    let mut names = wb.defined_names().iter();
    let named = names.any(|n| same(&n.name, name) && (any || on(n) == sheet));
    // A sheet of another kind has no tables.
    let tables = |s: &String| wb.tables(s).unwrap_or_default();
    let of_table = |s: &String| tables(s).iter().any(|t| same(&t.name, name));
    if named || sheets.iter().any(of_table) {
        let why = format!("the name {name} is taken");
        return Err(SessionError::invalid("name_taken", why));
    }
    Ok(())
}

/// The operations of a change.
pub fn names_ops(
    wb: &ViewWorkbook,
    change: NameChange,
    locale: Locale,
) -> Result<Vec<Op>, SessionError> {
    let opts = wb.style_table(locale).map_err(unreadable)?.format_options();
    let found = |name: &str, sheet: &Option<String>| {
        let missing = || SessionError::invalid("no_name", format!("there is no name {name}"));
        let all = names(wb, locale)?;
        let mut all = all.into_iter();
        all.find(|n| same(&n.name, name) && &n.sheet == sheet)
            .ok_or_else(missing)
    };
    match change {
        NameChange::Add {
            name,
            sheet,
            refers_to,
            on,
        } => {
            sheet_of(wb, sheet.as_deref().unwrap_or(&on))?;
            let name = name.trim().to_string();
            free(wb, &name, sheet.as_deref(), false)?;
            let refers_to = to_store(wb, &refers_to, &on, &opts)?;
            Ok(vec![Op::SetDefinedName {
                name,
                refers_to,
                sheet,
            }])
        }
        NameChange::Edit {
            name,
            sheet,
            to,
            refers_to,
            on,
        } => {
            let old = found(&name, &sheet)?;
            let to = to.trim().to_string();
            let mut ops = Vec::new();
            if to != old.name {
                if !same(&to, &old.name) {
                    free(wb, &to, sheet.as_deref(), true)?;
                }
                ops.push(Op::RenameDefinedName {
                    name: old.name.clone(),
                    to: to.clone(),
                    sheet: sheet.clone(),
                });
            }
            if refers_to.trim() != old.refers_to {
                ops.push(Op::SetDefinedName {
                    name: to,
                    refers_to: to_store(wb, &refers_to, &on, &opts)?,
                    sheet,
                });
            }
            if ops.is_empty() {
                let why = "nothing of the name changes";
                return Err(SessionError::invalid("no_change", why));
            }
            Ok(ops)
        }
        NameChange::Delete { name, sheet } => {
            let name = found(&name, &sheet)?.name;
            Ok(vec![Op::DeleteDefinedName { name, sheet }])
        }
    }
}

#[cfg(test)]
#[path = "plan_names_tests.rs"]
mod tests;
