//! Reading tables: table style, conditional formatting by `w:tblLook`, grid, rows and cells
//! (nested tables are read recursively as blocks of their cell).

use crate::verifier::xml::El;

use super::props::VMerge;
use super::props::{attr, child_val, num};
use super::read::{Cell, Reader, Row, Table, MAX_DEPTH};
use super::revisions::{self, Mark, Open, RevisionKind};
use super::styles::{CellCond, TblLook};

impl Reader<'_> {
    pub(super) fn table(&mut self, t: &El, depth: usize) -> Option<Table> {
        if depth > MAX_DEPTH {
            return None;
        }
        let tpr = t.child("tblPr");
        let own_style = tpr.and_then(|p| child_val(p, "tblStyle")).map(String::from);
        let style = self
            .styles
            .table_style(own_style.as_deref())
            .map(String::from);
        let (mut fmt, row_base, cell_base) = self.styles.table_base(style.as_deref());
        if let Some(p) = tpr {
            fmt.apply(p, &self.styles.theme);
        }
        let look = tpr
            .and_then(|p| p.child("tblLook"))
            .map(TblLook::of)
            .unwrap_or_default();
        let grid: Vec<f32> = t
            .child("tblGrid")
            .map(|g| {
                g.els()
                    .filter(|c| c.local() == "gridCol")
                    .map(|c| attr(c, "w").and_then(num).unwrap_or(0.0).max(0.0) / 20.0)
                    .take(256)
                    .collect()
            })
            .unwrap_or_default();
        let grid_twips: Vec<u32> = grid.iter().map(|w| (w * 20.0).round() as u32).collect();
        // Changed table properties: one revision at the table's first paragraph.
        if let Some(e) = tpr.and_then(|p| p.child("tblPrChange")) {
            self.record(
                e,
                RevisionKind::TableFormat,
                Default::default(),
                String::new(),
            );
        }
        let map_slot = if self.table_nest == 0 && self.next_id.is_some() {
            self.tables.push(super::TableMap {
                cells: Vec::new(),
                grid: grid_twips.clone(),
                header_rows: 0,
            });
            Some(self.tables.len() - 1)
        } else {
            None
        };
        let story_slot = if self.table_nest == 0 && self.next_id.is_none() {
            match self.story.as_mut() {
                Some(c) if c.part.is_some() => {
                    let index = c.tables;
                    c.tables += 1;
                    self.story_tables.push(super::StoryTableMap {
                        part: c.part.clone().unwrap_or_default(),
                        index,
                        cells: Vec::new(),
                        grid: grid_twips.clone(),
                        header_rows: 0,
                    });
                    Some(self.story_tables.len() - 1)
                }
                _ => None,
            }
        } else {
            None
        };
        self.table_nest += 1;
        let row_els = table_rows(t);
        let n_rows = row_els.len();
        let mut rows = Vec::new();
        for (ri, tr) in row_els.into_iter().enumerate() {
            // As in `blocks`: a table can be the whole document.
            if crate::preview::guard::expired_every(ri, 16) {
                break;
            }
            let mut rf = row_base.clone();
            if let Some(p) = tr.child("trPr") {
                rf.apply(p);
            }
            let cell_els = row_cells(tr);
            let n_cells = cell_els.len();
            let mut cells = Vec::new();
            let mut grid_col = 0u32;
            let trpr = tr.child("trPr");
            let row_rev = trpr.and_then(|p| {
                p.els().find_map(|e| match e.local() {
                    "ins" => Some((e, RevisionKind::RowInsert)),
                    "del" => Some((e, RevisionKind::RowDelete)),
                    _ => None,
                })
            });
            let first_para = self.next_para();
            let revs_before = self.revisions.len();
            let mut opened = 0;
            if let Some((e, kind)) = row_rev {
                let open = self.record(e, kind, Default::default(), String::new());
                if self.markup {
                    self.open.push(open);
                    opened += 1;
                }
            }
            if let Some(e) = trpr.and_then(|p| p.child("trPrChange")) {
                let open = self.record(
                    e,
                    RevisionKind::TableFormat,
                    Default::default(),
                    String::new(),
                );
                if self.markup {
                    self.open.push(open);
                    opened += 1;
                }
            }
            for (ci, tc) in cell_els.into_iter().enumerate() {
                let band_row = if look.first_row {
                    ri as i64 - 1
                } else {
                    ri as i64
                };
                let cond = CellCond {
                    first_row: look.first_row && ri == 0,
                    last_row: look.last_row && ri + 1 == n_rows && n_rows > 1,
                    first_col: look.first_col && ci == 0,
                    last_col: look.last_col && ci + 1 == n_cells && n_cells > 1,
                    band1: look.h_band && band_row >= 0 && band_row % 2 == 0,
                    band2: look.h_band && band_row >= 0 && band_row % 2 == 1,
                };
                let conds: Vec<El> = self
                    .styles
                    .table_cond(style.as_deref(), cond)
                    .into_iter()
                    .cloned()
                    .collect();
                let mut cf = cell_base.clone();
                for c in &conds {
                    if let Some(x) = c.child("tcPr") {
                        cf.apply(x, &self.styles.theme);
                    }
                }
                if let Some(x) = tc.child("tcPr") {
                    cf.apply(x, &self.styles.theme);
                }
                let cell_change = tc
                    .child("tcPr")
                    .and_then(|x| x.child("tcPrChange"))
                    .map(|e| {
                        self.record(
                            e,
                            RevisionKind::TableFormat,
                            Default::default(),
                            String::new(),
                        )
                    });
                let cell_bar = self.markup && cell_change.is_some();
                if let (true, Some(o)) = (cell_bar, cell_change) {
                    self.open.push(Open {
                        mark: Mark::Bar,
                        ..o
                    });
                }
                self.table_ctx.push((style.clone(), conds));
                let mut blocks = Vec::new();
                let first_in_cell = self.next_para();
                let story_first = self.story_base + self.story_paras.len() as u32;
                self.blocks(tc, &mut blocks, depth);
                super::read::trim_auto_spacing(&mut blocks, true);
                let story_next = self.story_base + self.story_paras.len() as u32;
                if let (Some(slot), true) = (story_slot, story_next > story_first) {
                    self.story_tables[slot].cells.push(super::TableCellMap {
                        row: ri as u32,
                        col: grid_col,
                        col_span: cf.span,
                        v_merge: match cf.vmerge {
                            VMerge::None => 0,
                            VMerge::Restart => 1,
                            VMerge::Continue => 2,
                        },
                        first: story_first,
                        last: story_next - 1,
                    });
                }
                if let (Some(slot), Some(first), Some(next)) =
                    (map_slot, first_in_cell, self.next_para())
                {
                    self.tables[slot].cells.push(super::TableCellMap {
                        row: ri as u32,
                        col: grid_col,
                        col_span: cf.span,
                        v_merge: match cf.vmerge {
                            VMerge::None => 0,
                            VMerge::Restart => 1,
                            VMerge::Continue => 2,
                        },
                        first,
                        last: next.saturating_sub(1).max(first),
                    });
                }
                grid_col += cf.span;
                self.table_ctx.pop();
                if cell_bar {
                    self.open.pop();
                }
                cells.push(Cell { fmt: cf, blocks });
            }
            for _ in 0..opened {
                self.open.pop();
            }
            // The row's revision spans its paragraphs; its text is theirs.
            if let (Some((_, kind)), Some(first)) = (row_rev, first_para) {
                let last = self
                    .next_para()
                    .map(|n| n.saturating_sub(1))
                    .unwrap_or(first);
                let text = revisions::short(&self.texts_of(first, last));
                if let Some(r) = self.revisions.get_mut(revs_before) {
                    r.last_paragraph = last.max(first);
                    r.text = text;
                }
                // Final view: a deleted row is not laid out (its paragraphs keep their indexes).
                if kind == RevisionKind::RowDelete && !self.markup {
                    continue;
                }
            } else if !self.markup && matches!(row_rev, Some((_, RevisionKind::RowDelete))) {
                continue;
            }
            rows.push(Row { fmt: rf, cells });
        }
        self.table_nest -= 1;
        let header_rows = rows.iter().take_while(|r| r.fmt.header).count() as u32;
        if let Some(slot) = map_slot {
            self.tables[slot].header_rows = header_rows;
        }
        if let Some(slot) = story_slot {
            self.story_tables[slot].header_rows = header_rows;
        }
        if rows.is_empty() && n_rows > 0 {
            // Final view: every row was deleted.
            return None;
        }
        Some(Table { fmt, grid, rows })
    }
}

/// Rows of a table, looking through content controls and custom XML around rows.
fn table_rows(t: &El) -> Vec<&El> {
    let mut out = Vec::new();
    fn rec<'a>(e: &'a El, out: &mut Vec<&'a El>, depth: usize) {
        for c in e.els() {
            match c.local() {
                "tr" => out.push(c),
                "sdt" | "sdtContent" | "customXml" | "ins" if depth < 8 => rec(c, out, depth + 1),
                _ => {}
            }
        }
    }
    rec(t, &mut out, 0);
    out
}

/// Cells of a row, looking through content controls around cells.
fn row_cells(tr: &El) -> Vec<&El> {
    let mut out = Vec::new();
    fn rec<'a>(e: &'a El, out: &mut Vec<&'a El>, depth: usize) {
        for c in e.els() {
            match c.local() {
                "tc" => out.push(c),
                "sdt" | "sdtContent" | "customXml" if depth < 8 => rec(c, out, depth + 1),
                _ => {}
            }
        }
    }
    rec(tr, &mut out, 0);
    out
}
