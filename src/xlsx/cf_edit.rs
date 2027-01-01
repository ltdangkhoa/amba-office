//! Changes of a sheet's conditional formats as a person makes them
//! ([`crate::xlsx::ops::Op::EditConditionalFormats`]): a new rule, another range, test or look for one, a
//! rule or all rules of an area taken away, and another order.
//!
//! A rule is named by its place among those of
//! [`parse_conditional_formats`](crate::xlsx::cond_format::parse_conditional_formats). Only the named
//! rule is written; its `x14` half, which holds how a newer spreadsheet draws a data bar, goes with it.

use serde::{Deserialize, Serialize};

use crate::verifier::refs::{edit_formula, move_objects::Rect, RefEdit};
use crate::verifier::xml::{El, Node};

use super::cf_graphics::{CfColor, CfScale, Cfvo, CfvoKind, ICON_SETS};
use super::cond_format::{CfKind, CfOperator};
use super::move_objects::renumber_priorities;
use super::objects::AFTER_CF;
use super::structure::prune_empty_ext;
use super::{insert_ordered, parse_range, EResult, Workbook};

/// Where a rule is: the block of the sheet and the rule in it, each from 0.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct CfPlace {
    /// The `<conditionalFormatting>` among those of the sheet.
    pub block: usize,
    /// The rule in it.
    pub rule: usize,
}

/// How a cell looks where a rule applies. What is not given stays as the cell has it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct CfStyle {
    /// Fill colour, hex `RRGGBB`.
    pub fill: Option<String>,
    /// Text colour, hex `RRGGBB`.
    pub font_color: Option<String>,
    /// Bold text.
    pub bold: bool,
    /// Italic text.
    pub italic: bool,
    /// Text with a line below.
    pub underline: bool,
    /// Text with a line through it.
    pub strike: bool,
}

/// One change of the conditional formats of a sheet.
#[derive(Debug, Clone, Deserialize)]
#[serde(
    tag = "change",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
#[non_exhaustive]
pub enum CfChange {
    /// A new rule, before all others.
    Add {
        /// Areas in A1 form, separated by spaces.
        range: String,
        /// The test. Its formulas are written for the first cell of `range`.
        rule: CfKind,
        /// The look; a colour scale, data bar or icon set has none.
        #[serde(default)]
        style: Option<CfStyle>,
        /// The rules after it do not count where it applies.
        #[serde(default)]
        stop_if_true: bool,
    },
    /// Another range, test, look or stop for one rule. What is not given stays.
    Set {
        /// The rule.
        at: CfPlace,
        /// Areas in A1 form. Without a new `rule`, its formulas are moved to the new first cell.
        #[serde(default)]
        range: Option<String>,
        /// The test, written for the first cell of the range.
        #[serde(default)]
        rule: Option<CfKind>,
        /// The look.
        #[serde(default)]
        style: Option<CfStyle>,
        /// Whether the rules after it do not count where it applies.
        #[serde(default)]
        stop_if_true: Option<bool>,
    },
    /// Takes one rule away.
    Delete {
        /// The rule.
        at: CfPlace,
    },
    /// Takes the rules away from the cells of `range`, or from the sheet.
    Clear {
        /// Areas in A1 form; `None` for the whole sheet.
        #[serde(default)]
        range: Option<String>,
    },
    /// The rules in the order in which they count: each one of the sheet once.
    Order {
        /// The places, the first to count first.
        order: Vec<CfPlace>,
    },
}

impl CfChange {
    /// The cells it names.
    pub(crate) fn range(&self) -> Option<&str> {
        match self {
            CfChange::Add { range, .. } => Some(range),
            CfChange::Set { range, .. } | CfChange::Clear { range } => range.as_deref(),
            CfChange::Delete { .. } | CfChange::Order { .. } => None,
        }
    }

    /// What was done, in a few words.
    pub(crate) fn done(&self) -> String {
        match self {
            CfChange::Add { range, .. } => format!("conditional format on {range}"),
            CfChange::Set { .. } => "changed a conditional format".into(),
            CfChange::Delete { .. } => "deleted a conditional format".into(),
            CfChange::Clear { range: Some(r) } => format!("cleared the conditional formats of {r}"),
            CfChange::Clear { range: None } => "cleared the conditional formats".into(),
            CfChange::Order { .. } => "changed the order of the conditional formats".into(),
        }
    }
}

const FORMULAS: [&str; 4] = ["formula", "formula1", "formula2", "f"];

pub(super) fn areas(range: &str) -> EResult<Vec<Rect>> {
    let mut out = Vec::new();
    for a in range.split_whitespace() {
        let (p, q) = parse_range(a)?;
        out.push(Rect {
            r0: p.row,
            c0: p.col,
            r1: q.row,
            c1: q.col,
        });
    }
    match out.is_empty() {
        true => Err("empty range".into()),
        false => Ok(out),
    }
}

pub(super) fn sqref(areas: &[Rect]) -> String {
    let all: Vec<_> = areas.iter().map(Rect::a1).collect();
    all.join(" ")
}

fn is_block(e: &El) -> bool {
    e.local() == "conditionalFormatting" && range_of(e).is_some()
}

pub(super) fn range_of(e: &El) -> Option<String> {
    e.get("sqref")
        .map(String::from)
        .or_else(|| e.child("sqref").map(|s| s.text()))
}

fn set_range(e: &mut El, to: &str) {
    match e.get("sqref").is_some() {
        true => e.set("sqref", to),
        false => {
            if let Some(s) = e.child_mut("sqref") {
                s.set_text(to);
            }
        }
    }
}

fn first_cell(range: &str) -> Option<(u32, u32)> {
    let r = Rect::parse(range.split_whitespace().next()?)?;
    Some((r.r0, r.c0))
}

/// Gives `block` the range `to`; the relative references of its formulas follow the first cell.
fn change_range(block: &mut El, to: &str) {
    let old = range_of(block).as_deref().and_then(first_cell);
    set_range(block, to);
    let (Some(a), Some(b)) = (old, first_cell(to)) else {
        return;
    };
    if a == b {
        return;
    }
    let edit = RefEdit::Translate {
        drow: i64::from(b.0) - i64::from(a.0),
        dcol: i64::from(b.1) - i64::from(a.1),
    };
    block.walk_mut(&mut |e| {
        // An `x14` validation has its formula in a child.
        if FORMULAS.contains(&e.local()) && e.els().next().is_none() {
            let f = edit_formula(&e.text(), &edit, None);
            e.set_text(&f);
        }
    });
}

/// The id by which a rule names its `x14` half.
fn twin_id(rule: &El) -> Option<String> {
    let ext = rule.child("extLst")?;
    let id = ext.find_all("id").first()?.text();
    Some(id.trim().to_string()).filter(|i| !i.is_empty())
}

/// Takes the `x14` rule `id` out of the sheet's extensions, as a block of its own.
fn take_twin(root: &mut El, id: &str) -> Option<El> {
    fn take(e: &mut El, id: &str) -> Option<El> {
        for c in e.els_mut() {
            if !is_block(c) {
                if let Some(t) = take(c, id) {
                    return Some(t);
                }
                continue;
            }
            let ours = |n: &Node| matches!(n, Node::El(r) if r.local() == "cfRule" && r.get("id") == Some(id));
            if c.children.iter().any(ours) {
                let mut own = c.clone();
                own.children.retain(|n| !is_rule(n) || ours(n));
                c.children.retain(|n| !ours(n));
                return Some(own);
            }
        }
        None
    }
    let own = take(root.child_mut("extLst")?, id)?;
    drop_empty(root.child_mut("extLst")?);
    Some(own)
}

/// Puts an `x14` block next to the others.
fn put_twin(root: &mut El, block: El) {
    let mut block = Some(block);
    if let Some(ext) = root.child_mut("extLst") {
        ext.walk_mut(&mut |e| {
            if e.local() == "conditionalFormattings" {
                if let Some(b) = block.take() {
                    e.children.push(Node::El(b));
                }
            }
        });
    }
}

fn is_rule(n: &Node) -> bool {
    matches!(n, Node::El(r) if r.local() == "cfRule")
}

/// Takes the blocks under `e` away that hold no rule.
fn drop_empty(e: &mut El) {
    e.children
        .retain(|n| !matches!(n, Node::El(b) if is_block(b) && !b.children.iter().any(is_rule)));
    for c in e.els_mut() {
        drop_empty(c);
    }
}

/// Leaves the blocks under `e`, which `is_ours` tells, only what lies outside `gone`; all go without it.
fn clear(e: &mut El, gone: Option<&[Rect]>, is_ours: &dyn Fn(&El) -> bool) -> bool {
    let mut hit = false;
    for n in std::mem::take(&mut e.children) {
        let Node::El(mut c) = n else {
            e.children.push(n);
            continue;
        };
        if !is_ours(&c) {
            hit |= clear(&mut c, gone, is_ours);
            e.children.push(Node::El(c));
            continue;
        }
        let Some(gone) = gone else {
            hit = true;
            continue;
        };
        let range = range_of(&c).unwrap_or_default();
        let (mut left, mut cut) = (Vec::new(), false);
        for a in range.split_whitespace() {
            let Some(r) = Rect::parse(a) else {
                left.push(a.to_string());
                continue;
            };
            if !gone.iter().any(|g| g.meets(&r)) {
                left.push(a.to_string());
                continue;
            }
            cut = true;
            let rest = gone.iter().fold(vec![r], |rest, g| {
                rest.iter().flat_map(|x| x.minus(g)).collect()
            });
            left.extend(rest.iter().map(Rect::a1));
        }
        hit |= cut;
        if !left.is_empty() {
            if cut {
                change_range(&mut c, &left.join(" "));
            }
            e.children.push(Node::El(c));
        }
    }
    hit
}

/// A text as a formula holds it.
fn quoted(t: &str) -> String {
    format!("\"{}\"", t.replace('"', "\"\""))
}

/// The formula a spreadsheet stores with a date period, for the cell `c`.
fn period_formula(period: &str, c: &str) -> Option<String> {
    let day = format!("ROUNDDOWN({c},0)");
    let month = |by: &str| {
        format!("AND(MONTH({c})=MONTH(EDATE(TODAY(),0{by})),YEAR({c})=YEAR(EDATE(TODAY(),0{by})))")
    };
    Some(match period {
        "yesterday" => format!("FLOOR({c},1)=TODAY()-1"),
        "today" => format!("FLOOR({c},1)=TODAY()"),
        "tomorrow" => format!("FLOOR({c},1)=TODAY()+1"),
        "last7Days" => format!("AND(TODAY()-FLOOR({c},1)<=6,FLOOR({c},1)<=TODAY())"),
        "lastWeek" => {
            format!("AND(TODAY()-{day}>=(WEEKDAY(TODAY())),TODAY()-{day}<(WEEKDAY(TODAY())+7))")
        }
        "thisWeek" => {
            format!("AND(TODAY()-{day}<=WEEKDAY(TODAY())-1,{day}-TODAY()<=7-WEEKDAY(TODAY()))")
        }
        "nextWeek" => {
            format!("AND({day}-TODAY()>(7-WEEKDAY(TODAY())),{day}-TODAY()<=(14-WEEKDAY(TODAY())))")
        }
        "lastMonth" => month("-1"),
        "thisMonth" => {
            format!("AND(MONTH({c})=MONTH(TODAY()),YEAR({c})=YEAR(TODAY()))")
        }
        "nextMonth" => month("+1"),
        _ => return None,
    })
}

fn cfvo(v: &Cfvo) -> EResult<El> {
    let kind = match v.kind {
        CfvoKind::Min => "min",
        CfvoKind::Max => "max",
        CfvoKind::Num => "num",
        CfvoKind::Percent => "percent",
        CfvoKind::Percentile => "percentile",
        CfvoKind::Formula => "formula",
    };
    let mut e = El::new("cfvo").with_attr("type", kind);
    let val = v.val.trim().trim_start_matches('=');
    match v.kind {
        CfvoKind::Min | CfvoKind::Max => {}
        _ if val.is_empty() => return Err(format!("a {kind} threshold needs a value")),
        CfvoKind::Percent | CfvoKind::Percentile
            if !val.parse().is_ok_and(|n: f64| (0.0..=100.0).contains(&n)) =>
        {
            return Err(format!("a {kind} threshold is a number from 0 to 100"))
        }
        _ => e.set("val", val),
    }
    if !v.gte {
        e.set("gte", "0");
    }
    Ok(e)
}

fn color(c: &CfColor) -> EResult<El> {
    let mut e = El::new("color");
    match (c.rgb, c.theme, c.indexed) {
        (Some(rgb), ..) => e.set("rgb", &format!("FF{:06X}", rgb.0 >> 8)),
        (_, Some(t), _) => e.set("theme", &t.to_string()),
        (_, _, Some(i)) => e.set("indexed", &i.to_string()),
        _ => return Err("a colour is missing".into()),
    }
    if c.tint != 0.0 {
        e.set("tint", &c.tint.to_string());
    }
    Ok(e)
}

/// The `<colorScale>`, `<dataBar>` or `<iconSet>` of a rule.
fn scale(name: &str, s: &CfScale) -> EResult<El> {
    let mut e = El::new(name);
    let (points, colors) = (s.cfvos.len(), s.colors.len());
    match name {
        "colorScale" if !(2..=3).contains(&points) || colors != points => {
            return Err("a colour scale needs 2 or 3 thresholds with a colour each".into())
        }
        "dataBar" => {
            if points != 2 || colors != 1 {
                return Err("a data bar needs 2 thresholds and a colour".into());
            }
            let (min, max) = s.length;
            if min > max || max > 100 {
                return Err("a data bar is 0 to 100 percent long".into());
            }
            if (min, max) != (10, 90) {
                e.set("minLength", &min.to_string());
                e.set("maxLength", &max.to_string());
            }
        }
        "iconSet" => {
            let icons = ICON_SETS.iter().find(|i| i.0 == s.icon_set);
            let Some((set, n)) = icons else {
                return Err(format!("unknown icon set '{}'", s.icon_set));
            };
            if points != *n as usize {
                return Err(format!("the icon set {set} needs {n} thresholds"));
            }
            e.set("iconSet", set);
            if s.reverse {
                e.set("reverse", "1");
            }
        }
        _ => {}
    }
    if name != "colorScale" && !s.show_value {
        e.set("showValue", "0");
    }
    for v in &s.cfvos {
        e.children.push(Node::El(cfvo(v)?));
    }
    if name != "iconSet" {
        for c in &s.colors {
            e.children.push(Node::El(color(c)?));
        }
    }
    Ok(e)
}

/// The names of the comparisons of a cell with a value.
pub(super) fn comparison(o: CfOperator) -> Option<&'static str> {
    Some(match o {
        CfOperator::LessThan => "lessThan",
        CfOperator::LessThanOrEqual => "lessThanOrEqual",
        CfOperator::Equal => "equal",
        CfOperator::NotEqual => "notEqual",
        CfOperator::GreaterThanOrEqual => "greaterThanOrEqual",
        CfOperator::GreaterThan => "greaterThan",
        CfOperator::Between => "between",
        CfOperator::NotBetween => "notBetween",
        _ => return None,
    })
}

/// Whether a rule of this kind paints by itself, without a look of its own.
fn paints(kind: &CfKind) -> bool {
    matches!(
        kind,
        CfKind::ColorScale { .. } | CfKind::DataBar { .. } | CfKind::IconSet { .. }
    )
}

/// The `<cfRule>` of `kind` for a range whose first cell is `first`.
fn rule_el(kind: &CfKind, first: &str) -> EResult<El> {
    let typed = |t: &str| El::new("cfRule").with_attr("type", t);
    let with = |e: El, f: &str| e.with_child(El::new("formula").with_text(f));
    Ok(match kind {
        CfKind::CellIs { operator, formulas } => {
            let name = comparison(*operator).ok_or("this is no comparison with a value")?;
            let need = 1 + usize::from(name.ends_with("etween"));
            if formulas.len() != need || formulas.iter().any(|f| f.trim().is_empty()) {
                return Err(format!("'{name}' needs {need} value(s)"));
            }
            let e = typed("cellIs").with_attr("operator", name);
            formulas.iter().fold(e, |e, f| with(e, f))
        }
        CfKind::Expression { formula } => {
            if formula.trim().is_empty() {
                return Err("the rule needs a formula".into());
            }
            with(typed("expression"), formula)
        }
        CfKind::Text { operator, text } => {
            if text.is_empty() {
                return Err("the rule needs a text".into());
            }
            let (t, n) = (quoted(text), format!("LEN({})", quoted(text)));
            let (name, op, f) = match operator {
                CfOperator::ContainsText => (
                    "containsText",
                    "containsText",
                    format!("NOT(ISERROR(SEARCH({t},{first})))"),
                ),
                CfOperator::NotContains => (
                    "notContainsText",
                    "notContains",
                    format!("ISERROR(SEARCH({t},{first}))"),
                ),
                CfOperator::BeginsWith => {
                    ("beginsWith", "beginsWith", format!("LEFT({first},{n})={t}"))
                }
                CfOperator::EndsWith => ("endsWith", "endsWith", format!("RIGHT({first},{n})={t}")),
                _ => return Err("this is no test of a text".into()),
            };
            let e = typed(name).with_attr("operator", op);
            with(e.with_attr("text", text), &f)
        }
        CfKind::Blanks { blank: true } => {
            with(typed("containsBlanks"), &format!("LEN(TRIM({first}))=0"))
        }
        CfKind::Blanks { .. } => with(typed("notContainsBlanks"), &format!("LEN(TRIM({first}))>0")),
        CfKind::Errors { error: true } => {
            with(typed("containsErrors"), &format!("ISERROR({first})"))
        }
        CfKind::Errors { .. } => with(
            typed("notContainsErrors"),
            &format!("NOT(ISERROR({first}))"),
        ),
        CfKind::TimePeriod { period } => {
            let f = period_formula(period, first)
                .ok_or_else(|| format!("unknown period '{period}'"))?;
            with(typed("timePeriod").with_attr("timePeriod", period), &f)
        }
        CfKind::Duplicates { unique: true } => typed("uniqueValues"),
        CfKind::Duplicates { .. } => typed("duplicateValues"),
        CfKind::Top10 {
            rank,
            percent,
            bottom,
        } => {
            let most = if *percent { 100 } else { 1000 };
            if !(1..=most).contains(rank) {
                return Err(format!("the rank is 1 to {most}"));
            }
            let mut e = typed("top10");
            if *percent {
                e.set("percent", "1");
            }
            if *bottom {
                e.set("bottom", "1");
            }
            e.with_attr("rank", &rank.to_string())
        }
        CfKind::AboveAverage {
            above,
            equal,
            std_dev,
        } => {
            if *std_dev > 3 || (*std_dev > 0 && *equal) {
                return Err("the average is taken with 0 to 3 standard deviations".into());
            }
            let mut e = typed("aboveAverage");
            if !above {
                e.set("aboveAverage", "0");
            }
            if *std_dev > 0 {
                e.set("stdDev", &std_dev.to_string());
            }
            if *equal {
                e.set("equalAverage", "1");
            }
            e
        }
        CfKind::ColorScale { scale: s } => typed("colorScale").with_child(scale("colorScale", s)?),
        CfKind::DataBar { scale: s } => typed("dataBar").with_child(scale("dataBar", s)?),
        CfKind::IconSet { scale: s } => typed("iconSet").with_child(scale("iconSet", s)?),
        CfKind::Other { rule_type } => {
            return Err(format!(
                "a rule of the type '{rule_type}' cannot be written"
            ))
        }
    })
}

/// Puts the attributes of a rule in the order in which a spreadsheet writes them.
fn tidy(rule: &mut El) {
    const ORDER: [&str; 5] = ["type", "dxfId", "priority", "stopIfTrue", "operator"];
    let place = |k: &str| ORDER.iter().position(|o| *o == k).unwrap_or(ORDER.len());
    rule.attrs.sort_by_key(|(k, _)| place(k));
}

fn blocks(root: &El) -> impl Iterator<Item = &El> {
    root.els().filter(|e| is_block(e))
}

fn rules(block: &El) -> impl Iterator<Item = &El> {
    block.els().filter(|e| e.local() == "cfRule")
}

fn rule_mut(root: &mut El, at: CfPlace) -> EResult<&mut El> {
    (root.els_mut().filter(|e| is_block(e)).nth(at.block))
        .and_then(|b| b.els_mut().filter(|e| e.local() == "cfRule").nth(at.rule))
        .ok_or_else(|| "the conditional format is not there any more".into())
}

impl Workbook {
    /// The kind with its formulas as the file stores them.
    fn stored_kind(&mut self, kind: &CfKind) -> EResult<CfKind> {
        let mut kind = kind.clone();
        match &mut kind {
            CfKind::CellIs { formulas, .. } => {
                for f in formulas {
                    *f = self.formula_to_store(f.trim().trim_start_matches('='))?;
                }
            }
            CfKind::Expression { formula } => {
                *formula = self.formula_to_store(formula.trim().trim_start_matches('='))?;
            }
            _ => {}
        }
        Ok(kind)
    }

    /// Makes `change` on worksheet part `part`.
    pub fn edit_conditional_formats(&mut self, part: &str, change: &CfChange) -> EResult<()> {
        match change {
            CfChange::Add {
                range,
                rule,
                style,
                stop_if_true,
            } => {
                let areas = areas(range)?;
                let mut el = rule_el(&self.stored_kind(rule)?, &first_a1(&areas[0]))?;
                if !paints(rule) {
                    let style = style.as_ref().ok_or("the rule needs a look")?;
                    let id = self.cf_dxf(style, None)?;
                    el.set("dxfId", &id.to_string());
                }
                if *stop_if_true && !paints(rule) {
                    el.set("stopIfTrue", "1");
                }
                // Before the first; the numbers follow.
                el.set("priority", "0");
                tidy(&mut el);
                let block = El::new("conditionalFormatting")
                    .with_attr("sqref", &sqref(&areas))
                    .with_child(el);
                let d = self.doc(part)?;
                insert_ordered(&mut d.root, block, AFTER_CF);
                renumber_priorities(&mut d.root);
            }
            CfChange::Set {
                at,
                range,
                rule,
                style,
                stop_if_true,
            } => self.set_rule(part, *at, range.as_deref(), rule, style, *stop_if_true)?,
            CfChange::Delete { at } => {
                let d = self.doc(part)?;
                let twin = twin_id(rule_mut(&mut d.root, *at)?);
                take_rule(&mut d.root, *at)?;
                drop_empty(&mut d.root);
                if let Some(id) = twin {
                    take_twin(&mut d.root, &id);
                }
                prune_empty_ext(&mut d.root);
            }
            CfChange::Clear { range } => {
                let gone = range.as_deref().map(areas).transpose()?;
                let d = self.doc(part)?;
                if !clear_sheet(&mut d.root, gone.as_deref(), &is_block) {
                    return Err("there is no conditional format to clear".into());
                }
                prune_empty_ext(&mut d.root);
            }
            CfChange::Order { order } => {
                let d = self.doc(part)?;
                let mut all: Vec<CfPlace> = Vec::new();
                let mut numbers: Vec<i64> = Vec::new();
                for (block, b) in blocks(&d.root).enumerate() {
                    for (rule, r) in rules(b).enumerate() {
                        all.push(CfPlace { block, rule });
                        let p = r.get("priority").and_then(|p| p.parse().ok());
                        numbers.push(p.unwrap_or(i64::from(i32::MAX)));
                    }
                }
                let mut given = order.clone();
                given.sort_unstable();
                if given != all {
                    return Err("the order does not name each rule once".into());
                }
                // The numbers stay, so that an `x14` rule between them keeps its place.
                numbers.sort_unstable();
                for (i, (at, n)) in order.iter().zip(numbers.clone()).enumerate() {
                    // Two rules with one number would fall back to their order in the file.
                    let tied = numbers.windows(2).any(|w| w[0] == w[1]);
                    let n = if tied { i as i64 + 1 } else { n };
                    rule_mut(&mut d.root, *at)?.set("priority", &n.to_string());
                }
            }
        }
        self.touch(part);
        Ok(())
    }

    fn set_rule(
        &mut self,
        part: &str,
        at: CfPlace,
        range: Option<&str>,
        kind: &Option<CfKind>,
        style: &Option<CfStyle>,
        stop: Option<bool>,
    ) -> EResult<()> {
        let areas = range.map(areas).transpose()?;
        let kind = kind.as_ref().map(|k| self.stored_kind(k)).transpose()?;
        let old = rule_mut(&mut self.doc(part)?.root, at)?.get("dxfId");
        let old = old.and_then(|v| v.parse().ok());
        let dxf = (style.as_ref()).map(|s| self.cf_dxf(s, old)).transpose()?;
        let d = self.doc(part)?;
        let mut own = take_rule(&mut d.root, at)?;
        if let Some(a) = &areas {
            change_range(&mut own.1, &sqref(a));
        }
        let first = range_of(&own.1).as_deref().and_then(first_cell);
        let (r, c) = first.ok_or("the range of the conditional format cannot be read")?;
        let old = own.1.els_mut().find(|e| e.local() == "cfRule");
        let old = old.expect("taken with its rule");
        let twin = twin_id(old);
        if let Some(kind) = &kind {
            let cell = Rect {
                r0: r,
                c0: c,
                r1: r,
                c1: c,
            };
            let mut new = rule_el(kind, &cell.a1())?;
            for k in ["priority", "stopIfTrue", "dxfId"] {
                let keep = k == "priority" || !paints(kind);
                if let Some(v) = old.get(k).filter(|_| keep) {
                    new.set(k, v);
                }
            }
            if !paints(kind) && new.get("dxfId").is_none() && dxf.is_none() {
                return Err("the rule needs a look".into());
            }
            *old = new;
        }
        let paints = matches!(old.get("type"), Some("colorScale" | "dataBar" | "iconSet"));
        if let Some(id) = dxf.filter(|_| !paints) {
            old.set("dxfId", &id.to_string());
        }
        match stop {
            Some(true) if !paints => old.set("stopIfTrue", "1"),
            Some(_) => old.remove("stopIfTrue"),
            None => {}
        }
        tidy(old);
        d.root.children.insert(own.0, Node::El(own.1));
        drop_empty(&mut d.root);
        // The newer half: gone with another test, or over the new range.
        if let Some(id) = twin.filter(|_| kind.is_some() || areas.is_some()) {
            if let Some(mut half) = take_twin(&mut d.root, &id) {
                if let (None, Some(a)) = (&kind, &areas) {
                    change_range(&mut half, &sqref(a));
                    put_twin(&mut d.root, half);
                }
            }
        }
        prune_empty_ext(&mut d.root);
        Ok(())
    }
}

fn first_a1(r: &Rect) -> String {
    Rect {
        r1: r.r0,
        c1: r.c0,
        ..*r
    }
    .a1()
}

/// Takes the rule at `at` out of its block, as a block of its own, and tells where among the children
/// of `root` it belongs: after the block it was in, which may be empty now.
fn take_rule(root: &mut El, at: CfPlace) -> EResult<(usize, El)> {
    let gone = || "the conditional format is not there any more".to_string();
    let mut places = (root.children.iter().enumerate())
        .filter_map(|(i, n)| matches!(n, Node::El(e) if is_block(e)).then_some(i));
    let i = places.nth(at.block).ok_or_else(gone)?;
    let Node::El(block) = &mut root.children[i] else {
        return Err(gone());
    };
    let (mut n, mut own) = (0, block.clone());
    own.children.retain(|c| {
        n += usize::from(is_rule(c));
        !is_rule(c) || n == at.rule + 1
    });
    if !own.children.iter().any(is_rule) {
        return Err(gone());
    }
    n = 0;
    block.children.retain(|c| {
        n += usize::from(is_rule(c));
        !is_rule(c) || n != at.rule + 1
    });
    Ok((i + 1, own))
}

/// [`clear`] on the sheet's own blocks and those of its extensions; its cells are not walked.
pub(super) fn clear_sheet(
    root: &mut El,
    gone: Option<&[Rect]>,
    is_ours: &dyn Fn(&El) -> bool,
) -> bool {
    let is_data = |n: &Node| matches!(n, Node::El(e) if e.local() == "sheetData");
    let mut rows = None;
    if let Some(n) = root.children.iter_mut().find(|n| is_data(n)) {
        rows = Some(std::mem::replace(n, Node::El(El::new("sheetData"))));
    }
    let hit = clear(root, gone, is_ours);
    if let (Some(rows), Some(n)) = (rows, root.children.iter_mut().find(|n| is_data(n))) {
        *n = rows;
    }
    hit
}

#[cfg(test)]
#[path = "cf_edit_tests.rs"]
mod tests;
