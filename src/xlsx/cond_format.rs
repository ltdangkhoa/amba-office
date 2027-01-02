//! Conditional formatting of a worksheet: parse the rules and decide which apply to a cell.
//!
//! [`parse_conditional_formats`] reads every `<conditionalFormatting>` block of a sheet part.
//! Each rule keeps its type; the ones this module can evaluate are marked
//! [`CfRule::supported`]:
//!
//! - `cellIs` with any operator and `expression`, when their formulas have only what
//!   [`crate::evaluator`] calculates from the cells of this sheet: no `OFFSET`, `INDIRECT`, `SUBTOTAL`
//!   or `RAND`, and no names or other sheets, which only a sheet of a
//!   [`ViewWorkbook`](crate::xlsx::view::ViewWorkbook) knows. Ranges are read as arrays, and a formula without a
//!   certain value formats nothing;
//! - `containsText`, `notContainsText`, `beginsWith`, `endsWith`, `containsBlanks`,
//!   `notContainsBlanks`, `containsErrors`, `notContainsErrors` and `timePeriod`;
//! - the rules over the whole range (`top10`, `aboveAverage`, `duplicateValues`,
//!   `uniqueValues`, colour scales, data bars and icon sets), decided by
//!   [`crate::xlsx::cf_graphics`].
//!
//! Other rule types and the `x14` extension rules in `extLst` are parsed and marked
//! unsupported; a sheet of a view shows those that have a formula and a format.
//!
//! [`matching_dxfs`] returns the differential formats (indexes into
//! [`crate::xlsx::style_table::StyleTable::dxfs`]) that apply to one cell, highest priority
//! first, honouring `stopIfTrue`.

use crate::evaluator::decimal::same_number;
use chrono::NaiveDate;

use crate::verifier::refs;
use crate::verifier::xml::{parse, El};
use serde::{Deserialize, Serialize};

use crate::clock::LocalTime;
use crate::evaluator::Val;
use crate::xlsx::cf_graphics::{
    cell_match, is_error, period_days, serial_date, stats_cache, text_of, CfScale, RangeStats,
};
use crate::xlsx::rule_cells::{eval, is_read, moment};
pub use crate::xlsx::rule_cells::{RuleCell, RuleCells};
use crate::xlsx::style_table::Theme;

/// A rectangle of cells, 1-based and inclusive.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CellRange {
    /// Top row, 1-based.
    pub first_row: u32,
    /// Left column, 1-based (`A` = 1).
    pub first_col: u32,
    /// Bottom row, 1-based, inclusive.
    pub last_row: u32,
    /// Right column, 1-based, inclusive.
    pub last_col: u32,
}

impl CellRange {
    /// True when the 1-based cell (`row`, `col`) lies inside the rectangle.
    pub fn contains(&self, row: u32, col: u32) -> bool {
        (self.first_row..=self.last_row).contains(&row)
            && (self.first_col..=self.last_col).contains(&col)
    }

    fn parse(a1: &str) -> Option<CellRange> {
        let (a, b) = a1.split_once(':').unwrap_or((a1, a1));
        let a = refs::parse_cell(a)?;
        let b = refs::parse_cell(b)?;
        Some(CellRange {
            first_row: a.row.min(b.row) + 1,
            first_col: a.col.min(b.col) + 1,
            last_row: a.row.max(b.row) + 1,
            last_col: a.col.max(b.col) + 1,
        })
    }
}

/// `cellIs` operators.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CfOperator {
    /// Cell `<` the first formula.
    LessThan,
    /// Cell `<=` the first formula.
    LessThanOrEqual,
    /// Cell `=` the first formula.
    Equal,
    /// Cell `<>` the first formula.
    NotEqual,
    /// Cell `>=` the first formula.
    GreaterThanOrEqual,
    /// Cell `>` the first formula.
    GreaterThan,
    /// Cell between the two formulas, inclusive.
    Between,
    /// Cell outside the two formulas.
    NotBetween,
    /// Text contains the operand. Parsed but not evaluated (the rule is unsupported).
    ContainsText,
    /// Text does not contain the operand. Parsed but not evaluated.
    NotContains,
    /// Text begins with the operand. Parsed but not evaluated.
    BeginsWith,
    /// Text ends with the operand. Parsed but not evaluated.
    EndsWith,
}

impl CfOperator {
    pub(crate) fn parse(v: &str) -> Option<CfOperator> {
        use CfOperator::*;
        Some(match v {
            "lessThan" => LessThan,
            "lessThanOrEqual" => LessThanOrEqual,
            "equal" => Equal,
            "notEqual" => NotEqual,
            "greaterThanOrEqual" => GreaterThanOrEqual,
            "greaterThan" => GreaterThan,
            "between" => Between,
            "notBetween" => NotBetween,
            "containsText" => ContainsText,
            "notContains" => NotContains,
            "beginsWith" => BeginsWith,
            "endsWith" => EndsWith,
            _ => return None,
        })
    }
}

/// What a rule tests, from its `type` attribute. Serialized with a `"type"` tag
/// (`"cellIs"`, `"expression"`, …).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "type")]
#[non_exhaustive]
pub enum CfKind {
    /// `cellIs`: compares the cell value with one or two operands.
    CellIs {
        /// The comparison.
        operator: CfOperator,
        /// Operand formulas (no leading `=`), written for [`ConditionalFormat::anchor`];
        /// two for `between` / `notBetween`, otherwise one.
        formulas: Vec<String>,
    },
    /// `expression`: applies when the formula is truthy for the cell.
    Expression {
        /// The formula (no leading `=`), written for [`ConditionalFormat::anchor`].
        formula: String,
    },
    /// `colorScale`: a fill between the thresholds' colours.
    ColorScale {
        /// Thresholds and colours.
        scale: CfScale,
    },
    /// `dataBar`: a bar as long as the value.
    DataBar {
        /// Thresholds and the bar colour.
        scale: CfScale,
    },
    /// `iconSet`: an icon by band.
    IconSet {
        /// Thresholds and the icon set.
        scale: CfScale,
    },
    /// `top10`: the top or bottom `rank` values (or `rank` percent of them).
    Top10 {
        /// How many values, or what percent.
        rank: u32,
        /// `rank` is a percentage.
        percent: bool,
        /// The lowest values instead of the highest.
        bottom: bool,
    },
    /// `aboveAverage`: above or below the mean, or a number of standard deviations from it.
    AboveAverage {
        /// Above the mean (`aboveAverage` attribute, default true).
        above: bool,
        /// The mean itself counts.
        equal: bool,
        /// Standard deviations from the mean (0 = the mean).
        std_dev: u32,
    },
    /// `duplicateValues` or `uniqueValues`.
    Duplicates {
        /// `uniqueValues`.
        unique: bool,
    },
    /// `containsText`, `notContainsText`, `beginsWith` or `endsWith` (case-insensitive).
    Text {
        /// [`CfOperator::ContainsText`], `NotContains`, `BeginsWith` or `EndsWith`.
        operator: CfOperator,
        /// The text looked for.
        text: String,
    },
    /// `containsBlanks` (true) or `notContainsBlanks`.
    Blanks {
        /// Matches blank cells.
        blank: bool,
    },
    /// `containsErrors` (true) or `notContainsErrors`.
    Errors {
        /// Matches error values.
        error: bool,
    },
    /// `timePeriod`: a date in a period relative to today (`today`, `last7Days`,
    /// `thisMonth`, …).
    TimePeriod {
        /// The `timePeriod` attribute.
        period: String,
    },
    /// Any other rule type, by its `type` attribute.
    Other {
        /// The raw `type` attribute, e.g. `top10` or `duplicateValues` (or `cellIs` when
        /// the operator is unknown). JSON `ruleType`.
        rule_type: String,
    },
}

/// One `<cfRule>`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CfRule {
    /// Lower numbers win. A missing `priority` attribute gives `i32::MAX`.
    pub priority: i32,
    /// `stopIfTrue`: when this rule applies, rules of lower priority are skipped.
    pub stop_if_true: bool,
    /// Index into [`crate::xlsx::style_table::StyleTable::dxfs`]; `None` when the rule
    /// has no `dxfId` (it changes nothing).
    pub dxf_id: Option<u32>,
    /// The rule type and its operands.
    pub kind: CfKind,
    /// Whether [`CfRule::evaluate`] can decide this rule.
    pub supported: bool,
}

/// One `<conditionalFormatting>` block: rules over a set of ranges.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConditionalFormat {
    /// The raw space-separated A1 range list (`sqref`), e.g. `"A1:B10 D4"`.
    pub sqref: String,
    /// `sqref` parsed; references that fail to parse are dropped.
    pub ranges: Vec<CellRange>,
    /// The rules, in document order (not sorted by priority).
    pub rules: Vec<CfRule>,
}

impl ConditionalFormat {
    /// True when the 1-based cell (`row`, `col`) is in any of the block's ranges.
    pub fn contains(&self, row: u32, col: u32) -> bool {
        self.ranges.iter().any(|r| r.contains(row, col))
    }

    /// The cell relative references in the rules' formulas are written for: the top-left
    /// cell of the first range.
    pub fn anchor(&self) -> (u32, u32) {
        self.ranges
            .first()
            .map(|r| (r.first_row, r.first_col))
            .unwrap_or((1, 1))
    }
}

/// Values of the sheet's cells, as the host has them (1-based row and column); logicals
/// are [`Val::Bool`].
pub trait CellLookup {
    /// The value of the cell at 1-based `row`, `col`; [`Val::Empty`] for an empty cell.
    fn value(&self, row: u32, col: u32) -> Val;

    /// The workbook counts its days from 1904: dates of `timePeriod` rules and in formulas.
    fn date1904(&self) -> bool {
        false
    }

    /// What time it is, for `timePeriod` rules. `None`: the clock of the machine is asked.
    fn clock(&self) -> Option<LocalTime> {
        None
    }

    /// Calls `f` with the value of each non-empty cell of `r`. The default walks the
    /// rectangle through [`CellLookup::value`] (at most a million cells); sparse storage
    /// overrides it.
    fn for_each_in(&self, r: &CellRange, f: &mut dyn FnMut(Val)) {
        walk_cells(self, r, f)
    }

    /// Calls `f` with the row, the column (from 1) and what a formula takes of each cell of `r` that is not
    /// empty. The default walks the rectangle through [`CellLookup::value`] (at most a million
    /// cells), where the text of an error is one.
    fn for_each_cell(&self, r: &CellRange, f: &mut dyn FnMut(u32, u32, RuleCell)) {
        walk(self, r, &mut |row, col, v| {
            if let Some(cell) = RuleCell::of(v) {
                f(row, col, cell);
            }
        })
    }

    /// [`CellLookup::for_each_cell`] of another sheet, by its name in lower case; false when it is not
    /// known, and a formula that reads it has no value.
    fn for_each_outside(
        &self,
        _sheet: &str,
        _r: &CellRange,
        _f: &mut dyn FnMut(u32, u32, RuleCell),
    ) -> bool {
        false
    }

    /// Where the cells stay that the rules have read, so that each is read once. Only for values that
    /// do not change as long as the store is the same. `None`: they are read for each formula.
    fn rule_cells(&self) -> Option<&RuleCells> {
        None
    }
}

impl<F: Fn(u32, u32) -> Val> CellLookup for F {
    fn value(&self, row: u32, col: u32) -> Val {
        self(row, col)
    }
}

/// Walks `r` cell by cell through [`CellLookup::value`] (at most a million cells).
pub(crate) fn walk_cells<C: CellLookup + ?Sized>(cells: &C, r: &CellRange, f: &mut dyn FnMut(Val)) {
    walk(cells, r, &mut |_, _, v| f(v));
}

fn walk<C: CellLookup + ?Sized>(cells: &C, r: &CellRange, f: &mut dyn FnMut(u32, u32, Val)) {
    let mut left = 1_000_000u32;
    for row in r.first_row..=r.last_row {
        for col in r.first_col..=r.last_col {
            if left == 0 {
                return;
            }
            left -= 1;
            let v = cells.value(row, col);
            if !matches!(v, Val::Empty) {
                f(row, col, v);
            }
        }
    }
}

/// Every `<conditionalFormatting>` block of a worksheet part (main and `x14` ones).
pub fn parse_conditional_formats(sheet_xml: &[u8]) -> Vec<ConditionalFormat> {
    blocks(sheet_xml)
        .iter()
        .filter_map(|b| parse(b).ok())
        .filter_map(|d| block(&d.root))
        .collect()
}

/// Byte slices of each `<…conditionalFormatting …>…</…conditionalFormatting>` element,
/// found without parsing the (possibly huge) sheet.
fn blocks(xml: &[u8]) -> Vec<&[u8]> {
    const NAME: &[u8] = b"conditionalFormatting";
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(p) = find(&xml[i..], NAME) {
        let at = i + p;
        // Walk back over an optional `prefix:` to the `<`.
        let mut s = at;
        while s > 0 && (xml[s - 1].is_ascii_alphanumeric() || xml[s - 1] == b':') {
            s -= 1;
        }
        let after = xml.get(at + NAME.len()).copied();
        let is_start = s > 0
            && xml[s - 1] == b'<'
            && matches!(after, Some(b' ' | b'>' | b'/' | b'\t' | b'\r' | b'\n'));
        if !is_start {
            i = at + NAME.len();
            continue;
        }
        let start = s - 1;
        let close_at = find(&xml[at..], b">").map(|q| at + q);
        let Some(close_at) = close_at else { break };
        if xml[close_at - 1] == b'/' {
            out.push(&xml[start..=close_at]);
            i = close_at + 1;
            continue;
        }
        let prefix = &xml[s..at];
        let mut end_tag = b"</".to_vec();
        end_tag.extend_from_slice(prefix);
        end_tag.extend_from_slice(NAME);
        end_tag.push(b'>');
        match find(&xml[close_at..], &end_tag) {
            Some(q) => {
                let end = close_at + q + end_tag.len();
                out.push(&xml[start..end]);
                i = end;
            }
            None => break,
        }
    }
    out
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

/// The ids of [`CfRule::dxf_id`] from here on are formats that the rules of a sheet have themselves.
pub(crate) const OWN_FORMATS: u32 = 1 << 24;

/// An `x14` rule that has its format in it.
pub(crate) struct OwnFormat {
    pub dxf: El,
    /// The formula that says where it applies, for a rule that is not `cellIs`.
    pub formula: Option<String>,
}

/// Whether a block has such a rule.
pub(crate) fn has_own_format(block: &[u8]) -> bool {
    find(block, b"dxf>").is_some()
}

/// Of each rule of each block that [`parse_conditional_formats`] gives.
pub(crate) fn own_formats(sheet_xml: &[u8]) -> Vec<Vec<Option<OwnFormat>>> {
    let of_rule = |r: &El| {
        let formula = || r.els().find(|e| e.local() == "f").map(|f| f.text());
        Some(OwnFormat {
            dxf: r.child("dxf")?.clone(),
            formula: match r.get("type")? {
                "cellIs" => None,
                "expression" | "containsText" | "notContainsText" | "beginsWith" | "endsWith" => {
                    Some(formula()?)
                }
                _ => return None,
            },
        })
    };
    blocks(sheet_xml)
        .iter()
        .filter_map(|b| parse(b).ok())
        .filter(|d| block(&d.root).is_some())
        .map(|d| {
            let rules = d.root.els().filter(|e| e.local() == "cfRule");
            rules.map(of_rule).collect()
        })
        .collect()
}

fn block(root: &El) -> Option<ConditionalFormat> {
    // `x14` blocks (in `extLst`) carry the range as an `<xm:sqref>` child.
    let x14 = root.get("sqref").is_none();
    let sqref = root
        .get("sqref")
        .map(String::from)
        .or_else(|| root.child("sqref").map(|s| s.text()))?
        .trim()
        .to_string();
    let ranges: Vec<CellRange> = sqref
        .split_whitespace()
        .filter_map(CellRange::parse)
        .collect();
    let rules = root
        .els()
        .filter(|e| e.local() == "cfRule")
        .map(|r| rule(r, x14))
        .collect();
    Some(ConditionalFormat {
        sqref,
        ranges,
        rules,
    })
}

fn rule(r: &El, x14: bool) -> CfRule {
    let formulas: Vec<String> = r
        .els()
        .filter(|e| matches!(e.local(), "formula" | "f"))
        .map(|f| f.text())
        .collect();
    let rule_type = r.get("type").unwrap_or("").to_string();
    let kind = match rule_type.as_str() {
        "cellIs" => match r.get("operator").and_then(CfOperator::parse) {
            Some(operator) => CfKind::CellIs { operator, formulas },
            None => CfKind::Other { rule_type },
        },
        "expression" => CfKind::Expression {
            formula: formulas.into_iter().next().unwrap_or_default(),
        },
        "colorScale" => CfKind::ColorScale {
            scale: CfScale::parse(r),
        },
        "dataBar" => CfKind::DataBar {
            scale: CfScale::parse(r),
        },
        "iconSet" => CfKind::IconSet {
            scale: CfScale::parse(r),
        },
        "top10" => CfKind::Top10 {
            rank: r.get("rank").and_then(|v| v.parse().ok()).unwrap_or(10),
            percent: flag(r, "percent", false),
            bottom: flag(r, "bottom", false),
        },
        "aboveAverage" => CfKind::AboveAverage {
            above: flag(r, "aboveAverage", true),
            equal: flag(r, "equalAverage", false),
            std_dev: r.get("stdDev").and_then(|v| v.parse().ok()).unwrap_or(0),
        },
        "duplicateValues" | "uniqueValues" => CfKind::Duplicates {
            unique: rule_type == "uniqueValues",
        },
        "containsText" | "notContainsText" | "beginsWith" | "endsWith" => CfKind::Text {
            operator: match rule_type.as_str() {
                "containsText" => CfOperator::ContainsText,
                "notContainsText" => CfOperator::NotContains,
                "beginsWith" => CfOperator::BeginsWith,
                _ => CfOperator::EndsWith,
            },
            text: r.get("text").unwrap_or("").to_string(),
        },
        "containsBlanks" | "notContainsBlanks" => CfKind::Blanks {
            blank: rule_type == "containsBlanks",
        },
        "containsErrors" | "notContainsErrors" => CfKind::Errors {
            error: rule_type == "containsErrors",
        },
        "timePeriod" => CfKind::TimePeriod {
            period: r.get("timePeriod").unwrap_or("").to_string(),
        },
        _ => CfKind::Other { rule_type },
    };
    let supported = !x14 && can_be_read(&kind, false);
    CfRule {
        priority: r
            .get("priority")
            .and_then(|p| p.parse().ok())
            .unwrap_or(i32::MAX),
        stop_if_true: r.get("stopIfTrue").is_some_and(|v| v == "1" || v == "true"),
        dxf_id: r.get("dxfId").and_then(|d| d.parse().ok()),
        kind,
        supported,
    }
}

/// Whether a rule of this kind can be decided here; `outside`: also one that reads other sheets.
pub(crate) fn can_be_read(kind: &CfKind, outside: bool) -> bool {
    match kind {
        CfKind::CellIs { operator, formulas } => {
            let need = if matches!(operator, CfOperator::Between | CfOperator::NotBetween) {
                2
            } else {
                1
            };
            !matches!(
                operator,
                CfOperator::ContainsText
                    | CfOperator::NotContains
                    | CfOperator::BeginsWith
                    | CfOperator::EndsWith
            ) && formulas.len() >= need
                && formulas.iter().all(|f| is_read(f, outside))
        }
        CfKind::Expression { formula } => is_read(formula, outside),
        // Any day will do, but for the first: there is none before it.
        CfKind::TimePeriod { period } => period_days(period, NaiveDate::default()).is_some(),
        CfKind::Other { .. } => false,
        _ => true,
    }
}

fn flag(e: &El, k: &str, default: bool) -> bool {
    e.get(k)
        .map_or(default, |v| v == "1" || v.eq_ignore_ascii_case("true"))
}

/// Excel's comparison for conditional formats: numbers sort before text before logicals,
/// text compares without case, an empty cell equals 0, "" and `FALSE`.
fn compare(a: &Val, b: &Val) -> std::cmp::Ordering {
    use std::cmp::Ordering::*;
    match (a, b) {
        (Val::Bool(x), Val::Bool(y)) => x.cmp(y),
        (Val::Empty, Val::Bool(_)) => compare(&Val::Bool(false), b),
        (Val::Bool(_), Val::Empty) => compare(a, &Val::Bool(false)),
        (Val::Bool(_), _) => Greater,
        (_, Val::Bool(_)) => Less,
        (Val::Empty, Val::Empty) => Equal,
        (Val::Empty, Val::Num(_)) => compare(&Val::Num(0.0), b),
        (Val::Num(_), Val::Empty) => compare(a, &Val::Num(0.0)),
        (Val::Empty, Val::Text(_)) => compare(&Val::Text(String::new()), b),
        (Val::Text(_), Val::Empty) => compare(a, &Val::Text(String::new())),
        (Val::Num(x), Val::Num(y)) => {
            if same_number(*x, *y) {
                Equal
            } else {
                x.partial_cmp(y).unwrap_or(Equal)
            }
        }
        (Val::Text(x), Val::Text(y)) => x.to_lowercase().cmp(&y.to_lowercase()),
        (Val::Num(_), Val::Text(_)) => Less,
        (Val::Text(_), Val::Num(_)) => Greater,
    }
}

impl CfRule {
    /// Whether the rule applies to the cell at `(row, col)` of a block anchored at `anchor`
    /// ([`ConditionalFormat::anchor`]). `None` when the rule is unsupported or its formula
    /// cannot be evaluated.
    pub fn evaluate(
        &self,
        anchor: (u32, u32),
        row: u32,
        col: u32,
        cells: &dyn CellLookup,
    ) -> Option<bool> {
        if !self.supported {
            return None;
        }
        match &self.kind {
            CfKind::CellIs { operator, formulas } => {
                use std::cmp::Ordering::{Greater, Less};
                let v = cells.value(row, col);
                if is_error(&v) {
                    return Some(false);
                }
                let a = eval(&formulas[0], anchor, row, col, cells)?;
                let ord = compare(&v, &a);
                Some(match operator {
                    CfOperator::LessThan => ord == Less,
                    CfOperator::LessThanOrEqual => ord != Greater,
                    CfOperator::Equal => ord.is_eq(),
                    CfOperator::NotEqual => ord.is_ne(),
                    CfOperator::GreaterThanOrEqual => ord != Less,
                    CfOperator::GreaterThan => ord == Greater,
                    CfOperator::Between | CfOperator::NotBetween => {
                        let b = eval(&formulas[1], anchor, row, col, cells)?;
                        let (lo, hi) = if compare(&a, &b) == Greater {
                            (b, a)
                        } else {
                            (a, b)
                        };
                        let inside = compare(&v, &lo) != Less && compare(&v, &hi) != Greater;
                        inside == (*operator == CfOperator::Between)
                    }
                    _ => return None,
                })
            }
            CfKind::Expression { formula } => match eval(formula, anchor, row, col, cells)? {
                Val::Num(n) => Some(n != 0.0),
                Val::Bool(b) => Some(b),
                Val::Text(t) => Some(t.eq_ignore_ascii_case("TRUE")),
                Val::Empty => Some(false),
            },
            CfKind::Text { operator, text } => {
                let v = text_of(&cells.value(row, col)).to_lowercase();
                let t = text.to_lowercase();
                Some(match operator {
                    CfOperator::ContainsText => v.contains(&t),
                    CfOperator::NotContains => !v.contains(&t),
                    CfOperator::BeginsWith => v.starts_with(&t),
                    _ => v.ends_with(&t),
                })
            }
            CfKind::Blanks { blank } => {
                let empty = match cells.value(row, col) {
                    Val::Empty => true,
                    Val::Text(t) => t.trim().is_empty(),
                    _ => false,
                };
                Some(empty == *blank)
            }
            CfKind::Errors { error } => Some(is_error(&cells.value(row, col)) == *error),
            CfKind::TimePeriod { period } => {
                let Val::Num(n) = cells.value(row, col) else {
                    return Some(false);
                };
                // The day of the values shown.
                let today = moment(cells).date();
                let (a, b) = period_days(period, today)?;
                let n = match cells.date1904() {
                    true => n + crate::evaluator::DAYS_TO_1904 as f64,
                    false => n,
                };
                Some(serial_date(n).is_some_and(|d| a <= d && d <= b))
            }
            _ => None,
        }
    }

    /// [`CfRule::evaluate`] that also decides `top10`, `aboveAverage` and duplicate or unique
    /// values, with `stats` holding the block's values.
    pub fn evaluate_in(
        &self,
        anchor: (u32, u32),
        row: u32,
        col: u32,
        cells: &dyn CellLookup,
        stats: Option<&RangeStats>,
    ) -> Option<bool> {
        if !self.supported {
            return None;
        }
        let v = cells.value(row, col);
        match (&self.kind, stats) {
            (
                CfKind::Top10 {
                    rank,
                    percent,
                    bottom,
                },
                Some(s),
            ) => Some(matches!(v, Val::Num(n) if s.top(n, *rank, *percent, *bottom))),
            (
                CfKind::AboveAverage {
                    above,
                    equal,
                    std_dev,
                },
                Some(s),
            ) => Some(matches!(v, Val::Num(n) if s.beyond_mean(n, *above, *equal, *std_dev))),
            (CfKind::Duplicates { unique }, Some(s)) => {
                let n = s.count(&v);
                Some(n > 0 && (n == 1) == *unique)
            }
            _ => self.evaluate(anchor, row, col, cells),
        }
    }
}

impl CfKind {
    /// The rule compares the cell with the other values of its range.
    pub fn needs_range(&self) -> bool {
        matches!(
            self,
            CfKind::Top10 { .. } | CfKind::AboveAverage { .. } | CfKind::Duplicates { .. }
        )
    }
}

/// The differential formats that apply to the cell at `(row, col)`, highest priority
/// first. Evaluation stops after a matching rule with `stopIfTrue`. Unsupported rules are
/// skipped.
pub fn matching_dxfs(
    formats: &[ConditionalFormat],
    row: u32,
    col: u32,
    cells: &dyn CellLookup,
) -> Vec<u32> {
    let stats = stats_cache(formats);
    cell_match(formats, &stats, &Theme::office(), row, col, cells).dxfs
}

#[cfg(test)]
#[path = "cond_format_tests.rs"]
mod tests;
