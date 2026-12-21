//! The edited xlsx twin read once for the `.ods` save and its gate: the workbook part, the
//! style table and each worksheet parsed at most once, shared by [`super::save`] (which
//! reads the cells it writes) and [`super::verify_save`] (which compares every cell of the
//! sheets in scope).

use std::collections::BTreeSet;
use std::sync::OnceLock;

use crate::numfmt::Locale;
use crate::xlsx::read::{Formulas, Sheet, Workbook};
use crate::xlsx::style_table::StyleTable;

/// The parsed twin.
pub(crate) struct TwinView<'a> {
    /// The twin's package bytes.
    pub bytes: &'a [u8],
    /// The workbook (sheets parse on demand).
    pub wb: Workbook,
    /// The twin's style table (`en-US`).
    pub styles: StyleTable,
    sheets: Vec<OnceLock<Result<Sheet, String>>>,
    /// Sheets the twin is proven not to have changed against the original twin (same
    /// worksheet part, shared strings and formats); the `.ods` gate may prove them by bytes
    /// instead of reading them.
    pub unchanged: BTreeSet<String>,
}

impl<'a> TwinView<'a> {
    /// Reads the workbook part and styles of `bytes`.
    pub fn open(bytes: &'a [u8]) -> Result<Self, String> {
        let wb = Workbook::from_bytes(bytes.to_vec())?;
        let styles = StyleTable::from_xlsx(bytes, Locale::EnUs)?;
        let sheets = (0..wb.sheets().len()).map(|_| OnceLock::new()).collect();
        Ok(Self {
            bytes,
            wb,
            styles,
            sheets,
            unchanged: BTreeSet::new(),
        })
    }

    /// The cells of sheet `name` with cached formula results, parsed on first use.
    pub fn sheet(&self, name: &str) -> Result<&Sheet, String> {
        let i = self
            .wb
            .sheet_index(name)
            .ok_or_else(|| format!("no sheet named '{name}'"))?;
        self.sheets[i]
            .get_or_init(|| self.wb.sheet_at(i, Formulas::Cached))
            .as_ref()
            .map_err(Clone::clone)
    }
}
