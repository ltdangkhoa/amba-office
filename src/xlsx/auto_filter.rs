//! A worksheet's AutoFilter (stage B): `<autoFilter ref>` with value
//! filters per column (`<filterColumn colId><filters blank><filter val/>…`), written so Excel
//! opens the file filtered the same way. Rows a filter leaves out carry `hidden="1"`, as
//! Excel writes them.
//!
//! Value filters, custom filters, top 10 and dynamic filters are evaluated
//! ([`super::filter_criteria`]). A column with another kind of criterion is
//! read as [`FilterColumn::other`], kept in the file as it is, and passes every
//! row when hidden rows are worked out again.
//!
//! A sheet with a filter has the hidden sheet-local name `_xlnm._FilterDatabase` over the
//! filter range, as Excel writes it; it goes with the filter.

use crate::verifier::xml::{El, Node};
use serde::{Deserialize, Serialize};

use super::filter_criteria::{
    criterion_el, read_criterion, ColorFilter, CustomFilters, DateGroup, DynamicFilter, IconFilter,
    Top10, NO_COLOR,
};
use super::objects::AFTER_CF;
use super::sort::Rect;
use super::{el_index, insert_ordered, EResult, Workbook};

/// Children of a worksheet that come after `autoFilter` (schema order).
pub(crate) const AFTER_FILTER: &[&str] = &[
    "sortState",
    "dataConsolidate",
    "customSheetViews",
    "mergeCells",
    "phoneticPr",
    "conditionalFormatting",
];

/// The criteria of one column of the filter.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FilterColumn {
    /// The column, 0-based on the sheet (the file stores it as an offset in the range).
    pub col: u32,
    /// The shown values a row may have (as the cell displays them); compared ignoring case.
    pub values: Vec<String>,
    /// Empty cells pass (`(Trống)`).
    pub blank: bool,
    /// The dates that pass beside the values: whole years, months, days.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dates: Vec<DateGroup>,
    /// The colour of the fill or text (`<colorFilter>`), instead of the value list.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<ColorFilter>,
    /// The icon of a conditional format (`<iconFilter>`), instead of the value list.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<IconFilter>,
    /// A criterion that is not evaluated (an icon no cell shows, a colour the file does not say): kept, passes all.
    #[serde(default)]
    pub other: bool,
    /// One or two comparisons (`<customFilters>`), instead of the value list.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom: Option<CustomFilters>,
    /// Top/bottom N or percent (`<top10>`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub top10: Option<Top10>,
    /// A date bucket or the column average (`<dynamicFilter>`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dynamic: Option<DynamicFilter>,
}

impl FilterColumn {
    /// Whether the column is a value list (not a colour, icon, custom, top 10 or dynamic criterion).
    pub fn is_value_list(&self) -> bool {
        !self.other
            && self.color.is_none()
            && self.icon.is_none()
            && self.custom.is_none()
            && self.top10.is_none()
            && self.dynamic.is_none()
    }

    /// Whether a cell showing `text` passes this column's value list. Its `dates` are asked by a number
    /// ([`DateGroup::holds`]).
    pub fn passes(&self, text: &str) -> bool {
        if self.other {
            return true;
        }
        let t = text.trim();
        if t.is_empty() {
            return self.blank;
        }
        let low = t.to_lowercase();
        self.values.iter().any(|v| v.trim().to_lowercase() == low)
    }
}

/// A sheet's AutoFilter: its range (header row first) and its filtered columns.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutoFilter {
    /// The range, header row first.
    pub range: Rect,
    /// The filtered columns, by column.
    pub columns: Vec<FilterColumn>,
}

impl AutoFilter {
    /// The filter of column `col`, if it has one.
    pub fn column(&self, col: u32) -> Option<&FilterColumn> {
        self.columns.iter().find(|c| c.col == col)
    }
}

/// The `<filterColumn>` of a column.
fn column_el(range: &Rect, c: &FilterColumn) -> El {
    let col = El::new("filterColumn").with_attr("colId", &(c.col - range.first_col).to_string());
    if let Some(e) = criterion_el(c) {
        return col.with_child(e);
    }
    let mut filters = El::new("filters");
    if c.blank {
        filters.set("blank", "1");
    }
    for v in &c.values {
        filters
            .children
            .push(Node::El(El::new("filter").with_attr("val", v)));
    }
    for d in &c.dates {
        filters.children.push(Node::El(d.el()));
    }
    col.with_child(filters)
}

/// The column of a `<filterColumn>` of a filter over `range`.
fn column_of(fc: &El, range: &Rect) -> Option<FilterColumn> {
    let id = fc.get("colId")?.parse::<u32>().ok()?;
    let mut c = FilterColumn {
        col: range.first_col + id,
        ..Default::default()
    };
    let kids: Vec<&El> = fc.els().collect();
    match kids.as_slice() {
        [f] if f.local() == "filters" => {
            c.blank = matches!(f.get("blank"), Some("1") | Some("true"));
            // Dates of another calendar.
            c.other = !matches!(f.get("calendarType"), None | Some("none" | "gregorian"));
            for e in f.els() {
                match (e.local(), e.get("val"), DateGroup::read(e)) {
                    ("filter", Some(v), _) => c.values.push(v.to_string()),
                    ("dateGroupItem", _, Some(d)) => c.dates.push(d),
                    _ => c.other = true,
                }
            }
        }
        [e] => {
            if !read_criterion(e, &mut c) {
                c.other = true;
            }
        }
        _ => c.other = true,
    }
    Some(c)
}

/// The filter of an `<autoFilter>` element.
pub fn filter_of(af: &El) -> Option<AutoFilter> {
    let range = Rect::parse(af.get("ref")?)?;
    let columns = af
        .els()
        .filter(|e| e.local() == "filterColumn")
        .filter_map(|fc| column_of(fc, &range))
        .collect();
    Some(AutoFilter { range, columns })
}

/// The filter of a worksheet root, read from its DOM.
pub fn read_auto_filter(root: &El) -> Option<AutoFilter> {
    filter_of(root.child("autoFilter")?)
}

/// The summary line of a filter op on sheet `name` (`range` `None`: the filter removed).
pub(crate) fn filter_summary(name: &str, range: Option<&str>, hide: usize, show: usize) -> String {
    match range {
        Some(a) => format!("{name}: filter on {a}, {hide} row(s) hidden, {show} shown"),
        None => format!("{name}: filter removed, {show} row(s) shown"),
    }
}

/// The hidden sheet-local name Excel keeps over a sheet's filter range.
pub const FILTER_DATABASE: &str = "_xlnm._FilterDatabase";

/// Children of a table that come after its `autoFilter` (schema order).
const TABLE_AFTER_FILTER: &[&str] = &["sortState", "tableColumns", "tableStyleInfo", "extLst"];

/// Writes the `<autoFilter>` child of `root` (a worksheet or a table) over `range`: the value
/// filters of `set` replace those columns' criteria, the columns in `clear` lose theirs, and
/// other columns keep what they have. `before` lists the children it must precede.
pub(crate) fn write_filter(
    root: &mut El,
    range: Rect,
    set: &[FilterColumn],
    clear: &[u32],
    before: &[&str],
) {
    if root.child("autoFilter").is_none() {
        insert_ordered(root, El::new("autoFilter"), before);
    }
    let af = root.child_mut("autoFilter").expect("autoFilter");
    let old = af.get("ref").and_then(Rect::parse);
    af.set("ref", &range.to_a1());
    let col_of =
        |e: &El| -> Option<u32> { Some(old?.first_col + e.get("colId")?.parse::<u32>().ok()?) };
    let mut kept: Vec<(u32, El)> = vec![];
    let mut rest: Vec<Node> = vec![];
    for n in std::mem::take(&mut af.children) {
        match n {
            Node::El(e) if e.local() == "filterColumn" => {
                if let Some(col) = col_of(&e) {
                    if (range.first_col..=range.last_col).contains(&col)
                        && !clear.contains(&col)
                        && !set.iter().any(|c| c.col == col)
                    {
                        let mut e = e;
                        e.set("colId", &(col - range.first_col).to_string());
                        kept.push((col, e));
                    }
                }
            }
            other => rest.push(other),
        }
    }
    kept.extend(set.iter().map(|c| (c.col, column_el(&range, c))));
    kept.sort_by_key(|(c, _)| *c);
    af.children = kept
        .into_iter()
        .map(|(_, e)| Node::El(e))
        .chain(rest)
        .collect();
}

impl Workbook {
    /// `set` with each colour criterion naming a differential format of the file, added when none has
    /// its colour yet.
    fn with_color_formats(&mut self, set: &[FilterColumn]) -> EResult<Vec<FilterColumn>> {
        let mut set = set.to_vec();
        for k in set.iter_mut().filter_map(|c| c.color.as_mut()) {
            if k.dxf.is_none() {
                let color = k
                    .color
                    .as_deref()
                    .ok_or("a colour criterion has no colour")?;
                let color = (color != NO_COLOR).then_some(color);
                k.dxf = Some(self.filter_dxf(k.cell, color)?);
            }
        }
        Ok(set)
    }

    /// Writes (`Some`) or removes (`None`) the hidden name [`FILTER_DATABASE`] of `sheet`.
    pub fn set_filter_database(&mut self, sheet: &str, range: Option<Rect>) -> EResult<()> {
        let local = self
            .sheets()?
            .iter()
            .position(|x| x.name == sheet)
            .ok_or_else(|| format!("no sheet named '{sheet}'"))?
            .to_string();
        let is_ours = |e: &El| {
            e.get("name")
                .is_some_and(|n| n.eq_ignore_ascii_case(FILTER_DATABASE))
                && e.get("localSheetId") == Some(local.as_str())
        };
        match range {
            Some(r) => {
                let text = super::page_setup::area_formula(sheet, &r.to_a1())?;
                self.set_defined_name(FILTER_DATABASE, &text, Some(sheet))?;
                let d = self.doc(super::WORKBOOK)?;
                if let Some(e) = d
                    .root
                    .child_mut("definedNames")
                    .and_then(|dn| dn.els_mut().find(|e| is_ours(e)))
                {
                    e.set("hidden", "1");
                }
                Ok(())
            }
            None => {
                let d = self.doc(super::WORKBOOK)?;
                let has = d
                    .root
                    .child("definedNames")
                    .is_some_and(|dn| dn.els().any(is_ours));
                if has {
                    self.delete_defined_name(FILTER_DATABASE, Some(sheet))?;
                }
                Ok(())
            }
        }
    }

    /// Refuses a sheet filter over `range` on worksheet `part` whose `set` columns fall
    /// outside it, or that overlaps an Excel table (which has its own filter). Reads only
    /// the sheet's relationships and table parts, never the sheet.
    pub(crate) fn check_sheet_filter(
        &mut self,
        part: &str,
        range: Rect,
        set: &[FilterColumn],
    ) -> EResult<()> {
        for c in set {
            if !(range.first_col..=range.last_col).contains(&c.col) {
                return Err(format!("the filtered column is outside {}", range.to_a1()));
            }
        }
        for rel in self
            .rels_of(part)?
            .into_iter()
            .filter(|x| x.kind == "table")
        {
            let t = self.doc(&rel.target)?.root.get("ref").and_then(Rect::parse);
            if t.is_some_and(|t| t.intersects(&range)) {
                return Err(format!(
                    "filter refused [table]: {} overlaps an Excel table, which has its own filter",
                    range.to_a1()
                ));
            }
        }
        Ok(())
    }

    /// Writes the filter of worksheet `part`: `None` removes it; otherwise the range is set,
    /// the value filters of `set` replace those columns' criteria, the columns in `clear` lose
    /// theirs, and other columns keep what they have.
    pub fn set_auto_filter(
        &mut self,
        part: &str,
        range: Option<Rect>,
        set: &[FilterColumn],
        clear: &[u32],
    ) -> EResult<()> {
        let d = self.doc(part)?;
        let Some(range) = range else {
            d.root
                .children
                .retain(|n| !matches!(n, Node::El(e) if e.local() == "autoFilter"));
            self.touch(part);
            return Ok(());
        };
        self.check_sheet_filter(part, range, set)?;
        let set = &self.with_color_formats(set)?;
        let d = self.doc(part)?;
        let mut before = AFTER_FILTER.to_vec();
        before.extend_from_slice(AFTER_CF);
        write_filter(&mut d.root, range, set, clear, &before);
        self.touch(part);
        Ok(())
    }

    /// The table part and filter range (header and data rows, no totals) of table `name`
    /// on worksheet `part`.
    fn table_filter_target(&mut self, part: &str, name: &str) -> EResult<(String, Rect)> {
        for rel in self
            .rels_of(part)?
            .into_iter()
            .filter(|r| r.kind == "table")
        {
            let d = self.doc(&rel.target)?;
            let named = ["displayName", "name"]
                .iter()
                .any(|k| d.root.get(k).is_some_and(|n| n.eq_ignore_ascii_case(name)));
            if !named {
                continue;
            }
            if d.root.get("headerRowCount") == Some("0") {
                return Err(format!(
                    "filter refused [noheader]: table '{name}' has no header row"
                ));
            }
            let mut r = d
                .root
                .get("ref")
                .and_then(Rect::parse)
                .ok_or_else(|| format!("table '{name}' has no range"))?;
            let totals: u32 = d
                .root
                .get("totalsRowCount")
                .and_then(|v| v.parse().ok())
                .unwrap_or(0);
            r.last_row = r.last_row.saturating_sub(totals).max(r.first_row);
            return Ok((rel.target, r));
        }
        Err(format!("no table named '{name}' on this sheet"))
    }

    /// Writes the filter of Excel table `name` on worksheet `part` (its own `<autoFilter>`,
    /// always over the table's header and data rows): `on` false removes it (Excel's "Filter
    /// Button" off); otherwise as [`Self::set_auto_filter`]. Returns the filter range.
    pub fn set_table_filter(
        &mut self,
        part: &str,
        name: &str,
        on: bool,
        set: &[FilterColumn],
        clear: &[u32],
    ) -> EResult<Rect> {
        let (tpart, range) = self.table_filter_target(part, name)?;
        for c in set {
            if !(range.first_col..=range.last_col).contains(&c.col) {
                return Err(format!("the filtered column is outside {}", range.to_a1()));
            }
        }
        let set = &self.with_color_formats(set)?;
        let d = self.doc(&tpart)?;
        if on {
            write_filter(&mut d.root, range, set, clear, TABLE_AFTER_FILTER);
        } else {
            d.root
                .children
                .retain(|n| !matches!(n, Node::El(e) if e.local() == "autoFilter"));
        }
        self.touch(&tpart);
        Ok(range)
    }

    /// Sets (`hidden`) or clears the `hidden` flag of 0-based `rows` on worksheet `part`,
    /// leaving heights alone; a row left with nothing but its number is dropped.
    pub fn set_rows_hidden(&mut self, part: &str, rows: &[u32], hidden: bool) -> EResult<()> {
        if rows.is_empty() {
            return Ok(());
        }
        let d = self.doc(part)?;
        let sd = d
            .root
            .child_mut("sheetData")
            .ok_or("worksheet has no sheetData")?;
        let mut want: Vec<u32> = rows.to_vec();
        want.sort_unstable();
        want.dedup();
        let num = |e: &El| {
            e.get("r")
                .and_then(|v| v.parse::<u32>().ok())
                .map(|n| n.saturating_sub(1))
        };
        if hidden {
            // Create the missing rows in one pass, in order.
            let have: std::collections::HashSet<u32> = sd.els().filter_map(num).collect();
            let missing: Vec<u32> = want.iter().copied().filter(|r| !have.contains(r)).collect();
            for r in missing {
                let pos = sd.els().position(|e| num(e).is_some_and(|n| n > r));
                let at = pos
                    .and_then(|p| el_index(sd, p))
                    .unwrap_or(sd.children.len());
                sd.children.insert(
                    at,
                    Node::El(El::new("row").with_attr("r", &(r + 1).to_string())),
                );
            }
        }
        let set: std::collections::HashSet<u32> = want.into_iter().collect();
        for row in sd.els_mut() {
            if num(row).is_some_and(|n| set.contains(&n)) {
                if hidden {
                    row.set("hidden", "1");
                } else {
                    row.remove("hidden");
                }
            }
        }
        if !hidden {
            sd.children.retain(|n| match n {
                Node::El(row) => {
                    !(row.els().next().is_none()
                        && row.attrs.iter().all(|(k, _)| k == "r" || k == "spans"))
                }
                _ => true,
            });
        }
        self.touch(part);
        Ok(())
    }
}

#[cfg(test)]
#[path = "auto_filter_tests.rs"]
mod tests;
