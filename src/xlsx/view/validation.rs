//! List data validation of a worksheet: `<dataValidation type="list">` rules read
//! from the sheet XML, and the allowed values of the rule that covers one cell. The source is
//! an inline list (`"A,B,C"`), a range on this or another sheet, a defined name that points
//! at a range, or a formula that finds one ([`super::list_source`]); anything else offers no list. The dropdown's values
//! are capped at [`MAX_LIST_ITEMS`]; [`ViewWorkbook::validation_list_contains`] checks a typed
//! value against the whole source.

use std::collections::HashSet;
use std::sync::Arc;

use quick_xml::events::Event;

use super::print_setup::DefinedName;
use super::sheet::CellRange;
use super::xml::{attr, bool_attr, xml_reader};
use super::{compute::AllTables, CellValue, ViewSheet, ViewWorkbook};
use crate::clock::LocalTime;
use crate::evaluator::decimal::same_number;
use crate::evaluator::Val;
use crate::numfmt::{
    self, builtin_code, typed_number, FormatOptions, InputClass, Locale, NumFormat, Value,
};
use crate::xlsx::cond_format::{CellLookup, CfOperator, RuleCell};
use crate::xlsx::dv_edit::{DataKind, DataRule};
use crate::xlsx::rule_cells::{eval, is_read};
use crate::xlsx::{fmt_num, sheet_key, EResult};

/// Most values one dropdown offers.
pub const MAX_LIST_ITEMS: usize = 10_000;

/// What happens when a typed value is not in the list (`errorStyle`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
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
#[non_exhaustive]
pub struct ValidationList {
    /// The allowed values as the source cells show them (a date as `05/01/2026`, a price as
    /// `1,200 đ`), at most [`MAX_LIST_ITEMS`].
    pub items: Vec<String>,
    /// What picking an item types, parallel to `items`: the cell's value (`46027`), which
    /// takes the target cell's own format; in vi-VN `12.3450` for 12.345, as an editor shows it.
    /// The same as `items` for texts.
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

/// A rule of data validation and the cells it covers.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct SheetRule {
    /// The cells (`sqref`).
    pub ranges: Vec<CellRange>,
    /// The rule.
    pub rule: DataRule,
}

impl SheetRule {
    fn covers(&self, row: u32, col: u32) -> bool {
        self.ranges.iter().any(|g| g.contains(row, col))
    }

    /// The cells in A1 form, separated by spaces.
    pub fn sqref(&self) -> String {
        let all: Vec<_> = self.ranges.iter().map(CellRange::to_a1).collect();
        all.join(" ")
    }
}

/// The list rules of a worksheet part, in file order.
pub fn parse_list_rules(xml: &[u8]) -> Vec<ListRule> {
    let some = |t: String| Some(t).filter(|t| !t.is_empty());
    parse_data_rules(xml)
        .into_iter()
        .filter(|r| r.rule.kind == DataKind::List && !r.rule.formula1.trim().is_empty())
        .map(|SheetRule { ranges, rule: r }| ListRule {
            ranges,
            source: r.formula1,
            allow_blank: r.allow_blank,
            show_error: r.show_error,
            style: r.error_style,
            error_title: some(r.error_title),
            error: some(r.error),
            dropdown: r.dropdown,
        })
        .collect()
}

fn rule_of(e: &quick_xml::events::BytesStart<'_>) -> Option<SheetRule> {
    let text = |k: &[u8]| attr(e, k).unwrap_or_default();
    Some(SheetRule {
        ranges: areas_of(&text(b"sqref")),
        rule: DataRule {
            kind: attr(e, b"type").map_or(Some(DataKind::Any), |t| DataKind::parse(&t))?,
            operator: attr(e, b"operator")
                .and_then(|o| CfOperator::parse(&o))
                .unwrap_or(CfOperator::Between),
            formula1: String::new(),
            formula2: String::new(),
            allow_blank: bool_attr(e, b"allowBlank"),
            dropdown: !bool_attr(e, b"showDropDown"),
            show_input: bool_attr(e, b"showInputMessage"),
            prompt_title: text(b"promptTitle"),
            prompt: text(b"prompt"),
            show_error: bool_attr(e, b"showErrorMessage"),
            error_style: match attr(e, b"errorStyle").as_deref() {
                Some("warning") => ErrorStyle::Warning,
                Some("information") => ErrorStyle::Information,
                _ => ErrorStyle::Stop,
            },
            error_title: text(b"errorTitle"),
            error: text(b"error"),
        },
    })
}

fn areas_of(text: &str) -> Vec<CellRange> {
    (text.split_whitespace())
        .filter_map(CellRange::parse)
        .collect()
}

/// The rules of data validation of a worksheet part, in file order, those of its extensions too.
pub fn parse_data_rules(xml: &[u8]) -> Vec<SheetRule> {
    #[derive(Clone, Copy, PartialEq)]
    enum In {
        Nothing,
        First,
        Second,
        // `x14` rules carry the range as `<xm:sqref>`.
        Range,
    }
    let inside = |name: &str| match name {
        "formula1" => Some(In::First),
        "formula2" => Some(In::Second),
        "sqref" => Some(In::Range),
        _ => None,
    };
    let mut reader = xml_reader(xml);
    let mut buf = Vec::new();
    let mut out = Vec::new();
    let mut cur: Option<SheetRule> = None;
    let (mut at, mut range) = (In::Nothing, String::new());
    loop {
        let mut text = None;
        match reader.read_event_into(&mut buf) {
            Ok(Event::Empty(e)) if e.local_name().as_ref() == "dataValidation" => {
                out.extend(rule_of(&e).filter(|r| !r.ranges.is_empty()));
            }
            Ok(Event::Start(e)) if e.local_name().as_ref() == "dataValidation" => {
                cur = rule_of(&e);
                range.clear();
            }
            Ok(Event::Start(e)) if cur.is_some() => {
                at = inside(e.local_name().as_ref()).unwrap_or(at);
            }
            Ok(Event::Text(t)) if at != In::Nothing => text = Some(t.to_string()),
            Ok(Event::GeneralRef(r)) if at != In::Nothing => {
                text = crate::xml_ref::ref_text(&r).ok().map(|t| t.to_string());
            }
            Ok(Event::End(e)) if e.local_name().as_ref() == "dataValidation" => {
                if let Some(mut r) = cur.take() {
                    if r.ranges.is_empty() {
                        r.ranges = areas_of(&range);
                    }
                    if !r.ranges.is_empty() {
                        out.push(r);
                    }
                }
            }
            Ok(Event::End(e)) if inside(e.local_name().as_ref()).is_some() => at = In::Nothing,
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
        if let (Some(t), Some(r)) = (text, cur.as_mut()) {
            match at {
                In::First => r.rule.formula1.push_str(&t),
                In::Second => r.rule.formula2.push_str(&t),
                _ => range.push_str(&t),
            }
        }
        buf.clear();
    }
    out
}

/// The values of an inline list `"a,b,""c"""` (the quotes are part of `source`).
pub(super) fn inline_items(source: &str) -> Option<Vec<String>> {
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
pub(super) fn parse_ref(text: &str) -> Option<(Option<String>, CellRange)> {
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

/// What the defined name `text` stands for, one of sheet `index` first.
pub(super) fn find_name<'a>(names: &'a [DefinedName], index: usize, text: &str) -> Option<&'a str> {
    let low = text.to_lowercase();
    let hit = |of: Option<usize>| {
        let mut all = names.iter().filter(|n| n.local_sheet == of);
        all.find(|n| n.name.to_lowercase() == low)
    };
    hit(Some(index))
        .or_else(|| hit(None))
        .map(|n| n.value.as_str())
}

/// The list rule that covers a cell.
fn list_rule(rules: &[SheetRule], row: u32, col: u32) -> Option<&SheetRule> {
    let list = |r: &&SheetRule| r.rule.kind == DataKind::List && !r.rule.formula1.trim().is_empty();
    let mut all = rules.iter().filter(list).filter(|r| r.covers(row, col));
    all.next()
}

/// A sheet in which one cell may have the value that is typed into it, and the sheets beside it.
pub(super) struct Typed<'a> {
    pub workbook: &'a ViewWorkbook,
    /// The place of the sheet in the workbook.
    pub index: usize,
    pub sheet: &'a ViewSheet,
    /// The cell, its row and column from 1, and the value.
    pub typed: Option<((u32, u32), Val)>,
}

impl CellLookup for Typed<'_> {
    fn value(&self, row: u32, col: u32) -> Val {
        match &self.typed {
            Some((at, value)) if *at == (row, col) => value.clone(),
            _ => self.sheet.value(row, col),
        }
    }

    fn date1904(&self) -> bool {
        self.sheet.date1904()
    }

    fn clock(&self) -> Option<LocalTime> {
        self.sheet.clock()
    }

    fn for_each_cell(
        &self,
        r: &crate::xlsx::cond_format::CellRange,
        f: &mut dyn FnMut(u32, u32, RuleCell),
    ) {
        let Some((at, value)) = &self.typed else {
            return self.sheet.for_each_cell(r, f);
        };
        self.sheet.for_each_cell(r, &mut |row, col, cell| {
            if (row, col) != *at {
                f(row, col, cell);
            }
        });
        if r.contains(at.0, at.1) {
            if let Some(cell) = RuleCell::of(value.clone()) {
                f(at.0, at.1, cell);
            }
        }
    }

    fn for_each_outside(
        &self,
        sheet: &str,
        r: &crate::xlsx::cond_format::CellRange,
        f: &mut dyn FnMut(u32, u32, RuleCell),
    ) -> bool {
        let sheets = self.workbook.sheets.iter();
        let Some(index) = sheets.clone().position(|s| sheet_key(&s.name) == sheet) else {
            return false;
        };
        if index == self.index {
            self.for_each_cell(r, f);
            return true;
        }
        let Ok(other) = self.workbook.sheet_at(index) else {
            return false;
        };
        other.for_each_cell(r, f);
        true
    }
}

impl ViewWorkbook {
    /// The rule of data validation that covers cell (`row`, `col`) of `sheet`, both from 0, with all the
    /// cells it covers.
    pub fn data_rule(&self, sheet: &str, row: u32, col: u32) -> EResult<Option<SheetRule>> {
        let index = self
            .sheet_index(sheet)
            .ok_or_else(|| format!("no sheet named '{sheet}'"))?;
        let rules = self.data_rules(index)?;
        Ok(rules.iter().find(|r| r.covers(row, col)).cloned())
    }

    /// Whether the rule on cell (`row`, `col`) of `sheet` allows `typed`, read by the signs of `locale`. `None`
    /// when there is no rule, or when it cannot be told: a formula is typed, or the rule asks for what
    /// is not calculated here. Lists are checked as in [`Self::validation_list_contains_in`].
    pub fn data_rule_allows(
        &self,
        sheet: &str,
        row: u32,
        col: u32,
        typed: &str,
        locale: Locale,
    ) -> EResult<Option<bool>> {
        let text = typed.trim();
        let Some(SheetRule { ranges, rule }) = self.data_rule(sheet, row, col)? else {
            return Ok(None);
        };
        if text.starts_with('=') || rule.kind == DataKind::Any {
            return Ok(None);
        }
        if text.is_empty() {
            return Ok(Some(rule.allow_blank));
        }
        if rule.kind == DataKind::List {
            return self.validation_list_contains_in(sheet, row, col, typed, locale);
        }
        let index = self.sheet_index(sheet).unwrap_or_default();
        if self.is_text_cell(index, row, col)? && rule.kind != DataKind::TextLength {
            return Ok(None);
        }
        let opts = FormatOptions {
            date1904: self.date1904,
            locale,
        };
        let number = typed_number(text, &opts);
        let value = match number {
            Some(n) => Val::Num(n),
            None if text.eq_ignore_ascii_case("true") => Val::Bool(true),
            None if text.eq_ignore_ascii_case("false") => Val::Bool(false),
            None => Val::Text(typed.to_string()),
        };
        let view = self.sheet_at(index)?;
        let cells = Typed {
            workbook: self,
            index,
            sheet: &view,
            typed: Some(((row + 1, col + 1), value)),
        };
        let anchor = (ranges[0].first_row + 1, ranges[0].first_col + 1);
        let tables = AllTables::of(self);
        let names = self.names(&tables);
        let value_of = |f: &str| {
            let f = names.resolve(f, sheet);
            let read = is_read(&f, true);
            read.then(|| eval(&f, anchor, row + 1, col + 1, &cells))
                .flatten()
        };
        if rule.kind == DataKind::Custom {
            return Ok(match value_of(&rule.formula1) {
                Some(Val::Bool(b)) => Some(b),
                Some(Val::Num(n)) => Some(n != 0.0),
                _ => None,
            });
        }
        let measured = match rule.kind {
            DataKind::TextLength => {
                let shown = number.map_or_else(|| typed.to_string(), fmt_num);
                Some(shown.encode_utf16().count() as f64)
            }
            DataKind::Whole => number.filter(|n| n.fract() == 0.0),
            _ => number,
        };
        let Some(n) = measured else {
            return Ok(Some(false));
        };
        let two = matches!(rule.operator, CfOperator::Between | CfOperator::NotBetween);
        let mut bounds = [f64::NAN; 2];
        for (b, f) in bounds.iter_mut().zip([&rule.formula1, &rule.formula2]) {
            match value_of(f) {
                Some(Val::Num(n)) => *b = n,
                // Excel allows anything while the cell that holds a bound is empty.
                Some(Val::Empty) if rule.allow_blank => return Ok(Some(true)),
                Some(Val::Empty) => *b = 0.0,
                _ => return Ok(None),
            }
            if !two {
                break;
            }
        }
        let [a, b] = bounds;
        let equal = same_number(n, a);
        Ok(match rule.operator {
            CfOperator::LessThan => Some(n < a && !equal),
            CfOperator::LessThanOrEqual => Some(n < a || equal),
            CfOperator::Equal => Some(equal),
            CfOperator::NotEqual => Some(!equal),
            CfOperator::GreaterThanOrEqual => Some(n > a || equal),
            CfOperator::GreaterThan => Some(n > a && !equal),
            CfOperator::Between | CfOperator::NotBetween => {
                let inside = (n > a || equal) && (n < b || same_number(n, b));
                Some(inside == (rule.operator == CfOperator::Between))
            }
            _ => None,
        })
    }

    /// The rules of sheet `index`, parsed once per workbook.
    fn data_rules(&self, index: usize) -> EResult<Arc<Vec<SheetRule>>> {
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
                        parse_data_rules(&xml)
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
        let rules = self.data_rules(index)?;
        let Some(SheetRule { ranges, rule }) = list_rule(&rules, row, col) else {
            return Ok(None);
        };
        let anchor = (ranges[0].first_row, ranges[0].first_col);
        let source = self.source_for(index, &rule.formula1, anchor, (row, col))?;
        let as_text = self.is_text_cell(index, row, col)?;
        let Some((items, truncated)) = self.list_items(index, &source, 0, locale, as_text)? else {
            return Ok(None);
        };
        if truncated {
            // The owner types into this cell next: read the whole source now, so the check of
            // a typed value (`validation_list_contains_in`) is a lookup.
            self.list_set(index, &source, locale)?;
        }
        let some = |t: &str| Some(t.to_string()).filter(|t| !t.is_empty());
        Ok(Some(ValidationList {
            items: items.shown,
            values: items.values,
            truncated,
            allow_blank: rule.allow_blank,
            show_error_message: rule.show_error,
            error_style: rule.error_style,
            error_title: some(&rule.error_title),
            error: some(&rule.error),
            arrow_hidden: !rule.dropdown,
        }))
    }

    /// Whether what is typed into the cell stays text (format `@`).
    fn is_text_cell(&self, index: usize, row: u32, col: u32) -> EResult<bool> {
        let sheet = self.sheet_at(index)?;
        let Some(c) = sheet.cell(row, col) else {
            return Ok(false);
        };
        let (id, code) = self.style_num_fmt(c.style);
        Ok(id == 49 || code.is_some_and(|c| NumFormat::parse(c).input_class() == InputClass::Text))
    }

    /// The values of a list source written on sheet `index`, at most [`MAX_LIST_ITEMS`]. For a
    /// text cell (`as_text`) a number is written with its plain digits.
    fn list_items(
        &self,
        index: usize,
        source: &str,
        depth: u8,
        locale: Locale,
        as_text: bool,
    ) -> EResult<Option<(Items, bool)>> {
        let mut items = Items::default();
        let mut truncated = false;
        let found =
            self.each_source_value(index, source, depth, locale, |shown, value, number| {
                if items.shown.len() >= MAX_LIST_ITEMS {
                    truncated = true;
                    return false;
                }
                // An item of the rule itself is text, shown as it is written.
                let own = |n: &f64| shown != value || locale.numbers().plain(*n) == value;
                let digits = number.filter(|n| as_text && own(n)).map(fmt_num);
                items.shown.push(shown);
                items.values.push(digits.unwrap_or(value));
                true
            })?;
        Ok(found.then_some((items, truncated)))
    }

    /// Calls `f` with every value of a list source written on sheet `index` (shown, written, and
    /// the number it is)
    /// until it answers false; false when the source is not a list, a range or a name of one.
    fn each_source_value(
        &self,
        index: usize,
        source: &str,
        depth: u8,
        locale: Locale,
        mut f: impl FnMut(String, String, Option<f64>) -> bool,
    ) -> EResult<bool> {
        if let Some(items) = inline_items(source) {
            let opts = FormatOptions {
                date1904: self.date1904,
                locale,
            };
            for v in items {
                let number = typed_number(&v, &opts);
                if !f(v.clone(), v, number) {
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
            if let Some(value) = find_name(&self.defined_names, index, text) {
                return self.each_source_value(index, value, depth + 1, locale, f);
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
        mut f: impl FnMut(String, String, Option<f64>) -> bool,
    ) -> EResult<()> {
        let sheet = self.sheet_at(at)?;
        let format = FormatOptions {
            date1904: self.date1904,
            locale,
        };
        let general = NumFormat::parse("General");
        for c in sheet.cells_in(
            range.first_row..range.last_row.saturating_add(1),
            range.first_col..range.last_col.saturating_add(1),
        ) {
            let (shown, value, number) = match c.value {
                CellValue::Text(t) => (t.to_string(), t.to_string(), None),
                CellValue::Number(n) => {
                    let (id, code) = self.style_num_fmt(c.style);
                    let code = code
                        .map(str::to_string)
                        .or_else(|| builtin_code(id, locale).map(str::to_string))
                        .unwrap_or_else(|| "General".into());
                    let text = numfmt::format(Value::Number(n), &code, &format).text;
                    let typed = general.edit_text(n, &format);
                    (text, typed.unwrap_or_else(|| fmt_num(n)), Some(n))
                }
                CellValue::Bool(b) => {
                    let t = (if b { "TRUE" } else { "FALSE" }).to_string();
                    (t.clone(), t, None)
                }
                CellValue::Empty | CellValue::Error(_) => continue,
            };
            if shown.is_empty() {
                continue;
            }
            if !f(shown, value, number) {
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
    /// the case (`xanh` is in `Đỏ,Xanh`), and a number matches by its value, however it is typed (a
    /// date by its serial `46027`, a price as `1200`). An empty value or a formula is not in any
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
        let rules = self.data_rules(index)?;
        let Some(SheetRule { ranges, rule }) = list_rule(&rules, row, col) else {
            return Ok(None);
        };
        let anchor = (ranges[0].first_row, ranges[0].first_col);
        let source = self.source_for(index, &rule.formula1, anchor, (row, col))?;
        let Some(set) = self.list_set(index, &source, locale)? else {
            return Ok(None);
        };
        let opts = FormatOptions {
            date1904: self.date1904,
            locale,
        };
        let as_text = self.is_text_cell(index, row, col)?;
        Ok(Some(set.contains(value, &opts, as_text)))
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
        let found = self.each_source_value(index, source, 0, locale, |shown, _, number| {
            set.insert(&shown, number);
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
/// and the bits of its numbers.
#[derive(Debug, Default)]
pub(super) struct ListSet {
    shown: HashSet<String>,
    numbers: HashSet<u64>,
}

impl ListSet {
    fn insert(&mut self, shown: &str, number: Option<f64>) {
        self.numbers.extend(number.map(bits));
        self.shown.insert(shown.to_lowercase());
    }

    /// Whether `value` (trimmed) is a shown text, whatever its case, or typed for one of the numbers;
    /// in a text cell (`as_text`), whether it reads like one of them.
    fn contains(&self, value: &str, opts: &FormatOptions, as_text: bool) -> bool {
        let text = value.trim();
        if text.is_empty() {
            return false;
        }
        let low = text.to_lowercase();
        let shown = self.shown.contains(&low);
        if as_text {
            let n = text.parse().ok().filter(|n| fmt_num(*n) == text);
            return shown || n.is_some_and(|n| self.numbers.contains(&bits(n)));
        }
        shown || typed_number(text, opts).is_some_and(|n| self.numbers.contains(&bits(n)))
    }
}

/// The bits of `n`, the same for both zeros.
fn bits(n: f64) -> u64 {
    (n + 0.0).to_bits()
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
