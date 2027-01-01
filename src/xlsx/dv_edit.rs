//! The data validation of cells as a person sets it ([`crate::xlsx::ops::Op::SetDataValidation`]): one
//! rule for the cells of a range in place of those they had, or none.

use serde::{Deserialize, Serialize};

use crate::verifier::refs::move_objects::Rect;
use crate::verifier::xml::{El, Node};

use super::cf_edit::{areas, clear_sheet, comparison, range_of, sqref};
use super::cond_format::CfOperator;
use super::objects::AFTER_CF;
use super::structure::prune_empty_ext;
use super::view::ErrorStyle;
use super::{insert_ordered, EResult, Workbook};

/// Longest title of a message, as Excel has it.
pub const MAX_TITLE: usize = 32;
/// Longest text of a message, and of a list that is written into the rule.
pub const MAX_TEXT: usize = 255;

/// What a cell may hold.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub enum DataKind {
    /// Anything: the rule has only an input message.
    #[default]
    Any,
    /// A whole number.
    Whole,
    /// A number.
    Decimal,
    /// One of the values of a list.
    List,
    /// A date.
    Date,
    /// A time.
    Time,
    /// A text or number of some length.
    TextLength,
    /// What makes a formula true.
    Custom,
}

impl DataKind {
    /// The name of a rule's `type` in a file; `none` for [`DataKind::Any`].
    pub fn name(self) -> &'static str {
        match self {
            DataKind::Any => "none",
            DataKind::Whole => "whole",
            DataKind::Decimal => "decimal",
            DataKind::List => "list",
            DataKind::Date => "date",
            DataKind::Time => "time",
            DataKind::TextLength => "textLength",
            DataKind::Custom => "custom",
        }
    }

    /// The kind of a `type`; `None` for one that is not known.
    pub fn parse(name: &str) -> Option<DataKind> {
        use DataKind::*;
        [Any, Whole, Decimal, List, Date, Time, TextLength, Custom]
            .into_iter()
            .find(|k| k.name() == name)
    }

    /// Whether the rule compares with one or two values.
    pub fn compares(self) -> bool {
        !matches!(self, DataKind::Any | DataKind::List | DataKind::Custom)
    }
}

fn yes() -> bool {
    true
}

fn between() -> CfOperator {
    CfOperator::Between
}

/// One rule of data validation. Formulas are as a file stores them, without `=`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DataRule {
    /// What a cell may hold.
    #[serde(default)]
    pub kind: DataKind,
    /// The comparison, for the kinds that compare.
    #[serde(default = "between")]
    pub operator: CfOperator,
    /// The value or lower bound, the list (`"a,b"`, a range or a name), or the formula.
    #[serde(default)]
    pub formula1: String,
    /// The upper bound of `between` and `notBetween`.
    #[serde(default)]
    pub formula2: String,
    /// An empty cell is allowed.
    #[serde(default = "yes")]
    pub allow_blank: bool,
    /// The cell of a list has an arrow.
    #[serde(default = "yes")]
    pub dropdown: bool,
    /// The input message shows while the cell is selected.
    #[serde(default = "yes")]
    pub show_input: bool,
    /// Title of the input message.
    #[serde(default)]
    pub prompt_title: String,
    /// The input message.
    #[serde(default)]
    pub prompt: String,
    /// A value that is not allowed is told.
    #[serde(default = "yes")]
    pub show_error: bool,
    /// What a value that is not allowed does.
    #[serde(default)]
    pub error_style: ErrorStyle,
    /// Title of the error message.
    #[serde(default)]
    pub error_title: String,
    /// The error message; empty for the app's own.
    #[serde(default)]
    pub error: String,
}

impl Default for DataRule {
    fn default() -> Self {
        DataRule {
            kind: DataKind::Any,
            operator: CfOperator::Between,
            formula1: String::new(),
            formula2: String::new(),
            allow_blank: true,
            dropdown: true,
            show_input: true,
            prompt_title: String::new(),
            prompt: String::new(),
            show_error: true,
            error_style: ErrorStyle::Stop,
            error_title: String::new(),
            error: String::new(),
        }
    }
}

impl DataRule {
    /// Whether the rule has an upper bound too.
    pub fn two_values(&self) -> bool {
        self.kind.compares()
            && matches!(self.operator, CfOperator::Between | CfOperator::NotBetween)
    }
}

fn is_validation(e: &El) -> bool {
    e.local() == "dataValidation" && range_of(e).is_some()
}

fn rule_el(r: &DataRule, range: &str) -> EResult<El> {
    let long = |t: &str, most: usize| t.encode_utf16().count() > most;
    if long(&r.prompt_title, MAX_TITLE) || long(&r.error_title, MAX_TITLE) {
        return Err(format!("a title has at most {MAX_TITLE} characters"));
    }
    if long(&r.prompt, MAX_TEXT) || long(&r.error, MAX_TEXT) {
        return Err(format!("a message has at most {MAX_TEXT} characters"));
    }
    let mut e = El::new("dataValidation");
    if r.kind != DataKind::Any {
        e.set("type", r.kind.name());
    }
    match r.error_style {
        ErrorStyle::Stop => {}
        ErrorStyle::Warning => e.set("errorStyle", "warning"),
        ErrorStyle::Information => e.set("errorStyle", "information"),
    }
    let two = r.two_values();
    if r.kind.compares() {
        let name = comparison(r.operator).ok_or("this is no comparison with a value")?;
        if name != "between" {
            e.set("operator", name);
        }
    }
    if r.allow_blank {
        e.set("allowBlank", "1");
    }
    // The file says it the other way round.
    if r.kind == DataKind::List && !r.dropdown {
        e.set("showDropDown", "1");
    }
    if r.show_input {
        e.set("showInputMessage", "1");
    }
    if r.show_error {
        e.set("showErrorMessage", "1");
    }
    for (name, text) in [
        ("errorTitle", &r.error_title),
        ("error", &r.error),
        ("promptTitle", &r.prompt_title),
        ("prompt", &r.prompt),
    ] {
        if !text.is_empty() {
            e.set(name, text);
        }
    }
    e.set("sqref", range);
    if r.kind == DataKind::Any {
        return Ok(e);
    }
    if r.formula1.trim().is_empty() || (two && r.formula2.trim().is_empty()) {
        return Err("a value of the rule is missing".into());
    }
    if r.formula1.starts_with('"') && long(&r.formula1, MAX_TEXT + 2) {
        return Err(format!(
            "a list in the rule has at most {MAX_TEXT} characters; put it in cells"
        ));
    }
    e = e.with_child(El::new("formula1").with_text(r.formula1.trim()));
    if two {
        e = e.with_child(El::new("formula2").with_text(r.formula2.trim()));
    }
    Ok(e)
}

impl Workbook {
    /// Gives the cells of `range` (A1 areas separated by spaces) on worksheet part `part` the rule `rule`,
    /// or none. Rules that were there keep their other cells. Relative references of the rule are those of
    /// the first cell of `range`.
    pub fn set_data_validation(
        &mut self,
        part: &str,
        range: &str,
        rule: Option<&DataRule>,
    ) -> EResult<()> {
        let areas: Vec<Rect> = areas(range)?;
        let new = match rule {
            Some(r) => {
                let mut r = r.clone();
                for f in [&mut r.formula1, &mut r.formula2] {
                    let t = f.trim().trim_start_matches('=');
                    *f = match t.is_empty() {
                        true => String::new(),
                        false => self.formula_to_store(t)?,
                    };
                }
                Some(rule_el(&r, &sqref(&areas))?)
            }
            None => None,
        };
        let d = self.doc(part)?;
        let hit = clear_sheet(&mut d.root, Some(&areas), &is_validation);
        if !hit && new.is_none() {
            return Err("there is no data validation to clear".into());
        }
        if d.root.child("dataValidations").is_none() && new.is_some() {
            insert_ordered(
                &mut d.root,
                El::new("dataValidations").with_attr("count", "0"),
                &AFTER_CF[1..],
            );
        }
        if let Some(all) = d.root.child_mut("dataValidations") {
            all.children.extend(new.map(Node::El));
            let n = all.els().count();
            all.set("count", &n.to_string());
            if n == 0 {
                let gone = |n: &Node| matches!(n, Node::El(e) if e.local() == "dataValidations");
                d.root.children.retain(|n| !gone(n));
            }
        }
        prune_empty_ext(&mut d.root);
        self.touch(part);
        Ok(())
    }
}

#[cfg(test)]
#[path = "dv_edit_tests.rs"]
mod tests;
