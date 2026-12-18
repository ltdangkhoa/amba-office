//! List data validation of a worksheet: `<dataValidation type="list">` rules read
//! from the sheet XML, and the allowed values of the rule that covers one cell. The source is
//! an inline list (`"A,B,C"`), a range on this or another sheet, or a defined name that points
//! at a range; anything else (a function such as OFFSET) offers no list. The dropdown's values
//! are capped at [`MAX_LIST_ITEMS`]; [`ViewWorkbook::validation_list_contains`] checks a typed
//! value against the whole source.

use std::collections::HashSet;
use std::sync::Arc;

use quick_xml::events::Event;

use super::sheet::CellRange;
use super::xml::{attr, bool_attr, xml_reader};
use super::{CellValue, ViewWorkbook};
use crate::numfmt::{self, builtin_code, FormatOptions, Locale, Value};
use crate::xlsx::{fmt_num, EResult};

/// Most values one dropdown offers.
pub const MAX_LIST_ITEMS: usize = 1000;

/// What happens when a typed value is not in the list (`errorStyle`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ErrorStyle {
    /// The value is refused (Excel's default).
    #[default]
    Stop,
    /// The value is allowed after a warning.
    Warning,
    /// The value is allowed after a note.
    Information,
}

/// One list rule of a sheet, as written.
#[derive(Clone, Debug, PartialEq)]
pub struct ListRule {
    /// The cells the rule covers (`sqref`).
    pub ranges: Vec<CellRange>,
    /// `formula1`: `"A,B,C"` (quotes included), a range or a name.
    pub source: String,
    /// `allowBlank`.
    pub allow_blank: bool,
    /// `showErrorMessage`: a refused value is explained.
    pub show_error: bool,
    /// `errorStyle`.
    pub style: ErrorStyle,
    /// `errorTitle`.
    pub error_title: Option<String>,
    /// `error`: the rule's own message.
    pub error: Option<String>,
    /// The in-cell arrow is shown (`showDropDown` is the inverse in the file).
    pub dropdown: bool,
}

/// The rule that covers one cell, with its values resolved.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ValidationList {
    /// The allowed values as the source cells show them (a date as `05/01/2026`, a price as
    /// `1,200 đ`), at most [`MAX_LIST_ITEMS`].
    pub items: Vec<String>,
    /// What picking an item writes, parallel to `items`: the cell's value (`46027`), which
    /// takes the target cell's own format. The same as `items` for texts.
    pub values: Vec<String>,
    /// The source held more values than `items`.
    pub truncated: bool,
    /// An empty cell is allowed.
    pub allow_blank: bool,
    /// A value outside the list is checked (`showErrorMessage`).
    pub show_error_message: bool,
    /// What a value outside the list does.
    pub error_style: ErrorStyle,
    /// The rule's error title.
    pub error_title: Option<String>,
    /// The rule's error text.
    pub error: Option<String>,
    /// The rule hides the in-cell arrow (`showDropDown="1"`): Excel still checks typed values
    /// against the list but offers no dropdown, so the host shows neither arrow nor list.
    pub arrow_hidden: bool,
}

/// The list rules of a worksheet part, in file order.
pub fn parse_list_rules(xml: &[u8]) -> Vec<ListRule> {
    let mut reader = xml_reader(xml);
    let mut buf = Vec::new();
    let mut out = Vec::new();
    let mut cur: Option<ListRule> = None;
    let mut in_f1 = false;
    let mut in_sq = false;
    let mut sq_text = String::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) if e.local_name().as_ref().as_bytes() == b"dataValidation" => {
                cur = (attr(&e, b"type").as_deref() == Some("list")).then(|| ListRule {
                    ranges: attr(&e, b"sqref")
                        .unwrap_or_default()
                        .split_whitespace()
                        .filter_map(CellRange::parse)
                        .collect(),
                    source: String::new(),
                    allow_blank: bool_attr(&e, b"allowBlank"),
                    show_error: bool_attr(&e, b"showErrorMessage"),
                    style: match attr(&e, b"errorStyle").as_deref() {
                        Some("warning") => ErrorStyle::Warning,
                        Some("information") => ErrorStyle::Information,
                        _ => ErrorStyle::Stop,
                    },
                    error_title: attr(&e, b"errorTitle").filter(|s| !s.is_empty()),
                    error: attr(&e, b"error").filter(|s| !s.is_empty()),
                    dropdown: !bool_attr(&e, b"showDropDown"),
                });
            }
            Ok(Event::Start(e))
                if cur.is_some() && e.local_name().as_ref().as_bytes() == b"formula1" =>
            {
                in_f1 = true;
            }
            // `x14` rules (extLst, a list on another sheet) carry the range as `<xm:sqref>`.
            Ok(Event::Start(e))
                if cur.is_some() && e.local_name().as_ref().as_bytes() == b"sqref" =>
            {
                in_sq = true;
                sq_text.clear();
            }
            Ok(Event::Text(t)) if in_sq => sq_text.push_str(&t),
            Ok(Event::GeneralRef(r)) if in_sq => {
                if let Ok(v) = crate::xml_ref::ref_text(&r) {
                    sq_text.push_str(&v);
                }
            }
            Ok(Event::End(e)) if e.local_name().as_ref().as_bytes() == b"sqref" => {
                in_sq = false;
                if let Some(r) = cur.as_mut().filter(|r| r.ranges.is_empty()) {
                    r.ranges = sq_text
                        .split_whitespace()
                        .filter_map(CellRange::parse)
                        .collect();
                }
            }
            Ok(Event::Text(t)) if in_f1 => {
                if let Some(r) = cur.as_mut() {
                    r.source.push_str(&t);
                }
            }
            Ok(Event::GeneralRef(g)) if in_f1 => {
                if let (Some(r), Ok(v)) = (cur.as_mut(), crate::xml_ref::ref_text(&g)) {
                    r.source.push_str(&v);
                }
            }
            Ok(Event::End(e)) if e.local_name().as_ref().as_bytes() == b"formula1" => in_f1 = false,
            Ok(Event::End(e)) if e.local_name().as_ref().as_bytes() == b"dataValidation" => {
                if let Some(r) = cur.take() {
                    if !r.ranges.is_empty() && !r.source.trim().is_empty() {
                        out.push(r);
                    }
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
        buf.clear();
    }
    out
}

/// The values of an inline list `"a,b,""c"""` (the quotes are part of `source`).
fn inline_items(source: &str) -> Option<Vec<String>> {
    let s = source.trim();
    let inner = s.strip_prefix('"')?.strip_suffix('"')?;
    Some(
        inner
            .replace("\"\"", "\"")
            .split(',')
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
            .collect(),
    )
}

/// `'My sheet'!$A$1:$A$9` → (`My sheet`, range); `$A$1:$A$9` has no sheet. A whole-column
/// reference (`$A:$A`) reads as the column's full height.
fn parse_ref(text: &str) -> Option<(Option<String>, CellRange)> {
    let t = text.trim().trim_start_matches('=');
    let (sheet, area) = match t.rfind('!') {
        Some(i) => {
            let name = &t[..i];
            let name = match name.strip_prefix('\'').and_then(|n| n.strip_suffix('\'')) {
                Some(q) => q.replace("''", "'"),
                None => name.to_string(),
            };
            (Some(name), &t[i + 1..])
        }
        None => (None, t),
    };
    if let Some(r) = CellRange::parse(area) {
        return Some((sheet, r));
    }
    let (a, b) = area.split_once(':')?;
    let col = |s: &str| {
        let s = s.trim_start_matches('$');
        if s.is_empty() || !s.bytes().all(|c| c.is_ascii_alphabetic()) {
            return None;
        }
        CellRange::parse(&format!("{s}1")).map(|r| r.first_col)
    };
    let (c0, c1) = (col(a)?, col(b)?);
    Some((
        sheet,
        CellRange {
            first_row: 0,
            first_col: c0.min(c1),
            last_row: 1_048_575,
            last_col: c0.max(c1),
        },
    ))
}

/// The values of a list source: as shown, and as written when picked.
#[derive(Default)]
struct Items {
    shown: Vec<String>,
    values: Vec<String>,
}

impl ViewWorkbook {
    /// The list rules of sheet `index`, parsed once per workbook.
    fn list_rules(&self, index: usize) -> EResult<Arc<Vec<ListRule>>> {
        let mut cache = self.validations.lock().unwrap_or_else(|p| p.into_inner());
        if let Some((_, r)) = cache.iter().find(|(i, _)| *i == index) {
            return Ok(r.clone());
        }
        let entry = self
            .sheets
            .get(index)
            .ok_or_else(|| format!("no sheet at index {index}"))?;
        let rules = match &entry.part {
            Some(part) => {
                let mut archive = self.archive.clone();
                match super::read_part(&mut archive, part)? {
                    // Most sheets have no rules: skip the parse.
                    Some(xml) if xml.windows(14).any(|w| w == b"dataValidation") => {
                        parse_list_rules(&xml)
                    }
                    _ => Vec::new(),
                }
            }
            None => Vec::new(),
        };
        let rules = Arc::new(rules);
        cache.push((index, rules.clone()));
        Ok(rules)
    }

    /// The list validation on cell (`row`, `col`) of `sheet` with its values, or `None` when
    /// the cell has no list rule or the source cannot be turned into values. A rule that hides
    /// the in-cell arrow is reported too, marked [`ValidationList::arrow_hidden`]: its typed
    /// values are still checked.
    pub fn validation_list(
        &self,
        sheet: &str,
        row: u32,
        col: u32,
    ) -> EResult<Option<ValidationList>> {
        self.validation_list_in(sheet, row, col, Locale::default())
    }

    /// [`Self::validation_list`] with the numbers and dates of the source cells shown in
    /// `locale`.
    pub fn validation_list_in(
        &self,
        sheet: &str,
        row: u32,
        col: u32,
        locale: Locale,
    ) -> EResult<Option<ValidationList>> {
        let index = self
            .sheet_index(sheet)
            .ok_or_else(|| format!("no sheet named '{sheet}'"))?;
        let rules = self.list_rules(index)?;
        let Some(rule) = rules
            .iter()
            .find(|r| r.ranges.iter().any(|g| g.contains(row, col)))
        else {
            return Ok(None);
        };
        let Some((items, truncated)) = self.list_items(index, &rule.source, 0, locale)? else {
            return Ok(None);
        };
        if truncated {
            // The owner types into this cell next: read the whole source now, so the check of
            // a typed value (`validation_list_contains_in`) is a lookup.
            self.list_set(index, &rule.source, locale)?;
        }
        Ok(Some(ValidationList {
            items: items.shown,
            values: items.values,
            truncated,
            allow_blank: rule.allow_blank,
            show_error_message: rule.show_error,
            error_style: rule.style,
            error_title: rule.error_title.clone(),
            error: rule.error.clone(),
            arrow_hidden: !rule.dropdown,
        }))
    }

    /// The values of a list source written on sheet `index`, at most [`MAX_LIST_ITEMS`].
    fn list_items(
        &self,
        index: usize,
        source: &str,
        depth: u8,
        locale: Locale,
    ) -> EResult<Option<(Items, bool)>> {
        let mut items = Items::default();
        let mut truncated = false;
        let found = self.each_source_value(index, source, depth, locale, |shown, value| {
            if items.shown.len() >= MAX_LIST_ITEMS {
                truncated = true;
                return false;
            }
            items.shown.push(shown);
            items.values.push(value);
            true
        })?;
        Ok(found.then_some((items, truncated)))
    }

    /// Calls `f` with every value of a list source written on sheet `index` (shown, written)
    /// until it answers false; false when the source is not a list, a range or a name of one.
    fn each_source_value(
        &self,
        index: usize,
        source: &str,
        depth: u8,
        locale: Locale,
        mut f: impl FnMut(String, String) -> bool,
    ) -> EResult<bool> {
        if let Some(items) = inline_items(source) {
            for v in items {
                if !f(v.clone(), v) {
                    break;
                }
            }
            return Ok(true);
        }
        let text = source.trim().trim_start_matches('=').trim();
        if let Some((sheet, range)) = parse_ref(text) {
            let at = match sheet {
                Some(name) => match self.sheet_index(&name) {
                    Some(i) => i,
                    None => return Ok(false),
                },
                None => index,
            };
            self.range_values(at, range, locale, f)?;
            return Ok(true);
        }
        // A defined name (local to the sheet first), looked through once or twice.
        if depth < 2 {
            let low = text.to_lowercase();
            let hit = |local: bool| {
                self.defined_names.iter().find(|n| {
                    n.name.to_lowercase() == low
                        && if local {
                            n.local_sheet == Some(index)
                        } else {
                            n.local_sheet.is_none()
                        }
                })
            };
            if let Some(n) = hit(true).or_else(|| hit(false)) {
                let value = n.value.clone();
                return self.each_source_value(index, &value, depth + 1, locale, f);
            }
        }
        Ok(false)
    }

    /// Calls `f` with the shown and written values of the cells of `range` on sheet `at`,
    /// row-major, empties skipped, until it answers false.
    fn range_values(
        &self,
        at: usize,
        range: CellRange,
        locale: Locale,
        mut f: impl FnMut(String, String) -> bool,
    ) -> EResult<()> {
        let sheet = self.sheet_at(at)?;
        let format = FormatOptions {
            date1904: self.date1904,
            locale,
        };
        for c in sheet.cells_in(
            range.first_row..range.last_row.saturating_add(1),
            range.first_col..range.last_col.saturating_add(1),
        ) {
            let (shown, value) = match c.value {
                CellValue::Text(t) => (t.to_string(), t.to_string()),
                CellValue::Number(n) => {
                    let (id, code) = self.style_num_fmt(c.style);
                    let code = code
                        .map(str::to_string)
                        .or_else(|| builtin_code(id, locale).map(str::to_string))
                        .unwrap_or_else(|| "General".into());
                    let text = numfmt::format(Value::Number(n), &code, &format).text;
                    (text, fmt_num(n))
                }
                CellValue::Bool(b) => {
                    let t = (if b { "TRUE" } else { "FALSE" }).to_string();
                    (t.clone(), t)
                }
                CellValue::Empty | CellValue::Error(_) => continue,
            };
            if shown.is_empty() {
                continue;
            }
            if !f(shown, value) {
                break;
            }
        }
        Ok(())
    }

    /// Whether `value`, typed into cell (`row`, `col`) of `sheet`, is one of the values of the
    /// list rule that covers the cell, checked against the **whole** source (the dropdown of
    /// [`Self::validation_list`] stops at [`MAX_LIST_ITEMS`]); `None` when the cell has no list
    /// rule or its source is not a list.
    ///
    /// The match is Excel's: the value is trimmed, a source cell's shown text matches whatever
    /// the case (`xanh` is in `Đỏ,Xanh`), and its written value matches as it is (a date typed
    /// as its serial `46027`, a price as `1200`). An empty value or a formula is not in any
    /// list; whether it is allowed (`allowBlank`, formulas) is the caller's rule, as are
    /// `showErrorMessage` and the error style.
    ///
    /// The values of each source are read once per workbook (that is, per file version) into a
    /// set, so a check over a long source costs one lookup after the first.
    pub fn validation_list_contains(
        &self,
        sheet: &str,
        row: u32,
        col: u32,
        value: &str,
    ) -> EResult<Option<bool>> {
        self.validation_list_contains_in(sheet, row, col, value, Locale::default())
    }

    /// [`Self::validation_list_contains`] with the source's numbers and dates shown in
    /// `locale` (the locale of [`Self::validation_list_in`]).
    pub fn validation_list_contains_in(
        &self,
        sheet: &str,
        row: u32,
        col: u32,
        value: &str,
        locale: Locale,
    ) -> EResult<Option<bool>> {
        let index = self
            .sheet_index(sheet)
            .ok_or_else(|| format!("no sheet named '{sheet}'"))?;
        let rules = self.list_rules(index)?;
        let Some(rule) = rules
            .iter()
            .find(|r| r.ranges.iter().any(|g| g.contains(row, col)))
        else {
            return Ok(None);
        };
        let Some(set) = self.list_set(index, &rule.source, locale)? else {
            return Ok(None);
        };
        Ok(Some(set.contains(value)))
    }

    /// The value set of a list source written on sheet `index`, read once per workbook.
    fn list_set(
        &self,
        index: usize,
        source: &str,
        locale: Locale,
    ) -> EResult<Option<Arc<ListSet>>> {
        {
            let cache = self.list_sets.lock().unwrap_or_else(|p| p.into_inner());
            if let Some((_, set)) = cache
                .iter()
                .find(|(k, _)| k.0 == index && k.1 == source && k.2 == locale)
            {
                return Ok(set.clone());
            }
        }
        let mut set = ListSet::default();
        let found = self.each_source_value(index, source, 0, locale, |shown, value| {
            set.insert(&shown, value);
            true
        })?;
        let set = found.then(|| Arc::new(set));
        let mut cache = self.list_sets.lock().unwrap_or_else(|p| p.into_inner());
        if !cache
            .iter()
            .any(|(k, _)| k.0 == index && k.1 == source && k.2 == locale)
        {
            cache.push(((index, source.to_string(), locale), set.clone()));
        }
        Ok(set)
    }
}

/// The values of one list source for membership checks: the shown texts folded to lower case,
/// and the written values as they are.
#[derive(Debug, Default)]
pub(super) struct ListSet {
    shown: HashSet<String>,
    values: HashSet<String>,
}

impl ListSet {
    fn insert(&mut self, shown: &str, value: String) {
        // A text's written value is its shown text, which the folded set already matches.
        if value != shown {
            self.values.insert(value);
        }
        self.shown.insert(shown.to_lowercase());
    }

    /// Whether `value` (trimmed) is a shown text, whatever its case, or a written value.
    fn contains(&self, value: &str) -> bool {
        let text = value.trim();
        if text.is_empty() {
            return false;
        }
        self.values.contains(text) || self.shown.contains(&text.to_lowercase())
    }
}

/// The cache key of a [`ListSet`]: the sheet the rule is written on, its source, the locale.
pub(super) type ListSetKey = (usize, String, Locale);

#[cfg(test)]
#[path = "tests_validation.rs"]
mod tests;
#[cfg(test)]
#[path = "tests_validation_contains.rs"]
mod tests_contains;
#[cfg(test)]
#[path = "tests_validation_fmt.rs"]
mod tests_fmt;
#[cfg(test)]
#[path = "tests_validation_x14.rs"]
mod tests_x14;
