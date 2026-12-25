//! Pivot tables of an .xlsx: the agent's description and refresh from the source data
//! (X2P-P1). Refresh recomputes the cache, the row and column items and the cells of the
//! pivot's location for the shapes in `def`; anything else is refused whole.

mod create;
mod data;
mod def;
mod edit;
mod group;
mod layout;
mod refusal;
mod write;

#[doc(hidden)]
pub mod fixture;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_create;
#[cfg(test)]
mod tests_edit;
#[cfg(test)]
mod tests_edit_groups;
#[cfg(test)]
mod tests_group;

use serde::Serialize;
use serde_json::Value;

use super::scope::EditScope;
use super::{EResult, Workbook};
pub use create::{AxisSpec, Created, GroupSpec, PivotOp, PivotSpec, ValueSpec};
use def::PivotDef;
pub use edit::{Edited, PanelAxis, PanelField, PanelValue, PivotEdit, PivotPanel};
#[allow(deprecated)]
pub use refusal::Refusal;
pub use refusal::{PivotRefusal, PivotWrite};
pub use write::Refreshed;

/// The parts of one pivot table.
#[derive(Clone, Debug)]
pub struct PivotParts {
    /// Sheet name holding the pivot.
    pub sheet: String,
    /// Worksheet part holding the pivot.
    pub sheet_part: String,
    /// The `pivotTableDefinition` part.
    pub table: String,
    /// The `pivotCacheDefinition` part.
    pub cache: String,
    /// Records part; `None` when the cache keeps none (`saveData="0"`).
    pub records: Option<String>,
}

/// One pivot as the grid lists it: where it is and whether "Làm mới pivot" can run.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct PivotInfo {
    /// Sheet holding the pivot.
    pub sheet: String,
    /// The pivot table's name.
    pub name: String,
    /// The `location ref` (`A3:G11`).
    pub location: String,
    /// Whether refresh reproduces this pivot exactly.
    pub refreshable: bool,
    /// The owner-facing Vietnamese reason when it cannot be refreshed.
    pub notice: Option<String>,
    /// The same as `code` and `params`, for a viewer with its own sentences.
    #[serde(flatten)]
    pub refusal: Option<PivotRefusal>,
}

impl Workbook {
    /// Every pivot table of the workbook, in sheet order.
    pub fn pivot_parts(&mut self) -> EResult<Vec<PivotParts>> {
        let mut out = vec![];
        for s in self.sheets()? {
            if s.part.is_empty() || !self.has_part(&s.part) {
                continue;
            }
            for rel in self
                .rels_of(&s.part)?
                .into_iter()
                .filter(|r| r.kind == "pivotTable")
            {
                let Some(cache) = self
                    .rels_of(&rel.target)?
                    .into_iter()
                    .find(|r| r.kind == "pivotCacheDefinition")
                else {
                    continue;
                };
                let records = self
                    .rels_of(&cache.target)?
                    .into_iter()
                    .find(|r| r.kind == "pivotCacheRecords")
                    .map(|r| r.target)
                    .filter(|t| self.has_part(t));
                out.push(PivotParts {
                    sheet: s.name.clone(),
                    sheet_part: s.part.clone(),
                    table: rel.target,
                    cache: cache.target,
                    records,
                });
            }
        }
        Ok(out)
    }

    /// The parsed definition of one pivot.
    pub(crate) fn pivot_def(&mut self, p: &PivotParts) -> EResult<PivotDef> {
        let days = self.calendar()?;
        let cache = self.doc(&p.cache)?.root.clone();
        let pt = &self.doc(&p.table)?.root;
        PivotDef::parse(pt, &cache, days)
    }

    /// Every pivot of the workbook with its location and refresh verdict (the grid's list).
    pub fn pivot_list(&mut self) -> EResult<Vec<PivotInfo>> {
        let mut out = vec![];
        for p in self.pivot_parts()? {
            let root = &self.doc(&p.table)?.root;
            let name = root.get("name").unwrap_or("").to_string();
            let location = root
                .child("location")
                .and_then(|l| l.get("ref"))
                .unwrap_or("")
                .to_string();
            let said = |r: &PivotRefusal| r.notice(PivotWrite::Refresh);
            let (notice, refusal) = match self.pivot_def(&p) {
                Ok(d) => (d.refusal.as_ref().map(said), d.refusal),
                Err(e) => {
                    let r = PivotRefusal::Unreadable;
                    (Some(format!("{} ({e})", said(&r))), Some(r))
                }
            };
            out.push(PivotInfo {
                sheet: p.sheet,
                name,
                location,
                refreshable: notice.is_none(),
                notice,
                refusal,
            });
        }
        Ok(out)
    }

    /// Agent descriptions of every pivot table (name, location, source, fields, layout).
    pub fn describe_pivots(&mut self) -> EResult<Vec<Value>> {
        let mut out = vec![];
        for p in self.pivot_parts()? {
            let loc = self
                .doc(&p.table)?
                .root
                .child("location")
                .and_then(|l| l.get("ref"))
                .unwrap_or("")
                .to_string();
            match self.pivot_def(&p) {
                Ok(d) => out.push(d.describe(&p.sheet, &loc)),
                Err(e) => {
                    out.push(serde_json::json!({ "sheet": p.sheet, "location": loc, "error": e }))
                }
            }
        }
        Ok(out)
    }

    /// Refreshes pivot tables from their source data: every pivot of the workbook, of
    /// `sheet`, or the one named `name`. A pivot outside the refreshable shapes refuses the
    /// whole call with its coded notice ([`PivotRefusal::message`]); nothing is half-refreshed.
    pub fn refresh_pivots(
        &mut self,
        sheet: Option<&str>,
        name: Option<&str>,
        scope: &mut EditScope,
    ) -> EResult<Vec<Refreshed>> {
        let sheet = match sheet {
            Some(s) => Some(self.sheet(s)?.name),
            None => None,
        };
        let all = self.pivot_parts()?;
        let mut picked = vec![];
        for p in all {
            if sheet.as_ref().is_some_and(|s| *s != p.sheet) {
                continue;
            }
            if let Some(n) = name {
                let pn = self
                    .doc(&p.table)?
                    .root
                    .get("name")
                    .unwrap_or("")
                    .to_string();
                if !pn.eq_ignore_ascii_case(n) {
                    continue;
                }
            }
            picked.push(p);
        }
        if picked.is_empty() {
            return Err(match (name, &sheet) {
                (Some(n), _) => format!("no pivot table named '{n}'"),
                (None, Some(s)) => format!("sheet '{s}' has no pivot table"),
                (None, None) => "the workbook has no pivot table".into(),
            });
        }
        let mut out = vec![];
        for p in &picked {
            let name = self
                .doc(&p.table)?
                .root
                .get("name")
                .unwrap_or("")
                .to_string();
            out.push(
                self.refresh_one(p, scope)
                    .map_err(|e| format!("{name}: {e}"))?,
            );
        }
        Ok(out)
    }
}
