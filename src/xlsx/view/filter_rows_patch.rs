//! A filter splice ([`crate::xlsx::filter_patch`]) applied to a parsed [`ViewSheet`] in
//! memory: the sheet's filter and the hidden flags of the rows it changed.

use std::collections::BTreeSet;
use std::sync::OnceLock;

use super::{RowMeta, ViewSheet};
use crate::xlsx::auto_filter::AutoFilter;
use crate::xlsx::style_table::StyleTable;

impl ViewSheet {
    /// A copy of this laid-out sheet with filter `filter` and 0-based rows `hidden` hidden
    /// and `shown` shown, as a parse of the spliced file reads them: a row's `<row>`
    /// attributes as the splice wrote them, then its automatic height.
    pub(in crate::xlsx::view) fn with_filter_patch(
        &self,
        filter: Option<AutoFilter>,
        hidden: &[u32],
        shown: &[u32],
        table: &StyleTable,
    ) -> ViewSheet {
        let mut rows_file = self.rows_file.clone();
        for &r in hidden {
            match rows_file.binary_search_by_key(&r, |m| m.0) {
                Ok(i) => rows_file[i].1.hidden = true,
                Err(i) => rows_file.insert(
                    i,
                    (
                        r,
                        RowMeta {
                            hidden: true,
                            ..Default::default()
                        },
                    ),
                ),
            }
        }
        for &r in shown {
            if let Ok(i) = rows_file.binary_search_by_key(&r, |m| m.0) {
                let m = &mut rows_file[i].1;
                m.hidden = false;
                // A row left with no height, flag or style has no attributes a parse keeps.
                if m.height.is_none() && m.style.is_none() && !self.rows_hidden_by_default {
                    rows_file.remove(i);
                }
            }
        }
        let mut s = ViewSheet {
            sst: self.sst.clone(),
            hyperlinks: self.hyperlinks.clone(),
            cells: self.cells.clone(),
            pool: self.pool.clone(),
            formulas: self.formulas.clone(),
            shared: self.shared.clone(),
            arrays: self.arrays.clone(),
            asked: self.asked.clone(),
            dimension: self.dimension,
            used: self.used,
            values: self.values,
            merges: self.merges.clone(),
            cols: self.cols.clone(),
            rows: self.rows.clone(),
            rows_file,
            shown: self.shown,
            styled_empty: self.styled_empty.clone(),
            zoom: self.zoom,
            default_row_height: self.default_row_height,
            default_row_height_set: self.default_row_height_set,
            default_col_width: self.default_col_width,
            base_col_width: self.base_col_width,
            rows_hidden_by_default: self.rows_hidden_by_default,
            mdw: self.mdw,
            date1904: self.date1904,
            frozen: self.frozen.clone(),
            show_grid_lines: self.show_grid_lines,
            cf_xml: self.cf_xml.clone(),
            number_text_ignored: self.number_text_ignored.clone(),
            cf: OnceLock::new(),
            cf_stats: OnceLock::new(),
            rule_cells: Default::default(),
            outside: self.outside.clone(),
            areas: self.areas.clone(),
            tables: self.tables.clone(),
            auto_filter: filter,
            print_xml: self.print_xml.clone(),
            print: OnceLock::new(),
            uncached: self.uncached,
            // SUBTOTAL and AGGREGATE read hidden rows: computed again on first use.
            computed: OnceLock::new(),
            marks: self.marks.carried(|_| true),
            clock: self.clock,
            live: OnceLock::new(),
        };
        let changed: BTreeSet<u32> = hidden.iter().chain(shown).copied().collect();
        s.refit_rows(table, &changed);
        s
    }
}
