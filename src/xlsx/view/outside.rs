//! Conditional formats whose formulas use defined names or read other sheets (`=B2>Limit`,
//! `=COUNTIF(Lists!$A:$A,A2)`). The names are put in once per sheet, and the columns that are read of other
//! sheets are copied into it, so that it draws on its own. A rule that reads more than that, or a sheet that
//! is not there, stays one that is not decided.
//!
//! Spreadsheets write a rule that reads another sheet as an `x14` one, with its format in it.

use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, OnceLock};

use super::compute::AllTables;
use super::{find_entry, ViewSheet, ViewWorkbook};
use crate::verifier::xml::El;
use crate::xlsx::cond_format::{
    can_be_read, own_formats, CellLookup, CellRange, CfKind, ConditionalFormat, RuleCell,
    OWN_FORMATS,
};
use crate::xlsx::rule_cells::{sheets_read, MAX_CELLS};
use crate::xlsx::sheet_key;
use crate::xlsx::style_table::{DiffStyle, StyleTable};

/// The largest part of another sheet that is read for the rules when that sheet is not open.
const MAX_PART: u64 = 32 * 1024 * 1024;

#[derive(Debug)]
pub(super) struct Outside {
    /// All conditional formats of the sheet, with what the names stand for in place of them.
    pub formats: Vec<ConditionalFormat>,
    /// The key of the sheet's own name.
    own: String,
    /// By [`sheet_key`].
    sheets: HashMap<String, Columns>,
    /// The places of these sheets in the workbook.
    reads: BTreeSet<usize>,
    /// The formats that rules have themselves, from [`OWN_FORMATS`] on.
    own_formats: Vec<El>,
    read_formats: OnceLock<Vec<DiffStyle>>,
}

/// Columns of another sheet.
#[derive(Debug, Default)]
struct Columns {
    /// From 1.
    columns: BTreeSet<u32>,
    /// By row and column, from 1.
    cells: Vec<(u32, u32, RuleCell)>,
}

fn formulas(kind: &mut CfKind) -> &mut [String] {
    match kind {
        CfKind::CellIs { formulas, .. } => formulas,
        CfKind::Expression { formula } => std::slice::from_mut(formula),
        _ => &mut [],
    }
}

/// The columns of `r`, and those it comes to in the other cells of the format.
fn columns(r: &CellRange, format: &ConditionalFormat) -> std::ops::RangeInclusive<u32> {
    let anchor = format.anchor().1;
    let left = format.ranges.iter().map(|f| f.first_col).min();
    let right = format.ranges.iter().map(|f| f.last_col).max();
    let back = anchor.saturating_sub(left.unwrap_or(anchor));
    let on = right.unwrap_or(anchor).saturating_sub(anchor);
    r.first_col.saturating_sub(back).max(1)..=r.last_col.saturating_add(on).min(16_384)
}

impl ViewWorkbook {
    /// Gives `sheet`, at `index`, what its conditional formats need beside its own cells.
    pub(super) fn tell_outside(&self, index: usize, sheet: &ViewSheet) {
        if sheet.outside.get().is_none() {
            let _ = sheet
                .outside
                .set(self.outside_of(index, sheet).map(Arc::new));
        }
    }

    fn outside_of(&self, index: usize, sheet: &ViewSheet) -> Option<Outside> {
        let own = &self.sheets.get(index)?.name;
        let mut formats = sheet.conditional_formats().to_vec();
        let mut open = Vec::new();
        for (i, format) in formats.iter_mut().enumerate() {
            for (k, rule) in format.rules.iter_mut().enumerate() {
                let by_formula = matches!(rule.kind, CfKind::Text { .. })
                    || !formulas(&mut rule.kind).is_empty();
                if !rule.supported && by_formula {
                    open.push((i, k));
                }
            }
        }
        if open.is_empty() {
            return None;
        }
        let mut own_formats = own_formats(sheet.formats_xml());
        let mut of_rules = Vec::new();
        let tables = AllTables::of(self);
        let names = self.names(&tables);
        let mut needed: HashMap<String, BTreeSet<u32>> = HashMap::new();
        let mut decided = Vec::new();
        for (i, k) in open {
            let rule = &mut formats[i].rules[k];
            let mut kind = rule.kind.clone();
            let own_format = own_formats.get_mut(i).and_then(|f| f.get_mut(k)?.take());
            if let Some(formula) = own_format.as_ref().and_then(|f| f.formula.clone()) {
                kind = CfKind::Expression { formula };
            }
            for f in formulas(&mut kind) {
                *f = names.resolve(f, own).into_owned();
            }
            // A text rule without a formula of its own says nothing here.
            if matches!(kind, CfKind::Text { .. }) || !can_be_read(&kind, true) {
                continue;
            }
            let mut of_rule = Vec::new();
            for f in formulas(&mut kind) {
                for (name, r) in sheets_read(f) {
                    let key = sheet_key(&name);
                    let all = needed.entry(key.clone()).or_default();
                    all.extend(columns(&r, &formats[i]));
                    of_rule.push(key);
                }
            }
            formats[i].rules[k].kind = kind;
            if let Some(format) = own_format {
                formats[i].rules[k].dxf_id = Some(OWN_FORMATS + of_rules.len() as u32);
                of_rules.push(format.dxf);
            }
            decided.push((i, k, of_rule));
        }
        if decided.is_empty() {
            return None;
        }
        let own = sheet_key(own);
        let mut out = Outside {
            formats,
            sheets: HashMap::new(),
            reads: BTreeSet::new(),
            own,
            own_formats: of_rules,
            read_formats: OnceLock::new(),
        };
        let mut left = MAX_CELLS;
        for (key, columns) in needed {
            if key == out.own {
                continue;
            }
            let Some(at) = self.sheets.iter().position(|s| sheet_key(&s.name) == key) else {
                continue;
            };
            out.reads.insert(at);
            if let Some(read) = self.columns_of(at, columns, &mut left) {
                out.sheets.insert(key, read);
            }
        }
        for (i, k, sheets) in decided {
            let there = |key: &String| *key == out.own || out.sheets.contains_key(key);
            out.formats[i].rules[k].supported = sheets.iter().all(there);
        }
        Some(out)
    }

    /// `None` when they are too many cells (`left` are taken at most) or the sheet cannot be read.
    fn columns_of(
        &self,
        index: usize,
        columns: BTreeSet<u32>,
        left: &mut usize,
    ) -> Option<Columns> {
        let sheet = match self.loaded.peek(index) {
            Some(sheet) => sheet,
            None => {
                let mut archive = self.archive.clone();
                let at = find_entry(&archive, self.sheets[index].part.as_ref()?)?;
                if archive.by_index_raw(at).map_or(0, |part| part.size()) > MAX_PART {
                    return None;
                }
                self.values_sheet(index).ok()?
            }
        };
        let all = CellRange {
            first_row: 1,
            first_col: *columns.first()?,
            last_row: 1_048_576,
            last_col: *columns.last()?,
        };
        let mut cells = Vec::new();
        let mut more = false;
        sheet.for_each_cell(&all, &mut |row, col, cell| {
            if !columns.contains(&col) || more {
                return;
            }
            match left.checked_sub(1) {
                Some(l) => *left = l,
                None => more = true,
            }
            cells.push((row, col, cell));
        });
        (!more).then_some(Columns { columns, cells })
    }

    /// Lets every open sheet go whose rules read one of the sheets `edited`, or names that were others in
    /// `before`: it is read again on its next use.
    pub(super) fn forget_outside(&self, before: &ViewWorkbook, edited: &[usize]) {
        // A name for a part of a table may stand for other cells now.
        let fixed = |n: &super::DefinedName| !crate::xlsx::names::in_table(&n.value);
        let same =
            self.defined_names == before.defined_names && self.defined_names.iter().all(fixed);
        for index in 0..self.sheets.len() {
            let Some(mut slot) = self.loaded.slot(index) else {
                continue;
            };
            let Some(sheet) = slot.as_mut() else { continue };
            // Without what it reads, other names may make a rule one that is decided.
            let stays = match sheet.outside.get() {
                None => true,
                Some(None) => same || sheet.conditional_formats().is_empty(),
                Some(Some(o)) => same && !edited.iter().any(|i| o.reads.contains(i)),
            };
            if stays {
                continue;
            }
            match Arc::get_mut(sheet) {
                Some(own) => {
                    own.outside = Default::default();
                    own.forget_formats();
                }
                // The view before the edit still has it.
                None => *slot = None,
            }
        }
    }
}

impl Outside {
    /// The format `id` of a rule that has it itself. The theme is that of the workbook, which every table has.
    pub(super) fn format(&self, table: &StyleTable, id: u32) -> Option<&DiffStyle> {
        let at = id.checked_sub(OWN_FORMATS)? as usize;
        let all = || self.own_formats.iter().map(|f| table.own_diff(f)).collect();
        self.read_formats.get_or_init(all).get(at)
    }

    /// See [`CellLookup::for_each_outside`], for the sheet `of`, whose rules these are.
    pub(super) fn for_each(
        &self,
        of: &ViewSheet,
        sheet: &str,
        r: &CellRange,
        f: &mut dyn FnMut(u32, u32, RuleCell),
    ) -> bool {
        if sheet == self.own {
            of.for_each_cell(r, f);
            return true;
        }
        let Some(read) = self.sheets.get(sheet) else {
            return false;
        };
        if !(r.first_col..=r.last_col).all(|c| read.columns.contains(&c)) {
            return false;
        }
        let from = read.cells.partition_point(|(row, ..)| *row < r.first_row);
        for (row, col, cell) in &read.cells[from..] {
            if *row > r.last_row {
                break;
            }
            if (r.first_col..=r.last_col).contains(col) {
                f(*row, *col, cell.clone());
            }
        }
        true
    }
}

#[cfg(test)]
#[path = "tests_outside.rs"]
mod tests;
