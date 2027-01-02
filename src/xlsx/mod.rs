//! xlsx part-level patch engine (engine A). [`Workbook`] owns the package and a cache of the
//! XML parts that operations have parsed; [`Workbook::save`] re-serialises only the parts
//! marked dirty and copies everything else raw.
//!
//! Operation groups live in submodules: `cells` (values, formulas, styles), `structure`
//! (insert/delete rows and columns with reference shifting), `shared` (shared-formula
//! groups), `sheets` (add/rename/delete/copy), `objects` (conditional formats, validation,
//! merges, names, tables, pivot sources, charts), `ops` (the JSON op batch of
//! `spreadsheet_edit`), `inspect` and `recalc` (cached values via the ADR-054 evaluator).
//!
//! Units: the Rust API addresses cells with 0-based `(row, col)` pairs and worksheets by
//! their package part name (`xl/worksheets/sheet1.xml`); the JSON op layer ([`ops`]) uses
//! A1 strings, 1-based row numbers and sheet names. Errors are plain `String`s ([`EResult`]).

pub mod append;
pub mod apply;
pub mod auto_filter;
pub mod autofit;
pub mod axis_format;
pub mod cell_diff;
pub mod cell_patch;
pub mod cells;
// Byte-level sheet reading and formula dependencies of the cell-edit fast path.
pub(crate) mod cell_scan;
pub mod cf_edit;
pub mod cf_graphics;
mod chart_cache;
pub mod chart_edit;
#[cfg(test)]
mod chart_edit_tests;
#[cfg(test)]
mod chart_summary_tests;
mod chart_xml;
pub mod clear_sheet;
pub mod cond_format;
pub(crate) mod deps;
pub mod drawing_edit;
pub mod drawing_link_edit;
#[cfg(test)]
mod drawing_link_edit_tests;
pub mod dv_edit;
pub mod fill;
pub mod fill_series;
pub mod filter_criteria;
pub mod filter_patch;
pub mod format;
pub mod freeze;
pub mod future_fns;
pub mod hide_lines;
pub mod ignored_errors;
pub mod inspect;
pub mod kept_runs;
#[cfg(feature = "legacy")]
mod legacy_pivots;
#[cfg(not(feature = "legacy"))]
mod legacy_pivots_off;
mod linked;
pub(crate) mod manual;
mod move_objects;
pub mod move_refs;
pub mod names;
pub mod notes;
#[cfg(feature = "legacy")]
mod notes_fill;
pub mod number_check;
pub mod objects;
pub mod op_shapes;
pub mod op_table;
#[cfg(any(test, feature = "test-support"))]
#[doc(hidden)]
pub mod op_table_legacy;
pub mod op_table_v2;
pub mod ops;
mod page_setup;
pub mod paint;
pub mod pivot;
pub mod print;
pub mod read;
pub mod recalc;
mod related;
mod rename_name;
pub mod replace;
mod row_height;
pub(crate) mod rule_cells;
pub mod scope;
pub mod shared;
pub mod sheet_tabs;
pub mod sheets;
pub mod shift_cells;
pub mod size_patch;
pub mod sort;
pub mod sort_apply;
mod sort_objects;
mod spill;
pub mod structure;
mod structured;
mod structured_eval;
mod structured_text;
pub mod style_patch;
pub mod style_table;
pub mod styles;
mod table_band;
mod table_calc;
mod table_cols;
mod table_convert;
mod table_create;
mod table_header;
mod table_options;
mod table_resize;
mod table_rows;
mod table_sort;
pub mod table_style;
pub mod tables;
pub(crate) mod thin;
pub mod threads;
pub mod tidy;
pub mod tile_codec;
pub mod tile_extras;
pub mod tile_text;
pub mod view;

use std::collections::{BTreeSet, HashMap};
use std::ops::{Deref, DerefMut};

use crate::clock::{may_be_asked, may_call, LocalTime};
use crate::verifier::refs;
use crate::verifier::xml::El;
use crate::zip_limits::Limits;

pub use super::opc::{
    el_index, insert_ordered, rid_attr, EResult, Parts, Rel, CONTENT_TYPES, NS_PKG_REL, NS_REL,
    RT_PREFIX, XML_DECL,
};

/// XML namespace of SpreadsheetML worksheet and workbook parts.
pub const NS_MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
/// Part name of the workbook part.
pub const WORKBOOK: &str = "xl/workbook.xml";

/// One `<sheet>` entry of the workbook, in workbook order.
#[derive(Clone, Debug)]
pub struct SheetInfo {
    /// Sheet name exactly as stored.
    pub name: String,
    /// Part name of its worksheet (`xl/worksheets/sheet1.xml`); empty when the
    /// relationship is missing.
    pub part: String,
    /// Relationship id (`rId3`) from `workbook.xml` to the sheet part.
    pub rid: String,
    /// `true` for `hidden` and `veryHidden` sheets.
    pub hidden: bool,
}

/// An open xlsx package being edited in memory; see the module docs. Build it with
/// [`Workbook::open`], apply edits, then [`Workbook::save`]. Derefs to [`Parts`] for
/// part-level access.
pub struct Workbook {
    parts: Parts,
    sst_index: Option<HashMap<String, usize>>,
    /// A formula was written, removed or moved: calcChain.xml is dropped on save.
    pub(crate) formulas_changed: bool,
    /// Cells written by operations: (sheet part, row, col), for cached-value recalculation.
    pub(crate) written: BTreeSet<(String, u32, u32)>,
    /// The sheet parts a formula was written into as a new one: see [`Workbook::take_typed`].
    typed: BTreeSet<String>,
    /// Spilled cells emptied because their dynamic-array anchor was rewritten: (sheet part,
    /// row, col). The edit's scope declares them (F-spill).
    pub(crate) spill_cleared: BTreeSet<(String, u32, u32)>,
    /// Defined names that got another text or are gone ([`names::name_key`]): what reads them is
    /// calculated again.
    pub(crate) names_changed: BTreeSet<String>,
    /// Every formula is to be calculated: [`ops::Op::Calculate`].
    pub(crate) calculate: bool,
    /// What column edits through Excel tables changed, for the edit's scope.
    pub(crate) table_effects: table_cols::TableEffects,
    /// See [`Workbook::set_clock`].
    pub(crate) clock: Option<LocalTime>,
}

/// A number as written in XML: whole numbers below 1e15 without a decimal point (`12`),
/// others with Rust's shortest round-trip form (`12.5`).
pub fn fmt_num(n: f64) -> String {
    if n.fract() == 0.0 && n.abs() < 1e15 {
        format!("{}", n as i64)
    } else {
        format!("{n}")
    }
}

/// Key for loose sheet-name matching: NFC, trimmed, lower case.
pub fn sheet_key(name: &str) -> String {
    use unicode_normalization::UnicodeNormalization;
    if name.is_ascii() {
        return name.trim().to_ascii_lowercase();
    }
    name.nfc().collect::<String>().trim().to_lowercase()
}

/// See [`Workbook::sheet`].
pub fn resolve_sheet<'a>(sheets: &'a [SheetInfo], name: &str) -> EResult<&'a SheetInfo> {
    let name = &*crate::xml_chars::clean(name);
    if let Some(s) = sheets.iter().find(|s| s.name == name) {
        return Ok(s);
    }
    let low = name.to_lowercase();
    if let Some(s) = sheets.iter().find(|s| s.name.to_lowercase() == low) {
        return Ok(s);
    }
    let key = sheet_key(name);
    let hits: Vec<&SheetInfo> = sheets
        .iter()
        .filter(|s| sheet_key(&s.name) == key)
        .collect();
    let list = || {
        sheets
            .iter()
            .map(|s| format!("'{}'", s.name))
            .collect::<Vec<_>>()
            .join(", ")
    };
    match hits.as_slice() {
        [one] => Ok(one),
        [] => Err(format!("no sheet named '{name}' (sheets: {})", list())),
        many => Err(format!(
            "sheet name '{name}' is ambiguous: it matches {} (sheets: {}); use the exact name",
            many.iter()
                .map(|s| format!("'{}'", s.name))
                .collect::<Vec<_>>()
                .join(" and "),
            list()
        )),
    }
}

/// A1 name of a 0-based `(row, col)` cell: `cell_name(0, 1)` is `B1`.
pub fn cell_name(row: u32, col: u32) -> String {
    refs::fmt_cell(&refs::CellRef {
        row,
        col,
        abs_col: false,
        abs_row: false,
    })
}

/// `A1` or `A1:C9` → (top-left, bottom-right), normalised.
pub fn parse_range(a: &str) -> EResult<(refs::CellRef, refs::CellRef)> {
    let a = a.replace('$', "");
    let (x, y) = a.split_once(':').unwrap_or((&a, &a));
    let p = refs::parse_cell(x).ok_or_else(|| format!("bad cell reference '{x}'"))?;
    let q = refs::parse_cell(y).ok_or_else(|| format!("bad cell reference '{y}'"))?;
    Ok((
        refs::CellRef {
            row: p.row.min(q.row),
            col: p.col.min(q.col),
            abs_col: false,
            abs_row: false,
        },
        refs::CellRef {
            row: p.row.max(q.row),
            col: p.col.max(q.col),
            abs_col: false,
            abs_row: false,
        },
    ))
}

impl Workbook {
    /// Opens an xlsx package from its bytes. Errors when the zip cannot be read or it has
    /// no `xl/workbook.xml`, or when the package is over the default [`Limits`].
    pub fn open(bytes: Vec<u8>) -> EResult<Self> {
        Self::open_with_limits(bytes, &Limits::default())
    }

    /// [`Workbook::open`] with caller-chosen package size limits.
    pub fn open_with_limits(bytes: Vec<u8>, limits: &Limits) -> EResult<Self> {
        let parts = Parts::open_with_limits(bytes, limits)?;
        if !parts.has_part(WORKBOOK) {
            return Err("not an xlsx workbook (xl/workbook.xml missing)".into());
        }
        Ok(Self {
            parts,
            sst_index: None,
            formulas_changed: false,
            written: BTreeSet::new(),
            typed: BTreeSet::new(),
            spill_cleared: BTreeSet::new(),
            names_changed: BTreeSet::new(),
            calculate: false,
            table_effects: Default::default(),
            clock: None,
        })
    }

    /// Says what time it is. The next [`recalc`](recalc::recalc) then calculates every formula that
    /// calls `TODAY` or `NOW`, on whichever sheet, with all that depends on it. Without a clock (the
    /// default) these formulas keep the values the file has.
    pub fn set_clock(&mut self, clock: Option<LocalTime>) {
        self.clock = clock;
    }

    /// Whether a formula or a defined name may call `TODAY` or `NOW`: read from the text of the
    /// parts, without parsing a sheet. A sheet over the cap of a part, which is not calculated
    /// either, does not count.
    pub fn may_ask_for_time(&mut self) -> EResult<bool> {
        self.may_call(may_be_asked)
    }

    /// Whether a formula or a defined name may leave hidden rows out (`SUBTOTAL`, `AGGREGATE`), so that
    /// its value changes when rows are hidden or shown. Read in the same way.
    pub fn may_read_hidden_rows(&mut self) -> EResult<bool> {
        self.may_call(|text| may_call(text, &["SUBTOTAL", "AGGREGATE"]))
    }

    fn may_call(&mut self, asks: impl Fn(&[u8]) -> bool) -> EResult<bool> {
        let names = self.doc(WORKBOOK)?.root.child("definedNames");
        let named = |e: &El| asks(e.text().as_bytes());
        if names.is_some_and(|names| names.els().any(named)) {
            return Ok(true);
        }
        for s in self.sheets()? {
            if s.part.is_empty() || !self.has_part(&s.part) || self.over_part_cap(&s.part) {
                continue;
            }
            if asks(&self.read_raw(&s.part)?) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Sheets in workbook order.
    pub fn sheets(&mut self) -> EResult<Vec<SheetInfo>> {
        let rels = self.rels_of(WORKBOOK)?;
        let wb = self.doc(WORKBOOK)?;
        let mut out = vec![];
        for s in wb
            .root
            .child("sheets")
            .ok_or("workbook has no <sheets>")?
            .els()
        {
            let rid = rid_attr(s).unwrap_or_default();
            let part = rels
                .iter()
                .find(|r| r.id == rid)
                .map(|r| r.target.clone())
                .unwrap_or_default();
            out.push(SheetInfo {
                name: s.get("name").unwrap_or("").to_string(),
                part,
                rid,
                hidden: matches!(s.get("state"), Some("hidden") | Some("veryHidden")),
            });
        }
        Ok(out)
    }

    /// Sheet by name: exact, then case-insensitive like Excel, then — only when exactly one
    /// sheet matches — ignoring surrounding whitespace and Unicode composition (NFC), since
    /// real workbooks carry names such as `'NL ĂN '` that a model types without the space.
    /// The error lists every sheet name quoted, so trailing spaces stay visible.
    pub fn sheet(&mut self, name: &str) -> EResult<SheetInfo> {
        let sheets = self.sheets()?;
        resolve_sheet(&sheets, name).cloned()
    }

    /// The formula `given` in an operation as it is stored: `,` between its arguments, and the sheets by
    /// their exact names. An error says why it cannot be.
    pub(crate) fn formula_to_store(&mut self, given: &str) -> EResult<String> {
        self.canonical_sheet_refs(&crate::numfmt::operation_formula(given)?)
    }

    /// `formula` with every sheet reference that names an existing sheet only loosely
    /// (case, surrounding spaces, composition) rewritten to the sheet's exact name.
    /// References to unknown sheets are left for the verification gate to report.
    pub(crate) fn canonical_sheet_refs(&mut self, formula: &str) -> EResult<String> {
        let sheets = self.sheets()?;
        let mut f = formula.to_string();
        for sn in refs::referenced_sheets(formula) {
            if sheets.iter().any(|s| s.name == sn) {
                continue;
            }
            if let Ok(s) = resolve_sheet(&sheets, &sn) {
                f = refs::edit_formula(
                    &f,
                    &refs::RefEdit::Rename {
                        from: sn.clone(),
                        to: s.name.clone(),
                    },
                    None,
                );
            }
        }
        Ok(f)
    }

    /// Worksheet part name of sheet `name` (resolved like [`Workbook::sheet`]). Errors for
    /// an unknown sheet or a chart sheet, which has no worksheet part.
    pub fn sheet_part(&mut self, name: &str) -> EResult<String> {
        let s = self.sheet(name)?;
        if s.part.is_empty() || !self.has_part(&s.part) {
            return Err(format!(
                "sheet '{name}' has no worksheet part (chart sheets cannot be edited)"
            ));
        }
        Ok(s.part)
    }

    /// Serialise dirty parts and build the package. Worksheet edits set `fullCalcOnLoad`
    /// (the engine's own recalculation covers what the evaluator supports, see
    /// `recalc`); calcChain.xml is dropped when formulas moved (Excel rebuilds it).
    pub fn save(mut self) -> EResult<Vec<u8>> {
        self.take_typed()?;
        let dirty_sheets: Vec<String> = self
            .dirty
            .iter()
            .filter(|p| p.starts_with("xl/worksheets/") && p.ends_with(".xml"))
            .cloned()
            .collect();
        for part in &dirty_sheets {
            cells::update_dimension(self.doc(part)?);
        }
        if !dirty_sheets.is_empty() {
            self.set_full_calc_on_load()?;
        }
        if self.formulas_changed {
            self.drop_calc_chain()?;
        }
        self.parts.finish()
    }

    /// Sets `calcPr fullCalcOnLoad` in the workbook part (as every worksheet edit does).
    fn set_full_calc_on_load(&mut self) -> EResult<()> {
        let d = self.doc(WORKBOOK)?;
        if d.root.child("calcPr").is_none() {
            insert_ordered(
                &mut d.root,
                El::new("calcPr"),
                &[
                    "oleSize",
                    "customWorkbookViews",
                    "pivotCaches",
                    "smartTagPr",
                    "smartTagTypes",
                    "webPublishing",
                    "fileRecoveryPr",
                    "webPublishObjects",
                    "extLst",
                ],
            );
        }
        let c = d.root.child_mut("calcPr").expect("calcPr");
        if c.get("fullCalcOnLoad") != Some("1") {
            c.set("fullCalcOnLoad", "1");
            self.touch(WORKBOOK);
        }
        Ok(())
    }

    /// [`Workbook::save`] with worksheet `part` replaced by `xml` (a cell splice, see
    /// [`cell_patch`]): the parsed stand-in of the part is dropped, the workbook recalculates
    /// on load, and the sheet entry is deflated at level 1.
    pub(crate) fn save_spliced(mut self, part: &str, xml: Vec<u8>) -> EResult<Vec<u8>> {
        self.put_raw_fast(part, xml);
        self.set_full_calc_on_load()?;
        let others: Vec<String> = self
            .dirty
            .iter()
            .filter(|p| p.starts_with("xl/worksheets/") && p.ends_with(".xml"))
            .cloned()
            .collect();
        if !others.is_empty() {
            return Err(format!("save_spliced: other sheets changed: {others:?}"));
        }
        if self.formulas_changed {
            self.drop_calc_chain()?;
        }
        self.parts.finish()
    }

    /// [`Workbook::save`] with worksheet `part` replaced by `pieces`, a raw deflate stream
    /// (joined in order) of `size` bytes with CRC-32 `crc` (a sheet spliced as a stream, see [`filter_patch`]):
    /// the part is never read or parsed, and the workbook recalculates on load.
    pub(crate) fn save_deflated(
        mut self,
        part: &str,
        pieces: Vec<Vec<u8>>,
        crc: u32,
        size: u64,
    ) -> EResult<Vec<u8>> {
        self.put_deflated(part, pieces, crc, size)?;
        self.set_full_calc_on_load()?;
        let others: Vec<String> = self
            .dirty
            .iter()
            .filter(|p| p.starts_with("xl/worksheets/") && p.ends_with(".xml"))
            .cloned()
            .collect();
        if !others.is_empty() {
            return Err(format!("save_deflated: other sheets changed: {others:?}"));
        }
        if self.formulas_changed {
            self.drop_calc_chain()?;
        }
        self.parts.finish()
    }

    fn drop_calc_chain(&mut self) -> EResult<()> {
        let rels = self.rels_of(WORKBOOK)?;
        for r in rels.iter().filter(|r| r.kind == "calcChain") {
            self.remove_rel(WORKBOOK, &r.id)?;
            self.remove_part(&r.target.clone())?;
        }
        Ok(())
    }
}

impl Deref for Workbook {
    type Target = Parts;
    fn deref(&self) -> &Parts {
        &self.parts
    }
}

impl DerefMut for Workbook {
    fn deref_mut(&mut self) -> &mut Parts {
        &mut self.parts
    }
}

#[cfg(any(test, feature = "test-support"))]
#[doc(hidden)]
pub mod test_support;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_append;
#[cfg(test)]
mod tests_chart_caches;
#[cfg(test)]
mod tests_op_formulas;
#[cfg(test)]
mod tests_ops_json;
#[cfg(test)]
mod tests_set_range;
#[cfg(test)]
mod tests_shared_unicode;
#[cfg(test)]
mod tests_sheet_tabs;
#[cfg(test)]
mod tests_structure;
#[cfg(test)]
mod tests_structure_cfdv;
#[cfg(test)]
mod tests_structured_recalc;
#[cfg(test)]
mod tests_subtotal_filter;
