//! The head of a worksheet for a viewer's first screen (`preview::Document::sheet_tile`): the
//! rows up to a cap, read without parsing the rest of the part, and the hooks a progressive
//! reader needs around the kept sheets.

use std::sync::Arc;

use super::{
    open_entry, read_external_rels, read_part, read_rels, rels_part_of, Archive, SheetKind,
    ViewSheet, ViewWorkbook,
};
use crate::numfmt::Locale;
use crate::xlsx::style_table::StyleTable;
use crate::xlsx::EResult;

/// The head of a worksheet ([`ViewWorkbook::sheet_head`]).
pub(crate) struct SheetHead {
    /// The rows read, laid out like a full sheet (automatic row heights, tables).
    pub sheet: Arc<ViewSheet>,
    /// The rows read (exclusive end); `None` when the head is the whole sheet (the part
    /// ended before the cap; the workbook then keeps it as the parsed sheet).
    pub rows: Option<u32>,
}

impl ViewWorkbook {
    /// The sheet at tab `index` if it is parsed and kept already (then as
    /// [`ViewWorkbook::sheet_at`] returns it), without reading anything.
    pub(crate) fn kept_sheet(&self, index: usize) -> Option<EResult<Arc<ViewSheet>>> {
        self.loaded.get(index)?;
        Some(self.sheet_at(index))
    }

    /// The first rows of the sheet at tab `index`: up to row `rows` (exclusive), and further
    /// until `min_cells` cells are read; the read then stops. Shared strings and styles are
    /// the workbook's, complete. What the part writes after the rows read (merges,
    /// conditional formats, hyperlinks, print settings) is missing, and formulas without a
    /// cached value show nothing. Not kept, unless the part ended first ([`SheetHead::rows`]).
    pub(crate) fn sheet_head(
        &self,
        index: usize,
        rows: u32,
        min_cells: usize,
    ) -> EResult<SheetHead> {
        if let Some(sheet) = self.kept_sheet(index) {
            return Ok(SheetHead {
                sheet: sheet?,
                rows: None,
            });
        }
        let entry = self
            .sheets
            .get(index)
            .ok_or_else(|| format!("no sheet at index {index}"))?;
        let (Some(part), SheetKind::Worksheet) = (&entry.part, entry.kind) else {
            return Ok(SheetHead {
                sheet: self.sheet_at(index)?,
                rows: None,
            });
        };
        let mut archive = self.archive.clone();
        let (mut parsed, read) = match open_entry(&mut archive, part)? {
            Some(r) => ViewSheet::parse_head(r, self.sst.clone(), rows, min_cells)?,
            None => (ViewSheet::empty(self.sst.clone()), None),
        };
        self.lay_out(&mut archive, part, &mut parsed);
        if read.is_some() {
            return Ok(SheetHead {
                sheet: Arc::new(parsed),
                rows: read,
            });
        }
        // The whole sheet after all: keep it, as a full read would have.
        {
            let mut slot = self.loaded.slot(index).ok_or("no sheet slot")?;
            if slot.is_none() {
                *slot = Some(Arc::new(parsed));
            }
        }
        self.loaded.filled(index);
        Ok(SheetHead {
            sheet: self.sheet_at(index)?,
            rows: None,
        })
    }

    /// What a parsed worksheet needs before a viewer shows it: hyperlink targets, table and
    /// pivot styles, Excel's automatic row heights and the shown range.
    pub(super) fn lay_out(&self, archive: &mut Archive, part: &str, parsed: &mut ViewSheet) {
        if parsed.hyperlinks().iter().any(|h| h.rid.is_some()) {
            let targets = read_external_rels(archive, &rels_part_of(part));
            parsed.resolve_hyperlinks(&targets);
        }
        // Excel's automatic row heights need the fonts; a broken styles part only costs
        // them, not the sheet.
        let fonts = self
            .font_table()
            .unwrap_or_else(|_| Arc::new(StyleTable::default_for(Locale::default())));
        for rel in read_rels(archive, &rels_part_of(part)).unwrap_or_default() {
            let Ok(Some(xml)) = read_part(archive, &rel.target) else {
                continue;
            };
            let area = match rel.ty.rsplit('/').next() {
                Some("table") => {
                    parsed
                        .tables
                        .extend(super::layout::LayoutTable::parse(&xml));
                    crate::xlsx::table_style::StyleArea::parse_table(&xml)
                }
                Some("pivotTable") => crate::xlsx::table_style::parse_pivot_area(&xml),
                _ => None,
            };
            parsed.areas.extend(area);
        }
        parsed.fit_rows(&fonts);
        parsed.measure_shown(|xf| fonts.style(xf).draws());
    }
}
