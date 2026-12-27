//! Changes of the sheet tabs as operations: add, rename, delete, duplicate, move, hide, unhide
//! and colour sheets.
//!
//! The engine does the work: a rename follows into every formula, name, chart, validation and
//! conditional format; a delete turns references into `#REF!` as Excel does
//! ([`ref_errors_if_deleted`] counts them first); a move keeps sheet-local names and the active
//! tab. A new sheet and a copy go right after the sheet they were made from. A sheet is hidden as
//! `hidden` only, never `veryHidden`; unhide also shows a `veryHidden` one.

use std::path::Path;

use amba_office::xlsx::ops::Op;
use amba_office::xlsx::sheet_tabs;
use amba_office::xlsx::sheets::clean_sheet_name;
use amba_office::xlsx::view::{SheetState, ViewWorkbook};
use serde::Deserialize;

use crate::edit::refused;
use crate::SessionError;

/// Changes one plan may hold.
pub const MAX_OPS: usize = 20;

/// One change of the sheet tabs. Sheets are named exactly as listed.
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[non_exhaustive]
pub enum SheetOp {
    /// A new empty sheet.
    Add {
        /// The sheet it goes right after. Without one it goes to the end; in an `.xls` always.
        #[serde(default)]
        after: Option<String>,
        /// Its name; without one the first free `Sheet4`, `Sheet5`, ….
        #[serde(default)]
        name: Option<String>,
    },
    /// Another name for a sheet.
    Rename {
        /// The sheet.
        sheet: String,
        /// Its new name.
        to: String,
    },
    /// Deletes a sheet with its cells.
    Delete {
        /// The sheet.
        sheet: String,
    },
    /// A copy right after the sheet.
    Duplicate {
        /// The sheet to copy.
        sheet: String,
        /// The name of the copy; without one `Name (2)`.
        #[serde(default)]
        name: Option<String>,
    },
    /// Moves a sheet.
    Move {
        /// The sheet.
        sheet: String,
        /// Its new place among all sheets, from 0.
        to: u32,
    },
    /// Hides a sheet.
    Hide {
        /// The sheet.
        sheet: String,
    },
    /// Shows a hidden sheet.
    Unhide {
        /// The sheet.
        sheet: String,
    },
    /// Colours the tab of a sheet.
    TabColor {
        /// The sheet.
        sheet: String,
        /// `RRGGBB`, or `None` to clear.
        #[serde(default)]
        color: Option<String>,
    },
}

/// The operations of some [`SheetOp`]s.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct SheetsPlan {
    /// What to give [`Session::plan_and_apply`](crate::Session::plan_and_apply).
    pub ops: Vec<Op>,
    /// The sheet to show afterwards: the new, renamed, moved or shown sheet, or the neighbour of
    /// a deleted or hidden one.
    pub active: Option<String>,
}

impl SheetsPlan {
    /// The sheet to show when `visible` are the visible sheets of the written file, in tab order:
    /// [`active`](SheetsPlan::active) when it is one of them, else the first.
    pub fn active_among(&self, visible: &[&str]) -> String {
        // A file may name a sheet with characters that go when its names are written.
        let active = self.active.as_deref().map(clean_sheet_name);
        visible
            .iter()
            .find(|v| active.as_deref() == Some(&*clean_sheet_name(v)))
            .or_else(|| visible.first())
            .copied()
            .unwrap_or_default()
            .to_string()
    }
}

/// The sheet list as the batch goes: names and whether each is visible.
struct Tabs(Vec<(String, bool)>);

impl Tabs {
    fn index(&self, name: &str) -> Result<usize, SessionError> {
        self.0
            .iter()
            .position(|(n, _)| n == name)
            .ok_or_else(|| SessionError::invalid("no_sheet", format!("no sheet named {name}")))
    }

    fn taken(&self, name: &str) -> bool {
        let low = name.to_lowercase();
        self.0.iter().any(|(n, _)| n.to_lowercase() == low)
    }

    /// The first free `Sheet N` from the sheet count up, as Excel numbers new sheets.
    fn new_name(&self) -> String {
        (self.0.len() + 1..)
            .map(|n| format!("Sheet{n}"))
            .find(|n| !self.taken(n))
            .unwrap_or_default()
    }

    /// `Name (2)`, `Name (3)`, …; the base is cut so the name stays within 31 characters.
    fn copy_name(&self, of: &str) -> String {
        // "Name (2)" copies as "Name (3)", not "Name (2) (2)".
        let base = of
            .strip_suffix(')')
            .and_then(|s| s.rsplit_once(" ("))
            .filter(|(b, n)| {
                !b.is_empty() && !n.is_empty() && n.chars().all(|c| c.is_ascii_digit())
            })
            .map_or(of, |(b, _)| b);
        (2..)
            .map(|n| {
                let suffix = format!(" ({n})");
                let keep = 31usize.saturating_sub(suffix.chars().count());
                format!("{}{suffix}", base.chars().take(keep).collect::<String>())
            })
            .find(|n| !self.taken(n))
            .unwrap_or_default()
    }

    /// The visible sheet next to `i` (after it, else before it).
    fn neighbour(&self, i: usize) -> Option<String> {
        let vis = |j: &usize| self.0[*j].1 && *j != i;
        (i + 1..self.0.len())
            .find(vis)
            .or_else(|| (0..i).rev().find(vis))
            .map(|j| self.0[j].0.clone())
    }
}

/// The engine ops of `ops` on the sheet list `tabs`, and the sheet to select afterwards.
fn engine_ops(tabs: &mut Tabs, ops: &[SheetOp]) -> Result<(Vec<Op>, Option<String>), SessionError> {
    let mut out = Vec::new();
    let mut active = None;
    for op in ops {
        match op {
            SheetOp::Add { after, name } => {
                let name = name.as_deref().map(clean_sheet_name);
                let name = name.unwrap_or_else(|| tabs.new_name());
                let at = match after {
                    Some(a) => tabs.index(a)? + 1,
                    None => tabs.0.len(),
                };
                out.push(Op::AddSheet { name: name.clone() });
                out.push(Op::MoveSheet {
                    name: name.clone(),
                    to: at as u32,
                });
                tabs.0.insert(at, (name.clone(), true));
                active = Some(name);
            }
            SheetOp::Rename { sheet, to } => {
                let i = tabs.index(sheet)?;
                let to = &clean_sheet_name(to);
                out.push(Op::RenameSheet {
                    from: sheet.clone(),
                    to: to.clone(),
                });
                tabs.0[i].0 = to.clone();
                active = Some(to.clone());
            }
            SheetOp::Delete { sheet } => {
                let i = tabs.index(sheet)?;
                let next = tabs.neighbour(i).ok_or_else(|| {
                    SessionError::invalid(
                        "only_visible_sheet",
                        "cannot delete the only visible sheet",
                    )
                })?;
                out.push(Op::DeleteSheet {
                    name: sheet.clone(),
                    allow_ref_errors: true,
                });
                tabs.0.remove(i);
                active = Some(next);
            }
            SheetOp::Duplicate { sheet, name } => {
                let i = tabs.index(sheet)?;
                let name = name.as_deref().map(clean_sheet_name);
                let name = name.unwrap_or_else(|| tabs.copy_name(&clean_sheet_name(sheet)));
                out.push(Op::CopySheet {
                    from: sheet.clone(),
                    name: name.clone(),
                });
                out.push(Op::MoveSheet {
                    name: name.clone(),
                    to: (i + 1) as u32,
                });
                tabs.0.insert(i + 1, (name.clone(), true));
                active = Some(name);
            }
            SheetOp::Move { sheet, to } => {
                let i = tabs.index(sheet)?;
                let t = tabs.0.remove(i);
                let to = (*to as usize).min(tabs.0.len());
                tabs.0.insert(to, t);
                out.push(Op::MoveSheet {
                    name: sheet.clone(),
                    to: to as u32,
                });
                active = Some(sheet.clone());
            }
            SheetOp::Hide { sheet } => {
                let i = tabs.index(sheet)?;
                let next = tabs.neighbour(i).ok_or_else(|| {
                    SessionError::invalid(
                        "only_visible_sheet",
                        "cannot hide the only visible sheet",
                    )
                })?;
                out.push(Op::SetSheetHidden {
                    name: sheet.clone(),
                    hidden: true,
                });
                tabs.0[i].1 = false;
                active = Some(next);
            }
            SheetOp::Unhide { sheet } => {
                let i = tabs.index(sheet)?;
                out.push(Op::SetSheetHidden {
                    name: sheet.clone(),
                    hidden: false,
                });
                tabs.0[i].1 = true;
                active = Some(sheet.clone());
            }
            SheetOp::TabColor { sheet, color } => {
                tabs.index(sheet)?;
                out.push(Op::SetTabColor {
                    name: sheet.clone(),
                    color: color.clone(),
                });
                active = active.or_else(|| Some(sheet.clone()));
            }
        }
    }
    Ok((out, active))
}

/// Refuses an empty list and one of more than [`MAX_OPS`] changes. [`plan_sheets`] does too; this
/// needs no file.
pub fn check_sheets(ops: &[SheetOp]) -> Result<(), SessionError> {
    if ops.is_empty() || ops.len() > MAX_OPS {
        return Err(SessionError::invalid(
            "sheet_changes",
            format!("1 to {MAX_OPS} sheet changes per call"),
        ));
    }
    Ok(())
}

/// The operations that make `ops`, in order, on the sheets of `wb`, the open view of `file`.
///
/// The view of an `.xls` does not tell that it is one, so `file` does.
pub fn plan_sheets(
    wb: &ViewWorkbook,
    file: &Path,
    ops: &[SheetOp],
) -> Result<SheetsPlan, SessionError> {
    check_sheets(ops)?;
    let mut tabs = Tabs(
        wb.sheets()
            .iter()
            .map(|s| (s.name.clone(), s.state == SheetState::Visible))
            .collect(),
    );
    // An .xls cannot move a sheet in front of a chart sheet yet, so "+" adds at the end there.
    let at_end: Vec<SheetOp>;
    let ops = if file
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("xls"))
    {
        at_end = ops
            .iter()
            .map(|op| {
                if let SheetOp::Add { name, .. } = op {
                    SheetOp::Add {
                        after: None,
                        name: name.clone(),
                    }
                } else {
                    op.clone()
                }
            })
            .collect();
        &at_end[..]
    } else {
        ops
    };
    let (ops, active) = engine_ops(&mut tabs, ops)?;
    Ok(SheetsPlan { ops, active })
}

/// How many formulas, names and chart series would become `#REF!` if `sheet` were deleted from
/// the workbook `bytes` of `file`. What the engine does not delete (a sheet with a table or a
/// pivot table, the last visible sheet) is refused with its reason.
pub fn ref_errors_if_deleted(
    file: &Path,
    mut bytes: Vec<u8>,
    sheet: &str,
) -> Result<usize, SessionError> {
    if file
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("xls"))
    {
        bytes = crate::older::xls::to_xlsx(&bytes)
            .map_err(|e| SessionError::invalid(e.code(), format!("{}: {e}", e.code())))?;
    } else if file
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("xlsb"))
    {
        bytes = crate::older::xlsb::to_xlsx(&bytes)
            .map_err(|e| SessionError::invalid(e.code(), format!("{}: {e}", e.code())))?;
    }
    sheet_tabs::ref_errors_if_deleted(bytes, sheet).map_err(refused)
}

#[cfg(test)]
#[path = "plan_sheets_tests.rs"]
mod tests;
