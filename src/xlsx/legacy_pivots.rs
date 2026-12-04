//! Pivot tables of a `.xls` or `.xlsb` twin (X2P-P3). The binary converters list them in
//! `xl/legacyPivots.xml` ([`crate::xls::pivots`]); the twin has no pivot parts, so the
//! viewer shows the pivot's cells as they were saved. Here the list follows row, column and
//! sheet-name edits by the same rules the binary save applies, and `inspect` names them.
//! An edit that cuts a pivot or deletes its whole source is refused by the binary save, with
//! its stable `xls_structure_unsupported` / `xlsb_structure_unsupported` code.

use crate::verifier::refs::{Axis, RefEdit};
use serde_json::{json, Value};

use super::{EResult, Workbook};
use crate::xls::pivots::{self, Listed, Source, TWIN_PART};

impl Workbook {
    /// The pivots of a binary workbook's twin (empty for an .xlsx).
    pub(crate) fn legacy_pivots(&mut self) -> EResult<Vec<Listed>> {
        if !self.has_part(TWIN_PART) {
            return Ok(Vec::new());
        }
        Ok(pivots::from_twin(&self.doc(TWIN_PART)?.root))
    }

    /// Agent descriptions of the twin's pivots, next to the .xlsx pivots in `inspect`.
    pub(super) fn describe_legacy_pivots(&mut self) -> EResult<Vec<Value>> {
        Ok(self
            .legacy_pivots()?
            .into_iter()
            .map(|p| {
                let mut v = json!({
                    "sheet": p.sheet,
                    "name": p.name,
                    "location": p.location,
                    "row_fields": p.fields[0],
                    "column_fields": p.fields[1],
                    "page_fields": p.pages,
                    "data_fields": p.fields[2],
                    "values": p.values,
                    "kept": "saved as in the file; rows and columns around it can be inserted or deleted, refresh needs .xlsx",
                });
                match p.source {
                    Source::Range { sheet, area } => {
                        v["source"] = json!(format!("'{}'!{area}", sheet.replace('\'', "''")))
                    }
                    Source::Name(n) => v["source"] = json!(n),
                    Source::Other => v["source"] = json!("external or unknown"),
                }
                v
            })
            .collect())
    }

    /// Moves the twin's pivot locations and sources for `edit` (row, column or rename).
    pub(super) fn move_legacy_pivots(&mut self, edit: &RefEdit) -> EResult<()> {
        let mut list = self.legacy_pivots()?;
        if list.is_empty() {
            return Ok(());
        }
        let before = list.clone();
        for p in &mut list {
            match edit {
                RefEdit::Rename { from, to } => {
                    if &p.sheet == from {
                        p.sheet = to.clone();
                    }
                    if let Source::Range { sheet, .. } = &mut p.source {
                        if sheet == from {
                            *sheet = to.clone();
                        }
                    }
                }
                RefEdit::Insert { sheet, axis, .. } | RefEdit::Delete { sheet, axis, .. } => {
                    let axis: Axis = *axis;
                    if &p.sheet == sheet {
                        if let Some(m) = pivots::parse_area(&p.location)
                            .and_then(|a| pivots::moved_area(a, edit, axis))
                        {
                            p.location = pivots::area_text(m[0], m[1], m[2], m[3]);
                        }
                    }
                    if let Source::Range { sheet: s, area } = &mut p.source {
                        if s == sheet {
                            if let Some(m) = pivots::parse_area(area)
                                .and_then(|a| pivots::moved_area(a, edit, axis))
                            {
                                *area = pivots::area_text(m[0], m[1], m[2], m[3]);
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        if list != before {
            if let Some(xml) = pivots::twin_xml(&list) {
                self.put_raw(TWIN_PART, xml.into_bytes());
            }
        }
        Ok(())
    }
}
