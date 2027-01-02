//! The cells a defined name stands for.

use super::compute::AllTables;
use super::range::CellRange;
use super::{DefinedName, ViewWorkbook};
use crate::a1::split_sheet_prefix;
use crate::xlsx::names::in_table;
use crate::xlsx::sheet_key;
use crate::xlsx::structured_eval::resolve_absolute;

impl ViewWorkbook {
    /// The sheet and the cells `name` stands for, when that is one area with a fixed place: cells, whole
    /// columns or rows, or a part of a table. `None` for a value, a formula and cells of another file.
    pub fn named_cells(&self, name: &DefinedName) -> Option<(String, CellRange)> {
        let text = name.value.trim().trim_start_matches('=').trim();
        let of_table = in_table(text).then(|| {
            let tables = AllTables::of(self);
            resolve_absolute(text, "", 0, 0, tables.get())
        });
        let (sheet, area) = split_sheet_prefix(of_table.as_deref().unwrap_or(text));
        let key = sheet_key(&sheet?);
        let sheet = self
            .sheet_names()
            .into_iter()
            .find(|s| sheet_key(s) == key)?;
        Some((sheet, fixed(area.trim())?))
    }
}

/// `$A$1:$C$3`, `$B$2`, `$A:$C` or `$1:$3`.
fn fixed(area: &str) -> Option<CellRange> {
    let (a, z) = area.split_once(':').unwrap_or((area, area));
    let corner = |c: &str| {
        let c = c.strip_prefix('$')?;
        let whole =
            c.bytes().all(|b| b.is_ascii_digit()) || c.bytes().all(|b| b.is_ascii_alphabetic());
        (whole || c.contains('$')).then(|| c.replace('$', ""))
    };
    let (a, z) = (corner(a)?, corner(z)?);
    let whole = |t: &str, of: fn(&u8) -> bool| t.bytes().all(|b| of(&b));
    if whole(&a, u8::is_ascii_digit) && whole(&z, u8::is_ascii_digit) {
        return CellRange::parse(&format!("A{a}:XFD{z}"));
    }
    if whole(&a, u8::is_ascii_alphabetic) && whole(&z, u8::is_ascii_alphabetic) {
        return CellRange::parse(&format!("{a}1:{z}1048576"));
    }
    CellRange::parse(&format!("{a}:{z}"))
}
